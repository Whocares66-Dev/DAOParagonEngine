//! The tactics screen: the game's tactics.gfx (the full-screen GUI `Tactics`, scene 0x17, layer 3, the book), opened by
//! (Scene class `GUITactics`: its show 0x0072DAE0 only counts shows, nothing reads the count; its Close 0x0072DB00 is the base close.)
//! the navbar's button and the key (`ToggleFullScreenGUI Tactics`), over the creature the interface has selected
//! (`GUI.SelectedChar`). The tactics themselves are paragon-core's model (combat.rs's `TacticsData`, the exe's
//! `PartyTactics`); this file is the screen: the paths the movie reads and writes, its messages, and the lists it is
//! offered (`ListTactic*`).
//!
//! What was taken from where:
//! - The movie (tactics.gfx's ActionScript, decompiled under DAOLib's `build\gfx\tactics_as`; classes `Tactics`,
//!   `TacticRow`, `ConditionPicker`, `ActionPicker`, `PresetPicker`, `BehaviourPicker`): the paths under
//!   `GUI.SelectedChar.Tactics` (`Enabled`, `Dirty`, `PresetType`, `PresetIndex`, `PresetIdList`, `NumCustomSlots`,
//!   `TacticsList.<n>.Enabled/Target/TargetID/Condition/ConditionID/Command/CommandParam/CommandItem/ItemName/ItemIcon`),
//!   the behaviour as `GUI.SelectedChar.Attributes.18.Total`; the rows written by `SetValue` and read back at once.
//! - The engine (DAOLib dev/PARTY.md, "Tactics: the engine's share" and "The tactics screen's messages"; dev/GUI.md,
//!   "The tactics screen" and section 5): the rows are the creature's `PartyTactics` attributes, written straight by the
//!   movie's SetValue, so they write through at once (seen in play, GUI.md); `DirtyPreset` 0x007AD100, `SavePreset`
//!   0x007AE780, `LoadPreset` 0x007AE4B0, `SetBehaviour` 0x007AD120, `RefreshTacticsData` 0x007AD170, `ValidateAction`
//!   0x007B0170 (read again here: it checks the row with `ForScript_SetTacticEntry` 0x007B0040 and, refused, sets
//!   Command 0, CommandParam 0 and CommandItem -1).
//! - The lists (read here in the exe, GOG addresses): `ListTacticTargets` 0x00714860 over 0x007B0A80,
//!   `ListTacticBaseConditions` 0x00714A00 over 0x007AF570, `ListTacticConditions` 0x00714AF0 over 0x007AEB50,
//!   `ListTacticActions` 0x00714E20 over 0x007AFE80, `ListTacticAbilities` 0x00714FD0 over 0x007AED50,
//!   `ListTacticModalAbilities` 0x00714D30 over 0x007AEF50, `ListTacticItems` 0x00714770 over 0x007AF6C0 (the target
//!   type's ability mask 0x007AC000: Self 1, Enemy 4, any other 2). The column hashes resolved with DAOLib's
//!   tools/gda.py CRC.
//!
//! - A row's item (#215): `CommandItem` is the row's `command_item` (`PartyTacticEntry` +0xC8), written by the movie's
//!   PickAction; `RefreshTacticsData` runs the engine's item refresh (`paragon_core::game::combat::tactics::refresh_tactic_items`, 0x007ACDF0)
//!   at the next sync with the world, which gives the row the item's tag, resref and ability; `ItemName` and `ItemIcon`
//!   are the item's (its template's name and icon, else its base item's), or, the item gone, the saved resref's
//!   (0x007532E0, with the message's flag). The movie sees them when the list token changes (`digest`).
//! - The abilities offered: the creature's talents, spells and skills, each in the order given
//!   (`paragon_core::game::combat::abilities::Abilities::talents_spells_skills`, as 0x007AED50 walks 0x007199D0's vectors).
//!
//! The items (`ListTacticItems` over `ListItems` 0x007AF6C0) are listed from the party's inventory
//! (`Lists::items`), so a Use Item action is offered where one qualifies (0x007AFFC4).
//!
//! Not done (each an issue): the save-preset dialog's custom names. The tutorial highlight is the interface tree's
//! `GUI.GuiHighlights` (core's gui/tree.rs).

use paragon_core::game::combat::tactics::{TACTIC_USE_ITEM, TacticsData};
use paragon_core::gui::panels::tactics::{
    AbilityColumns, LOAD_PRESET_SCRIPT, LoadedPreset, TRAINING_PRESET_LOADED, handle_message_validate_action_message,
    load_preset, mark_dirty, save_preset,
};
use paragon_core::gui::tree::Tree;
use paragon_core::scripting::commands::names::{SET_CREATURE_PROPERTY, SET_TACTIC_PRESET_ID};
use std::collections::HashMap;
use std::sync::Mutex;

use paragon_core::gui::panels::tactics::{Lists, TOKEN, Tables};

/// The creatures whose `RefreshTacticsData` came (with its flag), run against the world at the next sync: the movie's
/// message reaches the tree, the items are the world's.
static REFRESH: Mutex<Vec<(u32, bool)>> = Mutex::new(Vec::new());

/// The tables read once from the install, on the movie's first ask.
pub fn make(tables: &mut Tables, install: &daolib_sys::Index) {
    tables.make_with(
        &|t, row, c| {
            install
                .worksheet_cell(t, row, c)
                .ok()
                .and_then(|c| c.number())
                .unwrap_or(0.0) as i32
        },
        &|t| install.worksheet_rows(t).unwrap_or_default(),
    );
}

/// An ability's abi_base columns, read once from the install.
pub fn ability_columns(tables: &Tables, install: &daolib_sys::Index, a: i32) -> AbilityColumns {
    tables.ability(a, &|c| {
        install
            .worksheet_cell(1, a, c)
            .ok()
            .and_then(|c| c.number())
            .unwrap_or(0.0) as i32
    })
}

/// The screen's messages that touch only the rows, taken as the movie sends them (it reads the rows straight after:
/// ValidateAction's Command, LoadPreset's rows): `DirtyPreset`, `ValidateAction <row>`, `SavePreset <slot>`,
/// `RefreshTacticsData`, and `LoadPreset <index> <type>` of types 0 and 1. True where it was one; `pending` is set where
/// the rows changed. A predefined preset (type 2) and `SetBehaviour` need the world: `message`.
pub fn hook_message(
    tree: &mut Tree,
    lists_tables: &Tables,
    install: Option<&daolib_sys::Index>,
    message: &str,
) -> bool {
    let Some(rest) = message.strip_prefix(TOKEN).and_then(|r| r.strip_prefix('.')) else {
        return false;
    };
    let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
    let n: Vec<i32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    let Some(at) = tree.members.get(tree.selected).map(|m| m.id) else {
        return true;
    };
    match name {
        // 0x007AD100.
        "DirtyPreset" => {
            if let Some(t) = tree.members[tree.selected].tactics.as_mut() {
                mark_dirty(t);
            }
        }
        // 0x007AD170: the item refresh of every row (0x007AD070), run with the world at the next sync (`apply_pending`).
        "RefreshTacticsData" => {
            let flag = n.first().is_some_and(|f| *f != 0);
            REFRESH.lock().unwrap().push((at, flag));
        }
        // 0x007B0170: the row checked as SetTacticEntry would take it; refused, Command 0, CommandParam 0 and CommandItem
        // -1 (the item's strings are not written: the next refresh clears them).
        "ValidateAction" => {
            let (Some(row), Some(install)) = (n.first().and_then(|r| usize::try_from(*r).ok()), install) else {
                return true;
            };
            let Some(mut rows) = tree.members[tree.selected].tactics.as_ref().map(|t| t.entries.clone()) else {
                return true;
            };
            let ability = |a| ability_columns(lists_tables, install, a);
            let lists = Lists {
                ability: &ability,
                tables: lists_tables,
                members: &tree.members,
                pool: &tree.pool,
                hero: tree.hero,
                party_items: &tree.party_items,
            };
            handle_message_validate_action_message(&lists, at, &mut rows, row);
            tree.members[tree.selected]
                .tactics
                .as_mut()
                .expect("read above")
                .entries = rows;
        }
        // 0x007AE780: the rows copied into the custom slot, which becomes the preset.
        "SavePreset" => {
            let Some(slot) = n.first().and_then(|s| usize::try_from(*s).ok()) else {
                return true;
            };
            let Some(t) = tree.members[tree.selected].tactics.as_mut() else {
                return true;
            };
            save_preset(t, slot);
        }
        // 0x007AE4B0, types 0 and 1: Dirty 0; Off: disabled, no preset, every row reset (0x007ABEC0: enabled, the rest 0,
        // no item, TargetID and ConditionID kept); custom: enabled, the rows the slot's.
        "LoadPreset" if n.get(1).is_some_and(|ty| *ty != LOAD_PRESET_SCRIPT) => {
            let (Some(&index), Some(&kind)) = (n.first(), n.get(1)) else {
                return true;
            };
            let Some(t) = tree.members[tree.selected].tactics.as_mut() else {
                return true;
            };
            // A loaded custom slot sends the tutorial event (0x007AE663); the world's turn comes at `apply_pending`.
            // The handler the message bus delivers to is registered at 0x007AE861; the custom slot's SendEvent is the call at 0x007AE681.
            let loaded = load_preset(t, index, kind); // the handler registered at 0x007AE861
            if loaded == LoadedPreset::Custom {
                tree.training_events.push(TRAINING_PRESET_LOADED);
            }
        }
        _ => return false,
    }
    tree.tactics_written = Some(at);
    true
}

/// The rows the interface changed put into the script world (the screen's writes are the creature's own attributes, so
/// they are the world's at once; Paragon's tree is a copy, so they are put back before the world is read again). Then a
/// `RefreshTacticsData` that came runs the item refresh on the world's rows (`refresh_tactic_items`, 0x007ACDF0), the
/// items' names and icons are found (`shown_items`, with the install and the talk tables), and the rows go back into the
/// tree.
pub fn apply_pending(
    tree: &mut Tree,
    world: &mut paragon_core::world::World,
    look: Option<(&daolib_sys::Index, &crate::conversation::dialogue::talks::Talks)>,
) {
    let Some(id) = tree.tactics_written.take() else { return };
    if let Some(t) = tree.members.iter().find(|m| m.id == id).and_then(|m| m.tactics.clone()) {
        paragon_core::game::combat::tactics::restore_tactics(world, id, t);
    }
    for kind in std::mem::take(&mut tree.training_events) {
        paragon_core::gui::tutorials::queue_training_event(world, kind);
    }
    let asked: Vec<(u32, bool)> = std::mem::take(&mut *REFRESH.lock().unwrap());
    for (who, flag) in asked {
        if !paragon_core::game::combat::tactics::refresh_tactic_items(world, who) {
            continue;
        }
        let rows = paragon_core::game::combat::tactics::tactics_of(world, who);
        if let (Some((install, talks)), Some(rows)) = (look, rows.as_ref()) {
            shown_items(world, install, talks, rows, flag, &mut tree.tactic_items);
        }
        if let Some(m) = tree.members.iter_mut().find(|m| m.id == who) {
            m.tactics = rows;
        }
    }
}

/// The item refresh's `ItemName` and `ItemIcon` of each Use Item row (0x007ACDF0): of a live item, its template's
/// LocalizedName and Icon, else its base item's NameStrRef and DefaultIcon (as the inventory's items are named); of a
/// gone one, with the message's flag, the saved resref's template (0x007532E0). Kept by resref, in the tree
/// (`Tree::tactic_items`).
fn shown_items(
    world: &paragon_core::world::World,
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    rows: &TacticsData,
    flag: bool,
    shown: &mut HashMap<String, (String, String)>,
) {
    for e in rows
        .entries
        .iter()
        .filter(|e| e.command == TACTIC_USE_ITEM && !e.item_resref.is_empty())
    {
        let live = world.get(e.command_item).filter(|o| o.item.is_some());
        if live.is_none() && !flag {
            continue;
        }
        let file = install
            .read(&format!("{}.uti", e.item_resref))
            .ok()
            .and_then(|b| daolib_sys::Item::parse(&b).ok());
        // The template's own BaseItem (0x00753402), the live item's only where no template is read.
        let base_item = file
            .as_ref()
            .map(|g| super::crafting::template_base_item(g).unwrap_or(0))
            .or_else(|| live.and_then(|o| o.item.as_ref()).map(|i| i.base_item));
        let base = |column: &str| base_item.and_then(|b| install.worksheet_cell(6, b, column).ok());
        let name = file
            .as_ref()
            .and_then(|g| talks.text_of(|strings| g.loc_text(daolib_sys::ItemLoc::LocalizedName, strings)))
            .or_else(|| {
                base("NameStrRef")
                    .and_then(|c| c.number())
                    .and_then(|n| talks.string(n as u32))
            })
            .unwrap_or_else(|| e.item_tag.clone());
        let icon = file
            .as_ref()
            .map(|g| super::crafting::template_icon(install, g))
            .unwrap_or_default();
        shown.insert(e.item_resref.to_ascii_lowercase(), (name, icon));
    }
}

/// Each frame before the tree is made again: the screen's writes into the world.
pub(crate) fn sync(
    tree: bevy::prelude::Res<crate::ui::gui::SharedTree>,
    mut world: bevy::prelude::ResMut<crate::scripting::ScriptWorld>,
    install: Option<bevy::prelude::Res<crate::world::level::Install>>,
    talks: Option<bevy::prelude::Res<crate::conversation::dialogue::talks::Talks>>,
) {
    let mut t = tree.0.lock().unwrap();
    if t.tactics_written.is_some() {
        let look = install.as_ref().map(|i| &*i.0).zip(talks.as_deref());
        apply_pending(&mut t, &mut world.0, look);
    }
}

/// The messages that need the world: `LoadPreset <index> 2` (a predefined preset: Enabled 1, Dirty 0, then
/// SetTacticPresetID of PresetIdList[index], whose event 83 has the scripts fill the rows) and `SetBehaviour <b>`
/// (property 18, PROPERTY_SIMPLE_AI_BEHAVIOR, set). True where it was one.
pub(crate) fn message(
    message: &str,
    tree: &crate::ui::gui::SharedTree,
    world: &mut crate::scripting::ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::talks::Talks,
) -> bool {
    use paragon_core::scripting::{
        machine::{Host as _, Machine},
        value::Value,
    };
    let Some(rest) = message.strip_prefix(TOKEN).and_then(|r| r.strip_prefix('.')) else {
        return false;
    };
    let (name, args) = rest.split_once(' ').unwrap_or((rest, ""));
    let n: Vec<i32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    if !matches!(name, "LoadPreset" | "SetBehaviour") {
        return false;
    }
    let who = {
        let mut t = tree.0.lock().unwrap();
        apply_pending(&mut t, &mut world.0, Some((install, talks)));
        t.members.get(t.selected).map(|m| m.id)
    };
    let Some(who) = who else { return true };
    match name {
        "LoadPreset" => {
            let (Some(&index), Some(2)) = (n.first(), n.get(1).copied()) else {
                return true;
            };
            let Some(mut t) = paragon_core::game::combat::tactics::tactics_of(&world.0, who) else {
                return true;
            };
            // 0x007AE4B0 type 2: Dirty 0 and Enabled 1 whatever the index, the id only where it is in range and nonzero.
            let loaded = load_preset(&mut t, index, LOAD_PRESET_SCRIPT); // the rows' reset is the call at 0x007AE71F
            // The attributes are written where they are in the exe; this puts the tree's copy back (the saved tactics' own load is the call at
            // 0x006BECDF).
            paragon_core::game::combat::tactics::restore_tactics(&mut world.0, who, t); // as 0x006BECDF's load
            let LoadedPreset::Script(preset) = loaded else {
                return true;
            };
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                let mut m = Machine::default();
                m.push(Value::Int(preset));
                m.push(Value::Object(who));
                if let Err(e) = f.call(&mut m, SET_TACTIC_PRESET_ID, 2) {
                    bevy::log::warn!("gui: tactics preset {preset}: {e}");
                }
            });
            // The call at 0x007AE563 once the preset is set (the control has to be there, gated as `SendEvent` is).
            paragon_core::gui::tutorials::queue_training_event(&mut world.0, TRAINING_PRESET_LOADED); // the call at 0x007AE581
            bevy::log::info!("gui: tactics of {who}: preset {preset} loaded");
        }
        _ => {
            let Some(&behaviour) = n.first() else { return true };
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                let mut m = Machine::default();
                m.push(Value::Int(1));
                m.push(Value::Float(behaviour as f32));
                m.push(Value::Int(18));
                m.push(Value::Object(who));
                if let Err(e) = f.call(&mut m, SET_CREATURE_PROPERTY, 4) {
                    bevy::log::warn!("gui: tactics behaviour {behaviour}: {e}");
                }
            });
            bevy::log::info!("gui: tactics of {who}: behaviour {behaviour}");
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::panels::tactics::set;

    /// A path below `GUI.SelectedChar.Tactics` with no item names found.
    fn get(id: u32, t: &TacticsData, rest: &[&str]) -> Option<String> {
        paragon_core::gui::panels::tactics::get(id, t, rest, &|_, _| String::new())
    }

    use paragon_core::game::combat::tactics::Tactic;
    use paragon_core::gui::tree::Member;
    use paragon_core::scripting::value::OBJECT_INVALID;

    fn data() -> TacticsData {
        TacticsData {
            enabled: true,
            preset_type: 1,
            entries: vec![
                Tactic {
                    enabled: true,
                    target_type: 3,
                    condition: 5,
                    command: 2,
                    ..Tactic::default()
                },
                Tactic::default(),
            ],
            presets: vec![2001, 2004],
            custom: vec![vec![Tactic::default(); 2]; 3],
            ..TacticsData::default()
        }
    }

    #[test]
    fn presets_save_and_load_and_a_dirty_mark() {
        let mut tree = Tree {
            members: vec![Member {
                id: 7,
                tactics: Some(data()),
                ..Member::default()
            }],
            selected: 0,
            ..Tree::default()
        };
        let tables = Tables::default();
        let t = |tree: &Tree| tree.members[0].tactics.clone().unwrap();
        for (m, check) in [
            ("GUI.SelectedChar.Tactics.SavePreset 2", 0),
            ("GUI.SelectedChar.Tactics.DirtyPreset", 1),
            ("GUI.SelectedChar.Tactics.LoadPreset 0 0", 2),
            ("GUI.SelectedChar.Tactics.LoadPreset 2 1", 3),
        ] {
            assert!(hook_message_rows(&mut tree, &tables, m));
            assert_eq!(tree.tactics_written, Some(7));
            tree.tactics_written = None;
            let d = t(&tree);
            match check {
                0 => {
                    assert_eq!(d.custom[2], d.entries);
                    assert_eq!((d.preset_type, d.preset_index, d.dirty), (1, 2, false));
                }
                1 => assert!(d.dirty),
                2 => {
                    assert!(!d.enabled && !d.dirty && d.preset_type == 0);
                    // Off: each row reset (0x007ABEC0, the call at 0x007AE71F) and then its Enabled set to 0 (0x007AE750).
                    assert!(d.entries.iter().all(|e| !e.enabled && e.command == 0));
                }
                _ => {
                    assert!(d.enabled);
                    assert_eq!(d.entries[0].command, 2);
                }
            }
        }
        assert!(!hook_message_rows(&mut tree, &tables, "GUI.SelectedChar.EquipItem 3"));
    }

    /// #215: the movie's item pick writes the row's `command_item`; RefreshTacticsData runs the engine's item refresh on
    /// the world at the next sync and the rows come back; "Off" keeps the rows' per-follower objects.
    #[test]
    fn an_item_pick_is_the_rows_item_and_the_refresh_reaches_the_world() {
        let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "a",
            "a",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let c = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::set_follower_state(&mut world, c, 2);
        let mut rows = data();
        rows.entries[0].command = TACTIC_USE_ITEM;
        rows.entries[0].item_tag = "gen_im_potion".into();
        rows.entries[0].item_resref = "gen_im_hlth_pot".into();
        rows.entries[1].command = 4;
        rows.entries[1].item_tag = "stale".into();
        rows.entries[1].target_object = Some(c);
        assert!(paragon_core::game::combat::tactics::restore_tactics(
            &mut world,
            c,
            rows.clone()
        ));
        let mut tree = Tree {
            members: vec![Member {
                id: c,
                tactics: Some(rows),
                ..Member::default()
            }],
            selected: 0,
            ..Tree::default()
        };
        // PickAction: CommandItem the item's id (one not in the world: it was used up), then RefreshList's message.
        let t = tree.members[0].tactics.as_mut().unwrap();
        assert!(set(t, &["TacticsList", "0", "CommandItem"], "9999"));
        assert_eq!(t.entries[0].command_item, 9999);
        assert_eq!(get(c, t, &["TacticsList", "0", "CommandItem"]).as_deref(), Some("9999"));
        assert!(set(t, &["TacticsList", "1", "CommandItem"], ""));
        assert_eq!(t.entries[1].command_item, OBJECT_INVALID);
        let before = get(c, t, &["TacticsList"]);
        let tables = Tables::default();
        assert!(hook_message(
            &mut tree,
            &tables,
            None,
            "GUI.SelectedChar.Tactics.RefreshTacticsData 1"
        ));
        apply_pending(&mut tree, &mut world, None);
        let t = tree.members[0].tactics.as_ref().unwrap();
        // The item gone: no id, its tag and resref kept; a row of another command loses its strings.
        assert_eq!(
            (t.entries[0].command_item, t.entries[0].item_tag.as_str()),
            (OBJECT_INVALID, "gen_im_potion")
        );
        assert_eq!(get(c, t, &["TacticsList", "0", "CommandItem"]).as_deref(), Some("-1"));
        assert!(t.entries[1].item_tag.is_empty());
        assert_ne!(
            get(c, t, &["TacticsList"]),
            before,
            "the token changes, so the movie reads the rows again"
        );
        assert_eq!(
            paragon_core::game::combat::tactics::tactics_of(&world, c).as_ref(),
            Some(t)
        );
        // Off: each row reset, its objects kept.
        assert!(hook_message(
            &mut tree,
            &tables,
            None,
            "GUI.SelectedChar.Tactics.LoadPreset 0 0"
        ));
        let t = tree.members[0].tactics.as_ref().unwrap();
        assert_eq!(t.entries[1].target_object, Some(c));
        assert!(
            t.entries
                .iter()
                // Off resets each row (0x007ABEC0, the call at 0x007AE71F) and then writes its Enabled 0 (0x007AE750).
                .all(|e| !e.enabled && e.command == 0 && e.command_item == OBJECT_INVALID)
        );
    }

    /// The tests that send RefreshTacticsData share the one queue (`REFRESH`) that `apply_pending` empties: one at a time.
    static QUEUE: Mutex<()> = Mutex::new(());

    /// A world with two pool creatures, each with a row of another command that still holds an item's strings and id.
    fn two_members() -> (paragon_core::world::World, Tree, u32, u32) {
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "a",
            "a",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let mut ids = [0; 2];
        for id in &mut ids {
            *id = world.add(
                paragon_core::world::state::object::ObjectType::Creature,
                "c",
                "c",
                area,
                paragon_core::math::Vec3::ZERO,
            );
            paragon_core::game::party::membership::set_follower_state(&mut world, *id, 2);
            let mut rows = data();
            rows.entries[0].command = 4;
            rows.entries[0].command_item = 55;
            rows.entries[0].item_tag = "stale".into();
            rows.entries[0].item_resref = "stale".into();
            assert!(paragon_core::game::combat::tactics::restore_tactics(
                &mut world, *id, rows
            ));
        }
        let tree = Tree {
            members: ids
                .iter()
                .map(|&id| Member {
                    id,
                    tactics: paragon_core::game::combat::tactics::tactics_of(&world, id),
                    ..Member::default()
                })
                .collect(),
            selected: 1,
            ..Tree::default()
        };
        (world, tree, ids[0], ids[1])
    }

    /// 0x007AD170 calls RefreshAllItems (0x007AD070) on the screen's creature: the selected member's rows are refreshed
    /// (a row of another command loses its item and strings), the other member's are not touched.
    #[test]
    fn refresh_tactics_data_refreshes_the_selected_members_rows() {
        let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        let (mut world, mut tree, other, selected) = two_members();
        let tables = Tables::default();
        assert!(hook_message(
            &mut tree,
            &tables,
            None,
            "GUI.SelectedChar.Tactics.RefreshTacticsData 0"
        ));
        apply_pending(&mut tree, &mut world, None);
        let refreshed = paragon_core::game::combat::tactics::tactics_of(&world, selected).unwrap();
        let e = &refreshed.entries[0];
        assert_eq!(
            (e.command_item, e.item_tag.as_str(), e.item_resref.as_str()),
            (OBJECT_INVALID, "", "")
        );
        assert_eq!(tree.members[1].tactics.as_ref(), Some(&refreshed));
        let untouched = paragon_core::game::combat::tactics::tactics_of(&world, other).unwrap();
        let e = &untouched.entries[0];
        assert_eq!(
            (e.command_item, e.item_tag.as_str(), e.item_resref.as_str()),
            (55, "stale", "stale")
        );
    }

    /// The message's flag (+4) reaches RefreshAllItems as `flag != 0` (CMP [EAX+4],0; SETNZ at 0x007AD174): any non-zero
    /// value is true, zero is false.
    #[test]
    fn refresh_tactics_data_passes_its_flag_as_non_zero() {
        let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        let (_, mut tree, _, selected) = two_members();
        let tables = Tables::default();
        REFRESH.lock().unwrap().clear();
        for (arg, flag) in [("0", false), ("1", true), ("5", true), ("-1", true)] {
            assert!(hook_message(
                &mut tree,
                &tables,
                None,
                &format!("GUI.SelectedChar.Tactics.RefreshTacticsData {arg}")
            ));
            assert_eq!(
                std::mem::take(&mut *REFRESH.lock().unwrap()),
                vec![(selected, flag)],
                "flag {arg}"
            );
        }
    }

    /// 0x007AD170 returns 1 (MOV AL,1 at 0x007AD181) whatever RefreshAllItems gives: the message is handled even for a
    /// creature with no tactics (one not in the pool, whose refresh answers false).
    #[test]
    fn refresh_tactics_data_is_handled_whatever_the_refresh_gives() {
        let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        let mut world = paragon_core::world::World::default();
        let mut tree = Tree {
            members: vec![Member {
                id: 4242,
                tactics: None,
                ..Member::default()
            }],
            selected: 0,
            ..Tree::default()
        };
        let tables = Tables::default();
        assert!(!paragon_core::game::combat::tactics::refresh_tactic_items(
            &mut world, 4242
        ));
        for arg in ["0", "1"] {
            assert!(hook_message(
                &mut tree,
                &tables,
                None,
                &format!("GUI.SelectedChar.Tactics.RefreshTacticsData {arg}")
            ));
            apply_pending(&mut tree, &mut world, None);
            assert!(tree.members[0].tactics.is_none());
        }
    }

    /// 0x007AD100 calls the Dirty attribute's change notification (virtual +0x24 on +0xE4, 0x007AD118): the creature's
    /// own Dirty is 1 after, so the world's tactics read Dirty set at the next sync; the other member's stay clear.
    #[test]
    fn dirty_preset_0x007ad100_reaches_the_creatures_attribute() {
        let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        let (mut world, mut tree, other, selected) = two_members();
        assert!(
            !paragon_core::game::combat::tactics::tactics_of(&world, selected)
                .unwrap()
                .dirty
        );
        let tables = Tables::default();
        assert!(hook_message_rows(
            &mut tree,
            &tables,
            "GUI.SelectedChar.Tactics.DirtyPreset"
        ));
        assert_eq!(tree.tactics_written, Some(selected));
        apply_pending(&mut tree, &mut world, None);
        assert!(
            paragon_core::game::combat::tactics::tactics_of(&world, selected)
                .unwrap()
                .dirty
        );
        assert!(
            !paragon_core::game::combat::tactics::tactics_of(&world, other)
                .unwrap()
                .dirty
        );
    }

    /// 0x007AD100 answers handled (MOV AL, 1 at 0x007AD11A), also when the selected member has no tactics.
    #[test]
    fn dirty_preset_0x007ad100_is_handled() {
        let tables = Tables::default();
        for tactics in [Some(data()), None] {
            let mut tree = Tree {
                members: vec![Member {
                    id: 7,
                    tactics,
                    ..Member::default()
                }],
                selected: 0,
                ..Tree::default()
            };
            assert!(hook_message_rows(
                &mut tree,
                &tables,
                "GUI.SelectedChar.Tactics.DirtyPreset"
            ));
        }
    }

    /// 0x007B0170 answers handled (MOV AL, 1 at 0x007B0379) on every path: a row in range or past the end.
    #[test]
    fn validate_action_0x007b0170_is_handled() {
        let tables = Tables::default();
        for m in [
            "GUI.SelectedChar.Tactics.ValidateAction 0",
            "GUI.SelectedChar.Tactics.ValidateAction 9",
        ] {
            let mut tree = Tree {
                members: vec![Member {
                    id: 7,
                    tactics: Some(data()),
                    ..Member::default()
                }],
                selected: 0,
                ..Tree::default()
            };
            assert!(hook_message(&mut tree, &tables, None, m), "{m}");
        }
    }

    /// `hook_message` for the messages that read no table (ValidateAction's does, and is not tested here).
    fn hook_message_rows(tree: &mut Tree, tables: &Tables, message: &str) -> bool {
        hook_message(tree, tables, None, message)
    }

    /// Fixture: the property `SetBehaviour` writes, PROPERTY_SIMPLE_AI_BEHAVIOR (`PUSH 0x12` at 0x007AD147).
    const BEHAVIOUR: i32 = 18;
    /// Fixture: script.ldf's PROPERTY_VALUE_TOTAL, BASE and MODIFIER.
    const TOTAL: i32 = 1;
    const BASE: i32 = 2;
    const MODIFIER: i32 = 4;

    /// A world with two creatures, each alive (health 50) with a strength base of 15.
    fn world_of_two() -> (crate::scripting::ScriptWorld, u32, u32) {
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "a",
            "a",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let mut made = Vec::new();
        for tag in ["c", "d"] {
            let c = world.add(
                paragon_core::world::state::object::ObjectType::Creature,
                tag,
                tag,
                area,
                paragon_core::math::Vec3::ZERO,
            );
            let o = world.get_mut(c).unwrap();
            o.properties.insert((paragon_core::game::combat::HEALTH, BASE), 50.0);
            o.properties.insert((paragon_core::game::combat::HEALTH, 3), 50.0);
            o.properties.insert((1, BASE), 15.0);
            made.push(c);
        }
        (crate::scripting::ScriptWorld(world), made[0], made[1])
    }

    /// The screen's message sent with the tree's members `members`, `selected` picked; None without the game installed.
    fn send(world: &mut crate::scripting::ScriptWorld, members: &[u32], selected: usize, text: &str) -> Option<bool> {
        let install = crate::test_support::install()?;
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.0.lock().unwrap();
            t.members = members
                .iter()
                .map(|&id| Member {
                    id,
                    ..Member::default()
                })
                .collect();
            t.selected = selected;
        }
        let talks = crate::conversation::dialogue::talks::Talks::default();
        let mut cache = crate::scripting::ScriptCache::default();
        Some(message(text, &tree, world, &install, &mut cache, &talks))
    }

    /// 0x007AD120: the creature's property 18 base set to the message's int, made a float exactly (FILD 0x007AD137,
    /// SetBase 0x0071B230 at 0x007AD14B).
    #[test]
    fn set_behaviour_0x007ad120_sets_property_18s_base_to_the_int() {
        let (mut world, c, _) = world_of_two();
        let Some(handled) = send(&mut world, &[c], 0, "GUI.SelectedChar.Tactics.SetBehaviour 2") else {
            return;
        };
        assert!(handled);
        assert_eq!(
            paragon_core::world::properties::property(&world.0, c, BEHAVIOUR, BASE),
            2.0
        );
        let Some(_) = send(&mut world, &[c], 0, "GUI.SelectedChar.Tactics.SetBehaviour 1") else {
            return;
        };
        assert_eq!(
            paragon_core::world::properties::property(&world.0, c, BEHAVIOUR, BASE),
            1.0
        );
    }

    /// 0x007AD120: what the screen reads back (Attributes.18.Total, the mirror RefreshCreatureAttributes 0x0071E300 fills at
    /// 0x007AD160) is the value sent.
    #[test]
    fn set_behaviour_0x007ad120_is_property_18s_total_after() {
        let (mut world, c, _) = world_of_two();
        let Some(_) = send(&mut world, &[c], 0, "GUI.SelectedChar.Tactics.SetBehaviour 2") else {
            return;
        };
        assert_eq!(
            paragon_core::world::properties::property_total(&world.0, c, BEHAVIOUR),
            2.0
        );
        assert_eq!(
            paragon_core::world::properties::property(&world.0, c, BEHAVIOUR, TOTAL),
            2.0
        );
    }

    /// 0x007AD120: one SetBase of property 0x12 on the tactics' own creature (+0x58): its modifier, its other properties
    /// (health, strength) and the other member's are as they were.
    #[test]
    fn set_behaviour_0x007ad120_writes_only_property_18s_base_of_the_selected_creature() {
        let (mut world, c, d) = world_of_two();
        world
            .0
            .get_mut(c)
            .unwrap()
            .properties
            .insert((BEHAVIOUR, MODIFIER), 0.0);
        let before_c = world.0.get(c).unwrap().properties.clone();
        let before_d = world.0.get(d).unwrap().properties.clone();
        let Some(_) = send(&mut world, &[d, c], 1, "GUI.SelectedChar.Tactics.SetBehaviour 2") else {
            return;
        };
        let mut expected = before_c;
        expected.insert((BEHAVIOUR, BASE), 2.0);
        assert_eq!(world.0.get(c).unwrap().properties, expected);
        assert_eq!(world.0.get(d).unwrap().properties, before_d);
        assert_eq!(
            paragon_core::world::properties::property(&world.0, c, BEHAVIOUR, MODIFIER),
            0.0
        );
        assert_eq!(world.0.health_of(c), 50);
        assert_eq!(paragon_core::world::properties::property(&world.0, c, 1, BASE), 15.0);
    }

    /// 0x007AD120: no creature for the id (JZ 0x007AD166 at 0x007AD131): nothing is written.
    #[test]
    fn set_behaviour_0x007ad120_without_its_creature_writes_nothing() {
        let (mut world, c, d) = world_of_two();
        let gone = d + c + 100;
        assert!(world.0.get(gone).is_none());
        let before_c = world.0.get(c).unwrap().properties.clone();
        let before_d = world.0.get(d).unwrap().properties.clone();
        let Some(_) = send(&mut world, &[gone], 0, "GUI.SelectedChar.Tactics.SetBehaviour 2") else {
            return;
        };
        assert!(world.0.get(gone).is_none());
        assert_eq!(world.0.get(c).unwrap().properties, before_c);
        assert_eq!(world.0.get(d).unwrap().properties, before_d);
    }

    /// 0x007AD120 answers handled (MOV AL, 1 at 0x007AD166) whether its creature was found or not.
    #[test]
    fn set_behaviour_0x007ad120_is_handled_with_or_without_its_creature() {
        let (mut world, c, d) = world_of_two();
        let Some(found) = send(&mut world, &[c], 0, "GUI.SelectedChar.Tactics.SetBehaviour 2") else {
            return;
        };
        assert!(found);
        let Some(missing) = send(&mut world, &[d + c + 100], 0, "GUI.SelectedChar.Tactics.SetBehaviour 2") else {
            return;
        };
        assert!(missing);
    }
}
