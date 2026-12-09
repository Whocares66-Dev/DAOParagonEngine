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

use crate::scripting::Draws;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::rendering::model_lod_level::ModelLevel;
use paragon_core::rendering::model_node::{level_bit, lod_of_band_unavailable};
use paragon_core::world::World as RulesWorld;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::{ObjectId, Objects};

pub struct ModelLodPlugin;

impl Plugin for ModelLodPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            show_lod.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        );
    }
}

/// A creature's meshes, each with the levels of detail it is drawn at, and the level drawn now: a component of its
/// figure (figure.rs).
#[derive(Component)]
pub struct ModelLods {
    meshes: Vec<(Entity, u8)>,
    /// Logical LOD level matching the engine's band rules (reported by `ModelLevel` / `GetModelLodLevel`).
    lod: usize,
    /// Visual mesh LOD currently shown (kept at LOD0 when modern graphics enhancements are active to
    /// eliminate 10m normal-map and hair-card pop-in while preserving logical LOD band behavior).
    drawn_lod: usize,
    /// Whether [`show_lod`] has drawn a level yet: the model's first activation (`OnModelActivated` 0x00A5D660 in mode
    /// 0) is the creature's load, each later change of level a swap
    /// ([`paragon_core::world::creature::model_loaded::MODEL_LEVEL_SWAPPED`]).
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
        Self {
            meshes,
            lod: 0,
            drawn_lod: 0,
            activated: false,
        }
    }

    /// Whether a node is drawn at the level now: a mesh by its levels, any other node always.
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

    /// The level drawn now, as `GetModelLodLevel` (0x00695DE0) answers it.
    pub fn level(&self) -> i32 {
        self.lod as i32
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

/// Shows each creature's meshes of the level its band draws and hides the rest, where the level changed. A change after
/// the first is the exe's model of another level taking over (`AnimModelLods::ActivatePendingModel` 0x00A68910 ->
/// `AnimBase::OnModelActivated` 0x00A5D660 in mode 1), which calls back `CCCreature::OnModelLoaded` (0x006C04C0,
/// [`paragon_core::world::creature::model_loaded::on_model_loaded`]): `SetAppearance` (0x006C1400) hangs the callback
/// on every creature's model (0x006C1565).
///
/// `AnimBaseWield::LodLevelFromBand` (slot 0x44, 0x00A669C0) is this over a body with held items: the base slot's
/// choice (CALL 0x00A5D5D0 at 0x00A669CF) and, only where it answers a changed level (0x00A669D8), the reload of the
/// main and the off hand's models (+0x230 and +0x234, CALL 0x00A68DB0 at 0x00A669E9), each at its owner's level
/// (`GetOwnerLodLevel` 0x00A67AB0); the answer is the base slot's (0x00A669F9). A weapon's meshes are in its wielder's
/// `ModelLods` (level.rs `spawn_creature`), so the one level shown is the body's and both hands'.
///
/// Left: the walk over the two slots as two reloads (0x00A669E1), there being no reload per item here; and the second
/// argument, whether the game is not loading (0x00A669E8), which only chooses how `ReloadModel` asks for a file not yet
/// loaded (`RequestLodLikeCurrent` 0x00A68640 where it is 1): every level's files are spawned with the creature.
///
/// Each swap calls core's `OnModelLoaded` after every level has been recorded and drawn.
fn show_lod(
    mut commands: Commands,
    objects: Option<Res<Objects>>,
    enhancements: Option<Res<crate::render::enhancements::GraphicsEnhancements>>,
    mut frame: LodFrame,
) {
    let Some(objects) = objects else { return };
    let prefer_lod0 = enhancements.as_ref().is_some_and(|e| e.relief);
    let mut swapped = Vec::new();
    for (of, mut lods) in &mut frame.figures {
        let object = frame
            .draws
            .get(of.0)
            .ok()
            .and_then(|draws| frame.ids.get(draws.0).ok())
            .and_then(|&ObjectId(id)| objects.entity(id).map(|entity| (id, entity)));
        // A cut's own figure keeps the level its actor's bind forced (0x007CD160).
        let forced = frame.cut_figures.get(of.0).ok().and_then(|c| c.level);
        let lod = forced.unwrap_or_else(|| {
            let (unavailable, band) =
                object
                    .and_then(|(_, entity)| frame.models.get(entity).ok())
                    .map_or((0, None), |(model, creature)| {
                        (
                            model.map_or(0, |m| m.unavailable_levels),
                            creature.and_then(|c| c.model_levels.level),
                        )
                    });
            lod_of_band_unavailable(band, unavailable)
        });
        let has_lod0 = lods.meshes.iter().any(|&(_, levels)| levels & level_bit(0) != 0);
        let drawn_lod = if prefer_lod0 && forced.is_none() && has_lod0 {
            0
        } else {
            lod
        };
        // Effects read `GetModelLodLevel` (0x00695DE0) from the script object.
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
                if let Ok(mut shown) = frame.visibility.get_mut(mesh) {
                    let next = if levels & level_bit(drawn_lod) != 0 {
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
                        &mut f.game,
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
    figures: Query<'w, 's, (&'static crate::creature::figure::FigureOf, &'static mut ModelLods)>,
    draws: Query<'w, 's, &'static Draws>,
    ids: Query<'w, 's, &'static ObjectId>,
    cut_figures: Query<'w, 's, &'static crate::conversation::cutscene::Figure>,
    models: Query<'w, 's, (Option<&'static ModelState>, Option<&'static CreatureData>)>,
    levels: Query<'w, 's, &'static mut ModelLevel>,
    visibility: Query<'w, 's, &'static mut Visibility>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::figure::FigureOf;
    use crate::scripting::rules;

    /// A creature's figure: its body's level 0 and level 2 meshes, and the same of its two held items (main and off
    /// hand, AnimBaseWield +0x230 and +0x234), all in the figure's one `ModelLods`, as `spawn_creature` puts a weapon's
    /// files.
    struct Fixture {
        app: App,
        object: u32,
        figure: Entity,
        /// (level 0 mesh, level 2 mesh) of the body, the main hand and the off hand.
        parts: [(Entity, Entity); 3],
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
        let parts = [(); 3].map(|_| (mesh(true), mesh(false)));
        let lods = parts
            .iter()
            .flat_map(|&(l0, l2)| [(l0, level_bit(0)), (l2, level_bit(2) | level_bit(3))])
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

        fn unavailable(&mut self, mask: u8) {
            let world = self.app.world_mut();
            let entity = world.resource::<Objects>().entity(self.object).unwrap();
            world.get_mut::<ModelState>(entity).unwrap().unavailable_levels = mask;
        }
    }

    /// 0x00A669D8 / 0x00A669E9: a band whose level is another than the one held changes the main and off hand's models
    /// with the body's: each of the three draws its level 2 meshes and hides its level 0 ones.
    #[test]
    fn lod_level_from_band_0x00a669c0_a_changed_level_changes_both_held_items() {
        let mut f = fixture();
        f.band(0);
        f.band(2);
        for (i, &(l0, l2)) in f.parts.iter().enumerate() {
            assert!(!f.shown(l0) && f.shown(l2), "part {i}");
        }
        f.band(0);
        for (i, &(l0, l2)) in f.parts.iter().enumerate() {
            assert!(f.shown(l0) && !f.shown(l2), "part {i}");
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
        for &(l0, l2) in &f.parts[1..] {
            assert!(f.shown(l0) && !f.shown(l2));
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
        for (i, &(l0, l2)) in f.parts.iter().enumerate() {
            assert!(!f.shown(l0) && f.shown(l2), "part {i}");
        }
    }

    /// 0x00A669F9: the answer is the base slot's, whether the level changed: the level held moves with a changed level
    /// and stays where the band's level is the one held.
    #[test]
    fn lod_level_from_band_0x00a669c0_answers_whether_the_level_changed() {
        let mut f = fixture();
        f.band(0);
        assert_eq!(f.level(), 0);
        f.band(3);
        assert_eq!(f.level(), 3);
        let world = f.app.world();
        let entity = world.resource::<Objects>().entity(f.object).unwrap();
        assert_eq!(world.get::<ModelLevel>(entity).unwrap().0, 3);
        f.unavailable(level_bit(2) | level_bit(3));
        f.band(2);
        assert_eq!(f.level(), 0);
        f.band(0);
        assert_eq!(f.level(), 0);
    }

    /// With modern graphics enhancements enabled, logical `ModelLevel` still tracks the engine's
    /// band rules while visible meshes stay on LOD0 to prevent 10m normal-map and hair pop-in.
    #[test]
    fn enhanced_graphics_keeps_visual_meshes_on_lod0_while_preserving_logical_band() {
        let mut f = fixture();
        f.app
            .insert_resource(crate::render::enhancements::GraphicsEnhancements::default());
        f.band(0);
        f.band(2);
        assert_eq!(f.level(), 2);
        let world = f.app.world();
        let entity = world.resource::<Objects>().entity(f.object).unwrap();
        assert_eq!(world.get::<ModelLevel>(entity).unwrap().0, 2);
        for (i, &(l0, l2)) in f.parts.iter().enumerate() {
            assert!(f.shown(l0) && !f.shown(l2), "part {i} stays visually LOD0");
        }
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
}
