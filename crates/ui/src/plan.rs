//! The picture of the last frame, and what it was built from.
//!
//! The window asks the compose crate for a picture every frame, and the
//! answer is kept here until the model, the selection, the shading or the
//! theme changes. Turning the camera does not change any of them, so
//! turning the camera does not rebuild the model.

use alita_compose::{Camera, RenderPlan, Shading, ShadingMode, compose};
use alita_scene::{NodeId, Scene};
use alita_theme::Theme;

/// What the picture of the last frame was built from.
///
/// The picture is built again when one of these changes, and not when the
/// camera moves: the camera is in the picture, but the model is not.
#[derive(Clone, PartialEq)]
pub(super) struct PlanKey {
    revision: u64,
    selection: Vec<NodeId>,
    shading: ShadingMode,
    theme: Theme,
    viewport: [u32; 2],
}

/// The picture of the last frame, and what it was built from.
///
/// The picture is kept while the model, the selection, the shading and the
/// theme are the same, so that turning the camera does not build the model
/// all over again.
pub(super) struct PlanCache {
    pub(super) key: Option<PlanKey>,
    pub(super) plan: RenderPlan,
}

impl PlanCache {
    /// An empty cache.
    pub(super) fn new() -> Self {
        Self {
            key: None,
            plan: RenderPlan::default(),
        }
    }

    /// The plan for the scene, built again only when it has to be.
    pub(super) fn plan(
        &mut self,
        scene: &Scene,
        camera: Camera,
        viewport: [u32; 2],
        selection: &[NodeId],
        shading: ShadingMode,
        theme: Theme,
    ) -> &RenderPlan {
        let key = PlanKey {
            revision: scene.revision(),
            selection: selection.to_vec(),
            shading,
            theme,
            viewport,
        };
        if self.key.as_ref() == Some(&key) {
            // The camera may have moved: the model has not.
            self.plan.camera = camera;
            return &self.plan;
        }

        let tokens = theme.tokens();
        self.plan = compose(
            scene,
            camera,
            viewport,
            selection,
            Shading {
                mode: shading,
                background: tokens.viewport_background.normalized(),
                wireframe: tokens.wireframe.normalized(),
                selected: tokens.selection.normalized(),
            },
        );
        self.key = Some(key);
        &self.plan
    }
}
