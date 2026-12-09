//! Bevy ECS [`ParagonMod`] registration for Photo Cam.

mod controller;
mod options;
mod scaleform;

use paragon_plugin::prelude::*;

pub use controller::PhotoCamState;

/// Free-fly Photo Cam mod built directly on Paragon's native Bevy ECS SDK.
#[derive(Clone, Copy, Debug, Default)]
pub struct PhotoCamMod;

impl ParagonMod for PhotoCamMod {
    fn metadata(&self) -> ModMetadata {
        ModMetadata {
            id: options::MOD_ID.to_owned(),
            name: "Photo Cam".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            author: "Whocares66-Dev".to_owned(),
            description: "Free-fly photo camera with pause, HUD hiding, FOV/speed controls, and clean screenshots."
                .to_owned(),
            dependencies: Vec::new(),
        }
    }

    fn register(&self, app: &mut App) {
        app.init_resource::<PhotoCamState>()
            .init_resource::<scaleform::PhotoCamPanelBridge>()
            .add_systems(Startup, scaleform::install_scaleform_bridge)
            .add_systems(
                Update,
                (options::register_options, scaleform::install_scaleform_bridge).in_set(ModStage::PreInput),
            )
            .add_systems(Update, controller::drive_photo_cam.in_set(ModStage::FrameStep));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_cam_registers_cleanly_in_bevy_app() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<Time<Real>>()
            .add_message::<MouseWheel>()
            .add_message::<paragon_engine::render::screenshot::ScreenshotRequest>();
        ParagonWorld::install(app.world_mut());
        app.register_paragon_mod(&PhotoCamMod).expect("PhotoCamMod registers");
        app.update();

        let reg = app.world().resource::<ModRegistry>();
        assert!(reg.get("photo_cam").is_some());

        let opts = app.world().resource::<ModOptionsRegistry>();
        assert!(opts.get_keybind("photo_cam", "PhotoCamToggle").is_some());
        assert!(opts.get_keybind("photo_cam", "PhotoCamForward").is_some());

        let sf = app.world().resource::<ModScaleform>();
        assert!(
            sf.movies_snapshot()
                .iter()
                .any(|m| m.name == "photocam" && m.hide_in_screenshots)
        );
        assert!(sf.child_swf("photocam_navbar.swf").is_some());
        assert!(!sf.child_loads_for("navbar").is_empty());
    }
}
