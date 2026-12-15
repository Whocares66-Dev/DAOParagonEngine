use paragon_assets::{Index, Look, LookItem};
use paragon_core::animation::character::{
    build_appearance_model_takes_player_morph, cut_keeps, hero_preset, saved_morph_name,
};
use paragon_formats::template::{AppearanceData, InventoryEntry, Template};

use super::morph::HeroMorphs;

/// What a creature wears as its looks take it, from the item objects (CCCreature::OnItemEquipped 0x006C16E0 ->
/// CAppearance::SetSlotFromItem 0x00748DA0): the active set's and the armour, each with its base item, variation,
/// material and heraldry, where the template alone would lose what a save or a scaling gave it and ammunition the
/// engine made has no template.
pub fn worn_items(world: &paragon_core::world::World, creature: u32) -> Vec<LookItem> {
    worn_items_from_parts(world.holdings(creature), |id| Some((world.get(id)?, world.item(id)?)))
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
    let Some(o) = holdings else {
        return Vec::new();
    };
    let mut equipment = Vec::with_capacity(o.equipped.len());
    equipment.extend(o.equipped.iter().filter_map(|(&slot, &id)| {
        let (object, item) = item_of(id)?;
        // An item whose template was not read (an add-in's, enciphered) has no base item or variation to draw: it
        // leaves its slot to the bare body, and a helmet that is not there hides no head (ItemData::no_template).
        if item.no_template {
            return None;
        }
        Some(LookItem {
            slot,
            template: object.resref.clone(),
            base_item: item.base_item,
            variation: item.variation,
            material: item.material,
            heraldry: item.heraldry,
        })
    }));
    equipment
}

/// The looks of a creature a save keeps, as its save has it wearing it: its template's in the armour and the active
/// set's weapons of its equipment, each with its saved material (the appearance's slots are its items', 0x00748DA0);
/// none where it wears nothing or has no template. Anora in her disguise at den510 (`den400im_disguise`, in the save
/// alone).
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
                let pos = item.position.unwrap_or([0.0; 3]);
                LookItem {
                    material: item.material.unwrap_or(0),
                    ..LookItem::of_template(pos[0] as i32, item.template.clone().unwrap_or_default())
                }
            }),
    );
    (!equipment.is_empty())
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
/// and gender, its head (the one character creation's sliders made, else a loaded save's, else its
/// race and gender's first preset in chargenmorphcfg.xml, `<race><gender>_cps_p01.mop`, composed;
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
        Look {
            appearance,
            gender: paragon_core::world::creature::appearance::gender(Some(creature)),
            // The hero's head morph: CharGen sliders' in-memory head first, else (when in the hero's
            // own appearance) the save's embedded morph, else the creature's own named morph (e.g.
            // `default_player.utc`'s `hf_lel000_leliana` in Leliana's Song), else the race/gender
            // first preset.
            head_morph: morphs
                .and_then(HeroMorphs::made_head)
                .or_else(|| {
                    build_appearance_model_takes_player_morph(appearance, creature.original_appearance)
                        .then(|| {
                            morphs.and_then(HeroMorphs::embedded_morph).or_else(|| {
                                saved_morph_name(&creature.morph_name)
                                    .filter(|name| !name.is_empty())
                                    .map(str::to_owned)
                            })
                        })
                        .flatten()
                })
                .unwrap_or_else(|| hero_preset(Some(creature.identity.race), Some(creature.identity.gender))),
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

/// A creature template's looks as core reads them (character::TemplateOf: its `Appearance Data`, the head's
/// rows by the part list's struct ids), with `equipment` in place of its own: a party member drawn in what the
/// script world has it wearing (a saved game's, issue #20), not what its template starts it in.
/// A creature's looks from its `.utc` template: when `equipment` is `None`, uses the template's own starting
/// equipment list; when `Some`, uses the creature's live equipped items (which may be empty when unequipped).
pub fn template_look(install: &Index, utc: &str, equipment: Option<Vec<LookItem>>) -> Option<Look> {
    let bytes = install.read(&format!("{utc}.utc")).ok()?;
    let file = Template::parse(&bytes).ok()?;
    let creature = file.creature();
    let look = creature.appearance_data();
    let mut head_rows = [0xFFu8; 6];
    if let Some(look) = &look {
        for part in look.part_list() {
            if let Some(row) = head_rows.get_mut(part.id() as usize) {
                *row = part.part_variation().unwrap_or(0);
            }
        }
    }
    Some(Look {
        appearance: look
            .as_ref()
            .and_then(AppearanceData::appearance_type)
            .unwrap_or_default(),
        gender: i32::from(look.as_ref().and_then(AppearanceData::gender).unwrap_or_default()),
        head_morph: look.as_ref().and_then(AppearanceData::head_morph).unwrap_or_default(),
        hair_color: look.as_ref().and_then(AppearanceData::hair_color).unwrap_or_default(),
        skin_tint: look.as_ref().and_then(AppearanceData::skin_tint).unwrap_or_default(),
        eyes_color: look.as_ref().and_then(AppearanceData::eyes_color).unwrap_or_default(),
        body_tint: look.as_ref().and_then(AppearanceData::body_tint).unwrap_or_default(),
        body_tint_mask: look
            .as_ref()
            .and_then(AppearanceData::body_tint_mask)
            .unwrap_or_default(),
        tattoo_tint: look.as_ref().and_then(AppearanceData::tattoo_tint).unwrap_or_default(),
        tattoo: i32::from(look.as_ref().and_then(AppearanceData::tattoo).unwrap_or_default()),
        head_rows,
        equipment: {
            // When live worn items are supplied (`Some`), the template's item is only a fallback for an absent
            // item in the same slot; an empty list means the creature is wearing nothing. When `None` (no live
            // creature), fall back to the template's starting equipment list.
            let mut equipment = match equipment {
                None => {
                    let started = creature.equip_item_list();
                    let mut list = Vec::with_capacity(started.len());
                    list.extend(
                        started
                            .into_iter()
                            .filter_map(|entry| Some(LookItem::of_template(entry.id() as i32, entry.resource()?))),
                    );
                    list
                }
                Some(mut list) => {
                    let mut started = None;
                    let mut file = String::new();
                    list.retain_mut(|item| {
                        if item.template.is_empty() {
                            return true;
                        }
                        item.template.as_str().clone_into(&mut file);
                        file.push_str(".uti");
                        match install.read_with_campaign_fallback(&file) {
                            Ok(_) => return true,
                            Err(e) if e.is_read_error() => return true,
                            Err(_) => {}
                        }
                        let entries = started.get_or_insert_with(|| creature.equip_item_list());
                        let fallback = entries
                            .iter()
                            .rev()
                            .filter(|entry| entry.id() as i32 == item.slot)
                            .find_map(InventoryEntry::resource);
                        if let Some(template) = fallback {
                            *item = LookItem::of_template(item.slot, template);
                            true
                        } else {
                            false
                        }
                    });
                    list
                }
            };
            // The last accepted entry for each slot wins, and the resolver receives slots in ascending order.
            equipment.reverse();
            equipment.sort_by_key(|item| item.slot);
            equipment.dedup_by_key(|item| item.slot);
            equipment
        },
    })
}
