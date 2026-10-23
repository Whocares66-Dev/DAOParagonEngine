//! A creature's models by its level of detail (issue #111): the game draws a creature further off with its parts'
//! lower models, `<part>_2` and `<part>_3` (hm_arm_meda_2.mmh for hm_arm_meda_0.mmh), whose materials are the `_l2` and
//! `_l3` .mao (pm_arm_meda_l2.mao) naming Character.mat's L2 and L3 semantics, drawn by Char2.vsh and the Ch2 family
//! (no normal map, two bones a vertex). Read in the GOG exe, 2026-10-23:
//!
//! - **The level is the creature's band**, the LodManager's (0x00C33B20; DAOLib dev/PARTY.md:529 on), which the band
//!   pass hands each object (0x006184E0, through object slot 0x144) and its model holder stores at +0x150 (`AnimBase`
//!   slot 0x44, 0x00A5D5D0). Paragon's band is `scripting.rs`'s `lod_bands`, kept on the script world
//!   (`paragon_script::band`), the one the AI level is made from too.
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
//! Not read: who else sets holder +0x15C (the portrait's clone sets 14, levels 1 to 3 unavailable: DAOLib dev/GUI.md;
//! a creature in the world is taken to have none, inferred). Not ported: a head further off, which the game draws with
//! its parts' level 2 and 3 models by Char2.vsh with Face2.psh and Hair2.vsh with Hair2.psh (seen in Eluvian's frame
//! capture in the camp, 2026-10-23: Morrigan at 11.6 m, her robe pf_rob_mora_0dl2 by Ch2, her head of 1025 triangles
//! by Face2.psh); here a head is drawn at level 0 at every distance (level.rs `lod_drawable`).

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

/// A mesh drawn at every level (a head's part).
pub const ALL: u8 = 0b1111;

/// A creature's meshes, each with the levels of detail it is drawn at, and the level drawn now.
#[derive(Component)]
pub struct ModelLods {
    meshes: Vec<(Entity, u8)>,
    lod: usize,
}

impl ModelLods {
    pub fn new(meshes: Vec<(Entity, u8)>) -> Self {
        Self { meshes, lod: 0 }
    }
}

/// The level of detail a band draws (AnimBase slot 0x44, 0x00A5D5D0): its row of g_modelLodOrder, the first level not
/// unavailable, level 1 always unavailable (0x00A5CB10's `| 2`); no band is band 0's row (0x00617020).
pub fn lod_of_band(band: Option<i32>) -> usize {
    const ORDER: [[usize; 4]; 4] = [[0, 1, 2, 3], [1, 0, 2, 3], [2, 1, 0, 3], [3, 2, 1, 0]];
    const UNAVAILABLE: u8 = level_bit(1);
    let row = band
        .and_then(|b| usize::try_from(b).ok())
        .filter(|&b| b < 4)
        .unwrap_or(0);
    ORDER[row]
        .into_iter()
        .find(|&lod| UNAVAILABLE & level_bit(lod) == 0)
        .unwrap_or(row)
}

/// Shows each creature's meshes of the level its band draws and hides the rest, where the level changed.
fn show_lod(
    world: Res<ScriptWorld>,
    mut creatures: Query<(&mut ModelLods, Option<&ScriptObject>)>,
    mut visibility: Query<&mut Visibility>,
) {
    for (mut lods, object) in &mut creatures {
        let lod = lod_of_band(object.and_then(|o| paragon_script::band(&world.0, o.0)));
        if lod == lods.lod {
            continue;
        }
        lods.lod = lod;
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
}
