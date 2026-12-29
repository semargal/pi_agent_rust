//! The first-start options screen: which optional features to offer, what
//! the user chose, and what to do after a Claude Code switch. Decisions only;
//! the model draws the screen and the driver writes the settings.
//!
//! Free, harmless features stay on without a question. The three optional
//! ones default to off and are offered once.

use super::settings::SettingsKey;

/// Bumped when a later release has new options to offer. A user who saw an
/// older version is offered only what they have not decided yet.
pub const OFFER_VERSION: u32 = 1;

/// One optional feature on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionKey {
    InputKeys,
    SuggestNext,
    ClaudeSubscription,
}

impl OptionKey {
    /// The setting this row writes.
    pub const fn setting(self) -> SettingsKey {
        match self {
            Self::InputKeys => SettingsKey::InputKeys,
            Self::SuggestNext => SettingsKey::SuggestNext,
            Self::ClaudeSubscription => SettingsKey::ClaudeProvider,
        }
    }

    /// `(off, on)` display words.
    const fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::InputKeys => ("Normal", "Helix"),
            Self::SuggestNext | Self::ClaudeSubscription => ("Off", "On"),
        }
    }

    /// `(off, on)` values of the setting.
    const fn values(self) -> (&'static str, &'static str) {
        match self {
            Self::InputKeys => ("normal", "helix"),
            Self::SuggestNext | Self::ClaudeSubscription => ("off", "on"),
        }
    }
}

/// What is already known about the user's configuration and machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Known {
    /// `editor_mode` has a value in any layer.
    pub input_keys_set: bool,
    /// `prompt_suggestions` has a value in any layer.
    pub suggestions_set: bool,
    /// `claude_code_provider` has a value, or the user's own extension
    /// already registers the provider.
    pub claude_set: bool,
    /// The `claude` CLI is installed.
    pub claude_found: bool,
}

/// One row with its current choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub key: OptionKey,
    pub on: bool,
}

/// The rows the screen shows and what the user picked so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    rows: Vec<Row>,
}

/// The rows to offer, or `None` when there is nothing to ask: the screen was
/// shown before, or every setting already has a value.
pub fn plan(known: &Known, offered: Option<u32>) -> Option<Offer> {
    if offered.unwrap_or(0) >= OFFER_VERSION {
        return None;
    }
    let rows: Vec<Row> = [
        (OptionKey::InputKeys, !known.input_keys_set),
        (OptionKey::SuggestNext, !known.suggestions_set),
        (
            OptionKey::ClaudeSubscription,
            !known.claude_set && known.claude_found,
        ),
    ]
    .into_iter()
    .filter_map(|(key, wanted)| wanted.then_some(Row { key, on: false }))
    .collect();
    (!rows.is_empty()).then_some(Offer { rows })
}

/// How this run was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// `--no-session`: an ephemeral run writes nothing, so nothing is asked.
    pub ephemeral: bool,
    /// A prompt or file came from the command line.
    pub has_initial_prompt: bool,
}

/// `plan`, but only for a run that may show a screen. Print, RPC, ACP and
/// non-tty modes never reach the interactive stack, so they are excluded
/// before this is called.
pub fn plan_for_run(known: &Known, offered: Option<u32>, run: &Run) -> Option<Offer> {
    if run.ephemeral || run.has_initial_prompt {
        return None;
    }
    plan(known, offered)
}

impl Offer {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Flip one row. An index past the end does nothing.
    pub fn toggle(&mut self, index: usize) {
        if let Some(row) = self.rows.get_mut(index) {
            row.on = !row.on;
        }
    }

    /// Set one row to its first (`false`) or second (`true`) choice.
    pub fn set(&mut self, index: usize, on: bool) {
        if let Some(row) = self.rows.get_mut(index) {
            row.on = on;
        }
    }

    /// The row as shown: the chosen word in brackets.
    pub fn line(&self, index: usize) -> String {
        let Some(row) = self.rows.get(index) else {
            return String::new();
        };
        let (off, on) = row.key.words();
        let label = row.key.setting().label();
        if row.on {
            format!("{label}: {off} [{on}]")
        } else {
            format!("{label}: [{off}] {on}")
        }
    }

    /// The settings to save, one `(key, value)` for each shown row.
    pub fn choices(&self) -> Vec<(SettingsKey, &'static str)> {
        self.rows
            .iter()
            .map(|row| {
                let (off, on) = row.key.values();
                (row.key.setting(), if row.on { on } else { off })
            })
            .collect()
    }
}

/// What the driver does after the Claude Code setting changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeFollowUp {
    /// Reload the session now so the provider appears.
    pub reload: bool,
    /// The line to show the user.
    pub message: String,
}

/// `problem` names what is missing on this machine (from detection);
/// `can_reload` says whether a reload is safe and loses nothing.
pub fn claude_follow_up(on: bool, problem: Option<&str>, can_reload: bool) -> ClaudeFollowUp {
    let (reload, message) = match (on, problem, can_reload) {
        (false, ..) => (
            false,
            String::from("Claude Code provider is off. It unloads on /reload or restart."),
        ),
        (true, Some(problem), _) => (
            false,
            format!(
                "Claude Code provider is on, but it cannot start yet. {problem} Then run /reload or restart."
            ),
        ),
        (true, None, true) => (
            true,
            String::from("Claude Code provider is on. Reloading ..."),
        ),
        (true, None, false) => (
            false,
            String::from("Claude Code provider is on. Restart to use it."),
        ),
    };
    ClaudeFollowUp { reload, message }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nothing_set() -> Known {
        Known {
            claude_found: true,
            ..Known::default()
        }
    }

    fn keys(offer: &Offer) -> Vec<OptionKey> {
        offer.rows().iter().map(|row| row.key).collect()
    }

    #[test]
    fn a_fresh_user_with_claude_sees_all_three_rows_off() {
        let offer = plan(&nothing_set(), None).expect("offer");
        assert_eq!(
            keys(&offer),
            [
                OptionKey::InputKeys,
                OptionKey::SuggestNext,
                OptionKey::ClaudeSubscription
            ]
        );
        assert!(offer.rows().iter().all(|row| !row.on), "defaults are off");
        assert_eq!(
            offer.choices(),
            [
                (SettingsKey::InputKeys, "normal"),
                (SettingsKey::SuggestNext, "off"),
                (SettingsKey::ClaudeProvider, "off"),
            ]
        );
    }

    #[test]
    fn the_claude_row_is_hidden_without_claude_and_when_already_set_up() {
        let offer = plan(&Known::default(), None).expect("offer");
        assert_eq!(keys(&offer), [OptionKey::InputKeys, OptionKey::SuggestNext]);
        let set_up = Known {
            claude_set: true,
            ..nothing_set()
        };
        let offer = plan(&set_up, None).expect("offer");
        assert_eq!(keys(&offer), [OptionKey::InputKeys, OptionKey::SuggestNext]);
    }

    #[test]
    fn a_row_whose_setting_has_a_value_is_not_shown() {
        let known = Known {
            input_keys_set: true,
            ..nothing_set()
        };
        assert_eq!(
            keys(&plan(&known, None).unwrap()),
            [OptionKey::SuggestNext, OptionKey::ClaudeSubscription]
        );
        let known = Known {
            suggestions_set: true,
            ..nothing_set()
        };
        assert_eq!(
            keys(&plan(&known, None).unwrap()),
            [OptionKey::InputKeys, OptionKey::ClaudeSubscription]
        );
    }

    #[test]
    fn no_rows_left_means_no_screen() {
        let all = Known {
            input_keys_set: true,
            suggestions_set: true,
            claude_set: true,
            claude_found: true,
        };
        assert_eq!(plan(&all, None), None);
        let no_claude = Known {
            claude_found: false,
            ..all
        };
        assert_eq!(plan(&no_claude, None), None);
        let only_claude_left = Known {
            claude_set: false,
            claude_found: false,
            ..all
        };
        assert_eq!(
            plan(&only_claude_left, None),
            None,
            "hidden row leaves nothing to ask"
        );
    }

    #[test]
    fn a_screen_shown_before_is_not_shown_again_but_a_newer_version_is() {
        assert_eq!(plan(&nothing_set(), Some(OFFER_VERSION)), None);
        assert_eq!(plan(&nothing_set(), Some(OFFER_VERSION + 1)), None);
        assert!(plan(&nothing_set(), Some(0)).is_some());
    }

    #[test]
    fn an_ephemeral_run_or_a_command_line_prompt_gets_no_screen() {
        let plain = Run {
            ephemeral: false,
            has_initial_prompt: false,
        };
        assert!(plan_for_run(&nothing_set(), None, &plain).is_some());
        let ephemeral = Run {
            ephemeral: true,
            ..plain
        };
        assert_eq!(plan_for_run(&nothing_set(), None, &ephemeral), None);
        let prompted = Run {
            has_initial_prompt: true,
            ..plain
        };
        assert_eq!(plan_for_run(&nothing_set(), None, &prompted), None);
        assert_eq!(
            plan_for_run(&nothing_set(), Some(OFFER_VERSION), &plain),
            None
        );
    }

    #[test]
    fn toggling_changes_the_line_and_the_choice() {
        let mut offer = plan(&nothing_set(), None).unwrap();
        assert_eq!(offer.line(0), "Input keys: [Normal] Helix");
        assert_eq!(offer.line(1), "Suggest next message: [Off] On");
        offer.toggle(0);
        offer.toggle(2);
        assert_eq!(offer.line(0), "Input keys: Normal [Helix]");
        assert_eq!(offer.line(2), "Claude subscription: Off [On]");
        assert_eq!(
            offer.choices(),
            [
                (SettingsKey::InputKeys, "helix"),
                (SettingsKey::SuggestNext, "off"),
                (SettingsKey::ClaudeProvider, "on"),
            ]
        );
        offer.set(0, false);
        offer.toggle(99);
        assert_eq!(offer.choices()[0], (SettingsKey::InputKeys, "normal"));
        assert_eq!(offer.line(99), "");
    }

    #[test]
    fn every_row_fits_a_40_column_screen_with_its_marker() {
        let mut offer = plan(&nothing_set(), None).unwrap();
        for index in 0..3 {
            for _ in 0..2 {
                assert!(
                    2 + offer.line(index).chars().count() <= 40,
                    "{}",
                    offer.line(index)
                );
                offer.toggle(index);
            }
        }
    }

    #[test]
    fn claude_follow_up_reloads_only_when_ready_and_safe() {
        let ready = claude_follow_up(true, None, true);
        assert!(ready.reload);
        let unsaved = claude_follow_up(true, None, false);
        assert!(!unsaved.reload);
        assert!(unsaved.message.contains("Restart"));
        let missing = claude_follow_up(true, Some("`node` is not on PATH. Install Node.js."), true);
        assert!(!missing.reload, "nothing to reload to");
        assert!(missing.message.contains("Install Node.js."));
        let off = claude_follow_up(false, None, true);
        assert!(!off.reload && off.message.contains("off"));
    }
}
