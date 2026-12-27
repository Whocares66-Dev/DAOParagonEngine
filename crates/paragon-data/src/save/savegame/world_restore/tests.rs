use super::campaign::{restore_cheat, restore_decay};
use super::{restore_events, restore_party_settings};
use crate::save::savegame::saved_objects::apply_creature;
use paragon_core::world::World;
use paragon_core::world::state::{death_effect::Deaths, object::ObjectType, timer::WorldClock};
use paragon_formats::save::{DataArrays, SavedCreature, SavedEvent, SavedParty, SavedScriptEvent, SavedStoredItem};

use crate::save::capture::game_record::events_of;
use crate::save::test_support::{captured, empty_save, party_area, through_das};
use paragon_core::game::party::stored_items::StoredItem;

#[test]
fn only_a_saved_game_resumes_the_heros_cast_and_heartbeat_and_skips_spawn() {
    use super::CreatureLoad::{HeroImport, SavedGame};
    use paragon_core::game::commands::{USE_ABILITY, WAIT};
    use paragon_core::scripting::event_types::spawn;
    use paragon_formats::save::{SavedCommand, SavedSubaction};

    let effect = crate::save::test_support::saved_effect();
    let saved = SavedCreature {
        heartbeat_interval: Some(4.5),
        effects: vec![effect.clone()],
        current_command: Some(SavedCommand {
            kind: USE_ABILITY as u8,
            ..Default::default()
        }),
        current_subactions: Some(vec![SavedSubaction {
            kind: 8,
            delay_ms: 15,
            ..Default::default()
        }]), // Cast
        commands: vec![SavedCommand {
            kind: WAIT as u8,
            ..Default::default()
        }],
        ..Default::default()
    };
    for load in [SavedGame, HeroImport] {
        let mut world = World::default();
        if load == SavedGame {
            world.save_marks_mut().mark_loaded_from_save();
        }
        let hero = world.hero();
        world.creature_mut(hero).unwrap().heartbeat = Some(2.0);
        super::restore_hero(
            &mut paragon_core::scripting::delivery::functions(&mut world),
            hero,
            &saved,
            load,
        );
        let effects = crate::saved_effects::saved_effects(world.effects(hero).unwrap());
        assert!(
            effects
                .iter()
                .any(|e| e.id == effect.id && e.elapsed_ms == effect.elapsed_ms)
        );
        let (queue, current, steps) = crate::save::savecommand::commands_of(&world, hero, &|_, _| None);
        let heartbeat = world.creature(hero).unwrap().heartbeat;
        if load == SavedGame {
            assert_eq!(heartbeat, Some(4.5));
            assert_eq!(current.unwrap().kind, USE_ABILITY as u8);
            assert_eq!(steps.unwrap()[0].delay_ms, 15);
            assert_eq!(queue[0].kind, WAIT as u8);
        } else {
            assert_eq!(heartbeat, Some(2.0));
            assert!(current.is_none() && steps.is_none() && queue.is_empty());
        }
        world.add_to_area(hero);
        world.add_to_area(hero);
        let spawns = world
            .pending_events()
            .into_iter()
            .filter(|(to, q)| *to == hero && q.event.kind == spawn::KIND)
            .count();
        assert_eq!(spawns, usize::from(load == HeroImport));
    }
}

/// When a hero's record is read before its party's inventory, as an import and a load read them, an item slot of its
/// quick bars shall find its item, by its ability and tag, once the inventory is there; the bars are the new hero's,
/// not the record's id's. [`CreatureAbilities::LoadQuickbars` 0x0062C3D0 keeps the slot's tag and template only (the
/// entry's +0x4, +0x20), read in the creature's stats before its inventory (`CCCreature::LoadFromStruct` 0x006BE980);
/// the item is `CCCreature::FindAbilityItem` 0x006A6400's when used]
#[test]
fn an_imported_heros_item_slot_finds_its_item_by_tag_after_the_inventory() {
    let (mut world, _) = crate::save::test_support::party_area();
    let hero = world.hero();
    let party = world.party();
    let saved = SavedCreature {
        id: Some(hero + 100),
        has_quickbar: true,
        current_quickbar: Some(1),
        quickslots: vec![paragon_formats::save::Quickslot {
            bar: 1,
            number: Some(4),
            ability: 13001,
            item_tag: "potion".into(),
            template: "gen_im_potion".into(),
        }],
        ..Default::default()
    };
    let pack = SavedParty {
        backpack: Some(vec![paragon_formats::save::SavedItem {
            template: Some("gen_im_potion".into()),
            tag: Some("potion".into()),
            ability: Some(13001),
            stack: Some(1),
            ..Default::default()
        }]),
        ..Default::default()
    };
    let mut f = paragon_core::scripting::delivery::functions(&mut world);
    f.game.tables = &crate::save::test_support::AnyItem;
    super::restore_hero(&mut f, hero, &saved, super::CreatureLoad::HeroImport);
    super::restore_inventory(&mut f, party, &pack);
    let potion = world.backpack(party)[0];
    let bars = &world.interface().quickbars;
    assert_eq!(bars[&hero].current, 1);
    assert_eq!(bars[&hero].slots[&(1, 4)].item(&world, hero), potion);
    assert!(!bars.contains_key(&saved.id.unwrap()));
}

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
            (table == 5 && column == "Appearance" && row == RACE).then_some(RACE_APPEARANCE)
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
            race: Some(race),
            appearance: paragon_formats::save::SavedAppearance {
                kind: Some(TYPE),
                original,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut f = paragon_core::scripting::delivery::functions(&mut world);
        f.game.tables = &Races;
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
        // CAIEvent::GetSaveStructType (0x0079BDF0) uses ESCR only for event 10.
        kind: if id == 10 { "ESCR" } else { "EBAS" }.into(),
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
        data: paragon_formats::save::events::ScriptEventData {
            arrays: data,
            ..Default::default()
        },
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
/// world timer. A script event keeps its data and script (AIMaster::Load, 0x0064AAD0).
#[test]
fn a_saved_event_comes_due_as_far_from_the_load_as_from_the_save() {
    let floats = DataArrays {
        floats: vec![1.013],
        ..Default::default()
    };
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
        (s.data.arrays.floats.as_slice(), s.data.arrays.objects.as_slice()),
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
    assert_eq!(written[0].script.as_ref().expect("its data").data.arrays, lists);
}

/// A cheat used stays used (SetCheatUsedFlag 0x00643570, VERS 16007): the flag a save carries comes back on a load
/// and goes into the next `.das` save, while a blank save without it restores false.
#[test]
fn the_cheat_flag_survives_a_save_and_a_load() {
    for used in [false, true] {
        let (mut world, _) = party_area();
        world.interface_mut().cheat_used = used;
        let read = through_das(&captured(&world));
        assert_eq!(read.version.cheat_used, used);
        let mut loaded = World::default();
        loaded.interface_mut().cheat_used = !used;
        restore_cheat(loaded.interface_mut(), &read);
        assert_eq!(loaded.interface().cheat_used, used);
    }
}

/// CCModule::ReadFromSave (0x005FF8B0) restores the saved delay in milliseconds (16499).
#[test]
fn the_saved_decay_total_is_restored() {
    let mut save = empty_save();
    let mut world = World::default();
    save.campaign.creature_time_before_decay = Some(90_000);
    restore_decay(&mut world.ecs_mut().resource_mut::<Deaths>(), &save);
    assert_eq!(world.deaths().decay.total_ms, 90_000.0);
}

/// The IsFieldUnset branch in CCModule::ReadFromSave (0x005FF8B0) explicitly assigns
/// 60,000 ms, even if command 702 changed the current value before the load.
#[test]
fn an_unset_decay_delay_resets_the_previous_value() {
    let mut world = World::default();
    world.deaths_mut().decay.total_ms = 90_000.0;
    restore_decay(&mut world.ecs_mut().resource_mut::<Deaths>(), &empty_save());
    assert_eq!(world.deaths().decay.total_ms, 60_000.0);
}

/// `CCParty::Load` (0x00637D50) applies AutoLevelDefault, QuickbarLocked, HoldPositions and RunInDriveMode only
/// where the save has the field: an absent one leaves the party's value, a present one (even false) sets it.
#[test]
fn party_load_applies_a_flag_only_where_the_save_has_it() {
    // Columns in each row are auto-level, quickbar lock, hold positions and run in drive mode.
    for (before, flags, expected) in [
        (
            [false, true, true, true],
            [Some(true), None, Some(false), None],
            [true, true, false, true],
        ),
        ([true; 4], [Some(false); 4], [false; 4]),
        ([false; 4], [None, None, None, Some(true)], [false, false, false, true]),
        (
            [true, false, false, true],
            [None, Some(true), Some(true), Some(false)],
            [true, true, true, false],
        ),
    ] {
        let mut world = World::default();
        let party = world.party_state_mut();
        [party.auto_level_default, party.quickbar_locked, party.hold, party.run] = before;
        let [auto_level_default, quickbar_locked, hold_positions, run_in_drive_mode] = flags;
        let saved = SavedParty {
            auto_level_default,
            quickbar_locked,
            hold_positions,
            run_in_drive_mode,
            ..Default::default()
        };
        restore_party_settings(&mut world, &saved);
        let party = world.party_state();
        assert_eq!(
            [party.auto_level_default, party.quickbar_locked, party.hold, party.run],
            expected,
            "{flags:?}"
        );
    }
}

/// 0x00638159-0x00638182: the picker's status is set from the save with no presence test, whatever the party had.
#[test]
fn ccparty_load_0x00637d50_the_pickers_status_is_always_taken() {
    let mut world = World::default();
    for status in [0, 1, 2] {
        world.interface_mut().party_picker = 5;
        let saved = SavedParty {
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
    let record = |item, owner, slot, weapon_set| SavedStoredItem {
        item,
        owner,
        slot,
        weapon_set,
    };
    let saved = SavedParty {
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
    let saved = SavedParty {
        new_items: vec![listed, creature, 0x7fff_0000],
        ..Default::default()
    };
    restore_party_settings(&mut world, &saved);
    let marked = |w: &World, i: u32| w.item(i).unwrap().newly_acquired;
    assert!(marked(&world, listed));
    assert!(!marked(&world, unlisted));
    assert!(world.item(creature).is_none());
}

/// `CCCreature::Load` (0x006ABDC0): the template's read (`ReadFields` 0x006C06F0, `CreateAnimBase` at 0x006C0738) comes
/// before the save's record (`LoadFromStruct`), so a creature saved in a shape has its animation base made for its
/// template's row, not for the saved shape's; a save naming no template it can read leaves the base as it was.
#[test]
fn a_loaded_creature_has_its_templates_animation_base() {
    /// Fixture: the template's appearance row (a humanoid).
    const TEMPLATE_ROW: i32 = 2;
    /// Fixture: the saved row (a Fade form's).
    const SHAPE_ROW: i32 = 12;
    struct Templates;
    impl paragon_core::world::game::Data for Templates {
        fn object_template(&self, resref: &str) -> Option<paragon_core::world::game::ObjectTemplate> {
            (resref == "hero.utc").then(|| paragon_core::world::game::ObjectTemplate {
                appearance: TEMPLATE_ROW,
                ..Default::default()
            })
        }
    }
    for template in ["hero", "hero.UTC"] {
        let (mut world, _) = party_area();
        let mut save = empty_save();
        let id = 9001;
        save.party = Some(SavedParty {
            pool: vec![SavedCreature {
                id: Some(id),
                template: Some(template.into()),
                appearance: paragon_formats::save::SavedAppearance {
                    kind: Some(SHAPE_ROW),
                    original: Some(TEMPLATE_ROW),
                    ..Default::default()
                },
                ..Default::default()
            }],
            ..Default::default()
        });
        let mut f = paragon_core::scripting::delivery::functions(&mut world);
        f.game.tables = &Templates;
        super::party::read_party(&mut f, &save);
        assert_eq!(world.get(id).unwrap().resref, template);
        assert_eq!(world.model_state(id).unwrap().appearance, SHAPE_ROW);
        assert_eq!(world.creature(id).unwrap().first_appearance, Some(TEMPLATE_ROW));
    }
    let (mut world, _) = party_area();
    let id = world.hero();
    let saved = SavedCreature {
        template: Some("unknown".into()),
        appearance: paragon_formats::save::SavedAppearance {
            kind: Some(SHAPE_ROW),
            ..Default::default()
        },
        ..Default::default()
    };
    apply_creature(
        &mut paragon_core::scripting::delivery::functions(&mut world),
        id,
        &saved,
    );
    assert_eq!(world.model_state(id).unwrap().appearance, SHAPE_ROW);
    assert_eq!(world.creature(id).unwrap().first_appearance, None, "no template read");
}

#[test]
fn audit_save_failed_pool_template_does_not_leave_a_follower() {
    // CCParty::Load 0x00637D50 deletes a creature when CCCreature::Load 0x006ABDC0
    // cannot load its saved template (LoadTemplate 0x006A27B0).
    let (mut world, _) = crate::save::test_support::party_area();
    let mut save = empty_save();
    save.party = Some(SavedParty {
        pool: vec![SavedCreature {
            id: Some(9001),
            template: Some("absent".into()),
            follower_state: Some(1),
            ..Default::default()
        }],
        ..Default::default()
    });
    // The tables answer no template: "absent" does not load.
    super::party::read_party(&mut paragon_core::scripting::delivery::functions(&mut world), &save);
    assert!(world.get(9001).is_none());
}

#[test]
fn a_saved_physics_override_is_applied_before_hero_creation_finishes() {
    use paragon_core::gui::PHYSICS_DISABLED;
    use paragon_core::world::game::{Data, ObjectTemplate};
    use paragon_formats::save::{Var, VarValue};

    struct Templates;
    impl Data for Templates {
        fn object_template(&self, _: &str) -> Option<ObjectTemplate> {
            let mut t = ObjectTemplate::default();
            t.locals.ints.declare(PHYSICS_DISABLED.into(), 1);
            Some(t)
        }
    }
    let install = paragon_assets::Index::build(&std::env::temp_dir().join("hero-physics"), None, None).unwrap();
    let mut save = crate::save::test_support::hero_save();
    let mut world = World::default();
    save.hero.as_mut().unwrap().vars.push(Var {
        name: PHYSICS_DISABLED.into(),
        value: VarValue::Int(0),
    });
    super::restore_world(
        &mut world,
        &install,
        &crate::talk_tables::Talks::default(),
        &save,
        (0.0, None),
        &Templates,
        |w, call| call(&mut paragon_core::scripting::delivery::functions(w)),
    );
    // OnCreated only lowers the interaction count. An early call would leave it at zero.
    assert_eq!(world.creature(world.hero()).unwrap().controller.interaction_count, 1);
}

#[test]
fn failed_hero_template_aborts_before_party_restore_and_entry() {
    // CCPlayer::CreateHero (0x0069D910) deletes the creature under its saved id on failure.
    // GameModeLoading::UpdateGameLoad (0x006C76F0) stops at the player step.
    let mut world = World::default();
    let mut save = crate::save::test_support::hero_save();
    let id = 9001;
    save.hero.as_mut().unwrap().id = Some(id);
    save.party.as_mut().unwrap().seen_lines = Some(vec![99]);
    let install = paragon_assets::Index::build(&std::env::temp_dir().join("missing-hero"), None, None).unwrap();
    super::restore_world(
        &mut world,
        &install,
        &crate::talk_tables::Talks::default(),
        &save,
        (0.0, None),
        &paragon_core::game::NoTables,
        |w, call| call(&mut paragon_core::scripting::delivery::functions(w)),
    );
    assert!(world.get(id).is_none() && world.get(world.hero()).is_none());
    assert_eq!(
        world.interface().loading_error,
        paragon_core::gui::mode_effects::FAIL_CHARACTER
    );
    assert!(!world.conversation_state().lines_spoken.contains(&99));
    assert!(!world.has_queued(paragon_core::scripting::event_types::enter::KIND));
}

#[test]
fn audit_save_seen_lines_are_installed_after_party_inventory() {
    // CCParty::Load 0x00637D50 reads seenLines only after the pool, plots and Inventory::Load.
    use paragon_core::conversation::state::ConversationState;
    let root = std::env::temp_dir().join(format!("seen-lines-{}", std::process::id()));
    std::fs::create_dir_all(root.join("packages/core/data")).unwrap();
    let install = std::sync::Arc::new(paragon_assets::Index::build(&root, None, None).unwrap());
    let talks = crate::talk_tables::Talks::new(install.clone()).0;
    let data = crate::save::test_support::PartyTemplates;
    let mut save = crate::save::test_support::hero_save();
    let mut world = World::default();
    save.party = Some(SavedParty {
        id: world.party(),
        seen_lines: Some(vec![99]),
        ..Default::default()
    });
    let seen = |w: &World| w.ecs().resource::<ConversationState>().lines_spoken.contains(&99);
    let mut before = Vec::new();
    super::restore_world(&mut world, &install, &talks, &save, (0.0, None), &data, |w, call| {
        before.push(seen(w));
        call(&mut paragon_core::scripting::delivery::functions(w));
    });
    assert!(seen(&world));
    assert_eq!(before, [false, false, false]); // module, hero, party
}

#[test]
fn audit_save_hero_inherits_the_template_named_by_its_record() {
    // CCPlayer::CreateHero 0x0069D910 selects the record's TemplateResRef,
    // then LoadCreatureFromTemplate 0x0069D790 reads it before the saved overrides.
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let template = crate::templates::template_script(&install, "bhm600cr_wispwraith.utc").unwrap();
    let talks = crate::talk_tables::Talks::new(install.clone()).0;
    let mut save = crate::save::test_support::hero_save();
    for name in ["bhm600cr_wispwraith", "bhm600cr_wispwraith.utc"] {
        save.hero.as_mut().unwrap().template = Some(name.into());
        let world =
            crate::save::test_support::world_from_save(&crate::test_support::game().unwrap(), &install, &talks, &save);
        assert_eq!(world.script_state(world.hero()).unwrap().script, template.script);
        assert_eq!(world.get(world.hero()).unwrap().resref, name);
    }
}

#[test]
fn audit_save_module_load_and_entry_are_queued_before_party_restore() {
    // GameModeLoading::UpdateGameLoad 0x006C76F0 calls CCModule::Load 0x00605430
    // and CCPlayer::LoadFromSavegame 0x0069DBB0 before CCParty::Load 0x00637D50.
    use paragon_core::scripting::event_types::{enter, module_load};
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let talks = crate::talk_tables::Talks::new(install.clone()).0;
    let data = crate::install_data::InstallData::new(&install, None);
    let mut save = crate::save::test_support::hero_save();
    let mut world = World::default();
    save.party = Some(SavedParty {
        id: world.party(),
        ..Default::default()
    });
    let mut before = Vec::new();
    super::restore_world(&mut world, &install, &talks, &save, (0.0, None), &data, |w, call| {
        let events = w
            .pending_events()
            .into_iter()
            .filter(|(id, q)| *id == w.module() && matches!(q.event.kind, module_load::LOAD | enter::KIND))
            .map(|(_, q)| q.event.kind)
            .collect::<Vec<_>>();
        before.push(events);
        call(&mut paragon_core::scripting::delivery::functions(w));
    });
    // MODULE_GETCHARSTAGE's run, the hero's, the party's.
    assert_eq!(
        before,
        [
            vec![module_load::LOAD],
            vec![module_load::LOAD],
            vec![module_load::LOAD, enter::KIND]
        ]
    );
}

#[test]
fn audit_save_absent_group_list_preserves_the_module_masterlist() {
    // CCModule::ReadFromSave 0x005FF8B0 -> GroupHostility::Load 0x0064C310
    // clears hostility only for a present list block. An absent list decodes
    // to the default campaign's empty vector in SavedCampaign::read.
    struct Tables;
    impl paragon_core::world::game::Data for Tables {}
    let mut world = World::default();
    let rows = [(12, vec![0])];
    world.restore_hostility(&rows);
    super::campaign::read_module_state(&mut world, &Tables, &empty_save());
    assert_eq!(world.saved_hostility_rows(), rows);
}

fn world_with_pin() -> World {
    use paragon_core::world::worldmap::maps::{MapDef, PinDef};
    let (mut world, _) = party_area();
    world.add_world_maps(vec![MapDef {
        tag: "map".into(),
        pins: vec![PinDef {
            tag: "pin".into(),
            area: "camp".into(),
            waypoint: String::new(),
            name: 10,
            tooltip: 11,
            terrain: 0,
            icon: 0,
            state: 2,
            x: 0,
            y: 0,
        }],
        ..Default::default()
    }]);
    world
}

#[test]
fn saved_pin_names_keep_literals_and_resolve_ids_before_replacing_the_resource() {
    use paragon_formats::plot::LocalisedString;
    struct Tables;
    impl paragon_core::world::game::Data for Tables {
        fn string(&self, id: i32) -> Option<String> {
            (id == 51).then(|| "Camp".to_owned())
        }
    }
    for (strref, text, expected, shown) in [
        (51, "", 51, "Camp"),
        (52, "", 10, "Original"),
        (51, "Fort", 51, "Fort"),
        (u32::MAX, "Keep", u32::MAX, "Keep"),
    ] {
        let mut world = world_with_pin();
        let mut save = captured(&world);
        let name = LocalisedString {
            strref,
            text: text.into(),
        };
        save.campaign.world_map.maps[0].pins[0].name = Some(name.clone());
        let save = through_das(&save);
        assert_eq!(save.campaign.world_map.maps[0].pins[0].name.as_ref(), Some(&name));
        super::campaign::read_module_state(&mut world, &Tables, &save);
        let id = world.by_tag("pin", 0).unwrap();
        let pin = world.world_map().pin(id).unwrap();
        assert_eq!(pin.name(), expected);
        assert_eq!(
            pin.display_name(&|id| if id == 51 { "Camp".into() } else { "Original".into() }),
            shown
        );
        let again = through_das(&captured(&world));
        let written = again.campaign.world_map.maps[0].pins[0].name.as_ref().unwrap();
        assert_eq!((written.strref, written.text.as_str()), (expected, text));
        world.world_map_mut().set_pin_name(id, 51);
        assert_eq!(
            world.world_map().pin(id).unwrap().display_name(&|_| "Camp".into()),
            "Camp"
        );
    }
}

/// Maps register before party and hero creation in UpdateGameLoad (0x006C76F0). Neither
/// provisional ids nor the new game's resource order may redirect a saved pin reference.
#[test]
fn world_map_ids_survive_the_new_game_placeholders_and_a_second_das_write() {
    let mut world = world_with_pin();
    let (map, pin) = (world.party(), world.hero());
    let module = world.by_tag("map", 0).unwrap();
    let party = world.by_tag("pin", 0).unwrap();
    let hero = party + 1;
    let mut save = captured(&world);
    save.campaign.id = module;
    save.party.as_mut().unwrap().id = party;
    save.hero.as_mut().unwrap().id = Some(hero);
    save.campaign.world_map.maps[0].id = Some(map);
    save.campaign.world_map.maps[0].pins[0].id = Some(pin);
    save.id_pools = vec![(0, hero)];
    let save = through_das(&save);
    super::campaign::prepare_module(&mut world, &save, (0.0, None));
    super::campaign::read_counters(&mut world, &save);
    super::campaign::read_module_state(&mut world, &crate::save::test_support::PartyTemplates, &save);
    assert_eq!((world.module(), world.party(), world.hero()), (module, party, hero));
    assert_eq!(world.by_tag("map", 0), Some(map));
    assert_eq!(world.by_tag("pin", 0), Some(pin));
    assert_eq!(world.world_map().pin(pin).unwrap().map(), map);
    let again = through_das(&captured(&world));
    assert_eq!(again.campaign.world_map.maps, save.campaign.world_map.maps);
}

#[test]
fn module_scripts_append_to_the_loaded_story() {
    let (mut world, _) = party_area();
    world.for_script_log_story_event(10, "old.dds");
    let save = through_das(&captured(&world));

    let mut loaded = World::default();
    super::campaign::prepare_module(&mut loaded, &save, (0.0, None));
    super::campaign::read_counters(&mut loaded, &save);
    loaded.for_script_log_story_event(11, "new.dds");
    let events = &loaded.interface().story_so_far.events;
    assert_eq!(events.iter().map(|e| e.id).collect::<Vec<_>>(), [10, 11]);
    assert_eq!(events[0].screenshot, "old.dds");
}

/// `CCModule::Load` (`0x00605430`, `CCModule.cpp:1455-1457`) -> `LoadCampaignCif` (`0x00604E30`, `:1423-1425`):
/// restoring a save runs campaign `.cif` field `17105` `client_script` and then enabled add-in `client_script`s in
/// order BEFORE `MODULE_LOAD` is queued, BEFORE `CCModule::ReadFromSave` (`0x005FF8B0`, `:1483`) overlays saved
/// module variables, and BEFORE `MODULE_GETCHARSTAGE` runs.
#[test]
fn restore_world_runs_cif_client_scripts_in_order_before_module_state_is_read() {
    use paragon_core::scripting::commands::names::{
        GET_LOCAL_INT, GET_MODULE, IS_OBJECT_VALID, SET_LOCAL_INT, SET_LOCAL_OBJECT,
    };
    use paragon_core::scripting::event_types::module_load;
    use paragon_core::scripting::events::Scripts;
    use paragon_core::scripting::machine::{Op, Pair, Script};
    use paragon_core::scripting::value::{OBJECT_INVALID, Value};
    use paragon_formats::save::{Var, VarValue};
    use std::collections::HashMap;
    use std::sync::Arc;

    struct Book(HashMap<String, Arc<Script>>);
    impl Scripts for Book {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(&name.to_ascii_lowercase()).cloned()
        }
    }

    let action = |command, args| Op::Action { command, args };
    let increment_and_record = |order_key: &str| {
        vec![
            Op::Const(Value::String("seq".into())),
            action(GET_MODULE, 0),
            action(GET_LOCAL_INT, 2),
            Op::Const(Value::Int(1)),
            Op::Add(Pair::IntInt),
            Op::CpTopSp { offset: -4, size: 4 },
            Op::Const(Value::String("seq".into())),
            action(GET_MODULE, 0),
            action(SET_LOCAL_INT, 3),
            Op::Const(Value::String(order_key.into())),
            action(GET_MODULE, 0),
            action(SET_LOCAL_INT, 3),
        ]
    };

    // Campaign client script: records order, captures `saved_var` before `ReadFromSave`, writes both a variable that
    // the save overwrites (`overwritten_by_save`) and one the save omits (`client_only`), and records `OBJECT_SELF`.
    let mut camp_ops = increment_and_record("camp_order");
    camp_ops.extend([
        Op::Const(Value::String("saved_var".into())),
        action(GET_MODULE, 0),
        action(GET_LOCAL_INT, 2),
        Op::Const(Value::String("seen_before_read".into())),
        action(GET_MODULE, 0),
        action(SET_LOCAL_INT, 3),
        Op::Const(Value::Int(11)),
        Op::Const(Value::String("overwritten_by_save".into())),
        action(GET_MODULE, 0),
        action(SET_LOCAL_INT, 3),
        Op::Const(Value::Int(55)),
        Op::Const(Value::String("client_only".into())),
        action(GET_MODULE, 0),
        action(SET_LOCAL_INT, 3),
        Op::SelfObject,
        action(IS_OBJECT_VALID, 1),
        Op::Const(Value::String("camp_valid".into())),
        action(GET_MODULE, 0),
        action(SET_LOCAL_INT, 3),
        Op::SelfObject,
        Op::Const(Value::String("camp_self".into())),
        action(GET_MODULE, 0),
        action(SET_LOCAL_OBJECT, 3),
        Op::Retn,
    ]);

    let mut ext_ops = increment_and_record("ext_order");
    ext_ops.push(Op::Retn);

    // MODULE_GETCHARSTAGE script: runs after `read_module_state`, captures post-save `saved_var`.
    let mut stage_ops = increment_and_record("stage_order");
    stage_ops.extend([
        Op::Const(Value::String("saved_var".into())),
        action(GET_MODULE, 0),
        action(GET_LOCAL_INT, 2),
        Op::Const(Value::String("seen_by_stage".into())),
        action(GET_MODULE, 0),
        action(SET_LOCAL_INT, 3),
        Op::Retn,
    ]);

    let mut book = Book(HashMap::from([
        (
            "camp_client".into(),
            Arc::new(Script::assemble("camp_client", camp_ops)),
        ),
        ("ext_client".into(), Arc::new(Script::assemble("ext_client", ext_ops))),
        ("mod_event".into(), Arc::new(Script::assemble("mod_event", stage_ops))),
    ]));

    let root = std::env::temp_dir().join(format!("restore-client-scripts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let install = paragon_assets::Index::build(&root, None, None).unwrap();
    let talks = crate::talk_tables::Talks::default();
    let data = crate::save::test_support::PartyTemplates;

    let mut save = crate::save::test_support::hero_save();
    save.campaign.vars = vec![
        Var {
            name: "saved_var".into(),
            value: VarValue::Int(77),
        },
        Var {
            name: "overwritten_by_save".into(),
            value: VarValue::Int(99),
        },
    ];

    let mut world = World::default();
    let module = world.module();
    let locals = &mut world.script_state_mut(module).unwrap().locals;
    for name in [
        "seq",
        "camp_order",
        "ext_order",
        "stage_order",
        "saved_var",
        "seen_before_read",
        "seen_by_stage",
        "overwritten_by_save",
        "client_only",
        "camp_valid",
    ] {
        locals.ints.declare(name.to_owned(), 0);
    }
    locals.objects.declare("camp_self".into(), OBJECT_INVALID);
    world.script_state_mut(module).unwrap().script = "mod_event".into();
    world.module_lists_mut().client_script = "camp_client".into();
    world.module_lists_mut().add_in_client_scripts = vec!["ext_client".into()];

    let mut module_load_queued_at_call = Vec::new();
    super::restore_world(&mut world, &install, &talks, &save, (0.0, None), &data, |w, call| {
        let queued = w
            .pending_events()
            .into_iter()
            .any(|(id, q)| id == w.module() && q.event.kind == module_load::LOAD);
        module_load_queued_at_call.push(queued);
        let mut f = paragon_core::scripting::delivery::functions(w);
        f.game.scripts = Some(&mut book);
        f.game.tables = &data;
        call(&mut f);
    });

    // Call 0: client scripts (before MODULE_LOAD is queued); calls 1..=3: MODULE_GETCHARSTAGE, hero, party.
    assert_eq!(module_load_queued_at_call, [false, true, true, true]);
    let locals = &world.script_state(world.module()).unwrap().locals;
    assert_eq!(locals.ints.get("camp_order"), Some(&1));
    assert_eq!(locals.ints.get("ext_order"), Some(&2));
    assert_eq!(locals.ints.get("stage_order"), Some(&3));
    assert_eq!(
        locals.ints.get("seen_before_read"),
        Some(&0),
        "client scripts run before ReadFromSave overlays saved module variables"
    );
    assert_eq!(
        locals.ints.get("overwritten_by_save"),
        Some(&99),
        "ReadFromSave overwrites module variables written by client scripts"
    );
    assert_eq!(
        locals.ints.get("client_only"),
        Some(&55),
        "client script writes to unsaved module variables survive ReadFromSave"
    );
    assert_eq!(
        locals.ints.get("seen_by_stage"),
        Some(&77),
        "MODULE_GETCHARSTAGE runs after ReadFromSave"
    );
    assert_eq!(locals.ints.get("camp_valid"), Some(&0));
    assert_eq!(locals.objects.get("camp_self"), Some(&OBJECT_INVALID));
}

/// `GameModeLoading::UpdateGameLoad` (`0x006C76F0`) enters `GameMode::Loading` (9) before running
/// `restore_world`; every synchronous load-time script step (`0x8`, `0xB`, `0x10`) must observe that
/// live `GameMode::Loading` without mutating the controller.
#[test]
fn restore_world_preserves_game_mode_loading_across_load_steps() {
    let root = std::env::temp_dir().join(format!("restore-loading-mode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let install = paragon_assets::Index::build(&root, None, None).unwrap();
    let talks = crate::talk_tables::Talks::default();
    let data = crate::save::test_support::PartyTemplates;
    let save = crate::save::test_support::hero_save();
    let mut world = World::default();
    world.ask_game_load();
    world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
    assert_eq!(
        world.game_mode_controller().mode(),
        paragon_core::gui::GameMode::Loading
    );

    let mut modes_seen = Vec::new();
    let failure = super::restore_world(&mut world, &install, &talks, &save, (0.0, None), &data, |w, call| {
        modes_seen.push(w.game_mode_controller().mode());
        let mut f = paragon_core::scripting::delivery::functions(w);
        f.game.tables = &data;
        call(&mut f);
    });

    assert!(failure.is_none());
    assert!(
        !modes_seen.is_empty(),
        "restore_world must invoke its script runner for load steps"
    );
    assert!(
        modes_seen.iter().all(|&m| m == paragon_core::gui::GameMode::Loading),
        "every synchronous load-time script step must observe GameMode::Loading (9): {modes_seen:?}"
    );
    assert_eq!(
        world.game_mode_controller().mode(),
        paragon_core::gui::GameMode::Loading,
        "restore_world must leave the world in GameMode::Loading until area load steps finish"
    );
}

/// `CCCreature::LoadFromStruct` (`0x006BE980`) -> `CCObject::LoadFromStruct` (`0x00698ED0`, `0x00699366..0x0069939D`)
/// restores `SavegameObjectTag` (16222) on the hero too, falling back to `TemplateResRef` when saved empty.
#[test]
fn restore_world_restores_saved_hero_tag_and_empty_tag_fallback() {
    let root = std::env::temp_dir().join(format!("restore-hero-tag-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let install = paragon_assets::Index::build(&root, None, None).unwrap();
    let talks = crate::talk_tables::Talks::default();
    let data = crate::save::test_support::PartyTemplates;

    for (saved_tag, expected) in [("player_leliana", "player_leliana"), ("", "default_player")] {
        let mut save = crate::save::test_support::hero_save();
        save.hero.as_mut().unwrap().tag = Some(saved_tag.to_owned());
        let mut world = World::default();
        let failure = super::restore_world(&mut world, &install, &talks, &save, (0.0, None), &data, |w, call| {
            let mut f = paragon_core::scripting::delivery::functions(w);
            f.game.tables = &data;
            call(&mut f);
        });
        assert!(failure.is_none());
        let hero = world.hero();
        assert_eq!(world.get(hero).unwrap().tag, expected);
        assert_eq!(world.by_tag(expected, 0), Some(hero));
    }
}
