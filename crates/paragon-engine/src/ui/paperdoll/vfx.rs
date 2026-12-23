//! The visual effects the book's paperdoll wears.

use super::view::{LAYER, View};
use crate::render::vfx::playing::{VisualEffect, end};
use crate::render::vfx::start::{PaperEffects, PaperEffectsStarted};
use crate::world::level::Install;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use paragon_core::game::effects::paperdoll::{item_builtin_vfx_rows, paperdoll_effect_rows};
use paragon_core::game::items::ItemData;
use paragon_core::game::items::list_item_location::Holdings;
use paragon_core::game::items::model_object::{ItemModelObject, WearerModel, get_model_object};
use paragon_core::scripting::value::OBJECT_INVALID;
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

/// Collects built-in equipment property VFX rows on `item` and any socketed runes it holds.
fn builtin_rows_of_item(item: u32, table: &Objects, items: &Query<&ItemData>, held: &Query<&Effects>) -> Vec<i64> {
    let Some(entity) = table.entity(item) else {
        return Vec::new();
    };
    let mut rows = item_builtin_vfx_rows(held.get(entity).ok().map(|e| &e.0));
    if let Ok(data) = items.get(entity) {
        for &rune in &data.runes {
            if rune != OBJECT_INVALID
                && rune != item
                && let Some(rune_entity) = table.entity(rune)
            {
                rows.extend(item_builtin_vfx_rows(held.get(rune_entity).ok().map(|e| &e.0)));
            }
        }
    }
    rows
}

/// Replaces `owner`'s active `PaperEffects` when `rows` differs from `current`.
fn sync_owner_effects(
    commands: &mut Commands,
    owner: Entity,
    current: &mut Option<Vec<i64>>,
    rows: Vec<i64>,
    playing: &Query<(Entity, &VisualEffect)>,
) {
    if current.as_deref() == Some(rows.as_slice()) {
        return;
    }
    end_effects_on(commands, owner, playing);
    *current = Some(rows.clone());
    commands
        .entity(owner)
        .remove::<PaperEffectsStarted>()
        .insert(PaperEffects(rows));
}

/// The effects the book's paperdoll wears: the rows `CopyEquipmentToPaperCreature` (0x007B8950) chooses of the member
/// shown (core's `paperdoll_effect_rows`) together with built-in equipment property visuals (`item_builtin_vfx_rows`,
/// e.g. Wintersbreath's Cold VFX, elemental weapon/rune properties, or Shale's crystals) while excluding added spell
/// buffs and stealth/ghost states. Each target (`copy.entity` for body/armor effects, cloned `WeaponHolder`s for
/// weapon effects) receives its [`PaperEffects`], which `start_paperdoll_effects` starts. Each drawing of an effect
/// started on the copy or its weapons is placed on the paperdoll's render layer ([`LAYER`]), and whenever the target's
/// rows change its previous effects end and the new rows start in their place.
pub(super) fn wear_paperdoll_effects(
    mut commands: Commands,
    mut view: ResMut<View>,
    install: Res<Install>,
    table: Res<Objects>,
    models: Query<&ModelState>,
    held: Query<&Effects>,
    holdings: Query<&Holdings>,
    items: Query<&ItemData>,
    started: Query<&VisualEffect, Added<VisualEffect>>,
    playing: Query<(Entity, &VisualEffect)>,
) {
    let Some(copy) = view.active_copy_mut() else {
        return;
    };
    for effect in started
        .iter()
        .filter(|effect| effect.owner == copy.entity || copy.weapon_holders.iter().any(|w| w.holder == effect.owner))
    {
        for drawing in drawings(effect) {
            commands.entity(drawing).try_insert(RenderLayers::layer(LAYER));
        }
    }
    let member = table.entity(copy.member);
    let appearance = member
        .and_then(|entity| models.get(entity).ok())
        .map_or(0, |model| model.appearance);
    let mut body_rows = paperdoll_effect_rows(
        member
            .and_then(|entity| held.get(entity).ok())
            .map(|effects| &effects.0),
        |row| install.0.effect_row(row).is_ok_and(|r| r.show_in_paper_doll),
        appearance,
    );
    let mut weapon_rows: Vec<(i32, Vec<i64>)> = Vec::new();
    if let Some(worn) = member.and_then(|entity| holdings.get(entity).ok()) {
        let wearer_model = if copy.weapon_holders.is_empty() {
            WearerModel::Other
        } else {
            WearerModel::Wields
        };
        for &item in worn.equipped.values() {
            let rows = builtin_rows_of_item(item, &table, &items, &held);
            if rows.is_empty() {
                continue;
            }
            match get_model_object(item, Some(&worn.equipped), wearer_model) {
                ItemModelObject::None => {}
                ItemModelObject::Wearer => body_rows.extend(rows),
                ItemModelObject::Weapon(slot) => {
                    let slot = i32::from(slot);
                    if let Some((_, list)) = weapon_rows.iter_mut().find(|(s, _)| *s == slot) {
                        list.extend(rows);
                    } else {
                        weapon_rows.push((slot, rows));
                    }
                }
            }
        }
    }
    sync_owner_effects(&mut commands, copy.entity, &mut copy.effect_rows, body_rows, &playing);
    for weapon in &mut copy.weapon_holders {
        let rows = weapon_rows
            .iter()
            .find(|(s, _)| *s == weapon.slot)
            .map_or_else(Vec::new, |(_, list)| list.clone());
        sync_owner_effects(&mut commands, weapon.holder, &mut weapon.effect_rows, rows, &playing);
    }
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
        world.insert_resource(Install(crate::test_support::empty_install()));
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

    #[test]
    fn wear_paperdoll_effects_routes_builtin_weapon_and_armor_vfx_and_skips_added_vfx() {
        use paragon_core::game::effects::{EffectData, TYPE_VISUAL_EFFECT, Visual};
        use paragon_core::game::items::{SLOT_CHEST, SLOT_MAIN};
        use paragon_core::world::state::object::ObjectType;

        const DURATION_PERMANENT: i32 = 3;
        const DURATION_EQUIPPED: i32 = 4;
        const STEALTH_ABILITY: i32 = 100_075;
        const STEALTH_VFX: i32 = 90_284;

        let make_vfx = |id: i32, duration_type: i32, ability: i32, row: i32| {
            let mut e = EffectData {
                id,
                kind: TYPE_VISUAL_EFFECT,
                duration_type,
                ability,
                visual: Visual::Made,
                ..Default::default()
            };
            e.script.set_ints(vec![row]);
            e.engine.set_ints(vec![0, 0, row]);
            e
        };

        let mut rules = paragon_core::world::World::default();
        let hero = rules.add(ObjectType::Creature, "hero", "hero", 0, paragon_core::math::Vec3::ZERO);
        let staff = rules.add(ObjectType::Item, "staff", "staff", 0, paragon_core::math::Vec3::ZERO);
        let armor = rules.add(ObjectType::Item, "armor", "armor", 0, paragon_core::math::Vec3::ZERO);
        rules.holdings_mut(hero).unwrap().equipped.insert(SLOT_MAIN, staff);
        rules.holdings_mut(hero).unwrap().equipped.insert(SLOT_CHEST, armor);
        // Built-in Wintersbreath Cold VFX (kept), Flaming Weapons AddItemVisualEffect (skipped), stealth (skipped).
        *rules.effects_mut(staff).unwrap() = vec![
            make_vfx(1, DURATION_EQUIPPED, 10021, 1068),
            make_vfx(2, DURATION_PERMANENT, 0, 1067),
            make_vfx(3, DURATION_EQUIPPED, STEALTH_ABILITY, STEALTH_VFX),
        ]
        .into();
        // Built-in armor property VFX (kept on body copy).
        *rules.effects_mut(armor).unwrap() = vec![make_vfx(4, DURATION_EQUIPPED, 10019, 90180)].into();

        let world = rules.ecs_mut();
        world.insert_resource(Install(crate::test_support::empty_install()));
        let copy = world.spawn(PaperEffectsStarted).id();
        let weapon_holder = world.spawn(PaperEffectsStarted).id();
        let mut view = View::with_dressed_copy(hero, copy);
        view.active_copy_mut()
            .unwrap()
            .weapon_holders
            .push(super::super::view::ClonedWeapon {
                slot: 3,
                holder: weapon_holder,
                effect_rows: None,
            });
        world.insert_resource(view);
        let (on_weapon, weapon_drawing) = effect_on(world, weapon_holder);
        let wear = world.register_system(wear_paperdoll_effects);

        world.run_system(wear).unwrap();
        assert_eq!(
            world.get::<RenderLayers>(weapon_drawing),
            Some(&RenderLayers::layer(LAYER)),
            "weapon VFX drawing must be placed on the paperdoll layer"
        );
        assert_eq!(
            world.get::<PaperEffects>(weapon_holder).map(|rows| rows.0.clone()),
            Some(vec![1068]),
            "only the built-in staff property VFX reaches the cloned weapon holder"
        );
        assert!(world.get::<PaperEffectsStarted>(weapon_holder).is_none());
        assert_eq!(
            world.get::<PaperEffects>(copy).map(|rows| rows.0.clone()),
            Some(vec![90180]),
            "built-in armor property VFX reaches the body copy"
        );
        // Existing effect on the holder was replaced when its rows first transitioned from None -> Some([1068]).
        assert!(world.get_entity(on_weapon).is_err());
    }
}
