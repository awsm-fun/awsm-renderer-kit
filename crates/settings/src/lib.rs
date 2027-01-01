//! Graphics settings shared by awsm-renderer apps.
//!
//! - **Core** (no features, unit-tested natively): the anti-aliasing modes
//!   ([`AaMode`], seven with TAA), their defaults per device class
//!   ([`AaDefaults`]), the resolution policy ([`ResolutionPolicy`],
//!   [`ResolutionState`]), the legacy-key migration, and the protocol
//!   between the page and the render worker ([`SettingsToPage`],
//!   [`SettingsToWorker`]), and the resolution auto-tuner's policy
//!   ([`TunePolicy`]: which lever to move, how far, when), and Advanced
//!   graphics' words, messages and report ([`Drawing`], [`SWITCHES`],
//!   [`GraphicsReport`]).
//! - **`renderer`** (worker side): [`AaMode::to_anti_aliasing`],
//!   [`apply_anti_aliasing`] (the "compiling pipelines" flow),
//!   [`apply_taa_scale`] (the auto-tuner's TAA lever), [`probe_gpu`], and
//!   for Advanced graphics [`SceneGraphics`] and [`Measuring`].
//! - **`scene`**: [`scene_anti_aliasing`], so a scene load keeps the app's
//!   mode.
//! - **`web`** (page side): [`SettingsStore`] (localStorage, `?reset`,
//!   `?aa=`), [`observe_canvas`], and [`fullscreen`] (the page's
//!   Fullscreen button and F key).
//! - **`ui`**: [`SettingsPanel`], the web-sys settings modal, compile
//!   overlay and reduced-quality notice, and the auto-tuner on it
//!   ([`SettingsPanel::auto_tune`]), with its default banner
//!   ([`TuneBannerUi`]), and [`GraphicsPanel`], the Advanced graphics
//!   panel. The JS twin for pages without Rust is `js/settings.js` (and
//!   `js/tune.js`, `js/tune-banner.js`, `js/graphics.js`) in the kit repo.

mod aa;
mod banner;
mod config;
mod graphics;
mod protocol;
mod resolution;
mod tune;

#[cfg(feature = "renderer")]
mod graphics_worker;

#[cfg(feature = "ui")]
mod graphics_ui;

#[cfg(feature = "renderer")]
mod worker;

#[cfg(feature = "scene")]
mod scene;

#[cfg(feature = "web")]
mod store;

#[cfg(feature = "ui")]
mod ui;

pub use aa::{
    density_default, migrate_legacy_aa, retune_target, AaDefaults, AaMode, AaModeInfo, DeviceClass,
    RetuneLever, UPSCALE_MIN_DPR,
};
pub use banner::{TuneBannerUi, TUNE_BANNER_CSS};
pub use config::{show_quality_notice, AaSource, SettingsConfig};
pub use graphics::{
    Base, Cost, Drawing, GraphicsReport, GraphicsToPage, GraphicsToWorker, Measured, Probe,
    SwitchCost, SwitchInfo, Switches, DRAWING_SWITCHES, GRAPHICS_CSS, MEASURE_ROUNDS,
    MEASURE_SAMPLES, MEASURE_SETTLE, MEASURE_TAA_SCALES, SWITCHES,
};
pub use protocol::{
    GpuInfo, InitSettings, SettingsOptions, SettingsToPage, SettingsToWorker, KIT_VERSION,
};
pub use resolution::{ResolutionPolicy, ResolutionState, USER_SCALE_GROWTH};
pub use tune::{
    frame_budget, frame_interval, Advice, AdviceKind, Struggle, TuneContext, TuneOutcome,
    TunePolicy, TuneSummary, TuneView,
};

#[cfg(feature = "renderer")]
pub use graphics_worker::{Measuring, SceneGraphics};

#[cfg(feature = "renderer")]
pub use worker::{
    apply_anti_aliasing, apply_taa_scale, post_to_page, probe_gpu, probe_gpu_with_power_preference,
    AaCompileEvent,
};

#[cfg(feature = "scene")]
pub use scene::scene_anti_aliasing;

#[cfg(feature = "web")]
pub use store::{observe_canvas, CanvasSize, SettingsStore};

/// The page's Fullscreen button and F key ([`fullscreen::install`]).
#[cfg(feature = "web")]
pub use awsm_renderer_kit_web::fullscreen;

#[cfg(feature = "ui")]
pub use graphics_ui::{GraphicsHooks, GraphicsPanel};

#[cfg(feature = "ui")]
pub use ui::{
    AutoTuneHooks, SettingsHooks, SettingsPanel, SettingsUi, INPUT_IDLE_MS, PLAY_RATIO_TTL_MS,
    START_KEY, START_SAVE_MS,
};
