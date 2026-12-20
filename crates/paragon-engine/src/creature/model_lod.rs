//! A creature's models by its level of detail (issue #111): the game draws a creature further off with its parts' lower
//! models, `<part>_2` and `<part>_3` (hm_arm_meda_2.mmh for hm_arm_meda_0.mmh), whose materials are the `_l2` and `_l3`
//! .mao (pm_arm_meda_l2.mao) naming Character.mat's L2 and L3 semantics, drawn by Char2.vsh and the Ch2 family (no
//! normal map, two bones a vertex). Read in the GOG exe, 2026-10-23:
//!
//! - **The level is the creature's band**, the LodManager's (0x00C33B20; DAOLib dev/PARTY.md:529 on), which the band
//!   pass hands each object (0x006184E0, through object slot 0x144) and its model holder stores at +0x150 (`AnimBase`
//!   slot 0x44, 0x00A5D5D0). Paragon's band is `scripting/performer.rs`'s `lod_bands`, kept on the script world
//!   (`paragon_core::rendering::lod_band::band`), the one the AI level is made from too.
//! - **The band gives the level** by the fallback order g_modelLodOrder (0x00B03B98, via 0x00617020: a band's row, no
//!   band taken as 0's) and the holder's unavailable levels (0x00A5CB10: holder +0x15C, with bit 1 always set): the
//!   first of the row not unavailable. So band 0 draws level 0, band 2 level 2, band 3 level 3; level 1 is never drawn.
//!   A changed level reloads the model (0x00A68DB0) and, for AnimBaseWield, AnimBaseHead and AnimBaseParts
//!   (0x00A669C0), its two held items'.
//! - **Each level's file** is `character::lod_file` (0x00A67BE0).
//!
//! Here every level's files are spawned with the creature (level.rs `spawn_creature`) and the meshes of the level drawn
//! shown, the others hidden, rather than the model loaded again.
//!
//! - **A head's parts** change level with the body (AnimBaseHead, the same slot): a face's and a hair's `_2` and `_3`
//!   files, whose Face.mat and HairAlpha.mat LOD2 and LOD3 semantics are Char2.vsh with Face2.psh and Hair2.vsh with
//!   Hair2.psh (shaders/dao_character.wesl). A morph is put on a lower head by node name: its material parameters at
//!   every level, its vertices only where their count is the mesh's (0x005696E0, 0x0057D430; level.rs
//!   `spawn_creature`), so a head further off has its base model's shape. The eyes and lashes are not drawn at levels 2
//!   and 3: `BuildAppearanceModel` (0x006C0DE0) puts their names on the holder's lists for those levels
//!   (`AnimBase::AddLodModelName` 0x00A60B30), and `lod_file` answers no file for a name on its level's list.
//!
//! Who sets holder +0x15C (`CCObject::SetUnavailableLevels` 0x00695220's callers): the clones set 14
//! ([`paragon_core::rendering::model_node::CLONE_UNAVAILABLE_LEVELS`]: levels 1 to 3 unavailable), the paperdoll's
//! (0x007B86BE, 0x007C1110), the portrait renderer's (0x007F4009, 0x007F454B), the party picker's stage (0x0076635C)
//! and character creation's (0x007C0736); a creature leaving the party or the followers is set 0, none unavailable
//! (`CCParty::Remove` 0x00637913, `ForScript_RemoveNonPartyFollower` 0x00631E79); `RestoreLodState` (0x006952CA) puts
//! back +0x420. A cutscene's actor is pinned to one level by `EC::Cutscene::Actor::ForceModelLevel` (0x007CD160, from
//! `Actor::Bind` 0x007E39C6): every level but its CutsceneActorLod unavailable (`ModelState::force_model_level`). A
//! world creature's levels are its object's (`ModelState::unavailable_levels`), which [`show_lod`] reads.

use crate::render::enhancements::{GraphicsEnhancements, LodDistanceMode};
use crate::scripting::Draws;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::rendering::lod_band::band_of;
use paragon_core::rendering::model_lod_level::ModelLevel;
use paragon_core::rendering::model_node::{level_bit, lod_of_band_unavailable};
use paragon_core::world::World as RulesWorld;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::{ObjectId, Objects};

pub(crate) fn register(app: &mut App) {
    app.add_systems(
        PostUpdate,
        show_lod
            .after(TransformSystems::Propagate)
            .before(crate::camera::CameraFadeSystems)
            .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
    );
}

/// Semantic node visibility (`IRenderableNode::flags` bit `0x400`: decapitation neck stump, decapitated head parts,
/// `HideNode`/`ShowNode` clip events), tracked independently from [`ModelLods`] so LOD switches never unhide a
/// semantically hidden node.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NodeHidden(pub bool);

/// A creature's meshes, each with the levels of detail it is drawn at, and the logical and visual levels active now:
/// a component of its figure (figure.rs).
#[derive(Component)]
pub struct ModelLods {
    meshes: Vec<(Entity, u8)>,
    /// Number of leading entries in `meshes` belonging to the body/head (before weapon attachments).
    body_mesh_count: usize,
    /// Logical LOD level matching the engine's band rules (reported by `ModelLevel` / `GetModelLodLevel`).
    lod: usize,
    /// Visual mesh LOD currently shown (scaled by [`GraphicsEnhancements::lod_distance`]).
    drawn_lod: usize,
    /// Previous visual band for distance hysteresis when computing [`Self::drawn_lod`].
    visual_band: Option<i32>,
    /// Whether [`show_lod`] has activated this model yet: the model's first activation (`OnModelActivated` 0x00A5D660 in
    /// mode 0) is the creature's load, each later logical band change fires
    /// [`paragon_core::world::creature::model_loaded::MODEL_LEVEL_SWAPPED`].
    activated: bool,
}

#[cfg(test)]
impl crate::creature::figure::Holds for ModelLods {
    fn held(&self) -> Vec<Entity> {
        self.meshes.iter().map(|m| m.0).collect()
    }
}

impl ModelLods {
    pub fn new(meshes: Vec<(Entity, u8)>) -> Self {
        let body_mesh_count = meshes.len();
        Self::with_body_count(meshes, body_mesh_count)
    }

    pub fn with_body_count(meshes: Vec<(Entity, u8)>, body_mesh_count: usize) -> Self {
        Self {
            body_mesh_count: body_mesh_count.min(meshes.len()),
            meshes,
            lod: 0,
            drawn_lod: 0,
            visual_band: None,
            activated: false,
        }
    }

    /// Replaces the trailing weapon-attachment meshes after an in-place weapon swap (`BuildModel` 0x006BDC70 ->
    /// `0x006B19B0`), preserving body/head meshes and current LOD activation state. Returns the active visual LOD
    /// level so callers can apply initial `Visibility` to the newly spawned weapon meshes.
    pub fn replace_weapon_meshes(&mut self, weapon_meshes: Vec<(Entity, u8)>) -> usize {
        self.meshes.truncate(self.body_mesh_count);
        self.meshes.extend(weapon_meshes);
        self.drawn_lod
    }

    /// Whether a node is drawn at the visual level now: a mesh by its levels, any other node always.
    pub fn shows(&self, node: Entity) -> bool {
        self.shows_at(node, self.drawn_lod)
    }

    /// Whether a node is drawn at a level: a mesh by its levels, any other node always.
    pub fn shows_at(&self, node: Entity, lod: usize) -> bool {
        self.meshes
            .iter()
            .find(|m| m.0 == node)
            .is_none_or(|&(_, levels)| levels & level_bit(lod) != 0)
    }

    /// The logical LOD level now, as `GetModelLodLevel` (0x00695DE0) answers it.
    pub fn level(&self) -> i32 {
        self.lod as i32
    }

    /// The visual LOD level currently shown on the figure's meshes.
    #[cfg(test)]
    pub fn drawn_level(&self) -> usize {
        self.drawn_lod
    }

    /// The entities of the model's meshes.
    pub fn mesh_entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.meshes.iter().map(|m| m.0)
    }

    /// The model's first mesh: another each time the model is built (its meshes are made again).
    #[cfg(any(feature = "gui", test))]
    pub fn first_mesh(&self) -> Option<Entity> {
        self.meshes.first().map(|&(mesh, _)| mesh)
    }
}

/// Shows each creature's meshes of the visual LOD selected by [`GraphicsEnhancements::lod_distance`] and hides the
/// rest, while keeping logical `ModelLevel` / `GetModelLodLevel` and `CCCreature::OnModelLoaded` callbacks on exact
/// vanilla distance bands (`lod_of_band_unavailable`).
fn show_lod(
    mut commands: Commands,
    objects: Option<Res<Objects>>,
    enhancements: Option<Res<GraphicsEnhancements>>,
    layout_origin: Option<Res<paragon_core::game::performing::LayoutOrigin>>,
    mode: Option<Res<State<paragon_core::gui::GameMode>>>,
    mut last_lod_mode: Local<Option<LodDistanceMode>>,
    mut frame: LodFrame,
) {
    let Some(objects) = objects else { return };
    let lod_mode = enhancements.map_or(LodDistanceMode::X1, |e| e.lod_distance);
    let mode_changed = *last_lod_mode != Some(lod_mode);
    if mode_changed {
        *last_lod_mode = Some(lod_mode);
    }
    let cutscene = mode.is_some_and(|m| *m.get() == paragon_core::gui::GameMode::Cutscene);
    let viewer_world = layout_origin
        .and_then(|o| o.0)
        .map(|origin| {
            let game_pos = Vec3::from_array(origin.to_array());
            frame.roots.single().ok().map_or_else(
                || crate::coords::to_bevy(game_pos),
                |root| root.transform_point(game_pos),
            )
        })
        .or_else(|| frame.cameras.iter().next().map(GlobalTransform::translation));

    let mut swapped = Vec::new();
    for (of, mut lods, figure_at) in &mut frame.figures {
        let draw_entry = frame.draws.get(of.0).ok();
        // A cut's own figure keeps the level its actor's bind forced (0x007CD160).
        let forced = frame.cut_figures.get(of.0).ok().and_then(|c| c.level);
        // Active creatures still publish their logical LOD while their animation is off scene.
        if forced.is_none()
            && lods.activated
            && let Some((draws, _, true)) = draw_entry
            && !frame.activity.get(draws.0).is_ok_and(|a| a.active)
        {
            continue;
        }
        let object = draw_entry
            .and_then(|(draws, _, _)| frame.ids.get(draws.0).ok())
            .and_then(|&ObjectId(id)| objects.entity(id).map(|entity| (id, entity)));
        let (unavailable, band) =
            object
                .and_then(|(_, entity)| frame.models.get(entity).ok())
                .map_or((0, None), |(model, creature)| {
                    (
                        model.map_or(0, |m| m.unavailable_levels),
                        creature.and_then(|c| c.model_levels.level),
                    )
                });
        let lod = forced.unwrap_or_else(|| lod_of_band_unavailable(band, unavailable));
        let has_lod0 = lods.meshes.iter().any(|&(_, levels)| levels & level_bit(0) != 0);
        let drawn_lod = if let Some(forced_lod) = forced {
            forced_lod
        } else {
            match lod_mode.multiplier() {
                None => {
                    lods.visual_band = Some(0);
                    if has_lod0 { 0 } else { lod }
                }
                Some(mult) => {
                    let figure_world = figure_at
                        .or_else(|| draw_entry.and_then(|(_, at, _)| at))
                        .map(GlobalTransform::translation);
                    if let (Some(viewer), Some(pos)) = (viewer_world, figure_world) {
                        let scaled_distance = pos.distance(viewer) / mult;
                        let prev = if mode_changed { None } else { lods.visual_band };
                        let vband = band_of(scaled_distance, prev, cutscene);
                        lods.visual_band = Some(vband);
                        lod_of_band_unavailable(Some(vband), unavailable)
                    } else {
                        lods.visual_band = band;
                        lod
                    }
                }
            }
        };

        // Effects, audio, look-at, and AI throttling read `GetModelLodLevel` (0x00695DE0) from the script object.
        if let Some((_, entity)) = object {
            if let Ok(mut level) = frame.levels.get_mut(entity) {
                level.set_if_neq(ModelLevel(lod as i32));
            } else {
                commands.entity(entity).insert(ModelLevel(lod as i32));
            }
        }

        let first = !lods.activated;
        if first {
            lods.activated = true;
        }
        let logical_changed = lod != lods.lod;
        let visual_changed = drawn_lod != lods.drawn_lod;
        if !logical_changed && !visual_changed {
            continue;
        }
        lods.lod = lod;
        lods.drawn_lod = drawn_lod;
        if !first
            && logical_changed
            && let Some((id, _)) = object
        {
            swapped.push(id);
        }
        if visual_changed {
            for &(mesh, levels) in &lods.meshes {
                if let Ok((mut shown, hidden)) = frame.visibility.get_mut(mesh) {
                    let next = if !hidden.is_some_and(|h| h.0) && levels & level_bit(drawn_lod) != 0 {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    };
                    shown.set_if_neq(next);
                }
            }
        }
    }
    if !swapped.is_empty() {
        commands.queue(move |world: &mut World| {
            RulesWorld::from_ecs_mut(world).with_installed_tables(|f| {
                for object in swapped {
                    paragon_core::world::creature::model_loaded::on_model_loaded(
                        f,
                        object,
                        paragon_core::world::creature::model_loaded::MODEL_LEVEL_SWAPPED,
                    );
                }
            }); // CALL [+0x160] at 0x00A5D6A7
        });
    }
}

#[derive(SystemParam)]
struct LodFrame<'w, 's> {
    figures: Query<
        'w,
        's,
        (
            &'static crate::creature::figure::FigureOf,
            &'static mut ModelLods,
            Option<&'static GlobalTransform>,
        ),
    >,
    draws: Query<
        'w,
        's,
        (
            &'static Draws,
            Option<&'static GlobalTransform>,
            Has<crate::creature::pose_gate::DormantAnimation>,
        ),
    >,
    activity: Query<'w, 's, &'static paragon_core::world::state::activity::Activity>,
    ids: Query<'w, 's, &'static ObjectId>,
    cut_figures: Query<'w, 's, &'static crate::conversation::cutscene::Figure>,
    models: Query<'w, 's, (Option<&'static ModelState>, Option<&'static CreatureData>)>,
    levels: Query<'w, 's, &'static mut ModelLevel>,
    visibility: Query<'w, 's, (&'static mut Visibility, Option<&'static NodeHidden>)>,
    roots: Query<'w, 's, &'static GlobalTransform, With<crate::world::level::LevelRoot>>,
    cameras: Query<'w, 's, &'static GlobalTransform, With<crate::render::render_path::PathCamera>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::figure::FigureOf;
    use crate::scripting::rules;

    /// A creature's figure: its body's level 0, level 2, and level 3 meshes, and the same of its two held items
    /// (main and off hand, AnimBaseWield +0x230 and +0x234), all in the figure's one `ModelLods`.
    struct Fixture {
        app: App,
        object: u32,
        figure: Entity,
        /// `(level 0, level 2, level 3)` meshes of the body, the main hand, and the off hand.
        parts: [(Entity, Entity, Entity); 3],
    }

    fn fixture() -> Fixture {
        let mut app = App::new();
        app.add_systems(Update, show_lod);
        let mut w = RulesWorld::default();
        let object = {
            let here = w.place(w.hero()).unwrap().area;
            w.add(
                paragon_core::world::state::object::ObjectType::Creature,
                "wielder",
                "",
                here,
                Default::default(),
            )
        };
        rules::rules_into(app.world_mut(), w);
        let creature = crate::scripting::objects::spawn_drawing(app.world_mut(), object, ());
        let figure = app.world_mut().spawn((FigureOf(creature), Visibility::default())).id();
        let mut mesh = |shown: bool| {
            let v = if shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            app.world_mut().spawn((v, ChildOf(figure))).id()
        };
        let parts = [(); 3].map(|_| (mesh(true), mesh(false), mesh(false)));
        let lods = parts
            .iter()
            .flat_map(|&(l0, l2, l3)| [(l0, level_bit(0)), (l2, level_bit(2)), (l3, level_bit(3))])
            .collect();
        app.world_mut().entity_mut(figure).insert(ModelLods::new(lods));
        Fixture {
            app,
            object,
            figure,
            parts,
        }
    }

    impl Fixture {
        fn band(&mut self, band: i32) {
            paragon_core::rendering::lod_band::set_band(
                RulesWorld::from_ecs_mut(self.app.world_mut()),
                self.object,
                Some(band),
            );
            self.app.update();
        }

        fn shown(&self, mesh: Entity) -> bool {
            self.app.world().get::<Visibility>(mesh) != Some(&Visibility::Hidden)
        }

        fn level(&self) -> i32 {
            self.app.world().get::<ModelLods>(self.figure).unwrap().level()
        }

        fn drawn_level(&self) -> usize {
            self.app.world().get::<ModelLods>(self.figure).unwrap().drawn_level()
        }

        fn unavailable(&mut self, mask: u8) {
            let world = self.app.world_mut();
            let entity = world.resource::<Objects>().entity(self.object).unwrap();
            world.get_mut::<ModelState>(entity).unwrap().unavailable_levels = mask;
        }
    }

    #[test]
    fn an_active_off_scene_creature_still_updates_its_logical_level() {
        let mut f = fixture();
        f.band(0);
        let world = f.app.world_mut();
        let root = world.get::<FigureOf>(f.figure).unwrap().0;
        let object = world.get::<Draws>(root).unwrap().0;
        world
            .get_mut::<paragon_core::world::state::activity::Activity>(object)
            .unwrap()
            .active = true;
        world
            .entity_mut(root)
            .insert(crate::creature::pose_gate::DormantAnimation);
        f.band(2);
        assert_eq!(f.app.world().get::<ModelLevel>(object).unwrap().0, 2);
    }

    /// 0x00A669D8 / 0x00A669E9: a band whose level is another than the one held changes the main and off hand's models
    /// with the body's: each of the three draws its level 2 meshes and hides its level 0 ones.
    #[test]
    fn lod_level_from_band_0x00a669c0_a_changed_level_changes_both_held_items() {
        let mut f = fixture();
        f.band(0);
        f.band(2);
        for (i, &(l0, l2, l3)) in f.parts.iter().enumerate() {
            assert!(!f.shown(l0) && f.shown(l2) && !f.shown(l3), "part {i}");
        }
        f.band(0);
        for (i, &(l0, l2, l3)) in f.parts.iter().enumerate() {
            assert!(f.shown(l0) && !f.shown(l2) && !f.shown(l3), "part {i}");
        }
    }

    /// 0x00A669D8: a band whose level is the one held reloads nothing, the held items included: a level 2 unavailable
    /// leaves band 2 on level 0, and no mesh is touched (a visibility set from outside stays).
    #[test]
    fn lod_level_from_band_0x00a669c0_the_same_level_reloads_nothing() {
        let mut f = fixture();
        f.band(0);
        let marked = f.parts[1].0;
        *f.app.world_mut().get_mut::<Visibility>(marked).unwrap() = Visibility::Visible;
        f.unavailable(level_bit(2));
        f.band(2);
        assert_eq!(f.level(), 0);
        assert_eq!(f.app.world().get::<Visibility>(marked), Some(&Visibility::Visible));
        for &(l0, l2, l3) in &f.parts[1..] {
            assert!(f.shown(l0) && !f.shown(l2) && !f.shown(l3));
        }
    }

    /// `ReloadModel` (0x00A68DB0) takes a held item's level from its owner (`GetOwnerLodLevel`): with level 3
    /// unavailable, band 3 draws the body at level 2, and the weapons at level 2 with it, not at the band's 3.
    #[test]
    fn lod_level_from_band_0x00a669c0_held_items_take_the_bodys_level() {
        let mut f = fixture();
        f.band(0);
        f.unavailable(level_bit(3));
        f.band(3);
        assert_eq!(f.level(), 2);
        for (i, &(l0, l2, l3)) in f.parts.iter().enumerate() {
            assert!(!f.shown(l0) && f.shown(l2) && !f.shown(l3), "part {i}");
        }
    }

    /// `LodDistanceMode` scales visual creature LOD distances uniformly (`1x`/`2x`/`4x`/`8x`/`Max`) and updates live
    /// without altering logical `ModelLevel` (`GetModelLodLevel`).
    #[test]
    fn lod_distance_mode_scales_visual_lod_live_while_preserving_logical_band() {
        let mut f = fixture();
        f.app
            .world_mut()
            .spawn((crate::render::render_path::PathCamera, GlobalTransform::IDENTITY));
        // Creature stands 65 m from the camera: vanilla band 3 (> 29.5 m).
        f.app
            .world_mut()
            .entity_mut(f.figure)
            .insert(GlobalTransform::from_translation(Vec3::new(65.0, 0.0, 0.0)));
        f.app.insert_resource(GraphicsEnhancements {
            lod_distance: LodDistanceMode::X1,
            ..default()
        });
        f.band(3);

        // 1x: 65 m -> visual LOD3, logical 3.
        assert_eq!(f.level(), 3);
        assert_eq!(f.drawn_level(), 3);
        for &(l0, l2, l3) in &f.parts {
            assert!(!f.shown(l0) && !f.shown(l2) && f.shown(l3));
        }

        // 2x: 65 / 2 = 32.5 m (> 29.5 m) -> still visual LOD3, logical 3.
        f.app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X2;
        f.app.update();
        assert_eq!(f.level(), 3);
        assert_eq!(f.drawn_level(), 3);

        // 4x: 65 / 4 = 16.25 m (in 10.5..29 m) -> live swap to visual LOD2, logical stays 3!
        f.app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X4;
        f.app.update();
        assert_eq!(f.level(), 3);
        assert_eq!(f.drawn_level(), 2);
        for &(l0, l2, l3) in &f.parts {
            assert!(!f.shown(l0) && f.shown(l2) && !f.shown(l3));
        }

        // 8x: 65 / 8 = 8.125 m (< 10 m) -> live swap to visual LOD0, logical stays 3!
        f.app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X8;
        f.app.update();
        assert_eq!(f.level(), 3);
        assert_eq!(f.drawn_level(), 0);
        for &(l0, l2, l3) in &f.parts {
            assert!(f.shown(l0) && !f.shown(l2) && !f.shown(l3));
        }

        // Back to 1x -> live swap back to visual LOD3.
        f.app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X1;
        f.app.update();
        assert_eq!(f.drawn_level(), 3);

        // Max -> always visual LOD0 regardless of distance, logical stays 3!
        f.app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::Max;
        f.app.update();
        assert_eq!(f.level(), 3);
        assert_eq!(f.drawn_level(), 0);
        let world = f.app.world();
        let entity = world.resource::<Objects>().entity(f.object).unwrap();
        assert_eq!(world.get::<ModelLevel>(entity).unwrap().0, 3);
        for &(l0, l2, l3) in &f.parts {
            assert!(f.shown(l0) && !f.shown(l2) && !f.shown(l3));
        }
    }

    /// LOD switches must respect semantic [`NodeHidden`] state (e.g. `NeckM1` decapitation stump hidden at spawn,
    /// decapitated head parts, or `HideNode` clip events) so hidden nodes never pop back into view on LOD transitions.
    #[test]
    fn lod_switch_preserves_semantic_node_hidden_state() {
        let mut f = fixture();
        let (stump_l0, stump_l2, stump_l3) = f.parts[0];
        let (head_l0, head_l2, _) = f.parts[1];
        for mesh in [stump_l0, stump_l2, stump_l3] {
            f.app
                .world_mut()
                .entity_mut(mesh)
                .insert((Visibility::Hidden, NodeHidden(true)));
        }

        // Switching LOD0 -> LOD2 -> LOD0 must keep semantically hidden meshes hidden.
        f.band(0);
        f.band(2);
        assert!(!f.shown(stump_l0) && !f.shown(stump_l2) && !f.shown(stump_l3));
        assert!(!f.shown(head_l0) && f.shown(head_l2));

        // Simulate decapitation: head parts become semantically hidden, stump becomes semantically shown.
        for mesh in [head_l0, head_l2] {
            f.app
                .world_mut()
                .entity_mut(mesh)
                .insert((Visibility::Hidden, NodeHidden(true)));
        }
        for mesh in [stump_l0, stump_l2, stump_l3] {
            f.app.world_mut().entity_mut(mesh).insert(NodeHidden(false));
        }

        f.band(0);
        assert!(f.shown(stump_l0) && !f.shown(stump_l2) && !f.shown(stump_l3));
        assert!(!f.shown(head_l0) && !f.shown(head_l2));
    }
}

#[cfg(test)]
mod figure_tests {
    use super::*;
    use crate::creature::figure::fixture::{change_shape, dangling, draw};
    use crate::scripting::rules;

    /// The level of detail is shown on the meshes of the figure the creature has, and a figure made again has its own.
    #[test]
    fn the_levels_follow_the_figure() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), Default::default());
        app.add_systems(Update, show_lod);
        let creature = app.world_mut().spawn(Transform::IDENTITY).id();
        let mut drawn = draw(app.world_mut(), creature, false);
        for _ in 0..3 {
            app.update();
            drawn = change_shape(app.world_mut(), creature, true);
        }
        app.update();
        let mesh = app
            .world()
            .get::<ModelLods>(drawn.figure)
            .and_then(ModelLods::first_mesh);
        assert!(mesh.is_some_and(|m| app.world().get_entity(m).is_ok()));
        assert!(dangling(app.world_mut()).is_empty());
    }

    #[test]
    fn replace_weapon_meshes_preserves_body_meshes_and_active_lod_state() {
        let mut world = World::new();
        let body_a = world.spawn_empty().id();
        let body_b = world.spawn_empty().id();
        let old_sword = world.spawn_empty().id();
        let new_bow = world.spawn_empty().id();
        let new_quiver = world.spawn_empty().id();

        let mut lods = ModelLods::with_body_count(vec![(body_a, 1), (body_b, 1 | 4), (old_sword, 1)], 2);
        lods.drawn_lod = 2;
        lods.activated = true;

        let drawn_lod = lods.replace_weapon_meshes(vec![(new_bow, 1 | 4), (new_quiver, 1)]);
        assert_eq!(drawn_lod, 2);
        assert!(lods.activated);
        let entities: Vec<Entity> = lods.mesh_entities().collect();
        assert_eq!(entities, vec![body_a, body_b, new_bow, new_quiver]);
        assert!(
            lods.shows(new_bow),
            "new weapon with LOD2 bit is visible at drawn_lod=2"
        );
        assert!(
            !lods.shows(new_quiver),
            "new weapon without LOD2 bit is hidden at drawn_lod=2"
        );
    }
}
