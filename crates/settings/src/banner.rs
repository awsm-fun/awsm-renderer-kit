//! The auto-tuner's default word to the player (0.1.9): the words and the
//! default look of the banner the `ui` feature's [`crate::SettingsPanel`]
//! shows (and `js/tune-banner.js`, its twin, with the same text: a test
//! checks) when the app does not handle the tuner's struggling or advice
//! itself. Core, so the words are plain data an app can change.

use crate::{Advice, ResolutionPolicy};

/// The banner's words. `{scale}` and `{suggested}` in `slow_text` are
/// percentages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TuneBannerUi {
    /// Every lever at its floor, still under 60 fps (points at Settings).
    pub struggling_text: String,
    /// The user's own resolution is too heavy for 60 fps (offers Auto).
    pub slow_text: String,
    pub settings_label: String,
    pub auto_label: String,
    pub dismiss_label: String,
}

impl Default for TuneBannerUi {
    fn default() -> Self {
        Self {
            struggling_text: "This device can't hold a steady 60 fps here, even at the lowest \
                              resolution. A lighter anti-aliasing mode in Settings may help."
                .into(),
            slow_text: "Your resolution ({scale}%) is too heavy for a steady 60 fps here; about \
                        {suggested}% fits."
                .into(),
            settings_label: "Settings".into(),
            auto_label: "Use Auto".into(),
            dismiss_label: "Dismiss".into(),
        }
    }
}

impl TuneBannerUi {
    /// The text for the struggling banner, or (with the advice) the slow one.
    pub fn text(&self, advice: Option<&Advice>) -> String {
        match advice {
            None => self.struggling_text.clone(),
            Some(advice) => self
                .slow_text
                .replace(
                    "{scale}",
                    &ResolutionPolicy::percent(advice.scale).to_string(),
                )
                .replace(
                    "{suggested}",
                    &ResolutionPolicy::percent(advice.suggested).to_string(),
                ),
        }
    }
}

/// The banner's default look: every rule `:where(…)`, zero specificity, so
/// any rule of the app's wins. Injected once, at the start of `<head>`.
pub const TUNE_BANNER_CSS: &str = ":where(.tune-banner) { position: fixed; left: 50%; bottom: 16px; transform: translateX(-50%); box-sizing: border-box; max-width: min(92vw, 36rem); display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem 1rem; padding: 0.75rem 1rem; border-radius: 0.6rem; background: rgba(18, 18, 22, 0.92); color: #f4f4f5; font: 14px/1.4 system-ui, sans-serif; box-shadow: 0 0.4rem 1.4rem rgba(0, 0, 0, 0.35); }
:where(.tune-banner-text) { margin: 0; flex: 1 1 16rem; }
:where(.tune-banner-actions) { display: flex; gap: 0.5rem; margin-left: auto; }
:where(.tune-banner-action, .tune-banner-dismiss) { font: inherit; padding: 0.35rem 0.8rem; border-radius: 0.4rem; border: 1px solid rgba(255, 255, 255, 0.3); background: transparent; color: inherit; cursor: pointer; }
:where(.tune-banner-action) { background: #f4f4f5; border-color: #f4f4f5; color: #18181b; }";

/// The id of the injected `<style>`.
#[cfg_attr(not(feature = "ui"), allow(dead_code))]
pub const TUNE_BANNER_STYLE_ID: &str = "awsm-kit-tune-banner-style";

/// The session key that keeps the banner to once a session (this tab).
#[cfg_attr(not(feature = "ui"), allow(dead_code))]
pub const TUNE_BANNER_SESSION_KEY: &str = "awsm-renderer-kit:tune-banner";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AdviceKind;

    const JS: &str = include_str!("../../../js/tune-banner.js");
    const JS_TUNE: &str = include_str!("../../../js/tune.js");

    #[test]
    fn the_js_twin_has_the_same_words_and_look() {
        let ui = TuneBannerUi::default();
        for text in [
            ui.struggling_text.as_str(),
            ui.slow_text.as_str(),
            ui.settings_label.as_str(),
            ui.auto_label.as_str(),
            ui.dismiss_label.as_str(),
            TUNE_BANNER_CSS,
            TUNE_BANNER_STYLE_ID,
        ] {
            assert!(JS.contains(text), "js/tune-banner.js lacks {text:?}");
        }
        assert!(JS_TUNE.contains(TUNE_BANNER_SESSION_KEY));
    }

    #[test]
    fn slow_text_fills_in_the_percentages() {
        let advice = Advice {
            kind: AdviceKind::Slow,
            scale: 1.4,
            suggested: 1.1,
        };
        assert_eq!(
            TuneBannerUi::default().text(Some(&advice)),
            "Your resolution (140%) is too heavy for a steady 60 fps here; about 110% fits."
        );
    }
}
