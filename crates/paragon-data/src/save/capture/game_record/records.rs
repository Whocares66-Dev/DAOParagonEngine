//! Campaign and party records assembled from the script world.

use crate::save::capture::object_records::{
    creature_of, decay_total, partition_items_of, quest_of, script_variable_table_write_to_save,
};
use crate::save::savecommand::Live;
use glam::{Quat, Vec3};
use paragon_core::world::World;
use paragon_core::world::plots::Plots;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::transition::SavedEntry;
use paragon_formats::save::{Save, SavedCampaign, SavedJournalGroup, SavedParty, SavedPlot, SavedStoredItem};

pub(super) fn campaign_of(
    world: &World,
    base: Option<&Save>,
    entry: Option<SavedEntry>,
    hero: &Place,
    lead: &Place,
) -> SavedCampaign {
    let module = world.script_state(world.module());
    let plots = world.ecs().resource::<Plots>();
    let journal = &plots.journal;
    let actions = &plots.actions;
    let (entry_area, entry_area_list) = match entry {
        Some(e) => (e.area, e.area_list),
        None => (
            world.get(hero.area).map_or_default(|a| a.tag.clone()),
            world.current_list().map_or_else(
                || base.map_or_default(|b| b.campaign.entry_area_list.clone()),
                str::to_owned,
            ),
        ),
    };
    let resource = {
        let module_name = &world.module_lists().module_name;
        if module_name.is_empty() {
            base.map_or_default(|b| b.campaign.resource.clone())
        } else {
            module_name.clone()
        }
    };
    // The journal's three lists (`Journal::WriteToSave` 0x006ED770).
    let [journal_active, journal_completed, journal_bare] =
        journal.write_to_save().map(|list| list.iter().map(quest_of).collect());
    SavedCampaign {
        id: world.module(),
        resource,
        creature_time_before_decay: Some(decay_total(world)),
        vars: module
            // Only the changed ones, as for every object (`script_variable_table_write_to_save`).
            .map_or_default(|m| script_variable_table_write_to_save(&m.locals)),
        entry_area,
        entry_area_list,
        // The controlled character's place, not the hero's: an original save (Brecilian Forest, the
        // hero leading and Morrigan selected, SavegameSelectedCharacter 26306) keeps hers here, 0.8 m
        // from the hero's own record: `CCModule::WriteToSave` (0x005FEC00) writes the controlled creature's place (the
        // player's controlled creature, its position +0x120 and orientation +0x130) as the entry place.
        entry_position: lead.position.to_array(),
        entry_orientation: {
            let t = Quat::from_rotation_z(lead.facing().to_radians()) * Vec3::Y;
            [t.x, t.y, t.z]
        },
        groups: Some(world.saved_hostility_rows()),
        journal_active,
        journal_completed,
        journal_bare,
        // Every group of the journal's PlotGroups, in its order (the GROU list, 0x408D: `Journal::WriteToSave`
        // 0x006ED770 writes each of +0xA0, the loop at 0x006EE182 to 0x006EE23B, an unset Priority as its 0xFFFF).
        journal_groups: journal
            .groups
            .iter()
            .map(|g| SavedJournalGroup {
                resref: g.resref.clone(),
                priority: g.priority,
                open_in_current: g.open_in_current,
                open_in_completed: g.open_in_completed,
            })
            .collect(),
        // Every action of the list in its order (`ArmyControl::WriteToSave` 0x006FCAE0).
        plot_actions: actions.saved_army_infos(),
        plot_actions_enabled: actions.enabled,
        plot_actions_set: actions.set,
        plot_destinations: journal.destinations.clone(),
        journal_marked: journal.active_quest.clone(),
        // The journal's story text (+0x1A4), written as 0x407F by `Journal::WriteToSave` (0x006ED770: `LEA
        // EAX,[ESI+0x1a4] / PUSH 0x407f / CALL 0x00630810` at 0x006EE249-0x006EE257), the current one, before the
        // marked resref (0x407E, 0x006EE2B6).
        journal_story_text: Some(journal.story_text),
        // The same call writes the string whole: the text of its own goes with the id.
        journal_story_text_string: journal.story_text_string.clone(),
        journal_conversations: journal.conversations.clone(),
        // The barks are the dialogue's (`capture_any` fills them).
        ambient_dialogs: Vec::new(),
        // WorldMap::WriteToSave (0x00700FE0) from CCModule::WriteToSave (0x005FEC00).
        world_map: world.world_map_for_save(),
    }
}

/// The party's record. Its items, its money, its backpack's size and its recipes are the party's own `Inventory`
/// (`CCParty::WriteToSave` 0x006343A0 reads `this->inventory` alone), whoever the hero is and whether or not the hero
/// is in the pool: `_hero`, which the caller hands, is asked nothing.
pub(super) fn party_of(world: &World, _hero: u32, live: Live<'_>) -> SavedParty {
    let plots = world.ecs().resource::<Plots>();
    let party_id = world.party();
    let (plot_items, backpack) = partition_items_of(world, world.backpack(party_id));
    // The party's own part, as `CCParty::WriteToSave` (0x006343A0) writes it.
    let written = paragon_core::game::party::membership::write_to_save(world);
    SavedParty {
        id: party_id,
        // The active party in its order, then the rest of the pool in the pool's: a load joins them in this order.
        pool: written
            .pool
            .iter()
            .filter_map(|&m| creature_of(world, m, false, live))
            .collect(),
        backpack: Some(backpack),
        plot_items: Some(plot_items),
        money: Some(world.holdings(party_id).map_or(0, |p| p.purse.money)),
        max_items: Some(world.max_slots(party_id)), // CALL 0x007CA82B
        recipes: Some(world.party_recipes().to_vec()),
        selected: written.selected,
        leader: Some(written.leader),
        approval: written
            .approval
            .iter()
            .map(|r| (r.follower as i32, r.approval))
            .collect(),
        approval_desc: written
            .approval
            .iter()
            .filter_map(|r| r.description.map(|d| (r.follower as i32, d)))
            .collect(),
        // A description's own text is not the world's to give: its record holds the string reference alone
        // (`ApprovalRecord::description`). The text a loaded save had is kept by the save's writer, beside the
        // reference it came with, when this record is laid over that save.
        approval_desc_text: Vec::new(),
        picker_gui_status: written.picker_gui_status,
        hold_positions: Some(written.hold_positions),
        run_in_drive_mode: Some(written.run),
        quickbar_locked: Some(written.quickbar_locked),
        auto_level_default: Some(written.auto_level_default),
        backpack_sort: Some(written.backpack_sort),
        quickbar_expand: Some(written.quickbar_expand),
        stored_items: written
            .stored_items
            .iter()
            .map(|&(item, s)| SavedStoredItem {
                item,
                owner: s.owner,
                slot: s.slot,
                weapon_set: s.weapon_set,
            })
            .collect(),
        new_items: written.new_items,
        // Every plot the manager holds, touched or not, save-only ones included (`PlotManager::WriteToSave`
        // 0x0075CE00).
        plots: plots
            .manager
            .write_to_save()
            .into_iter()
            .map(|(guid, words)| SavedPlot { guid, words })
            .collect(),
        // The plot manager's list (PLMR 0x4089, `PlotManager::WriteToSave` 0x0075CE00): the codex's Updated entries
        // (`GetUnreadCodexEntryNames` 0x006F1EE0).
        unread_codex: plots.journal.codex.get_unread_codex_entry_names(),
        seen_lines: Some(written.seen_lines),
    }
}

#[cfg(test)]
mod tests {
    use super::party_of;
    use crate::save::capture::game_record::object_tests::saved_item;
    use crate::save::test_support::{AnyItem, party_area};
    use paragon_core::game::items::saved::{Holding, restore_item};
    use paragon_core::game::party::membership;
    use paragon_core::math::Vec3;
    use paragon_core::scripting::delivery::functions;
    use paragon_core::world::state::object::ObjectType;

    /// `CCParty::WriteToSave` (0x006343A0) writes the party's own `Inventory`: with a hero who is not in the pool, and
    /// so holds a backpack of their own, the record's backpack and its size are still the party object's, never the
    /// hero's.
    #[test]
    fn party_of_writes_the_partys_inventory_with_the_hero_out_of_the_pool() {
        /// The backpack sizes set, each unlike the other and unlike the constructor's 96.
        const HEROS_SLOTS: i32 = 20;
        const PARTYS_SLOTS: i32 = 70;

        let (mut world, area) = party_area();
        let party = world.party();
        let hero = world.add(ObjectType::Creature, "outsider", "outsider", area, Vec3::ZERO);
        assert!(!membership::in_pool(&world, hero));
        let [own, shared] = {
            let mut f = functions(&mut world);
            f.game.tables = &AnyItem;
            [(hero, "gen_im_own"), (party, "gen_im_shared")].map(|(holder, resref)| {
                restore_item(&mut f.game, holder, &saved_item(0, resref, 1), Holding::Pack).unwrap()
            })
        };
        assert_eq!(world.backpack(hero), [own]);
        world.set_max_slots(hero, HEROS_SLOTS);
        world.set_max_slots(party, PARTYS_SLOTS);

        let saved = party_of(&world, hero, &|_, _| None);
        let ids: Vec<Option<u32>> = saved.backpack.unwrap().iter().map(|i| i.id).collect();
        assert_eq!(ids, [Some(shared)]);
        assert_eq!(saved.max_items, Some(PARTYS_SLOTS));
    }
}
