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
#[cfg(feature = "gui")]
use crate::ui::picker_stage::PickerClone;
#[cfg(feature = "gui")]
use bevy::ecs::query::AnyOf;
use bevy::mesh::MeshTag;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use paragon_core::world::creature::gore::{tag, threshold};
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::{Object, ObjectType};
#[cfg(feature = "gui")]
use paragon_core::world::state::object_table::Objects;

/// The mesh tag that carries a creature's gore: the type tells it from the static materials' rows.
pub fn mesh_tag(threshold: f32) -> MeshTag {
    MeshTag::with_type::<GoreTag>(tag(threshold))
}

/// The marker type of a gore [`MeshTag`].
pub struct GoreTag;

/// Installed on first propagation and retained across figure rebuilds on this drawing.
#[derive(Component)]
#[component(storage = "SparseSet")]
pub struct AppliedGoreThreshold(f32);

#[cfg(feature = "gui")]
type GoreSource<'a> = AnyOf<(Ref<'a, Draws>, Ref<'a, PickerClone>)>;
#[cfg(not(feature = "gui"))]
type GoreSource<'a> = Ref<'a, Draws>;

/// Writes each creature's gore into the tag of every mesh of its figure the character shader draws: when the creature's
/// value changes (a script, a cutscene, a load, the option), and for a mesh that has just appeared (a figure drawn
/// again, a weapon drawn, a level of detail changed), which the game gives the creature's level at its build
/// (`ReapplyGoreThreshold`).
fn drive_gore(
    mut commands: Commands,
    #[cfg(feature = "gui")] objects: Res<Objects>,
    models: Query<(&Object, &ModelState)>,
    interface: Res<paragon_core::gui::Interface>,
    mut creatures: Query<(Entity, GoreSource, Option<&mut AppliedGoreThreshold>)>,
    fresh: Query<Entity, Added<PathMaterials>>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    paths: Query<&PathMaterials>,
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
    for (entity, source, applied) in &mut creatures {
        // The picker has an independent figure even for companions outside the active party.
        // It shares the creature's appearance, but only the world drawing owns the Draws relationship.
        #[cfg(feature = "gui")]
        let (owner, changed) = match source {
            (Some(drawing), _) => (drawing.0, drawing.is_changed()),
            (_, Some(clone)) => {
                let Some(owner) = objects.entity(clone.0) else { continue };
                (owner, clone.is_changed())
            }
            _ => continue,
        };
        #[cfg(not(feature = "gui"))]
        let (owner, changed) = (source.0, source.is_changed());
        let Ok((o, model)) = models.get(owner) else {
            continue;
        };
        if o.kind != ObjectType::Creature {
            continue;
        };
        let wanted = threshold(show, model.gore);
        let dirty_mesh = !dirty.is_empty() && dirty.contains(&entity);
        if let Some(mut applied) = applied {
            if applied.0 == wanted && !dirty_mesh && !changed {
                continue;
            }
            applied.0 = wanted;
        } else {
            if wanted == 0.0 && !dirty_mesh {
                continue;
            }
            commands.entity(entity).try_insert(AppliedGoreThreshold(wanted));
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::figure::FigureOf;
    use crate::render::render_path::Vanilla;
    use paragon_core::gui::Interface;

    fn character(world: &mut World, parent: Entity) -> Entity {
        world
            .spawn((ChildOf(parent), PathMaterials::new(Vanilla::Character(default()), None)))
            .id()
    }

    #[test]
    fn gore_reaches_new_character_meshes_and_resets_with_the_option_and_model() {
        let mut app = App::new();
        app.add_systems(PostUpdate, drive_gore);
        let w = paragon_core::world::World::install(app.world_mut());
        w.interface_mut().show_gore = true;
        let id = w.add(ObjectType::Creature, "actor", "actor", w.module(), default());
        let owner = w.entity_of(id).unwrap();
        let drawing = app.world_mut().spawn(Draws(owner)).id();
        app.update();
        assert!(app.world().get::<AppliedGoreThreshold>(drawing).is_none());

        let figure = app.world_mut().spawn((FigureOf(drawing), ChildOf(drawing))).id();
        let body = character(app.world_mut(), figure);
        let other = app
            .world_mut()
            .spawn((
                ChildOf(figure),
                PathMaterials::new(Vanilla::Static(default()), None),
                MeshTag::new(77),
            ))
            .id();
        let value = |app: &App, mesh| app.world().get::<MeshTag>(mesh).unwrap().value;
        app.world_mut().get_mut::<ModelState>(owner).unwrap().gore = 0.2;
        app.update();
        assert_eq!(value(&app, body), tag(0.2));
        assert_eq!(value(&app, other), 77);
        let late = character(app.world_mut(), figure);
        app.update();
        assert_eq!(value(&app, late), tag(0.2));
        app.world_mut().resource_mut::<Interface>().show_gore = false;
        app.update();
        assert_eq!(value(&app, body), tag(0.0));
        assert_eq!(value(&app, late), tag(0.0));
        app.world_mut().resource_mut::<Interface>().show_gore = true;
        app.update();
        assert_eq!(value(&app, body), tag(0.2));

        app.world_mut().despawn(figure);
        let replacement = app.world_mut().spawn((FigureOf(drawing), ChildOf(drawing))).id();
        let fresh = character(app.world_mut(), replacement);
        app.update();
        assert_eq!(value(&app, fresh), tag(0.2));
        app.world_mut().get_mut::<ModelState>(owner).unwrap().gore = 0.0;
        app.update();
        assert_eq!(value(&app, fresh), tag(0.0));
    }

    #[cfg(feature = "gui")]
    #[test]
    fn picker_clones_use_their_own_sources_without_becoming_world_drawings() {
        let mut app = App::new();
        app.add_systems(PostUpdate, drive_gore);
        let w = paragon_core::world::World::install(app.world_mut());
        let a = w.add(ObjectType::Creature, "a", "a", w.module(), default());
        let b = w.add(ObjectType::Creature, "b", "b", w.module(), default());
        w.set_gore(a, 0.004);
        w.set_gore(b, 0.003);
        let stage_a = app.world_mut().spawn(PickerClone(a)).id();
        let stage_b = app.world_mut().spawn(PickerClone(b)).id();
        app.update();
        let body_a = character(app.world_mut(), stage_a);
        let body_b = character(app.world_mut(), stage_b);
        app.update();
        let value = |app: &App, mesh| app.world().get::<MeshTag>(mesh).map(|t| t.value);
        assert_eq!(value(&app, body_a), Some(tag(0.004)));
        assert_eq!(value(&app, body_b), Some(tag(0.003)));
        app.world_mut().resource_mut::<Interface>().show_gore = false;
        app.update();
        assert_eq!(value(&app, body_a), Some(tag(0.0)));
        assert_eq!(value(&app, body_b), Some(tag(0.0)));
    }

    #[test]
    fn unbound_actor_keeps_the_cutscenes_own_threshold() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut())
            .interface_mut()
            .show_gore = false;
        app.add_systems(PostUpdate, drive_gore);
        let actor = app.world_mut().spawn_empty().id();
        let part = character(app.world_mut(), actor);
        app.world_mut().entity_mut(part).insert(mesh_tag(0.2));
        app.update();
        assert_eq!(app.world().get::<MeshTag>(part).unwrap().value, tag(0.2));
        assert!(app.world().get::<AppliedGoreThreshold>(actor).is_none());
    }
}
