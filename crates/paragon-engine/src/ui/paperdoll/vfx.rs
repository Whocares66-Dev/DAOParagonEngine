//! The visual effects the book's paperdoll wears.

use super::view::{LAYER, View};
use crate::render::vfx::playing::{VisualEffect, end};
use crate::render::vfx::start::{PaperEffects, PaperEffectsStarted};
use crate::world::level::Install;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use paragon_core::game::effects::paperdoll::paperdoll_effect_rows;
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::Objects;

/// Ends each effect playing on `owner`.
pub(super) fn end_effects_on(commands: &mut Commands, owner: Entity, playing: &Query<(Entity, &VisualEffect)>) {
    for (effect, _) in playing.iter().filter(|(_, effect)| effect.owner == owner) {
        end(commands, effect);
    }
}

/// The entities that draw `effect`: its VFX meshes, and each emitter's mesh and splat mesh.
fn drawings(effect: &VisualEffect) -> impl Iterator<Item = Entity> + '_ {
    let meshes = effect.vfx_meshes.iter().map(|mesh| mesh.entity);
    let emitters = effect
        .emitters
        .iter()
        .flat_map(|sim| std::iter::once(sim.mesh_entity).chain(sim.splat_mesh.as_ref().map(|splat| splat.0)));
    meshes.chain(emitters)
}

/// The effects the book's paperdoll wears: the rows `CopyEquipmentToPaperCreature` (0x007B8950) chooses of the member
/// shown (core's `paperdoll_effect_rows`) are put on the copy as its [`PaperEffects`], which
/// `start_paperdoll_effects` starts as it does character creation's figure's. Two things are the book's own. The copy
/// stands in the level on a layer only the paperdoll's camera draws ([`LAYER`]), and Bevy hands no layers down a
/// hierarchy, so each drawing of an effect started on the copy is put on that layer. And the page stays up while the
/// member's effects change, so rows other than the ones worn end the copy's effects and are started in their place.
pub(super) fn wear_paperdoll_effects(
    mut commands: Commands,
    mut view: ResMut<View>,
    install: Res<Install>,
    table: Res<Objects>,
    models: Query<&ModelState>,
    held: Query<&Effects>,
    started: Query<&VisualEffect, Added<VisualEffect>>,
    playing: Query<(Entity, &VisualEffect)>,
) {
    let Some(copy) = view.active_copy_mut() else {
        return;
    };
    for effect in started.iter().filter(|effect| effect.owner == copy.entity) {
        for drawing in drawings(effect) {
            commands.entity(drawing).try_insert(RenderLayers::layer(LAYER));
        }
    }
    let member = table.entity(copy.member);
    let appearance = member
        .and_then(|entity| models.get(entity).ok())
        .map_or(0, |model| model.appearance);
    let rows = paperdoll_effect_rows(
        member
            .and_then(|entity| held.get(entity).ok())
            .map(|effects| &effects.0),
        |row| install.0.effect_row(row).is_ok_and(|r| r.show_in_paper_doll),
        appearance,
    );
    if copy.effect_rows.as_deref() == Some(rows.as_slice()) {
        return;
    }
    end_effects_on(&mut commands, copy.entity, &playing);
    copy.effect_rows = Some(rows.clone());
    commands
        .entity(copy.entity)
        .remove::<PaperEffectsStarted>()
        .insert(PaperEffects(rows));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::vfx::playing::VfxMeshNode;

    /// Fixture: a creature id the world's table holds no object for, so the member holds no effects.
    const MEMBER: u32 = 77;
    /// Fixture: a row the copy wore that its member holds no longer.
    const WORN_ROW: i64 = 7;

    /// An effect playing on `owner` with one VFX mesh, and that mesh's entity.
    fn effect_on(world: &mut World, owner: Entity) -> (Entity, Entity) {
        let drawing = world.spawn_empty().id();
        let mut effect = VisualEffect::bare(Default::default(), owner);
        effect.vfx_meshes.push(VfxMeshNode {
            item: 0,
            entity: drawing,
            own: None,
        });
        (world.spawn(effect).id(), drawing)
    }

    /// While the book's paperdoll is up, each drawing of an effect started on its copy shall be put on the paperdoll's
    /// layer, an effect on any other owner left where it is; and when the rows its member holds are no longer the rows
    /// the copy wears, the copy's effects shall end and the copy be given the new rows to start, the effects of other
    /// owners untouched. [`CopyEquipmentToPaperCreature` 0x007B8950 chooses the rows; `start_paperdoll_effects` is the
    /// one start of them]
    #[test]
    fn the_copys_effects_are_drawn_on_its_layer_and_restarted_when_the_rows_change() {
        let mut world = World::new();
        paragon_core::world::World::install(&mut world);
        let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty-install");
        world.insert_resource(Install(std::sync::Arc::new(
            paragon_assets::Index::build(&empty, None, None).unwrap(),
        )));
        let copy = world.spawn(PaperEffectsStarted).id();
        let other = world.spawn_empty().id();
        let mut view = View::with_dressed_copy(MEMBER, copy);
        view.active_copy_mut().unwrap().effect_rows = Some(Vec::new());
        world.insert_resource(view);
        let (on_copy, copy_drawing) = effect_on(&mut world, copy);
        let (on_other, other_drawing) = effect_on(&mut world, other);
        let wear = world.register_system(wear_paperdoll_effects);

        // The rows worn are the rows held (none): the effect started on the copy is put on the layer, nothing ends.
        world.run_system(wear).unwrap();
        assert_eq!(
            world.get::<RenderLayers>(copy_drawing),
            Some(&RenderLayers::layer(LAYER))
        );
        assert_eq!(world.get::<RenderLayers>(other_drawing), None);
        assert!(world.get::<VisualEffect>(on_copy).is_some());
        assert!(world.get::<PaperEffects>(copy).is_none(), "the rows are the ones worn");
        assert!(world.get::<PaperEffectsStarted>(copy).is_some());

        // The member no longer holds the row the copy wears: the copy's effect ends and the copy is to start anew.
        world.resource_mut::<View>().active_copy_mut().unwrap().effect_rows = Some(vec![WORN_ROW]);
        world.run_system(wear).unwrap();
        assert!(world.get_entity(on_copy).is_err(), "the copy's effect ended");
        assert!(world.get::<VisualEffect>(on_other).is_some());
        assert_eq!(
            world.get::<PaperEffects>(copy).map(|rows| rows.0.clone()),
            Some(Vec::new())
        );
        assert!(world.get::<PaperEffectsStarted>(copy).is_none());
    }
}
