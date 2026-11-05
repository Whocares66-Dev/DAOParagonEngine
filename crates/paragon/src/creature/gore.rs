//! A creature's gore (blood spatter), drawn as the game draws it (issue #408).
//!
//! **What the game does** (read 2026-11-04, GOG exe). A creature's appearance keeps a float, its gore level (+0x180; saved as
//! GFF 0x3FC4; `SetCreatureGoreLevel`, the cutscene's SetGore 45). `CCCreature::ApplyGoreLevel` (0x006B73C0; the model
//! is `[this+0x70]` slot +0x60) asks `ScriptBackend::ForScript_GetCreatureGoreLevel` (0x00748520, the appearance's getter) for it, which answers
//! 0.0 when the `ShowGore` option (`[g_ClientOptions + 0x88]`, a byte, the getter `Stub::GetByte_0xC`) is off and the appearance's
//! float otherwise, and hands it to `SetModelGoreThreshold` (0x006B1BC0): `mml_fGoreThreshold` is set, as a float material
//! parameter and unclamped, on every mesh of the model (the list at `[[model+0x18]+4]`, vtable +0x68), on the second mesh list the
//! model's flag 4 gives, and, with flag 2, on the meshes of the weapon models of slots 3 and 4 (`AnimBaseWield::GetWeapon`).
//! `CCCreature::ReapplyGoreThreshold` (0x006B19B0) does it again for the hands' weapon models (slots 3 and 4) after a rebuild. The pixel shaders clamp it.
//!
//! **What the shaders do** (listings of the install's shaders.erf through DAOElgaraShaders' `fxc /dumpbin`, read 2026-11-04):
//! `smpGore` (s8, a 3D map: `gore_default.dds`, 512 x 512 x 4 of L8, no mips) is read by the Ch1 and Ch2 families (all of the
//! `ch1*` and `ch2*` pixel shaders, 16 and 16 variants), Cloth1/Cloth2, Weapon1/Weapon2, Face0 and Face2 (and the debug and
//! `_vl` twins); not by hair, eyes or lashes.
//! - Body (Ch1, Ch2, Cloth): w = clamp(min(threshold, 0.3), 0, 1); the map is read at (u', v', 1/3 + 2/3 w) times two, where (u', v')
//!   is the diffuse's UV mirrored in u where the vertex's model-space x is not above 0 and in v where its y is not (Char1.vsh and
//!   Char2.vsh pass `v0.xy` on, the position stream's own, in TEXCOORD7.yz);
//! - Weapon1: the same z, the UV times two, no mirroring;
//! - Face0, Face2: g = clamp(min(threshold, 0.2), 0, 1); the map is read at the UV and z = g, unscaled;
//! - then the lit colour (the highlights included) is multiplied by 1 where w (g) is 0, and by (0.56, 0.09, 0) + t (0.44, 0.91, 1)
//!   where it is not, t the map's value: the blood is the map's dark.
//!
//! **What Paragon does.** The threshold of each creature is a component of the render, not a parameter of a material (the game
//! gives each model's materials the creature's own; Paragon's materials are shared between creatures): it is written, as the
//! two depths above packed in a [`MeshTag`](bevy::mesh::MeshTag), on every mesh of the creature's figure and of what hangs on it
//! that is drawn by the character shader, and `dao_character.wesl` reads it from the instance. The vanilla path only: the
//! enhanced path draws a creature with Bevy's `StandardMaterial`, which has no volume lookup to give it; a flat tint on its base
//! colour would not be the game's blood, so it has none (#408).
//!
//! INFERRED (#169): the map's sampler (the shader's `smpGore` is named by no pass state read yet; D3D9's unnamed sampler is wrap and
//! linear, taken here, so a depth under 1/8 mixes the first and last slices); that the model's flag-4 second list, which this does
//! not model, holds meshes of the same figure.

use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::mesh::MeshTag;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;

/// The most gore the body families' shaders read (`min r0.x, c29.x, 0.3`).
pub const BODY_CAP: f32 = 0.3;
/// The most the face shaders read (`min r0.w, c49.x, 0.2`).
pub const FACE_CAP: f32 = 0.2;

/// The creature's gore as the model's threshold gets it: `ForScript_GetCreatureGoreLevel`, 0.0 with the `ShowGore` option off.
pub fn threshold(show_gore: bool, gore: f32) -> f32 {
    if show_gore { gore } else { 0.0 }
}

/// The third coordinate the body families (Ch1, Ch2, Cloth, Weapon) read the map at: 0 where there is no gore (the shader then
/// leaves the colour as it is), else `1/3 + 2/3 w` for `w = clamp(min(threshold, 0.3), 0, 1)` (`lrp r0.x, 0.3333, 1, w`, `min 1`).
pub fn body_depth(threshold: f32) -> f32 {
    let w = threshold.min(BODY_CAP).clamp(0.0, 1.0);
    if w > 0.0 {
        (1.0 / 3.0 * (1.0 - w) + w).min(1.0)
    } else {
        0.0
    }
}

/// The face families' (Face0, Face2): `g = clamp(min(threshold, 0.2), 0, 1)`, 0 for none.
pub fn face_depth(threshold: f32) -> f32 {
    threshold.min(FACE_CAP).clamp(0.0, 1.0)
}

fn unorm16(x: f32) -> u32 {
    (x.clamp(0.0, 1.0) * 65535.0).round() as u32
}

/// The two depths of a threshold, in a mesh's tag: the body's in the low 16 bits and the face's in the high, as 16-bit unorms
/// (WGSL's `unpack2x16unorm`). 0 is no gore at all.
pub fn tag(threshold: f32) -> u32 {
    // A tag where the body's depth is a number but the face's rounds to 0 (a threshold under 1/131070) is the body's alone: the
    // shader tests each for 0 on its own.
    unorm16(body_depth(threshold)) | (unorm16(face_depth(threshold)) << 16)
}

/// The mesh tag that carries a creature's gore: the type tells it from the static materials' rows.
pub fn mesh_tag(threshold: f32) -> MeshTag {
    MeshTag::with_type::<GoreTag>(tag(threshold))
}

/// The marker type of a gore [`MeshTag`].
pub struct GoreTag;

/// Writes each creature's gore into the tag of every mesh of its figure the character shader draws: when the creature's value
/// changes (a script, a cutscene, a load, the option), and for a mesh that has just appeared (a figure drawn again, a weapon
/// drawn, a level of detail changed), which the game gives the creature's level at its build (`ReapplyGoreThreshold`).
pub fn drive_gore(
    mut commands: Commands,
    world: Res<ScriptWorld>,
    creatures: Query<(Entity, &ScriptObject)>,
    fresh: Query<Entity, Added<crate::render::render_path::PathMaterials>>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    paths: Query<&crate::render::render_path::PathMaterials>,
    mut last: Local<HashMap<Entity, f32>>,
) {
    let show = world.0.interface.show_gore;
    let mut dirty: HashSet<Entity> = HashSet::default();
    for entity in &fresh {
        if let Some(owner) = std::iter::successors(Some(entity), |e| parents.get(*e).ok().map(ChildOf::parent))
            .find(|e| creatures.contains(*e))
        {
            dirty.insert(owner);
        }
    }
    last.retain(|e, _| creatures.contains(*e));
    for (entity, object) in &creatures {
        let Some(o) = world
            .0
            .get(object.0)
            .filter(|o| o.kind == paragon_script::ObjectType::Creature)
        else {
            continue;
        };
        let wanted = threshold(show, o.gore);
        let known = last.get(&entity).copied();
        // A creature never touched and clean needs no tag.
        if known.is_none() && wanted == 0.0 && !dirty.contains(&entity) {
            continue;
        }
        if known == Some(wanted) && !dirty.contains(&entity) {
            continue;
        }
        last.insert(entity, wanted);
        for mesh in std::iter::once(entity).chain(children.iter_descendants(entity)) {
            if paths
                .get(mesh)
                .is_ok_and(|p| matches!(p.vanilla, crate::render::render_path::Vanilla::Character(_)))
            {
                commands.entity(mesh).try_insert(mesh_tag(wanted));
            }
        }
    }
}

pub struct GorePlugin;

impl Plugin for GorePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, drive_gore.before(TransformSystems::Propagate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpack(tag: u32) -> (f32, f32) {
        ((tag & 0xffff) as f32 / 65535.0, (tag >> 16) as f32 / 65535.0)
    }

    #[test]
    fn gore_zero_draws_no_gore_at_all() {
        // The shaders' `cmp -w` leaves the colour as it is at w = 0: a zero tag is that.
        assert_eq!(tag(0.0), 0);
        assert_eq!(tag(-1.0), 0);
        assert_eq!(body_depth(0.0), 0.0);
        assert_eq!(face_depth(0.0), 0.0);
    }

    #[test]
    fn the_show_gore_option_off_takes_the_level_to_zero() {
        // ForScript_GetCreatureGoreLevel: 0.0 whatever the appearance holds.
        assert_eq!(threshold(false, 0.9), 0.0);
        assert_eq!(tag(threshold(false, 0.9)), 0);
        assert_eq!(threshold(true, 0.9), 0.9);
        assert_ne!(tag(threshold(true, 0.9)), 0);
    }

    #[test]
    fn the_body_reads_the_map_from_a_third_up_and_stops_at_a_threshold_of_a_third_of_ten() {
        // lrp(1/3, 1, w) = 1/3 + 2/3 w; the threshold is capped at 0.3 (so the depth at most 0.5333).
        assert!((body_depth(0.15) - (1.0 / 3.0 + 2.0 / 3.0 * 0.15)).abs() < 1e-6);
        assert_eq!(body_depth(0.3), body_depth(1.0));
        assert!((body_depth(1.0) - 0.53333).abs() < 1e-4);
    }

    #[test]
    fn the_face_reads_the_map_at_its_level_up_to_a_fifth() {
        assert_eq!(face_depth(0.1), 0.1);
        assert_eq!(face_depth(0.7), 0.2);
    }

    #[test]
    fn the_tag_holds_both_depths() {
        let (body, face) = unpack(tag(0.1));
        assert!((body - body_depth(0.1)).abs() < 1e-4);
        assert!((face - 0.1).abs() < 1e-4);
    }
}
