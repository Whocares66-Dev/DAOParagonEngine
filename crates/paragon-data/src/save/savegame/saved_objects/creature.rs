//! Restore a creature's saved state over the object made from its template.

use super::{apply_effects, apply_script_state, restore_item};
use crate::save::savegame::world_restore::RACES_TABLE;
use glam::Quat;
use paragon_core::game::Game;
use paragon_core::game::items::saved::{Holding, position_to_location};
use paragon_core::game::party::membership;
use paragon_core::math::{Vec2, Vec3};
use paragon_core::scripting::commands::Functions;
use paragon_core::world::World;
use paragon_formats::save::{SavedCreature, Stat};

const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const NO_TEAM: i32 = -1;

/// The hero's turn in the scene from its saved quaternion: about z by the angle the loaded creature faces
/// (`paragon_core::world::state::object::place::Place::loaded_facing`, degrees), made radians for Bevy's rotation.
pub fn hero_turn(q: [f32; 4]) -> Quat {
    let facing =
        paragon_core::world::state::object::place::Place::loaded_facing(paragon_core::math::Quat::from_array(q));
    Quat::from_rotation_z(paragon_core::math::angle::degrees_to_radians(facing))
}

/// A party member's quick bars as the stats' load puts them (`paragon_core::gui::quickbar::load_quickbars`,
/// 0x0062C3D0). A creature saved without the party's data (no CPS1) has none.
pub fn restore_quickbars(world: &mut World, id: u32, c: &SavedCreature) {
    if !c.has_quickbar {
        return;
    }
    let slots: Vec<_> = c
        .quickslots
        .iter()
        .map(|q| paragon_core::gui::quickbar::SavedQuickslot {
            ability: q.ability,
            item_tag: q.item_tag.clone(),
            template: q.template.clone(),
            number: q.number,
            bar: q.bar,
        })
        .collect();
    paragon_core::gui::quickbar::load_quickbars(
        world,
        id,
        &slots,
        c.current_quickbar.unwrap_or(0),
        c.quickbar_locked.unwrap_or(false),
        c.auto_level_up.unwrap_or(0),
    );
}

/// A creature's saved state put on its object in the script world: where it is, its states, its
/// variables, abilities, properties, effects and what it wears and carries. No event is raised
/// (the engine's restore of a saved object sends none: the events queued meanwhile are dropped).
/// A pool member's backpack is the party's, restored with the party. The stats' load is
/// `CCCreatureStats::LoadFromStruct`'s call of `CreatureProperties::Load` (CALL 0x0071EDE2), which is handed the flag
/// `+0x7D4 == 1` (`CMP` and `SETZ` at 0x0071EDD0).
///
/// Left of `CCCreature::LoadFromStruct` (0x006BE980), for DAOLib's creature record (`dl_sv_creature`) does not carry
/// them: the ghost and statue bytes (0x4053, 0x4056), CanChangeEquipment (0x404F), ShowAsAllyOnMap (0x4055), the
/// treasure group (0x3F7E), the minimized skill and talent headers (0x4057, 0x4058) and the default sound set (0x4238);
/// the template's stand. The importance (0x3F87, +0xCF8) is kept by the spawn, from the area's saved list.
///
/// The heartbeat interval (0x405B, +0xC98) is read (0x006BF4E5 to 0x006BF508) unless a hero is being imported: the two
/// bytes tested before it (0x006BF4D3, 0x006BF4DC) are the save proxy's +0x180 and +0x181, which only
/// `SaveLoadProxy::ImportHeroFromSave` (0x006D1850) sets (0x006D1960, 0x006D1957) and clears again (0x006D1A3E,
/// 0x006D1A37), so a saved game's load restores it and the creature's HEARTBEAT2 goes on. No import calls this yet.
pub fn apply_creature(f: &mut Functions<'_>, id: u32, c: &SavedCreature) {
    // Every field of the record is named here, so one added to it cannot be forgotten: it will not compile until it is
    // restored below or listed with its reason.
    let SavedCreature {
        plot_giver: _,
        active: _,
        position: _,
        orientation: _,
        interaction_radius: _,
        event_script: _,
        name: _,
        immortal: _,
        plot: _,
        group: _,
        team: _,
        race: _,
        rank: _,
        time_since_death: _,
        body_bag_id: _,
        stealth: _,
        items_scaled: _,
        interactive: _,
        trackable: _,
        follower_substate: _,
        follower_locked: _,
        follower_follow: _,
        heartbeat_interval: _,
        roam_radius: _,
        roam_center: _,
        has_stats: _,
        spells: _,
        talents: _,
        skills: _,
        modal_abilities: _,
        stats: _,
        heroic_stats: _,
        heroic_party_stats: _,
        appearance: _,
        equipment_set: _,
        equipment: _,
        backpack: _,
        plot_items: _,
        effects: _,
        vars: _,
        sound_set: _,
        commands: _,
        current_command: _,
        current_subactions: _,
        tactics: _,
        id: _,               // the caller keys the object
        template: _,         // the caller makes the object from it
        tag: _,              // the caller names the object
        follower_state: _,   // restored by the caller before this, as SetFollowerState's (0x006BEAA1)
        name_strref: _,      // not restored: the name is the template's unless the save has a text
        importance: _,       // the caller's spawn keeps it (the Placed's importance, `Profile::importance`)
        no_perm_death: _,    // with the states below (0x006BF699)
        can_level_up: _,     // not restored: derived from the points (CanLevelUp 0x006ACBC0)
        controllable,        // through ForScript_SetControllable below (0x006BEEA1)
        non_party,           // through AddNonPartyFollower below
        pool_name,           // the area's pool it joins (SetLocation 0x006B6E0B, CCArea::AddPooledObject)
        pool_available,      // the pool reference's available byte (0x405F)
        money: _,            // restored with the personal inventory
        class_ranks,         // each entry through SetClassRank (CALL 0x006BEF48 in 0x006BE980), below
        morph: _,            // the hero's head, embedded by the caller
        portrait: _,         // the hero's portrait camera, read by the portrait screen
        quickslots: _,       // restored with the quick bars (restore_quickbars), once the backpack is back
        has_quickbar: _,     // restored with the quick bars
        current_quickbar: _, // restored with the quick bars
        quickbar_locked: _,  // restored with the quick bars
        auto_level_up: _,    // restored with the quick bars (the party data's, LoadQuickbars 0x0062C3D0)
        module_names: _,     // kept from the file by the capture
        module_overrides: _,
        looping_animation: _, // played by the drawn creature's clips (area_contents.rs, `SavedAnimation`)
    } = c;
    // The load's first step (0x006BE980's head, before the common object read): the first-entry flag (+0xC54) set, so
    // that being put in an area sends the creature no SPAWN again (`CCCreature::SetLocation` 0x006B6BC0); a hero's
    // import alone clears it (the save proxy's +0x180 and +0x181, as for the heartbeat below).
    f.game.world.mark_spawned(id);
    let queued = f.game.world.queue_len();
    // An area's pooled creature rejoins its area's pool, in the order the area's creatures are restored (the exe's
    // SetLocation 0x006B6E0B adds it as it enters). The party's own pool is another thing.
    // LoadFromStruct 0x006BF5E0..: the name (0x405E) ensures the reference, and the byte (0x405F), where the save has
    // one, sets it (its constructor leaves it available); then SetLocation adds it to its area's pool.
    let pool_name = pool_name.as_deref().unwrap_or("");
    if !pool_name.is_empty()
        && !membership::in_pool(f.game.world, id)
        && let Some(area) = f.game.world.place(id).map(|o| o.area)
    {
        f.game.world.ensure_pool_ref(id, pool_name);
        if let Some(available) = *pool_available {
            f.game.world.set_pool_available(id, available);
        }
        f.game.world.add_pooled_object(area, id);
    }
    // SavegameCreatureClassRankList (16464): each class and rank (16465, 16466) handed to `ForScript_SetClassRank`
    // (0x006B6120) in the list's order, over the template's list (`CCCreature::LoadFromStruct` 0x006BE980, 0x006BEEA6
    // to 0x006BEF54).
    for &(class, rank) in class_ranks.as_deref().unwrap_or(&[]) {
        paragon_core::world::creature::setters::set_class_rank(f.game.world, id, class, rank); // CALL 0x006BEF48
    }
    // The saved non-party byte (0x3F97) goes through AddNonPartyFollower (0x006342E0, called from
    // CCCreature::LoadFromStruct 0x006BE980 at 0x006BEB09), after the follower state: a pool member is refused, as the
    // exe refuses it.
    if non_party.unwrap_or(false) {
        paragon_core::game::party::membership::add_non_party_follower(&mut f.game, id); // CALL 0x006BEB09 in 0x006BE980
    }
    restore_fields(&mut f.game, id, c);
    apply_script_state(f.game.world, id, &c.vars, c.event_script.as_deref().unwrap_or(""));
    apply_effects(f.game.world, id, &c.effects, true);
    // SavegameFollowerSubState (0x3F98) through `ForScript_SetFollowerSubState`: kept only where the creature's
    // restored state gave it a follower-map entry.
    paragon_core::game::party::follower_info::for_script_set_follower_sub_state(
        f.game.world,
        id,
        c.follower_substate.unwrap_or(0),
    ); // CALL 0x00632880 at 0x006BEC1B
    // SavegameFollowerLocked (0x3F99), its byte made a bool (`SETNZ` at 0x006BEC47), through
    // `ForScript_SetFollowerLocked`.
    paragon_core::game::party::follower_info::for_script_set_follower_locked(
        f.game.world,
        id,
        c.follower_locked.unwrap_or(false),
    ); // CALL 0x00632950 at 0x006BEC55
    // SavegameFollowerFollow, its byte made a bool (`SETNZ` at 0x006BEC7B), through `ForScript_SetFollowPartyLeader`.
    paragon_core::game::party::follower_info::for_script_set_follow_party_leader(
        f.game.world,
        id,
        c.follower_follow.unwrap_or(false),
    ); // CALL 0x00632A20 at 0x006BEC89
    // SavegameCreatureControllable (0x404A) through `ForScript_SetControllable` (0x006A5F40), read whether the save has
    // the field or not: one saved uncontrollable is deselected as a script's call leaves it.
    paragon_core::game::party::selection::for_script_set_controllable(f.game.world, id, controllable.unwrap_or(false)); // CALL 0x006BEEA1
    // The stats' abilities and modes (`CCCreatureStats::LoadFromStruct` 0x0071EDC0): the save's load fills the list
    // IsModalAbilityActive reads (SavegameCreatureModalAbilityList, through 0x0071DA90(id, 1, 1), quiet: the caller's
    // call at 0x0071DC47 still queues the mode's blend tree, its value 0; DAOLib dev/ABILITIES.md): the upkeep effects
    // restored with the creature do not run their apply script again, so without it a follower's mode is switched on a
    // second time.
    paragon_core::game::abilities::lists::load_from_struct(
        &mut f.game,
        id,
        &c.talents,
        &c.spells,
        &c.skills,
        &c.modal_abilities,
    );
    paragon_core::world::creature::immortal::restore_immortal(f.game.world, id, c.immortal.unwrap_or(false).into());
    // SavegamePlayerSoundSet (16951) through SetSoundSet without the default (the save load 0x006BE980, 0x006BF06C to
    // 0x006BF0A9), where the record has one. SavegameDefaultSoundSet (16952, +0x988) is not carried by the save's
    // record: the default stays the template's.
    let sound_set = c.sound_set.as_deref().unwrap_or("");
    if !sound_set.is_empty() {
        paragon_core::world::creature::set_sound_set::set_sound_set(f.game.world, id, sound_set, false);
    }
    restore_properties(f.game.world, id, c);
    // A death on top and health above 0: dead through the death, as the load's `SetCurrentHealth(0, 1)` makes it.
    paragon_core::world::creature::life::die_if_saved_dead(&mut f.game, id); // 0x006BEBA9
    restore_inventory(&mut f.game, id, c);
    // Its commands and, for a party member, its tactics (the creature's restore, 0x006BE980, after its stats).
    crate::save::savecommand::restore_commands(
        f.game.world,
        id,
        c.current_command.as_ref(),
        &c.commands,
        c.current_subactions.as_deref(),
    );
    paragon_core::game::effects::death::restore_pending_death(f.game.world, id);
    if let Some(t) = &c.tactics {
        crate::save::savecommand::restore_tactics(f.game.world, id, t);
    }
    // `RestoreState` (0x006A8AC0, from `CCArea::RestoreStateOnObjects`): the player's character's items droppable, and
    // the creature's IsHostile cached (`OnGroupChanged` 0x006B8250).
    paragon_core::world::creature::restore_state::restore_state(f.game.world, id);
    f.game.world.truncate_queue(queued);
}

fn restore_fields(game: &mut Game<'_>, id: u32, c: &SavedCreature) {
    let data = game.tables;
    // Its saved Active, which a follower saved ACTIVE or LOCKED_ACTIVE overrides (0x006BEA6D).
    game.world.set_loaded_active(
        id,
        paragon_core::game::party::membership::load_from_struct_active(
            c.active.unwrap_or(false),
            c.follower_state.unwrap_or(0),
        ),
    );
    if let Some(at) = game.world.place_mut(id) {
        at.position = Vec3::from_array(c.position.unwrap_or_default());
        at.load_rotation(paragon_core::math::Quat::from_array(c.orientation.unwrap_or(IDENTITY)));
        if let Some(radius) = c.interaction_radius {
            at.interaction_radius = radius;
        }
    }
    for (key, value) in [
        ("allegiance.group", c.group.unwrap_or(0)),
        ("allegiance.team", c.team.unwrap_or(NO_TEAM)),
        ("creature.profile.rank", c.rank.unwrap_or(0)),
        ("creature.identity.race", c.race.unwrap_or(0)),
        ("protection.plot", c.plot.unwrap_or(false).into()),
        ("map_marker.plot_giver", c.plot_giver.unwrap_or(false).into()),
        ("interaction.interactive", c.interactive.unwrap_or(false).into()),
        ("creature.concealment.trackable", c.trackable.unwrap_or(false).into()),
        ("creature.concealment.stealth_mode", c.stealth.unwrap_or(0)),
        ("creature.gear.active_weapon_set", c.equipment_set.unwrap_or(0)),
    ] {
        game.world
            .set_object_field(id, key, paragon_core::world::state::record::Value::Int(value));
    }
    // The template's read before the record (`CCCreature::Load` 0x006ABDC0: `LoadTemplate`, then `LoadFromStruct`) made
    // the animation base for the template's row (`CCCreature::ReadFields` 0x006C06F0, `CreateAnimBase` at 0x006C0738).
    if let Some(template) = c.template.as_deref().filter(|t| !t.is_empty())
        && let Some(t) = data.object_template(&format!("{template}.utc"))
    {
        paragon_core::world::creature::appearance::create_anim_base(game.world, id, t.appearance);
    }
    // The appearance's row (`CAppearance::LoadFromStruct` 0x0074A890, the type 0x3FC1) and its gore:
    // `CAppearance::SetGore` (0x00747C40) keeps the gore between 0 and 1, and not a number is 1: the FCOM against 1.0
    // is unordered, so the JP at 0x00747C4D is taken.
    if let Some(kind) = c.appearance.kind
        && let Some(m) = game.world.model_state_mut(id)
    {
        m.appearance = kind;
        // Sized before the saved gender is set (`SizeFromAprBase` 0x00748A40 at 0x0074A8F7, `SetGender` at 0x0074A99A
        // below): the height is the gender's the creature had before the load, its template's.
        let data = game.tables;
        paragon_core::world::creature::appearance::size_from_apr_base(game.world, data, id);
    }
    game.world.set_gore(id, c.appearance.gore.unwrap_or(0.0)); // CALL 0x0074A9D1
    if game.world.get(id).is_some() {
        // SavegameCreatureNoPermDeath (0x4060, +0xBD8, the store at 0x006BF699), which the decay reads: stored only
        // where the save's struct has the field (`HasField` and not `IsFieldUnset`, CCCreature.cpp:13541), else the
        // template's stands.
        if let Some(no_perm_death) = c.no_perm_death {
            game.world.set_object_field(
                id,
                "creature.profile.no_permanent_death",
                paragon_core::world::state::record::Value::Int(no_perm_death.into()),
            );
        }
        // The follower's locked flag, sub-state and follow flag (SavegameFollowerLocked, -SubState, -Follow), put back
        // after `set_follower_state` has cleared them (its renewed entry): scripts read them (commands 146 and 400).
        // They go through `ForScript_SetFollowerSubState`, `ForScript_SetFollowerLocked` and
        // `ForScript_SetFollowPartyLeader` (CALL 0x00632880 at 0x006BEC1B, CALL 0x00632950 at 0x006BEC55, CALL
        // 0x00632A20 at 0x006BEC89), after this borrow. The corpse's bag (+0x790) and clock (+0xC88, TimeSinceDeath),
        // which the decay tick goes on adding to.
        if let Some(name) = c.name.as_ref().filter(|n| !n.is_empty())
            && let Some(o) = game.world.get_mut(id)
        {
            o.name.text = Some(name.clone());
        }
        if let Some(cd) = game.world.creature_mut(id) {
            if let Some(bag) = c
                .body_bag_id
                .filter(|&id| id != 0 && id != paragon_core::scripting::value::OBJECT_INVALID)
            {
                cd.corpse.body_bag = Some(bag);
            }
            // TimeSinceDeath (0x4061) under the same test as NoPermDeath's (CCCreature.cpp:13546).
            if let Some(time_since_death) = c.time_since_death {
                cd.decay.dead_ms = f64::from(time_since_death);
            }
            // ItemsScaled (+0xCC4), as the creature's load 0x006BEDE5 restores it (DAOLib dev/ITEMS.md).
            cd.items_scaled = c.items_scaled.unwrap_or(false);
            // `CAppearance::SetGender` (0x0074A890 calls it at 0x0074A99A): 1 to 3 are kept, any other gender is 1.
            if let Some(gender) = c.appearance.gender {
                cd.identity.gender = paragon_core::world::creature::appearance::set_gender(gender); // CALL 0x0074A99A
            }
            if let Some(kind) = c.appearance.kind {
                // 0x0074A8FC: with the type read, the original type is the Appearance column (0x052BEA01) of the races
                // table (table 5) at the appearance's +0x54, else 0 means the type itself (`SetOriginalType`, CALL
                // 0x0074A8F7..0x0074A931). A saved original type (below) replaces it. +0x54 is the creature's race:
                // `CCCreature::SetRacialType` (0x006A7D50) writes the stats' race and `SetUnk54` together, every writer of
                // the race goes through it (the template's Race, the save's 0x404C above, SetCreatureRace), and the save's
                // race is set before the appearance is loaded (CCCreature.cpp:13432-13436 before :13485).
                let from_race = data
                    .m2da_int(RACES_TABLE, "Appearance", cd.identity.race, "")
                    .filter(|&t| t != 0);
                cd.original_appearance = Some(from_race.unwrap_or(kind));
            }
            // SavegameAppearanceOriginalType (16327), the appearance's +0x5A (the writer 0x00748E90, DAOLib
            // dev/SAVE_WRITER.md section H; read back by 0x0074A890 with the type): what SetAppearanceType(-1) goes back
            // to, so a creature saved shapechanged turns back into itself when the shape's effect is removed after a load.
            // A saved 0 is not stored (`JZ` at 0x0074A965).
            if let Some(original) = c.appearance.original.filter(|&t| t != 0) {
                cd.original_appearance = Some(original);
                // A fresh creature has no first model yet. If loaded mid-transformation,
                // the temporary model's narrower capabilities can reject the original
                // when SetAppearanceType(-1) tries to restore it.
                cd.first_appearance.get_or_insert(original);
            }
            // `CAppearance::LoadFromStruct` (0x0074A890): the decapitated byte (0x3FC5).
            cd.decapitated = c.appearance.decapitated.unwrap_or(false);
            // `CAppearance::LoadFromStruct` (0x0074A890): a head-morph name the save holds (0x3FC8) is the
            // appearance's, through `SetMorphName` (0x0074AAF6); an empty one leaves the name it has (the length test
            // at 0x0074AAC8).
            if let Some(morph_name) = c.appearance.morph_name.as_deref().filter(|m| !m.is_empty()) {
                cd.morph_name = paragon_core::animation::character::set_morph_name(morph_name).to_owned();
            }
            // The heartbeat's interval (+0xC98), kept where the struct lacks the field (0x006BF4F3). Its running sum
            // (+0xC9C) is neither saved nor touched here.
            if let Some(interval) = c.heartbeat_interval {
                cd.heartbeat = Some(interval);
            }
            let roam_radius = c.roam_radius.unwrap_or(0.0);
            cd.roam_radius = roam_radius;
            if roam_radius > 0.0 {
                cd.roam = Some(paragon_core::game::commands::Location {
                    area: 0,
                    position: Vec3::from_array(c.roam_center.unwrap_or_default()),
                    facing: 0.0,
                    orientation: None,
                });
            }
        }
    }
}

fn restore_properties(world: &mut World, id: u32, c: &SavedCreature) {
    // The three property lists through `CreatureProperties::Load` (0x00795E30, core's `world::properties::load`): the
    // own (0x3FDE), the heroic (0x3FDF) and the party-wide (0x3FE0), which it reads for the hero only, after its
    // follower state has built the set (DAOLib dev/PROPERTIES.md, dev/SAVES.md). A creature whose save has no stats
    // keeps its template's own ones (core's `stats` none: the template's Combatant flag).
    let elements = |stats: &[Stat]| -> Vec<paragon_core::world::properties::property::SavedProperty> {
        stats
            .iter()
            .map(|s| paragon_core::world::properties::property::SavedProperty {
                index: s.property,
                base: s.base.unwrap_or(0.0),
                modifier: s.modifier.unwrap_or(0.0),
                current: s.current,
                regen: s.regen,
                combat_regen: s.combat_regen,
            })
            .collect()
    };
    let own = if c.has_stats { elements(&c.stats) } else { Vec::new() };
    paragon_core::world::properties::save::load(
        world,
        id,
        &own,
        &elements(&c.heroic_stats),
        &elements(&c.heroic_party_stats),
    ); // CALL 0x0071EDE2
    // The saved modifiers hold the unconditional passives and not the conditional ones; the equipment's on-equips
    // below put those on for the hands (#303).
    if c.has_stats {
        paragon_core::game::abilities::passives::properties_loaded(world, id);
        // The level-up flag (+0xB84) from the points the stats brought, as the restore's UpdateCanLevelUp does
        // (0x006BE980).
        paragon_core::world::properties::update_can_level_up(world, id);
    }
}

fn restore_inventory(game: &mut Game<'_>, id: u32, c: &SavedCreature) {
    for item in c.equipment.as_deref().unwrap_or(&[]) {
        // `SlotItemLocation::PositionToLocation` (0x00797420): the Position's x and y truncated to the slot and the
        // weapon set.
        let [x, y, _] = item.position.unwrap_or_default();
        let (slot, set) = position_to_location(Vec2::new(x, y)); // 0x00797420
        restore_item(game, id, item, Holding::Slot { slot, set });
    }
    // Made ammunition is never saved: the equipment's adds make it again.
    paragon_core::game::items::make_ammo(game, id);
    // `CAppearance::LoadFromStruct` (0x0074A890, reached at 0x006BF007 after the equipment's load at 0x006BEF69): the
    // saved heraldry list (0x3FC6) over what the equips wrote.
    if let Some(cd) = game.world.creature_mut(id) {
        let heraldry: Vec<u8> = c
            .appearance
            .heraldry
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|&h| h as u8)
            .collect(); // GetListElementByte: one byte
        cd.slot_looks.load_from_struct(&heraldry);
    }
    if !membership::in_pool(game.world, id) && id != game.world.hero() {
        if let Some(held) = game.world.holdings_mut(id) {
            held.purse.money = c.money.unwrap_or(0);
        }
        for item in c
            .backpack
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .chain(c.plot_items.as_deref().unwrap_or(&[]))
        {
            restore_item(game, id, item, Holding::Pack);
        }
    }
}
