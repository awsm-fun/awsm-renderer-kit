//! Advanced graphics (0.1.23): how the renderer draws, a switch per effect,
//! and what each costs. The core: the switches' words, the messages, what is
//! stored, and the sums behind the report. `js/graphics.js` is the twin for a
//! JS page (a test compares the words).
//!
//! The scene decides what is on. After every load the worker says which
//! switches there are and how the scene has them; the page stores and sends
//! only what somebody changed. A new scene therefore brings its own picture.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{AaDefaults, AaMode, SettingsConfig};

/// Switches by name. In a `graphics` message: only the changed ones.
pub type Switches = BTreeMap<String, bool>;

/// A switch's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwitchInfo {
    pub name: &'static str,
    pub label: &'static str,
    pub about: &'static str,
}

const fn switch(name: &'static str, label: &'static str, about: &'static str) -> SwitchInfo {
    SwitchInfo { name, label, about }
}

/// The groups of the panel and their switches.
pub const SWITCHES: &[(&str, &[SwitchInfo])] = &[
    (
        "The whole picture",
        &[
            switch("bloom", "Glow around bright things", "They bleed light into what is next to them (bloom)."),
            switch("grade", "Film colours", "The scene's own colour grade."),
            switch("haze", "Haze in the distance", "What is far away fades a little (fog)."),
            switch("beams", "Light beams in the air", "Lights light up the air itself (volumetric light). Replaces the haze."),
            switch("depth_of_field", "Blur out of focus", "What is nearer or further than the focus is blurred (depth of field)."),
            switch("reflections", "Reflections of the scene", "Smooth surfaces mirror what is around them, and not just the sky (screen-space reflections)."),
            switch("sharp_reflections", "Reflections at full resolution", "Sharper. Only matters with reflections on."),
            switch("order_free", "See-through things without an order", "Blends them without sorting them first (order-independent transparency). Nothing pops, but dense layers lose depth."),
        ],
    ),
    (
        "Shadows",
        &[
            switch("shadows", "Shadows", "From every light that casts them in the scene."),
            switch("soft_shadows", "Soft edges", "Off: hard ones, which are cheaper."),
            switch("full_shadows", "Shadows at full resolution", "Off: worked out for every fourth pixel."),
            switch("contact_shadows", "Fine contact shadows", "Tiny shadows where things touch, which shadow maps miss."),
        ],
    ),
];

/// The two switches that need the page loaded again.
pub const DRAWING_SWITCHES: [SwitchInfo; 2] = [
    switch("forward", "Forward rendering", "Lights things as it draws them. Faster for simple scenes, but without temporal anti-aliasing and reflections of the scene."),
    switch("prepass", "Depth first", "Forward only: finds out what is hidden before anything is lit. Can be faster or slower."),
];

/// Each is measured so many times, with and without in turns: a laptop gets
/// warm, and other programs draw too.
pub const MEASURE_ROUNDS: usize = 3;
/// GPU timings that don't count yet: they come back a few frames late.
pub const MEASURE_SETTLE: u32 = 8;
/// GPU timings in one measurement.
pub const MEASURE_SAMPLES: u32 = 16;
/// TAA draws a smaller picture and works out the rest: how much of the cost
/// goes by pixels.
pub const MEASURE_TAA_SCALES: [f32; 3] = [1.0, 0.67, 0.5];

/// How the renderer draws. Fixed once it runs, so the page decides before it
/// starts the worker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Drawing {
    /// The forward path; the visibility buffer otherwise.
    pub forward: bool,
    /// The forward path's depth prepass.
    pub prepass: bool,
}

impl Drawing {
    /// The address wins for one visit (`?forward`, `?visibility`,
    /// `?prepass`), then what was chosen here, then the app's own default.
    pub fn choose(
        in_url: impl Fn(&str) -> bool,
        stored_forward: Option<bool>,
        stored_prepass: Option<bool>,
        forward_by_default: bool,
    ) -> Self {
        let forward = in_url("forward")
            || (!in_url("visibility") && stored_forward.unwrap_or(forward_by_default));
        Self {
            forward,
            prepass: forward && (in_url("prepass") || stored_prepass == Some(true)),
        }
    }

    /// From a worker's own address (`worker.js?forward&prepass`), which is
    /// how a JS page hands it over.
    pub fn from_query(search: &str) -> Self {
        let has = |what: &str| {
            search
                .trim_start_matches('?')
                .split('&')
                .any(|name| name == what || name.strip_prefix(what) == Some("="))
        };
        Self {
            forward: has("forward"),
            prepass: has("forward") && has("prepass"),
        }
    }

    /// What to store when somebody sets the switch `key` ("forward" or
    /// "prepass"). Forward as it is now, too: it may come from the address,
    /// which the choice clears.
    pub fn choice(self, key: &'static str, on: bool) -> [(&'static str, bool); 2] {
        [("forward", self.forward), (key, on)]
    }

    /// For a worker's address, or any message: what [`Self::from_query`]
    /// reads.
    pub fn query(self) -> &'static str {
        match (self.forward, self.prepass) {
            (false, _) => "",
            (true, false) => "?forward",
            (true, true) => "?forward&prepass",
        }
    }

    /// `config` for this path. The forward one has no TAA: MSAA takes its
    /// place in the menu, and where TAA is a default, that of
    /// [`SettingsConfig::forward`] does (MSAA on a desktop, else Off).
    /// Everything else stays the app's.
    pub fn settings(self, config: SettingsConfig) -> SettingsConfig {
        if !self.forward {
            return config;
        }
        let mut modes = Vec::new();
        for mode in config.modes {
            let mode = if mode.is_taa() { AaMode::Msaa } else { mode };
            if !modes.contains(&mode) {
                modes.push(mode);
            }
        }
        let without = SettingsConfig::forward().defaults;
        let pick = |wanted: AaMode, instead| if wanted.is_taa() { instead } else { wanted };
        SettingsConfig {
            modes,
            defaults: AaDefaults {
                desktop: pick(config.defaults.desktop, without.desktop),
                coarse: pick(config.defaults.coarse, without.coarse),
                software: pick(config.defaults.software, without.software),
            },
            resolution: config.resolution,
        }
    }

    /// For the stats and the report.
    pub fn label(self) -> &'static str {
        match (self.forward, self.prepass) {
            (false, _) => "visibility buffer",
            (true, false) => "forward",
            (true, true) => "forward, depth first",
        }
    }
}

/// Worker → page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum GraphicsToPage {
    /// `graphics-options`, after every scene load: the switches there are, as
    /// the scene has them.
    GraphicsOptions { values: Switches },
    /// `graphics-done`: the message with that id has been dealt with, whether
    /// it worked or not.
    GraphicsDone { id: u32, error: Option<String> },
    /// `measured`.
    Measured(Measured),
}

/// Page → worker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum GraphicsToWorker {
    /// `graphics`: what differs from the scene; what is missing is as the
    /// scene has it. A newer one replaces one not applied yet.
    Graphics { id: u32, values: Switches },
    /// `measure`: times the picture as it is.
    Measure { id: u32, settle: u32, samples: u32 },
}

/// The answer to `measure`, in milliseconds per frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Measured {
    pub id: u32,
    /// The median; `None` where the browser doesn't time the GPU.
    pub gpu_ms: Option<f64>,
    pub frame_ms: f64,
    pub cpu_ms: f64,
}

impl Measured {
    /// What costs are worked out from: the GPU's own time, or the frame's
    /// length where the browser has none.
    pub fn figure(&self) -> f64 {
        self.gpu_ms.unwrap_or(self.frame_ms)
    }
}

/// The picture as set, from every time it was measured: the middle one of
/// each figure. A GPU changes its speed while that goes on, so no single time
/// stands for it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Base {
    pub gpu_ms: Option<f64>,
    pub cpu_ms: f64,
    pub frame_ms: f64,
    /// The lowest and the highest [`Measured::figure`].
    pub range: (f64, f64),
}

impl Base {
    pub fn of(all: &[Measured]) -> Self {
        let middle = |values: Vec<f64>| (!values.is_empty()).then(|| Cost::of(&values).ms);
        let each = |figure: fn(&Measured) -> f64| all.iter().map(figure).collect::<Vec<_>>();
        let figures = each(Measured::figure);
        Self {
            gpu_ms: middle(all.iter().filter_map(|one| one.gpu_ms).collect()),
            cpu_ms: middle(each(|one| one.cpu_ms)).unwrap_or_default(),
            frame_ms: middle(each(|one| one.frame_ms)).unwrap_or_default(),
            range: (
                figures.iter().copied().reduce(f64::min).unwrap_or_default(),
                figures.iter().copied().reduce(f64::max).unwrap_or_default(),
            ),
        }
    }
}

/// A figure, and half of what lies between the rounds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    pub ms: f64,
    pub error: f64,
}

impl Cost {
    /// The middle one of `rounds`.
    pub fn of(rounds: &[f64]) -> Self {
        let mut sorted = rounds.to_vec();
        sorted.sort_by(f64::total_cmp);
        let (Some(first), Some(last)) = (sorted.first(), sorted.last()) else {
            return Self::default();
        };
        Self {
            ms: sorted[sorted.len() / 2],
            error: (last - first) / 2.0,
        }
    }

    /// What a switch costs, from (as set, switched) pairs. `on`: whether it
    /// is on as set.
    pub fn of_switch(pairs: &[(f64, f64)], on: bool) -> Self {
        let each: Vec<f64> = pairs
            .iter()
            .map(|(set, switched)| if on { set - switched } else { switched - set })
            .collect();
        Self::of(&each)
    }

    /// Whether it stands out from the noise.
    pub fn is_clear(&self) -> bool {
        self.ms.abs() > self.error
    }

    pub fn signed(&self) -> String {
        let sign = if self.ms < 0.0 { '−' } else { '+' };
        format!("{sign}{:.2}", self.ms.abs())
    }
}

/// One switch in the report.
#[derive(Clone, Debug, PartialEq)]
pub struct SwitchCost {
    pub label: String,
    pub on: bool,
    pub cost: Cost,
}

/// The same picture drawn another way, in turns with the picture as set.
#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    pub label: String,
    pub cost: Cost,
    /// The picture as set, the middle one of its turns.
    pub as_set: f64,
}

/// What [`GraphicsReport::text`] is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphicsReport {
    pub title: String,
    pub about: Vec<(String, String)>,
    pub base: Base,
    pub switches: Vec<SwitchCost>,
    pub probes: Vec<Probe>,
}

impl GraphicsReport {
    /// The report, the most expensive first.
    pub fn text(&self) -> String {
        let line = |name: &str, value: &str| format!("{name:<38}{value}");
        let ms = |value: f64| format!("{value:.2} ms");
        let mut out = vec![format!("{}: what the picture costs", self.title)];
        out.extend(self.about.iter().map(|(name, value)| line(name, value)));
        out.push(String::new());
        out.push(line(
            "Everything as set, GPU",
            &self.base.gpu_ms.map_or("n/a".into(), |gpu| {
                let (low, high) = self.base.range;
                format!("{} ({low:.2} to {high:.2} along the way)", ms(gpu))
            }),
        ));
        out.push(line("CPU, render thread", &ms(self.base.cpu_ms)));
        out.push(line("From frame to frame", &ms(self.base.frame_ms)));
        if self.base.gpu_ms.is_none() {
            out.push("(This browser does not time the GPU: costs are from frame lengths, and only show when frames are late.)".into());
        }
        let mut sorted: Vec<&SwitchCost> = self.switches.iter().collect();
        sorted.sort_by(|a, b| b.cost.ms.total_cmp(&a.cost.ms));
        let (clear, lost): (Vec<_>, Vec<_>) =
            sorted.into_iter().partition(|row| row.cost.is_clear());
        let row = |row: &SwitchCost| {
            let off = if row.on {
                ""
            } else {
                "   (off; if it were on)"
            };
            let value = format!("{} ±{:.2}{off}", row.cost.signed(), row.cost.error);
            line(&format!("  {}", row.label), &value)
        };
        out.push(String::new());
        out.push(format!("Cost of each, in ms per frame (median of {MEASURE_ROUNDS} rounds, ± half of what lies between them)"));
        out.extend(clear.into_iter().map(row));
        if !lost.is_empty() {
            out.push("Too small to tell from noise".into());
            out.extend(lost.into_iter().map(row));
        }
        if !self.probes.is_empty() {
            out.push(String::new());
            out.push("The same picture, drawn another way".into());
            out.extend(self.probes.iter().map(|probe| {
                let (value, as_set) = (ms(probe.cost.ms), ms(probe.as_set));
                line(
                    &format!("  {}", probe.label),
                    &format!(
                        "{value} ±{:.2}   (as set, in turns with it: {as_set})",
                        probe.cost.error
                    ),
                )
            }));
        }
        out.join("\n")
    }
}

/// The panel's default look: every rule `:where(…)`, so any rule of the app's
/// wins. Injected once, at the start of `<head>`.
pub const GRAPHICS_CSS: &str = ":where(.settings-graphics) { width: 100%; margin-top: 8px; }
:where(.settings-graphics, .graphics > button, .graphics-report button) { font: inherit; font-size: 13px; color: #e8edf7; background: rgba(20, 30, 48, 0.85); border: 1px solid rgba(127, 209, 255, 0.35); border-radius: 8px; padding: 8px 12px; cursor: pointer; }
:where(.settings-graphics, .graphics > button, .graphics-report button):where(:hover) { border-color: #7fd1ff; }
:where(.graphics) { position: fixed; inset: 0 auto 0 0; z-index: 15; box-sizing: border-box; width: min(340px, 92vw); padding: 14px 18px 24px; overflow-y: auto; text-align: left; color: #cfe0f5; background: #0d121c; color-scheme: dark; border-right: 1px solid rgba(127, 209, 255, 0.22); font: 13px/1.4 system-ui, sans-serif; scrollbar-color: rgba(127, 209, 255, 0.35) transparent; }
:where(.graphics > .graphics-close) { float: right; width: 32px; height: 32px; padding: 0; font-size: 18px; line-height: 1; }
:where(.graphics h2) { margin: 16px 0 4px; font-size: 16px; letter-spacing: 0.05em; color: #e8edf7; }
:where(.graphics-now) { margin: 0 0 12px; color: #f1f6ff; font-variant-numeric: tabular-nums; }
:where(.graphics > .graphics-go) { width: 100%; border-color: #7fd1ff; }
:where(.graphics > .graphics-go:disabled) { opacity: 0.5; cursor: default; }
:where(.graphics-state) { margin: 8px 0; color: #9fb0cc; }
:where(.graphics-report textarea) { box-sizing: border-box; width: 100%; margin-bottom: 6px; color: #c9d7ee; background: #0b0d12; border: 1px solid rgba(127, 209, 255, 0.22); border-radius: 6px; font: 11px/1.5 ui-monospace, SFMono-Regular, Menlo, monospace; white-space: pre; }
:where(.graphics fieldset) { min-width: 0; margin: 16px 0; padding: 0; border: 0; }
:where(.graphics legend) { box-sizing: border-box; width: 100%; margin-bottom: 4px; padding: 0 0 4px; color: #7fd1ff; border-bottom: 1px solid rgba(127, 209, 255, 0.16); }
:where(.graphics label) { display: flex; align-items: flex-start; gap: 10px; padding: 5px 0; cursor: pointer; }
:where(.graphics label:has(:disabled)) { opacity: 0.5; cursor: default; }
:where(.graphics input) { flex: none; width: 16px; height: 16px; margin: 1px 0 0; accent-color: #7fd1ff; }
:where(.graphics label span) { flex: 1; }
:where(.graphics small) { display: block; font-size: 11.5px; color: #9fb0cc; }
:where(.graphics output) { white-space: nowrap; color: #7ddc9a; font-variant-numeric: tabular-nums; }
:where(.graphics.measuring form) { opacity: 0.6; pointer-events: none; }";

/// The id of the injected `<style>`.
#[cfg_attr(not(feature = "ui"), allow(dead_code))]
pub const GRAPHICS_STYLE_ID: &str = "awsm-kit-graphics-style";

#[cfg(test)]
mod tests {
    use super::*;

    const JS: &str = include_str!("../../../js/graphics.js");

    #[test]
    fn the_js_twin_has_the_same_words_and_look() {
        for (group, switches) in SWITCHES {
            assert!(JS.contains(group), "js/graphics.js lacks {group:?}");
            for row in switches.iter() {
                for text in [row.name, row.label, row.about] {
                    assert!(JS.contains(text), "js/graphics.js lacks {text:?}");
                }
            }
        }
        for row in DRAWING_SWITCHES {
            for text in [row.name, row.label, row.about] {
                assert!(JS.contains(text), "js/graphics.js lacks {text:?}");
            }
        }
        for text in [GRAPHICS_CSS, GRAPHICS_STYLE_ID] {
            assert!(JS.contains(text), "js/graphics.js lacks {text:?}");
        }
    }

    #[test]
    fn the_address_wins_then_the_choice_then_the_default() {
        let none = |_: &str| false;
        let forward = Drawing {
            forward: true,
            prepass: false,
        };
        assert_eq!(Drawing::choose(none, None, None, false), Drawing::default());
        assert_eq!(Drawing::choose(none, None, None, true), forward);
        assert_eq!(
            Drawing::choose(none, Some(false), None, true),
            Drawing::default()
        );
        assert_eq!(
            Drawing::choose(|n| n == "forward", Some(false), None, false),
            forward
        );
        assert_eq!(
            Drawing::choose(|n| n == "visibility", Some(true), Some(true), true),
            Drawing::default()
        );
        // Depth first is for forward only.
        assert_eq!(
            Drawing::choose(none, Some(false), Some(true), false),
            Drawing::default()
        );
    }

    #[test]
    fn a_workers_address() {
        let both = Drawing {
            forward: true,
            prepass: true,
        };
        assert_eq!(Drawing::from_query("?forward&prepass"), both);
        assert_eq!(Drawing::from_query("?prepass"), Drawing::default());
        assert_eq!(Drawing::from_query(""), Drawing::default());
        assert_eq!(Drawing::from_query("?forwarding"), Drawing::default());
        // Depth first, on a visit to ?forward: forward stays.
        let visit = Drawing::from_query("?forward");
        assert_eq!(
            visit.choice("prepass", true),
            [("forward", true), ("prepass", true)]
        );
        // The switch itself has the last word.
        assert_eq!(visit.choice("forward", false)[1], ("forward", false));
        for drawing in [Drawing::default(), both] {
            assert_eq!(Drawing::from_query(drawing.query()), drawing);
        }
    }

    #[test]
    fn forward_has_no_taa_and_keeps_the_apps_resolution() {
        let mut config = SettingsConfig::default();
        config.resolution.pixel_budget = 2_000_000.0;
        let forward = Drawing {
            forward: true,
            prepass: false,
        }
        .settings(config.clone());
        assert!(!forward.offers(AaMode::Taa) && forward.offers(AaMode::Msaa));
        assert_eq!(forward.resolution.pixel_budget, 2_000_000.0);
        assert_eq!(Drawing::default().settings(config.clone()), config);
    }

    #[test]
    fn forward_keeps_what_the_app_chose_apart_from_taa() {
        let forward = Drawing {
            forward: true,
            prepass: false,
        };
        // The kit's own defaults become the kit's own for forward.
        let plain = forward.settings(SettingsConfig::default());
        assert_eq!(plain, SettingsConfig::forward());
        // A phone with MSAA stays one, and one with TAA goes without.
        let mut config = SettingsConfig::default();
        config.defaults.desktop = AaMode::TaaQuality;
        config.defaults.coarse = AaMode::Msaa;
        let kept = forward.settings(config.clone()).defaults;
        assert_eq!((kept.desktop, kept.coarse), (AaMode::Msaa, AaMode::Msaa));
        config.defaults.coarse = AaMode::TaaBalanced;
        assert_eq!(
            forward.settings(config.clone()).defaults.coarse,
            AaMode::Off
        );
        // A menu of the app's own, in its order.
        config.modes = vec![AaMode::Taa, AaMode::TaaQuality, AaMode::Off];
        assert_eq!(forward.settings(config).modes, [AaMode::Msaa, AaMode::Off]);
    }

    #[test]
    fn the_total_is_the_middle_one_not_the_first() {
        let all = [18.0, 7.0, 7.5, 7.2, 7.1].map(|gpu| Measured {
            gpu_ms: Some(gpu),
            cpu_ms: 1.0,
            frame_ms: 16.7,
            ..Default::default()
        });
        let base = Base::of(&all);
        assert_eq!((base.gpu_ms, base.range), (Some(7.2), (7.0, 18.0)));
        assert_eq!((base.cpu_ms, base.frame_ms), (1.0, 16.7));
        // Where the GPU is not timed.
        let untimed = [20.0, 16.0].map(|frame_ms| Measured {
            frame_ms,
            ..Default::default()
        });
        let base = Base::of(&untimed);
        assert_eq!((base.gpu_ms, base.range), (None, (16.0, 20.0)));
    }

    #[test]
    fn the_messages_are_the_js_pages_objects() {
        let text = r#"{"type":"graphics","id":3,"values":{"bloom":true}}"#;
        let message: GraphicsToWorker = serde_json::from_str(text).unwrap();
        let values = Switches::from([("bloom".to_string(), true)]);
        assert_eq!(message, GraphicsToWorker::Graphics { id: 3, values });
        let measured = GraphicsToPage::Measured(Measured {
            id: 4,
            gpu_ms: Some(1.5),
            ..Default::default()
        });
        let json = serde_json::to_value(&measured).unwrap();
        assert_eq!(
            (&json["type"], &json["gpuMs"]),
            (&"measured".into(), &1.5.into())
        );
    }

    #[test]
    fn a_cost_is_the_middle_round() {
        let pairs = [(10.0, 8.0), (12.0, 7.0), (10.0, 9.0)];
        assert_eq!(
            Cost::of_switch(&pairs, true),
            Cost {
                ms: 2.0,
                error: 2.0
            }
        );
        assert_eq!(Cost::of_switch(&pairs, false).ms, -2.0);
    }

    #[test]
    fn the_report_has_the_most_expensive_first_and_noise_apart() {
        let row = |label: &str, on, ms, error| SwitchCost {
            label: label.into(),
            on,
            cost: Cost { ms, error },
        };
        let text = GraphicsReport {
            title: "Game".into(),
            base: Base {
                gpu_ms: Some(9.0),
                range: (8.5, 12.0),
                ..Default::default()
            },
            probes: vec![Probe {
                label: "Half as wide".into(),
                cost: Cost {
                    ms: 3.0,
                    error: 0.1,
                },
                as_set: 8.9,
            }],
            switches: vec![
                row("Shadows", true, 0.2, 0.1),
                row("Haze", true, 2.6, 3.0),
                row("Beams", false, 4.0, 0.5),
            ],
            ..Default::default()
        }
        .text();
        let at = |word: &str| text.find(word).unwrap();
        assert!(
            at("Beams") < at("Shadows") && at("Shadows") < at("noise") && at("noise") < at("Haze"),
            "{text}"
        );
        assert!(text.contains("+4.00 ±0.50   (off"), "{text}");
        let total = "9.00 ms (8.50 to 12.00 along the way)";
        let probe = "3.00 ms ±0.10   (as set, in turns with it: 8.90 ms)";
        assert!(text.contains(total) && text.contains(probe), "{text}");
    }
}
