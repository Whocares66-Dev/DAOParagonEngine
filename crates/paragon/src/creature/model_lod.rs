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
//!   `spawn_creature`), so a head further off has its base model's shape. The eyes and lashes have no lower files
//!   (hf_uem_basa, hf_ulm_basa) and are drawn at level 0 throughout, as `lod_file` falls back.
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

pub struct ModelLodPlugin;

impl Plugin for ModelLodPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            show_lod.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        );
    }
}

/// The bit of a level of detail in a mesh's mask.
pub const fn level_bit(lod: usize) -> u8 {
    1 << lod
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

/// The level of detail a band draws (AnimBase slot 0x44, 0x00A5D5D0): its row of g_modelLodOrder, the first level not
/// unavailable, level 1 always unavailable (0x00A5CB10's `| 2`); no band is band 0's row (0x00617020).
pub fn lod_of_band(band: Option<i32>) -> usize {
    lod_of_band_unavailable(band, 0)
}

/// The levels `CCObject::SetUnavailableLevels` (0x00695220 -> `AnimBase::SetUnavailableLevels` 0x00A5CAE0) gives the clone the
/// book's paperdoll draws (`GUIPaperdoll::RefreshPaperCreature` 0x007B8600: `PUSH 0xE` at 0x007B86B3, CALL 0x00695220 at
/// 0x007B86BE) and the portrait renderer's (`PortraitRenderer::Setup` 0x007F3E20: `PUSH 0xE` at 0x007F4005, CALL at 0x007F4009):
/// levels 1, 2 and 3 unavailable, so the clone draws level 0 whatever its band.
pub const CLONE_UNAVAILABLE_LEVELS: u8 = 0xE;

/// The level of detail a band draws with a holder's unavailable levels (`mask`, holder +0x15C, set by `SetUnavailableLevels`):
/// the first level of the band's row not unavailable. Level 1 is always unavailable (0x00A5CB10's `| 2`).
pub fn lod_of_band_unavailable(band: Option<i32>, mask: u8) -> usize {
    const ORDER: [[usize; 4]; 4] = [[0, 1, 2, 3], [1, 0, 2, 3], [2, 1, 0, 3], [3, 2, 1, 0]];
    let unavailable: u8 = level_bit(1) | mask;
    let row = band
        .and_then(|b| usize::try_from(b).ok())
        .filter(|&b| b < 4)
        .unwrap_or(0);
    ORDER[row]
        .into_iter()
        .find(|&lod| unavailable & level_bit(lod) == 0)
        .unwrap_or(row)
}

/// Shows each creature's meshes of the level its band draws and hides the rest, where the level changed. A change after the
/// first is the exe's model of another level taking over (`AnimModelLods::ActivatePendingModel` 0x00A68910 ->
/// `AnimBase::OnModelActivated` 0x00A5D660 in mode 1), which calls back `CCCreature::OnModelLoaded` (0x006C04C0,
/// [`paragon_core::on_model_loaded`]) where `BuildModel` hung the callback, a combat humanoid's model (0x006BDD61).
fn show_lod(
    mut world: ResMut<ScriptWorld>,
    install: Option<Res<crate::world::level::Install>>,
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
    let Some(install) = install else { return };
    for object in swapped {
        crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
            // The callback BuildModel hangs on a combat humanoid's model alone (0x006BDD61 to 0x006BDD8E).
            if paragon_core::combat_humanoid(f, object) {
                paragon_core::on_model_loaded(f.world, object, paragon_core::MODEL_LEVEL_SWAPPED); // CALL [+0x160] at 0x00A5D6A7
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_band_draws_its_level_and_never_level_1() {
        assert_eq!(lod_of_band(None), 0);
        assert_eq!(lod_of_band(Some(0)), 0);
        assert_eq!(lod_of_band(Some(1)), 0);
        assert_eq!(lod_of_band(Some(2)), 2);
        assert_eq!(lod_of_band(Some(3)), 3);
        assert_eq!(lod_of_band(Some(-1)), 0);
    }

    /// `CCObject::SetUnavailableLevels(0xE)` (0x00695220, the JZ at 0x0069522D not taken): a clone draws level 0 in every band.
    #[test]
    fn set_unavailable_levels_of_a_clone_draw_level_0_in_every_band() {
        /// Fixture: every band a figure can be in (none, then 0 to 3).
        const BANDS: [Option<i32>; 5] = [None, Some(0), Some(1), Some(2), Some(3)];
        for band in BANDS {
            assert_eq!(lod_of_band_unavailable(band, CLONE_UNAVAILABLE_LEVELS), 0);
        }
        /// Fixture: a band whose own level is available when nothing is masked.
        const MID_BAND: i32 = 2;
        assert_eq!(lod_of_band_unavailable(Some(MID_BAND), 0), MID_BAND as usize);
    }

    /// A cut actor's lod -1 (`ForceModelLevel` 0x007CD160: 0xF) leaves no level free, so the band's choice takes the band
    /// itself (0x00A5D5D0), level 1 included; a lod of 2 draws level 2 in every band.
    #[test]
    fn lod_level_from_band_0x00a5d5d0_with_a_forced_level() {
        /// Fixture: every band a figure can be in.
        const BANDS: [i32; 4] = [0, 1, 2, 3];
        let none_free = paragon_core::forced_unavailable_levels(-1);
        for band in BANDS {
            assert_eq!(lod_of_band_unavailable(Some(band), none_free), band as usize);
        }
        /// Fixture: a cut actor's lod 2.
        const LOD_2: i32 = 2;
        let only_2 = paragon_core::forced_unavailable_levels(LOD_2);
        for band in BANDS {
            assert_eq!(lod_of_band_unavailable(Some(band), only_2), LOD_2 as usize);
        }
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
