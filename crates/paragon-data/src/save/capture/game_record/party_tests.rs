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

/// Run the same party load as the host (CCParty::Load, 0x00637D50) without game resources.
/// All records used here carry their values in the save.
fn restored_party(save: &Save) -> World {
    let path = std::env::temp_dir().join(format!("paragon-no-templates-{}", std::process::id()));
    let index = paragon_assets::Index::build(&path, None, None).expect("empty index");
    let mut world = World::default();
    savegame::world_restore::restore_world(
        &mut world,
        &index,
        &crate::talk_tables::Talks::default(),
        save,
        (0.0, None),
        &crate::save::test_support::PartyTemplates,
        |world, load| {
            let mut f = functions(world);
            f.game.tables = &crate::save::test_support::PartyTemplates;
            load(&mut f);
        },
    );
    world
}

/// CCParty::WriteToSave (0x006343A0) writes each follower's ID, signed approval and description.
/// Load (0x00637D50) associates these with the restored follower.
#[test]
fn approval_round_trips() {
    let (mut world, ids) = party_world(&[("alistair", 1), ("sten", 2)]);
    let records = [
        approval::ApprovalRecord {
            follower: ids[0],
            approval: 37,
            description: Some(555),
        },
        approval::ApprovalRecord {
            follower: ids[1],
            approval: -12,
            description: Some(371),
        },
    ];
    approval::restore_approval(&mut world, &records);
    let first = captured(&world);
    let read = through_das(&first);
    for save in [&first, &read] {
        let party = save.party.as_ref().unwrap();
        assert_eq!(party.approval, [(ids[0] as i32, 37), (ids[1] as i32, -12)]);
        assert_eq!(party.approval_desc, [(ids[0] as i32, 555), (ids[1] as i32, 371)]);
    }
    let loaded = restored_party(&read);
    assert!(ids.iter().all(|&id| membership::in_pool(&loaded, id)));
    assert_eq!(approval::approval_records(&loaded), records);
}

/// A description is one `LocString` in a save, its string reference and the text of its own together (`CCParty::Load`
/// 0x00637D50 reads it whole, CCParty.cpp:3014). The world's record holds the reference alone, so a capture gives no
/// text; the game saved over the save it was loaded from shall keep each text beside the reference it came with, a
/// literal's unset reference included, and shall keep none for a description a script has given another reference
/// since (`ForScript_SetFollowerApprovalDescription` 0x00631290 replaces the whole string).
#[test]
fn an_approval_descriptions_own_text_is_kept_over_the_save_it_came_with() {
    use paragon_formats::save::NO_STRREF;
    let (mut world, ids) = party_world(&[("alistair", 1), ("sten", 2), ("wynne", 1)]);
    let [kept, literal, replaced] = [ids[0], ids[1], ids[2]].map(|id| id as i32);
    let record = |follower, description| approval::ApprovalRecord {
        follower,
        approval: 5,
        description,
    };
    approval::restore_approval(
        &mut world,
        &[
            record(ids[0], Some(555)),
            record(ids[1], None),
            record(ids[2], Some(371)),
        ],
    );
    // The save the game is loaded from: the capture, with the texts a save alone can carry.
    let mut base = captured(&world);
    let party = base.party.as_mut().unwrap();
    assert!(party.approval_desc_text.is_empty());
    party.approval_desc_text = vec![
        (kept, "Warm".to_owned()),
        (literal, "Wary".to_owned()),
        (replaced, "Cold".to_owned()),
    ];
    let base_bytes = base
        .write_original(&paragon_formats::save::blank())
        .expect("write .das")
        .bytes;
    let read = crate::savegame::parse(&base_bytes).expect("parse .das");
    let read_party = read.party.as_ref().unwrap();
    assert_eq!(
        read_party.approval_desc,
        [(kept, 555), (literal, NO_STRREF), (replaced, 371)]
    );
    assert_eq!(
        read_party.approval_desc_text,
        base.party.as_ref().unwrap().approval_desc_text
    );

    let mut loaded = restored_party(&read);
    approval::for_script_set_follower_approval_description(&mut loaded, ids[2], 372);
    let live = captured(&loaded);
    assert!(live.party.as_ref().unwrap().approval_desc_text.is_empty());
    let written = live.write_original(&base_bytes).expect("write over the base").bytes;
    let again = crate::savegame::parse(&written).expect("parse the written save");
    let again_party = again.party.as_ref().unwrap();
    assert_eq!(
        again_party.approval_desc,
        [(kept, 555), (literal, NO_STRREF), (replaced, 372)]
    );
    assert_eq!(
        again_party.approval_desc_text,
        [(kept, "Warm".to_owned()), (literal, "Wary".to_owned())]
    );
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

/// CCParty::WriteToSave (0x006343A0) stores the controlled creature in 0x3F8E.
/// An empty party has no selection, even though the hero object still exists.
#[test]
fn saved_selection_is_the_controlled_creature_or_invalid() {
    let (mut world, ids) = party_world(&[("sten", 1)]);
    selection::set_selection(&mut world, ids[0], false);
    assert_eq!(captured(&world).party.unwrap().selected, ids[0]);
    membership::empty_for_load(&mut world);
    let saved = captured(&world).party.unwrap();
    assert_eq!(saved.selected, u32::MAX);
    assert_ne!(saved.selected, world.hero());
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

/// Journal::WriteToSave (0x006ED770) writes each entry's title and text and the story text with SetTlkString, the
/// string whole: a text of the string's own is captured beside its id and is in the save written from it.
#[test]
fn the_journal_saves_the_own_texts_of_its_strings() {
    let (mut world, _) = party_world(&[]);
    world.plots_mut().journal.in_progress = vec![journal::JournalEntry {
        resref: "q".into(),
        title_string: "own name".into(),
        text: Some(4242),
        text_string: "own text".into(),
        ..Default::default()
    }];
    world.plots_mut().journal.story_text_string = "own story".into();
    let strings = |c: &paragon_formats::save::SavedCampaign| {
        let q = &c.journal_active[0];
        (
            q.title_string.clone(),
            q.text,
            q.text_string.clone(),
            c.journal_story_text_string.clone(),
        )
    };
    let expected = (
        "own name".to_owned(),
        Some(4242),
        "own text".to_owned(),
        "own story".to_owned(),
    );
    let save = captured(&world);
    assert_eq!(strings(&save.campaign), expected);
    let bytes = save
        .write_original(&paragon_formats::save::blank())
        .expect("write the journal")
        .bytes;
    let campaign = crate::savegame::parse(&bytes).expect("read the journal").campaign;
    assert_eq!(strings(&campaign), expected);
}

/// Journal::WriteToSave (0x006ED770) writes the marked quest's resource name (empty
/// when none is marked) alongside the current story text, fields 0x407E and 0x407F.
#[test]
fn the_journal_saves_its_marked_quest_and_story_text() {
    let (mut world, _) = party_world(&[]);
    let mut base = paragon_formats::save::blank();
    for (quest, text) in [("", 4242), ("q1", 4243), ("", paragon_formats::save::NO_STRREF)] {
        world.plots_mut().journal.active_quest = quest.into();
        world.plots_mut().journal.story_text = text;
        let save = captured(&world);
        assert_eq!(save.campaign.journal_story_text, Some(text));
        base = save.write_original(&base).expect("write over previous journal").bytes;
        let campaign = crate::savegame::parse(&base).expect("read journal").campaign;
        assert_eq!(campaign.journal_marked, quest);
        assert_eq!(campaign.journal_story_text, Some(text));
    }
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
            ("g1".to_owned(), 0xFFFF, true, false)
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
