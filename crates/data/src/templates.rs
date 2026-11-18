//! The templates the game makes its objects from, read for the script world: a creature's `.utc`, a placeable's `.utp`,
//! an item's `.uti`, a store's `.utm` and a trigger's `.utt`. [`template_script`] gives what every kind shares (its
//! event script, the variables its VarTable declares, the state the script functions read), each kind by its own reader
//! below it; [`store_template`] gives a store's prices and stock.

use daolib_sys::{
    Creature, CreatureInt, CreatureText, Index, Item, Placeable, PlaceableInt, PlaceableText, Store, StoreText,
    TemplateVar, Trigger as TriggerTemplate,
};

/// What the script world takes of a template: its EventScript, its VarTable, and the state the
/// script functions read (creature.rs's keys).
pub struct TemplateScript {
    pub script: String,
    pub locals: paragon_core::world::state::script_variables::Locals,
    pub state: Vec<(&'static str, i32)>,
    /// The text the script functions read (a placeable's KeyName, which GetPlaceableKeyTag answers).
    pub strings: Vec<(&'static str, String)>,
    /// Its conversation (a creature's DialogResRef, a placeable's Conversation); empty for none.
    pub dialog: String,
    /// A creature's SoundSet (the creature's template load, 0x006C06F0, string 0x00B10728 at 0x006C08DF; DAOLib
    /// dev/AUDIO.md Q10), which paragon-core's `load_sound_set` takes; empty for none.
    pub sound_set: String,
    /// A creature's HeadMorph (its `Appearance Data`'s, `CAppearance::ReadFromGff3` 0x00748AE0 at 0x00748CAB), as the
    /// file has it: what core's `set_morph_name` cuts and the creature keeps; empty for none.
    pub head_morph: String,
    /// Its PerceptionClass, a row of ranges.gda (m2da 134), where it has one.
    pub perception_class: Option<i32>,
    /// A creature's abilities in the order the template gives them (core's `load_template_ability_lists`,
    /// `CCCreatureStats::LoadTemplateAbilityLists` 0x0071F1F0: its SpellList's SpellNumbers, TalentList's TalentNumbers,
    /// then SkillList's SkillIDs, each added by 0x0071EAC0; the perception class below is the tail of
    /// `LoadFromTemplate` 0x0071F520).
    pub abilities: Vec<i32>,
    /// Its Appearance: a placeable's row of placeable_types (m2da 93), which names its state
    /// controller.
    pub appearance: Option<i32>,
}

/// A template's script, VarTable and state (`<template>.<extension>`): each variable as (name,
/// value) by its type: 1 int, 2 float, 3 string, 12 resource, 4 object (none set in a
/// template); its GroupId, TeamId, Rank, Plot, Immortal, Combatant, gender, race and packages;
/// its abilities.
pub fn template_script(install: &Index, template: &str) -> Option<TemplateScript> {
    let kind = template.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match kind.as_str() {
        "utc" => {
            let bytes = install.read(template).ok()?;
            let mut script = creature_script(&Creature::parse(&bytes).ok()?);
            // NoPermDeath and IsSelectable, which the typed view does not carry (0x006C0A0E, 0x006C0A63): by the generic
            // reading of the same file, core's rule over them.
            if let Ok(file) = daolib_sys::Gff3::parse(&bytes) {
                let byte = |label: &str| file.int(label).map(|v| v as u8);
                script.state.extend(paragon_core::world::area::creature_template_state(
                    &paragon_core::world::area::CreatureTemplateBytes {
                        no_perm_death: byte("NoPermDeath"),
                        is_selectable: byte("IsSelectable"),
                    },
                ));
            }
            Some(script)
        }
        "uti" => {
            // An item's template carries a VarTable and nothing else of what the script world takes.
            let file = install.read(template).and_then(|b| Item::parse(&b)).ok()?;
            Some(TemplateScript {
                script: String::new(),
                locals: locals_of(file.vars()),
                state: Vec::new(),
                strings: Vec::new(),
                dialog: String::new(),
                sound_set: String::new(),
                head_morph: String::new(),
                perception_class: None,
                appearance: None,
                abilities: Vec::new(),
            })
        }
        "utp" => {
            let bytes = install.read(template).ok()?;
            let file = Placeable::parse(&bytes).ok()?;
            // The same file by its labels, for the fields core's `world::objects::placeables::read_fields` asks by name.
            let fields = daolib_sys::Gff3::parse(&bytes).ok()?;
            Some(placeable_script(&file, &fields))
        }
        "utm" => {
            // A store's template carries a script and a VarTable and nothing else of what the script world takes.
            let file = install.read(template).and_then(|b| Store::parse(&b)).ok()?;
            Some(TemplateScript {
                script: file.text(StoreText::EventScript).unwrap_or_default(),
                locals: locals_of(file.vars()),
                state: Vec::new(),
                strings: Vec::new(),
                dialog: String::new(),
                sound_set: String::new(),
                head_morph: String::new(),
                perception_class: None,
                appearance: None,
                abilities: Vec::new(),
            })
        }
        "utt" => {
            let file = install.read(template).and_then(|b| TriggerTemplate::parse(&b)).ok()?;
            Some(trigger_script(&file))
        }
        _ => None,
    }
}

fn locals_of(vars: Vec<(String, TemplateVar)>) -> paragon_core::world::state::script_variables::Locals {
    let mut locals = paragon_core::world::state::script_variables::Locals::default();
    for (name, value) in vars {
        match value {
            TemplateVar::Int(v) => _ = locals.ints.declare(name, v),
            TemplateVar::Float(v) => _ = locals.floats.declare(name, v),
            TemplateVar::String(v) => _ = locals.strings.declare(name, v),
            // An object variable loads as OBJECT_INVALID whatever the file holds (-1 passed at 0x00704520), and must be
            // declared: SetLocalObject of an undeclared name does nothing (0x00703E70), so rules_core's
            // AI_THREAT_TARGET was never kept and no creature attacked (#429).
            TemplateVar::Object => {
                _ = locals
                    .objects
                    .declare(name, paragon_core::scripting::value::OBJECT_INVALID)
            }
            // A resource is GetLocalResource's, not GetLocalString's: a talk trigger's
            // TRIG_TALK_DIALOG_OVERRIDE (sf-creatures, the basement's first door).
            TemplateVar::Resource(v) => _ = locals.resources.declare(name, v),
        }
    }
    locals
}

/// A creature template's script, VarTable, state and abilities, through core's typed view.
fn creature_script(file: &Creature) -> TemplateScript {
    let state = [
        ("allegiance.group", CreatureInt::GroupId),
        ("allegiance.team", CreatureInt::TeamId),
        // ReadFields writes the TeamId into the original team too (0x0069B15A).
        ("allegiance.original_team", CreatureInt::TeamId),
        ("creature.profile.rank", CreatureInt::Rank),
        // The treasure scripts roll its loot by it (GetCreatureProperty 315).
        ("creature.profile.treasure_category", CreatureInt::TreasureCategory),
        ("protection.plot", CreatureInt::Plot),
        // SetPlotGiver's flag from the template (exe +0x25A), which the area map points to.
        ("map_marker.plot_giver", CreatureInt::IsPlotGiver),
        // Health and MaxHealth are not a creature's state: `CCCreature::ReadFields` (0x006C06F0) gives them to its Health
        // property, whose template read is the properties' to port; as keys here they were written and read by nothing.
        ("protection.immortal", CreatureInt::Immortal),
        ("creature.profile.combatant", CreatureInt::Combatant),
        ("creature.identity.gender", CreatureInt::Gender),
        ("creature.identity.race", CreatureInt::Race),
        ("creature.profile.package", CreatureInt::Package),
        ("creature.profile.package_ai", CreatureInt::PackageAI),
        // The template load reads CharType with the creature's own as its default (0x006C0A16, stored by 0x0069E480 at
        // 0x006C0A41), so a template without it leaves it unset (DAOLib dev/script_commands/players.md, IsHero).
        ("creature.profile.char_type", CreatureInt::CharType),
    ]
    .into_iter()
    .filter_map(|(key, field)| file.int(field).map(|v| (key, v as i32)))
    .chain(file.name_strref().map(|s| ("name.strref", s as i32)))
    .collect();
    TemplateScript {
        script: file.text(CreatureText::EventScript).unwrap_or_default(),
        locals: locals_of(file.vars()),
        state,
        strings: Vec::new(),
        dialog: file.text(CreatureText::DialogResRef).unwrap_or_default(),
        sound_set: file.text(CreatureText::SoundSet).unwrap_or_default(),
        head_morph: file.text(CreatureText::HeadMorph).unwrap_or_default(),
        perception_class: file.int(CreatureInt::PerceptionClass).map(|v| v as i32),
        appearance: None,
        // ReadFieldINT's 32 bits (0x00A37050), an entry of -1 given none (0x0071ECD0).
        abilities: paragon_core::game::abilities::lists::template_ability_order(|kind| {
            file.ability_list(kind).into_iter().map(|v| v as i32)
        })
        .collect(),
    }
}

/// A placeable template's script, VarTable, state, key and conversation, through core's typed view
/// (`templates::utp::Placeable`; the creature-only fields the generic access also asked of it, such as IsPlotGiver,
/// Race and TalentList, are in no placeable template: crates/daolib-sys/tests/templates.rs). The whole-number fields
/// `CCPlaceable::ReadFields` (0x00750370) itself reads are core's rule (`world::objects::placeables::read_fields`), given the file's fields by
/// their labels (`fields`); what `CCObject::ReadFields` (0x0069AAD0) reads before them is listed here.
fn placeable_script(file: &Placeable, fields: &daolib_sys::Gff3) -> TemplateScript {
    let state = [
        ("allegiance.group", PlaceableInt::GroupId),
        ("allegiance.team", PlaceableInt::TeamId),
        ("allegiance.original_team", PlaceableInt::TeamId),
        ("protection.plot", PlaceableInt::Plot),
    ]
    .into_iter()
    .filter_map(|(key, field)| file.int(field).map(|v| (key, v as i32)))
    // Its lock, health, trap, treasure and Useable (the interactive flag, +0x42C): the template's, which the .are
    // instance's then stand over where it has them (`Placed::instance_state`).
    .chain(paragon_core::world::objects::placeables::read_fields(&|label| {
        fields.int(label)
    }))
    .chain(
        file.strref(daolib_sys::PlaceableLoc::LocName)
            .map(|s| ("name.strref", s as i32)),
    )
    // LocPopupText (+0x5B8): the string reference, which GetPlaceablePopupText (0x0065F2E0) resolves through the talk table
    // when it is asked (core's scripting/commands/world/placeable_fields.rs).
    .chain(
        file.strref(daolib_sys::PlaceableLoc::PopupText)
            .map(|s| ("placeable.labels.popup.strref", s as i32)),
    )
    .collect();
    let strings = file
        .text(PlaceableText::KeyName)
        .filter(|t| !t.is_empty())
        .map(|t| ("placeable.lock.key.name", t))
        .into_iter()
        .collect();
    TemplateScript {
        script: file.text(PlaceableText::EventScript).unwrap_or_default(),
        locals: locals_of(file.vars()),
        state,
        strings,
        // sf-creatures: the basement's cannon, bookcase, statue and phylactery talk through their Conversation.
        dialog: file.text(PlaceableText::Conversation).unwrap_or_default(),
        sound_set: String::new(),
        head_morph: String::new(),
        perception_class: None,
        appearance: file.int(PlaceableInt::Appearance).map(|v| v as i32),
        abilities: Vec::new(),
    }
}

/// A trigger template's script, VarTable and group, through core's typed view (`templates::utt::Trigger`; the other
/// fields the generic access asked of it, as a creature's, are in no trigger template: crates/daolib-sys/tests/templates.rs).
fn trigger_script(file: &TriggerTemplate) -> TemplateScript {
    TemplateScript {
        script: file.event_script().unwrap_or_default(),
        locals: locals_of(file.vars()),
        state: file
            .group_id()
            .map(|v| ("allegiance.group", v as i32))
            .into_iter()
            .collect(),
        strings: Vec::new(),
        dialog: String::new(),
        sound_set: String::new(),
        head_morph: String::new(),
        perception_class: None,
        appearance: None,
        abilities: Vec::new(),
    }
}

/// A store's template (`.utm`, DAOLib dev/script_commands/stores.md: the template load 0x007EBDD0), through core's typed
/// view (`templates::utm::Store`): its MarkUp and MarkDown where it has them, the base items of its WillNotBuy and
/// WillOnlyBuy lists, and the items of its StoreList's panels, each (InventoryRes, StackSize, Infinite). StoreGold and
/// MaxBuyPrice are in no store template (crates/daolib-sys/tests/templates.rs) and the schema has no field for them: none,
/// which leaves the store's own (no limit to either).
pub fn store_template(install: &Index, template: &str) -> Option<paragon_core::game::store::StoreTemplate> {
    let file = install
        .read(&format!("{template}.utm"))
        .and_then(|b| Store::parse(&b))
        .ok()?;
    let items = file
        .stock()
        .into_iter()
        .filter_map(|e| {
            Some(paragon_core::game::store::StoreStock {
                resref: e.inventory_res.filter(|r| !r.is_empty())?,
                // Read over the item's own, as read (`CCItem::ReadEntryFields` 0x00753710).
                stack: e.stack_size.map(|v| v as i32),
                infinite: e.infinite.unwrap_or(0) != 0,
            })
        })
        .collect();
    let rows = |list: Vec<i64>| list.into_iter().map(|v| v as i32).collect();
    Some(paragon_core::game::store::StoreTemplate {
        fields: paragon_core::game::store::StoreFields {
            markup: file.mark_up().map(|v| v as i32),
            markdown: file.mark_down().map(|v| v as i32),
            money: None,
            max_buy_price: None,
            will_not_buy: rows(file.will_not_buy()),
            will_only_buy: rows(file.will_only_buy()),
        },
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The template loader 0x00704240 declares a template's object variable as OBJECT_INVALID (-1 passed at 0x00704520),
    /// so a script's SetLocalObject of it, which never creates (0x00703E70), keeps its value: rules_core's AI_THREAT_TARGET
    /// (#429).
    #[test]
    fn template_loader_0x00704240_declares_an_object_variable_as_object_invalid() {
        /// Fixture: a creature template's object variable, as rules_core keeps its threat target.
        const THREAT_TARGET: &str = "AI_THREAT_TARGET";
        let locals = locals_of(vec![(THREAT_TARGET.into(), TemplateVar::Object)]);
        assert_eq!(
            locals.objects.get(THREAT_TARGET),
            Some(&paragon_core::scripting::value::OBJECT_INVALID)
        );
    }

    /// A placeable's lock is its template's: the laboratory key's door keeps its KeyName, which the unlock reads, and its
    /// flags (issue #142: the door was unlockable by nothing).
    #[test]
    fn a_locked_doors_key_is_its_templates() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let door = template_script(&install, "bhm200ip_to_spider_cave.utp").expect("door");
        assert_eq!(
            door.strings,
            [("placeable.lock.key.name", "bhm200ip_laboratory_key".to_owned())]
        );
        let state = |k: &str| door.state.iter().find(|s| s.0 == k).map(|s| s.1);
        assert_eq!(state("placeable.lock.key_required"), Some(1));
        assert_eq!(state("placeable.lock.key.auto_remove"), Some(1));
        assert_eq!(state("placeable.lock.pick_lock"), Some(10000));
    }
}
