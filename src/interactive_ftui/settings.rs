//! Settings on the default interactive stack. The driver saves one validated
//! choice before updating its live session; the UI only displays that reply.

use std::path::{Path, PathBuf};

use crate::agent::QueueMode;
use crate::config::{Config, MarkdownSpacing, SettingsScope};
use crate::error::{Error, Result};
use crate::failover::{FallbackOn, RetryPolicy};
use crate::sdk::AgentSessionHandle;

use super::DoubleEscapeAction;

/// Save into a configuration layer that the session will load again. Project
/// preferences are ignored in untrusted workspaces; explicit user overrides
/// remain authoritative regardless of workspace trust.
pub(super) fn settings_destination(
    config_override: Option<&Path>,
    global_dir: &Path,
    cwd: &Path,
    workspace_trusted: bool,
) -> PathBuf {
    if let Some(path) = config_override {
        return Config::resolve_config_override_path(path, cwd);
    }
    let scope = if workspace_trusted {
        SettingsScope::Project
    } else {
        SettingsScope::Global
    };
    Config::settings_path_with_roots(scope, global_dir, cwd)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsKey {
    AutoRetry,
    ModelFallback,
    FallbackOn,
    AutoCompaction,
    /// `compaction.threshold_percent`.
    CompactAt,
    SteeringMode,
    FollowUpMode,
    AutoResizeImages,
    EnableEval,
    EnableGithub,
    EnableSecurityScan,
    EnableSubagent,
    HideThinking,
    MarkdownSpacing,
    DoubleEscape,
    AutocompleteRows,
    /// `editor_mode`: normal or Helix keys.
    InputKeys,
    /// `prompt_suggestions`.
    SuggestNext,
    /// `claude_code_provider`.
    ClaudeProvider,
}

impl SettingsKey {
    pub const ALL: [Self; 19] = [
        Self::AutoRetry,
        Self::ModelFallback,
        Self::FallbackOn,
        Self::AutoCompaction,
        Self::CompactAt,
        Self::SteeringMode,
        Self::FollowUpMode,
        Self::AutoResizeImages,
        Self::EnableEval,
        Self::EnableGithub,
        Self::EnableSecurityScan,
        Self::EnableSubagent,
        Self::HideThinking,
        Self::MarkdownSpacing,
        Self::DoubleEscape,
        Self::AutocompleteRows,
        Self::InputKeys,
        Self::SuggestNext,
        Self::ClaudeProvider,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::AutoRetry => "retry",
            Self::ModelFallback => "model-fallback",
            Self::FallbackOn => "fallback-on",
            Self::AutoCompaction => "compaction",
            Self::CompactAt => "compact-at",
            Self::SteeringMode => "steering",
            Self::FollowUpMode => "follow-up",
            Self::AutoResizeImages => "image-resize",
            Self::EnableEval => "enable-eval",
            Self::EnableGithub => "enable-github",
            Self::EnableSecurityScan => "enable-security-scan",
            Self::EnableSubagent => "enable-subagent",
            Self::HideThinking => "hide-thinking",
            Self::MarkdownSpacing => "spacing",
            Self::DoubleEscape => "double-escape",
            Self::AutocompleteRows => "completion-rows",
            Self::InputKeys => "input-keys",
            Self::SuggestNext => "suggest-next",
            Self::ClaudeProvider => "claude-provider",
        }
    }

    /// Personal preferences go to the user's own file, never a project file,
    /// as the default model does.
    const fn is_personal(self) -> bool {
        matches!(
            self,
            Self::InputKeys
                | Self::SuggestNext
                | Self::ClaudeProvider
                | Self::AutoCompaction
                | Self::CompactAt
        )
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|key| key.id() == value)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AutoRetry => "Automatic retry and provider fallback",
            Self::ModelFallback => "Allow recovery to switch models",
            Self::FallbackOn => "Provider fallback trigger",
            Self::AutoCompaction => "Automatic context compaction",
            Self::CompactAt => "Compact at",
            Self::SteeringMode => "Steering message delivery",
            Self::FollowUpMode => "Follow-up message delivery",
            Self::AutoResizeImages => "Resize attached images",
            Self::EnableEval => "Enable eval tool for new sessions",
            Self::EnableGithub => "Enable GitHub tool for new sessions",
            Self::EnableSecurityScan => "Enable security scan tool for new sessions",
            Self::EnableSubagent => "Enable subagent tool for new sessions",
            Self::HideThinking => "Collapse thinking blocks",
            Self::MarkdownSpacing => "Transcript spacing",
            Self::DoubleEscape => "Double Escape action",
            Self::AutocompleteRows => "Completion menu rows",
            Self::InputKeys => "Input keys",
            Self::SuggestNext => "Suggest next message",
            Self::ClaudeProvider => "Claude subscription",
        }
    }

    pub const fn choices(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::AutoRetry
            | Self::ModelFallback
            | Self::AutoCompaction
            | Self::AutoResizeImages
            | Self::EnableEval
            | Self::EnableGithub
            | Self::EnableSecurityScan
            | Self::EnableSubagent
            | Self::HideThinking
            | Self::SuggestNext
            | Self::ClaudeProvider => &[("on", "On"), ("off", "Off")],
            Self::InputKeys => &[("normal", "Normal"), ("helix", "Helix")],
            Self::CompactAt => &[
                ("40", "40%"),
                ("50", "50%"),
                ("60", "60%"),
                ("70", "70%"),
                ("80", "80%"),
                ("100", "Near full"),
            ],
            Self::FallbackOn => &[
                ("any", "Any recoverable provider failure"),
                ("usage-limit", "Account usage limits only"),
                (
                    "except-usage-limit",
                    "Failures other than account usage limits",
                ),
            ],
            Self::SteeringMode | Self::FollowUpMode => &[
                ("one-at-a-time", "One message at a time"),
                ("all", "All queued messages together"),
            ],
            Self::MarkdownSpacing => &[("comfortable", "Comfortable"), ("compact", "Compact")],
            Self::DoubleEscape => &[
                ("rewind", "Choose a message to rewind to"),
                ("fork", "Choose a message to fork from"),
                ("tree", "Show the session tree"),
                ("none", "Do nothing"),
            ],
            Self::AutocompleteRows => &[
                ("3", "3"),
                ("5", "5"),
                ("8", "8"),
                ("10", "10"),
                ("12", "12"),
                ("15", "15"),
                ("20", "20"),
            ],
        }
    }

    fn patch(self, value: &str) -> Result<serde_json::Value> {
        // `/compact auto N` may save any whole percent, not only a menu row.
        let known = if self == Self::CompactAt {
            value.parse::<u8>().is_ok_and(|p| (1..=100).contains(&p))
        } else {
            self.choices().iter().any(|(choice, _)| *choice == value)
        };
        if !known {
            return Err(Error::validation(format!(
                "Invalid value for {}: {value}",
                self.label()
            )));
        }
        let enabled = value == "on";
        // Remove aliases in the same locked update. Otherwise changing a
        // camelCase settings file can create duplicate serde fields and make
        // the next startup fail. Unrelated fields stay untouched.
        Ok(match self {
            Self::AutoRetry => serde_json::json!({"retry": {"enabled": enabled}}),
            Self::ModelFallback => serde_json::json!({
                "retry": {"model_fallback": enabled, "modelFallback": null},
            }),
            Self::FallbackOn => serde_json::json!({
                "retry": {"fallback_on": value, "fallbackOn": null},
            }),
            Self::AutoCompaction => serde_json::json!({"compaction": {"enabled": enabled}}),
            Self::CompactAt => serde_json::json!({
                "compaction": {
                    "threshold_percent": value.parse::<u32>().map_err(|err| {
                        Error::validation(format!("Invalid compaction percent: {err}"))
                    })?,
                    "thresholdPercent": null,
                    // The newest choice wins over a saved token count.
                    "threshold_tokens": null,
                    "thresholdTokens": null,
                },
            }),
            Self::SteeringMode => serde_json::json!({
                "steering_mode": value, "steeringMode": null, "queueMode": null,
            }),
            Self::FollowUpMode => serde_json::json!({
                "follow_up_mode": value, "followUpMode": null,
            }),
            Self::AutoResizeImages => serde_json::json!({
                "images": {"auto_resize": enabled, "autoResize": null},
            }),
            Self::EnableEval => serde_json::json!({
                "tools": {"enable_eval": enabled, "enableEval": null},
            }),
            Self::EnableGithub => serde_json::json!({
                "tools": {"enable_github": enabled, "enableGithub": null},
            }),
            Self::EnableSecurityScan => serde_json::json!({
                "tools": {"enable_security_scan": enabled, "enableSecurityScan": null},
            }),
            Self::EnableSubagent => serde_json::json!({
                "tools": {"enable_subagent": enabled, "enableSubagent": null},
            }),
            Self::HideThinking => serde_json::json!({
                "hide_thinking_block": enabled, "hideThinkingBlock": null,
            }),
            Self::MarkdownSpacing => serde_json::json!({"markdown": {"spacing": value}}),
            Self::DoubleEscape => serde_json::json!({
                "double_escape_action": value, "doubleEscapeAction": null,
            }),
            Self::AutocompleteRows => serde_json::json!({
                "autocomplete_max_visible": value.parse::<u32>().map_err(|err| {
                    Error::validation(format!("Invalid completion row count: {err}"))
                })?,
                "autocompleteMaxVisible": null,
            }),
            Self::InputKeys => serde_json::json!({
                "editor_mode": if value == "helix" { "helix" } else { "default" },
                "editorMode": null,
            }),
            Self::SuggestNext => serde_json::json!({
                "prompt_suggestions": enabled, "promptSuggestions": null,
            }),
            Self::ClaudeProvider => serde_json::json!({
                "claude_code_provider": enabled, "claudeCodeProvider": null,
            }),
        })
    }

    fn update_config(self, config: &mut Config, value: &str) {
        let enabled = value == "on";
        match self {
            Self::AutoRetry => config.retry.get_or_insert_default().enabled = Some(enabled),
            Self::ModelFallback => {
                config.retry.get_or_insert_default().model_fallback = Some(enabled);
            }
            Self::FallbackOn => {
                config.retry.get_or_insert_default().fallback_on = Some(fallback_on(value));
            }
            Self::AutoCompaction => {
                config.compaction.get_or_insert_default().enabled = Some(enabled);
            }
            Self::CompactAt => {
                let compaction = config.compaction.get_or_insert_default();
                compaction.threshold_percent = value.parse().ok();
                compaction.threshold_tokens = None;
            }
            Self::SteeringMode => config.steering_mode = Some(value.to_string()),
            Self::FollowUpMode => config.follow_up_mode = Some(value.to_string()),
            Self::AutoResizeImages => {
                config.images.get_or_insert_default().auto_resize = Some(enabled);
            }
            Self::EnableEval => {
                config.tools.get_or_insert_default().enable_eval = Some(enabled);
            }
            Self::EnableGithub => {
                config.tools.get_or_insert_default().enable_github = Some(enabled);
            }
            Self::EnableSecurityScan => {
                config.tools.get_or_insert_default().enable_security_scan = Some(enabled);
            }
            Self::EnableSubagent => {
                config.tools.get_or_insert_default().enable_subagent = Some(enabled);
            }
            Self::HideThinking => config.hide_thinking_block = Some(enabled),
            Self::MarkdownSpacing => {
                config.markdown.get_or_insert_default().spacing = Some(if value == "compact" {
                    MarkdownSpacing::Compact
                } else {
                    MarkdownSpacing::Comfortable
                });
            }
            Self::DoubleEscape => config.double_escape_action = Some(value.to_string()),
            Self::AutocompleteRows => config.autocomplete_max_visible = value.parse().ok(),
            Self::InputKeys => {
                config.editor_mode =
                    Some(if value == "helix" { "helix" } else { "default" }.to_string());
            }
            Self::SuggestNext => config.prompt_suggestions = Some(enabled),
            Self::ClaudeProvider => config.claude_code_provider = Some(enabled),
        }
    }
}

/// Effective settings acknowledged by the driver. No credentials or complete
/// configuration document cross the UI event channel.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct SettingsSnapshot {
    pub path: PathBuf,
    /// The user's own file, where personal choices are saved.
    pub personal_path: PathBuf,
    pub auto_retry: bool,
    pub model_fallback: bool,
    pub fallback_on: FallbackOn,
    pub auto_compaction: bool,
    /// Percent of the window where compaction starts.
    pub compact_at: u32,
    pub steering: QueueMode,
    pub follow_up: QueueMode,
    pub auto_resize_images: bool,
    pub enable_eval: bool,
    pub enable_github: bool,
    pub enable_security_scan: bool,
    pub enable_subagent: bool,
    pub hide_thinking: bool,
    pub markdown_spacing: MarkdownSpacing,
    pub double_escape: DoubleEscapeAction,
    pub autocomplete_rows: usize,
    /// `editor_mode` is `helix`.
    pub helix_keys: bool,
    pub suggest_next: bool,
    pub claude_provider: bool,
}

impl SettingsSnapshot {
    pub fn value(&self, key: SettingsKey) -> String {
        match key {
            SettingsKey::AutoRetry => on_off(self.auto_retry),
            SettingsKey::ModelFallback => on_off(self.model_fallback),
            SettingsKey::FallbackOn => self.fallback_on.as_str(),
            SettingsKey::AutoCompaction => on_off(self.auto_compaction),
            SettingsKey::CompactAt => return self.compact_at.to_string(),
            SettingsKey::SteeringMode => self.steering.as_str(),
            SettingsKey::FollowUpMode => self.follow_up.as_str(),
            SettingsKey::AutoResizeImages => on_off(self.auto_resize_images),
            SettingsKey::EnableEval => on_off(self.enable_eval),
            SettingsKey::EnableGithub => on_off(self.enable_github),
            SettingsKey::EnableSecurityScan => on_off(self.enable_security_scan),
            SettingsKey::EnableSubagent => on_off(self.enable_subagent),
            SettingsKey::HideThinking => on_off(self.hide_thinking),
            SettingsKey::MarkdownSpacing => match self.markdown_spacing {
                MarkdownSpacing::Comfortable => "comfortable",
                MarkdownSpacing::Compact => "compact",
            },
            SettingsKey::DoubleEscape => match self.double_escape {
                DoubleEscapeAction::Rewind => "rewind",
                DoubleEscapeAction::Fork => "fork",
                DoubleEscapeAction::Tree => "tree",
                DoubleEscapeAction::None => "none",
            },
            SettingsKey::AutocompleteRows => return self.autocomplete_rows.to_string(),
            SettingsKey::InputKeys => {
                if self.helix_keys {
                    "helix"
                } else {
                    "normal"
                }
            }
            SettingsKey::SuggestNext => on_off(self.suggest_next),
            SettingsKey::ClaudeProvider => on_off(self.claude_provider),
        }
        .to_string()
    }
}

const fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

/// The menu shows the saved percent, rounded. Without one (only
/// `threshold_tokens` is set) it shows the effective trigger.
fn compact_at_percent(settings: &crate::compaction::ResolvedCompactionSettings) -> u32 {
    let Some(percent) = settings.threshold_percent else {
        return u32::from(settings.trigger_percent());
    };
    // A valid percent is in 1..=100, so the cast cannot lose data.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = percent.round().clamp(0.0, 100.0) as u32;
    whole
}

/// The file change of `/compact auto`: the percent (when given) and the
/// on/off state in one locked write.
pub(super) fn compact_auto_patch(percent: Option<u32>, enabled: bool) -> Result<serde_json::Value> {
    let mut patch = match percent {
        Some(percent) => SettingsKey::CompactAt.patch(&percent.to_string())?,
        None => serde_json::json!({"compaction": {}}),
    };
    patch["compaction"]["enabled"] = serde_json::json!(enabled);
    Ok(patch)
}

/// Values are validated against `SettingsKey::choices` before applying.
fn fallback_on(value: &str) -> FallbackOn {
    match value {
        "usage-limit" => FallbackOn::UsageLimit,
        "except-usage-limit" => FallbackOn::ExceptUsageLimit,
        _ => FallbackOn::Any,
    }
}

pub(super) struct SettingsController {
    config: Config,
    path: PathBuf,
    /// Where the chosen default model is saved: the user's own file, or the
    /// explicit override, never a project file.
    model_path: PathBuf,
    /// Disabling automatic recovery preserves the configured budgets for the
    /// next enable, including an embedder's explicit SessionOptions override.
    retry_policy: RetryPolicy,
}

impl SettingsController {
    pub(super) fn new(config: Config, path: PathBuf, handle: &AgentSessionHandle) -> Self {
        let retry_policy = handle.retry_policy().unwrap_or_else(|| RetryPolicy {
            max_retries: config.retry_max_retries(),
            max_failovers_per_turn: config.max_failovers_per_turn(),
            model_fallback: config.model_fallback_enabled(),
            fallback_on: config.retry_fallback_on(),
            base_delay_ms: config.retry_base_delay_ms(),
            max_delay_ms: config.retry_max_delay_ms(),
        });
        Self {
            config,
            model_path: path.clone(),
            path,
            retry_policy,
        }
    }

    pub(super) fn with_model_path(mut self, path: PathBuf) -> Self {
        self.model_path = path;
        self
    }

    /// Save the model the user chose as the next launch's default. The file
    /// keeps its own key spelling; the other spelling is removed, since both
    /// together fail to load.
    pub(super) fn save_default_model(&mut self, provider: &str, model: &str) -> Result<()> {
        let snake = std::fs::read_to_string(&self.model_path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .is_some_and(|value| {
                let has = |key: &str| value.get(key).is_some();
                (has("default_provider") || has("default_model"))
                    && !has("defaultProvider")
                    && !has("defaultModel")
            });
        let (provider_key, model_key, stale_provider, stale_model) = if snake {
            (
                "default_provider",
                "default_model",
                "defaultProvider",
                "defaultModel",
            )
        } else {
            (
                "defaultProvider",
                "defaultModel",
                "default_provider",
                "default_model",
            )
        };
        Config::patch_settings_to_path(
            &self.model_path,
            serde_json::json!({
                provider_key: provider,
                model_key: model,
                stale_provider: null,
                stale_model: null,
            }),
        )?;
        self.config.default_provider = Some(provider.to_string());
        self.config.default_model = Some(model.to_string());
        Ok(())
    }

    pub(super) fn snapshot(&self, handle: &AgentSessionHandle) -> SettingsSnapshot {
        let (steering, follow_up) = handle.session().agent.queue_modes();
        let policy = handle.retry_policy().unwrap_or(self.retry_policy);
        SettingsSnapshot {
            path: self.path.clone(),
            personal_path: self.model_path.clone(),
            auto_retry: handle.retry_policy().is_some(),
            model_fallback: policy.model_fallback,
            fallback_on: policy.fallback_on,
            auto_compaction: handle.compaction_settings().enabled,
            compact_at: compact_at_percent(handle.compaction_settings()),
            steering,
            follow_up,
            auto_resize_images: handle.file_argument_options().auto_resize_images,
            enable_eval: self
                .config
                .tools
                .as_ref()
                .and_then(|tools| tools.enable_eval)
                .unwrap_or(false),
            enable_github: self
                .config
                .tools
                .as_ref()
                .and_then(|tools| tools.enable_github)
                .unwrap_or(false),
            enable_security_scan: self
                .config
                .tools
                .as_ref()
                .and_then(|tools| tools.enable_security_scan)
                .unwrap_or(false),
            enable_subagent: self
                .config
                .tools
                .as_ref()
                .and_then(|tools| tools.enable_subagent)
                .unwrap_or(false),
            hide_thinking: self.config.hide_thinking_block.unwrap_or(false),
            markdown_spacing: self.config.markdown_spacing(),
            double_escape: DoubleEscapeAction::from_setting(
                self.config.double_escape_action.as_deref(),
            ),
            autocomplete_rows: usize::try_from(self.config.autocomplete_max_visible.unwrap_or(8))
                .unwrap_or(8)
                .clamp(1, 20),
            helix_keys: super::helix::parse_setting(self.config.editor_mode.as_deref()) == Ok(true),
            suggest_next: self.config.prompt_suggestions_enabled(),
            claude_provider: self.config.claude_code_provider_enabled(),
        }
    }

    pub(super) fn apply(
        &mut self,
        handle: &mut AgentSessionHandle,
        key: SettingsKey,
        value: &str,
    ) -> Result<SettingsSnapshot> {
        let patch = key.patch(value)?;
        // The existing writer serializes concurrent edits, deep-merges only
        // this field, and syncs an atomic replacement. No live setting is
        // changed if persistence fails.
        let target = if key.is_personal() {
            &self.model_path
        } else {
            &self.path
        };
        Config::patch_settings_to_path(target, patch)?;
        Ok(self.apply_live(handle, key, value))
    }

    /// The first-start choices as one locked write to the user's file: only
    /// the shown keys, plus the mark that the screen was offered. `Esc`
    /// passes no choices and records only the mark.
    fn first_start_patch(choices: &[(SettingsKey, &str)]) -> Result<serde_json::Value> {
        let mut merged = serde_json::Map::new();
        for (key, value) in choices {
            if let serde_json::Value::Object(map) = key.patch(value)? {
                merged.extend(map);
            }
        }
        merged.insert(
            "options_offered".to_string(),
            serde_json::json!(super::options::OFFER_VERSION),
        );
        merged.insert("optionsOffered".to_string(), serde_json::Value::Null);
        Ok(serde_json::Value::Object(merged))
    }

    /// Save the first-start screen and apply the choices to the running
    /// session. A failed save still applies them for this session and returns
    /// the error so the caller can warn; it is never retried.
    pub(super) fn save_first_start(
        &mut self,
        handle: &mut AgentSessionHandle,
        choices: &[(SettingsKey, &str)],
    ) -> (SettingsSnapshot, Option<Error>) {
        let saved = Self::first_start_patch(choices)
            .and_then(|patch| Config::patch_settings_to_path(&self.model_path, patch));
        for (key, value) in choices {
            self.apply_live(handle, *key, value);
        }
        self.config.options_offered = Some(super::options::OFFER_VERSION);
        (self.snapshot(handle), saved.err())
    }

    /// After the bundled Claude provider went off: a saved default model of
    /// that provider could not be resolved at the next start. Clear only the
    /// default provider and model keys (both spellings) in the user's file
    /// and return whether anything was cleared. Another provider's default is
    /// kept, and so is a Claude default the user's own extension still
    /// provides.
    pub(super) fn clear_claude_default(&mut self, own_extension: bool) -> Result<bool> {
        let Some(saved) = std::fs::read_to_string(&self.model_path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        else {
            return Ok(false);
        };
        let text = |key: &str| saved.get(key).and_then(serde_json::Value::as_str);
        let provider = text("defaultProvider").or_else(|| text("default_provider"));
        let model = text("defaultModel").or_else(|| text("default_model"));
        let claude = provider == Some(crate::claude_code::PROVIDER_ID)
            || model.is_some_and(|model| model.starts_with("claude-code/"));
        if !claude || own_extension {
            return Ok(false);
        }
        Config::patch_settings_to_path(
            &self.model_path,
            serde_json::json!({
                "default_provider": null, "defaultProvider": null,
                "default_model": null, "defaultModel": null,
            }),
        )?;
        self.config.default_provider = None;
        self.config.default_model = None;
        Ok(true)
    }

    fn apply_live(
        &mut self,
        handle: &mut AgentSessionHandle,
        key: SettingsKey,
        value: &str,
    ) -> SettingsSnapshot {
        match key {
            SettingsKey::AutoRetry => {
                if let Some(policy) = handle.retry_policy() {
                    self.retry_policy = policy;
                }
                handle.set_retry_policy((value == "on").then_some(self.retry_policy));
            }
            SettingsKey::ModelFallback | SettingsKey::FallbackOn => {
                let active = handle.retry_policy();
                self.retry_policy = active.unwrap_or(self.retry_policy);
                if key == SettingsKey::ModelFallback {
                    self.retry_policy.model_fallback = value == "on";
                } else {
                    self.retry_policy.fallback_on = fallback_on(value);
                }
                // Editing fallback preferences must not enable recovery.
                if active.is_some() {
                    handle.set_retry_policy(Some(self.retry_policy));
                }
            }
            SettingsKey::AutoCompaction => {
                handle.session_mut().set_auto_compaction(value == "on");
            }
            SettingsKey::CompactAt => {
                if let Ok(percent) = value.parse::<f64>() {
                    handle
                        .session_mut()
                        .set_compaction_threshold_percent(percent);
                }
            }
            SettingsKey::SteeringMode | SettingsKey::FollowUpMode => {
                let mode = if value == "all" {
                    QueueMode::All
                } else {
                    QueueMode::OneAtATime
                };
                let (steering, follow_up) = handle.session().agent.queue_modes();
                let (steering, follow_up) = if key == SettingsKey::SteeringMode {
                    (mode, follow_up)
                } else {
                    (steering, mode)
                };
                handle.session_mut().set_queue_modes(steering, follow_up);
            }
            SettingsKey::AutoResizeImages => {
                let mut options = handle.file_argument_options();
                options.auto_resize_images = value == "on";
                handle.set_file_argument_options(options);
            }
            _ => {}
        }
        key.update_config(&mut self.config, value);
        self.snapshot(handle)
    }

    /// Apply a `/compact auto` change the UI already saved.
    pub(super) fn apply_compact_auto(
        &mut self,
        handle: &mut AgentSessionHandle,
        percent: Option<u32>,
        enabled: bool,
    ) -> SettingsSnapshot {
        if let Some(percent) = percent {
            self.apply_live(handle, SettingsKey::CompactAt, &percent.to_string());
        }
        self.apply_live(handle, SettingsKey::AutoCompaction, on_off(enabled))
    }

    /// Save a `/theme` choice (a name or theme spec the UI already applied)
    /// as the `theme` setting, so the next launch starts with it.
    pub(super) fn save_theme(&mut self, spec: &str) -> Result<()> {
        Config::patch_settings_to_path(&self.path, serde_json::json!({ "theme": spec }))?;
        self.config.theme = Some(spec.to_string());
        Ok(())
    }

    pub(super) const fn config(&self) -> &Config {
        &self.config
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn handle() -> AgentSessionHandle {
        let agent = crate::agent::Agent::new(
            Arc::new(crate::providers::anthropic::AnthropicProvider::new(
                "settings-fixture",
            )),
            crate::tools::ToolRegistry::without_builtins(None),
            crate::agent::AgentConfig::default(),
        );
        let session = crate::agent::AgentSession::new(
            agent,
            Arc::new(asupersync::sync::Mutex::new(
                crate::session::Session::in_memory(),
            )),
            false,
            crate::compaction::ResolvedCompactionSettings {
                enabled: true,
                context_window_tokens: 77_777,
                reserve_tokens: 1234,
                keep_recent_tokens: 4321,
                ..Default::default()
            },
        );
        AgentSessionHandle::from_session_with_listeners(
            session,
            crate::sdk::EventListeners::default(),
        )
        .with_retry(Some(RetryPolicy {
            max_retries: 7,
            max_failovers_per_turn: 2,
            model_fallback: true,
            fallback_on: FallbackOn::Any,
            base_delay_ms: 17,
            max_delay_ms: 333,
        }))
    }

    #[test]
    fn saved_preferences_apply_to_the_live_session_without_resetting_budgets() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut handle = handle();
        let path = temp.path().join("settings.json");
        let mut settings = SettingsController::new(Config::default(), path.clone(), &handle);
        let before = settings.snapshot(&handle);
        assert!(before.auto_retry && before.auto_compaction);
        settings
            .apply(&mut handle, SettingsKey::AutoRetry, "off")
            .expect("disable retry");
        assert!(handle.retry_policy().is_none());
        settings
            .apply(&mut handle, SettingsKey::AutoRetry, "on")
            .expect("enable retry");
        let policy = handle.retry_policy().expect("restored policy");
        assert_eq!((policy.max_retries, policy.max_failovers_per_turn), (7, 2));
        assert_eq!((policy.base_delay_ms, policy.max_delay_ms), (17, 333));

        settings
            .apply(&mut handle, SettingsKey::AutoCompaction, "off")
            .expect("disable compaction");
        assert!(!handle.compaction_settings().enabled);
        settings
            .apply(&mut handle, SettingsKey::AutoCompaction, "on")
            .expect("enable compaction");
        assert_eq!(handle.compaction_settings().context_window_tokens, 77_777);
        assert_eq!(handle.compaction_settings().reserve_tokens, 1234);
        assert_eq!(handle.compaction_settings().keep_recent_tokens, 4321);

        settings
            .apply(&mut handle, SettingsKey::SteeringMode, "all")
            .expect("steering");
        assert_eq!(
            handle.session().agent.queue_modes(),
            (QueueMode::All, before.follow_up)
        );
        settings
            .apply(&mut handle, SettingsKey::FollowUpMode, "all")
            .expect("follow up");
        assert_eq!(
            handle.session().agent.queue_modes(),
            (QueueMode::All, QueueMode::All)
        );
        let loaded: Config =
            serde_json::from_str(&std::fs::read_to_string(path).expect("saved file"))
                .expect("valid saved config");
        assert!(loaded.retry_enabled());
        assert!(loaded.compaction_enabled());
        assert_eq!(loaded.steering_queue_mode(), QueueMode::All);
        assert_eq!(loaded.follow_up_queue_mode(), QueueMode::All);
    }

    #[test]
    fn compact_at_saves_one_percent_value_and_applies_at_once() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{"compaction":{"thresholdPercent":55,"reserveTokens":3210}}"#,
        )
        .expect("seed");
        let mut handle = handle();
        let mut settings = SettingsController::new(Config::default(), path.clone(), &handle);
        assert_eq!(
            SettingsKey::CompactAt
                .choices()
                .iter()
                .map(|(value, _)| *value)
                .collect::<Vec<_>>(),
            ["40", "50", "60", "70", "80", "100"]
        );
        assert_eq!(SettingsKey::CompactAt.choices()[5].1, "Near full");
        assert_eq!(SettingsKey::CompactAt.label(), "Compact at");

        let snapshot = settings
            .apply(&mut handle, SettingsKey::CompactAt, "70")
            .expect("save compact at");
        assert_eq!(snapshot.value(SettingsKey::CompactAt), "70");
        assert_eq!(handle.compaction_settings().threshold_percent, Some(70.0));
        assert_eq!(handle.compaction_settings().trigger_tokens(), 54_443);
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("saved")).expect("JSON");
        assert_eq!(raw["compaction"]["threshold_percent"], 70);
        assert!(raw["compaction"].get("thresholdPercent").is_none());
        assert_eq!(raw["compaction"]["reserveTokens"], 3210);
        serde_json::from_value::<Config>(raw).expect("no duplicate aliases");
    }

    #[test]
    fn compact_at_replaces_a_saved_token_threshold() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("settings.json");
        std::fs::write(&path, r#"{"compaction":{"thresholdTokens":1000}}"#).expect("seed");
        let mut handle = handle();
        let config: Config =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("config");
        let mut settings = SettingsController::new(config, path.clone(), &handle);
        settings
            .apply(&mut handle, SettingsKey::CompactAt, "70")
            .expect("save");
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("saved")).expect("JSON");
        assert!(raw["compaction"].get("thresholdTokens").is_none());
        assert!(raw["compaction"].get("threshold_tokens").is_none());
        assert_eq!(handle.compaction_settings().threshold_tokens, None);
        assert_eq!(handle.compaction_settings().trigger_tokens(), 54_443);
        assert_eq!(
            settings
                .config()
                .compaction
                .as_ref()
                .unwrap()
                .threshold_tokens,
            None
        );
    }

    #[test]
    fn compact_auto_applies_a_value_the_ui_saved() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut handle = handle();
        let mut settings = SettingsController::new(
            Config::default(),
            temp.path().join("settings.json"),
            &handle,
        );
        let snapshot = settings.apply_compact_auto(&mut handle, Some(65), true);
        assert_eq!(snapshot.value(SettingsKey::CompactAt), "65");
        assert_eq!(handle.compaction_settings().threshold_percent, Some(65.0));
        assert!(handle.compaction_settings().enabled);
        let snapshot = settings.apply_compact_auto(&mut handle, None, false);
        assert!(!snapshot.auto_compaction);
        assert_eq!(handle.compaction_settings().threshold_percent, Some(65.0));
        assert_eq!(
            compact_auto_patch(Some(65), true).expect("patch"),
            serde_json::json!({"compaction": {
                "threshold_percent": 65, "thresholdPercent": null,
                "threshold_tokens": null, "thresholdTokens": null, "enabled": true,
            }})
        );
    }

    #[test]
    fn fallback_preferences_apply_live_and_stay_disabled_until_recovery_is_enabled() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("settings.json");
        let mut handle = handle();
        let mut settings = SettingsController::new(Config::default(), path.clone(), &handle);
        settings
            .apply(&mut handle, SettingsKey::ModelFallback, "off")
            .expect("disable model switching");
        let policy = handle
            .retry_policy()
            .expect("same-model retries remain enabled");
        assert!(!policy.model_fallback);
        assert_eq!(policy.max_retries, 7);

        settings
            .apply(&mut handle, SettingsKey::AutoRetry, "off")
            .expect("disable automatic recovery");
        let snapshot = settings
            .apply(&mut handle, SettingsKey::FallbackOn, "usage-limit")
            .expect("retain usage filter");
        assert!(!snapshot.auto_retry);
        assert!(!snapshot.model_fallback);
        assert_eq!(snapshot.fallback_on, FallbackOn::UsageLimit);
        assert!(handle.retry_policy().is_none());

        settings
            .apply(&mut handle, SettingsKey::AutoRetry, "on")
            .expect("enable recovery");
        let policy = handle.retry_policy().expect("restored recovery");
        assert!(!policy.model_fallback);
        assert_eq!(policy.fallback_on, FallbackOn::UsageLimit);
        assert_eq!((policy.max_retries, policy.max_failovers_per_turn), (7, 2));
        assert_eq!((policy.base_delay_ms, policy.max_delay_ms), (17, 333));

        let loaded: Config =
            serde_json::from_str(&std::fs::read_to_string(path).expect("saved settings"))
                .expect("reload preferences");
        assert!(loaded.retry_enabled());
        assert!(!loaded.model_fallback_enabled());
        assert_eq!(loaded.retry_fallback_on(), FallbackOn::UsageLimit);
    }

    #[test]
    fn optional_tool_preferences_persist_without_rebuilding_the_live_registry() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{"tools":{"enableEval":false,"enableGithub":false,"enableSecurityScan":false,"enableSubagent":false},"pluginOptions":{"keep":true}}"#,
        )
        .expect("seed settings");
        let config: Config =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read settings"))
                .expect("seed configuration");
        let mut handle = handle();
        let before = handle.session().agent.shared_tools().snapshot();
        assert!(before.get("eval").is_none());
        assert!(before.get("github").is_none());
        assert!(before.get("security_scan").is_none());
        assert!(before.get("subagent").is_none());

        let mut settings = SettingsController::new(config, path.clone(), &handle);
        for key in [
            SettingsKey::EnableEval,
            SettingsKey::EnableGithub,
            SettingsKey::EnableSecurityScan,
            SettingsKey::EnableSubagent,
        ] {
            settings
                .apply(&mut handle, key, "on")
                .expect("persist optional tool preference");
            assert_eq!(settings.snapshot(&handle).value(key), "on");
        }

        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("saved settings"))
                .expect("JSON");
        let loaded: Config = serde_json::from_value(raw.clone()).expect("reload settings");
        let tools = loaded.tools.expect("tool settings");
        assert_eq!(tools.enable_eval, Some(true));
        assert_eq!(tools.enable_github, Some(true));
        assert_eq!(tools.enable_security_scan, Some(true));
        assert_eq!(tools.enable_subagent, Some(true));
        assert!(raw["tools"].get("enableEval").is_none());
        assert!(raw["tools"].get("enableGithub").is_none());
        assert!(raw["tools"].get("enableSecurityScan").is_none());
        assert!(raw["tools"].get("enableSubagent").is_none());
        assert_eq!(raw["pluginOptions"]["keep"], true);

        // Optional-tool activation is session-construction policy. Persisting
        // a preference must not replace stateful live tool instances or erase
        // extension/MCP overlays; the next session build consumes the setting.
        let after = handle.session().agent.shared_tools().snapshot();
        assert!(after.get("eval").is_none());
        assert!(after.get("github").is_none());
        assert!(after.get("security_scan").is_none());
        assert!(after.get("subagent").is_none());
    }

    #[test]
    fn persistence_failure_and_invalid_choices_do_not_change_live_preferences() {
        let temp = tempfile::tempdir().expect("tempdir");
        // An existing directory cannot be read/replaced as a settings file.
        let blocked = temp.path().join("blocked-settings.json");
        std::fs::create_dir(&blocked).expect("blocking directory");
        let mut handle = handle();
        let mut settings = SettingsController::new(Config::default(), blocked, &handle);
        let before = settings.snapshot(&handle);
        for key in SettingsKey::ALL {
            let value = key
                .choices()
                .iter()
                .find(|(value, _)| *value != before.value(key))
                .map(|(value, _)| *value)
                .expect("alternative setting");
            assert!(settings.apply(&mut handle, key, value).is_err(), "{key:?}");
            assert_eq!(
                settings.snapshot(&handle),
                before,
                "failed {key:?} changed state"
            );
        }
        let missing = temp.path().join("not-created.json");
        let mut settings = SettingsController::new(Config::default(), missing.clone(), &handle);
        for key in SettingsKey::ALL {
            assert!(settings.apply(&mut handle, key, "invalid-value").is_err());
        }
        assert!(
            !missing.exists(),
            "invalid selections must not create configuration"
        );
        assert_eq!(handle.retry_policy().expect("policy kept").max_retries, 7);
    }

    #[test]
    fn saving_image_resize_first_creates_a_reloadable_configuration() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join(".pi/settings.json");
        let mut handle = handle();
        let mut settings = SettingsController::new(Config::default(), path.clone(), &handle);

        let snapshot = settings
            .apply(&mut handle, SettingsKey::AutoResizeImages, "off")
            .expect("save first preference");
        assert!(!snapshot.auto_resize_images);
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("saved settings"))
                .expect("JSON");
        assert_eq!(
            raw,
            serde_json::json!({ "images": { "auto_resize": false } })
        );
        let loaded: Config = serde_json::from_value(raw).expect("reload saved configuration");
        assert!(!loaded.image_auto_resize());
    }

    #[test]
    fn saved_preferences_reload_from_the_layer_allowed_by_workspace_trust() {
        for (workspace_trusted, explicit_override) in
            [(true, false), (false, false), (true, true), (false, true)]
        {
            let temp = tempfile::tempdir().expect("tempdir");
            let global_dir = temp.path().join("global");
            let cwd = temp.path().join("workspace");
            let project_path = cwd.join(".pi/settings.json");
            let global_path = global_dir.join("settings.json");
            std::fs::create_dir_all(project_path.parent().expect("project parent"))
                .expect("project directory");
            std::fs::create_dir_all(&global_dir).expect("global directory");
            let project_bytes: &[u8] =
                b"{\"steering_mode\":\"one-at-a-time\",\"hide_thinking_block\":false}\n";
            let global_bytes: &[u8] =
                b"{\"compaction\":{\"enabled\":true},\"images\":{\"auto_resize\":true}}\n";
            std::fs::write(&project_path, project_bytes).expect("project settings");
            std::fs::write(&global_path, global_bytes).expect("global settings");
            // A relative override also exercises the same cwd resolution used
            // by the loader, without changing process environment variables.
            let config_override = explicit_override.then(|| PathBuf::from("custom.json"));
            let path = settings_destination(
                config_override.as_deref(),
                &global_dir,
                &cwd,
                workspace_trusted,
            );
            let expected_path = if explicit_override {
                cwd.join("custom.json")
            } else if workspace_trusted {
                project_path.clone()
            } else {
                global_path.clone()
            };
            assert_eq!(path, expected_path);
            let initial = Config::load_with_roots_and_project_trust(
                config_override.as_deref(),
                &global_dir,
                &cwd,
                workspace_trusted,
            )
            .expect("initial configuration");
            let mut handle = handle();
            let mut settings = SettingsController::new(initial, path, &handle);
            for (key, value) in [
                (SettingsKey::SteeringMode, "all"),
                (SettingsKey::FollowUpMode, "all"),
                (SettingsKey::AutoCompaction, "off"),
                (SettingsKey::HideThinking, "on"),
                (SettingsKey::AutoResizeImages, "off"),
            ] {
                settings
                    .apply(&mut handle, key, value)
                    .expect("save preference");
            }
            let reloaded = Config::load_with_roots_and_project_trust(
                config_override.as_deref(),
                &global_dir,
                &cwd,
                workspace_trusted,
            )
            .expect("reload saved preferences");
            assert_eq!(reloaded.steering_queue_mode(), QueueMode::All);
            assert_eq!(reloaded.follow_up_queue_mode(), QueueMode::All);
            assert!(!reloaded.compaction_enabled());
            assert_eq!(reloaded.hide_thinking_block, Some(true));
            assert!(!reloaded.image_auto_resize());
            if !workspace_trusted || explicit_override {
                assert_eq!(
                    std::fs::read(&project_path).expect("ignored project settings"),
                    project_bytes,
                    "saving must not touch an ignored project configuration"
                );
            }
            if workspace_trusted || explicit_override {
                assert_eq!(
                    std::fs::read(&global_path).expect("unchanged global settings"),
                    global_bytes,
                    "project and explicit saves must not touch global configuration"
                );
            }
        }
    }

    #[test]
    fn explicit_destination_preserves_unrelated_fields_and_removes_changed_aliases() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("custom.json");
        std::fs::write(
            &path,
            serde_json::json!({
                "steeringMode": "one-at-a-time", "followUpMode": "one-at-a-time",
                "hideThinkingBlock": false, "doubleEscapeAction": "tree",
                "autocompleteMaxVisible": 8,
                "images": {"autoResize": true, "blockImages": true},
                "markdown": {"spacing": "comfortable", "codeBlockIndent": 3},
                "retry": {
                    "enabled": true, "maxRetries": 9,
                    "modelFallback": true, "fallbackOn": "any",
                    "fallbackChains": {"default": ["other/model"]},
                },
                "compaction": {"enabled": true, "reserveTokens": 3210},
                "pluginOptions": {"custom": "keep me"},
            })
            .to_string(),
        )
        .expect("settings fixture");
        let config: Config = serde_json::from_str(&std::fs::read_to_string(&path).expect("read"))
            .expect("fixture config");
        let mut handle = handle();
        let mut settings = SettingsController::new(config, path.clone(), &handle);
        for (key, value) in [
            (SettingsKey::AutoRetry, "off"),
            (SettingsKey::ModelFallback, "off"),
            (SettingsKey::FallbackOn, "except-usage-limit"),
            (SettingsKey::AutoCompaction, "off"),
            (SettingsKey::SteeringMode, "all"),
            (SettingsKey::FollowUpMode, "all"),
            (SettingsKey::AutoResizeImages, "off"),
            (SettingsKey::HideThinking, "on"),
            (SettingsKey::MarkdownSpacing, "compact"),
            (SettingsKey::DoubleEscape, "fork"),
            (SettingsKey::AutocompleteRows, "15"),
        ] {
            settings
                .apply(&mut handle, key, value)
                .expect("save setting");
        }
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("saved")).expect("JSON");
        let loaded: Config = serde_json::from_value(raw.clone()).expect("no duplicate aliases");
        assert!(!loaded.retry_enabled() && !loaded.compaction_enabled());
        assert_eq!(loaded.retry_max_retries(), 9);
        assert!(!loaded.model_fallback_enabled());
        assert_eq!(loaded.retry_fallback_on(), FallbackOn::ExceptUsageLimit);
        assert!(raw["retry"].get("modelFallback").is_none());
        assert!(raw["retry"].get("fallbackOn").is_none());
        assert_eq!(loaded.compaction_reserve_tokens(), 3210);
        assert_eq!(raw["retry"]["fallbackChains"]["default"][0], "other/model");
        assert_eq!(raw["pluginOptions"]["custom"], "keep me");
        assert_eq!(raw["images"]["blockImages"], true);
        assert_eq!(raw["markdown"]["codeBlockIndent"], 3);
        assert!(!loaded.image_auto_resize());
        assert_eq!(loaded.hide_thinking_block, Some(true));
        assert_eq!(loaded.markdown_spacing(), MarkdownSpacing::Compact);
        assert_eq!(loaded.double_escape_action.as_deref(), Some("fork"));
        assert_eq!(loaded.autocomplete_max_visible, Some(15));
        assert!(!temp.path().join(".pi/settings.json").exists());
    }

    #[test]
    fn compaction_choices_are_saved_in_the_users_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let project = temp.path().join("project.json");
        let user = temp.path().join("user.json");
        let mut handle = handle();
        let mut settings = SettingsController::new(Config::default(), project.clone(), &handle)
            .with_model_path(user.clone());
        settings
            .apply(&mut handle, SettingsKey::CompactAt, "70")
            .expect("save percent");
        settings
            .apply(&mut handle, SettingsKey::AutoCompaction, "off")
            .expect("save on/off");
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&user).expect("user file"))
                .expect("JSON");
        assert_eq!(raw["compaction"]["threshold_percent"], 70);
        assert_eq!(raw["compaction"]["enabled"], false);
        assert!(!project.exists(), "the project file must stay untouched");
        assert_eq!(
            settings.snapshot(&handle).personal_path,
            user,
            "the UI saves `/compact auto` there"
        );
    }

    #[test]
    fn input_keys_suggestions_and_claude_save_to_the_users_file_and_drop_aliases() {
        let temp = tempfile::tempdir().expect("tempdir");
        let project = temp.path().join("project.json");
        let user = temp.path().join("user.json");
        std::fs::write(
            &user,
            r#"{"editorMode":"helix","promptSuggestions":true,"claudeCodeProvider":false,"pluginOptions":{"keep":1}}"#,
        )
        .expect("seed");
        let mut handle = handle();
        let mut settings = SettingsController::new(Config::default(), project.clone(), &handle)
            .with_model_path(user.clone());
        assert_eq!(
            settings.snapshot(&handle).value(SettingsKey::InputKeys),
            "normal"
        );
        assert_eq!(
            settings.snapshot(&handle).value(SettingsKey::SuggestNext),
            "off"
        );
        assert_eq!(
            settings
                .snapshot(&handle)
                .value(SettingsKey::ClaudeProvider),
            "off"
        );
        for (key, value) in [
            (SettingsKey::InputKeys, "normal"),
            (SettingsKey::SuggestNext, "off"),
            (SettingsKey::ClaudeProvider, "on"),
        ] {
            let snapshot = settings.apply(&mut handle, key, value).expect("save");
            assert_eq!(snapshot.value(key), value);
        }
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&user).expect("saved")).expect("JSON");
        let loaded: Config = serde_json::from_value(raw.clone()).expect("no duplicate aliases");
        assert_eq!(loaded.editor_mode.as_deref(), Some("default"));
        assert!(!loaded.prompt_suggestions_enabled());
        assert!(loaded.claude_code_provider_enabled());
        assert_eq!(raw["pluginOptions"]["keep"], 1);
        assert!(
            !project.exists(),
            "personal choices never go to the project file"
        );
        let snapshot = settings
            .apply(&mut handle, SettingsKey::InputKeys, "helix")
            .expect("helix");
        assert!(snapshot.helix_keys);
        assert!(
            settings
                .apply(&mut handle, SettingsKey::InputKeys, "vim")
                .is_err()
        );
    }

    #[test]
    fn the_first_start_save_writes_only_the_shown_keys_and_the_offered_mark() {
        let temp = tempfile::tempdir().expect("tempdir");
        let user = temp.path().join("user.json");
        std::fs::write(
            &user,
            r#"{"theme":"light","optionsOffered":0,"hideThinkingBlock":true}"#,
        )
        .expect("seed");
        let mut handle = handle();
        let mut settings = SettingsController::new(Config::default(), user.clone(), &handle);
        let (snapshot, error) = settings.save_first_start(
            &mut handle,
            &[
                (SettingsKey::InputKeys, "helix"),
                (SettingsKey::SuggestNext, "off"),
            ],
        );
        assert!(error.is_none());
        assert!(snapshot.helix_keys && !snapshot.suggest_next);
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&user).expect("saved")).expect("JSON");
        let loaded: Config = serde_json::from_value(raw.clone()).expect("no duplicate aliases");
        assert_eq!(
            loaded.options_offered,
            Some(super::super::options::OFFER_VERSION)
        );
        assert_eq!(loaded.editor_mode.as_deref(), Some("helix"));
        assert_eq!(loaded.prompt_suggestions, Some(false));
        assert!(
            raw.get("claude_code_provider").is_none(),
            "unshown keys stay unwritten"
        );
        assert_eq!(raw["theme"], "light");
        assert_eq!(raw["hideThinkingBlock"], true);
        assert!(raw.get("optionsOffered").is_none());
    }

    fn user_file_after_clear(
        seed: serde_json::Value,
        own_extension: bool,
    ) -> (bool, serde_json::Value) {
        let temp = tempfile::tempdir().expect("tempdir");
        let user = temp.path().join("user.json");
        std::fs::write(&user, seed.to_string()).expect("seed");
        let handle = handle();
        let mut settings = SettingsController::new(Config::default(), user.clone(), &handle);
        let cleared = settings.clear_claude_default(own_extension).expect("clear");
        let raw =
            serde_json::from_str(&std::fs::read_to_string(&user).expect("file")).expect("JSON");
        (cleared, raw)
    }

    #[test]
    fn turning_claude_off_clears_a_claude_default_in_both_spellings_and_the_prefix_form() {
        for seed in [
            serde_json::json!({"defaultProvider":"claude-code","defaultModel":"claude-opus-5-5","theme":"x"}),
            serde_json::json!({"default_provider":"claude-code","default_model":"claude-opus-5-5","theme":"x"}),
            serde_json::json!({"defaultModel":"claude-code/claude-opus-5-5","theme":"x"}),
            serde_json::json!({"default_model":"claude-code/claude-opus-5-5","theme":"x"}),
        ] {
            let (cleared, raw) = user_file_after_clear(seed.clone(), false);
            assert!(cleared, "{seed}");
            assert_eq!(
                raw,
                serde_json::json!({"theme":"x"}),
                "only the default keys go: {seed}"
            );
        }
    }

    #[test]
    fn turning_claude_off_keeps_another_providers_default_and_an_own_extensions_default() {
        let other =
            serde_json::json!({"defaultProvider":"openai","defaultModel":"gpt-x","theme":"x"});
        let (cleared, raw) = user_file_after_clear(other.clone(), false);
        assert!(!cleared);
        assert_eq!(raw, other);
        let claude =
            serde_json::json!({"defaultProvider":"claude-code","defaultModel":"claude-opus-5-5"});
        let (cleared, raw) = user_file_after_clear(claude.clone(), true);
        assert!(!cleared, "the user's own extension still provides it");
        assert_eq!(raw, claude);
        let temp = tempfile::tempdir().expect("tempdir");
        let handle = handle();
        let mut settings =
            SettingsController::new(Config::default(), temp.path().join("none.json"), &handle);
        assert!(!settings.clear_claude_default(false).expect("no file"));
        assert!(
            !temp.path().join("none.json").exists(),
            "no file, nothing written"
        );
    }

    #[test]
    fn skipping_records_only_the_offered_mark() {
        let temp = tempfile::tempdir().expect("tempdir");
        let user = temp.path().join("user.json");
        let mut handle = handle();
        let mut settings = SettingsController::new(Config::default(), user.clone(), &handle);
        let (snapshot, error) = settings.save_first_start(&mut handle, &[]);
        assert!(error.is_none());
        assert!(!snapshot.helix_keys && !snapshot.suggest_next && !snapshot.claude_provider);
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&user).expect("saved")).expect("JSON");
        assert_eq!(raw, serde_json::json!({"options_offered": 1}));
    }

    #[test]
    fn a_failed_first_start_save_keeps_the_choices_for_this_session_and_reports() {
        let temp = tempfile::tempdir().expect("tempdir");
        let blocked = temp.path().join("blocked.json");
        std::fs::create_dir(&blocked).expect("blocking directory");
        let mut handle = handle();
        let mut settings = SettingsController::new(Config::default(), blocked, &handle);
        let (snapshot, error) =
            settings.save_first_start(&mut handle, &[(SettingsKey::SuggestNext, "on")]);
        assert!(error.is_some(), "the failure is reported");
        assert!(snapshot.suggest_next, "the choice works in this session");
        assert_eq!(
            settings.config().options_offered,
            Some(1),
            "no second offer this run"
        );
    }

    #[test]
    fn a_saved_theme_is_the_next_launch_theme_and_keeps_other_settings() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("settings.json");
        std::fs::write(&path, r#"{"hideThinkingBlock": true}"#).expect("seed settings");
        let handle = handle();
        let mut settings = SettingsController::new(Config::default(), path.clone(), &handle);

        settings.save_theme("solarized").expect("save theme");

        let loaded: Config =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("saved")).expect("JSON");
        assert_eq!(loaded.theme.as_deref(), Some("solarized"));
        assert_eq!(loaded.hide_thinking_block, Some(true));
        assert_eq!(settings.config().theme.as_deref(), Some("solarized"));
    }
}
