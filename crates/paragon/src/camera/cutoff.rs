//! The roofs' fade (#151), read in the exe (GOG 1.05) for this.
//!
//! The roofs (the cutoff system; DAOLib dev/CAMERA.md called it the roof fade): the explore controller's update
//! (0x0076F5A0) asks whether the camera is more than the area's cutoff height above the orbit's focus (slot 14, +0x38,
//! 0x0076F6E0: the scene camera's z less the focus's), the height being 3, 4 or 5.5 m (0x00B1D91C) by the level's
//! EnvAreaCutoffHeight (3129, the ChunkManager's +0x78) in a level of rooms (ChunkManager +0x7C = 2, the controller's
//! +0x9D, 0x0067B860), else 5.5 m (0x0076FD30). As the answer changes, the game-mode controller's fade (0x00640250,
//! +0xB0) runs to 0 (above) or 1 over 0.2 s (0x00C0E040), at once when the view is reset behind the leader
//! (0x00770FF0), its value start + (end - start)(1 + sin(pi t - pi/2)) / 2 (0x005CC4D0, 0x005CBC90). The area's
//! update (0x0068AF30) hands it to its world's cutoff (0x00538060 -> 0x004670C0), which holds it at 1 unless the
//! system is on (its +0x4C, the level's EnvAreaCutoffSystemEnabled, 3134, read into ChunkManager +0x74 and defaulting to
//! a level of rooms, copied at 0x005C9788) and gives it to every mesh node of the scene the cut-away test passes
//! (0x00466F40 -> 0x00466930): its material's opacity set to it (Graphics::SetMaterialOpacity; a material without the
//! parameter is switched to a blended one), and the node hidden at 0. The test is the mesh's +0x1C9 (its slot +0x8C,
//! 0x0055B460), which the mesh takes from its blueprint's +0x1A8 (slot 0xA8, 0x0055B972), where the mesh loader keeps
//! MMHMeshCutAway (6193, 0x00595058-0x00595069; the cut-away meshes are named MshFade_), core's MeshRef::cutAway here.
//! A conversation or a cutscene shows the roofs while it lasts (0x006403F0).
//!
//! The cutoff's value reaches more than the roofs. 0x004670C0 stores it in the global 0x00BF73FC before it looks at its
//! own switch, so the SpeedTree draws see the roofs' fade in every level ([`SceneCutoff`]): below 1 the first forest's
//! draw (0x005333D0) skips its trees' branches, fronds and leaves, a tree with collision objects being put in that
//! forest (0x005CBDE0 at 0x005CC00B), so the tactical view in Lothering shows the tree's shadows and not the tree
//! (trees.rs). Not ported: the trees it hides are collected (0x00536200, the list 0x00C316F8) and drawn by
//! Renderer::SOSMRenderFadedSpeedTrees (0x0046F590 -> 0x00534CF0) with g_fAlphaMultiplier max(value, 0.12) and the
//! render class transparent (0x0052CC60); inferred from the class's name, into the shadow map, which Paragon's trees
//! (no sun shadows of their own yet) have no counterpart of.
//!
//! The emitters take it too: the visitor (0x00466F40) writes the scene's value (its +0x48, the one the meshes are
//! given: 1 while the system is off) into the opacity (+0x4E0) of the emitter nodes (kinds 6 and 7 the sprite emitters,
//! 0x13 the mesh emitter, 0x14 tested with them at 0x00466F9D, 0x16 the emitter group, which gives it to each of its emitters,
//! `ObjectNodeEmitterGroup::SetEmitterCutoffOpacity` 0x0053D790) of an object whose flags have bit 8, which a room's
//! placed model gets from its EnvModelCutAwayOverride (3109) of 2 (0x0053A510 -> Object slot 0x148, 0x00546650, which
//! also sets every mesh of it cut away; 1 clears them all): the candles, fires, torches and sun beams placed in rooms
//! (`emitter_cutoff_opacity`, render/vfx/emitter.rs, reading [`RoofFade`]'s `shown`).

use super::Scene;
use crate::render::material_fade::{CameraFaded, FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use bevy::prelude::*;

/// The cutoff heights by EnvAreaCutoffHeight (0x00B1D91C), the height otherwise (0x00B1D924), and the roofs' fade's
/// length (0x00C0E040).
const CUTOFF_HEIGHTS: [f32; 3] = [3.0, 4.0, 5.5];
const CUTOFF_DEFAULT: f32 = 5.5;

/// The value the cutoff was last given (0x004670C0 stores it in the global 0x00BF73FC before its own switch, +0x4C, is
/// looked at): the roofs' fade whether or not the level's cutoff system is on, 1 in a conversation or a cutscene. The
/// SpeedTree draws read it (trees.rs).
#[derive(Resource)]
pub struct SceneCutoff(pub f32);

impl Default for SceneCutoff {
    fn default() -> Self {
        Self(1.0)
    }
}

/// A mesh node marked MMHMeshCutAway (level.rs): a roof or upper floor the cutoff fades.
#[derive(Component)]
pub struct CutAway;

/// The area's cutoff: whether the system is on, and the height above the focus past which the roofs fade.
#[derive(Resource)]
pub struct Cutoff {
    enabled: bool,
    height: f32,
    /// The level is of rooms (`IsCurrentAreaRoomLevel`), which the explore controller keeps as its +0x9D.
    rooms: bool,
}

/// Off, at 0x0076FD30's default height.
impl Default for Cutoff {
    fn default() -> Self {
        Self {
            enabled: false,
            height: CUTOFF_DEFAULT,
            rooms: false,
        }
    }
}

impl Cutoff {
    /// The explore controller's slot 0x38 (0x0076F6E0), the test the cutoff's fade follows: whether the camera is more
    /// than the cutoff height above the orbit's focus. True with no explore camera on (the cursor's pick, controls.rs,
    /// takes a null controller as true).
    pub fn camera_above(&self, camera: &crate::camera::GameCamera) -> bool {
        camera
            .eye_and_focus()
            .is_none_or(|(eye, focus)| eye.z - focus.z > self.height)
    }

    /// The level's, from its layout (none: off). A chunked layout has no rooms (`CCObject::IsInChunkedArea` 0x00695150 is its
    /// area's `IsChunkedLayout`, which is the layout's `chunked`).
    pub fn of(layout: Option<&daolib_sys::LevelLayout>) -> Self {
        let Some(layout) = layout else { return Self::default() };
        let rooms = !layout.chunked;
        let height = layout
            .cutoff_height
            .and_then(|h| usize::try_from(h).ok())
            .and_then(|h| CUTOFF_HEIGHTS.get(h))
            .filter(|_| rooms)
            .copied()
            .unwrap_or(CUTOFF_DEFAULT);
        Self {
            enabled: layout.cutoff_enabled.unwrap_or(rooms),
            height,
            rooms,
        }
    }

    /// Whether the area is a level of rooms.
    pub fn rooms(&self) -> bool {
        self.rooms
    }
}

/// The game-mode controller's roof fade, `paragon_core::camera::RoofFade`, as a resource. Its `shown` is the scene's
/// cutoff (EclipseUmbraScene +0x48, 0x004670C0): what the cut-away meshes and the cut-away objects' emitters are given.
#[derive(Resource, Default, Deref, DerefMut)]
pub(crate) struct RoofFade(paragon_core::camera::RoofFade);

/// The cutoff: the explore controller's test and the game-mode controller's fade, given to the cut-away meshes. The fade
/// runs on the real clock: `FrameUpdate` 0x005D75BA gives the game-mode controller's `Update` its timer (EclipseGame +0xB4),
/// not the world timer.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn fade_roofs(
    mut commands: Commands,
    time: Res<Time<Real>>,
    game: Res<crate::camera::GameCamera>,
    mut resets: MessageReader<crate::camera::CameraReset>,
    cutoff: Res<Cutoff>,
    scene: Scene,
    mut fade: ResMut<RoofFade>,
    mut scene_cutoff: ResMut<SceneCutoff>,
    mut meshes: Query<(Entity, &mut PathMaterials, Option<&CameraFaded>, &mut Visibility), With<CutAway>>,
    added: Query<(), Added<CutAway>>,
    mut assets: FadeAssets,
) {
    let reset = resets.read().count() > 0;
    match game.eye_and_focus() {
        Some((eye, focus)) => {
            // 0x0076F5A0: the fade started as the test's answer changes, at once on a reset.
            fade.follow(eye.z - focus.z > cutoff.height, reset, time.delta_secs());
        }
        // Another camera: the fade let go, the meshes shown again below.
        None => *fade = RoofFade(paragon_core::camera::RoofFade::released(fade.shown)),
    }
    let given = if scene.on() { 1.0 } else { fade.value };
    if scene_cutoff.0 != given {
        scene_cutoff.0 = given;
    }
    let shown = if cutoff.enabled { given } else { 1.0 };
    if shown == fade.shown && added.is_empty() {
        return;
    }
    fade.shown = shown;
    for (entity, mut materials, faded, mut visibility) in &mut meshes {
        assets.set(&mut commands, entity, &mut materials, faded, shown, FadeMode::Cutoff);
        let wanted = if shown <= 0.0 {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::{DaoCharacter, DaoStatic};
    use crate::render::render_path::Vanilla;
    use crate::vector::ToCore;
    use bevy::ecs::system::RunSystemOnce;

    /// Fixture: how far over its focus the camera is, more than any cutoff height.
    const OVER: f32 = 10.0;

    /// A level whose cutoff system is on, the explore camera [`OVER`] its focus and the view just reset behind the
    /// leader, so the scene's cutoff is 0 at once (0x00770FF0).
    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Assets<DaoStatic>>();
        world.init_resource::<Assets<DaoCharacter>>();
        world.init_resource::<Time<Real>>();
        world.init_resource::<Messages<crate::camera::CameraReset>>();
        world.init_resource::<crate::scripting::ScriptWorld>();
        world.init_resource::<crate::conversation::dialogue::Dialogue>();
        world.init_resource::<crate::conversation::cutscene::Cutscenes>();
        world.init_resource::<RoofFade>();
        world.init_resource::<SceneCutoff>();
        world.insert_resource(Cutoff {
            enabled: true,
            height: CUTOFF_DEFAULT,
            rooms: true,
        });
        let mut camera = crate::camera::GameCamera::default();
        camera.set_on(true);
        camera.placed = Some(Vec3::new(0.0, 0.0, OVER).core());
        camera.focus = Some(Vec3::ZERO.core());
        world.insert_resource(camera);
        world.write_message(crate::camera::CameraReset);
        world
    }

    /// A mesh node, shown, with a material of its own.
    fn mesh(world: &mut World) -> Entity {
        world
            .spawn((
                PathMaterials {
                    vanilla: Vanilla::Standard(Handle::default()),
                    instance: None,
                },
                Visibility::Inherited,
            ))
            .id()
    }

    fn fade(world: &mut World) {
        world.run_system_once(fade_roofs).unwrap();
    }

    /// The visitor's test (0x00466F40) is the mesh's cut-away byte as 0x0055B460 returns it: a mesh whose byte is set is
    /// given the scene's cutoff and hidden at 0; one whose byte is clear is passed by, whatever the cutoff.
    #[test]
    fn a_mesh_is_given_the_cutoff_exactly_when_its_cut_away_byte_is_set() {
        let mut world = world();
        let roof = mesh(&mut world);
        world.entity_mut(roof).insert(CutAway);
        let wall = mesh(&mut world);
        fade(&mut world);
        assert_eq!(world.resource::<RoofFade>().shown, 0.0);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Hidden));
        assert!(world.get::<CameraFaded>(roof).is_some());
        assert_eq!(world.get::<Visibility>(wall), Some(&Visibility::Inherited));
        assert!(world.get::<CameraFaded>(wall).is_none());
    }

    /// 0x0055B460 writes nothing: the byte answers the same however often the cutoff asks, set or clear.
    #[test]
    fn asking_for_the_cut_away_byte_leaves_it_as_it_was() {
        let mut world = world();
        let roof = mesh(&mut world);
        world.entity_mut(roof).insert(CutAway);
        let wall = mesh(&mut world);
        fade(&mut world);
        fade(&mut world);
        assert!(world.get::<CutAway>(roof).is_some());
        assert!(world.get::<CutAway>(wall).is_none());
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Hidden));
        assert_eq!(world.get::<Visibility>(wall), Some(&Visibility::Inherited));
    }
}
