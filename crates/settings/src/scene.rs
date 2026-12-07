//! The renderer's mode as a scene file's anti-aliasing block.

use awsm_renderer::anti_alias::AntiAliasing;
use awsm_renderer_scene::AntiAliasingConfig;

/// `aa` as `scene.post_process.anti_aliasing`. `load_scene_for_player`
/// applies a scene's authored anti-aliasing and replaces the renderer's, so
/// an app that lets the user choose copies its choice into the scene before
/// loading: the loader then changes nothing, and nothing compiles twice.
///
/// The scene loader's own mapping (`anti_aliasing_to_scene`, awsm-renderer
/// 0.47): TAA keeps its render scale, sharpening, disocclusion level, bloom
/// source, DoF order and tuning. The renderer's option enums are
/// `#[non_exhaustive]` and only the loader names their variants, so a new
/// one (0.47's `TaaBloomSource::Stabilized`) needs no kit release.
pub fn scene_anti_aliasing(aa: &AntiAliasing) -> AntiAliasingConfig {
    awsm_renderer_scene_loader::anti_aliasing_to_scene(aa)
}
