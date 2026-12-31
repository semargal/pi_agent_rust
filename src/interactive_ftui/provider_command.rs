//! `/provider`: choose where the models come from. A loaded provider leads to
//! its models; the bundled Claude Code provider can be turned on here.

use std::collections::BTreeMap;

use super::{EntryRole, PiFtuiModel, PickerKind, PickerOverlay, SettingsKey, UiCommand};
use crate::claude_code::PROVIDER_ID;

/// The label and the id of every provider with models, and of the Claude Code
/// provider when it is not loaded.
fn provider_rows(models: &[String], current: Option<&str>) -> Vec<(String, String)> {
    let mut counts = BTreeMap::<&str, usize>::new();
    for model in models {
        if let Some((provider, _)) = model.split_once('/') {
            *counts.entry(provider).or_default() += 1;
        }
    }
    let mut rows: Vec<_> = counts
        .iter()
        .map(|(provider, count)| {
            let models = if *count == 1 { "model" } else { "models" };
            let mark = if current == Some(*provider) {
                " (current)"
            } else {
                ""
            };
            (
                format!("{provider} · {count} {models}{mark}"),
                (*provider).to_string(),
            )
        })
        .collect();
    if !counts.contains_key(PROVIDER_ID) {
        rows.push((
            format!("{PROVIDER_ID} · Claude subscription, off (Enter turns it on)"),
            PROVIDER_ID.to_string(),
        ));
    }
    rows
}

/// The id of every provider with models, and of the Claude Code provider.
pub(super) fn provider_ids(models: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = models
        .iter()
        .filter_map(|model| {
            model
                .split_once('/')
                .map(|(provider, _)| provider.to_string())
        })
        .collect();
    ids.push(PROVIDER_ID.to_string());
    ids.sort();
    ids.dedup();
    ids
}

impl PiFtuiModel {
    pub(super) fn route_provider_command(&mut self, name: &str) {
        if !name.is_empty() {
            self.choose_provider(name);
            return;
        }
        let current = self
            .status_snapshot
            .as_ref()
            .and_then(|status| status.model_id.split_once('/'))
            .map(|(provider, _)| provider);
        let (items, values) = provider_rows(&self.available_models, current)
            .into_iter()
            .unzip();
        self.picker = Some(PickerOverlay::new(
            "Provider (/login adds others)",
            items,
            values,
            PickerKind::Provider,
        ));
    }

    /// Open the models of a provider; choosing one saves it as the default.
    pub(super) fn choose_provider(&mut self, name: &str) {
        let name = name.to_ascii_lowercase();
        let models: Vec<String> = self
            .available_models
            .iter()
            .filter(|model| {
                model
                    .split_once('/')
                    .is_some_and(|(provider, _)| provider.eq_ignore_ascii_case(&name))
            })
            .cloned()
            .collect();
        if !models.is_empty() {
            self.open_model_picker(models, "");
        } else if name == PROVIDER_ID {
            // The driver says what is missing, or loads the provider.
            self.settings_pending = true;
            self.provider_switch = true;
            self.begin_busy("turning on the Claude Code provider ...");
            self.send_settings_command(UiCommand::SetSetting {
                key: SettingsKey::ClaudeProvider,
                value: String::from("on"),
            });
        } else {
            self.push_entry(
                EntryRole::Error,
                format!("No models from the provider {name}. Use /login {name} to add it, or /provider for the list."),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn each_provider_has_one_row_and_claude_code_is_offered_when_off() {
        let rows = provider_rows(
            &ids(&["openai/gpt-5", "anthropic/a", "openai/gpt-4o"]),
            Some("openai"),
        );
        let labels: Vec<_> = rows.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "anthropic · 1 model",
                "openai · 2 models (current)",
                "claude-code · Claude subscription, off (Enter turns it on)",
            ]
        );
    }

    #[test]
    fn a_loaded_claude_code_provider_is_a_normal_row() {
        let rows = provider_rows(&ids(&["claude-code/claude-opus-5-6"]), None);
        assert_eq!(
            rows,
            [(
                "claude-code · 1 model".to_string(),
                "claude-code".to_string()
            )]
        );
    }
}
