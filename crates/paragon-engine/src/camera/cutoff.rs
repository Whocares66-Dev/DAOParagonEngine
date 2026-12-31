//! The roofs' fade (#151), read in the exe (GOG 1.05) for this.
//!
//! The roofs (the cutoff system; DAOLib dev/CAMERA.md called it the roof fade): the explore controller's update
//! (0x0076F5A0) asks whether the camera is more than the area's cutoff height above the orbit's focus (slot 14, +0x38,
//! 0x0076F6E0: the scene camera's z less the focus's), the height being 3, 4 or 5.5 m (0x00B1D91C) by the level's
//! EnvAreaCutoffHeight (3129, the ChunkManager's +0x78) in a level of rooms (ChunkManager +0x7C = 2, the controller's
//! +0x9D, 0x0067B860), else 5.5 m (0x0076FD30). As the answer changes, the game-mode controller's fade (0x00640250,
//! +0xB0) runs to 0 (above) or 1 over 0.2 s (0x00C0E040), at once when the view is reset behind the leader
//! (0x00770FF0), its value start + (end - start)(1 + sin(pi t - pi/2)) / 2 (0x005CC4D0, 0x005CBC90). The area's update
//! (0x0068AF30) hands it to its world's cutoff (0x00538060 -> 0x004670C0), which holds it at 1 unless the system is on
//! (its +0x4C, the level's EnvAreaCutoffSystemEnabled, 3134, read into ChunkManager +0x74 and defaulting to a level of
//! rooms, copied at 0x005C9788) and gives it to every mesh node of the scene the cut-away test passes (0x00466F40 ->
//! 0x00466930): its material's opacity set to it (Graphics::SetMaterialOpacity; a material without the parameter is
//! switched to a blended one), and the node hidden at 0. The test is the mesh's +0x1C9 (its slot +0x8C, 0x0055B460),
//! which the mesh takes from its blueprint's +0x1A8 (slot 0xA8, 0x0055B972), where the mesh loader keeps MMHMeshCutAway
//! (6193, 0x00595058-0x00595069; the cut-away meshes are named MshFade_), core's MeshRef::cutAway here. A conversation
//! or a cutscene shows the roofs while it lasts (0x006403F0).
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
//! 0x13 the mesh emitter, 0x14 tested with them at 0x00466F9D, 0x16 the emitter group, which gives it to each of its
//! emitters, `ObjectNodeEmitterGroup::SetEmitterCutoffOpacity` 0x0053D790) of an object whose flags have bit 8, which a
//! room's placed model gets from its EnvModelCutAwayOverride (3109) of 2 (0x0053A510 -> Object slot 0x148, 0x00546650,
//! which also sets every mesh of it cut away; 1 clears them all): the candles, fires, torches and sun beams placed in
//! rooms (`emitter_cutoff_opacity`, render/vfx/emitter.rs, reading [`RoofFade`]'s `shown`).

#[cfg(test)]
use crate::render::material_fade::CameraFaded;
use crate::render::material_fade::{FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use bevy::prelude::*;
use paragon_core::camera::{ROOF_CUTOFF_DEFAULT as CUTOFF_DEFAULT, get_roof_cutoff_height};
use paragon_core::rendering::material_instance::{CutoffToMesh, apply_cutoff_to_mesh};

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
#[component(storage = "SparseSet")]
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
    /// The explore controller's slot 0x38 (0x0076F6E0, [`paragon_core::camera::is_camera_above_roof_cutoff`]) asked of
    /// the camera as it stands: whether it is more than the cutoff height above the orbit's focus. True with no explore camera on (the cursor's pick,
    /// controls.rs, takes a null controller as true).
    pub fn camera_above(&self, camera: &crate::camera::GameCamera) -> bool {
        camera
            .eye_and_focus()
            .is_none_or(|(eye, focus)| paragon_core::camera::is_camera_above_roof_cutoff(eye.z - focus.z, self.height))
    }

    /// The level's, from its layout (none: off). A chunked layout has no rooms (`CCObject::IsInChunkedArea` 0x00695150
    /// is its area's `IsChunkedLayout`, which is the layout's `chunked`).
    pub fn of(layout: Option<&paragon_assets::LevelLayout>) -> Self {
        let Some(layout) = layout else { return Self::default() };
        let rooms = !layout.chunked;
        let height = get_roof_cutoff_height(
            rooms,
            paragon_core::world::rooms::area_layout_load_cutoff_height(layout.cutoff_height),
        );
        Self {
            enabled: paragon_core::world::rooms::area_layout_load_cutoff_enabled(layout.chunked, layout.cutoff_enabled),
            height,
            rooms,
        }
    }

    /// Whether the area is a level of rooms.
    pub fn rooms(&self) -> bool {
        self.rooms
    }
}

/// The game-mode controller's roof fade, `paragon_core::game_modes::roof_fade::RoofFade`, as a resource. Its `shown` is
/// the scene's cutoff (EclipseUmbraScene +0x48, 0x004670C0): what the cut-away meshes and the cut-away objects'
/// emitters are given.
#[derive(Resource, Default, Deref, DerefMut)]
pub(crate) struct RoofFade(paragon_core::game_modes::roof_fade::RoofFade);

/// The game-mode controller's fade for the frame: the explore controller's tests as its update made them
/// (`UpdateRoofFade` 0x0076F5A0, before the rig's update: [`crate::camera::RoofTest`]), then the fade's step, which
/// the controller's update makes after the mode's (core's `RoofFade::update`, the tail of `GameModeController::Update`
/// 0x00641F90). It runs after the camera's update in the mode's update, on the step `FrameUpdate` gives the
/// controller (0x005D75BA: the frame clock's, EclipseGame +0xB4, as it stands before `FrameStep` updates it), not the
/// world timer's. What it leaves is the value the scene's cutoff is given ([`SceneCutoff`]); [`fade_roofs`] gives it
/// to the cut-away meshes.
pub(super) fn advance_roof_fade(
    time: Res<Time<crate::frame::Frame>>,
    game: Res<crate::camera::GameCamera>,
    mut tests: MessageReader<crate::camera::RoofTest>,
    mut scenes: MessageReader<paragon_core::game_modes::roof_fade::ShowRoofsForScene>,
    mode: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    cutoff: Res<Cutoff>,
    mut fade: ResMut<RoofFade>,
    mut scene_cutoff: ResMut<SceneCutoff>,
    mut was_released: Local<bool>,
) {
    // The frame's tests (`IsCameraAboveRoofCutoff` 0x0076F6E0 against the area's height): a reset's and the update's
    // own, the last of each.
    let (mut reset, mut above) = (None, None);
    for test in tests.read() {
        let answer = paragon_core::camera::is_camera_above_roof_cutoff(test.rise, cutoff.height);
        if test.reset {
            reset = Some(answer);
        } else {
            above = Some(answer);
        }
    }
    // `ShowRoofsForScene` (0x006403F0), as the scene modes called it (core's `ShowRoofsForScene`).
    for shown in scenes.read() {
        fade.show_roofs_for_scene(shown.restore);
    }
    if game.eye_and_focus().is_some() {
        *was_released = false;
        // In explore and combat, whose camera controller makes the tests (0x0076F5A0): the fade set at once by a
        // reset's, started as the frame's answer changes; in any other mode it only advances.
        let explore = mode.mode().is_explore_or_combat();
        let prev = (fade.above, fade.value);
        fade.bypass_change_detection()
            .update(explore, above, reset, time.delta_secs());
        if (fade.above, fade.value) != prev || reset.is_some() {
            fade.set_changed();
        }
    } else if fade.is_changed() || !*was_released || fade.above || fade.value != 1.0 {
        // Another camera: the fade let go, and the meshes are shown again as they are given its value.
        *fade = RoofFade(paragon_core::game_modes::roof_fade::RoofFade::released(fade.shown));
        *was_released = true;
    }
    let given = fade.value;
    if scene_cutoff.0 != given {
        scene_cutoff.0 = given;
    }
}

/// The scene's cutoff given to the cut-away meshes (0x004670C0, then `ApplyCutoffToMesh` 0x00466930 on each): the
/// fade's value as [`advance_roof_fade`] left it this frame, held at 1 while the level's cutoff system is off, and
/// walked over the meshes only where it differs from the value they were last given, or for a mesh newly cut away.
pub(super) fn fade_roofs(
    mut commands: Commands,
    cutoff: Res<Cutoff>,
    mut fade: ResMut<RoofFade>,
    mut meshes: Query<(Entity, &mut PathMaterials, &mut Visibility), With<CutAway>>,
    added: Query<Entity, Added<CutAway>>,
    mut assets: FadeAssets,
) {
    let shown = if cutoff.enabled { fade.value } else { 1.0 };
    let shown_changed = shown != fade.shown;
    if !shown_changed && added.is_empty() {
        return;
    }
    if shown_changed {
        fade.shown = shown;
    }
    // `ApplyCutoffToMesh` (0x00466930) on each: faded between 0 and 1, hidden at 0, restored to its original opaque
    // material at 1 so a direct 0 -> 1 transition (dialogue, camera reset, or a large frame delta) never leaves
    // cut-away meshes stuck at their last near-zero fade opacity over `MshBlack` cutaway cores.
    let cut = apply_cutoff_to_mesh(shown);
    let wanted = if cut == CutoffToMesh::Hidden {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    let mut apply = |(entity, mut materials, mut visibility): (Entity, Mut<PathMaterials>, Mut<Visibility>)| {
        match cut {
            CutoffToMesh::Faded(alpha) => {
                assets.set_grouped(
                    &mut commands,
                    entity,
                    Entity::PLACEHOLDER,
                    &mut materials,
                    alpha,
                    FadeMode::Cutoff,
                );
            }
            CutoffToMesh::Kept => {
                assets.restore_cutoff(&mut commands, entity, &mut materials);
            }
            CutoffToMesh::Hidden => {}
        }
        if *visibility != wanted {
            *visibility = wanted;
        }
    };
    if shown_changed {
        for mesh in &mut meshes {
            apply(mesh);
        }
    } else {
        for entity in &added {
            if let Ok(mesh) = meshes.get_mut(entity) {
                apply(mesh);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::character::DaoCharacter;
    use crate::render::material::static_mesh::{DaoStatic, DaoStaticParams};
    use crate::render::render_path::Vanilla;
    use crate::render::state::Draw;
    use bevy::ecs::system::RunSystemOnce;

    /// Fixture: how far over its focus the camera is, more than any cutoff height.
    const OVER: f32 = 10.0;

    /// A level whose cutoff system is on, the explore camera [`OVER`] its focus and the view just reset behind the
    /// leader, so the scene's cutoff is 0 at once (0x00770FF0).
    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Assets<DaoStatic>>();
        world.init_resource::<Assets<DaoCharacter>>();
        world.init_resource::<Time<crate::frame::Frame>>();
        world.init_resource::<Messages<crate::camera::RoofTest>>();
        paragon_core::world::World::install(&mut world);
        world.init_resource::<RoofFade>();
        world.init_resource::<SceneCutoff>();
        world.insert_resource(Cutoff {
            enabled: true,
            height: CUTOFF_DEFAULT,
            rooms: true,
        });
        let mut camera = crate::camera::GameCamera::default();
        camera.set_on(true);
        camera.put(Vec3::new(0.0, 0.0, OVER), Vec3::ZERO);
        world.insert_resource(camera);
        world.write_message(crate::camera::RoofTest {
            rise: OVER,
            reset: true,
        });
        world
    }

    /// A mesh node, shown, with a material of its own.
    fn mesh(world: &mut World) -> Entity {
        world
            .spawn((
                PathMaterials::new(Vanilla::Standard(Handle::default()), None),
                Visibility::Inherited,
            ))
            .id()
    }

    /// A frame's cutoff: the fade's step in the mode's update, then its value given to the meshes.
    fn fade(world: &mut World) {
        world.run_system_once(advance_roof_fade).unwrap();
        world.run_system_once(fade_roofs).unwrap();
    }

    /// [`fade`] as two systems kept between frames, so each remembers what it has already seen (the meshes newly cut
    /// away, the messages read).
    fn kept_fade(world: &mut World) -> impl Fn(&mut World) + use<> {
        let advance = world.register_system(advance_roof_fade);
        let give = world.register_system(fade_roofs);
        move |world| {
            world.run_system(advance).unwrap();
            world.run_system(give).unwrap();
        }
    }

    /// A cut-away mesh, shown, whose static material's own mml_fOpacityMultiplier is 1.
    fn roof(world: &mut World) -> (Entity, Handle<DaoStatic>) {
        let material = world.resource_mut::<Assets<DaoStatic>>().add(DaoStatic {
            origin: None,
            params: DaoStaticParams {
                misc: Vec4::new(1.0, 1.0, 0.0, 0.0),
                ..default()
            },
            instances: default(),
            decal: default(),
            lightmap: default(),
            normal_map: default(),
            specular_mask: default(),
            emissive_mask: default(),
            reflection: default(),
            relief_map: default(),
            pbr_mask: default(),
            state: Draw::opaque(),
            order: 0.0,
            orders: default(),
        });
        let roof = world
            .spawn((
                PathMaterials::new(Vanilla::Static(material.clone()), None),
                Visibility::Inherited,
                CutAway,
            ))
            .id();
        (roof, material)
    }

    fn handle(world: &World, mesh: Entity) -> &Handle<DaoStatic> {
        match &world.get::<PathMaterials>(mesh).unwrap().vanilla {
            Vanilla::Static(h) => h,
            _ => panic!("a static mesh"),
        }
    }

    /// The multiplier and the state the mesh is drawn with.
    fn drawn(world: &World, mesh: Entity) -> (f32, Draw) {
        let m = world.resource::<Assets<DaoStatic>>().get(handle(world, mesh)).unwrap();
        (m.params.misc.x, m.state)
    }

    /// The camera put `over` its focus, the controller's update testing it so, after the view was reset behind the
    /// leader or not: a reset takes the cutoff to 0 (above the cutoff's height) or 1 at once.
    fn view(world: &mut World, over: f32, reset: bool) {
        world
            .resource_mut::<crate::camera::GameCamera>()
            .put_eye(Vec3::new(0.0, 0.0, over));
        world.resource_mut::<Messages<crate::camera::RoofTest>>().clear();
        if reset {
            world.write_message(crate::camera::RoofTest {
                rise: over,
                reset: true,
            });
        }
        world.write_message(crate::camera::RoofTest {
            rise: over,
            reset: false,
        });
    }

    /// The cutoff halfway down: a fade toward 0 over 1 s, stepped half of it, the camera kept above and not reset.
    fn halfway(world: &mut World) {
        let mut half = paragon_core::game_modes::roof_fade::RoofFade::default();
        half.start(true, 1.0);
        half.step(0.5);
        half.above = true;
        world.insert_resource(RoofFade(half));
        view(world, OVER, false);
    }

    /// The visitor's test (0x00466F40) is the mesh's cut-away byte as 0x0055B460 returns it: a mesh whose byte is set
    /// is given the scene's cutoff; one whose byte is clear is passed by, whatever the cutoff.
    #[test]
    fn a_mesh_is_given_the_cutoff_exactly_when_its_cut_away_byte_is_set() {
        let mut world = world();
        let (roof, _) = roof(&mut world);
        let wall = mesh(&mut world);
        halfway(&mut world);
        fade(&mut world);
        assert_eq!(world.resource::<RoofFade>().shown, 0.5);
        assert!(world.get::<CameraFaded>(roof).is_some());
        assert_eq!(drawn(&world, roof).0, 0.5);
        assert!(world.get::<CameraFaded>(wall).is_none());
        assert_eq!(world.get::<Visibility>(wall), Some(&Visibility::Inherited));
    }

    /// An area's cutoff at the default height, and the explore camera on, placed at `eye` with its orbit's focus at
    /// `focus`.
    fn above(eye: Vec3, focus: Vec3) -> bool {
        let cutoff = Cutoff::default();
        let mut camera = crate::camera::GameCamera::default();
        camera.set_on(true);
        camera.put(eye, focus);
        cutoff.camera_above(&camera)
    }

    /// `IsCameraAboveRoofCutoff` 0x0076F6E0, row by row.
    #[test]
    fn the_camera_is_above_when_more_than_the_cutoff_height_over_its_focus() {
        let focus = Vec3::new(0.0, 0.0, 2.0);
        let across = Vec3::new(1.0, 2.0, 0.0);
        let rows = [
            // The camera's z less the focus's (0x0076F6F4, lane 2 at 0x0076F6FB) greater than the cutoff height (+0xA0)
            // answers true (C0 alone, 0x0076F70E).
            (focus + Vec3::Z * (CUTOFF_DEFAULT + 0.5), focus, true),
            // Less than the height over the focus (C0 clear, the JP to 0x0076F717): false, and so for a camera under
            // it.
            (focus + Vec3::Z * (CUTOFF_DEFAULT - 0.5), focus, false),
            (focus - Vec3::Z, focus, false),
            // The comparison is strict: exactly the height over the focus (C3 alone, the JP taken) is not above.
            (Vec3::new(0.0, 0.0, CUTOFF_DEFAULT), Vec3::ZERO, false),
            // Only lane 2 of the difference is read (0x0076F6FB): how far across the camera is from its focus changes
            // nothing.
            (Vec3::new(500.0, -500.0, CUTOFF_DEFAULT + 0.5), across, true),
            (Vec3::new(500.0, -500.0, CUTOFF_DEFAULT - 0.5), across, false),
            (Vec3::new(1.0, 2.0, CUTOFF_DEFAULT - 0.5), across, false),
            // A NaN difference is unordered (C0 and C2 set, parity even, the JP taken): false.
            (Vec3::new(0.0, 0.0, f32::NAN), Vec3::ZERO, false),
            (
                Vec3::new(0.0, 0.0, f32::INFINITY),
                Vec3::new(0.0, 0.0, f32::INFINITY),
                false,
            ),
        ];
        for (eye, focus, expected) in rows {
            assert_eq!(above(eye, focus), expected, "{eye} over {focus}");
        }
    }

    /// The cursor's pick (0x0070EAA0) takes a null explore controller as true: with the explore camera off the test
    /// answers true wherever the camera was last placed.
    #[test]
    fn with_no_explore_camera_the_camera_is_taken_as_above() {
        let mut camera = crate::camera::GameCamera::default();
        camera.set_on(false);
        camera.put(Vec3::ZERO, Vec3::ZERO);
        assert!(Cutoff::default().camera_above(&camera));
    }

    /// A layout chunked or not (EnvAreaChunkIsChunk, 3122).
    fn layout(chunked: bool) -> paragon_assets::LevelLayout {
        paragon_assets::LevelLayout { chunked, ..default() }
    }

    /// GetRoofCutoffHeight (0x0076FD30) indexes the three heights only for room layouts (0x0067B860).
    /// Missing EnvAreaCutoffHeight defaults to index zero (0x005D15D5). Out-of-range indices use 5.5 m.
    #[test]
    fn layout_controls_roof_cutoff_and_height() {
        for (cutoff_height, room_height) in [
            (None, 3.0),
            (Some(-1), 5.5),
            (Some(0), 3.0),
            (Some(1), 4.0),
            (Some(2), 5.5),
            (Some(3), 5.5),
        ] {
            for chunked in [false, true] {
                let level = paragon_assets::LevelLayout {
                    cutoff_height,
                    ..layout(chunked)
                };
                let cutoff = Cutoff::of(Some(&level));
                assert_eq!(cutoff.rooms(), !chunked);
                assert_eq!(cutoff.enabled, !chunked);
                assert_eq!(
                    cutoff.height,
                    if chunked { 5.5 } else { room_height },
                    "chunked={chunked}, index={cutoff_height:?}"
                );
            }
        }
        let absent = Cutoff::of(None);
        assert!(!absent.rooms());
        assert!(!absent.enabled);
        assert_eq!(absent.height, 5.5);
    }

    /// The level's cutoff system off (+0x4C clear).
    fn off(world: &mut World) {
        world.resource_mut::<Cutoff>().enabled = false;
    }

    /// 0x004670C8: the value given is the trees' (0x00BF73FC) before the switch is looked at, on or off.
    #[test]
    fn the_trees_see_the_value_given_whether_the_system_is_on_or_off() {
        for enabled in [true, false] {
            let mut world = world();
            roof(&mut world);
            halfway(&mut world);
            world.resource_mut::<Cutoff>().enabled = enabled;
            fade(&mut world);
            assert_eq!(world.resource::<SceneCutoff>().0, 0.5);
        }
    }

    /// 0x004670D8: with the system off the scene's cutoff is 1 whatever it is given: the roof is neither faded nor
    /// hidden.
    #[test]
    fn with_the_system_off_the_roofs_are_held_at_one() {
        let mut world = world();
        let (roof, material) = roof(&mut world);
        off(&mut world);
        fade(&mut world);
        assert_eq!(world.resource::<SceneCutoff>().0, 0.0);
        assert_eq!(world.resource::<RoofFade>().shown, 1.0);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Inherited));
        assert!(world.get::<CameraFaded>(roof).is_none());
        assert_eq!(handle(&world, roof), &material);
    }

    /// 0x004670E7-0x004670F5: a value equal to the one held walks nothing, so what a mesh has since been given stays.
    #[test]
    fn an_unchanged_cutoff_walks_nothing() {
        let mut world = world();
        let (roof, _) = roof(&mut world);
        let frame = kept_fade(&mut world);
        frame(&mut world);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Hidden));
        *world.get_mut::<Visibility>(roof).unwrap() = Visibility::Inherited;
        view(&mut world, OVER, false);
        frame(&mut world);
        assert_eq!(world.resource::<RoofFade>().shown, 0.0);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Inherited));
    }

    #[test]
    fn an_unchanged_cutoff_only_hides_the_new_roof() {
        let mut world = world();
        let (existing, _) = roof(&mut world);
        let frame = kept_fade(&mut world);
        frame(&mut world);
        let ticks = |world: &World, entity: Entity| {
            let mesh = world.entity(entity);
            (
                mesh.get_ref::<PathMaterials>().unwrap().last_changed(),
                mesh.get_ref::<Visibility>().unwrap().last_changed(),
            )
        };
        let before = ticks(&world, existing);
        let (added, _) = roof(&mut world);
        let material = ticks(&world, added).0;
        view(&mut world, OVER, false);
        frame(&mut world);
        assert_eq!(world.get::<Visibility>(added), Some(&Visibility::Hidden));
        assert_eq!(ticks(&world, added).0, material);
        assert_eq!(ticks(&world, existing), before);
    }

    /// 0x004670FE-0x0046715D: a changed value is held and every cut-away mesh is given it.
    #[test]
    fn every_cut_away_mesh_is_given_a_changed_cutoff() {
        let mut world = world();
        let roofs = [roof(&mut world).0, roof(&mut world).0];
        halfway(&mut world);
        fade(&mut world);
        assert_eq!(world.resource::<RoofFade>().shown, 0.5);
        for roof in roofs {
            assert_eq!(drawn(&world, roof).0, 0.5);
        }
    }

    /// 0x00467181: a roof hidden at 0 is shown again as soon as the cutoff rises above 0.
    #[test]
    fn a_roof_hidden_at_zero_is_shown_once_the_cutoff_rises() {
        let mut world = world();
        let (roof, _) = roof(&mut world);
        fade(&mut world);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Hidden));
        halfway(&mut world);
        fade(&mut world);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Inherited));
        assert_eq!(drawn(&world, roof).0, 0.5);
    }

    /// The emitters of a cut-away object take the value held (+0x48, through 0x00466F40): 1 while the system is off,
    /// the fade's while it is on.
    #[test]
    fn cut_away_emitters_take_the_held_cutoff() {
        use paragon_core::rendering::emitter::emitter_cutoff_opacity;
        let mut world = world();
        halfway(&mut world);
        off(&mut world);
        fade(&mut world);
        assert_eq!(emitter_cutoff_opacity(true, world.resource::<RoofFade>().shown), 1.0);
        let mut world = self::world();
        halfway(&mut world);
        fade(&mut world);
        assert_eq!(emitter_cutoff_opacity(true, world.resource::<RoofFade>().shown), 0.5);
    }

    /// 0x00466F7F: a mesh whose cut-away byte is clear is passed by at 0 too: its material untouched, not hidden.
    #[test]
    fn a_mesh_not_cut_away_is_neither_faded_nor_hidden_at_zero() {
        let mut world = world();
        let (wall, material) = roof(&mut world);
        world.entity_mut(wall).remove::<CutAway>();
        fade(&mut world);
        assert_eq!(world.resource::<RoofFade>().shown, 0.0);
        assert_eq!(world.get::<Visibility>(wall), Some(&Visibility::Inherited));
        assert!(world.get::<CameraFaded>(wall).is_none());
        assert_eq!(handle(&world, wall), &material);
        assert_eq!(drawn(&world, wall), (1.0, Draw::opaque()));
    }

    /// 0x00466FA5: a node of any other kind (here one with no mesh material, as an emitter's or a light's) is passed
    /// by: at 0 it is not hidden.
    #[test]
    fn a_node_of_another_kind_is_passed_by_at_zero() {
        let mut world = world();
        let (roof, _) = roof(&mut world);
        let other = world.spawn((Visibility::Inherited, CutAway)).id();
        fade(&mut world);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Hidden));
        assert_eq!(world.get::<Visibility>(other), Some(&Visibility::Inherited));
    }

    /// 0x004669A6-0x00466A18: between 0 and 1 the roof is drawn at the cutoff itself, blended, and shown.
    #[test]
    fn a_roof_between_zero_and_one_is_shown_faded_to_the_cutoff() {
        let mut world = world();
        let (roof, material) = roof(&mut world);
        halfway(&mut world);
        fade(&mut world);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Inherited));
        assert_eq!(drawn(&world, roof), (0.5, Draw::opaque().faded(FadeMode::Cutoff)));
        let shared = world.resource::<Assets<DaoStatic>>().get(&material).unwrap();
        assert_eq!(shared.params.misc.x, 1.0);
    }

    /// 0x00466987-0x004669A3: at 0 the roof is hidden and its material left as it was, never faded.
    #[test]
    fn a_roof_at_zero_is_hidden_with_its_material_untouched() {
        let mut world = world();
        let (roof, material) = roof(&mut world);
        fade(&mut world);
        assert_eq!(world.resource::<RoofFade>().shown, 0.0);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Hidden));
        assert!(world.get::<CameraFaded>(roof).is_none());
        assert_eq!(handle(&world, roof), &material);
        assert_eq!(drawn(&world, roof), (1.0, Draw::opaque()));
    }

    /// Returning the cutoff to 1 restores a previously faded cut-away mesh to its original opaque material and clears
    /// [`CameraFaded`], so roofs and upper walls never stay blended or transparent.
    #[test]
    fn a_roof_back_at_one_restores_its_original_material() {
        let mut world = world();
        let (roof, material) = roof(&mut world);
        halfway(&mut world);
        fade(&mut world);
        view(&mut world, 0.0, true);
        fade(&mut world);
        assert_eq!(world.resource::<RoofFade>().shown, 1.0);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Inherited));
        assert!(world.get::<CameraFaded>(roof).is_none());
        assert_eq!(handle(&world, roof), &material);
        assert_eq!(drawn(&world, roof), (1.0, Draw::opaque()));
    }

    /// A roof never faded keeps its own material at 1: a reset below the cutoff's height shows it as it was.
    #[test]
    fn a_roof_never_faded_keeps_its_own_material_at_one() {
        let mut world = world();
        let (roof, material) = roof(&mut world);
        view(&mut world, 0.0, true);
        fade(&mut world);
        assert_eq!(world.resource::<RoofFade>().shown, 1.0);
        assert!(world.get::<CameraFaded>(roof).is_none());
        assert_eq!(handle(&world, roof), &material);
        assert_eq!(drawn(&world, roof), (1.0, Draw::opaque()));
    }

    /// A roof faded to near-zero before hiding at 0 and then shown at 1 in a single jump (e.g. entering dialogue from
    /// tactical view or a camera reset) must restore full opacity instead of staying stuck transparent over `MshBlack`.
    #[test]
    fn a_roof_hidden_then_shown_at_once_restores_full_opacity() {
        let mut world = world();
        let (roof, material) = roof(&mut world);
        halfway(&mut world);
        fade(&mut world);
        view(&mut world, OVER, true);
        fade(&mut world);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Hidden));
        assert_eq!(drawn(&world, roof).0, 0.5);
        view(&mut world, 0.0, true);
        fade(&mut world);
        assert_eq!(world.resource::<RoofFade>().shown, 1.0);
        assert_eq!(world.get::<Visibility>(roof), Some(&Visibility::Inherited));
        assert!(world.get::<CameraFaded>(roof).is_none());
        assert_eq!(handle(&world, roof), &material);
        assert_eq!(drawn(&world, roof), (1.0, Draw::opaque()));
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
