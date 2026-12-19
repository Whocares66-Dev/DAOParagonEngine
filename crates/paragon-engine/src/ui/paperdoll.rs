//! The paperdoll of the book's screens (issue #19): the figure of the selected party member in the left page of the
//! inventory and the character record, which the game draws behind the movie's window (GUIPaperdoll in mode 0,
//! lib-agent-2's reading in DAOLib dev/GUI.md and the note cgstage-scene: its own scene, `SceneCamera`, the rig
//! `el_lr_new_day2` and the probe `el_lp_outside_day`, the portrait renderer's).
//!
//! How the engine shows it (read in the exe, #189): the paperdoll's scene renders into a texture of its own, which the
//! page's movie draws as one of its pictures. When the paperdoll is given its movie (0x007BC600) it asks the movie for
//! a target in place of its picture named `paperdoll` (0x0051A5D0: the movie's image resource of that name is looked
//! up, a render target named `paperdoll<n>` is made, and the resource is given that texture at the picture's own size);
//! Setup (0x007BB890, mode
//! 0) makes the scene's renderer over that target (0x0045AE70). So the figure is drawn at the picture's depth in the
//! page's movie: what the movie draws over the picture is over the figure, and the movies after the page's (the
//! tooltips) are over it too.
//!
//! Here as there: a copy of the member's figure (as the portraits' studio makes one, gui_portrait.rs: meshes, bones and
//! materials, put 1000 m aside on a render layer of its own) is lit by the portrait's rig and seen by a camera into an
//! image of the target's size, 270 by 459 (the paperdoll's +0x2D4 and +0x2D8, given its constructor 0x007BFE10 by the
//! inventory's OnShow 0x00731280 and the record's 0x0073C1D0). The page's movie is given a texture of that size as its
//! picture `paperdoll` when it is made (paragon-gui's `Gui::bind_bitmap`, the Ruffle fork's bitmap handle set from
//! outside, #191), and the render world copies the image into it each frame (`copy_figure`): so the figure is drawn in
//! the movie's own order, under the text over the window and the movies after it, on either render path. The camera
//! looks at the figure from the front. The buttons and dragging turn the figure (the messages
//! `Paperdoll.RotatePaperdoll*`, the paperdoll orientation's `Stage::turn`). The copy is made again whenever the figure
//! is (an item equipped changes its meshes).
//!
//! The framing is `UpdateCamera`'s (0x007B38A0, preset 0, outside creation): a 40 degree view (0x00C0FD78), pitched
//! down 10 degrees (0x00C0FD80), the subject the appearance's `Height` times 1.1 (Shale's 2.1, appearance type 0xE's
//! 3.8), the camera back by half of it over the tangent of half the view, times 1.1 (0x00C0FD64), plus half the root
//! model's bounding-box `y` depth (and, for `apr_base.ModelRace == "C"`, raised to fit its `xy` diagonal `width`
//! across the horizontal view plus `width * 0.4`), from the point half the subject up (`Framing`). The backdrop is the
//! renderer's clear colour, black (0, 0, 0, 1 given `SetClearColor` 0x004597B0 by `Setup`; as the running game shows
//! it, in the inventory and the character record alike, #166).
//!
//! Character creation's paperdoll keeps a second one of this kind for the picture of its figure, the hero's
//! `<folder>.jpg` (`UpdateCharGenScreenshot` 0x007C0190): `char_gen_screenshot`, which the creation stage runs.
//!
//! Inferred: for part-assembled (`P`) models only, `GetWorldBoundingBoxCorners` 0x00543010 gives no extent (the figure
//! fills 85% of the window in the running game's inventory, which the distance without the box gives; whole-model
//! appearances read their root `.mmh` bounding box); the texture of a movie made before the figure is drawn into it,
//! and a page with no figure, show the camera's clear or nothing (what the engine's target shows with nothing in it
//! has no decompile).

mod dress;
mod screenshot;
mod target;
#[cfg(test)]
mod tests;
pub(crate) mod vfx;
mod view;

pub(crate) use screenshot::{CharGenScreenshot, char_gen_screenshot};
pub(crate) use target::{FigureTarget, PICTURE, SIZE};

use bevy::prelude::*;
use bevy::render::{Render, RenderApp, RenderSystems};

pub(crate) fn register(app: &mut App) {
    let target = FigureTarget::default();
    app.insert_resource(target.clone())
        .init_resource::<view::View>()
        .add_systems(
            Update,
            (
                crate::ui::portrait::read_rig,
                view::show_page.pipe(view::paperdoll),
                vfx::wear_paperdoll_effects,
            )
                .chain()
                // The container and the selected camp follower are resolved together before the movie draws.
                .in_set(crate::frame::InterfaceUpdateSet)
                .after(crate::frame::InterfacePhase::TreeRefresh)
                .before(crate::frame::InterfacePhase::Present),
        );
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.insert_resource(target).add_systems(
            Render,
            target::copy_figure
                .after(RenderSystems::PrepareAssets)
                .in_set(RenderSystems::Queue),
        );
    }
}

/// Setup (0x007BB890) places the light rig at the paperdoll scene's origin.
fn scene_lights(rig: &super::portrait::PortraitRig, origin: Vec3) -> [(Vec3, f32, Vec3); 3] {
    rig.lights
        .map(|(colour, radius, at)| (crate::coords::to_bevy(origin + at), radius, colour))
}
