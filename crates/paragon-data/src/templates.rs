//! The templates the game makes its objects from, read for the script world: a creature's `.utc`, a placeable's `.utp`,
//! an item's `.uti`, a store's `.utm` and a trigger's `.utt`. [`template_script`] gives what every kind shares (its
//! event script, the variables its VarTable declares, the state the script functions read), each kind by its own reader
//! below it; [`store_template`] gives a store's prices and stock.

use crate::tables::Tables;
use paragon_assets::Index;
use paragon_formats::template::{
    AbilityList, Creature, Placeable, Template, Trigger as TriggerTemplate, VarEntry, Variable,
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
    /// A creature's perception range as `CCCreatureStats::LoadFromTemplate` (0x0071F520) leaves it: ranges.gda's
    /// (m2da 134) PrimaryRange at its PerceptionClass, at core's `PERCEPTION_CLASS_CONSTRUCTED` where it has none
    /// (0x0071F5F5); none where that row has no cell, the range then left as it was (0x0071F60D stores only a found
    /// cell).
    pub perception_range: Option<f32>,
    /// A creature's abilities in the order the template gives them (core's `load_template_ability_lists`,
    /// `CCCreatureStats::LoadTemplateAbilityLists` 0x0071F1F0: its SpellList's SpellNumbers, TalentList's
    /// TalentNumbers, then SkillList's SkillIDs, each added by 0x0071EAC0; the perception class below is the tail of
    /// `LoadFromTemplate` 0x0071F520).
    pub abilities: Vec<i32>,
    /// Its Appearance: a placeable's row of placeable_types (m2da 93), which names its state
    /// controller.
    pub appearance: Option<i32>,
}

impl TemplateScript {
    /// What a template of no script, state or conversation gives: its script and its VarTable alone.
    fn of_script(script: String, locals: paragon_core::world::state::script_variables::Locals) -> Self {
        Self {
            script,
            locals,
            state: Vec::new(),
            strings: Vec::new(),
            dialog: String::new(),
            sound_set: String::new(),
            head_morph: String::new(),
            perception_range: None,
            appearance: None,
            abilities: Vec::new(),
        }
    }
}

/// A template's script, VarTable and state (`<template>.<extension>`): each variable as (name,
/// value) by its type: 1 int, 2 float, 3 string, 12 resource, 4 object (none set in a
/// template); its GroupId, TeamId, Rank, Plot, Immortal, Combatant, gender, race and packages;
/// its abilities.
pub fn template_script(install: &Index, template: &str) -> Option<TemplateScript> {
    let kind = template.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    if !matches!(kind.as_str(), "utc" | "uti" | "utp" | "utm" | "utt") {
        return None;
    }
    let bytes = install.read(template).ok()?;
    let file = Template::parse(&bytes).ok()?;
    Some(script_from_template(install, &file, &kind))
}

/// Reads script state from the same parsed template used for its other fields.
pub(crate) fn script_from_template(install: &Index, file: &Template<'_>, kind: &str) -> TemplateScript {
    match kind {
        "utc" => creature_script(install, &file.creature()),
        "uti" => item_script(&file.item()),
        "utp" => placeable_script(&file.placeable()),
        "utm" => {
            // A store's template carries a script and a VarTable and nothing else of what the script world takes.
            let store = file.store();
            TemplateScript::of_script(store.event_script().unwrap_or_default(), locals_of(&store.var_table()))
        }
        _ => trigger_script(&file.trigger()),
    }
}

pub(crate) fn item_script(item: &paragon_formats::template::Item<'_>) -> TemplateScript {
    TemplateScript::of_script(item.event_script().unwrap_or_default(), locals_of(&item.var_table()))
}

/// A VarTable's variables as the game's scripts read them (`ScriptVariableTable::ReadFromGff3` 0x00704240, read by
/// paragon-formats' [`VarEntry::value`]): by name, an entry without a name, or of a type the template loader sets
/// nothing for or that no template of the install holds, left out.
pub(crate) fn locals_of(entries: &[VarEntry<'_>]) -> paragon_core::world::state::script_variables::Locals {
    declared(entries.iter().filter_map(|e| Some((e.name()?, e.value()?))))
}

fn declared(
    vars: impl IntoIterator<Item = (String, Variable)>,
) -> paragon_core::world::state::script_variables::Locals {
    let mut locals = paragon_core::world::state::script_variables::Locals::default();
    for (name, value) in vars {
        match value {
            Variable::Int(v) => _ = locals.ints.declare(name, v),
            Variable::Float(v) => _ = locals.floats.declare(name, v),
            Variable::String(v) => _ = locals.strings.declare(name, v),
            // An object variable loads as OBJECT_INVALID whatever the file holds (-1 passed at 0x00704520), and must be
            // declared: SetLocalObject of an undeclared name does nothing (0x00703E70), so rules_core's
            // AI_THREAT_TARGET was never kept and no creature attacked (#429).
            Variable::Object => {
                _ = locals
                    .objects
                    .declare(name, paragon_core::scripting::value::OBJECT_INVALID);
            }
            // A resource is GetLocalResource's, not GetLocalString's: a talk trigger's
            // TRIG_TALK_DIALOG_OVERRIDE (sf-creatures, the basement's first door).
            Variable::Resource(v) => _ = locals.resources.declare(name, v),
            // A location, player, event, command, effect or item property: no template of the install holds one.
            Variable::Other(_) => {}
        }
    }
    locals
}

/// A creature template's list of abilities of a kind as `LoadTemplateAbilityList` (0x0071ECD0) numbers it, an entry
/// without its number read as the loader's default, which adds none.
fn ability_list(file: &Creature<'_>, kind: i32) -> Vec<i32> {
    [AbilityList::Talents, AbilityList::Spells, AbilityList::Skills]
        .into_iter()
        .find(|list| *list as i32 == kind)
        .map_or_default(|list| {
            file.abilities(list)
                .into_iter()
                .map(|n| n.unwrap_or(paragon_core::game::abilities::lists::NO_TEMPLATE_ABILITY))
                .collect()
        })
}

/// A creature template's script, VarTable, state and abilities, through paragon-formats' typed view.
fn creature_script(install: &Index, file: &Creature<'_>) -> TemplateScript {
    let look = file.appearance_data();
    let byte = |v: Option<u8>| v.map(i32::from);
    // GroupId, TeamId, Plot, Immortal and the name (LocName) are `CCObject::ReadFields`'s (0x0069AAD0), which every
    // class's template read calls first: core's `object::saved::read_fields` over the template's fields by name.
    let state: [(&'static str, Option<i32>); 9] = [
        ("creature.profile.rank", file.rank()),
        // The treasure scripts roll its loot by it (GetCreatureProperty 315).
        ("creature.profile.treasure_category", file.treasure_category()),
        // SetPlotGiver's flag from the template (exe +0x25A), which the area map points to.
        ("map_marker.plot_giver", byte(file.is_plot_giver())),
        // Health and MaxHealth are not a creature's state: `CCCreature::ReadFields` (0x006C06F0) gives them to its
        // Health property, whose template read is the properties' to port; as keys here they were written and read by
        // nothing.
        ("creature.profile.combatant", file.combatant()),
        (
            "creature.identity.gender",
            byte(
                look.as_ref()
                    .and_then(paragon_formats::template::AppearanceData::gender),
            ),
        ),
        ("creature.identity.race", file.race()),
        ("creature.profile.package", file.package()),
        ("creature.profile.package_ai", file.package_ai()),
        // The template load reads CharType with the creature's own as its default (0x006C0A16, stored by 0x0069E480 at
        // 0x006C0A41), so a template without it leaves it unset (DAOLib dev/script_commands/players.md, IsHero).
        ("creature.profile.char_type", byte(file.char_type())),
    ];
    let state = state
        .into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
        // NoPermDeath and IsSelectable (0x006C0A0E, 0x006C0A63): core's rule over them.
        .chain(paragon_core::world::area::creature_template_state(
            &paragon_core::world::area::CreatureTemplateBytes {
                no_perm_death: file.no_perm_death(),
                is_selectable: file.is_selectable(),
            },
        ))
        .collect();
    TemplateScript {
        script: file.event_script().unwrap_or_default(),
        locals: locals_of(&file.var_table()),
        state,
        strings: Vec::new(),
        // `CCCreature::ReadFields` (0x006C06F0) runs `CCObject::ReadFields` (0x0069AAD0, `"Conversation"`) first,
        // then reads `"DialogResRef"` over it (0x006C0B69).
        dialog: file
            .dialog_res_ref()
            .filter(|d| !d.is_empty())
            .or_else(|| file.conversation())
            .unwrap_or_default(),
        sound_set: file.sound_set().unwrap_or_default(),
        head_morph: look.and_then(|l| l.head_morph()).unwrap_or_default(),
        perception_range: perception_range(install, file),
        appearance: None,
        // ReadFieldINT's 32 bits (0x00A37050), an entry of -1 given none (0x0071ECD0).
        abilities: paragon_core::game::abilities::lists::template_ability_order(|kind| ability_list(file, kind))
            .collect(),
    }
}

/// ranges.gda, the m2da `LoadFromTemplate` reads the perception range from (`PUSH 0x86`).
const RANGES_TABLE: i32 = 134;

/// A creature template's perception range ([`TemplateScript::perception_range`]): ranges.gda's PrimaryRange (the hash
/// 0x45BD822C) at the template's PerceptionClass, else at the class the stats are made with.
fn perception_range(install: &Index, file: &Creature<'_>) -> Option<f32> {
    let class = file.perception_class().map_or(
        paragon_core::game::combat::perception::PERCEPTION_CLASS_CONSTRUCTED,
        i32::from,
    );
    let cell = install.worksheet_cell(RANGES_TABLE, class, "PrimaryRange").ok()?;
    cell.number().map(|r| r as f32)
}

/// A placeable template's script, VarTable, conversation and appearance, through paragon-formats' typed view (the
/// creature-only fields the generic access also asked of it, such as IsPlotGiver, Race and TalentList, are in no
/// placeable template: DAOLib's `dev/gff3_schema_utp.csv`). Its fields (the object's records and the placeable's) are
/// read by its class's template read over the file's fields by name ([`crate::fields::TemplateFields`], core's
/// `placeable::saved::read_fields`).
fn placeable_script(file: &Placeable<'_>) -> TemplateScript {
    TemplateScript {
        // sf-creatures: the basement's cannon, bookcase, statue and phylactery talk through their Conversation.
        dialog: file.conversation().unwrap_or_default(),
        appearance: file.appearance().map(|v| v as i32),
        ..TemplateScript::of_script(file.event_script().unwrap_or_default(), locals_of(&file.var_table()))
    }
}

/// A trigger template's script and VarTable, through paragon-formats' typed view; its GroupId is
/// `CCObject::ReadFields`'s (0x0069AAD0), core's `object::saved::read_fields` over the template's fields by name (the
/// other fields the generic access asked of it, as a creature's, are in no trigger template: DAOLib's
/// `dev/gff3_schema_utt.csv`).
fn trigger_script(file: &TriggerTemplate<'_>) -> TemplateScript {
    TemplateScript::of_script(file.event_script().unwrap_or_default(), locals_of(&file.var_table()))
}

/// A store's template (`.utm`, DAOLib dev/script_commands/stores.md: the template load 0x007EBDD0), read by
/// [`store_of`]. StoreGold and MaxBuyPrice are in no store template (DAOLib's `dev/gff3_schema_utm.csv`): none, which
/// leaves the store's own (no limit to either).
pub fn store_template(install: &Index, template: &str) -> Option<paragon_core::game::store::StoreTemplate> {
    let bytes = install.read(&format!("{template}.utm")).ok()?;
    Some(store_of(&Template::parse(&bytes).ok()?.store().read()))
}

/// A store's struct as `Store::ReadFields` (0x007EBDD0) reads it, a template's and an area's instance alike
/// (paragon-formats' [`paragon_formats::template::Store::read`]): its four numbers where it has them, the base items of
/// its WillNotBuy and WillOnlyBuy lists (an entry without one read as 0, as the exe keeps it), and the items of its
/// StoreList's panels, each (InventoryRes, StackSize, Infinite), one with no InventoryRes passed over.
pub fn store_of(store: &paragon_formats::template::StoreRead) -> paragon_core::game::store::StoreTemplate {
    let items = store
        .stock
        .iter()
        .filter_map(|(resref, stack, infinite)| {
            Some(paragon_core::game::store::StoreStock {
                resref: resref.clone().filter(|r| !r.is_empty())?,
                // Read over the item's own, as read (`CCItem::ReadEntryFields` 0x00753710).
                stack: *stack,
                infinite: infinite.unwrap_or(0) != 0,
            })
        })
        .collect();
    let rows = |list: &[Option<i32>]| list.iter().map(|v| v.unwrap_or(0)).collect();
    paragon_core::game::store::StoreTemplate {
        fields: paragon_core::game::store::StoreFields {
            markup: store.mark_up,
            markdown: store.mark_down,
            money: store.store_gold,
            max_buy_price: store.max_buy_price,
            will_not_buy: rows(&store.will_not_buy),
            will_only_buy: rows(&store.will_only_buy),
        },
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The template loader 0x00704240 declares a template's object variable as OBJECT_INVALID (-1 passed at
    /// 0x00704520), so a script's SetLocalObject of it, which never creates (0x00703E70), keeps its value: rules_core's
    /// AI_THREAT_TARGET (#429).
    #[test]
    fn template_loader_0x00704240_declares_an_object_variable_as_object_invalid() {
        /// Fixture: a creature template's object variable, as rules_core keeps its threat target.
        const THREAT_TARGET: &str = "AI_THREAT_TARGET";
        let locals = declared([(THREAT_TARGET.to_owned(), Variable::Object)]);
        assert_eq!(
            locals.objects.get(THREAT_TARGET),
            Some(&paragon_core::scripting::value::OBJECT_INVALID)
        );
    }

    /// A placeable's lock is its template's, as its class reads the `.utp` by name: the laboratory key's door keeps its
    /// KeyName, which the unlock reads, and its flags (issue #142: the door was unlockable by nothing).
    #[test]
    fn a_locked_doors_key_is_its_templates() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let bytes = install.read("bhm200ip_to_spider_cave.utp").expect("door");
        let file = paragon_formats::gff3::File::parse(&bytes).expect("a GFF3 file");
        let mut world = paragon_core::world::World::default();
        let door = world.add(
            paragon_core::world::state::object::ObjectType::Placeable,
            "door",
            "bhm200ip_to_spider_cave",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::world::objects::placeable::saved::read_fields(
            &mut paragon_core::scripting::delivery::functions(&mut world).game,
            door,
            &crate::fields::TemplateFields(file.root()),
        );
        let lock = &world.placeable(door).unwrap().lock;
        assert_eq!(lock.key.name, "bhm200ip_laboratory_key");
        assert_eq!((lock.key_required, lock.key.auto_remove, lock.pick_lock), (1, 1, 10000));
    }
}
