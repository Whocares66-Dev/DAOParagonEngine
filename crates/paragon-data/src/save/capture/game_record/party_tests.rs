use super::object_tests::saved_item;
use crate::save::savegame;
use crate::save::test_support::{captured, party_area, party_world, through_das};
use paragon_core::game::items::saved::{Holding, restore_item};
use paragon_core::game::party::approval;
use paragon_core::game::party::membership;
use paragon_core::game::party::selection;
use paragon_core::math::Vec3;
use paragon_core::scripting::delivery::functions;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::World;
use paragon_core::world::plots::journal;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::Save;

/// The world's approval records, not the base save's, go into a `.das` save and come back (#161).
#[test]
fn approval_round_trips() {
    let (mut world, area) = party_area();
    let id = world.add(
        ObjectType::Creature,
        "alistair",
        "alistair",
        area,
        Vec3::new(1.0, 2.0, 0.0),
    );
    membership::set_follower_state(&mut world, id, 1);
    approval::restore_approval(
        &mut world,
        &[approval::ApprovalRecord {
            follower: id,
            approval: 37,
            description: Some(555),
        }],
    );
    let first = captured(&world);
    let first_party = first.party.as_ref().expect("first party");
    assert_eq!(first_party.approval, vec![(id as i32, 37)]);
    assert_eq!(first_party.approval_desc, vec![(id as i32, 555)]);
    let read = through_das(&first);
    let read_party = read.party.as_ref().expect("read party");
    assert_eq!(read_party.approval, first_party.approval);
    assert_eq!(read_party.approval_desc, first_party.approval_desc);
    let (mut again, area2) = party_area();
    let id2 = again.add(
        ObjectType::Creature,
        "alistair",
        "alistair",
        area2,
        Vec3::new(1.0, 2.0, 0.0),
    );
    assert_eq!(id2, id);
    let records: Vec<approval::ApprovalRecord> = read_party
        .approval
        .iter()
        .map(|&(i, l)| approval::ApprovalRecord {
            follower: i as u32,
            approval: l,
            description: read_party.approval_desc.iter().find(|d| d.0 == i).map(|d| d.1),
        })
        .collect();
    approval::restore_approval(&mut again, &records);
    assert_eq!(approval::approval_records(&again), approval::approval_records(&world));
}

/// The follower states (ACTIVE 1, AVAILABLE 2, LOCKEDACTIVE 7) and a creature's active modes go into a `.das` save
/// and come back as they were: save, `.das`, load, save.
#[test]
fn follower_states_and_modes_round_trip() {
    let (mut world, area) = party_area();
    let states = [("sten", 1), ("morrigan", 2), ("wynne", 7)];
    for (tag, state) in states {
        let id = world.add(ObjectType::Creature, tag, tag, area, Vec3::new(1.0, 2.0, 0.0));
        membership::set_follower_state(&mut world, id, state);
        if tag == "sten" {
            world.creature_mut(id).unwrap().modal.extend([200, 201]);
        }
    }
    let first = captured(&world);
    let of = |s: &Save, tag: &str| {
        s.party
            .as_ref()
            .unwrap()
            .pool
            .iter()
            .find(|m| m.tag.as_deref() == Some(tag))
            .cloned()
            .expect(tag)
    };
    for (tag, state) in states {
        assert_eq!(of(&first, tag).follower_state, Some(state), "{tag}");
    }
    assert_eq!(of(&first, "sten").modal_abilities, vec![200, 201]);
    assert!(of(&first, "morrigan").modal_abilities.is_empty());
    assert!(of(&first, "wynne").in_party() && !of(&first, "morrigan").in_party());
    assert_eq!(first.hero.as_ref().unwrap().follower_state, Some(1));

    let read = through_das(&first);

    // Loaded as savegame.rs loads a member: the state and the modes, in a world of its own.
    let (mut again, area2) = party_area();
    for m in &read.party.as_ref().unwrap().pool {
        let id = again.add(
            ObjectType::Creature,
            m.template.as_deref().unwrap_or(""),
            m.tag.as_deref().unwrap_or(""),
            area2,
            paragon_core::math::Vec3::from_array(m.position.unwrap_or([0.0; 3])),
        );
        membership::set_follower_state(&mut again, id, m.follower_state.unwrap_or(0));
        again
            .creature_mut(id)
            .unwrap()
            .modal
            .extend(m.modal_abilities.iter().copied());
    }
    let second = captured(&again);
    for (tag, state) in states {
        assert_eq!(of(&second, tag).follower_state, Some(state), "{tag} again");
        assert_eq!(
            of(&second, tag).modal_abilities,
            of(&first, tag).modal_abilities,
            "{tag}"
        );
    }
    assert_eq!(membership::members(&again).len(), 3, "the hero, Sten and Wynne");
}

/// The party's settings a vanilla save keeps (`CCParty::Load` 0x00637D50 reads what `WriteToSave` 0x006343A0
/// writes) go into a save of Paragon's own and come back: the quick bar's lock and expansion, the backpack's sort,
/// the auto level-up default, a member's own auto level-up (2, forced, is not a bool), the stored items and which
/// items are newly acquired. Save, `.das`, load, save: the same.
#[test]
fn the_partys_settings_round_trip() {
    let pack = |world: &mut World| {
        let party = world.party();
        let mut f = functions(world);
        f.game.tables = &crate::save::test_support::AnyItem;
        let new = restore_item(&mut f.game, party, &saved_item(0, "gen_im_new", 1), Holding::Pack);
        let old = restore_item(&mut f.game, party, &saved_item(0, "gen_im_old", 1), Holding::Pack);
        (new.unwrap(), old.unwrap())
    };
    let (mut world, _) = party_area();
    let hero = world.hero();
    let (new, old) = pack(&mut world);
    world.item_mut(new).unwrap().newly_acquired = true;
    world.party_state_mut().quickbar_locked = true;
    world.party_state_mut().quickbar_expand = 94.0;
    world.party_state_mut().backpack_sort = 1;
    world.party_state_mut().auto_level_default = true;
    let stored = paragon_core::game::party::stored_items::StoredItem {
        owner: hero,
        slot: 3,
        weapon_set: 1,
    };
    world.party_state_mut().stored_items.insert(old, stored);
    world
        .interface_mut()
        .quickbars
        .insert(hero, paragon_core::gui::quickbar::Quickbar::default());
    world.interface_mut().auto_level_up.insert(hero, 2);
    let first = captured(&world);
    assert_eq!(
        first.party.as_ref().unwrap().new_items,
        vec![new],
        "only the item marked new"
    );
    assert_eq!(first.hero.as_ref().unwrap().auto_level_up, Some(2));

    let read = through_das(&first);
    let (mut again, _) = party_area();
    let party = again.party();
    {
        let mut f = functions(&mut again);
        f.game.tables = &crate::save::test_support::AnyItem;
        for (id, resref) in [(new, "gen_im_new"), (old, "gen_im_old")] {
            restore_item(&mut f.game, party, &saved_item(id, resref, 1), Holding::Pack);
        }
    }
    let hero = again.hero();
    savegame::saved_objects::restore_quickbars(&mut again, hero, read.hero.as_ref().unwrap());
    savegame::world_restore::restore_party_settings(&mut again, read.party.as_ref().unwrap());
    let second = captured(&again);
    let settings = |p: &paragon_formats::save::SavedParty| {
        (
            p.quickbar_locked,
            p.quickbar_expand,
            p.backpack_sort,
            p.auto_level_default,
            p.stored_items.clone(),
            p.new_items.clone(),
        )
    };
    assert_eq!(
        settings(second.party.as_ref().unwrap()),
        settings(first.party.as_ref().unwrap())
    );
    assert_eq!(second.hero.as_ref().unwrap().auto_level_up, Some(2));
}

/// The saved selection (0x3F8E) is the controlled creature (`GetControlledCreatureId` at 0x0063463A), not the hero.
#[test]
fn the_saved_selection_is_the_controlled_creature() {
    let (mut world, ids) = party_world(&[("sten", 1)]);
    selection::set_selection(&mut world, ids[0], false);
    assert_eq!(captured(&world).party.unwrap().selected, ids[0]);
}

/// With none ever controlled (a party a load has just made) the saved selection is -1 (0x0063462D), never the hero
/// in its place.
#[test]
fn no_controlled_creature_saves_an_invalid_selection() {
    let (mut world, _) = party_world(&[("sten", 1)]);
    membership::empty_for_load(&mut world);
    let saved = captured(&world);
    let party = saved.party.as_ref().unwrap();
    assert_eq!(party.selected, OBJECT_INVALID);
    assert_ne!(party.selected, world.hero());
}

/// The pool list: the active party in its order (the leader moved to its head), the hero left out, then the pool's
/// others; none twice.
#[test]
fn the_pool_is_the_active_party_in_order_then_the_rest() {
    let (mut world, ids) = party_world(&[("sten", 1), ("morrigan", 2), ("wynne", 1)]);
    // The leader set, the selection left (`restore_selected` with a saved -1).
    selection::restore_selected(&mut world, OBJECT_INVALID, ids[2]);
    let saved = captured(&world);
    let tags: Vec<&str> = saved
        .party
        .as_ref()
        .unwrap()
        .pool
        .iter()
        .map(|m| m.tag.as_deref().unwrap_or(""))
        .collect();
    assert_eq!(tags, ["wynne", "sten", "morrigan"]);
}

/// The leader saved (0x3F96) is the party's leader.
#[test]
fn the_saved_leader_is_the_partys() {
    let (mut world, ids) = party_world(&[("sten", 1), ("wynne", 1)]);
    selection::restore_selected(&mut world, OBJECT_INVALID, ids[1]);
    assert_eq!(captured(&world).party.unwrap().leader, Some(ids[1]));
}

/// The stored items (0x3FA0) in the map's key order, each with its owner, slot and weapon set.
#[test]
fn stored_items_are_written_in_item_order() {
    let (mut world, _) = party_world(&[]);
    let hero = world.hero();
    for (item, slot) in [(30, 3), (10, 1), (20, 2)] {
        let stored = paragon_core::game::party::stored_items::StoredItem {
            owner: hero,
            slot,
            weapon_set: 1,
        };
        world.party_state_mut().stored_items.insert(item, stored);
    }
    let saved = captured(&world);
    let got: Vec<(u32, u32, u32, u32)> = saved
        .party
        .as_ref()
        .unwrap()
        .stored_items
        .iter()
        .map(|s| (s.item, s.owner, s.slot, s.weapon_set))
        .collect();
    assert_eq!(got, [(10, hero, 1, 1), (20, hero, 2, 1), (30, hero, 3, 1)]);
}

/// The new-item list (0x3FA2): the backpack's flagged items, then the plot items', the unflagged left out.
#[test]
fn new_items_are_the_backpacks_then_the_plot_items() {
    let (mut world, _) = party_world(&[]);
    let party = world.party();
    let [plot, pack, old] = {
        let mut f = functions(&mut world);
        f.game.tables = &crate::save::test_support::AnyItem;
        ["gen_im_plot", "gen_im_new", "gen_im_old"]
            .map(|r| restore_item(&mut f.game, party, &saved_item(0, r, 1), Holding::Pack).unwrap())
    };
    for (id, is_plot, new) in [(plot, true, true), (pack, false, true), (old, false, false)] {
        let data = world.item_mut(id).unwrap();
        data.plot = is_plot;
        data.newly_acquired = new;
    }
    assert_eq!(captured(&world).party.unwrap().new_items, vec![pack, plot]);
}

/// The party's settings are saved as they stand.
#[test]
fn the_partys_settings_are_saved_as_they_stand() {
    let (mut world, _) = party_world(&[]);
    world.interface_mut().party_picker = 1;
    world.party_state_mut().backpack_sort = 2;
    world.party_state_mut().auto_level_default = true;
    world.party_state_mut().quickbar_locked = true;
    world.party_state_mut().hold = true;
    world.party_state_mut().run = true;
    world.party_state_mut().quickbar_expand = 40.0;
    let p = captured(&world).party.unwrap();
    assert_eq!(p.picker_gui_status, 1);
    assert_eq!(p.backpack_sort, Some(2));
    assert_eq!(p.auto_level_default, Some(true));
    assert_eq!(p.quickbar_locked, Some(true));
    assert_eq!(p.hold_positions, Some(true));
    assert_eq!(p.run_in_drive_mode, Some(true));
    assert_eq!(p.quickbar_expand, Some(40.0));
}

/// The save's journal lists (`Journal::WriteToSave` 0x006ED770): the active entries keep Updated and the offer, the
/// completed and the third list's write neither.
#[test]
fn only_active_journal_entries_save_updated_and_the_offer() {
    let (mut world, _) = party_world(&[]);
    let entry = |resref: &str| journal::JournalEntry {
        resref: resref.into(),
        updated: true,
        offer_id: "offer".into(),
        ..Default::default()
    };
    world.plots_mut().journal.in_progress = vec![entry("a")];
    world.plots_mut().journal.completed = vec![entry("c")];
    world.plots_mut().journal.orphans = vec![entry("b")];
    let c = captured(&world).campaign;
    assert!(c.journal_active[0].updated);
    assert_eq!(c.journal_active[0].offer_id.as_deref(), Some("offer"));
    for q in [&c.journal_completed[0], &c.journal_bare[0]] {
        assert!(!q.updated, "{}", q.resref);
        assert_eq!(q.offer_id, None, "{}", q.resref);
    }
}

/// The marked quest (0x407E) is its resref, "" with none marked (0x006EE264-0x006EE2CF).
#[test]
fn the_marked_quest_is_saved_by_resref_or_empty() {
    let (mut world, _) = party_world(&[]);
    assert_eq!(captured(&world).campaign.journal_marked, "");
    world.plots_mut().journal.active_quest = "q1".into();
    assert_eq!(captured(&world).campaign.journal_marked, "q1");
}

/// The story text (0x407F) is the journal's current one (+0x1A4, 0x006EE249).
#[test]
fn the_story_text_saved_is_the_current_one() {
    let (mut world, _) = party_world(&[]);
    world.plots_mut().journal.story_text = 4242;
    assert_eq!(captured(&world).campaign.journal_story_text, Some(4242));
}

/// The plot groups (0x408D) in their order, each with its resref, its two open flags and its priority, an unset one
/// as 0xFFFF.
#[test]
fn the_plot_groups_are_saved_in_order_with_their_values() {
    let (mut world, _) = party_world(&[]);
    world.plots_mut().journal.groups = vec![
        journal::PlotGroup {
            resref: "g2".into(),
            name: 1,
            priority: 3,
            open_in_current: false,
            open_in_completed: true,
        },
        journal::PlotGroup {
            resref: "g1".into(),
            name: 2,
            priority: journal::PLOT_GROUP_UNSET,
            open_in_current: true,
            open_in_completed: false,
        },
    ];
    let got: Vec<_> = captured(&world)
        .campaign
        .journal_groups
        .iter()
        .map(|g| (g.resref.clone(), g.priority, g.open_in_current, g.open_in_completed))
        .collect();
    assert_eq!(
        got,
        [
            ("g2".to_owned(), 3, false, true),
            ("g1".to_owned(), journal::PLOT_GROUP_UNSET, true, false)
        ]
    );
}

/// The conversation records (0x4084) in their order, each line its speaker, line and reply.
#[test]
fn the_conversation_records_are_saved_in_order() {
    let (mut world, _) = party_world(&[]);
    let records = vec![vec![[7, 8, 0], [0, 9, 1]], vec![[5, 6, 0]]];
    world.plots_mut().journal.conversations = records.clone();
    assert_eq!(captured(&world).campaign.journal_conversations, records);
}

/// The plot destinations (0x4081, `Journal::WriteToSave` 0x006EDD56 to 0x006EDEE6): each tag of the journal's map
/// in the map's order (0x4082), with its GUIDs in theirs (0x4083).
#[test]
fn the_plot_destinations_are_saved_in_the_maps_order_with_their_guids() {
    let (mut world, _) = party_world(&[]);
    let destinations = vec![
        ("alpha".to_owned(), vec!["g2".to_owned(), "g1".to_owned()]),
        ("beta".to_owned(), vec!["g3".to_owned()]),
    ];
    world.plots_mut().journal.destinations = destinations.clone();
    assert_eq!(captured(&world).campaign.plot_destinations, destinations);
}

/// Each approval record: the follower's id, its approval and its description.
#[test]
fn approval_records_keep_id_value_and_description() {
    let (mut world, ids) = party_world(&[("sten", 2)]);
    approval::restore_approval(
        &mut world,
        &[approval::ApprovalRecord {
            follower: ids[0],
            approval: -12,
            description: Some(371),
        }],
    );
    let p = captured(&world).party.unwrap();
    assert!(p.approval.contains(&(ids[0] as i32, -12)));
    assert!(p.approval_desc.contains(&(ids[0] as i32, 371)));
}
