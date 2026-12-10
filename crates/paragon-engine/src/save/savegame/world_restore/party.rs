use crate::save::savegame::saved_objects::{apply_creature, item_of, restore_quickbars};
use bevy::prelude::*;
use paragon_assets::save::{Save, SavedCreature, SavedParty};
use paragon_core::conversation::state::ConversationState;
use paragon_core::game::{combat::CreatureData, items::ItemData, party::PartyData};
use paragon_core::gui::Interface;
use paragon_core::scripting::commands::Functions;
use paragon_core::world::World;
use paragon_core::world::plots::saves::load_plots_from_save;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;

/// The player's map settings from the save's PlayerChar (`CCPlayer::LoadFromSavegame` 0x0069DBB0): with its MapZoom
/// (16295, `HasField` at 0x0069DC4C, 0x0069DC53 not taken) the zoom is set (0x0069DC81) and the legend from 16296 read
/// as a byte, any but 0 true (`setnz` at 0x0069DCAB, set at 0x0069DCB1). PLYR's template (54) holds both, so a save of
/// the original always has them; one of Paragon's own from before carries a new party's, which the load's own
/// `CreateParty` (0x0069D200) left.
fn restore_map_settings(interface: &mut Interface, save: &Save) {
    interface.map_zoom = save.map_zoom;
    interface.legend_visible = save.map_legend;
}

/// Step 0xA: the party object made under its saved id (`CreateParty`), empty: each creature the load reads joins it by
/// its saved state, the hero first.
pub(super) fn make_party(world: &mut World, save: &Save) {
    let party = world.party();
    world.rekey(party, save.party.id);
    paragon_core::game::party::membership::empty_for_load(world);
}

/// Step 0xB, `CCPlayer::LoadFromSavegame` (0x0069DBB0): the hero under its saved id, its head, its saved creature over
/// it (with the scripts: its equipment delivers EQUIP at once to its script, 0x00797D10 -> 0x006C16E0, and
/// player_core's handler puts a worn item set's bonus on it, #422), and the map settings.
pub(super) fn read_hero(
    world: &mut World,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    cache: &crate::scripting::ScriptCache,
    save: &Save,
) {
    world
        .ecs_mut()
        .get_resource_or_init::<crate::creature::character::HeroMorphs>()
        .embed_morph(save.hero.morph.clone());
    let hero = world.hero();
    world.rekey(hero, save.hero.id);
    let hero = world.hero();
    crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        restore_hero(f, hero, &save.hero);
    });
    restore_map_settings(&mut world.ecs_mut().resource_mut::<Interface>(), save);
}

/// Step 0x10, `CCParty::Load` (0x00637D50): the lines seen, the pool's creatures, the leader with the selection kept
/// aside, the plots (with the codex unlocked from them), the inventory and the quick bars, the approvals, the party's
/// settings and names.
pub(super) fn read_party(
    world: &mut World,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    cache: &crate::scripting::ScriptCache,
    save: &Save,
) {
    world
        .ecs_mut()
        .resource_mut::<ConversationState>()
        .lines_spoken
        .extend(save.party.seen_lines.iter().copied());
    let (hero, party) = (world.hero(), world.party());
    crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
        let h = &save.hero;
        // The pool: each member where it was, in the party or out of it.
        let mut barred = Vec::with_capacity(save.party.pool.len() + 1);
        barred.push((hero, h));
        for m in &save.party.pool {
            let tag = if m.tag.is_empty() { &m.template } else { &m.tag };
            let id = f.game.world.add_as(
                Some(m.id),
                ObjectType::Creature,
                tag,
                &m.template,
                paragon_core::scripting::value::OBJECT_INVALID,
                paragon_core::math::Vec3::from_array(m.position),
            );
            let utc = format!("{}.utc", m.template);
            let template = paragon_data::templates::template_script(install, &utc);
            // CCObject's part of the template's read (`CCObject::ReadFields` 0x0069AAD0, from `CCCreature::ReadFields`
            // 0x006C06F0 in the template's load before the save's struct): GroupId, TeamId, Plot, Immortal, the name.
            paragon_data::fields::with_template_fields(install, &utc, &mut |s| {
                paragon_core::world::state::object::saved::read_fields(f.game.world, id, s);
            });
            // The template load's sound set (0x006C06F0), the save's laid over it by `apply_creature`.
            if let Some(template) = &template {
                paragon_core::world::creature::set_sound_set::load_sound_set(f.game.world, id, &template.sound_set);
            }
            if let Some(template) = template
                && let Some(s) = f.game.world.script_state_mut(id)
            {
                s.script = template.script;
                s.locals = template.locals;
                for (key, v) in template.state {
                    f.game
                        .world
                        .set_object_field(id, key, paragon_core::world::state::record::Value::Int(v));
                }
                // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at
                // 0x00748CB9), the save's laid over it by `apply_creature`, and its perception range
                // (`CCCreatureStats::LoadFromTemplate` 0x0071F520), which no save holds.
                let ecs = f.game.world.ecs_mut();
                if let Some(entity) = ecs.resource::<Objects>().entity(id) {
                    if let Some(mut c) = ecs.get_mut::<CreatureData>(entity) {
                        c.morph_name =
                            paragon_core::animation::character::set_morph_name(&template.head_morph).to_owned();
                        if let Some(range) = template.perception_range {
                            c.perception.set_range(range);
                        }
                    }
                    if let Some(mut o) = ecs.get_mut::<Object>(entity) {
                        paragon_core::world::area::load_template_dialog(&mut o, &template.dialog);
                    }
                }
            }
            // Joining the pool first, so that its items go where a pool member's go.
            // The state as saved (SavegamePartyMembers); a record without one is the camp's, AVAILABLE.
            let state = if m.follower_state == 0 { 2 } else { m.follower_state };
            paragon_core::game::party::membership::set_follower_state(f.game.world, id, state);
            apply_creature(f, id, m);
            // The end of the member's `CCCreature::Load` (0x006ABDC0, from `CCParty::Load` at 0x00637E8E): `OnCreated`
            // (0x006C2010, slot 0x1D8 at 0x006AC060), its melee rings built among the rest (#589).
            paragon_core::world::creature::model_loaded::on_created(&mut f.game, id);
            barred.push((id, m));
        }
        // The leader, as the party's read sets it (`ForScript_SetPartyLeader` called at 0x00637EDD; a leader the world
        // lacks is no change, the field's default being the current leader, 0x00637ED3). The selection
        // (`controlledIdAcrossLoad`, +0x208, -1 where the save has none) is kept aside until the party is placed
        // (core's `save::game_load`).
        let leader = if f.game.world.get(save.party.leader).is_some() {
            save.party.leader
        } else {
            f.game.world.ecs().resource::<PartyData>().leader
        };
        paragon_core::game::party::selection::restore_selected(
            f.game.world,
            paragon_core::scripting::value::OBJECT_INVALID,
            leader,
        );
        restore_plots(f, &save.party);
        restore_inventory(f, party, &save.party);
        // The quick bars, once the backpack their items are used from is back.
        for (id, c) in barred {
            restore_quickbars(f.game.world, id, c);
        }
        // The approvals (PRTY's APRV list), after the pool is placed: the follower's state in the world is the one
        // copy.
        let approvals: Vec<paragon_core::game::party::approval::ApprovalRecord> = save
            .party
            .approval
            .iter()
            .map(|&(id, level)| paragon_core::game::party::approval::ApprovalRecord {
                follower: id as u32,
                approval: level,
                description: save.party.approval_desc.iter().find(|d| d.0 == id).map(|d| d.1),
            })
            .collect();
        paragon_core::game::party::approval::restore_approval(f.game.world, &approvals);
        super::restore_party_settings(f.game.world, &save.party);
        // The party's names (`CCParty::SetHero` 0x00630240): refreshed here after the hero's saved stats are restored
        // so the hero's first name and surname (`LastName` in `background_defaults.gda`) resolve properly (DAOLib #328).
        paragon_core::game::party::names::set_hero(f.game.world, f.game.tables(), hero);
        // The party's tracking is not saved (party +0x414/+0x428/+0x42C): a load recomputes it through the restore's
        // own path. Each creature's restore (0x006BE980) calls SetFollowerState at 0x006BEAA1, and states 1 and 7 reach
        // 0x00637560, whose call at 0x006377AD recomputes; each ability is then re-added by AddAbility (0x0071EAC0),
        // whose call at 0x0071EB7F recomputes (DAOLib dev/COMBAT.md, "When 0x00631F30 runs", COMBAT.md:114 on,
        // f437faf). Paragon restores members and abilities directly, so the one refresh comes here, after both.
        paragon_core::game::combat::perception::refresh_survival(f.game.world, f.game.tables());
        // Before the window's log is up (a load at start): said on the console.
        for line in f.game.take_printed() {
            eprintln!("load: {line}");
        }
    });
}

fn restore_plots(f: &mut Functions<'_>, party: &SavedParty) {
    let plots: Vec<_> = party.plots.iter().map(|p| (p.guid.clone(), p.words)).collect();
    load_plots_from_save(&mut f.game, &plots, &party.unread_codex);
}

/// The hero's saved creature laid over the hero: its follower state, its record, its event script.
fn restore_hero(f: &mut Functions<'_>, hero: u32, h: &SavedCreature) {
    // The hero's follower state as saved (SavegamePartyMembers 16203, as any creature's: each creature's restore
    // calls SetFollowerState at 0x006BEAA1): UNAVAILABLE keeps it out of the active party, as Fort Drakon's rescue
    // and the Fade leave it (#240). A save without one leaves it outside the pool, which its `RestoreState`
    // (0x006A8AC0) then joins ACTIVE.
    let state = match h.follower_state {
        0 => paragon_core::game::party::membership::ACTIVE,
        saved => saved,
    };
    paragon_core::game::party::membership::set_follower_state(f.game.world, hero, state);
    // Its active flag as saved, as any object's (`apply_creature`; the common object read 0x00698ED0, CCObject slot
    // 34, reads `SavegameObjectActive` 16201 for every kind, the hero's CRP1 too: DAOLib dev/SAVES.md): a hero the
    // area put out of play, the city gates' reserve standing in for it (#297), stays out after a load, unless it was
    // saved ACTIVE or LOCKED_ACTIVE, which the creature's read puts back in play (`load_from_struct_active`,
    // 0x006BEA6D).
    apply_creature(f, hero, h);
    if !h.event_script.is_empty()
        && let Some(o) = f.game.world.script_state_mut(hero)
    {
        o.script.clone_from(&h.event_script);
    }
    // The end of the hero's `CCCreature::Load` (0x006ABDC0, from `LoadCreatureFromTemplate` at 0x0069D834) over the
    // saved record: `OnCreated` (0x006C2010, slot 0x1D8 at 0x006AC060), its melee rings built for the appearance the
    // record gave it, its drawn weapons and statue byte given again, a dead hero's marker (#589).
    paragon_core::world::creature::model_loaded::on_created(&mut f.game, hero);
}

/// The party's inventory (`Inventory::Load` 0x00740790, the inventory's slot 0x70), handed to core's `inventory_load`:
/// the backpack, the plot items, the purse and the recipes.
fn restore_inventory(f: &mut Functions<'_>, party: u32, saved: &SavedParty) {
    let backpack: Vec<_> = saved.backpack.iter().map(item_of).collect();
    let plot_items: Vec<_> = saved.plot_items.iter().map(item_of).collect();
    // DAOLib's record does not say whether the recipe list was there; each caller loads into a new party, whose list is
    // empty (`World::create_party`), so a list read as present leaves what an absent one would.
    paragon_core::game::items::saved::inventory_load(
        &mut f.game,
        party,
        &paragon_core::game::items::saved::SavedInventory {
            money: saved.money,
            max_items: saved.max_items,
            recipes: Some(&saved.recipes),
            backpack: &backpack,
            plot_items: &plot_items,
        },
    );
}

/// A saved hero put in creation's place (`CCPlayer::CreateHeroFromChargen` 0x0069DF10, core's
/// `create_hero_from_chargen`): its template (the record's resref, `CreateHero` 0x0069D910) and its record laid over a
/// new hero, and for the whole import the save's party (`CCParty::LoadFromSave` 0x0062F320: the plot manager, its
/// unread codex list with it, and the inventory). Answers whether the hero was put in place.
#[cfg(feature = "gui")]
pub fn import_hero(
    world: &mut World,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &Save,
    appearance_only: bool,
) -> bool {
    // A save read has the hero's record (`paragon_data::savegame` refuses one without SavegamePlayerCharChar); its
    // party list (16003, `GetPartyListStruct` 0x00642F60) it may lack.
    let saved = paragon_core::game_modes::chargen::cc_player::SavedHero {
        has_hero: true,
        has_party: save.has_party,
    };
    let cache = crate::scripting::ScriptCache::default();
    let load_hero = |w: &mut World, hero: u32| {
        // The record's template (`CreateHero` 0x0069D910 with the record), empty included.
        let template = paragon_core::game::party::player::hero_template(Some(&save.hero.template));
        if !crate::scripting::hero_template_script(w, install, hero, &template) {
            return false;
        }
        crate::scripting::with_world_functions(w, install, &cache, Some(talks), |f| {
            restore_hero(f, hero, &save.hero);
        });
        true
    };
    let load_party = |w: &mut World| {
        crate::scripting::install_data::with_install_data(w, install, |f| {
            restore_plots(f, &save.party);
        });
        let party = w.party();
        crate::scripting::with_world_functions(w, install, &cache, Some(talks), |f| {
            restore_inventory(f, party, &save.party);
        });
    };
    paragon_core::game_modes::chargen::cc_player::create_hero_from_chargen(
        world,
        saved,
        appearance_only,
        load_hero,
        load_party,
    )
}

/// The party's own settings, its stored items and its newly acquired items, as `CCParty::Load` (0x00637D50) reads them
/// once the pool and the backpack are back.
pub(crate) fn restore_party_settings(world: &mut World, p: &paragon_assets::save::SavedParty) {
    let ecs = world.ecs_mut();
    ecs.resource_mut::<Interface>().party_picker = p.picker_gui_status;
    let party = ecs.resource_mut::<PartyData>().into_inner();
    // The party's settings as `CCParty::Load` (0x00637D50) reads them after the lines seen: AutoLevelDefault (16291),
    // QuickbarLocked (16292), HoldPositions (16293), RunInDriveMode (16294), QuickbarExpandValue (16310), the picker's
    // status (above) and the backpack's sort (16299); then the stored items (16288, the map at +0x434 keyed by item)
    // and the newly acquired items (16290: each item of that id, wherever it is, gets NewlyAcquired, +0x620).
    // Each flag only where the save has its field (a HasField gate before each: 0x00637FFE for AutoLevelDefault,
    // QuickbarLocked and HoldPositions, 0x006380DF for RunInDriveMode); else the party's value stays.
    if let Some(v) = p.auto_level_default {
        party.auto_level_default = v;
    }
    if let Some(v) = p.quickbar_locked {
        party.quickbar_locked = v;
    }
    if let Some(v) = p.hold_positions {
        party.hold = v;
    }
    if let Some(v) = p.run_in_drive_mode {
        party.run = v;
    }
    // `CCParty::Load` (0x00637D50) sets the quickbar's expand value only where the save has the field set (`HasField`
    // and not `IsFieldUnset` of 0x3FB6) and the backpack's sort mode only where its field is not unset (0x3FAB), else
    // the party keeps what it has. The record carries neither field's presence, so both are assigned: the same result,
    // since a load reads into a party just made, whose values are the 0 an absent field gives here.
    party.quickbar_expand = p.quickbar_expand;
    party.backpack_sort = p.backpack_sort;
    for s in &p.stored_items {
        let at = paragon_core::game::party::stored_items::StoredItem {
            owner: s.owner,
            slot: s.slot,
            weapon_set: s.weapon_set,
        };
        party.stored_items.insert(s.item, at);
    }
    for &id in &p.new_items {
        if let Some(entity) = ecs.resource::<Objects>().entity(id)
            && let Some(mut item) = ecs.get_mut::<ItemData>(entity)
        {
            item.newly_acquired = true;
        }
    }
}
