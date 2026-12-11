//! A creature's gore (blood spatter), drawn as the game draws it (issue #408).
//!
//! **What the game does** (read 2026-11-04, GOG exe). A creature's appearance keeps a float, its gore level (+0x180;
//! saved as GFF 0x3FC4; `SetCreatureGoreLevel`, the cutscene's SetGore 45). `CCCreature::ApplyGoreLevel` (0x006B73C0;
//! the model is `[this+0x70]` slot +0x60) asks `ScriptBackend::ForScript_GetCreatureGoreLevel` (0x00748520, the
//! appearance's getter) for it, which answers 0.0 when the `ShowGore` option (`[g_ClientOptions + 0x88]`, a byte, the
//! getter `Stub::GetByte_0xC`) is off and the appearance's float otherwise, and hands it to `SetModelGoreThreshold`
//! (0x006B1BC0): `mml_fGoreThreshold` is set, as a float material parameter and unclamped, on every mesh of the model
//! (the list at `[[model+0x18]+4]`, vtable +0x68), on the second mesh list the model's flag 4 gives, and, with flag 2,
//! on the meshes of the weapon models of slots 3 and 4 (`AnimBaseWield::GetWeapon`). `CCCreature::ReapplyGoreThreshold`
//! (0x006B19B0) does it again for the hands' weapon models (slots 3 and 4) after a rebuild. The pixel shaders clamp it.
//!
//! **What the shaders do** (listings of the install's shaders.erf through DAOElgaraShaders' `fxc /dumpbin`, read
//! 2026-11-04): `smpGore` (s8, a 3D map: `gore_default.dds`, 512 x 512 x 4 of L8, no mips) is read by the Ch1 and Ch2
//! families (all of the `ch1*` and `ch2*` pixel shaders, 16 and 16 variants), Cloth1/Cloth2, Weapon1/Weapon2, Face0 and
//! Face2 (and the debug and `_vl` twins); not by hair, eyes or lashes.
//! - Body (Ch1, Ch2, Cloth): w = clamp(min(threshold, 0.3), 0, 1); the map is read at (u', v', 1/3 + 2/3 w) times two,
//!   where (u', v') is the diffuse's UV mirrored in u where the vertex's model-space x is not above 0 and in v where
//!   its y is not (Char1.vsh and Char2.vsh pass `v0.xy` on, the position stream's own, in TEXCOORD7.yz);
//! - Weapon1: the same z, the UV times two, no mirroring;
//! - Face0, Face2: g = clamp(min(threshold, 0.2), 0, 1); the map is read at the UV and z = g, unscaled;
//! - then the lit colour (the highlights included) is multiplied by 1 where w (g) is 0, and by (0.56, 0.09, 0) + t
//!   (0.44, 0.91, 1) where it is not, t the map's value: the blood is the map's dark.
//!
//! **What Paragon does.** The threshold of each creature is a component of the render, not a parameter of a material
//! (the game gives each model's materials the creature's own; Paragon's materials are shared between creatures): it is
//! written, as the two depths above packed in a [`MeshTag`](bevy::mesh::MeshTag), on every mesh of the creature's
//! figure and of what hangs on it that is drawn by the character shader, and `dao_character.wesl` reads it from the
//! instance.
//!
//! INFERRED (#169): the map's sampler (the shader's `smpGore` is named by no pass state read yet; D3D9's unnamed
//! sampler is wrap and linear, taken here, so a depth under 1/8 mixes the first and last slices); that the model's
//! flag-4 second list, which this does not model, holds meshes of the same figure.

use crate::render::render_path::PathMaterials;
use crate::scripting::Draws;
use bevy::mesh::MeshTag;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::world::creature::gore::{tag, threshold};
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::{Object, ObjectType};

/// The mesh tag that carries a creature's gore: the type tells it from the static materials' rows.
pub fn mesh_tag(threshold: f32) -> MeshTag {
    MeshTag::with_type::<GoreTag>(tag(threshold))
}

/// The marker type of a gore [`MeshTag`].
pub struct GoreTag;

/// Writes each creature's gore into the tag of every mesh of its figure the character shader draws: when the creature's
/// value changes (a script, a cutscene, a load, the option), and for a mesh that has just appeared (a figure drawn
/// again, a weapon drawn, a level of detail changed), which the game gives the creature's level at its build
/// (`ReapplyGoreThreshold`).
pub fn drive_gore(
    mut commands: Commands,
    models: Query<(&Object, &ModelState)>,
    interface: Res<paragon_core::gui::Interface>,
    creatures: Query<(Entity, &Draws)>,
    fresh: Query<Entity, Added<PathMaterials>>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    paths: Query<&PathMaterials>,
    mut last: Local<HashMap<Entity, f32>>,
    mut dirty: Local<HashSet<Entity>>,
) {
    let show = interface.show_gore;
    dirty.clear();
    for entity in &fresh {
        if let Some(owner) = std::iter::successors(Some(entity), |e| parents.get(*e).ok().map(ChildOf::parent))
            .find(|e| creatures.contains(*e))
        {
            dirty.insert(owner);
        }
    }
    last.retain(|e, _| creatures.contains(*e));
    for (entity, object) in &creatures {
        let Ok((o, model)) = models.get(object.0) else {
            continue;
        };
        if o.kind != ObjectType::Creature {
            continue;
        };
        let wanted = threshold(show, model.gore);
        let known = last.get(&entity).copied();
        let is_dirty = !dirty.is_empty() && dirty.contains(&entity);
        // A creature never touched and clean needs no tag.
        if known.is_none() && wanted == 0.0 && !is_dirty {
            continue;
        }
        if known == Some(wanted) && !is_dirty {
            continue;
        }
        last.insert(entity, wanted);
        set_model_gore_threshold(&mut commands, entity, wanted, &children, &paths);
    }
}

/// `SetModelGoreThreshold` (0x006B1BC0): the level, as given and unclamped (core's [`tag`]), on every mesh of the
/// model's tree the character shader draws, as the game sets `mml_fGoreThreshold` on each of the model's meshes and its
/// weapons'.
pub fn set_model_gore_threshold(
    commands: &mut Commands,
    model: Entity,
    threshold: f32,
    children: &Query<&Children>,
    paths: &Query<&PathMaterials>,
) {
    for mesh in std::iter::once(model).chain(children.iter_descendants(model)) {
        if paths
            .get(mesh)
            .is_ok_and(|p| matches!(p.vanilla, crate::render::render_path::Vanilla::Character(_)))
        {
            commands.entity(mesh).try_insert(mesh_tag(threshold));
        }
    }
}

pub(crate) fn register(app: &mut App) {
    app.add_systems(
        PostUpdate,
        drive_gore
            .after(crate::camera::CameraSystems::Update)
            .before(TransformSystems::Propagate),
    );
}
