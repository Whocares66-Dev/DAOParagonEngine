use super::{QUICKSLOTS, QuickSlot, Quickbar, rebuild_movie_quick_slots, update_quickbar_usable};
use crate::game::Game;
use crate::game::combat::is_creature;
use crate::gui::tutorials::send_training_event;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::abi_base;
use crate::world::World;

/// script.ldf's `EVENT_TYPE_TRAINING_QUICKSLOT` (0x428): the training step that waits for a quickslot set (0x0071F3A6).
const TRAINING_QUICKSLOT: i32 = 0x428;

/// Whether a creature has the party's per-member data (`CCCreatureStats`+0x1B4: its quickbars, and what
/// IsAbilityAvailable asks for): the party data is the quickbars here, made by [`ensure_party_data`] where a creature
/// joins the pool and dropped where it leaves ([`crate::game::party::item_abilities::on_leave_pool`]), so a creature in
/// the pool without it is one whose join did not run (a test's).
pub(crate) fn has_party_data(world: &World, o: u32) -> bool {
    is_creature(world, o) && world.interface().quickbars.contains_key(&o)
}

/// `CCCreatureStats::EnsurePartyData` (0x0071CCD0, the CALL in `CCParty::AddToPool` at 0x0063A11C): a creature with no
/// party data is given it, the constructor's (0x0062E4D0, [`Quickbar::default`]: dirty, so the first rebuild runs); one
/// that has it (the pointer at +0x1B4 not null, 0x0071CD0C) is left as it is. Nothing for anything but a creature. The
/// instances the exe seeds from the creature's four ability lists (`AddOrUpdateInstance`, 0x0062D760) are not a list
/// here: a creature's own ability has its instance whatever the bars did, and the item abilities' are the party's
/// `item_abilities`, made by the pack ([`crate::game::party::item_abilities`]) and the rebuild
/// ([`rebuild_movie_quick_slots`]). The creature's heroic properties are made with it (`LoadHeroicDefinitions`,
/// 0x007966D0).
pub(crate) fn ensure_party_data(world: &mut World, o: u32) {
    if is_creature(world, o) && !world.interface().quickbars.contains_key(&o) {
        world.interface_mut().quickbars.insert(o, Default::default());
        // Its heroic properties made with the party data (`LoadHeroicDefinitions` 0x007966D0, the CALL at 0x0071CE34).
        if let Some(c) = world.properties_mut(o) {
            c.load_heroic_definitions();
        }
    }
}

/// SetQuickslot's rule (CCCreatureStats 0x0071F230), the script command's (748, 0x0066B690, which passes no template),
/// the interface's (`GUI.SelectedChar.SetQuickslot`, CCCreature::HandleMessage(SetQuickslotMessage) 0x006A74B0, reached
/// from `GameModeExplore::HandleMessage_SetQuickslotMessage` 0x0070BE30, which passes the message's template) alike. In
/// the exe's order, for a creature with party data (0x0071F278):
/// 1. ability 0 empties `slot` (`ClearQuickslot` 0x0062C0F0) and nothing more (0x0071F287);
/// 2. given a tag and no template, the item of the ability and tag is found in the creature's backpack
///    (`CCCreature::FindAbilityItem` 0x006A6400) and its template is the slot's (0x0071F2C0); none found, the slot is
///    not set (0x0071F2E5). A given template is taken as it is, whether or not an item is held;
/// 3. a passive ability (abi_base UseType 3) is refused (0x0071F30C);
/// 4. `slot` -1 is the first free: nothing if the current bar holds the ability for the tag (`HasQuickslotFor`
///    0x0062ACA0, 0x0071F334), else `NextFreeQuickslot` 0x0062AD80 from 9 for a skill (AbilityType 3) and 0 for any
///    other;
/// 5. a slot above 49 is refused (0x0071F363);
/// 6. given a tag, the tutorial control hears event 0x428 (0x0071F3A6), before the slot changes;
/// 7. the slot holds `ability` and the tag as given and the template lower-cased (0x0071F458..0x0071F46F), a record
///    already in the slot keeping its reason and changed mark (0x0071F3EE), a new one the constructor's (0x00629FD0,
///    marked changed), and the bar is to be rebuilt (0x0071F47C);
/// 8. the ability it held before, an item ability (type 4) the creature has no source for any more, is let go of
///    (0x0071F4A5, `RemoveAbility(ability, 4, tag, 2)`, [`drop_item_ability`]).
pub fn set_quickslot(f: &mut Game<'_>, o: u32, slot: i32, ability: i32, tag: &str, template: &str) {
    if !has_party_data(f.world, o) {
        return;
    }
    if ability == 0 {
        // 0x0062C0F0: a slot below 50 only; none above it holds anything.
        let bar = f.world.interface_mut().quickbars.entry(o).or_default();
        let current = bar.current;
        bar.slots.remove(&(current, slot));
        return;
    }
    // The item the slot is used from: the pack's, found by its ability and tag (`FindAbilityItem` 0x006A6400: the first
    // item of the ability whose tag matches without case, else the first item of the ability), for its template.
    let item = if tag.is_empty() {
        OBJECT_INVALID
    } else {
        crate::game::combat::ability::find_ability_item(f.world, o, ability, tag, false).unwrap_or(OBJECT_INVALID)
    };
    let template = if !tag.is_empty() && template.is_empty() {
        // 0x0071F296: no template given, so the found item's (0x0071F2C0); none, nothing (0x0071F2D7).
        match f.world.get(item).map(|i| i.resref.clone()) {
            Some(resref) if !resref.is_empty() => resref,
            _ => return,
        }
    } else {
        template.to_owned()
    };
    // abi_base's UseType 3 (passive) is refused; AbilityType 3 (a skill) is put from slot 9.
    let data = f.tables;
    let (passive, skill) = (
        abi_base::use_type(data, ability).unwrap_or(0) == 3,
        abi_base::ability_type(data, ability).unwrap_or(0) == 3,
    );
    if passive {
        return;
    }
    let bar = f.world.interface_mut().quickbars.entry(o).or_default();
    let current = bar.current;
    let slot = if slot == -1 {
        // Nothing if the bar holds the ability (for that item's tag) already, else the first free slot.
        if bar.has_quickslot_for(ability, tag) {
            return;
        }
        let from = if skill { 9 } else { 0 };
        // `NextFreeQuickslot` (0x0062AD80, 0x0062ADDE): an empty bar answers max(from, 1), so slot 0 is only reached
        // when the bar holds keys above it.
        let from = if bar.current_slots().next().is_some() {
            from
        } else {
            from.max(1)
        };
        match (from..QUICKSLOTS).find(|s| !bar.slots.contains_key(&(current, *s))) {
            Some(s) => s,
            None => return,
        }
    } else if slot as u32 >= QUICKSLOTS as u32 {
        return;
    } else {
        slot
    };
    if !tag.is_empty() {
        send_training_event(f, TRAINING_QUICKSLOT, 0);
    }
    let Some(bar) = f.world.interface_mut().quickbars.get_mut(&o) else {
        return;
    };
    // The slot's record (`MapFindValue` 0x005D0AB0): one there is reused, its ability and tag kept for the end
    // (0x0071F3EE) and its reason and mark (+0x64, +0x68) left as they are; else a new one, the constructor's
    // (0x00629FD0), is put in.
    let key = (current, slot);
    let before = bar.slots.get(&key).map(|r| (r.ability, r.tag.clone()));
    let record = bar.slots.entry(key).or_insert_with(|| QuickSlot::ability(ability));
    // The slot keeps the ability, the tag as given (the entry's string is the argument, 0x0071F458), which
    // `has_quickslot_for` compares exactly, and the template lower-cased whatever the tag (`CResRef::CopyLowered`
    // 0x00A2A090 at 0x0071F46F).
    record.ability = ability;
    record.tag = tag.to_owned();
    record.template = template.to_ascii_lowercase();
    // 0x0071F47C: the bar is to be rebuilt.
    bar.dirty = true;
    if let Some((ability, tag)) = before.filter(|(a, _)| *a != 0) {
        drop_item_ability(f, o, ability, &tag);
    }
}

/// `CCCreature::HandleMessage_SetQuickslotMessage` (0x006A74B0), the creature's SetQuickslotMessage (the interface's
/// `GUI.SelectedChar.SetQuickslot`, by `GameModeExplore::HandleMessage_SetQuickslotMessage` 0x0070BE30): SetQuickslot's
/// rule ([`set_quickslot`], 0x006A74F3) with the message's slot (+8), ability (+0xC), tag (+0x10) and template (+0x2C),
/// then the bar's rebuild (`RebuildQuickbar` 0x00719AB0 at 0x006A7501, [`rebuild_movie_quick_slots`]) and one step of
/// its usable marks (`UpdateQuickbarUsable` 0x0071D4A0 at 0x006A750F, [`update_quickbar_usable`]), whether or not the
/// slot was set. The message is always handled (`MOV AL,1` at 0x006A7515).
pub fn handle_message_set_quickslot_message(
    game: &mut Game<'_>,
    o: u32,
    slot: i32,
    ability: i32,
    tag: &str,
    template: &str,
) {
    set_quickslot(game, o, slot, ability, tag, template);
    rebuild_movie_quick_slots(game, o);
    update_quickbar_usable(game, o);
}

/// `GameModeExplore::HandleMessage_SetQuickslotMessage` (0x0070BE30), the explore mode's SetQuickslotMessage (the
/// interface's `GUI.SelectedChar.SetQuickslot`): the message's creature (+4) is looked up (`GetCreatureById` 0x005D58C0
/// at 0x0070BE3F, an object of that id whose type is creature) and, found, handed the message
/// ([`handle_message_set_quickslot_message`], 0x006A74B0 at 0x0070BE4B); an id that is no creature does nothing, not
/// even the bar's rebuild (the JZ at 0x0070BE46). The message is always handled (`MOV AL,1` at 0x0070BE50): the answer
/// is true.
pub fn game_mode_explore_handle_message_set_quickslot_message(
    game: &mut Game<'_>,
    o: u32,
    slot: i32,
    ability: i32,
    tag: &str,
    template: &str,
) -> bool {
    if is_creature(game.world, o) {
        handle_message_set_quickslot_message(game, o, slot, ability, tag, template);
    }
    true
}

/// `CCCreature::HandleMessage_SwitchWeaponSetMessage` (0x006AB380), the quickbar's swap (the movie's
/// `GUI.SelectedChar.SwitchWeaponSet`): where the command the creature is doing (`GetCurrentCommandType` 0x0073C600, 0
/// for none) is an attack ([`crate::game::commands::ATTACK`], 0x006AB388) or an ability
/// ([`crate::game::commands::USE_ABILITY`], 0x006AB38D), its commands are cleared the hard way (`ClearAllCommands(1,
/// 0)` 0x0073C930 at 0x006AB398: a static one stays); then the next weapon set (`ForScript_SwitchWeaponSet(-1)`
/// 0x006A8FA0 at 0x006AB3A1, `PUSH -0x1` at 0x006AB39D), and one step of the quickbar's usable marks
/// (`UpdateQuickbarUsable` 0x0071D4A0 at 0x006AB3B3). The message is always handled (`MOV AL,1` at 0x006AB3B8).
pub fn handle_message_switch_weapon_set_message(f: &mut Game<'_>, o: u32) {
    let was_drawn = f.world.creature(o).is_some_and(|c| c.combat.weapons_drawn());
    let in_combat = f.world.creature(o).is_some_and(|c| c.combat.state().is_in_combat());
    let current = crate::game::commands::current_command_type(f.world, o);
    let drawing = current == crate::game::commands::SHEATHING
        && f.world
            .orders(o)
            .and_then(|ord| ord.current.as_ref())
            .is_some_and(|c| c.int(0) != 0);
    let wants_drawn = was_drawn || drawing || in_combat;
    if matches!(
        current,
        crate::game::commands::ATTACK | crate::game::commands::USE_ABILITY
    ) || drawing
        || (in_combat && current == crate::game::commands::WAIT)
    {
        let tables = f.tables;
        f.world.clear_all_commands_hard(tables, o);
    }
    crate::game::items::switch_weapon_set(f, o, -1);
    update_quickbar_usable(f, o);
    // When weapons were drawn or the creature is in combat, immediately draw the newly swapped set (matching
    // `Commands::SwitchWeaponSetsStart` 0x00743570 and `EnterCombat` 0x006ABA40) rather than leaving the creature
    // unarmed in `combat_sheathed` until the next tactics/heartbeat tick or click.
    if wants_drawn && f.world.creature(o).is_some_and(|c| !c.combat.weapons_drawn()) {
        let busy = crate::game::commands::current_command_type(f.world, o) != 0;
        let moving = f.tables.controller_motion(f.world, o).map_or_else(
            || {
                f.world.moving(o)
                    || f.world
                        .creature(o)
                        .is_some_and(crate::game::combat::CreatureData::is_moving)
            },
            |state| state != crate::ai::movement::Motion::Idle,
        );
        if moving {
            f.world.push_combat_body(
                o,
                crate::game::combat::combat_state::BodyChange::Overlay {
                    row: crate::game::combat::combat_state::OVERLAY_DRAW,
                    unless: [
                        crate::game::combat::combat_state::ENTER,
                        crate::game::combat::combat_state::OVERLAY_SHEATHE,
                    ],
                },
            );
        } else if !busy {
            f.world.add_command(
                o,
                crate::game::commands::CommandData {
                    kind: crate::game::commands::SHEATHING,
                    ints: vec![1, 0],
                    silent: true,
                    ..Default::default()
                },
            );
        }
        f.world.clear_controlled_tactics_poke(o);
    }
}

/// What `SetQuickslot` does with the ability a slot held (0x0071F480..0x0071F4B1): an item ability (`GetAbilityType`
/// 0x00719990, abi_base AbilityType 4) with no source left (`HasAbilitySource` 0x0071C0A0) goes through
/// `RemoveAbility(ability, 4, tag, 2)` (0x0071EF00): the creature's type-4 vector keeps the ability and only its
/// instance for the tag is let go of ([`crate::game::abilities::giving`]).
fn drop_item_ability(f: &mut Game<'_>, o: u32, ability: i32, tag: &str) {
    let data = f.tables;
    if abi_base::ability_type(data, ability).unwrap_or(0) != crate::game::combat::ability::ITEM_TYPE
        || crate::game::party::item_abilities::has_ability_source(f.world, o, ability, tag, None)
    {
        return;
    }
    let kind = crate::game::abilities::held::AbilityType::Item;
    crate::game::abilities::giving::remove_ability(
        f,
        o,
        ability,
        kind,
        tag,
        crate::game::abilities::giving::Removal::KeepAbility,
    );
}

/// A creature's quickbars, where it has them (`has_party_data`).
pub(crate) fn party_quickbar(world: &mut World, o: u32) -> Option<&mut Quickbar> {
    if !has_party_data(world, o) {
        return None;
    }
    world.interface_mut().quickbars.get_mut(&o)
}

/// `CreatureAbilities::RemoveQuickslotsFor` (0x0062BFA0), which `CreatureAbilities::RemoveAbility` (0x0062CF60) runs
/// for an ability lost: in the creature's CURRENT bar (+0x1B0) only, each slot whose instance is `ability` (and, given
/// a tag, an item ability of that tag) is emptied. A creature without party data has no bars to clear.
pub fn remove_quickslots_for(world: &mut World, o: u32, ability: i32, tag: Option<&str>) {
    let Some(bar) = party_quickbar(world, o) else { return };
    let current = bar.current;
    bar.slots
        .retain(|&(b, _), s| b != current || s.ability != ability || tag.is_some_and(|t| s.tag != t));
}
