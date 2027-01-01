//! The worker side of Advanced graphics: the scene's switches, applying them
//! to the renderer, and timing the picture.

use awsm_renderer::features::{OpaquePath, RendererFeatures};
use awsm_renderer::lights::LightKey;
use awsm_renderer::post_process::{AtmosphereMode, ColorGrade, PostProcessing};
use awsm_renderer::shadows::{LightShadowHardness, ShadowMaskResolution, ShadowsConfig};
use awsm_renderer::transparency::Transparency;
use awsm_renderer::AwsmRenderer;
use wasm_bindgen::{JsCast, JsValue};

use crate::{Drawing, GraphicsToWorker, Measured, Switches};

impl Drawing {
    /// Of the worker this runs in, from its own address.
    pub fn of_worker() -> Self {
        js_sys::global()
            .dyn_into::<web_sys::WorkerGlobalScope>()
            .map(|scope| Self::from_query(&scope.location().search()))
            .unwrap_or_default()
    }

    /// Sets the path in the app's own `features`:
    /// `AwsmRendererBuilder::with_features(drawing.features(Default::default()))`.
    pub fn features(self, features: RendererFeatures) -> RendererFeatures {
        RendererFeatures {
            opaque_path: if self.forward {
                OpaquePath::Forward
            } else {
                OpaquePath::Visibility
            },
            // Only means something on the forward path.
            forward_depth_prepass: self.prepass,
            ..features
        }
    }
}

impl GraphicsToWorker {
    /// `None` for a message that is not one of these, `Some(Err)` when it is
    /// but does not parse.
    pub fn from_js(value: &JsValue) -> Option<Result<Self, String>> {
        let kind = awsm_renderer_kit_web::message::message_type(value)?;
        ["graphics", "measure"]
            .contains(&kind.as_str())
            .then(|| awsm_renderer_kit_web::message::from_js(value.clone()))
    }
}

/// What the scene has, or what is wanted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Picture {
    shadows: bool,
    soft_shadows: bool,
    full_shadows: bool,
    contact_shadows: bool,
    bloom: bool,
    grade: bool,
    haze: bool,
    beams: bool,
    depth_of_field: bool,
    reflections: bool,
    sharp_reflections: bool,
    order_free: bool,
}

impl Picture {
    fn each(&mut self) -> [(&'static str, &mut bool); 12] {
        [
            ("shadows", &mut self.shadows),
            ("soft_shadows", &mut self.soft_shadows),
            ("full_shadows", &mut self.full_shadows),
            ("contact_shadows", &mut self.contact_shadows),
            ("bloom", &mut self.bloom),
            ("grade", &mut self.grade),
            ("haze", &mut self.haze),
            ("beams", &mut self.beams),
            ("depth_of_field", &mut self.depth_of_field),
            ("reflections", &mut self.reflections),
            ("sharp_reflections", &mut self.sharp_reflections),
            ("order_free", &mut self.order_free),
        ]
    }
}

/// The loaded scene's switches. Make one right after every load, while
/// everything still is as the scene has it, and post
/// `GraphicsToPage::GraphicsOptions { values: graphics.options() }`. An app
/// with switches of its own adds them to those values, and reads them from
/// the same `graphics` message.
#[derive(Default)]
pub struct SceneGraphics {
    has: Picture,
    scene: Picture,
    now: Picture,
    /// The lights that cast shadows in the scene, and how hard they are.
    casters: Vec<(LightKey, LightShadowHardness)>,
    post: PostProcessing,
    shadows: ShadowsConfig,
    /// The last `apply` stopped half way: what is on is not known.
    unsure: bool,
}

impl SceneGraphics {
    /// `lights`: the scene's (`LoadedScene::lights`). One the app makes or
    /// changes itself stays out of them.
    pub fn new(renderer: &AwsmRenderer, lights: &[LightKey]) -> Self {
        let casters: Vec<_> = lights
            .iter()
            .filter_map(|key| {
                let shadow = renderer.light_shadow_params(*key)?;
                shadow.cast.then_some((*key, shadow.hardness))
            })
            .collect();
        let post = renderer.post_processing.clone();
        let shadows = renderer.shadows_config().clone();
        // The forward path has no reflections of the scene, and none of the
        // shadows' screen-space parts.
        let visibility = !renderer.features.opaque_path.is_forward();
        let neutral = ColorGrade {
            enabled: post.grade.enabled,
            ..Default::default()
        };
        let has = Picture {
            shadows: !casters.is_empty(),
            soft_shadows: !casters.is_empty(),
            full_shadows: visibility && !casters.is_empty(),
            contact_shadows: visibility && !casters.is_empty(),
            bloom: true,
            // One that changes nothing is none.
            grade: post.grade != neutral,
            haze: true,
            beams: !lights.is_empty(),
            depth_of_field: true,
            reflections: visibility,
            sharp_reflections: visibility,
            order_free: true,
        };
        let scene = Picture {
            shadows: !casters.is_empty(),
            soft_shadows: casters
                .iter()
                .any(|(_, hardness)| *hardness != LightShadowHardness::Hard),
            full_shadows: shadows.mask_resolution == ShadowMaskResolution::Full,
            contact_shadows: shadows.sscs_enabled,
            bloom: post.bloom,
            grade: post.grade.enabled,
            haze: post.atmosphere.mode == AtmosphereMode::Fog,
            beams: post.atmosphere.mode == AtmosphereMode::Volumetric,
            depth_of_field: post.dof,
            reflections: post.ssr.enabled,
            sharp_reflections: post.ssr.resolution_scale >= 1.0,
            order_free: renderer.transparency() == Transparency::WeightedBlended,
        };
        Self {
            has,
            scene,
            now: scene,
            casters,
            post,
            shadows,
            unsure: false,
        }
    }

    /// The switches there are, as the scene has them.
    pub fn options(&self) -> Switches {
        let (mut has, mut scene) = (self.has, self.scene);
        has.each()
            .into_iter()
            .zip(scene.each())
            .filter(|((_, has), _)| **has)
            .map(|(_, (name, on))| (name.to_string(), *on))
            .collect()
    }

    fn wanted(&self, values: &Switches) -> Picture {
        let (mut has, mut want) = (self.has, self.scene);
        for ((name, has), (_, on)) in has.each().into_iter().zip(want.each()) {
            if *has {
                *on = values.get(name).copied().unwrap_or(*on);
            }
        }
        want
    }

    fn post_for(&self, want: &Picture) -> PostProcessing {
        let mut post = self.post.clone();
        post.bloom = want.bloom;
        post.grade.enabled = want.grade;
        post.dof = want.depth_of_field;
        // Light beams are a haze of their own, in the place of the plain one.
        post.atmosphere.mode = match (want.beams, want.haze) {
            (true, _) => AtmosphereMode::Volumetric,
            (false, true) => AtmosphereMode::Fog,
            (false, false) => AtmosphereMode::Off,
        };
        if want.beams && !self.scene.beams {
            post.atmosphere.volumetric_temporal = true; // grainy without
        }
        post.ssr.enabled = want.reflections;
        if want.sharp_reflections != self.scene.sharp_reflections {
            post.ssr.resolution_scale = if want.sharp_reflections { 1.0 } else { 0.5 };
        }
        post
    }

    fn shadows_for(&self, want: &Picture) -> ShadowsConfig {
        let mut shadows = self.shadows.clone();
        shadows.sscs_enabled = want.contact_shadows;
        if want.full_shadows != self.scene.full_shadows {
            shadows.mask_resolution = if want.full_shadows {
                ShadowMaskResolution::Full
            } else {
                ShadowMaskResolution::Half
            };
        }
        shadows
    }

    /// Makes the picture as a `graphics` message says. It can compile
    /// pipelines: the caller draws no frames meanwhile, as with
    /// [`crate::apply_anti_aliasing`]. After an error the next call tries
    /// everything again.
    pub async fn apply(
        &mut self,
        renderer: &mut AwsmRenderer,
        values: &Switches,
    ) -> Result<(), String> {
        let want = self.wanted(values);
        if want == self.now && !self.unsure {
            return Ok(());
        }
        self.unsure = true;
        for (light, hardness) in &self.casters {
            let scene_is_soft = self.scene.soft_shadows;
            // The renderer puts the shadow of a light that is switched off
            // aside, out of reach. The app may have hidden this one: on for a
            // moment, so that it is right when it comes back.
            let hidden = !renderer.light_enabled(*light);
            if hidden {
                renderer.set_light_enabled(*light, true);
            }
            // The only error is a light that is gone: nothing left to change.
            let _ = renderer.update_light_shadow(*light, |shadow| {
                shadow.cast = want.shadows;
                shadow.hardness = match (want.soft_shadows, hardness) {
                    (false, _) => LightShadowHardness::Hard,
                    (true, LightShadowHardness::Hard) if !scene_is_soft => {
                        LightShadowHardness::Soft
                    }
                    (true, as_in_scene) => *as_in_scene,
                };
            });
            if hidden {
                renderer.set_light_enabled(*light, false);
            }
        }
        renderer
            .set_post_processing(self.post_for(&want))
            .await
            .map_err(|err| format!("post-processing: {err}"))?;
        renderer
            .set_transparency(if want.order_free {
                Transparency::WeightedBlended
            } else {
                Transparency::Sorted
            })
            .await
            .map_err(|err| format!("transparency: {err}"))?;
        let shadows = self.shadows_for(&want);
        if shadows != *renderer.shadows_config() {
            renderer.set_shadows_config(shadows);
        }
        // Contact shadows are part of the materials' shaders, and those only
        // compile here.
        renderer
            .commit_load(|_| {})
            .await
            .map_err(|err| format!("pipelines: {err}"))?;
        self.now = want;
        self.unsure = false;
        Ok(())
    }
}

/// Without a GPU timing for so many frames there won't be one: this browser
/// has none.
const PATIENCE: u32 = 90;

/// A `measure` message being worked on: times the picture as it is now. The
/// timings come back a few frames late, and temporal effects take a few
/// frames to settle, so the first ones don't count. The renderer needs GPU
/// timing on (`awsm_renderer_stats::stats_logging`).
pub struct Measuring {
    id: u32,
    settle: u64,
    samples: usize,
    /// The count of GPU timings from which on they count.
    from: Option<u64>,
    seen: u64,
    frames_since_new: u32,
    started_ms: Option<f64>,
    frames: u32,
    cpu_ms: f64,
    /// Of each frame: one hitch would spoil a mean, but not the median.
    gpu_ms: Vec<f64>,
}

impl Measuring {
    pub fn new(id: u32, settle: u32, samples: u32) -> Self {
        Self {
            id,
            settle: u64::from(settle),
            samples: samples.max(1) as usize,
            from: None,
            seen: 0,
            frames_since_new: 0,
            started_ms: None,
            frames: 0,
            cpu_ms: 0.0,
            gpu_ms: Vec::new(),
        }
    }

    /// Call it after each frame: `frame_ms` is its `requestAnimationFrame`
    /// time, `cpu_ms` what drawing it took here. Gives the answer once there
    /// are enough frames.
    pub fn frame(&mut self, frame_ms: f64, cpu_ms: f64) -> Option<Measured> {
        let timing = awsm_renderer::profiling::gpu_frame_timing();
        let count = timing.map_or(0, |timing| timing.count);
        let from = *self.from.get_or_insert(count + self.settle);
        let new = count != self.seen;
        self.seen = count;
        self.frames_since_new = if new { 0 } else { self.frames_since_new + 1 };
        let blind = self.frames_since_new > PATIENCE;
        let Some(started_ms) = self.started_ms else {
            if count >= from || blind {
                self.started_ms = Some(frame_ms);
            }
            return None;
        };
        self.frames += 1;
        self.cpu_ms += cpu_ms;
        if let Some(timing) = timing.filter(|_| new) {
            self.gpu_ms.push(timing.last_ms);
        }
        if self.gpu_ms.len() < self.samples && !(blind && self.frames as usize >= self.samples) {
            return None;
        }
        self.gpu_ms.sort_by(f64::total_cmp);
        let frames = f64::from(self.frames);
        Some(Measured {
            id: self.id,
            gpu_ms: self.gpu_ms.get(self.gpu_ms.len() / 2).copied(),
            frame_ms: (frame_ms - started_ms) / frames,
            cpu_ms: self.cpu_ms / frames,
        })
    }
}
