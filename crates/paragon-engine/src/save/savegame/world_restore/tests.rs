use super::campaign::{restore_cheat, restore_decay};
use super::{RACES_TABLE, restore_events, restore_party_settings, world_from_save_running};
use crate::save::savegame::saved_objects::apply_creature;
use paragon_assets::save::{Save, SavedCreature};
use paragon_core::gui::Interface;
use paragon_core::world::World;
use paragon_core::world::state::{death_effect::Deaths, object::ObjectType, timer::WorldClock};

use crate::save::capture::game_record::events_of;
use crate::save::test_support::empty_save;
use paragon_assets::save::{DataArrays, SavedEvent, SavedScriptEvent};
use paragon_core::game::party::stored_items::StoredItem;

/// `CAppearance::LoadFromStruct` (0x0074A890): a save with the appearance type and no original type has the
/// original derived from the races table's Appearance column at the appearance's +0x54 (0x0074A8FC, 0x0074A910),
/// the creature's race as the save set it before (`CCCreature::SetRacialType` 0x006A7D50 stores it there), the type
/// itself where that is 0; a saved original of 0 is ignored (the `JZ` at 0x0074A965).
#[test]
fn the_original_appearance_is_derived_from_the_race_when_the_save_has_none() {
    /// Fixture: the race the save names.
    const RACE: i32 = 3;
    /// Fixture: a race whose row has no Appearance.
    const NO_APPEARANCE_RACE: i32 = 4;
    /// Fixture: the races table's appearance at row `RACE`.
    const RACE_APPEARANCE: i32 = 40;
    /// Fixture: the saved appearance type.
    const TYPE: i32 = 9;
    /// Fixture: a saved original type.
    const SAVED_ORIGINAL: i32 = 5;
    struct Races;
    impl paragon_core::world::game::Data for Races {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == RACES_TABLE && column == "Appearance" && row == RACE).then_some(RACE_APPEARANCE)
        }
    }
    let load = |race: i32, original: Option<i32>| {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "c",
            "c",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        let saved = SavedCreature {
            race,
            appearance: paragon_assets::save::SavedAppearance {
                kind: Some(TYPE),
                original,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut f = paragon_core::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Races);
        apply_creature(&mut f, id, &saved);
        world.creature(id).unwrap().original_appearance
    };
    assert_eq!(load(RACE, None), Some(RACE_APPEARANCE));
    assert_eq!(load(RACE, Some(0)), Some(RACE_APPEARANCE));
    assert_eq!(load(RACE, Some(SAVED_ORIGINAL)), Some(SAVED_ORIGINAL));
    assert_eq!(
        load(NO_APPEARANCE_RACE, None),
        Some(TYPE),
        "a race whose row gives 0 keeps the type"
    );
}

/// The day of the saves' world timer in the event tests, and its milliseconds.
const SAVED_DAY: i32 = 450_162;
const SAVED_MS: i32 = 2_000_000;

/// A queued event of `id` from 7 to 9, due at `time` of [`SAVED_DAY`], as a save holds it.
fn saved_event(id: i32, time: i32, script: Option<SavedScriptEvent>) -> SavedEvent {
    SavedEvent {
        kind: "ESCR".into(),
        day: SAVED_DAY,
        time,
        caller: 7,
        target: 9,
        id,
        script,
    }
}

/// A script event's record of `kind` from 7 to 9 running `script` with the lists `data`.
fn script_event(kind: i32, script: &str, data: DataArrays) -> SavedScriptEvent {
    SavedScriptEvent {
        kind,
        creator: 7,
        target: 9,
        script: script.into(),
        data,
    }
}

/// The events of `save` (its timer at [`SAVED_DAY`], [`SAVED_MS`]) restored into a world whose clock reads 50 s.
fn restored(events: Vec<SavedEvent>) -> World {
    let mut save = empty_save();
    save.world_timer = (SAVED_DAY, SAVED_MS);
    save.events = events;
    let mut world = World::default();
    world.ecs_mut().resource_mut::<WorldClock>().now = 50.0;
    world.set_clocks(SAVED_DAY, SAVED_MS, 0.0);
    restore_events(&mut world, &save);
    world
}

/// The saved queue comes due from the loading world's clock, as far on as it was from the save's
/// world timer; a script event keeps its data and script, a bare engine event is left out.
#[test]
fn a_saved_event_comes_due_as_far_from_the_load_as_from_the_save() {
    let floats = DataArrays {
        floats: vec![1.013],
        ..Default::default()
    };
    // (An ESCR entry always has its script: `CAIEvent::GetSaveStructType` 0x0079BDF0 answers ESCR for type 10 only,
    // and a plain event of any other id is now kept, not dropped.)
    let mut world = restored(vec![saved_event(
        10,
        2_002_500,
        Some(script_event(81, "gen00pt_test", floats)),
    )]);
    assert_eq!(world.queue_len(), 1);
    world.ecs_mut().resource_mut::<WorldClock>().now = 52.4;
    assert!(world.next_due().is_none());
    world.ecs_mut().resource_mut::<WorldClock>().now = 52.6;
    let due = world.next_due().expect("due 2.5 s after the load");
    assert_eq!((due.event.kind, due.event.creator, due.event.target), (81, 7, 9));
    assert_eq!(due.event.data.floats(), vec![1.013]);
    assert_eq!(due.script.as_deref(), Some("gen00pt_test"));
}

/// An engine event 24 is loaded into the world's one queue (`AIMaster::Load` 0x0064AAD0) and written back with its
/// id and data in queue order (`CAIEvent::WriteToSave` 0x0079BF10), beside the script events and as one list.
#[test]
fn an_engine_event_24_is_written_back_in_queue_order_with_its_data() {
    let payload = |kind, floats: Vec<f32>, objects: Vec<u32>| {
        let data = DataArrays {
            floats,
            objects,
            ..Default::default()
        };
        Some(script_event(kind, "", data))
    };
    let world = restored(vec![
        saved_event(10, 2_001_000, payload(81, vec![1.5], Vec::new())),
        saved_event(24, 2_002_000, payload(1001, vec![1.0, 2.0, 3.0], vec![42])),
    ]);
    assert_eq!(world.queue_len(), 2, "one queue holds both");
    let written = events_of(&world);
    assert_eq!(written.len(), 2);
    assert_eq!((written[0].id, written[0].kind.as_str()), (10, "ESCR"));
    let (e, s) = (&written[1], written[1].script.as_ref().expect("its data"));
    assert_eq!((e.id, e.kind.as_str(), e.target), (24, "EBAS", 9));
    assert_eq!((e.day, e.time), (SAVED_DAY, 2_002_000));
    assert_eq!((s.kind, s.creator, s.target), (1001, 7, 9));
    assert_eq!(
        (s.data.floats.as_slice(), s.data.objects.as_slice()),
        (&[1.0, 2.0, 3.0][..], &[42][..])
    );
}

/// When a save's queued script event is loaded and the game saved, the save shall immediately hold the event's
/// lists as they were read, each in its order. [CScriptEvent::ReadFromSave 0x0069CDC0; CScriptEvent::WriteToSave
/// 0x0069BF70 writing its base with CDataArrays::WriteToSave 0x00A5AA60; CDataArrays has no quaternion setter, so
/// that list is empty]
#[test]
fn a_saved_events_lists_are_written_back_as_read() {
    let lists = DataArrays {
        ints: vec![3, -1],
        floats: vec![1.5],
        bools: vec![1, 0, 1],
        objects: vec![42, 43],
        strings: vec!["s".into()],
        vectors: vec![[1.0, 2.0, 3.0], [0.0, 1.0, 0.0]],
        quaternions: Vec::new(),
    };
    let world = restored(vec![saved_event(
        10,
        2_001_000,
        Some(script_event(29, "", lists.clone())),
    )]);
    let written = events_of(&world);
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].script.as_ref().expect("its data").data, lists);
}

/// A cheat used stays used (SetCheatUsedFlag 0x00643570, VERS 16007): the flag a save carries comes back on a load
/// and goes into the next save, and a save written before the field existed (no key in its JSON) had none.
#[test]
fn the_cheat_flag_survives_a_save_and_a_load() {
    let mut save = empty_save();
    let mut world = World::default();
    restore_cheat(&mut world.ecs_mut().resource_mut::<Interface>(), &save);
    assert!(!world.interface().cheat_used);
    world.interface_mut().cheat_used = true;
    save.cheat_used = world.interface().cheat_used;
    let json = serde_json::to_string(&save).unwrap();
    let read: Save = serde_json::from_str(&json).unwrap();
    let mut again = World::default();
    restore_cheat(&mut again.ecs_mut().resource_mut::<Interface>(), &read);
    assert!(again.interface().cheat_used);
    // A save of Paragon's before the field: the key is absent.
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value.as_object_mut().unwrap().remove("cheat_used");
    let old: Save = serde_json::from_value(value).unwrap();
    assert!(!old.cheat_used);
}

/// The corpse decay's total time is the save's (command 702's value, 16499), the default where the save has none.
#[test]
fn the_saved_decay_total_is_restored() {
    let mut save = empty_save();
    let mut world = World::default();
    restore_decay(world.ecs_mut().resource_mut::<Deaths>(), &save);
    assert_eq!(world.deaths().decay.total_ms, 60_000.0);
    save.campaign.creature_time_before_decay = Some(90_000);
    restore_decay(world.ecs_mut().resource_mut::<Deaths>(), &save);
    assert_eq!(world.deaths().decay.total_ms, 90_000.0);
}

/// The game load's steps in order (`GameModeLoading::UpdateGameLoad` 0x006C76F0): the hero is read at step 0xB, its
/// equipment's EQUIP delivered at once to its script there (`OnItemEquipped` 0x006C16E0), and the party's plots
/// only at step 0x10 (`CCParty::Load` 0x00637D50, the plot manager's load at 0x006C817E). A hero whose script reads
/// a plot flag at its EQUIP finds it unset, though the save sets it and the loaded game has it set.
#[test]
fn the_heros_equip_runs_before_the_partys_plots_are_read() {
    use paragon_core::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_PARTY_PLOT_FLAG, SET_LOCAL_INT,
    };
    use paragon_core::scripting::machine::{Op, Pair, Script};
    use paragon_core::scripting::value::Value;
    /// Fixture: the hero's event script, which the test gives it.
    const SCRIPT: &str = "test_reads_a_plot_at_equip";
    /// Fixture: a plot only the save names (the plot manager enters it as save-only, its flags as saved).
    const PLOT: &str = "00000000-0000-0000-0000-00000000f1a9";
    /// Fixture: the plot's flag the save sets, the first of its first word.
    const FLAG: i32 = 0;
    /// script.ldf's EVENT_TYPE_EQUIP.
    const EVENT_TYPE_EQUIP: i32 = 11;
    /// The hero's local the script writes, one its template declares (default_player's; SetLocalInt writes only a
    /// declared variable): the flag as the script read it, plus one, so 0 means the script never ran.
    const SEEN: &str = "CREATURE_COUNTER_1";
    /// Fixture: ids the save gives the hero, the party and the module, above what the campaign's world numbers.
    const HERO: u32 = 0x0100_0001;
    const PARTY: u32 = 0x0100_0002;
    const MODULE: u32 = 0x0100_0003;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| std::path::PathBuf::from(crate::GOG_INSTALL),
        std::path::PathBuf::from,
    );
    // On EQUIP: SetLocalInt(OBJECT_SELF, SEEN, GetPartyPlotFlag(OBJECT_SELF, PLOT, FLAG) + 1).
    let body = vec![
        Op::Const(Value::Int(FLAG)),
        Op::Const(Value::String(PLOT.into())),
        Op::SelfObject,
        Op::Action {
            command: GET_PARTY_PLOT_FLAG,
            args: 3,
        },
        Op::Const(Value::Int(1)),
        Op::Add(Pair::IntInt),
        Op::Const(Value::String(SEEN.into())),
        Op::SelfObject,
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ];
    let skipped: u32 = body.iter().map(Op::encoded_size).sum();
    let mut ops = vec![
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
        Op::Const(Value::Int(EVENT_TYPE_EQUIP)),
        Op::Equal(Pair::IntInt),
        Op::Jz((Op::Jz(0).encoded_size() + skipped) as i32),
    ];
    ops.extend(body);
    ops.push(Op::Retn);
    let cache = crate::scripting::ScriptCache::holding(Script::assemble(SCRIPT, ops));
    // The smallest save that shows the order: a hero wearing a chest piece (inventory slot 4), its script the
    // test's, and a party whose plot manager holds the plot with the flag set.
    let chest = paragon_assets::save::SavedItem {
        template: "chest".into(),
        position: [4.0, 0.0, 0.0],
        stack: 1,
        ..Default::default()
    };
    let hero = SavedCreature {
        id: HERO,
        event_script: SCRIPT.into(),
        equipment: vec![chest],
        ..Default::default()
    };
    let party = paragon_assets::save::SavedParty {
        id: PARTY,
        plots: vec![paragon_assets::save::SavedPlot {
            guid: PLOT.into(),
            words: [1 << FLAG, 0, 0, 0],
        }],
        ..Default::default()
    };
    let campaign = paragon_assets::save::SavedCampaign {
        id: MODULE,
        ..Default::default()
    };
    let save = Save::from_parts(campaign, hero, party, Vec::new(), Vec::new(), 0, 0);
    let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
    let world = world_from_save_running(
        &game,
        &install,
        &talks,
        &save,
        (0.0, None),
        &cache,
        &crate::save::profile::profile_file(),
    );
    assert_eq!(
        world.script_state(HERO).and_then(|h| h.locals.ints.get(SEEN)).copied(),
        Some(1),
        "the hero's EQUIP ran with the plot not yet read"
    );
    assert!(
        world
            .plots()
            .manager
            .write_to_save()
            .contains(&(PLOT.to_owned(), [1 << FLAG, 0, 0, 0])),
        "the load reads the plot after"
    );
}

/// When a saved game is loaded, the hero and each member of the party's pool shall have their melee rings, so a foe
/// can claim a place about them (#589: a hero loaded from a save had none, and every melee attack on it failed with
/// no space in the ring). [`CCCreature::Load` 0x006ABDC0 calls `OnCreated` 0x006C2010 through slot 0x1D8 at
/// 0x006AC060, from `LoadCreatureFromTemplate` at 0x0069D834 for the hero and from `CCParty::Load` at 0x00637E8E
/// for the pool; `OnModelLoaded` 0x006C04C0 builds the rings at 0x006C058E]
#[test]
fn a_loaded_hero_and_its_party_have_melee_rings() {
    /// Fixture: ids the save gives the hero, a pool member, the party and the module, above what the campaign's
    /// world numbers.
    const HERO: u32 = 0x0100_0001;
    const MEMBER: u32 = 0x0100_0002;
    const PARTY: u32 = 0x0100_0003;
    const MODULE: u32 = 0x0100_0004;
    /// Fixture: a companion's template the install has.
    const MEMBER_TEMPLATE: &str = "gen00fl_alistair";
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| std::path::PathBuf::from(crate::GOG_INSTALL),
        std::path::PathBuf::from,
    );
    let hero = SavedCreature {
        id: HERO,
        ..Default::default()
    };
    let member = SavedCreature {
        id: MEMBER,
        template: MEMBER_TEMPLATE.into(),
        tag: MEMBER_TEMPLATE.into(),
        ..Default::default()
    };
    let party = paragon_assets::save::SavedParty {
        id: PARTY,
        pool: vec![member],
        ..Default::default()
    };
    let campaign = paragon_assets::save::SavedCampaign {
        id: MODULE,
        ..Default::default()
    };
    let save = Save::from_parts(campaign, hero, party, Vec::new(), Vec::new(), 0, 0);
    let talks = crate::conversation::dialogue::talks::Talks::new(install.clone());
    let cache = crate::scripting::ScriptCache::default();
    let world = world_from_save_running(
        &game,
        &install,
        &talks,
        &save,
        (0.0, None),
        &cache,
        &crate::save::profile::profile_file(),
    );
    for (who, id) in [("the hero", HERO), ("the pool's member", MEMBER)] {
        assert!(
            paragon_core::game::combat::melee_ring::ring_centre(&world, id, 0).is_some(),
            "{who} has its melee rings"
        );
    }
}

/// `CCParty::Load` (0x00637D50) applies AutoLevelDefault, QuickbarLocked, HoldPositions and RunInDriveMode only
/// where the save has the field: an absent one leaves the party's value, a present one (even false) sets it.
#[test]
fn party_load_applies_a_flag_only_where_the_save_has_it() {
    let mut world = World::default();
    world.party_state_mut().hold = true;
    world.party_state_mut().run = true;
    world.party_state_mut().quickbar_locked = true;
    let saved = paragon_assets::save::SavedParty {
        hold_positions: Some(false),
        run_in_drive_mode: None,
        quickbar_locked: None,
        auto_level_default: Some(true),
        ..Default::default()
    };
    restore_party_settings(&mut world, &saved);
    assert!(!world.party_state().hold, "present and false sets it");
    assert!(world.party_state().run, "absent leaves the party's value");
    assert!(world.party_state().quickbar_locked, "absent leaves the party's value");
    assert!(world.party_state().auto_level_default, "present and true sets it");
}

/// 0x006380CD-0x006380FD: RunInDriveMode present sets the party's run flag either way; the other three flags
/// present and false clear what the party had.
#[test]
fn ccparty_load_0x00637d50_a_present_run_flag_sets_the_party_either_way() {
    let mut world = World::default();
    world.party_state_mut().run = true;
    world.party_state_mut().hold = true;
    world.party_state_mut().quickbar_locked = true;
    world.party_state_mut().auto_level_default = true;
    let saved = paragon_assets::save::SavedParty {
        run_in_drive_mode: Some(false),
        hold_positions: Some(false),
        quickbar_locked: Some(false),
        auto_level_default: Some(false),
        ..Default::default()
    };
    restore_party_settings(&mut world, &saved);
    assert!(!world.party_state().run);
    assert!(!world.party_state().hold);
    assert!(!world.party_state().quickbar_locked);
    assert!(!world.party_state().auto_level_default);
    let saved = paragon_assets::save::SavedParty {
        run_in_drive_mode: Some(true),
        ..Default::default()
    };
    restore_party_settings(&mut world, &saved);
    assert!(world.party_state().run);
}

/// 0x00638159-0x00638182: the picker's status is set from the save with no presence test, whatever the party had.
#[test]
fn ccparty_load_0x00637d50_the_pickers_status_is_always_taken() {
    let mut world = World::default();
    for status in [0, 1, 2] {
        world.interface_mut().party_picker = 5;
        let saved = paragon_assets::save::SavedParty {
            picker_gui_status: status,
            ..Default::default()
        };
        restore_party_settings(&mut world, &saved);
        assert_eq!(world.interface().party_picker, status);
    }
}

/// 0x006383F6-0x0063847E: each stored-item record goes into the map under its item (`operator[]`), a record of an
/// item already there replacing its owner, slot and weapon set; the others stay.
#[test]
fn ccparty_load_0x00637d50_a_stored_item_record_is_put_or_replaced() {
    let mut world = World::default();
    let old = StoredItem {
        owner: 1,
        slot: 2,
        weapon_set: 0,
    };
    world.party_state_mut().stored_items.insert(10, old);
    world.party_state_mut().stored_items.insert(11, old);
    let record = |item, owner, slot, weapon_set| paragon_assets::save::SavedStoredItem {
        item,
        owner,
        slot,
        weapon_set,
    };
    let saved = paragon_assets::save::SavedParty {
        stored_items: vec![record(10, 7, 3, 1), record(12, 8, 4, 0)],
        ..Default::default()
    };
    restore_party_settings(&mut world, &saved);
    let at = |item| world.party_state().stored_items.get(&item).copied();
    assert_eq!(
        at(10),
        Some(StoredItem {
            owner: 7,
            slot: 3,
            weapon_set: 1
        })
    );
    assert_eq!(at(11), Some(old));
    assert_eq!(
        at(12),
        Some(StoredItem {
            owner: 8,
            slot: 4,
            weapon_set: 0
        })
    );
}

/// 0x006384D0-0x0063851C: each id of the newly-acquired list that `GetItemById` finds is marked NewlyAcquired; an
/// id with no item, or one of an object that is no item, is passed over, and an item not listed keeps its mark off.
#[test]
fn ccparty_load_0x00637d50_marks_the_listed_items_newly_acquired() {
    use paragon_core::game::items::{ItemData, ItemTemplate};
    use paragon_core::math::Vec3;
    let mut world = World::default();
    let module = world.module();
    let item = |w: &mut World| {
        let i = w.add(ObjectType::Item, "i", "i", module, Vec3::ZERO);
        w.insert_part(i, ItemData::of(&ItemTemplate::default()));
        i
    };
    let (listed, unlisted) = (item(&mut world), item(&mut world));
    let creature = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    let saved = paragon_assets::save::SavedParty {
        new_items: vec![listed, creature, 0x7fff_0000],
        ..Default::default()
    };
    restore_party_settings(&mut world, &saved);
    let marked = |w: &World, i: u32| w.item(i).unwrap().newly_acquired;
    assert!(marked(&world, listed));
    assert!(!marked(&world, unlisted));
    assert!(world.item(creature).is_none());
}
