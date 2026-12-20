use paragon_assets::{Index, Look, LookItem};
use paragon_core::animation::character::{build_appearance_model_takes_player_morph, cut_keeps, saved_morph_name};
use paragon_formats::character;

use super::morph::HeroMorphs;

/// The heraldry row for an inventory slot (`CAppearance::SetSlotHeraldry` 0x00747D90 / `SetItemHeraldry`
/// 0x0065D7D0): the appearance slot's stored heraldry byte when written, else the item's own heraldry.
pub fn slot_heraldry(
    slot_looks: Option<&paragon_core::animation::character::SlotLooks>,
    slot: i32,
    item_heraldry: i32,
) -> i32 {
    let appearance_slot = usize::from(paragon_core::animation::character::slot_of_inventory_slot(slot));
    slot_looks
        .and_then(|looks| looks.heraldry.get(appearance_slot).copied().flatten())
        .map_or(item_heraldry, i32::from)
}

/// What a creature wears as its looks take it, from the item objects (CCCreature::OnItemEquipped 0x006C16E0 ->
/// CAppearance::SetSlotFromItem 0x00748DA0): the active set's and the armour, each with its base item, variation,
/// material and heraldry, where the template alone would lose what a save or a scaling gave it and ammunition the
/// engine made has no template.
pub fn worn_items(world: &paragon_core::world::World, creature: u32) -> Vec<LookItem> {
    worn_items_with_looks(
        world.holdings(creature),
        world.creature(creature).map(|c| &c.slot_looks),
        |id| Some((world.get(id)?, world.item(id)?)),
    )
}

/// Projects the visual subset of a creature's canonical [`Holdings::equipped`] map
/// (`CAppearance::SlotOfInventorySlot` 0x007480D0, plus `INVENTORY_SLOT_DOG_WARPAINT` = 18 which carries
/// `BodyTintMask`). Non-visual slots (rings, amulets, belts, dog collars, bite) stay in `Holdings::equipped`
/// for stats, effects, scripts, and UI, and are excluded once at this appearance boundary.
pub fn visual_equipped(
    holdings: &paragon_core::game::items::list_item_location::Holdings,
) -> impl Iterator<Item = (i32, u32)> + '_ {
    holdings
        .equipped
        .iter()
        .filter(|&(&slot, _)| paragon_formats::character::slot_of(slot).is_some() || slot == 18)
        .map(|(&slot, &id)| (slot, id))
}

/// Typed-ECS counterpart to [`worn_items`] that overlays `CreatureData::slot_looks` heraldry
/// (`CAppearance::SetSlotHeraldry` 0x00747D90) over each equipped item's own heraldry.
pub fn worn_items_with_looks<'a>(
    holdings: Option<&paragon_core::game::items::list_item_location::Holdings>,
    slot_looks: Option<&paragon_core::animation::character::SlotLooks>,
    item_of: impl Fn(
        u32,
    ) -> Option<(
        &'a paragon_core::world::state::object::Object,
        &'a paragon_core::game::items::ItemData,
    )>,
) -> Vec<LookItem> {
    let Some(o) = holdings else {
        return Vec::new();
    };
    let mut equipment = Vec::with_capacity(o.equipped.len());
    equipment.extend(visual_equipped(o).filter_map(|(slot, id)| {
        let (object, item) = item_of(id)?;
        Some(LookItem {
            slot,
            template: object.resref.clone(),
            base_item: item.base_item,
            variation: item.variation,
            material: item.material,
            heraldry: slot_heraldry(slot_looks, slot, item.heraldry),
        })
    }));
    equipment
}

/// Typed-ECS counterpart to [`worn_items`] so systems can collect equipped look items without borrowing `&World`.
pub fn worn_items_from_parts<'a>(
    holdings: Option<&paragon_core::game::items::list_item_location::Holdings>,
    item_of: impl Fn(
        u32,
    ) -> Option<(
        &'a paragon_core::world::state::object::Object,
        &'a paragon_core::game::items::ItemData,
    )>,
) -> Vec<LookItem> {
    worn_items_with_looks(holdings, None, item_of)
}

/// The looks of a creature a save keeps, as its save has it wearing it: its template's in the armour and the active
/// set's weapons of its equipment, each with its saved material (the appearance's slots are its items', 0x00748DA0),
/// nothing included where the save's list is empty (a prisoner stripped); none where the save keeps no equipment list
/// or it has no template. Anora in her disguise at den510 (`den400im_disguise`, in the save alone).
pub fn saved_look(install: &Index, utc: &str, saved: &paragon_formats::save::SavedCreature) -> Option<Look> {
    let items = saved.equipment.as_deref().unwrap_or_default();
    let active_set = saved.equipment_set.unwrap_or(0);
    let mut equipment = Vec::with_capacity(items.len());
    equipment.extend(
        items
            .iter()
            .filter(|item| {
                let pos = item.position.unwrap_or([0.0; 3]);
                !matches!(pos[0] as i32, 0..=2) || pos[1] as i32 == active_set
            })
            .map(|item| {
                let slot = item.position.unwrap_or_default()[0] as i32;
                // LoadFromStruct applies the appearance's slot list after the equips.
                let appearance_slot = paragon_core::animation::character::slot_of_inventory_slot(slot);
                let heraldry = saved
                    .appearance
                    .heraldry
                    .as_ref()
                    .and_then(|list| list.get(usize::from(appearance_slot)))
                    .copied()
                    .or(item.heraldry);
                LookItem {
                    material: item.material.unwrap_or(0),
                    heraldry: heraldry.map_or(-1, |row| i32::from(row as u8)),
                    ..LookItem::of_template(slot, item.template.clone().unwrap_or_default())
                }
            }),
    );
    saved
        .equipment
        .is_some()
        .then(|| template_look(install, utc, Some(equipment)))
        .flatten()
}

/// What a creature wears of `equipment` as the cut that bound it has it (`CreatureData::cut_worn`); none for an object
/// that is no creature (`creature` its creature part).
///
/// The state of a creature a cut's actor has bound: that actor's CutsceneActorInventory (DAOLib dev/CUTSCENES.md, "The
/// actors: binding and the end"), the slots it keeps on. A conversation's line cut takes off what its actor does not
/// keep, most often the helmet alone (55, 0x37), for the rest of the conversation: Actor::Bind (ClearUnmaskedSlots'
/// call at 0x007E3C29) gives the creature the appearance it was bound in (+0x7B8, which the bind's SnapshotAppearance
/// 0x0069F3A0 copied) less those slots, each cut's actor from that same appearance, and it stays when a cut ends; the
/// release (ReleaseLookAt 0x007F2800, in the conversation's end or a script's cut's) builds it from what it has
/// equipped (RebuildAppearanceFromEquipment 0x006C1BF0). None for a creature not bound, which wears everything.
pub fn worn_in_cut(creature: Option<&paragon_core::game::combat::CreatureData>, equipment: &mut Vec<LookItem>) {
    if let Some(inventory) = creature.and_then(|c| c.cut_worn) {
        equipment.retain(|item| cut_keeps(inventory, item.slot));
    }
}

/// The hero's looks as the script world has them: its appearance (the race's, Chargen_SelectRace)
/// and gender, its head (the one character creation's sliders made, else core's `hero_head_morph`;
/// DAOLib dev/CHARGEN.md), and what it has equipped (each slot's item's template); none before a
/// race is chosen.
pub fn hero_look(world: &paragon_core::world::World) -> Option<Look> {
    let hero = world.hero();
    world.get(hero)?;
    let creature = world.creature(hero)?;
    let appearance = world.model_state(hero)?.appearance;
    let morphs = world.ecs().get_resource::<HeroMorphs>();
    hero_look_from_parts(creature, appearance, worn_items(world, hero), morphs)
}

/// Typed-ECS counterpart to [`hero_look`] so systems can build the hero's look without borrowing `&World`.
pub fn hero_look_from_parts(
    creature: &paragon_core::game::combat::CreatureData,
    appearance: i32,
    mut equipment: Vec<LookItem>,
    morphs: Option<&HeroMorphs>,
) -> Option<Look> {
    (appearance > 0).then(|| {
        worn_in_cut(Some(creature), &mut equipment);
        let player_form = build_appearance_model_takes_player_morph(appearance, creature.original_appearance);
        Look {
            player_form,
            appearance,
            gender: paragon_core::world::creature::appearance::gender(Some(creature)),
            // The hero's head morph: CharGen sliders' in-memory head when in the hero's own form
            // (`SetAppearanceType` 0x00674C80 clears `morphRef` on shapeshift), else core's `hero_head_morph` (the
            // creature's own named morph, e.g. `default_player.utc`'s `hf_lel000_leliana` in Leliana's Song, else the
            // save's embedded morph in its own appearance; none leaves the head to the model).
            head_morph: morphs
                .filter(|_| player_form)
                .and_then(HeroMorphs::made_head)
                .unwrap_or_else(|| {
                    paragon_core::animation::character::hero_head_morph(
                        player_form,
                        morphs.and_then(HeroMorphs::embedded_morph),
                        saved_morph_name(&creature.morph_name).map(str::to_owned),
                    )
                }),
            hair_color: 0,
            skin_tint: 0,
            eyes_color: 0,
            body_tint: 0,
            body_tint_mask: 0,
            tattoo_tint: 0,
            tattoo: 0,
            head_rows: [1, 1, 1, 0xFF, 0xFF, 0xFF],
            equipment,
        }
    })
}

/// A figure without a live inventory starts in its template's active set.
/// A live or saved empty equipment list means the creature is stripped.
pub fn template_look(install: &Index, utc: &str, equipment: Option<Vec<LookItem>>) -> Option<Look> {
    let bytes = install.read(&paragon_core::world::area::creature_file(utc)).ok()?;
    let file = paragon_formats::gff3::File::parse(&bytes).ok()?;
    let template = if equipment.is_some() {
        character::appearance_of(&file)?
    } else {
        character::template_of(&file)?
    };
    let mut equipment = equipment.unwrap_or_else(|| {
        template
            .equipment
            .into_iter()
            .map(|e| LookItem::of_template(e.inventory_slot, e.item))
            .collect()
    });
    // The last accepted entry for each slot wins. Live equipment is already in slot order.
    if !equipment.windows(2).all(|w| w[0].slot < w[1].slot) {
        equipment.reverse();
        equipment.sort_by_key(|item| item.slot);
        equipment.dedup_by_key(|item| item.slot);
    }
    Some(Look {
        player_form: false,
        appearance: template.appearance,
        gender: i32::from(template.gender),
        head_morph: template.head_morph,
        hair_color: template.hair_color,
        skin_tint: template.skin_tint,
        eyes_color: template.eyes_color,
        body_tint: template.body_tint,
        body_tint_mask: template.body_tint_mask,
        tattoo_tint: template.tattoo_tint,
        tattoo: template.tattoo,
        head_rows: template.head_rows,
        equipment,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::game::combat::CreatureData;
    use paragon_core::game::items::list_item_location::Holdings;
    use paragon_core::game::items::{ItemData, ItemTemplate, SLOT_OFFHAND};
    use paragon_core::world::state::object::{Object, ObjectType};

    /// `SetAppearanceType` (0x00674C80) clears `morphRef` when shapeshifted (`!player_form`), so an in-memory
    /// CharGen `HeroMorphs::made_head` must only apply while `player_form` is true.
    #[test]
    fn hero_look_gates_made_head_on_player_form() {
        let mut morphs = HeroMorphs::default();
        morphs.make_head(Some((
            paragon_assets::Morph {
                parts: Vec::new(),
                tints: Vec::new(),
                meshes: Vec::new(),
                bones: Vec::new(),
                parameters: Vec::new(),
            },
            vec![1, 2, 3],
        )));
        let expected = morphs.made_head().expect("composed head name");
        let creature = CreatureData {
            original_appearance: Some(15),
            ..CreatureData::default()
        };

        let normal = hero_look_from_parts(&creature, 15, Vec::new(), Some(&morphs)).expect("hero look");
        assert!(normal.player_form);
        assert_eq!(normal.head_morph, expected);

        let shifted = hero_look_from_parts(&creature, 47, Vec::new(), Some(&morphs)).expect("shifted look");
        assert!(!shifted.player_form);
        assert!(
            shifted.head_morph.is_empty(),
            "shapeshifted hero must not attach CharGen made_head: {:?}",
            shifted.head_morph
        );
    }

    /// `worn_items_with_looks` reads `CreatureData::slot_looks.heraldry` (`CAppearance::SetSlotHeraldry` 0x00747D90)
    /// over the equipped item's own heraldry, falling back to `item.heraldry` when the slot byte is unset.
    #[test]
    fn worn_items_with_looks_prefers_slot_looks_heraldry() {
        let mut holdings = Holdings::default();
        holdings.equipped.insert(SLOT_OFFHAND, 10);
        let obj = Object {
            id: 10,
            kind: ObjectType::Item,
            tag: "shield".into(),
            resref: "gen_im_shd_lrg".into(),
            list: String::new(),
            name: Default::default(),
            dialog: Default::default(),
        };
        let item = ItemData::of(&ItemTemplate {
            base_item: 6,
            variation: 2,
            material: 50,
            heraldry: 1,
            ..Default::default()
        });
        let mut slot_looks = paragon_core::animation::character::SlotLooks::default();
        let unset = worn_items_with_looks(Some(&holdings), Some(&slot_looks), |_| Some((&obj, &item)));
        assert_eq!(unset[0].heraldry, 1);

        let offhand_slot = usize::from(paragon_core::animation::character::slot_of_inventory_slot(SLOT_OFFHAND));
        slot_looks.heraldry[offhand_slot] = Some(7);
        let overridden = worn_items_with_looks(Some(&holdings), Some(&slot_looks), |_| Some((&obj, &item)));
        assert_eq!(overridden[0].heraldry, 7);
    }
}
