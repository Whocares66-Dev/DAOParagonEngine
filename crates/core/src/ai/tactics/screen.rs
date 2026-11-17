//! The tactics screen's side of a party member's tactics: the movie works on the selected character's own object, with
//! nothing of the engine's between (the scene, `GUI::GUITactics` 0x0072DA00, holds no tactics).
//!
//! What the movie does, in the order a player meets it:
//! 1. It opens over the selected character and sends `RefreshTacticsData 1`: every row's item brought up to date
//!    ([`message`]).
//! 2. It asks what it may offer, by seven fscommands answered from the area's one set of rules ([`question`]): targets,
//!    base conditions, conditions, commands, abilities, modes, items.
//! 3. It reads the object's attributes by their tree path below [`TOKEN`] ([`attribute`], [`member_count`]) and writes a
//!    row's attributes the same way ([`set_attribute`]): the write lands in the creature's own row at once.
//! 4. After a pick it sends `DirtyPreset`, and after a condition `ValidateAction <row>`; presets come as
//!    `LoadPreset <place> <kind>` and `SavePreset <slot>`, the behaviour as `SetBehaviour <behaviour>` ([`message`]).
//!
//! The six messages are `PartyTactics`' handlers (`RegisterMessageHandlers` 0x007B0D20), the seven questions
//! `GuiFSCommand::ListTactic*` (0x00714770 to 0x00714FD0) over the rules of [`super::offers`].

use super::offers::Offers;
use super::party_tactics::PartyTactics;
use super::row::{ItemTemplateDisplay, NamedFollower};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;

/// The data tree's root of the selected character's tactics (`<creature>.Tactics`, the member named at 0x006B50A4).
pub const TOKEN: &str = "GUI.SelectedChar.Tactics";

/// The creature `ListTacticActions` and `ListTacticAbilities` ask for when their argument has no number: the stream's
/// preset, 0xFFFFFFFF (0x00714E9F, 0x0071504F).
const NO_CREATURE: u32 = u32::MAX;

/// The tutorial event a loaded preset sends (`TutorialControl::SendEvent(0x430, 0)` at 0x007AE581 and 0x007AE681).
const PRESET_LOADED_TUTORIAL: i32 = 0x430;

/// script.ldf's `PROPERTY_SIMPLE_AI_BEHAVIOR`: the behaviour the screen sets (`push 0x12` at 0x007AD147).
const AI_BEHAVIOUR: i32 = 18;

/// The `LoadPreset` kinds (the message's +8, 0x007AE4D7 and 0x007AE59E): a custom slot or a predefined preset; any other
/// switches the party AI off.
const LOAD_CUSTOM: i32 = 1;
const LOAD_PREDEFINED: i32 = 2;

/// The text of an attribute below [`TOKEN`] (the movie's `GetValue`). Bools read 0 or 1; the follower words and the item
/// are unsigned attributes (`SmartData::Attribute<unsigned int>`, text 0x004B1BC0), so "none" reads 4294967295.
pub fn attribute(t: &PartyTactics, rest: &[&str]) -> Option<String> {
    Some(match rest {
        // The list's own value: the movie rebuilds its rows when the list tells it of a change.
        [] | ["TacticsList"] => format!("{}:{}:{}", t.owner(), t.rows().len(), t.list_notices()),
        ["Enabled"] => u8::from(t.party_ai()).to_string(),
        ["Dirty"] => u8::from(t.edited()).to_string(),
        ["PresetType"] => t.preset().number().to_string(),
        ["PresetIndex"] => t.preset_index().to_string(),
        ["NumCustomSlots"] => t.custom_slots().len().to_string(),
        ["PresetIdList"] => t.preset_ids().len().to_string(),
        ["PresetIdList", n] => t.preset_ids().get(n.parse::<usize>().ok()?)?.to_string(),
        ["TacticsList", n, field] => {
            let r = t.rows().get(n.parse::<usize>().ok()?)?;
            match *field {
                "Enabled" => u8::from(r.enabled).to_string(),
                "Target" => r.target.to_string(),
                "TargetID" => r.target_follower.word().to_string(),
                "Condition" => r.condition.to_string(),
                "ConditionID" => r.condition_follower.word().to_string(),
                "Command" => r.command.to_string(),
                "CommandParam" => r.command_param.to_string(),
                "CommandItem" => r.item.unwrap_or(u32::MAX).to_string(),
                "ItemName" => r.item_name.clone(),
                "ItemIcon" => r.item_icon.clone(),
                _ => return None,
            }
        }
        _ => return None,
    })
}

/// How many members a list below [`TOKEN`] has (`GetNumMembers`); none for another path. A creature without tactics has
/// empty lists.
pub fn member_count(t: Option<&PartyTactics>, path: &str) -> Option<usize> {
    match path.strip_prefix(TOKEN)?.strip_prefix('.')? {
        "TacticsList" => Some(t.map_or(0, |t| t.rows().len())),
        "PresetIdList" => Some(t.map_or(0, |t| t.preset_ids().len())),
        _ => None,
    }
}

/// The movie's write of an attribute below [`TOKEN`] (`SetValue`), into the creature's own object at once. An int
/// attribute takes the text's number; an unsigned one (a follower word, the item) parses as the stream's unsigned read
/// (0x004B1B80 over 0x004B19E0: "-1" is 0xFFFFFFFF) and text that does not parse, the movie's "undefined" and "", leaves
/// it as it was. Whether the path is one of the object's.
pub fn set_attribute(world: &mut World, creature: u32, rest: &[&str], value: &str) -> bool {
    let Some(t) = PartyTactics::of_mut(world, creature) else {
        return false;
    };
    let int = || value.trim().parse::<f64>().map_or(0, |v| v as i32);
    let unsigned = || crate::game::combat::read_unsigned(&mut { value });
    match rest {
        ["Enabled"] => t.set_party_ai(int() != 0),
        ["TacticsList", n, field] => {
            let Some(r) = n.parse::<usize>().ok().and_then(|n| t.row_mut(n)) else {
                return true;
            };
            match *field {
                "Enabled" => r.enabled = int() != 0,
                "Target" => r.target = int(),
                "Condition" => r.condition = int(),
                "Command" => r.command = int(),
                "CommandParam" => r.command_param = int(),
                "TargetID" => r.target_follower = unsigned().map_or(r.target_follower, NamedFollower::from_word),
                "ConditionID" => {
                    r.condition_follower = unsigned().map_or(r.condition_follower, NamedFollower::from_word);
                }
                "CommandItem" => r.item = unsigned().map_or(r.item, |id| (id != u32::MAX).then_some(id)),
                _ => return false,
            }
        }
        _ => return false,
    }
    true
}

/// The screen's message to the selected creature's tactics, `<name> <args>` below [`TOKEN`]; whether it was one of the
/// six. A creature without tactics receives none of them. `display` reads an item template's name and icon.
pub fn message(f: &mut Functions<'_>, creature: u32, text: &str, display: &mut ItemTemplateDisplay) -> bool {
    let Some(rest) = text.strip_prefix(TOKEN).and_then(|r| r.strip_prefix('.')) else {
        return false;
    };
    let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
    let n: Vec<i32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    if !matches!(
        name,
        "DirtyPreset" | "RefreshTacticsData" | "ValidateAction" | "SavePreset" | "LoadPreset" | "SetBehaviour"
    ) {
        return false;
    }
    if PartyTactics::of(f.world, creature).is_none() {
        return true;
    }
    match (name, n.as_slice()) {
        ("DirtyPreset", _) => {
            if let Some(t) = PartyTactics::of_mut(f.world, creature) {
                t.mark_edited();
            }
        }
        // The message's flag is `flag != 0` (0x007AD174).
        ("RefreshTacticsData", n) => {
            PartyTactics::refresh_items(f.world, creature, n.first().is_some_and(|&flag| flag != 0), display);
        }
        ("ValidateAction", [row, ..]) => validate_action(f, creature, *row),
        ("SavePreset", [slot, ..]) => {
            if let Some(t) = PartyTactics::of_mut(f.world, creature) {
                t.save_custom(*slot);
            }
        }
        ("LoadPreset", [place, kind, ..]) => load_preset(f, creature, *place, *kind),
        ("SetBehaviour", [behaviour, ..]) => set_behaviour(f, creature, *behaviour),
        _ => {}
    }
    true
}

/// `HandleMessage_ValidateActionMessage` (0x007B0170): the row's command checked by the rules the script command uses.
fn validate_action(f: &mut Functions<'_>, creature: u32, row: i32) {
    let (Some(data), Ok(row)) = (f.data, usize::try_from(row)) else {
        return;
    };
    let Some(mut t) = PartyTactics::of(f.world, creature).cloned() else {
        return;
    };
    t.validate_row(&Offers::new(f.world, data), row);
    if let Some(own) = PartyTactics::of_mut(f.world, creature) {
        *own = t;
    }
}

/// `HandleMessage_LoadPresetMessage` (0x007AE4B0): a predefined preset (its load is the scripts' own,
/// [`PartyTactics::load_predefined`]), a custom slot, or any other kind, the party AI switched off. A preset loaded sends
/// the tutorial event.
fn load_preset(f: &mut Functions<'_>, creature: u32, place: i32, kind: i32) {
    let loaded = match kind {
        LOAD_PREDEFINED => match PartyTactics::of_mut(f.world, creature).and_then(|t| t.predefined_at(place)) {
            Some(id) => {
                PartyTactics::load_predefined(f, creature, id);
                true
            }
            None => false,
        },
        LOAD_CUSTOM => PartyTactics::of_mut(f.world, creature).is_some_and(|t| t.load_custom(place)),
        _ => {
            if let Some(t) = PartyTactics::of_mut(f.world, creature) {
                t.switch_off();
            }
            false
        }
    };
    if loaded {
        crate::gui::tutorials::queue_training_event(f.world, PRESET_LOADED_TUTORIAL);
    }
}

/// `HandleMessage_SetBehaviourMessage` (0x007AD120): the behaviour is the creature's property 18, its base set
/// (`CCCreatureStats::SetBase` 0x0071B230) and its attributes refreshed; it is not tactics state.
fn set_behaviour(f: &mut Functions<'_>, creature: u32, behaviour: i32) {
    f.set_property(
        creature,
        AI_BEHAVIOUR,
        crate::world::properties::TOTAL,
        behaviour as f32,
    );
}

/// One of the screen's seven questions, answered as the movie reads it: `_root.fsc_retval`'s ints and, for targets and
/// conditions, `_root.fsc_retval2`'s, the follower word beside each (the -1 of "none" included). None for another name.
pub fn question(world: &World, data: &dyn Data, name: &str, args: &str) -> Option<(Vec<i32>, Option<Vec<i32>>)> {
    let offers = Offers::new(world, data);
    let pairs = |list: Vec<(i32, NamedFollower)>| {
        let (ids, followers) = list.into_iter().map(|(id, f)| (id, f.word() as i32)).unzip();
        (ids, Some(followers))
    };
    let creature_target_base = || {
        let mut rest = args;
        let mut read = (NO_CREATURE, 0, 0);
        if let Some(c) = crate::game::combat::read_unsigned(&mut rest) {
            read.0 = c;
            if let Some(t) = crate::game::combat::read_int(&mut rest) {
                read.1 = t;
                if let Some(b) = crate::game::combat::read_int(&mut rest) {
                    read.2 = b;
                }
            }
        }
        read
    };
    let atoi = || crate::scripting::strings::atol(args);
    Some(match name {
        // 0x00714860: `atoi` of the whole argument, taken unsigned.
        "ListTacticTargets" => pairs(offers.targets(atoi() as u32)),
        // 0x00714A00.
        "ListTacticBaseConditions" => (offers.base_conditions(atoi()), None),
        // 0x00714AF0: "<base> <target>", split at the first space; with none, both are the whole argument.
        "ListTacticConditions" => {
            let (base, target) = args.split_once(' ').unwrap_or((args, args));
            pairs(offers.conditions(
                crate::scripting::strings::wcstol(base),
                crate::scripting::strings::wcstol(target),
            ))
        }
        // 0x00714E20 and 0x00714FD0: "<creature> <target> <base>" read in turn from one stream; a read that finds no
        // number keeps its preset and ends the reading.
        "ListTacticActions" => {
            let (creature, target, base) = creature_target_base();
            (offers.commands(creature, target, base), None)
        }
        "ListTacticAbilities" => {
            let (creature, _, base) = creature_target_base();
            (offers.abilities(creature, base), None)
        }
        // 0x00714D30.
        "ListTacticModalAbilities" => (offers.modal_abilities(atoi() as u32), None),
        // 0x00714770: the items' object ids.
        "ListTacticItems" => (offers.items(atoi()).into_iter().map(|i| i as i32).collect(), None),
        _ => return None,
    })
}

/// `GuiFSCommand::GetObjectNameByID` 0x007160B0, the movie's "<id>" (a follower a row names): the id read as the stream's
/// unsigned int, 0xFFFFFFFF where it gives none (0x00716158); the name of the object of that id, blank for none. The
/// host gives the `names` of the objects the screen can ask about (the pool's and those its rows name).
pub fn object_name_by_id(names: &[(u32, String)], args: &str) -> String {
    let id = crate::game::combat::read_unsigned(&mut { args }).unwrap_or(u32::MAX);
    names
        .iter()
        .find(|(m, _)| *m == id)
        .map_or_else(String::new, |(_, name)| name.clone())
}
