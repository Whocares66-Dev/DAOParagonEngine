//! A creature's models by its level of detail (issue #111): the game draws a creature further off with its parts'
//! lower models, `<part>_2` and `<part>_3` (hm_arm_meda_2.mmh for hm_arm_meda_0.mmh), whose materials are the `_l2` and
//! `_l3` .mao (pm_arm_meda_l2.mao) naming Character.mat's L2 and L3 semantics, drawn by Char2.vsh and the Ch2 family
//! (no normal map, two bones a vertex). Read in the GOG exe, 2026-10-23:
//!
//! - **The level is the creature's band**, the LodManager's (0x00C33B20; DAOLib dev/PARTY.md:529 on), which the band
//!   pass hands each object (0x006184E0, through object slot 0x144) and its model holder stores at +0x150 (`AnimBase`
//!   slot 0x44, 0x00A5D5D0). Paragon's band is `scripting/performer.rs`'s `lod_bands`, kept on the script world
//!   (`paragon_core::band`), the one the AI level is made from too.
//! - **The band gives the level** by the fallback order g_modelLodOrder (0x00B03B98, via 0x00617020: a band's row,
//!   no band taken as 0's) and the holder's unavailable levels (0x00A5CB10: holder +0x15C, with bit 1 always set):
//!   the first of the row not unavailable. So band 0 draws level 0, band 2 level 2, band 3 level 3; level 1 is never
//!   drawn. A changed level reloads the model (0x00A68DB0) and, for AnimBaseWield, AnimBaseHead and AnimBaseParts
//!   (0x00A669C0), its two held items'.
//! - **Each level's file** is `character::lod_file` (0x00A67BE0).
//!
//! Here every level's files are spawned with the creature (level.rs `spawn_creature`) and the meshes of the level
//! drawn shown, the others hidden, rather than the model loaded again.
//!
//! - **A head's parts** change level with the body (AnimBaseHead, the same slot): a face's and a hair's `_2` and `_3`
//!   files, whose Face.mat and HairAlpha.mat LOD2 and LOD3 semantics are Char2.vsh with Face2.psh and Hair2.vsh with
//!   Hair2.psh (shaders/dao_character.wesl). A morph is put on a lower head by node name: its material parameters at
//!   every level, its vertices only where their count is the mesh's (0x005696E0, 0x0057D430; level.rs
//!   `spawn_creature`), so a head further off has its base model's shape. The eyes and lashes are not drawn at
//!   levels 2 and 3: `BuildAppearanceModel` (0x006C0DE0) puts their names on the holder's lists for those levels
//!   (`AnimBase::AddLodModelName` 0x00A60B30), and `lod_file` answers no file for a name on its level's list.
//!
//! Who sets holder +0x15C (`CCObject::SetUnavailableLevels` 0x00695220's callers): the clones set 14 ([`CLONE_UNAVAILABLE_LEVELS`]:
//! levels 1 to 3 unavailable), the paperdoll's (0x007B86BE, 0x007C1110), the portrait renderer's (0x007F4009, 0x007F454B), the
//! party picker's stage (0x0076635C) and character creation's (0x007C0736); a creature leaving the party or the followers is set
//! 0, none unavailable (`CCParty::Remove` 0x00637913, `ForScript_RemoveNonPartyFollower` 0x00631E79); `RestoreLodState`
//! (0x006952CA) puts back +0x420. A cutscene's actor is pinned to one level by `EC::Cutscene::Actor::ForceModelLevel`
//! (0x007CD160, from `Actor::Bind` 0x007E39C6): every level but its CutsceneActorLod unavailable (`Object::force_model_level`). A
//! world creature's levels are its object's (`Object::unavailable_levels`), which [`show_lod`] reads.

use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::prelude::*;
pub use paragon_core::model_node::{CLONE_UNAVAILABLE_LEVELS, level_bit, lod_of_band, lod_of_band_unavailable};

pub struct ModelLodPlugin;

impl Plugin for ModelLodPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            show_lod.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        );
    }
}

/// A creature's meshes, each with the levels of detail it is drawn at, and the level drawn now: a component of its figure
/// (figure.rs).
#[derive(Component)]
pub struct ModelLods {
    meshes: Vec<(Entity, u8)>,
    lod: usize,
    /// Whether [`show_lod`] has drawn a level yet: the model's first activation (`OnModelActivated` 0x00A5D660 in mode 0) is
    /// the creature's load, each later change of level a swap ([`paragon_core::MODEL_LEVEL_SWAPPED`]).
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
            activated: false,
        }
    }

    /// Whether a node is drawn at the level now: a mesh by its levels, any other node always.
    pub fn shows(&self, node: Entity) -> bool {
        self.shows_at(node, self.lod)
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
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn first_mesh(&self) -> Option<Entity> {
        self.meshes.first().map(|&(mesh, _)| mesh)
    }
}

/// Shows each creature's meshes of the level its band draws and hides the rest, where the level changed. A change after the
/// first is the exe's model of another level taking over (`AnimModelLods::ActivatePendingModel` 0x00A68910 ->
/// `AnimBase::OnModelActivated` 0x00A5D660 in mode 1), which calls back `CCCreature::OnModelLoaded` (0x006C04C0,
/// [`paragon_core::on_model_loaded`]): `SetAppearance` (0x006C1400) hangs the callback on every creature's model (0x006C1565).
fn show_lod(
    mut world: ResMut<ScriptWorld>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut ModelLods)>,
    objects: Query<&ScriptObject>,
    mut visibility: Query<&mut Visibility>,
) {
    let mut swapped = Vec::new();
    for (of, mut lods) in &mut figures {
        let object = objects.get(of.0).ok();
        // The band's choice with the model's unavailable levels (slot 0x44, 0x00A5D5D0 reading `UnavailableLevels` 0x00A5CB10).
        let unavailable = object
            .and_then(|o| world.0.get(o.0))
            .map_or(0, |o| o.unavailable_levels);
        let lod = lod_of_band_unavailable(object.and_then(|o| paragon_core::band(&world.0, o.0)), unavailable); // CALL 0x00A5CB10 at 0x00A5D5D5
        // `GetModelLodLevel` (0x00695DE0) as the world's effects ask it (`World::model_levels`, `ShouldStartEffectVisual` 0x007C4A60).
        if let Some(o) = object
            && world.0.model_levels.get(&o.0) != Some(&(lod as i32))
        {
            world.0.model_levels.insert(o.0, lod as i32);
        }
        let first = !std::mem::replace(&mut lods.activated, true);
        if lod == lods.lod {
            continue;
        }
        lods.lod = lod;
        if !first && let Some(o) = object {
            swapped.push(o.0);
        }
        for &(mesh, levels) in &lods.meshes {
            if let Ok(mut shown) = visibility.get_mut(mesh) {
                *shown = if levels & level_bit(lod) != 0 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
        }
    }
    for object in swapped {
        paragon_core::on_model_loaded(&mut world.0, object, paragon_core::MODEL_LEVEL_SWAPPED); // CALL [+0x160] at 0x00A5D6A7
    }
}

#[cfg(test)]
mod figure_tests {
    use super::*;
    use crate::creature::figure::fixture::{change_shape, dangling, draw};

    /// The level of detail is shown on the meshes of the figure the creature has, and a figure made again has its own.
    #[test]
    fn the_levels_follow_the_figure() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>().add_systems(Update, show_lod);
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
