//! The portraits of the game's interface (issue #19): a picture of each party member's head, which the portraits movie
//! loads as `img://<token>.dds?Width=..&Height=..` (lib-agent-2's reading, `gui3-portrait`; the camera is
//! `PortraitRenderer::PlaceCamera` as DAOTurnBased's `dev/UI.md` has it from the exe).
//!
//! The engine renders a creature into a 146 by 146 target, registers it under the name `portrait_<tag><counter>` (one
//! global counter, a new name for a new renderer) and then sets that name as the creature's `Portrait` token, so the
//! picture is there when the movie asks. A creature whose appearance has an `Override` in the portraits table (table 7:
//! a bear, a wolf, a golem) has a static texture instead (`portrait_09`) and no render.
//!
//! Here, as PortraitRenderer does it (DAOLib dev/GUI.md, "gui3d: portraits" and the readings after it, lib-agent-2): a
//! figure of its own (the engine's clone, renderer +0x20) is drawn from the creature's looks with its main and off-hand
//! weapons and its helmet taken off (0x007F4440 sets the appearance's slots 3, 4 and 5 to none, 0x00747D10 and
//! 0x00747D50, so the hair a helmet hides is there), in a scene of its own: a root of the studio's, the game's axes,
//! the figure at its origin turned by the row's rotation (`SetOrientation` with (sin(-rot), cos(-rot), 0), 0x007F35CD),
//! held in the portrait expression clip at the row's Expression (anim_base 677 or 678, 0x007F4440's SetTime) where its
//! appearance is its original one and a humanoid's (`refresh_clone`), nothing else moving it. The camera is
//! PlaceCamera's (0x007F3130): from the figure's `head` node, (0, 3 d, 0) turned by the pitch about X, the X and Z
//! adjusts along the camera's own right and up, looking back along the pitched line; 10 degrees of view, near 0.15 and
//! far 40. The lights are the rig's (el_lr_new_day2.mmh's three figure lights) at the row's LightX/Y/Z in the scene's
//! frame, no ambient, no sun, no fog. The hero and the paperdoll are framed by the creature's own record (Render
//! 0x007F4950-0x007F4A14): the save's SavegamePlayerPortrait* where the game was loaded from one, else the Default
//! row's as character creation copies it (0x00739D20), X given the other way; the lights are the row's. The engine
//! keeps two rows (`row_of`): the renderer's, its Tag's or else index 1 (the hero's always index 1), gives the tint and
//! the expression; PlaceCamera's is forced to the appearance type's row where the type is not the original one, or
//! where the renderer's row is index 1, the type is not Human (15) and the creature not the hero
//! (0x007F3175-0x007F322D; never the paperdoll), and a forced row gives every value, the record's camera too. The
//! movie consumes sRGB bytes. The target encodes the tone-mapped linear frame in HDR mode and stores the shader
//! output directly in vanilla gamma mode.
//!
//! The clear is transparent black (`Setup` 0x007F3E20 gives `SetClearColor` 0x004597B0 four zeros); the figure's level
//! of detail is its level 0 (`Setup` gives `CCObject::SetUnavailableLevels` 0x00695220 the mask 0xE: levels 1 to 3
//! released, `AnimBase::SetUnavailableLevels` 0x00A5CAE0).
//!
//! The target is a plain texture of one level in format index 3 of `s_formatToD3D` (0x00B2DD70: 0x15, A8R8G8B8), made
//! by `CreateRenderTarget` (0x00847330, through `CreateTexture` 0x00846460 and `CreateTexture2D` 0x00868FB0), so it is
//! not multisampled: the camera is `Msaa::Off`. A hero's record field a save lacks is the unset marker 65505.0
//! (`PlaceCamera`), which the row's value replaces.
//!
//! A creature with no head node is framed from the scene's origin, as PlaceCamera leaves the head's place there
//! (0x007F356C).

mod chargen;
mod rig;
mod rows;
mod sitter;
mod studio;
mod target;

use self::chargen::{char_gen_save_info, hero_stats_taken, hero_stats_xml, save_info_steps, update_character_portrait};
pub use self::studio::Studio;
use self::studio::{ask, make, subject, sync_generation};
use self::target::count_compiling;
use bevy::prelude::*;
use bevy::render::{Render, RenderApp, RenderSystems};
use paragon_core::gui::PortraitRender;
use paragon_core::gui::views::Invoke;

pub(crate) use self::rig::{PortraitRig, Rig, aim, light, read_rig};
pub(crate) use self::rows::paper_default;
pub use self::rows::tint_of;
pub(crate) use self::sitter::{collect_bones, copy_of, pose as pose_sitter, reset_to_rest, sitter_look};
pub(crate) use self::target::{
    Compiling, DisplayScale, drawn, figure_camera, figure_meshes, gamma_target, scaled_figure_size, stand_in_light,
    unpadded,
};

/// The render layer the portrait camera sees (the creature is on it as well as layer 0).
const LAYER: usize = 1;

/// The id the paperdoll of character creation (tag "paperdoll", a creature of its own with no object in the script
/// world) has as a portrait's subject.
pub const PAPERDOLL: u32 = u32::MAX - 1;

/// The pictures made, by the name the token gives (lower case, no extension): what `img://` finds first.
pub use paragon_plugin::gui::RegisteredPortraits as Registered;

/// Each party member's `Portrait` token, by object, once there is a picture (or a static one) to ask for.
pub use paragon_plugin::gui::PortraitNames;

/// The camera Render (0x007F46E0) gives PlaceCamera from a creature's record (0x007F499E-0x007F4A14): (pitch +0x58,
/// turn +0x5C, distance +0x60, up / down +0x68, left / right +0x64 times -1.0, the double at 0x00AF0E48).
pub(crate) fn record_camera(r: &paragon_formats::save::SavedPortrait) -> (f32, f32, f32, f32, f32) {
    use paragon_core::gui::portrait::UNSET;
    (
        r.pitch.unwrap_or(UNSET),
        r.yaw.unwrap_or(UNSET),
        r.distance.unwrap_or(UNSET),
        r.position_v.unwrap_or(UNSET),
        r.position_h.map_or(UNSET, |h| -h),
    )
}

/// Where the paperdoll's camera and its light go for a figure (paperdoll.rs, which frames it from it): the direction
/// the figure faces, which the camera stands along, and up.
pub(crate) struct Aim {
    pub(crate) direction: Vec3,
    pub(crate) up: Vec3,
    /// The portrait's lights in the frame's working space: place (Bevy's space), radius, colour.
    pub(crate) lights: [(Vec3, f32, Vec3); 3],
}

/// The scripts' calls into a movie (the [`Invoke`]s the rules tell, the `InvokeCallbackMessage`s
/// `DisplayPortraitMessage` sends, 0x00662050) given to the movies' players through the interface tree's `invokes`; the
/// GUI system takes them and the movie they name runs them (the GUI system's InvokeCallback handler; gui.rs runs the
/// tree's `invokes`).
fn script_messages(mut calls: MessageReader<Invoke>, tree: Res<crate::ui::gui::SharedTree>) {
    if calls.is_empty() {
        return;
    }
    tree.lock().invokes.extend(calls.read().cloned());
}

pub(crate) fn register(app: &mut App) {
    let compiling = Compiling::default();
    app.init_resource::<Registered>()
        .add_message::<Invoke>()
        .add_message::<PortraitRender>()
        .init_resource::<PortraitNames>()
        .init_resource::<Studio>()
        .insert_resource(compiling.clone())
        .init_resource::<crate::save::savewrite::HeroFolder>()
        .add_systems(
            Update,
            (
                sync_generation,
                read_rig,
                ask,
                subject.pipe(make).run_if(|studio: Res<Studio>| studio.has_work()),
                save_info_steps.pipe(char_gen_save_info),
                update_character_portrait,
                hero_stats_xml
                    .pipe(hero_stats_taken)
                    .run_if(|chargen: Res<crate::ui::gui::chargen_messages::CharGenState>| chargen.hero_stats_due),
            )
                .chain()
                .in_set(crate::frame::InterfacePhase::Views)
                .in_set(crate::frame::InterfaceUpdateSet),
        )
        .add_systems(
            Update,
            script_messages
                .in_set(crate::frame::InterfacePhase::Views)
                .in_set(crate::frame::InterfaceUpdateSet),
        );
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .insert_resource(compiling)
            .add_systems(Render, count_compiling.in_set(RenderSystems::Cleanup));
    }
}
