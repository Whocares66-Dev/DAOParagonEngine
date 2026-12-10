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
use paragon_core::rendering::model_node::lod_of_band_unavailable;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::{ObjectId, Objects};

pub struct ModelLodPlugin;

impl Plugin for ModelLodPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            show_lod
                .before(crate::camera::CameraFadeSystems)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        );
    }
}

/// A creature's max-LOD (LOD0) meshes and its logical distance band level: a component of its
/// figure (figure.rs). Visual meshes are never swapped to lower LODs on modern hardware; `lod`
/// preserves the engine's logical band level for `ModelLevel` / `GetModelLodLevel`, AI update
/// throttling, look-at, audio, and `OnModelLoaded` callbacks.
#[derive(Component)]
pub struct ModelLods {
    meshes: Vec<Entity>,
    /// Logical LOD level matching the engine's band rules (reported by `ModelLevel` / `GetModelLodLevel`).
    lod: usize,
    /// Whether [`show_lod`] has activated this model yet: the model's first activation (`OnModelActivated` 0x00A5D660 in
    /// mode 0) is the creature's load, each later logical band change fires
    /// [`paragon_core::world::creature::model_loaded::MODEL_LEVEL_SWAPPED`].
    activated: bool,
}

#[cfg(test)]
impl crate::creature::figure::Holds for ModelLods {
    fn held(&self) -> Vec<Entity> {
        self.meshes.clone()
    }
}

impl ModelLods {
    pub fn new(meshes: Vec<Entity>) -> Self {
        Self {
            meshes,
            lod: 0,
            activated: false,
        }
    }

    /// Whether a node is drawn at the current LOD: always true since only max-LOD (LOD0) meshes are spawned.
    pub fn shows(&self, _node: Entity) -> bool {
        true
    }

    /// The logical LOD level now, as `GetModelLodLevel` (0x00695DE0) answers it.
    pub fn level(&self) -> i32 {
        self.lod as i32
    }

    /// The entities of the model's meshes.
    pub fn mesh_entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.meshes.iter().copied()
    }

    /// The model's first mesh: another each time the model is built (its meshes are made again).
    #[cfg(any(feature = "gui", test))]
    pub fn first_mesh(&self) -> Option<Entity> {
        self.meshes.first().copied()
    }
}

/// Tracks each creature's logical LOD band (`ModelLevel` / `GetModelLodLevel`) and notifies
/// `CCCreature::OnModelLoaded` when the logical level changes, while keeping all visual meshes
/// permanently at max LOD (LOD0) with zero mesh swapping.
fn show_lod(mut commands: Commands, objects: Option<Res<Objects>>, mut frame: LodFrame) {
    let Some(objects) = objects else { return };
    let mut swapped = Vec::new();
    for (of, mut lods) in &mut frame.figures {
        let object = frame
            .draws
            .get(of.0)
            .ok()
            .and_then(|draws| frame.ids.get(draws.0).ok())
            .and_then(|&ObjectId(id)| objects.entity(id).map(|entity| (id, entity)));
        // A cut's own figure keeps the logical level its actor's bind forced (0x007CD160).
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
        if lod == lods.lod {
            continue;
        }
        lods.lod = lod;
        if !first && let Some((id, _)) = object {
            swapped.push(id);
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::figure::FigureOf;
    use crate::scripting::rules;
    use paragon_core::rendering::model_node::level_bit;

    /// A creature's figure with its body and two held items' max-LOD meshes in one `ModelLods`.
    struct Fixture {
        app: App,
        object: u32,
        figure: Entity,
        parts: [Entity; 3],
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
        let parts = [(); 3].map(|_| app.world_mut().spawn((Visibility::Inherited, ChildOf(figure))).id());
        app.world_mut()
            .entity_mut(figure)
            .insert(ModelLods::new(parts.to_vec()));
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

    /// Visual meshes stay permanently visible at max LOD across all distance bands while logical
    /// `ModelLevel` tracks the engine's band rules.
    #[test]
    fn visual_meshes_always_stay_max_lod_across_bands() {
        let mut f = fixture();
        for band in [0, 2, 3, 0] {
            f.band(band);
            assert_eq!(f.level(), band);
            for (i, &mesh) in f.parts.iter().enumerate() {
                assert!(f.shown(mesh), "part {i} stays visible at band {band}");
            }
        }
    }

    /// Logical `ModelLevel` respects unavailable-level fallback without touching mesh visibility.
    #[test]
    fn logical_level_tracks_unavailable_fallback_without_touching_visibility() {
        let mut f = fixture();
        f.band(0);
        let marked = f.parts[1];
        *f.app.world_mut().get_mut::<Visibility>(marked).unwrap() = Visibility::Visible;
        f.unavailable(level_bit(3));
        f.band(3);
        assert_eq!(f.level(), 2);
        assert_eq!(f.app.world().get::<Visibility>(marked), Some(&Visibility::Visible));
        f.unavailable(level_bit(2) | level_bit(3));
        f.band(2);
        assert_eq!(f.level(), 0);
        let world = f.app.world();
        let entity = world.resource::<Objects>().entity(f.object).unwrap();
        assert_eq!(world.get::<ModelLevel>(entity).unwrap().0, 0);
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
