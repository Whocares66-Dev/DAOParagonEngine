//! What a click, or the default and secondary action keys, does to a target in the explore mode, as `GameModeExplore` has it
//! (read 2026-11-06 in the GOG exe, over DAOLib dev/GUI.md "What the click does by target"):
//!
//! - **The kind** of action an object offers: `GetPrimaryActionKind` (0x0070CAD0) and `GetSecondaryActionKind` (0x0070CC50),
//!   by the object's type byte (+0x14): 6 a creature, 7 an item (kind 7, which nothing carries out), 10 a placeable;
//!   `primary_kind` and `secondary_kind`.
//! - **Carrying it out**: `PerformActionOnTarget` (0x00712830), by the kind: 3 talks, 4 attacks, 5 selects, 6 deselects, 8 uses;
//!   [`perform_action_on_target`]. Its callers are the primary click under the cursor (0x007132B0), the secondary one (0x00713300),
//!   the default and secondary action messages on the selected target (`g_selectedTarget`; 0x00713350, 0x00713390), and
//!   `SelectHostileUnderCursor` (0x00712DE0, [`select_hostile_under_cursor`]).
//! - **A use by message** (`PerformUseObjectMessage` 0x0070BC60): `Orders::UseObject(user, object, action)` as sent, no
//!   kind, no checks ([`perform_use_object`]).
//!
//! The host answers what the world cannot: whether a creature has a conversation (its +0x860, the app's dialogue marks) and
//! the game data a placeable's action is read through.
//!
//! The fields the kinds read (2026-11-06): a creature's +0x4E8 is its cached IsHostile ([`is_hostile`]); a placeable's +0x42C
//! is SetObjectInteractive's byte (`0069ba79 MOV byte ptr [ESI+0x42c],AL`, [`interactive`]); the combat word +0xC60\[0\] is
//! GetCombatState's (`0065de0e MOV EDX,[EAX+0xc60] / MOV ESI,[EDX]`, the combat record's state); a creature's +0x7F0 is its
//! stealth mode (`Concealment::stealth_mode`), tested by the primary kind alone; a placeable's +0x2C4 is its Plot byte
//! (`placeable_action`). `PerformActionOnTarget` also sends the online
//! telemetry of a talk (`SendOnlineTelemetry`, 0x00712AB6, after the party picker name match) and calls the explore camera
//! controller's slot 0x28 with the member and the target's position after a talk (0x00712B04..0x00712B42) and after a use
//! (0x00712D09..0x00712D0F).
//! None is ported, each with a `left` row of dev/ledger_notes.csv: the telemetry returns unless an online session is signed in,
//! and the slot is `Stub::NoOp_8` 0x00738C90, a bare `ret 8`, in `CameraControllerExplore`'s table and in `CameraControllerBase`'s
//! (DAOLib dev/CAMERA.md, "After a talk or a use"). The camera does nothing after either.

use crate::game::commands::{ATTACK, CommandData, START_CONVERSATION};
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::interact::{interactive, use_order};
use crate::world::state::object::ObjectType;

/// The kinds `GetPrimaryActionKind` and `GetSecondaryActionKind` answer, and `PerformActionOnTarget` switches on.
pub const KIND_NONE: i32 = 0;
/// A conversation with the creature.
pub const KIND_TALK: i32 = 3;
/// An attack on it.
pub const KIND_ATTACK: i32 = 4;
/// `CCParty::Select`: no kind answers it, a caller may give it.
pub const KIND_SELECT: i32 = 5;
/// `CCParty::Deselect`: likewise.
pub const KIND_DESELECT: i32 = 6;
/// An item's kind: `PerformActionOnTarget` has no case for it.
pub const KIND_ITEM: i32 = 7;
/// A use of the placeable, or of the corpse's bag.
pub const KIND_USE: i32 = 8;
/// Nothing, as 0, but the cursor shows it as invalid (0x0070CDA0): a party member where the click does not talk.
pub const KIND_INVALID: i32 = -1;

/// The cursor names `GameModeExplore::GetObjectCursorName` (0x0070CDA0) gives a creature: "standard" from the start.
pub const CURSOR_STANDARD: &str = "standard";
/// Kind 4, an attack the party may carry out (0x0070CE4F).
pub const CURSOR_ATTACK: &str = "attack";
/// Kind 3 on a creature whose +0xC94 byte is set (a statue).
pub const CURSOR_EXAMINE: &str = "examine";
/// Kind 3 on any other.
pub const CURSOR_CONVERSE: &str = "converse";
/// Kind 8.
pub const CURSOR_CHEST: &str = "chest";
/// Kind -1 on a creature whose in-party byte (+0x4F8) is clear.
pub const CURSOR_INVALID: &str = "invalid";

/// The effects flag that bars the player's orders (`GetSelectionFiltered(0x80, ..)`).
const BARS_ORDERS: i32 = 0x80;

/// What the host knows of a creature that the world does not.
pub trait ActionHost {
    /// The game data, for the effects' base flags and a placeable's action.
    fn data(&self) -> Option<&dyn Data>;

    /// Whether the creature has a conversation to start (`+0x860`, the byte the click's talk tests).
    fn has_conversation(&self, creature: u32) -> bool;
}

/// A creature's body bag with something to take (`CCCreature::HasLootableBodyBag` 0x006AB100), for the primary kind.
fn lootable_bag(world: &World, host: &dyn ActionHost, creature: u32) -> Option<u32> {
    crate::game::items::loot::lootable_body_bag(world, host.data().unwrap_or(&crate::game::NoTables), creature)
}

/// The creature's body bag at all, where it is still in the world, for a use of the corpse.
fn body_bag(world: &World, creature: u32) -> Option<u32> {
    Some(crate::game::combat::body_bag::body_bag(world, creature)).filter(|&b| b != OBJECT_INVALID)
}

/// Which of the two kinds is asked for: they differ for a party member, a corpse and a placeable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Which {
    Primary,
    Secondary,
}

/// `GetPrimaryActionKind` (0x0070CAD0, ID 16224), the kind a click on `object` carries out.
///
/// A creature: the controlled one 0. A member of the party 3 (talk, to swap control) while the controlled creature's combat
/// word is 0, else -1. Another not stealthed (+0x7F0 clear; a stealthed one 0): a corpse 8 where it has a lootable bag, else 0; a hostile 4; one with a
/// conversation 3 (not in combat); else 0. An item 7. A placeable 8 when it is active and either action it offers is not 0.
pub fn get_primary_action_kind(world: &World, host: &dyn ActionHost, object: u32) -> i32 {
    kind(world, host, object, Which::Primary)
}

/// `GetSecondaryActionKind` (0x0070CC50, ID 16226): the kind Shift's click carries out.
///
/// A creature: the controlled one 0; a member of the party -1; then straight to slot 0x1D0 (0x0070CCC3..0x0070CCEE, where the
/// primary tests +0x7F0 first), so a stealthed one is read as any other; a corpse 8 where its body bag link (+0x790)
/// is not -1 (lootable or not, there still or not), else 0; then as the primary.
/// A placeable: active and with an Action1 not 0 gives 8, or 4 (an attack) when that action is 4, Destroy.
pub fn get_secondary_action_kind(world: &World, host: &dyn ActionHost, object: u32) -> i32 {
    kind(world, host, object, Which::Secondary)
}

/// `placeable_interactions`, the table (100) `GameModeExplore::GetObjectCursorName` reads a placeable's cursor from
/// (`PUSH 0x64` at 0x0070CF40 and 0x0070CF96).
const PLACEABLE_INTERACTIONS: i32 = 100;
/// Its column `CursorID`, by the hash the exe gives the table's string getter (0x0070CF69 and 0x0070CFA6).
const CURSOR_ID_COLUMN: u32 = 0x4F6F_860F;
/// Its column `Disabledcursorid`, read where the controlled creature cannot do the action (0x0070CF73).
const DISABLED_CURSOR_ID_COLUMN: u32 = 0xD930_276D;
/// What is put on a name while the act button is down (the string at 0x00B16670, 0x0070CFDD).
const CURSOR_PRESSED_SUFFIX: &str = "_pressed";

/// `GameModeExplore::GetObjectCursorName` (0x0070CDA0): the cursor's name for the object under the pointer, which
/// `GameModeExplore::UpdateCursorShape` (0x0070F600) asks for. `secondary` is input 0x32 `ShowSecondaryInteraction` down
/// (0x0070CE05, 0x0070CF2E), `act_down` input 0x49 `Pre_PerformAction` down (0x0070CFD4).
///
/// The name starts as "standard" (0x0070CDD2). A creature (type byte 6): [`creature_cursor_name`] of the kind its click
/// carries out, the secondary's (0x0070CC50) with `secondary`, else the primary's (0x0070CAD0). A placeable (type byte 10)
/// whose interactive byte (+0x42C) is set: the cell of `placeable_interactions` at its action (`GetAction`, slot 0x100) and
/// a column. With `secondary` that is Action1's `CursorID` and the controlled creature is not asked (0x0070CF7D); else
/// Action0's, `CursorID` where the controlled creature's `CanPerformPlaceableAction` (0x006A8860, which rewrites the
/// placeable's labels: `world` is changed) answers true and `Disabledcursorid` where not. An empty cell is the empty name.
/// Any other object keeps "standard". Last, a name that is not "standard" exactly (the whole compare with case,
/// 0x004C0E80 at 0x0070CFB7) has "_pressed" put on while `act_down`.
///
/// A row or column the table lacks leaves the name as it was, "standard": the getter (`M2DA::GetStringByRowId`
/// 0x004EBD80, the slot +0x20 called at 0x0070CFAE) is taken to write nothing where `C2DASource::FindRowAndColumn`
/// (0x004EBBF0) fails, as `M2DA::GetFloatByRowId` (0x004EBDD0) does; its own code is not in the facts store.
///
/// Left: the action cut to 16 bits (`MOVZX` at 0x0070CF1C, 0x0070CF8B), where every action is a row of the table, and the
/// controlled creature passed on with no test (0x0070CF4F), where the one caller runs in explore and combat, which have
/// one. An object not in the world has no pointer to be asked with: "standard" here.
pub fn get_object_cursor_name(
    world: &mut World,
    host: &dyn ActionHost,
    object: u32,
    secondary: bool,
    act_down: bool,
) -> String {
    let mut name = CURSOR_STANDARD.to_owned();
    match world
        .get(object)
        .map(|o| (o.kind, world.standing(object).is_some_and(interactive)))
    {
        Some((ObjectType::Creature, _)) => {
            let kind = if secondary {
                get_secondary_action_kind(world, host, object)
            } else {
                get_primary_action_kind(world, host, object)
            };
            name = creature_cursor_name(world, host.data(), object, kind).to_owned();
        }
        Some((ObjectType::Placeable, true)) => {
            use crate::world::objects::placeable::placeable_action;
            use crate::world::objects::placeables::can_perform_placeable_action;
            let data = host.data();
            let (action, column) = if secondary {
                (placeable_action(world, data, object, 1), CURSOR_ID_COLUMN)
            } else {
                let action = placeable_action(world, data, object, 0);
                let controlled = crate::game::party::selection::controlled(world);
                if can_perform_placeable_action(world, data, controlled, object, action) {
                    (action, CURSOR_ID_COLUMN)
                } else {
                    (action, DISABLED_CURSOR_ID_COLUMN)
                }
            };
            let cell = data.and_then(|d| d.m2da_string_hashed(PLACEABLE_INTERACTIONS, column as i32, action));
            if let Some(cell) = cell {
                name = cell;
            }
        }
        _ => {}
    }
    if name != CURSOR_STANDARD && act_down {
        name.push_str(CURSOR_PRESSED_SUFFIX);
    }
    name
}

/// The creature half of `GameModeExplore::GetObjectCursorName` (0x0070CDA0): the cursor's name for a creature by the `kind`
/// its click carries out (the primary's, or the secondary's with input 0x32 down: the caller's).
///
/// 4 is "attack", or "standard" where bit 4 ([`crate::game::effects::FLAG_DISABLE_COMBAT`], `test bl, 4` 0x0070CE4A) is set in the party's
/// common effect flags (0x0070CE34: with no party object the flags are 0, so "attack"); 3 is "examine" for a creature whose
/// byte +0xC94 is set (`Statue::is_statue`), else "converse"; 8 is "chest"; -1 is "invalid" where the creature's byte +0x4F8
/// (`Stub::GetByte_0xC`, 0x0070CEC0; set from `CCParty::IsInParty`, [`crate::game::party::membership::in_party`]) is clear; anything else
/// "standard".
pub fn creature_cursor_name(world: &World, data: Option<&dyn Data>, creature: u32, kind: i32) -> &'static str {
    match kind {
        KIND_ATTACK => {
            let flags = if world.party() == OBJECT_INVALID {
                0
            } else {
                crate::game::effects::queries::common_effect_flags(world, data)
            };
            if flags & crate::game::effects::FLAG_DISABLE_COMBAT != 0 {
                CURSOR_STANDARD
            } else {
                CURSOR_ATTACK
            }
        }
        KIND_TALK if world.creature(creature).is_some_and(|o| o.statue.is_statue) => CURSOR_EXAMINE,
        KIND_TALK => CURSOR_CONVERSE,
        KIND_USE => CURSOR_CHEST,
        KIND_INVALID if !crate::game::party::membership::in_party(world, creature) => CURSOR_INVALID,
        _ => CURSOR_STANDARD,
    }
}

fn kind(world: &World, host: &dyn ActionHost, object: u32, which: Which) -> i32 {
    let Some(o) = world.get(object) else {
        return KIND_NONE;
    };
    match o.kind {
        ObjectType::Creature => creature_kind(world, host, object, which),
        ObjectType::Item => KIND_ITEM,
        ObjectType::Placeable if world.standing(object).is_some_and(interactive) => {
            let action = |n| crate::world::objects::placeable::placeable_action(world, host.data(), object, n);
            match which {
                Which::Primary if action(0) != 0 || action(1) != 0 => KIND_USE,
                Which::Secondary => match action(1) {
                    0 => KIND_NONE,
                    // Destroy: the secondary click on a destructible placeable attacks it.
                    4 => KIND_ATTACK,
                    _ => KIND_USE,
                },
                Which::Primary => KIND_NONE,
            }
        }
        _ => KIND_NONE,
    }
}

fn creature_kind(world: &World, host: &dyn ActionHost, creature: u32, which: Which) -> i32 {
    let controlled = crate::game::party::selection::controlled(world);
    if creature == controlled {
        return KIND_NONE;
    }
    if crate::game::party::membership::members(world).contains(&creature) {
        return match which {
            Which::Secondary => KIND_INVALID,
            // A member talks only while the controlled creature's combat word is 0: the click swaps control to it.
            Which::Primary => match world.creature(controlled) {
                Some(c) if c.combat.state().is_out() => KIND_TALK,
                _ => KIND_INVALID,
            },
        };
    }
    // The primary kind asks the rest only of a creature whose stealth flag (+0x7F0, `Concealment::stealth_mode`) is clear: a stealthed
    // creature can't be attacked, talked to or looted by a click (`0070cb79 CMP dword ptr [ESI+0x7f0],0x0 / JNZ 0x0070cc30`,
    // the answer 0). The secondary has no such test (0x0070CC50 reads +0x1D0, +0x790 and +0x4E8 alone).
    if which == Which::Primary
        && world
            .creature(creature)
            .is_some_and(|c| c.concealment.stealth_mode != 0)
    {
        return KIND_NONE;
    }
    if world.creature_dead(creature) {
        let bag = match which {
            Which::Primary => lootable_bag(world, host, creature).is_some(),
            // `0070ccf5 MOV EAX,[ESI+0x790] / SUB EAX,-0x1 / NEG / SBB / AND EAX,0x8`: the link as it stands, not -1, whether or
            // not that bag is still there.
            Which::Secondary => crate::game::combat::body_bag::get_creature_body_bag(world, creature) != OBJECT_INVALID,
        };
        return if bag { KIND_USE } else { KIND_NONE };
    }
    // `0070cbab LEA ECX,[ESI+0x4e8] / CALL 0x00838210 / TEST AL,AL / JZ 0x0070cbc3`: the cached IsHostile byte.
    if is_hostile(world, creature) {
        KIND_ATTACK
    } else if host.has_conversation(creature) && world.game_mode_controller.mode() != super::GameMode::Combat {
        KIND_TALK
    } else {
        KIND_NONE
    }
}

/// `PerformActionOnTarget` (0x00712830, ID 16313): `kind` carried out on `target` by the selected members whose effects do not
/// bar orders (`CCParty::GetSelectionFiltered(0x80)`). `secondary` is the call's third argument: which of the placeable's two
/// actions a use takes. The orders run their events at once through `f`'s scripts and read commands.gda through `f.data`.
///
/// - 3: the first member talks to it (`Orders::Talk` 0x007F64C0, [`talk_order`]); nothing with no member.
/// - 4: every member is ordered to attack it (`Orders::Attack`, which clears what it was doing), and its attack target (the
///   combat data's +4) becomes it at once.
/// - 5, 6: the target is selected alone, or taken out of the selection.
/// - 8: a corpse is swapped for its body bag (+0x790, when that is a placeable still there); then, with a member and an action
///   of the target's (slot 0x100) that is not 0, the first member is ordered to use it (`Orders::UseObject`) with that action.
/// - any other kind: nothing.
pub fn perform_action_on_target(f: &mut Functions<'_>, target: u32, kind: i32, secondary: bool) {
    let members = crate::game::party::selection::selection_filtered(f.game.world, f.game.tables(), BARS_ORDERS);
    match kind {
        KIND_TALK => {
            if let Some(&speaker) = members.first() {
                talk_order(f, speaker, target);
            }
        }
        KIND_ATTACK => {
            for member in members {
                attack_order(f, member, target);
                // The member's combat data's attack target (+0xC60's +4), written after the order (0x00712A60).
                if let Some(m) = f.game.world.creature_mut(member) {
                    m.combat.set_attack_target(Some(target));
                }
            }
        }
        KIND_SELECT => {
            crate::game::party::selection::select(&mut f.game, target, false);
        }
        KIND_DESELECT => crate::game::party::selection::deselect(f.game.world, target),
        KIND_USE => {
            let mut used = target;
            if f.game.world.get(target).is_some_and(|o| o.kind == ObjectType::Creature)
                && f.game.world.creature_dead(target)
                && let Some(bag) = body_bag(f.game.world, target)
                && f.game.world.get(bag).is_some_and(|b| b.kind == ObjectType::Placeable)
            {
                used = bag;
            }
            // The action is the target's slot 0x100 (0x00712C98): a placeable's row, and for a creature (a corpse not
            // swapped for its bag, CCCreature's slot answers) 0, which orders no use.
            let action = if f.game.world.get(used).is_some_and(|o| o.kind == ObjectType::Creature) {
                0
            } else {
                crate::world::objects::placeable::placeable_action(
                    f.game.world,
                    f.game.tables,
                    used,
                    usize::from(secondary),
                )
            };
            if let Some(&user) = members.first()
                && action != 0
            {
                use_order(f, used, user, action);
            }
        }
        _ => {}
    }
}

/// `PerformPrimaryActionOnTargetUnderCursor` (0x007132B0): the primary kind of the cursor's object, carried out.
pub fn perform_primary_action(f: &mut Functions<'_>, host: &dyn ActionHost, target: u32) {
    let kind = get_primary_action_kind(f.game.world, host, target);
    perform_action_on_target(f, target, kind, false);
}

/// `PerformSecondaryActionOnTargetUnderCursor` (0x00713300) and `PerformSecondaryActionOnTarget` (0x00713390): the secondary
/// kind of the object, carried out with the secondary action of a placeable.
pub fn perform_secondary_action(f: &mut Functions<'_>, host: &dyn ActionHost, target: u32) {
    let kind = get_secondary_action_kind(f.game.world, host, target);
    perform_action_on_target(f, target, kind, true);
}

/// `PerformUseObjectMessage` (0x0070BC60): `Orders::UseObject(user, object, action)` with the message's three fields, whatever
/// the object or the action (the loot panel's Close sends action 2).
pub fn perform_use_object(f: &mut Functions<'_>, user: u32, object: u32, action: i32) {
    // 0x0070BC83: `CALL Orders::UseObject` with the message's user, object and action, unchecked.
    use_order(f, object, user, action);
}

/// `Orders::Attack` (0x007F6410, read 2026-11-06): for a creature (`GetCreatureById`, `007f6445 TEST EDI,EDI / JZ 0x007f649c`),
/// `QueuePlayerCommand(1, {object 0 the target}, front 1)` (0x0073D060, its front passed on: `0073d068 PUSH 0x1 (+8) / PUSH
/// -0x1 (override) / PUSH 0x1 (player issued) / PUSH 0x0 (static) / PUSH EAX (front)`): the player's ATTACK, PLAYER_COMMAND_ADDED
/// raised, commands.gda's row 1 soft clear (static commands and an uninterruptible command under way kept), the attack in front
/// of the queue; then `Orders::OrderReceived` ([`order_received`]). No test of the member's life: the selection it comes from is
/// the caller's. A placeable's Destroy (`Orders::UseObject`'s action 4) comes here too.
pub(crate) fn attack_order(f: &mut Functions<'_>, member: u32, target: u32) {
    if !f.game.world.get(member).is_some_and(|m| m.kind == ObjectType::Creature) {
        return;
    }
    let order = CommandData {
        kind: ATTACK,
        ints: vec![0],
        objects: vec![target],
        ..CommandData::default()
    };
    crate::game::commands::queue::queue_player_command(&mut f.game, member, order, true);
    order_received(f, member, target);
}

/// `Orders::OrderReceived` (0x007F6370): EVENT_TYPE_ORDER_RECEIVED (90), creator the ordered creature, target the object (-1 for
/// a move), run at once on the creature's script (`CCObject::RunEventScript`, [`Functions::run_event_script`]). No script of
/// the game handles it (DAOLib dev/PARTY.md); an add-in's may.
pub fn order_received(f: &mut Functions<'_>, creature: u32, object: u32) {
    let mut received = EventData::new(ORDER_RECEIVED);
    received.creator = creature;
    received.target = object;
    f.run_event_script(creature, received);
}

/// What [`use_ability`] did with the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityOrder {
    /// Nothing: no ability, no living creature, or an item the creature cannot use.
    Nothing,
    /// A mode the creature had on switched off (`CCCreature::SwitchModalAbilityOff` 0x006B9970).
    ModeOff,
    /// The ability's `ProcessWithEvent` event delivered at once (`AIMaster::DeliverNow` 0x0064AD80).
    Event,
    /// USE_ABILITY queued as the player's (`CCObject::QueuePlayerCommand` 0x0073D060).
    Queued,
}

/// `Orders::UseAbility` (0x007F6690): the player's order for `creature` to use `ability`, from `item` (`OBJECT_INVALID` for
/// none) on `target` (`OBJECT_INVALID` for none) or at `point`.
///
/// - Nothing for ability 0 (0x007F66BD), an id `GetCreatureById` does not answer (0x007F66D7), or a creature whose slot 0x1D0
///   (`IsDead`) answers 1 (0x007F66EC).
/// - `Orders::OrderReceived` with the target (0x007F66F8).
/// - An ability in the stats' (+0x7C4) modal list (+0xF8, `VectorContains` 0x007F671A) is switched off
///   (`SwitchModalAbilityOff` 0x006B9970) and nothing more is done.
/// - An item `GetItemById` finds that the creature cannot use (`ForScript_CanUseItem` 0x006AE8B0) stops the order (0x007F674E).
/// - An ability whose abi_base `ProcessWithEvent` (0x57119DC9) is found and not 0 (trap-making, herbalism and poison-making,
///   all 101, EVENT_TYPE_USE_ABILITY_IMMEDIATE) has that event delivered at once to the creature by itself (`DeliverNow`
///   0x007F67D1): int 0 the ability, object 0 the item, its type (+0x20) the column's value.
/// - Else USE_ABILITY (25) with int 0 the ability, object 0 the target, object 1 the item and vector 0 the point
///   (0x007F67FB..0x007F682E) and nothing else (no float, no string: the command's time and the item's tag are the
///   script's `CommandUseAbility`'s), queued as the player's at the back (`QueuePlayerCommand(25, .., 0)` 0x007F683A,
///   [`crate::game::commands::queue::queue_player_command`]).
pub fn use_ability(
    f: &mut Functions<'_>,
    ability: i32,
    creature: u32,
    item: u32,
    target: u32,
    point: Option<crate::math::Vec3>,
) -> AbilityOrder {
    if ability == 0
        || !f
            .game
            .world
            .get(creature)
            .is_some_and(|o| o.kind == ObjectType::Creature)
    {
        return AbilityOrder::Nothing;
    }
    if f.game.world.creature_dead(creature) {
        return AbilityOrder::Nothing;
    }
    order_received(f, creature, target);
    if f.game
        .world
        .creature(creature)
        .is_some_and(|o| o.modal.contains(&ability))
    {
        crate::game::combat::modal::switch_modal_off(&mut f.game, creature, ability);
        return AbilityOrder::ModeOff;
    }
    let is_item = f.game.world.get(item).is_some_and(|o| o.kind == ObjectType::Item);
    if is_item && !crate::game::items::can_use::can_use_item(&mut f.game, creature, item) {
        return AbilityOrder::Nothing;
    }
    let process = f
        .game
        .tables
        .and_then(|d| d.m2da_int(ABILITIES_TABLE, "ProcessWithEvent", ability, ""))
        .unwrap_or(0);
    if process != 0 {
        let mut event = EventData::new(process);
        event.creator = creature;
        event.target = creature;
        event.data.set_ints(vec![ability]);
        event.data.set_objects(vec![item]);
        f.run_event_script(creature, event);
        return AbilityOrder::Event;
    }
    let area = f.game.world.place(creature).map_or(OBJECT_INVALID, |o| o.area);
    let order = CommandData {
        kind: crate::game::commands::USE_ABILITY,
        ints: vec![ability],
        objects: vec![target, item],
        location: point.map(|position| crate::game::commands::Location {
            area,
            position,
            ..crate::game::commands::Location::default()
        }),
        ..CommandData::default()
    };
    crate::game::commands::queue::queue_player_command(&mut f.game, creature, order, false);
    AbilityOrder::Queued
}

/// `GameModeExplore::UseAbility` (0x00711680): the player's order given as [`use_ability`] (`Orders::UseAbility`
/// 0x007F6690, the five arguments passed through as they came, 0x00711689..0x007116AE), then the aim ended
/// (`EndTargeting` 0x007113F0 at 0x007116B5, [`crate::interface::explore_targeting::end_targeting`](crate::gui::explore_targeting::end_targeting)) whatever the order did. `aim` is the
/// host's aim (`g_abilityTargeting`); returned with what the order did is the cursor the end sets, for the GUI system.
pub fn game_mode_explore_use_ability<A>(
    f: &mut Functions<'_>,
    aim: &mut Option<A>,
    ability: i32,
    caster: u32,
    item: u32,
    target: u32,
    point: Option<crate::math::Vec3>,
) -> (AbilityOrder, &'static str) {
    let order = use_ability(f, ability, caster, item, target, point);
    (order, crate::gui::explore_targeting::end_targeting(aim))
}

/// abi_base, by its number among the m2da tables.
const ABILITIES_TABLE: i32 = 1;

/// EVENT_TYPE_ORDER_RECEIVED (`Orders::OrderReceived` 0x007F6370 makes the event 0x5A).
pub(crate) const ORDER_RECEIVED: i32 = 90;

/// The primary click's talk (`Orders::Talk` 0x007F64C0, ID 21387, read 2026-11-06): speaker and target must both be creatures
/// (`GetCreatureById`), and not hostile (`IsCreatureHostile(target, speaker)`, `007f64fd CALL 0x0064b900 / TEST EAX,EAX / JNZ
/// 0x007f653d`). A target at AI level 0 (+0x2B0) is raised to 1 (`007f6506 CMP dword ptr [EDI+0x2b0],EAX / JNZ 0x007f6522 /
/// PUSH 0x1 / PUSH EDI / CALL 0x0064b480`, `ScriptBackend::ForScript_SetAILevel`, the lock respected and not set), so it is updated while the speaker walks to it. The
/// speaker is given `CommandStartConversation` (`CCCreature::QueueStartConversation` 0x0069EE80, ID 14349: type 18, object 0 the
/// target, string 0 empty, so the target's own conversation) through `QueueNewCommand(18, .., front 0, static 0, player 0,
/// override -1)` (`0069eef8 PUSH 0x1 / PUSH -0x1 / PUSH 0x0 (player issued) / PUSH EDX / PUSH EAX / PUSH ESI / PUSH 0x12`):
/// not the player's, so no PLAYER_COMMAND_ADDED, and commands.gda's row 18 (2 in both columns) hard-clears first,
/// static commands kept: a second click does not queue a second conversation. Then `Orders::OrderReceived`.
fn talk_order(f: &mut Functions<'_>, speaker: u32, target: u32) {
    let creature = |o: u32| f.game.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature);
    if !creature(speaker) || !creature(target) || crate::game::combat::hostile_to(f.game.world, target, speaker) {
        return;
    }
    if f.game.world.activity(target).is_some_and(|t| t.ai_level.level == 0) {
        crate::ai::ai_level::for_script_set_ai_level(f.game.world, target, 1);
    }
    let order = CommandData {
        kind: START_CONVERSATION,
        objects: vec![target],
        strings: vec![String::new()],
        ..CommandData::default()
    };
    crate::game::commands::queue::queue_new_command(&mut f.game, speaker, order, -1, false);
    order_received(f, speaker, target);
}

/// A creature's cached IsHostile byte (+0x4E8, [`Hostility::is_hostile`](crate::world::creature::records::Hostility)): hostility to the party's group as `OnGroupChanged`
/// (0x006B8250) and the group-hostility refresh write it, which the kinds (`0070cbab LEA ECX,[ESI+0x4e8] / CALL 0x00838210 /
/// TEST AL,AL / JZ 0x0070cbc3`) and the hostile target (`0070f375 LEA ECX,[EAX+0x4e8]`) read.
pub fn is_hostile(world: &World, creature: u32) -> bool {
    world.creature(creature).is_some_and(|c| c.hostility.is_hostile)
}

/// `GameModeExplore::GetHostileTargetOfCreature` (0x0070F2F0, ID 16281): the hostile creature `creature` is going for, none for a
/// dead one. Its queued commands are looked through newest first, then the command under way: the first ATTACK (1) or
/// USE_ABILITY (25) whose object 0 is a creature flagged hostile (+0x4E8, [`is_hostile`]) is the answer.
pub fn hostile_target_of_creature(world: &World, creature: u32) -> Option<u32> {
    if world.creature_dead(creature) {
        return None;
    }
    let o = world.orders(creature)?;
    let hostile_object = |c: &CommandData| {
        if !matches!(c.kind, ATTACK | crate::game::commands::USE_ABILITY) {
            return None;
        }
        let id = c.objects.first().copied()?;
        world.get(id).filter(|t| t.kind == ObjectType::Creature)?;
        is_hostile(world, id).then_some(id)
    };
    o.commands
        .iter()
        .rev()
        .find_map(hostile_object)
        .or_else(|| o.current.as_ref().and_then(hostile_object))
}

/// `SelectHostileUnderCursorMessage` (0x00712DE0, ID 16282's neighbour): the select button's release over a hostile. For each
/// selected member whose orders are not barred, in turn: where the controlled creature (not the member, the exe asks for its
/// id each time) is going for a hostile one ([`hostile_target_of_creature`], 0x00710B60), the primary action under the cursor is
/// performed again (the message `PerformPrimaryActionOnTargetUnderCursor` to the mode: every selected member attacks); then the
/// member's attack target is the cursor's object.
pub fn select_hostile_under_cursor(f: &mut Functions<'_>, host: &dyn ActionHost, cursor_object: u32) {
    for member in crate::game::party::selection::selection_filtered(f.game.world, f.game.tables(), BARS_ORDERS) {
        let controlled = crate::game::party::selection::controlled(f.game.world);
        if hostile_target_of_creature(f.game.world, controlled).is_some() {
            perform_primary_action(f, host, cursor_object);
        }
        if let Some(m) = f.game.world.creature_mut(member) {
            m.combat.set_attack_target(Some(cursor_object));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    struct Host {
        talkers: Vec<u32>,
    }

    impl ActionHost for Host {
        fn data(&self) -> Option<&dyn Data> {
            Some(&crate::game::commands::queue::CommandsGda)
        }
        fn has_conversation(&self, creature: u32) -> bool {
            self.talkers.contains(&creature)
        }
    }

    /// The orders through the script functions, commands.gda's add behaviours the install's.
    fn act(w: &mut World, target: u32, kind: i32) {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&crate::game::commands::queue::CommandsGda);
        perform_action_on_target(&mut f, target, kind, false);
    }

    fn select_hostile(w: &mut World, target: u32) {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&crate::game::commands::queue::CommandsGda);
        select_hostile_under_cursor(&mut f, &host(), target);
    }

    /// Each creature's cached IsHostile (+0x4E8) as its load writes it (`CCCreature::OnGroupChanged` 0x006B8250, from
    /// `ReadFields` 0x006C0833), once the test's groups and their hostility are set.
    fn recache(w: &mut World) {
        for id in w.ids() {
            if w.get(id).is_some_and(|o| o.kind == ObjectType::Creature) {
                crate::game::combat::perception::cache_hostility(w, id);
            }
        }
    }

    fn host() -> Host {
        Host { talkers: Vec::new() }
    }

    /// A world with a hero in the party, selected and controlled.
    fn party_of_one() -> (World, u32) {
        let mut w = World::default();
        let area = w.module();
        let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, hero, 1);
        crate::game::party::selection::set_selection_list(&mut w, &[hero], true);
        (w, hero)
    }

    fn creature(w: &mut World, tag: &str, group: i32) -> u32 {
        let area = w.module();
        let c = w.add(ObjectType::Creature, tag, tag, area, Vec3::new(5.0, 0.0, 0.0));
        w.standing_mut(c).unwrap().allegiance.group = group;
        c
    }

    /// `0070cbab LEA ECX,[ESI+0x4e8] / CALL 0x00838210`: the primary kind reads the creature's cached IsHostile byte as it was
    /// last stored, not the groups' hostility now: a change of the groups' matrix is not seen until the byte is cached again,
    /// and the read itself stores nothing.
    #[test]
    fn the_primary_click_reads_the_cached_hostile_byte_as_stored() {
        let (mut w, hero) = party_of_one();
        let hero_group = w.standing(hero).unwrap().allegiance.group;
        let foe = creature(&mut w, "foe", hero_group + 1);
        w.set_hostile(hero_group, hero_group + 1, true);
        recache(&mut w);
        let host = host();
        w.set_hostile(hero_group, hero_group + 1, false);
        for _ in 0..2 {
            assert_eq!(
                get_primary_action_kind(&w, &host, foe),
                KIND_ATTACK,
                "the byte still says hostile"
            );
        }
        assert!(is_hostile(&w, foe));
        recache(&mut w);
        assert_ne!(get_primary_action_kind(&w, &host, foe), KIND_ATTACK);
        assert!(!is_hostile(&w, foe));
    }

    /// A click on an enemy attacks, on one who talks talks, on the controlled creature itself does nothing (0x0070CAD0).
    #[test]
    fn the_primary_click_attacks_a_hostile_and_talks_to_a_speaker() {
        let (mut w, hero) = party_of_one();
        let hero_group = w.standing(hero).unwrap().allegiance.group;
        let foe = creature(&mut w, "foe", hero_group + 1);
        w.set_hostile(hero_group, hero_group + 1, true);
        recache(&mut w);
        let friend = creature(&mut w, "friend", hero_group);
        let host = Host { talkers: vec![friend] };
        assert_eq!(get_primary_action_kind(&w, &host, foe), KIND_ATTACK);
        assert_eq!(get_primary_action_kind(&w, &host, friend), KIND_TALK);
        assert_eq!(get_primary_action_kind(&w, &host, hero), KIND_NONE);
        // Nobody to talk to in a fight.
        w.enter_mode(super::super::GameMode::Combat);
        assert_eq!(get_primary_action_kind(&w, &host, friend), KIND_NONE);
    }

    /// A member of the party is never a target of the secondary action, and the primary one is a talk (a swap of control)
    /// only while the controlled creature is out of combat (0x0070CAD0, 0x0070CC50).
    #[test]
    fn a_party_member_is_swapped_to_only_out_of_combat() {
        let (mut w, hero) = party_of_one();
        let member = creature(&mut w, "member", 0);
        crate::game::party::membership::set_follower_state(&mut w, member, 1);
        let h = host();
        assert_eq!(get_primary_action_kind(&w, &h, member), KIND_TALK);
        assert_eq!(get_secondary_action_kind(&w, &h, member), KIND_INVALID);
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        assert_eq!(get_primary_action_kind(&w, &h, member), KIND_INVALID);
    }

    /// An attack order reaches every selected member, clears what each was doing, and marks the target at once.
    #[test]
    fn an_attack_is_ordered_of_every_selected_member() {
        let (mut w, hero) = party_of_one();
        let second = creature(&mut w, "second", 0);
        crate::game::party::membership::set_follower_state(&mut w, second, 1);
        crate::game::party::selection::set_selection_list(&mut w, &[hero, second], true);
        let foe = creature(&mut w, "foe", 5);
        act(&mut w, foe, KIND_ATTACK);
        for m in [hero, second] {
            let o = w.get(m).unwrap();
            assert_eq!(
                w.orders(m)
                    .unwrap()
                    .commands
                    .back()
                    .map(|c| (c.kind, c.objects.clone())),
                Some((ATTACK, vec![foe]))
            );
            assert_eq!(crate::test_support::creature_data(o).combat.attack_target(), Some(foe));
        }
    }

    /// `Orders::Attack` (0x007F6410) puts the attack in front of what the member had queued, after a soft clear: a static
    /// command (an effect's, a knockdown's) survives the click, and the order is the player's (PLAYER_COMMAND_ADDED).
    #[test]
    fn an_attack_order_goes_in_front_and_spares_static_commands() {
        let (mut w, hero) = party_of_one();
        let foe = creature(&mut w, "foe", 5);
        let mut held = CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        };
        held.is_static = true;
        w.orders_mut(hero).unwrap().commands.push_back(held);
        act(&mut w, foe, KIND_ATTACK);
        let o = w.orders(hero).unwrap();
        let kinds: Vec<i32> = o.commands.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [ATTACK, crate::game::commands::WAIT]);
        assert!(o.commands[0].player_issued);
        let raised: Vec<i32> = w.take_due_for_test().into_iter().map(|(_, e)| e.kind).collect();
        assert!(raised.contains(&crate::game::commands::PLAYER_COMMAND_ADDED) && raised.contains(&ORDER_RECEIVED));
    }

    /// `Orders::Talk` (0x007F64C0): the conversation is not the player's command (no PLAYER_COMMAND_ADDED), and a target at
    /// AI level 0 is woken to 1 so it is updated while the speaker walks to it; a locked level is left.
    #[test]
    fn a_talk_wakes_its_target_and_is_not_a_player_command() {
        let (mut w, hero) = party_of_one();
        let npc = creature(&mut w, "npc", 0);
        w.activity_mut(npc).unwrap().ai_level.level = 0;
        act(&mut w, npc, KIND_TALK);
        assert_eq!(w.activity(npc).unwrap().ai_level.level, 1);
        let order = w.orders(hero).unwrap().commands.back().cloned().unwrap();
        assert_eq!(order.kind, START_CONVERSATION);
        assert!(!order.player_issued);
        let raised: Vec<i32> = w.take_due_for_test().into_iter().map(|(_, e)| e.kind).collect();
        assert!(!raised.contains(&crate::game::commands::PLAYER_COMMAND_ADDED));
        // A pinned level stays.
        let pinned = creature(&mut w, "pinned", 0);
        crate::ai::ai_level::set_ai_level(&mut w, pinned, 0);
        act(&mut w, pinned, KIND_TALK);
        assert_eq!(w.activity(pinned).unwrap().ai_level.level, 0);
    }

    /// A stealthed creature offers the primary click nothing (0x0070CAD0, +0x7F0): no attack, talk or loot of it.
    #[test]
    fn a_stealthed_creature_cannot_be_clicked() {
        let (mut w, hero) = party_of_one();
        let hero_group = w.standing(hero).unwrap().allegiance.group;
        let foe = creature(&mut w, "foe", hero_group + 1);
        w.set_hostile(hero_group, hero_group + 1, true);
        recache(&mut w);
        crate::test_support::creature_data_mut(w.get_mut(foe).unwrap())
            .concealment
            .stealth_mode = 1;
        assert_eq!(get_primary_action_kind(&w, &host(), foe), KIND_NONE);
        assert_eq!(get_secondary_action_kind(&w, &host(), foe), KIND_ATTACK);
    }

    /// The order's events run at once on the ordered creature's script, as `CCObject::RunEventScript` (0x00698960) runs them:
    /// PLAYER_COMMAND_ADDED (`0073cdd1 CALL 0x00698960`) and ORDER_RECEIVED (`Orders::OrderReceived` 0x007F6370) are delivered
    /// inside the click, none left for the dispatcher.
    #[test]
    fn an_orders_events_run_at_once_on_the_scripts() {
        struct NoScripts;
        impl crate::scripting::events::Scripts for NoScripts {
            fn load(&mut self, _: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
                None
            }
        }
        let (mut w, hero) = party_of_one();
        w.script_state_mut(hero).unwrap().script = "player_core".into();
        let foe = creature(&mut w, "foe", 5);
        let mut scripts = NoScripts;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&crate::game::commands::queue::CommandsGda);
        f.game.scripts = Some(&mut scripts);
        perform_action_on_target(&mut f, foe, KIND_ATTACK, false);
        let log = f.game.take_printed();
        drop(f);
        for kind in [crate::game::commands::PLAYER_COMMAND_ADDED, ORDER_RECEIVED] {
            assert!(
                log.iter()
                    .any(|l| l.starts_with(&format!("no script player_core for event {kind} "))),
                "{kind}: {log:?}"
            );
        }
        let queued: Vec<i32> = w.take_due_for_test().into_iter().map(|(_, e)| e.kind).collect();
        assert!(!queued.contains(&ORDER_RECEIVED) && !queued.contains(&crate::game::commands::PLAYER_COMMAND_ADDED));
    }

    /// A talk is the first selected member's alone, and a second click does not queue a second conversation.
    #[test]
    fn a_talk_is_one_conversation_of_the_first_member() {
        let (mut w, hero) = party_of_one();
        let second = creature(&mut w, "second", 0);
        crate::game::party::membership::set_follower_state(&mut w, second, 1);
        crate::game::party::selection::set_selection_list(&mut w, &[hero, second], true);
        let npc = creature(&mut w, "npc", 0);
        for _ in 0..2 {
            act(&mut w, npc, KIND_TALK);
        }
        assert_eq!(w.orders(hero).unwrap().commands.len(), 1);
        assert!(w.orders(second).unwrap().commands.is_empty());
    }

    /// The select and deselect kinds work the party's selection.
    #[test]
    fn select_and_deselect_move_the_selection() {
        let (mut w, hero) = party_of_one();
        let second = creature(&mut w, "second", 0);
        crate::game::party::membership::set_follower_state(&mut w, second, 1);
        act(&mut w, second, KIND_SELECT);
        assert_eq!(crate::game::party::selection::selection(&w), vec![second]);
        crate::game::party::selection::set_selection_list(&mut w, &[hero, second], true);
        act(&mut w, second, KIND_DESELECT);
        assert_eq!(crate::game::party::selection::selection(&w), vec![hero]);
    }

    /// A creature is going for a hostile one by its queue (newest first) or the command under way; a dead one for none
    /// (0x0070F2F0).
    #[test]
    fn a_creatures_hostile_target_is_found_in_its_commands() {
        let (mut w, hero) = party_of_one();
        let hero_group = w.standing(hero).unwrap().allegiance.group;
        let foe = creature(&mut w, "foe", hero_group + 1);
        w.set_hostile(hero_group, hero_group + 1, true);
        recache(&mut w);
        let friend = creature(&mut w, "friend", hero_group);
        assert_eq!(hostile_target_of_creature(&w, hero), None);
        let attack = |target| CommandData {
            kind: ATTACK,
            objects: vec![target],
            ..CommandData::default()
        };
        // Attacking a friend is not going for a hostile one.
        w.orders_mut(hero).unwrap().commands.push_back(attack(friend));
        assert_eq!(hostile_target_of_creature(&w, hero), None);
        w.orders_mut(hero).unwrap().commands.push_back(attack(foe));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(foe));
        w.orders_mut(hero).unwrap().commands.clear();
        w.orders_mut(hero).unwrap().current = Some(attack(foe));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(foe));
    }

    /// The hero and a second member, both selected (the hero controlled), and two hostiles, `foe` (the cursor's) and `other`,
    /// their groups set hostile and the byte cached.
    fn two_selected_and_two_foes() -> (World, u32, u32, u32, u32) {
        let (mut w, hero) = party_of_one();
        let hero_group = w.standing(hero).unwrap().allegiance.group;
        let second = creature(&mut w, "second", hero_group);
        crate::game::party::membership::set_follower_state(&mut w, second, 1);
        crate::game::party::selection::set_selection_list(&mut w, &[hero, second], true);
        let foe = creature(&mut w, "foe", hero_group + 1);
        let other = creature(&mut w, "other", hero_group + 1);
        w.set_hostile(hero_group, hero_group + 1, true);
        recache(&mut w);
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
        (w, hero, second, foe, other)
    }

    fn attacking(target: u32) -> CommandData {
        CommandData {
            kind: ATTACK,
            objects: vec![target],
            ..CommandData::default()
        }
    }

    fn ordered_to_attack(w: &World, member: u32, target: u32) -> bool {
        w.orders(member)
            .unwrap()
            .commands
            .iter()
            .any(|c| c.kind == ATTACK && c.objects == [target])
    }

    /// 0x00712E41 / 0x00712ED4: every selected member not barred gets the cursor's object as its attack target (combat data +4).
    #[test]
    fn select_hostile_under_cursor_0x00712de0_marks_every_selected_member() {
        let (mut w, hero, second, foe, _) = two_selected_and_two_foes();
        select_hostile(&mut w, foe);
        for m in [hero, second] {
            assert_eq!(
                crate::test_support::creature_data(w.get(m).unwrap())
                    .combat
                    .attack_target(),
                Some(foe)
            );
        }
    }

    /// 0x00712E2D `PUSH 0x80`: a selected member whose effects bar input (`FLAG_DISABLE_INPUT`) is left out, its attack target
    /// as it was.
    #[test]
    fn select_hostile_under_cursor_0x00712de0_skips_a_member_barred_from_orders() {
        let (mut w, hero, second, foe, _) = two_selected_and_two_foes();
        w.effects_mut(second).unwrap().push(crate::game::effects::EffectData {
            flags: crate::game::effects::FLAG_DISABLE_INPUT,
            ..crate::game::effects::EffectData::default()
        });
        select_hostile(&mut w, foe);
        assert_eq!(
            crate::test_support::creature_data(w.get(hero).unwrap())
                .combat
                .attack_target(),
            Some(foe)
        );
        assert_eq!(
            crate::test_support::creature_data(w.get(second).unwrap())
                .combat
                .attack_target(),
            None
        );
    }

    /// 0x00712E8E: with the controlled creature going for no hostile, no primary action is sent: nothing is queued.
    #[test]
    fn select_hostile_under_cursor_0x00712de0_orders_nothing_while_not_fighting() {
        let (mut w, hero, second, foe, _) = two_selected_and_two_foes();
        select_hostile(&mut w, foe);
        for m in [hero, second] {
            assert!(w.orders(m).unwrap().commands.is_empty());
        }
    }

    /// 0x00712E7E / 0x00712EAC: the controlled creature going for a hostile, the primary action under the cursor is performed:
    /// every selected member, fighting or not, is ordered to attack the cursor's object, and each is marked too (0x00712EC2 is
    /// reached after the send).
    #[test]
    fn select_hostile_under_cursor_0x00712de0_attacks_with_all_when_the_controlled_one_fights() {
        let (mut w, hero, second, foe, other) = two_selected_and_two_foes();
        w.orders_mut(hero).unwrap().current = Some(attacking(other));
        select_hostile(&mut w, foe);
        for m in [hero, second] {
            assert!(ordered_to_attack(&w, m, foe), "member {m} ordered to attack");
            assert_eq!(
                crate::test_support::creature_data(w.get(m).unwrap())
                    .combat
                    .attack_target(),
                Some(foe)
            );
        }
    }

    /// 0x00712E7E: it is the controlled creature's hostile target that is asked for, not the member's: a selected member
    /// going for a hostile while the controlled one is not brings no order.
    #[test]
    fn select_hostile_under_cursor_0x00712de0_asks_the_controlled_creature_not_the_member() {
        let (mut w, hero, second, foe, other) = two_selected_and_two_foes();
        w.orders_mut(second).unwrap().current = Some(attacking(other));
        select_hostile(&mut w, foe);
        for m in [hero, second] {
            assert!(w.orders(m).unwrap().commands.is_empty());
            assert_eq!(
                crate::test_support::creature_data(w.get(m).unwrap())
                    .combat
                    .attack_target(),
                Some(foe)
            );
        }
    }

    /// 0x00712E56 / 0x00712E67: with nobody selected the loop never runs: no order even though the controlled creature fights,
    /// and no attack target written.
    #[test]
    fn select_hostile_under_cursor_0x00712de0_does_nothing_with_no_selection() {
        let (mut w, hero, _, foe, other) = two_selected_and_two_foes();
        w.orders_mut(hero).unwrap().current = Some(attacking(other));
        w.party_state.selection.put(&[]);
        select_hostile(&mut w, foe);
        assert!(w.orders(hero).unwrap().commands.is_empty());
        assert_eq!(
            crate::test_support::creature_data(w.get(hero).unwrap())
                .combat
                .attack_target(),
            None
        );
    }

    /// After a talk (0x00712B42) and after a use (0x00712D0F) the explore camera controller's slot 0x28 is `Stub::NoOp_8`
    /// (0x00738C90, a bare `RET 0x8`): the click leaves the camera as it was. The focus the host wrote stands, no shake is
    /// raised, and neither the member nor the target is moved or turned for it.
    #[test]
    fn the_camera_does_nothing_after_a_talk_or_a_use() {
        let (mut w, hero) = party_of_one();
        let npc = creature(&mut w, "npc", 0);
        let area = w.module();
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 2.0, 0.0));
        w.layout_origin = Some(Vec3::new(3.0, 4.0, 5.0));
        let pose = |w: &World, id: u32| {
            let o = w.place(id).unwrap();
            (o.position, o.orientation)
        };
        let before = [pose(&w, hero), pose(&w, npc), pose(&w, chest)];
        act(&mut w, npc, KIND_TALK);
        act(&mut w, chest, KIND_USE);
        assert_eq!(w.layout_origin, Some(Vec3::new(3.0, 4.0, 5.0)));
        assert!(w.told::<crate::game::effects::CameraShakeApplied>().is_empty());
        assert_eq!([pose(&w, hero), pose(&w, npc), pose(&w, chest)], before);
    }

    /// A use by message is an order as sent: any action, no kind.
    #[test]
    fn a_use_by_message_is_the_order_as_sent() {
        let (mut w, hero) = party_of_one();
        let area = w.module();
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 0.0, 0.0));
        perform_use_object(&mut crate::scripting::delivery::functions(&mut w), hero, chest, 2);
        let c = w.orders(hero).unwrap().commands.back().cloned().unwrap();
        assert_eq!(
            (c.kind, c.ints, c.objects),
            (crate::game::commands::USE_OBJECT, vec![2], vec![chest])
        );
    }

    /// An ability whose abi_base `ProcessWithEvent` is [`IMMEDIATE`].
    const CRAFT: i32 = 40;
    /// A plain ability: no `ProcessWithEvent`, `Condition_Group` [`GROUP`].
    const STRIKE: i32 = 41;
    /// A mode of `Condition_Group` [`GROUP`].
    const STANCE: i32 = 42;
    /// The event type `CRAFT`'s row names.
    const IMMEDIATE: i32 = 101;
    const GROUP: i32 = 7;

    /// commands.gda, and abi_base's `ProcessWithEvent` and `Condition_Group` for the abilities above.
    struct Orders;

    impl Data for Orders {
        fn m2da_int(&self, table: i32, column: &str, row: i32, s: &str) -> Option<i32> {
            match (table, column, row) {
                (ABILITIES_TABLE, "ProcessWithEvent", CRAFT) => Some(IMMEDIATE),
                (ABILITIES_TABLE, "ProcessWithEvent", _) => Some(0),
                (ABILITIES_TABLE, "Condition_Group", STRIKE | STANCE) => Some(GROUP),
                (ABILITIES_TABLE, _, _) => None,
                _ => crate::game::commands::queue::CommandsGda.m2da_int(table, column, row, s),
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == ABILITIES_TABLE && column == "BlendTree" && row == STANCE).then(|| TREE.to_owned())
        }
    }

    /// `STANCE`'s abi_base `BlendTree`: its switch-off (0x006B9970), behind a queued command, takes it off at once, which
    /// shows the switch-off ran.
    const TREE: &str = "stance_tree";

    fn trees_off(w: &World, c: u32) -> Vec<String> {
        crate::test_support::creature_data(w.get(c).unwrap())
            .blend_tree_changes
            .iter()
            .map(|t| t.tree.clone())
            .collect()
    }

    /// A living hero (health above 0: slot 0x1D0 answers 0).
    fn living() -> (World, u32) {
        let (mut w, hero) = party_of_one();
        w.set_dead_for_test(hero, false);
        w.take_due_for_test();
        (w, hero)
    }

    fn order(w: &mut World, ability: i32, creature: u32, item: u32, target: u32, point: Option<Vec3>) -> AbilityOrder {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&Orders);
        use_ability(&mut f, ability, creature, item, target, point)
    }

    fn due(w: &mut World) -> Vec<EventData> {
        w.take_due_for_test().into_iter().map(|(_, e)| e).collect()
    }

    fn kinds(w: &World, c: u32) -> Vec<i32> {
        w.orders(c).unwrap().commands.iter().map(|c| c.kind).collect()
    }

    fn an_item(w: &mut World, damaged: bool) -> u32 {
        let area = w.module();
        let item = w.add(ObjectType::Item, "potion", "potion", area, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&Default::default());
        data.damaged = damaged;
        data.stack = 1;
        w.get_mut(item).unwrap().item = Some(data);
        item
    }

    #[test]
    fn use_ability_0x007f6690_does_nothing_for_ability_zero() {
        // TEST EBX, EBX / JZ at 0x007F66BD: before the creature is looked up.
        let (mut w, hero) = living();
        let foe = creature(&mut w, "foe", 5);
        assert_eq!(order(&mut w, 0, hero, OBJECT_INVALID, foe, None), AbilityOrder::Nothing);
        assert!(due(&mut w).is_empty());
        assert!(kinds(&w, hero).is_empty());
    }

    #[test]
    fn use_ability_0x007f6690_does_nothing_for_no_creature_or_a_dead_one() {
        // GetCreatureById null (0x007F66D7); slot 0x1D0 answering 1 (0x007F66EC): no ORDER_RECEIVED, no command.
        let (mut w, hero) = living();
        let area = w.module();
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        for who in [chest, 9999] {
            assert_eq!(
                order(&mut w, STRIKE, who, OBJECT_INVALID, hero, None),
                AbilityOrder::Nothing
            );
            assert!(due(&mut w).is_empty());
        }
        w.set_dead_for_test(hero, true);
        assert_eq!(
            order(&mut w, STRIKE, hero, OBJECT_INVALID, hero, None),
            AbilityOrder::Nothing
        );
        assert!(due(&mut w).is_empty());
        assert!(kinds(&w, hero).is_empty());
    }

    #[test]
    fn use_ability_0x007f6690_sends_order_received_with_the_target_first() {
        // Orders::OrderReceived (0x007F66F8) ahead of the queueing's PLAYER_COMMAND_ADDED, and even where the item stops the order.
        let (mut w, hero) = living();
        let foe = creature(&mut w, "foe", 5);
        order(&mut w, STRIKE, hero, OBJECT_INVALID, foe, None);
        let events = due(&mut w);
        assert_eq!(events[0].kind, ORDER_RECEIVED);
        assert_eq!((events[0].creator, events[0].target), (hero, foe));
        assert!(
            events
                .iter()
                .any(|e| e.kind == crate::game::commands::PLAYER_COMMAND_ADDED)
        );
        let broken = an_item(&mut w, true);
        order(&mut w, STRIKE, hero, broken, foe, None);
        let events = due(&mut w);
        assert_eq!(events.iter().map(|e| e.kind).collect::<Vec<_>>(), [ORDER_RECEIVED]);
    }

    #[test]
    fn use_ability_0x007f6690_switches_a_mode_on_off_and_queues_nothing() {
        // VectorContains over the stats' +0xF8 (0x007F671A) to SwitchModalAbilityOff (0x006B9970): the mode's tree taken off (by
        // a static command queued in front of what waits, none being under way), no USE_ABILITY queued and the queue not cleared, and the
        // item check not reached (a broken item does not stop it).
        let (mut w, hero) = living();
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .modal
            .push(STANCE);
        w.orders_mut(hero).unwrap().commands.push_back(CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        });
        let broken = an_item(&mut w, true);
        assert_eq!(order(&mut w, STANCE, hero, broken, hero, None), AbilityOrder::ModeOff);
        assert!(trees_off(&w, hero).is_empty());
        assert_eq!(w.orders(hero).unwrap().commands[0].strings, [TREE]);
        let events = due(&mut w);
        assert_eq!(events[0].kind, ORDER_RECEIVED);
        assert!(
            !events
                .iter()
                .any(|e| e.kind == crate::game::commands::PLAYER_COMMAND_ADDED)
        );
        assert_eq!(
            kinds(&w, hero),
            [crate::game::commands::PLAY_ANIMATION, crate::game::commands::WAIT]
        );
    }

    #[test]
    fn use_ability_0x007f6690_stops_at_an_item_the_creature_cannot_use() {
        // GetItemById found and ForScript_CanUseItem false (0x007F674E): no event, no command. An id that is no item skips the
        // check (0x007F6742) and the order is queued with it as object 1.
        let (mut w, hero) = living();
        let broken = an_item(&mut w, true);
        assert_eq!(order(&mut w, CRAFT, hero, broken, hero, None), AbilityOrder::Nothing);
        assert!(!due(&mut w).iter().any(|e| e.kind == IMMEDIATE));
        assert_eq!(order(&mut w, STRIKE, hero, broken, hero, None), AbilityOrder::Nothing);
        assert!(kinds(&w, hero).is_empty());
        let whole = an_item(&mut w, false);
        assert_eq!(order(&mut w, STRIKE, hero, whole, hero, None), AbilityOrder::Queued);
        assert_eq!(w.orders(hero).unwrap().commands.back().unwrap().objects, [hero, whole]);
        let area = w.module();
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        assert_eq!(order(&mut w, STRIKE, hero, chest, hero, None), AbilityOrder::Queued);
        assert_eq!(w.orders(hero).unwrap().commands.back().unwrap().objects, [hero, chest]);
    }

    /// `GameModeExplore::UseAbility` (0x00711680) with the test's abi_base, the aim a plain value.
    fn explore_order(
        w: &mut World,
        aim: &mut Option<i32>,
        ability: i32,
        creature: u32,
        item: u32,
        target: u32,
        point: Option<Vec3>,
    ) -> (AbilityOrder, &'static str) {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&Orders);
        game_mode_explore_use_ability(&mut f, aim, ability, creature, item, target, point)
    }

    #[test]
    fn game_mode_explore_use_ability_0x00711680_passes_the_order_through_as_given() {
        // 0x00711689..0x007116AE: the five arguments pushed for Orders::UseAbility in the caller's order, so the ability,
        // creature, item, target and point land as USE_ABILITY's int 0, the queue's owner, object 1, object 0 and vector 0.
        let (mut w, hero) = living();
        let foe = creature(&mut w, "foe", 5);
        let whole = an_item(&mut w, false);
        let at = Vec3::new(1.0, 2.0, 3.0);
        let mut aim = Some(1);
        let (order, _) = explore_order(&mut w, &mut aim, STRIKE, hero, whole, foe, Some(at));
        assert_eq!(order, AbilityOrder::Queued);
        let queued = w.orders(hero).unwrap().commands.back().unwrap().clone();
        assert_eq!(queued.kind, crate::game::commands::USE_ABILITY);
        assert_eq!(queued.ints, [STRIKE]);
        assert_eq!(queued.objects, [foe, whole]);
        assert_eq!(queued.location.map(|l| l.position), Some(at));
        assert!(kinds(&w, foe).is_empty());
    }

    #[test]
    fn game_mode_explore_use_ability_0x00711680_ends_the_aim_after_the_order() {
        // EndTargeting (0x007113F0) at 0x007116B5: the aim is gone and the standard cursor set, the order queued.
        let (mut w, hero) = living();
        let foe = creature(&mut w, "foe", 5);
        let mut aim = Some(1);
        let (order, cursor) = explore_order(&mut w, &mut aim, STRIKE, hero, OBJECT_INVALID, foe, None);
        assert_eq!(order, AbilityOrder::Queued);
        assert_eq!(kinds(&w, hero), [crate::game::commands::USE_ABILITY]);
        assert_eq!(aim, None);
        assert_eq!(cursor, crate::input::cursor::STANDARD);
    }

    #[test]
    fn game_mode_explore_use_ability_0x00711680_ends_the_aim_whatever_the_order_did() {
        // No test between the order (0x007116AE) and EndTargeting (0x007116B5): ability 0, a dead creature, an item the
        // creature cannot use and a mode switched off all still end the aim.
        let (mut w, hero) = living();
        let foe = creature(&mut w, "foe", 5);
        let broken = an_item(&mut w, true);
        let mut aim = Some(1);
        assert_eq!(
            explore_order(&mut w, &mut aim, 0, hero, OBJECT_INVALID, foe, None),
            (AbilityOrder::Nothing, crate::input::cursor::STANDARD)
        );
        assert_eq!(aim, None);
        aim = Some(2);
        assert_eq!(
            explore_order(&mut w, &mut aim, STRIKE, hero, broken, foe, None),
            (AbilityOrder::Nothing, crate::input::cursor::STANDARD)
        );
        assert_eq!(aim, None);
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .modal
            .push(STANCE);
        aim = Some(3);
        assert_eq!(
            explore_order(&mut w, &mut aim, STANCE, hero, OBJECT_INVALID, hero, None),
            (AbilityOrder::ModeOff, crate::input::cursor::STANDARD)
        );
        assert_eq!(aim, None);
        w.set_dead_for_test(hero, true);
        // The queue as the mode's switching off (`SwitchModalAbilityOff` 0x006B9970) left it: the dead creature's order
        // adds nothing to it (0x007F66EC).
        let before = kinds(&w, hero);
        assert!(!before.contains(&crate::game::commands::USE_ABILITY));
        aim = Some(4);
        assert_eq!(
            explore_order(&mut w, &mut aim, STRIKE, hero, OBJECT_INVALID, foe, None),
            (AbilityOrder::Nothing, crate::input::cursor::STANDARD)
        );
        assert_eq!(aim, None);
        assert_eq!(kinds(&w, hero), before);
    }

    #[test]
    fn game_mode_explore_use_ability_0x00711680_sets_the_standard_cursor_with_no_aim_up() {
        // EndTargeting (0x007113F0) has no test of the aim: with none up the cursor is still set to "standard".
        let (mut w, hero) = living();
        let mut aim = None;
        let (order, cursor) = explore_order(&mut w, &mut aim, STRIKE, hero, OBJECT_INVALID, hero, None);
        assert_eq!(order, AbilityOrder::Queued);
        assert_eq!(aim, None);
        assert_eq!(cursor, "standard");
    }

    #[test]
    fn use_ability_0x007f6690_delivers_process_with_event_at_once_with_the_item() {
        // CRules::GetInt(1, ability, 0x57119DC9) found and not 0: a CScriptEvent of that type (+0x20), int 0 the ability and
        // object 0 the item, DeliverNow(creature, creature) (0x007F67D1); no command.
        let (mut w, hero) = living();
        let foe = creature(&mut w, "foe", 5);
        let kit = an_item(&mut w, false);
        assert_eq!(order(&mut w, CRAFT, hero, kit, foe, None), AbilityOrder::Event);
        let events = due(&mut w);
        let e = events.iter().find(|e| e.kind == IMMEDIATE).expect("the event");
        assert_eq!((e.creator, e.target), (hero, hero));
        assert_eq!(e.data.ints(), [CRAFT]);
        assert_eq!(e.data.objects(), [kit]);
        assert!(kinds(&w, hero).is_empty());
        // No item: object 0 is the id as passed.
        order(&mut w, CRAFT, hero, OBJECT_INVALID, foe, None);
        let events = due(&mut w);
        assert_eq!(
            events.iter().find(|e| e.kind == IMMEDIATE).unwrap().data.objects(),
            [OBJECT_INVALID]
        );
    }

    #[test]
    fn use_ability_0x007f6690_queues_use_ability_with_target_item_and_point() {
        // CDataArrays: int 0 the ability, object 0 the target, object 1 the item, vector 0 the point (0x007F67FB..0x007F682E),
        // QueuePlayerCommand(25, .., 0) (0x007F683A).
        let (mut w, hero) = living();
        let point = Vec3::new(3.0, 4.0, 0.0);
        assert_eq!(
            order(&mut w, STRIKE, hero, OBJECT_INVALID, OBJECT_INVALID, Some(point)),
            AbilityOrder::Queued
        );
        let c = w.orders(hero).unwrap().commands.back().cloned().unwrap();
        assert_eq!(c.kind, crate::game::commands::USE_ABILITY);
        assert_eq!(c.ints, [STRIKE]);
        assert_eq!(c.objects, [OBJECT_INVALID, OBJECT_INVALID]);
        assert_eq!(c.location.map(|l| l.position), Some(point));
        // Nothing else is set: no float, no string.
        assert!(c.floats.is_empty());
        assert!(c.strings.is_empty());
        assert!(c.player_issued);
    }

    #[test]
    fn use_ability_0x007f6690_queues_as_the_player_through_the_add_behaviour_and_modal_check() {
        // QueuePlayerCommand marks it the player's and commands.gda's row 25 clears what was queued; QueueCommand's modal check
        // (0x0073CEF3) switches off a mode of the ability's Condition_Group within the order.
        let (mut w, hero) = living();
        w.orders_mut(hero).unwrap().commands.push_back(CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        });
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .modal
            .push(STANCE);
        assert_eq!(
            order(&mut w, STRIKE, hero, OBJECT_INVALID, hero, None),
            AbilityOrder::Queued
        );
        // The mode's tree comes off by a command of its own, queued (none is under way), then the order.
        assert_eq!(
            kinds(&w, hero),
            [
                crate::game::commands::PLAY_ANIMATION,
                crate::game::commands::USE_ABILITY
            ]
        );
        assert_eq!(w.orders(hero).unwrap().commands[0].strings, [TREE]);
        assert!(w.orders(hero).unwrap().commands[1].player_issued);
        assert!(
            due(&mut w)
                .iter()
                .any(|e| e.kind == crate::game::commands::PLAYER_COMMAND_ADDED)
        );
        assert!(
            trees_off(&w, hero).is_empty(),
            "the mode of the same group switched off by the queued command"
        );
    }
}

#[cfg(test)]
// Contracts of `GameModeExplore`'s small rules, through core's public API (the exe's address in each name).
mod explore_mode_tests {
    use crate::math::Vec3;
    use crate::test_support::{creature, world};

    use crate::game::party::membership::set_follower_state;
    use crate::gui::Interface;
    use crate::gui::explore_actions::CURSOR_INVALID;
    use crate::gui::explore_actions::CURSOR_STANDARD;
    use crate::gui::explore_actions::KIND_INVALID;
    use crate::gui::explore_actions::creature_cursor_name;
    use crate::gui::explore_actions::perform_use_object;

    /// GameModeExplore::BeginTargeting 0x0070BA30 (0x0070BA69): with the option byte at ClientOptions +0x614 set the order shows
    /// "Target Required" (colour 0xFF1493) and begins no aim; with it clear nothing is shown.
    #[test]
    fn begin_targeting_0x0070ba30_shows_target_required_and_begins_nothing_with_the_option_set() {
        let mut interface = Interface::default();
        assert!(!interface.refuses_targeting(), "the option off: the aim begins");
        assert!(interface.floaties.is_empty());
        interface.target_required = true;
        assert!(interface.refuses_targeting());
        match interface.floaties.as_slice() {
            [crate::gui::FloatyRequest::Status { text, colour }] => {
                assert_eq!(text, "Target Required");
                assert_eq!(*colour, 0x00ff_1493);
            }
            other => panic!("one status message, got {other:?}"),
        }
    }

    /// GameModeExplore::GetObjectCursorName 0x0070CDA0 (0x0070CEC0): kind -1 shows "invalid" only for a creature whose in-party
    /// byte (+0x4F8) is clear; a member of the party shows "standard".
    #[test]
    fn get_object_cursor_name_0x0070cda0_shows_invalid_for_kind_minus_one_outside_the_party() {
        let (mut w, area) = world();
        let outsider = creature(&mut w, area, 0, Vec3::ZERO);
        let member = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        set_follower_state(&mut w, member, 1);
        assert_eq!(creature_cursor_name(&w, None, outsider, KIND_INVALID), CURSOR_INVALID);
        assert_eq!(creature_cursor_name(&w, None, member, KIND_INVALID), CURSOR_STANDARD);
    }

    /// A host with tables for the cursor. A placeable's appearance `a0 * 10 + a1` gives a state controller whose every state
    /// offers Action0 `a0` and Action1 `a1`. placeable_interactions (100) by column hash: `CursorID` is "open" at row 1, the
    /// empty string at row 2, "unlock" at row 3, "destroy" at row 4, "standard" at row 5 and "Standard" at row 6;
    /// `Disabledcursorid` is "disabled_unlock" at row 3 and "disabled" at any other. By name its every cell is the column's
    /// name, so a label refreshed reads "?Label" or "?DisabledLabel". `talkers` have a conversation.
    #[derive(Default)]
    struct Cursors {
        talkers: Vec<u32>,
    }

    impl crate::world::game::Data for Cursors {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, _: i32, _: &str) -> Option<String> {
            (table == super::PLACEABLE_INTERACTIONS).then(|| column.to_owned())
        }
        fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
            if table != super::PLACEABLE_INTERACTIONS {
                return None;
            }
            let cell = match (column_hash as u32, row) {
                (super::CURSOR_ID_COLUMN, 1) => "open",
                (super::CURSOR_ID_COLUMN, 2) => "",
                (super::CURSOR_ID_COLUMN, 3) => "unlock",
                (super::CURSOR_ID_COLUMN, 4) => "destroy",
                (super::CURSOR_ID_COLUMN, 5) => "standard",
                (super::CURSOR_ID_COLUMN, 6) => "Standard",
                (super::DISABLED_CURSOR_ID_COLUMN, 3) => "disabled_unlock",
                (super::DISABLED_CURSOR_ID_COLUMN, _) => "disabled",
                _ => return None,
            };
            Some(cell.to_owned())
        }
        fn placeable_state(&self, appearance: i32, _: i32) -> Option<[i32; 7]> {
            Some([appearance / 10, 0, 0, appearance % 10, 0, 0, 0])
        }
        fn placeable_state_count(&self, _: i32) -> Option<i32> {
            Some(1)
        }
    }

    impl crate::gui::explore_actions::ActionHost for Cursors {
        fn data(&self) -> Option<&dyn crate::world::game::Data> {
            Some(self)
        }
        fn has_conversation(&self, creature: u32) -> bool {
            self.talkers.contains(&creature)
        }
    }

    /// A world whose hero is alive, selected and so controlled, and its area.
    fn controlled_world() -> (crate::world::World, u32) {
        let (mut w, area) = world();
        let hero = w.hero();
        w.set_dead_for_test(hero, false);
        w.party_state.selection.put(&[hero]);
        (w, area)
    }

    /// A living creature of the hero's group.
    fn bystander(w: &mut crate::world::World, area: u32) -> u32 {
        let group = w.standing(w.hero()).unwrap().allegiance.group;
        let c = creature(w, area, group, Vec3::new(2.0, 0.0, 0.0));
        w.set_dead_for_test(c, false);
        c
    }

    /// A living creature of a group hostile to the hero's, its hostile byte cached.
    fn foe(w: &mut crate::world::World, area: u32) -> u32 {
        let group = w.standing(w.hero()).unwrap().allegiance.group;
        let c = creature(w, area, group + 1, Vec3::new(3.0, 0.0, 0.0));
        w.set_dead_for_test(c, false);
        w.set_hostile(group, group + 1, true);
        crate::game::combat::perception::cache_hostility(w, c);
        c
    }

    /// An interactive placeable offering Action0 `a0` and Action1 `a1` under [`Cursors`].
    fn offering(w: &mut crate::world::World, area: u32, a0: i32, a1: i32) -> u32 {
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::ZERO,
        );
        w.model_state_mut(p).unwrap().appearance = a0 * 10 + a1;
        p
    }

    /// GameModeExplore::GetPrimaryActionKind 0x0070CAD0 (0x0070CAD9, 0x0070CAE9): an id with no object, or an object whose type
    /// byte is none of 6, 7 and 10 (an area), gives 0.
    #[test]
    fn get_primary_action_kind_0x0070cad0_no_object_or_another_type_is_none() {
        use crate::{
            gui::explore_actions::{KIND_NONE, get_primary_action_kind},
            scripting::value::OBJECT_INVALID,
        };
        let (w, area) = controlled_world();
        let host = Cursors::default();
        assert_eq!(get_primary_action_kind(&w, &host, OBJECT_INVALID), KIND_NONE);
        assert_eq!(get_primary_action_kind(&w, &host, 0x0BAD_0001), KIND_NONE);
        assert_eq!(get_primary_action_kind(&w, &host, area), KIND_NONE);
    }

    /// 0x0070CB0E: the controlled creature itself gives 0, even with a conversation.
    #[test]
    fn get_primary_action_kind_0x0070cad0_the_controlled_creature_is_none() {
        use crate::gui::explore_actions::{KIND_NONE, get_primary_action_kind};
        let (w, _) = controlled_world();
        let hero = w.hero();
        let host = Cursors { talkers: vec![hero] };
        assert_eq!(get_primary_action_kind(&w, &host, hero), KIND_NONE);
    }

    /// 0x0070CB39..0x0070CB50: a member of the party the controlled creature is not gives 3 while the controlled creature's
    /// combat word is 0.
    #[test]
    fn get_primary_action_kind_0x0070cad0_a_member_is_a_talk_while_out_of_combat() {
        use crate::gui::explore_actions::{KIND_TALK, get_primary_action_kind};
        let (mut w, area) = controlled_world();
        let member = bystander(&mut w, area);
        set_follower_state(&mut w, member, 1);
        assert_eq!(get_primary_action_kind(&w, &Cursors::default(), member), KIND_TALK);
    }

    /// 0x0070CB43..0x0070CB54: a member gives -1 when the controlled creature's combat word is not 0, or when there is no
    /// controlled creature, whether the member is hostile, stealthed or dead: the party test comes first.
    #[test]
    fn get_primary_action_kind_0x0070cad0_a_member_is_invalid_in_combat_or_with_no_controlled_creature() {
        use crate::gui::explore_actions::{KIND_INVALID, get_primary_action_kind};
        let (mut w, area) = controlled_world();
        let member = foe(&mut w, area);
        set_follower_state(&mut w, member, 1);
        crate::test_support::creature_data_mut(w.get_mut(member).unwrap())
            .concealment
            .stealth_mode = 1;
        w.set_dead_for_test(member, true);
        let host = Cursors { talkers: vec![member] };
        let hero = w.hero();
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        assert_eq!(get_primary_action_kind(&w, &host, member), KIND_INVALID);
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::Out);
        w.party_state.selection.put(&[]);
        assert_eq!(get_primary_action_kind(&w, &host, member), KIND_INVALID);
    }

    /// 0x0070CB79: a stealthed creature outside the party gives 0 before the dead test: a stealthed corpse with loot, a
    /// stealthed hostile and a stealthed speaker all give 0.
    #[test]
    fn get_primary_action_kind_0x0070cad0_a_stealthed_creature_is_none_before_anything_else() {
        use crate::gui::explore_actions::{KIND_NONE, get_primary_action_kind};
        let (mut w, area) = controlled_world();
        let corpse = looted_corpse(&mut w, area);
        let enemy = foe(&mut w, area);
        let speaker = bystander(&mut w, area);
        let host = Cursors { talkers: vec![speaker] };
        for c in [corpse, enemy, speaker] {
            crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
                .concealment
                .stealth_mode = 1;
            assert_eq!(get_primary_action_kind(&w, &host, c), KIND_NONE, "{c}");
        }
    }

    /// A dead creature of a group hostile to the hero's, its body bag (a placeable offering Action0 1) and 10 coppers on it.
    fn looted_corpse(w: &mut crate::world::World, area: u32) -> u32 {
        let corpse = foe(w, area);
        w.set_dead_for_test(corpse, true);
        let bag = offering(w, area, 1, 0);
        crate::test_support::creature_data_mut(w.get_mut(corpse).unwrap())
            .corpse
            .body_bag = Some(bag);
        w.set_money(corpse, 10);
        corpse
    }

    /// 0x0070CB94..0x0070CBAA: a dead creature gives 8 where `HasLootableBodyBag` (0x006AB100) answers true and 0 where not,
    /// though its hostile byte is set and it has a conversation: the dead test comes before both.
    #[test]
    fn get_primary_action_kind_0x0070cad0_a_corpse_is_a_use_only_with_a_lootable_bag() {
        use crate::gui::explore_actions::{KIND_NONE, KIND_USE, get_primary_action_kind};
        let (mut w, area) = controlled_world();
        let corpse = looted_corpse(&mut w, area);
        let host = Cursors { talkers: vec![corpse] };
        assert_eq!(get_primary_action_kind(&w, &host, corpse), KIND_USE);
        // Nothing to take: not lootable, and not an attack or a talk either.
        w.set_money(corpse, 0);
        assert_eq!(get_primary_action_kind(&w, &host, corpse), KIND_NONE);
        // No bag at all.
        w.set_money(corpse, 10);
        crate::test_support::creature_data_mut(w.get_mut(corpse).unwrap())
            .corpse
            .body_bag = None;
        assert_eq!(get_primary_action_kind(&w, &host, corpse), KIND_NONE);
    }

    /// 0x0070CBAB..0x0070CBC2: a living creature whose cached hostile byte is set gives 4, before the conversation test.
    #[test]
    fn get_primary_action_kind_0x0070cad0_a_hostile_is_an_attack_before_a_talk() {
        use crate::gui::explore_actions::{KIND_ATTACK, get_primary_action_kind};
        let (mut w, area) = controlled_world();
        let enemy = foe(&mut w, area);
        let host = Cursors { talkers: vec![enemy] };
        assert_eq!(get_primary_action_kind(&w, &host, enemy), KIND_ATTACK);
        w.enter_mode(crate::gui::GameMode::Combat);
        assert_eq!(get_primary_action_kind(&w, &host, enemy), KIND_ATTACK);
    }

    /// 0x0070CBC3..0x0070CBCF: a living creature that is not hostile gives 3 where it has a conversation (+0x860) and the game
    /// mode is not combat (1): any other mode talks, combat gives 0, and with no conversation it is 0.
    #[test]
    fn get_primary_action_kind_0x0070cad0_a_speaker_is_a_talk_unless_in_combat() {
        use crate::gui::{
            GameMode,
            explore_actions::{KIND_NONE, KIND_TALK, get_primary_action_kind},
        };
        let (mut w, area) = controlled_world();
        let speaker = bystander(&mut w, area);
        let host = Cursors { talkers: vec![speaker] };
        for mode in [GameMode::Explore, GameMode::Gui, GameMode::Dialog] {
            w.game_mode_controller.set_mode_for_test(mode);
            assert_eq!(get_primary_action_kind(&w, &host, speaker), KIND_TALK, "{mode:?}");
        }
        w.game_mode_controller.set_mode_for_test(GameMode::Combat);
        assert_eq!(get_primary_action_kind(&w, &host, speaker), KIND_NONE);
        w.game_mode_controller.set_mode_for_test(GameMode::Explore);
        assert_eq!(get_primary_action_kind(&w, &Cursors::default(), speaker), KIND_NONE);
    }

    /// 0x0070CBDC: an item (type 7) gives 7.
    #[test]
    fn get_primary_action_kind_0x0070cad0_an_item_is_kind_7() {
        use crate::gui::explore_actions::{KIND_ITEM, get_primary_action_kind};
        let (mut w, area) = controlled_world();
        let item = w.add(
            crate::world::state::object::ObjectType::Item,
            "i",
            "i",
            area,
            Vec3::ZERO,
        );
        assert_eq!(get_primary_action_kind(&w, &Cursors::default(), item), KIND_ITEM);
    }

    /// 0x0070CBF2..0x0070CC29: an interactive placeable gives 8 where Action0 or Action1 is not 0, and 0 where both are 0 or its
    /// interactive byte (+0x42C) is clear.
    #[test]
    fn get_primary_action_kind_0x0070cad0_a_placeable_is_a_use_when_interactive_with_an_action() {
        use crate::gui::explore_actions::{KIND_NONE, KIND_USE, get_primary_action_kind};
        let (mut w, area) = controlled_world();
        let host = Cursors::default();
        for (a0, a1, kind) in [(1, 0, KIND_USE), (0, 1, KIND_USE), (3, 4, KIND_USE), (0, 0, KIND_NONE)] {
            let p = offering(&mut w, area, a0, a1);
            assert_eq!(get_primary_action_kind(&w, &host, p), kind, "{a0} {a1}");
        }
        let shut = offering(&mut w, area, 1, 1);
        w.standing_mut(shut).unwrap().interaction.interactive = false;
        assert_eq!(get_primary_action_kind(&w, &host, shut), KIND_NONE);
    }

    /// GameModeExplore::GetSecondaryActionKind 0x0070CC50 (0x0070CC58, 0x0070CC68): an id with no object, or an object whose
    /// type byte is none of 6, 7 and 10 (an area), gives 0.
    #[test]
    fn get_secondary_action_kind_0x0070cc50_no_object_or_another_type_is_none() {
        use crate::{
            gui::explore_actions::{KIND_NONE, get_secondary_action_kind},
            scripting::value::OBJECT_INVALID,
        };
        let (w, area) = controlled_world();
        let host = Cursors::default();
        assert_eq!(get_secondary_action_kind(&w, &host, OBJECT_INVALID), KIND_NONE);
        assert_eq!(get_secondary_action_kind(&w, &host, 0x0BAD_0001), KIND_NONE);
        assert_eq!(get_secondary_action_kind(&w, &host, area), KIND_NONE);
    }

    /// 0x0070CC8E: the controlled creature itself gives 0, even with a conversation.
    #[test]
    fn get_secondary_action_kind_0x0070cc50_the_controlled_creature_is_none() {
        use crate::gui::explore_actions::{KIND_NONE, get_secondary_action_kind};
        let (w, _) = controlled_world();
        let hero = w.hero();
        let host = Cursors { talkers: vec![hero] };
        assert_eq!(get_secondary_action_kind(&w, &host, hero), KIND_NONE);
    }

    /// 0x0070CCB8..0x0070CCBE: a member of the party gives -1 (`CMP EAX,0x1 / JNZ / OR EAX,0xffffffff` straight after
    /// `CCParty::IsInParty`), out of combat as in it, a talker, hostile or dead; the primary's test of the controlled
    /// creature's combat word (0x0070CB47) has no counterpart here.
    #[test]
    fn get_secondary_action_kind_0x0070cc50_a_member_is_always_invalid() {
        use crate::gui::explore_actions::{KIND_INVALID, get_secondary_action_kind};
        let (mut w, area) = controlled_world();
        let member = bystander(&mut w, area);
        set_follower_state(&mut w, member, 1);
        let host = Cursors { talkers: vec![member] };
        assert_eq!(get_secondary_action_kind(&w, &host, member), KIND_INVALID);
        let hero = w.hero();
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        assert_eq!(get_secondary_action_kind(&w, &host, member), KIND_INVALID);
        let fighter = foe(&mut w, area);
        set_follower_state(&mut w, fighter, 1);
        w.set_dead_for_test(fighter, true);
        crate::test_support::creature_data_mut(w.get_mut(fighter).unwrap())
            .corpse
            .body_bag = Some(member);
        assert_eq!(get_secondary_action_kind(&w, &host, fighter), KIND_INVALID);
    }

    /// 0x0070CCC3..0x0070CD08: after the party test the code goes from the game mode straight to slot 0x1D0, +0x790,
    /// +0x4E8 and +0x860 (where the primary's `CMP [ESI+0x7f0],0` at 0x0070CB79 stands): a stealthed hostile gives 4, a
    /// stealthed speaker 3 and a stealthed corpse with a bag 8, where the primary gives 0 for each.
    #[test]
    fn get_secondary_action_kind_0x0070cc50_stealth_is_not_tested() {
        use crate::gui::explore_actions::{
            KIND_ATTACK, KIND_NONE, KIND_TALK, KIND_USE, get_primary_action_kind, get_secondary_action_kind,
        };
        let (mut w, area) = controlled_world();
        let enemy = foe(&mut w, area);
        let speaker = bystander(&mut w, area);
        let corpse = looted_corpse(&mut w, area);
        let host = Cursors { talkers: vec![speaker] };
        for (c, kind) in [(enemy, KIND_ATTACK), (speaker, KIND_TALK), (corpse, KIND_USE)] {
            crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
                .concealment
                .stealth_mode = 1;
            assert_eq!(get_secondary_action_kind(&w, &host, c), kind, "{c}");
            assert_eq!(get_primary_action_kind(&w, &host, c), KIND_NONE, "{c}");
        }
    }

    /// 0x0070CCF5..0x0070CD07: a dead creature gives 8 where its body-bag link (+0x790) is not -1, though the bag holds nothing
    /// or is no longer in the world, and 0 with no link, hostile and a talker though it is.
    #[test]
    fn get_secondary_action_kind_0x0070cc50_a_corpse_is_a_use_while_its_bag_link_is_set() {
        use crate::gui::explore_actions::{KIND_NONE, KIND_USE, get_primary_action_kind, get_secondary_action_kind};
        let (mut w, area) = controlled_world();
        let corpse = looted_corpse(&mut w, area);
        let host = Cursors { talkers: vec![corpse] };
        assert_eq!(get_secondary_action_kind(&w, &host, corpse), KIND_USE);
        // Nothing to take: the primary has nothing to do, the secondary still uses the bag.
        w.set_money(corpse, 0);
        assert_eq!(get_primary_action_kind(&w, &host, corpse), KIND_NONE);
        assert_eq!(get_secondary_action_kind(&w, &host, corpse), KIND_USE);
        // A link to a bag that is gone (no object of that id): still 8.
        crate::test_support::creature_data_mut(w.get_mut(corpse).unwrap())
            .corpse
            .body_bag = Some(0x0BAD_0002_u32);
        assert_eq!(get_secondary_action_kind(&w, &host, corpse), KIND_USE);
        // No link (-1, or none recorded): 0, not an attack or a talk.
        crate::test_support::creature_data_mut(w.get_mut(corpse).unwrap())
            .corpse
            .body_bag = None;
        assert_eq!(get_secondary_action_kind(&w, &host, corpse), KIND_NONE);
        crate::test_support::creature_data_mut(w.get_mut(corpse).unwrap())
            .corpse
            .body_bag = None;
        assert_eq!(get_secondary_action_kind(&w, &host, corpse), KIND_NONE);
    }

    /// 0x0070CD08..0x0070CD1E: a living creature whose cached hostile byte is set gives 4, before the conversation test, in
    /// any mode.
    #[test]
    fn get_secondary_action_kind_0x0070cc50_a_hostile_is_an_attack_before_a_talk() {
        use crate::gui::{
            GameMode,
            explore_actions::{KIND_ATTACK, get_secondary_action_kind},
        };
        let (mut w, area) = controlled_world();
        let enemy = foe(&mut w, area);
        let host = Cursors { talkers: vec![enemy] };
        assert_eq!(get_secondary_action_kind(&w, &host, enemy), KIND_ATTACK);
        w.enter_mode(GameMode::Combat);
        assert_eq!(get_secondary_action_kind(&w, &host, enemy), KIND_ATTACK);
    }

    /// 0x0070CD1F..0x0070CD34: a living creature that is not hostile gives 3 where it has a conversation and the mode is not
    /// combat (1); in combat, or with no conversation, 0.
    #[test]
    fn get_secondary_action_kind_0x0070cc50_a_speaker_is_a_talk_unless_in_combat() {
        use crate::gui::{
            GameMode,
            explore_actions::{KIND_NONE, KIND_TALK, get_secondary_action_kind},
        };
        let (mut w, area) = controlled_world();
        let speaker = bystander(&mut w, area);
        let host = Cursors { talkers: vec![speaker] };
        for mode in [GameMode::Explore, GameMode::Gui, GameMode::Dialog] {
            w.game_mode_controller.set_mode_for_test(mode);
            assert_eq!(get_secondary_action_kind(&w, &host, speaker), KIND_TALK, "{mode:?}");
        }
        w.game_mode_controller.set_mode_for_test(GameMode::Combat);
        assert_eq!(get_secondary_action_kind(&w, &host, speaker), KIND_NONE);
        w.game_mode_controller.set_mode_for_test(GameMode::Explore);
        assert_eq!(get_secondary_action_kind(&w, &Cursors::default(), speaker), KIND_NONE);
    }

    /// The jump table's case 7: an item gives 7.
    #[test]
    fn get_secondary_action_kind_0x0070cc50_an_item_is_kind_7() {
        use crate::gui::explore_actions::{KIND_ITEM, get_secondary_action_kind};
        let (mut w, area) = controlled_world();
        let item = w.add(
            crate::world::state::object::ObjectType::Item,
            "i",
            "i",
            area,
            Vec3::ZERO,
        );
        assert_eq!(get_secondary_action_kind(&w, &Cursors::default(), item), KIND_ITEM);
    }

    /// 0x0070CD4A..0x0070CD7B: an interactive placeable is read by Action1 alone: 0 gives 0 (whatever Action0), 4 (Destroy)
    /// gives 4, any other 8; a placeable whose interactive byte is clear gives 0.
    #[test]
    fn get_secondary_action_kind_0x0070cc50_a_placeable_is_read_by_action1() {
        use crate::gui::explore_actions::{KIND_ATTACK, KIND_NONE, KIND_USE, get_secondary_action_kind};
        let (mut w, area) = controlled_world();
        let host = Cursors::default();
        for (a0, a1, kind) in [
            (1, 0, KIND_NONE),
            (0, 0, KIND_NONE),
            (0, 4, KIND_ATTACK),
            (1, 4, KIND_ATTACK),
            (0, 1, KIND_USE),
            (0, 3, KIND_USE),
            (4, 5, KIND_USE),
        ] {
            let p = offering(&mut w, area, a0, a1);
            assert_eq!(get_secondary_action_kind(&w, &host, p), kind, "{a0} {a1}");
        }
        let shut = offering(&mut w, area, 1, 4);
        w.standing_mut(shut).unwrap().interaction.interactive = false;
        assert_eq!(get_secondary_action_kind(&w, &host, shut), KIND_NONE);
    }

    /// A command of `kind` on `target` (its object 0).
    fn on(kind: i32, target: u32) -> crate::game::commands::CommandData {
        crate::game::commands::CommandData {
            kind,
            objects: vec![target],
            ..crate::game::commands::CommandData::default()
        }
    }

    /// GameModeExplore::GetHostileTargetOfCreature 0x0070F2F0 (0x0070F306..0x0070F314): a dead creature has none, though its
    /// queue and the command under way attack a hostile one.
    #[test]
    fn get_hostile_target_of_creature_0x0070f2f0_a_dead_creature_has_none() {
        use crate::{game::commands::ATTACK, gui::explore_actions::hostile_target_of_creature};
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let enemy = foe(&mut w, area);
        w.orders_mut(hero).unwrap().commands.push_back(on(ATTACK, enemy));
        w.orders_mut(hero).unwrap().current = Some(on(ATTACK, enemy));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(enemy));
        w.set_dead_for_test(hero, true);
        assert_eq!(hostile_target_of_creature(&w, hero), None);
    }

    /// 0x0070F338..0x0070F397: the queue is searched from its back (`ECStack::Top`, then `GetPrev`): of two matching commands
    /// the one at the back is the answer.
    #[test]
    fn get_hostile_target_of_creature_0x0070f2f0_the_queue_is_searched_from_the_back() {
        use crate::{
            game::commands::{ATTACK, USE_ABILITY},
            gui::explore_actions::hostile_target_of_creature,
        };
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let first = foe(&mut w, area);
        let second = foe(&mut w, area);
        w.orders_mut(hero).unwrap().commands.push_back(on(ATTACK, first));
        w.orders_mut(hero).unwrap().commands.push_back(on(USE_ABILITY, second));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(second));
        // One that does not match at the back is passed over to the next toward the front.
        w.orders_mut(hero)
            .unwrap()
            .commands
            .push_back(on(crate::game::commands::MOVE_TO_OBJECT, second));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(second));
        w.orders_mut(hero).unwrap().commands.push_front(on(ATTACK, second));
        w.orders_mut(hero).unwrap().commands.remove(2);
        assert_eq!(hostile_target_of_creature(&w, hero), Some(first));
    }

    /// 0x0070F34A..0x0070F382: only ATTACK (1) and USE_ABILITY (25) count, and only on a creature whose hostile byte is set: a
    /// move to a hostile one, an attack on a friend, on a placeable flagged hostile, on an id with no object, and a command
    /// with no object are all passed over.
    #[test]
    fn get_hostile_target_of_creature_0x0070f2f0_only_an_attack_or_ability_on_a_hostile_creature_counts() {
        use crate::{
            game::commands::{ATTACK, USE_ABILITY},
            gui::explore_actions::hostile_target_of_creature,
        };
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let enemy = foe(&mut w, area);
        let friend = bystander(&mut w, area);
        let chest = offering(&mut w, area, 1, 0);
        for command in [
            on(crate::game::commands::MOVE_TO_OBJECT, enemy),
            on(crate::game::commands::START_CONVERSATION, enemy),
            on(ATTACK, friend),
            on(USE_ABILITY, friend),
            on(ATTACK, chest),
            on(ATTACK, 0x0BAD_0001),
            crate::game::commands::CommandData {
                kind: ATTACK,
                ..crate::game::commands::CommandData::default()
            },
        ] {
            w.orders_mut(hero).unwrap().commands.push_back(command.clone());
            assert_eq!(hostile_target_of_creature(&w, hero), None, "{command:?}");
        }
        for kind in [ATTACK, USE_ABILITY] {
            w.orders_mut(hero).unwrap().commands.push_back(on(kind, enemy));
            assert_eq!(hostile_target_of_creature(&w, hero), Some(enemy), "{kind}");
            w.orders_mut(hero).unwrap().commands.pop_back();
        }
    }

    /// 0x0070F375, 0x0070F3D8: the target's test is `GetCreatureById` then the cached hostile byte (+0x4E8) as stored, the
    /// groups' hostility now aside, and nothing else of the target: a dead hostile target is still the answer.
    #[test]
    fn get_hostile_target_of_creature_0x0070f2f0_reads_the_cached_byte_and_not_the_targets_life() {
        use crate::{game::commands::ATTACK, gui::explore_actions::hostile_target_of_creature};
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let enemy = foe(&mut w, area);
        let group = w.standing(hero).unwrap().allegiance.group;
        w.orders_mut(hero).unwrap().commands.push_back(on(ATTACK, enemy));
        w.set_hostile(group, group + 1, false);
        assert_eq!(
            hostile_target_of_creature(&w, hero),
            Some(enemy),
            "the byte still says hostile"
        );
        w.set_dead_for_test(enemy, true);
        assert_eq!(
            hostile_target_of_creature(&w, hero),
            Some(enemy),
            "dead, still the target"
        );
        crate::test_support::creature_data_mut(w.get_mut(enemy).unwrap())
            .hostility
            .is_hostile = false;
        assert_eq!(hostile_target_of_creature(&w, hero), None);
    }

    /// 0x0070F3A2..0x0070F3E7: with no queued command matching, the command under way is tested the same way; a queued match
    /// wins over it.
    #[test]
    fn get_hostile_target_of_creature_0x0070f2f0_the_command_under_way_comes_after_the_queue() {
        use crate::{
            game::commands::{ATTACK, USE_ABILITY},
            gui::explore_actions::hostile_target_of_creature,
        };
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let queued = foe(&mut w, area);
        let current = foe(&mut w, area);
        let friend = bystander(&mut w, area);
        w.orders_mut(hero).unwrap().current = Some(on(USE_ABILITY, current));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(current));
        w.orders_mut(hero).unwrap().commands.push_back(on(ATTACK, friend));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(current));
        w.orders_mut(hero).unwrap().commands.push_front(on(ATTACK, queued));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(queued));
        // The command under way passes the same test: on a friend it is not the answer.
        w.orders_mut(hero).unwrap().commands.clear();
        w.orders_mut(hero).unwrap().current = Some(on(ATTACK, friend));
        assert_eq!(hostile_target_of_creature(&w, hero), None);
    }

    /// 0x0070F303, 0x0070F3EB: with no command at all, or none matching, the answer is none.
    #[test]
    fn get_hostile_target_of_creature_0x0070f2f0_nothing_matching_is_none() {
        use crate::{game::commands::ATTACK, gui::explore_actions::hostile_target_of_creature};
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        assert_eq!(hostile_target_of_creature(&w, hero), None);
        let friend = bystander(&mut w, area);
        w.orders_mut(hero).unwrap().commands.push_back(on(ATTACK, friend));
        w.orders_mut(hero).unwrap().current = Some(on(ATTACK, friend));
        assert_eq!(hostile_target_of_creature(&w, hero), None);
    }

    /// GameModeExplore::GetHostileTargetOfCreatureId 0x00710B60 (0x00710B75 → 0x00710B83): an id that finds no creature, -1
    /// or one with no object, gives none.
    #[test]
    fn get_hostile_target_of_creature_id_0x00710b60_no_creature_is_none() {
        use crate::{gui::explore_actions::hostile_target_of_creature, scripting::value::OBJECT_INVALID};
        let (w, _) = controlled_world();
        assert_eq!(hostile_target_of_creature(&w, OBJECT_INVALID), None);
        assert_eq!(hostile_target_of_creature(&w, 0x0BAD_0001), None);
    }

    /// 0x00710B7A: an id that finds a creature gives `GetHostileTargetOfCreature`'s answer for that creature's own commands:
    /// of two creatures, only the one attacking a hostile has a target, and a dead one has none.
    #[test]
    fn get_hostile_target_of_creature_id_0x00710b60_answers_for_the_creature_the_id_names() {
        use crate::{game::commands::ATTACK, gui::explore_actions::hostile_target_of_creature};
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let enemy = foe(&mut w, area);
        let other = bystander(&mut w, area);
        w.orders_mut(other).unwrap().commands.push_back(on(ATTACK, enemy));
        assert_eq!(hostile_target_of_creature(&w, other), Some(enemy));
        assert_eq!(hostile_target_of_creature(&w, hero), None);
        w.set_dead_for_test(other, true);
        assert_eq!(hostile_target_of_creature(&w, other), None);
    }

    /// The placeable's first action label, none where `RefreshActionLabels` never wrote it.
    fn label(w: &crate::world::World, p: u32) -> Option<String> {
        w.get(p)
            .unwrap()
            .placeable
            .as_ref()
            .and_then(|h| h.labels.primary_action.text.clone())
    }

    /// 0x0070CDD2, 0x0070CDE0, 0x0070CEEB: an object that is neither a creature (6) nor a placeable (10) is "standard", and
    /// "standard" takes no "_pressed".
    #[test]
    fn get_object_cursor_name_0x0070cda0_another_object_is_standard() {
        use crate::gui::explore_actions::get_object_cursor_name;
        let (mut w, area) = controlled_world();
        for (secondary, act) in [(false, false), (true, false), (false, true), (true, true)] {
            let name = get_object_cursor_name(&mut w, &Cursors::default(), area, secondary, act);
            assert_eq!(name, CURSOR_STANDARD);
        }
    }

    /// 0x0070CDF6-0x0070CE16: the kind is the secondary's (0x0070CC50) with input 0x32 down, else the primary's (0x0070CAD0): a
    /// member of the party the controlled creature is not is "converse" (the primary's talk, 3) and, with the input down,
    /// "standard" (the secondary's -1 on a creature in the party).
    #[test]
    fn get_object_cursor_name_0x0070cda0_a_creature_takes_the_secondary_kind_with_the_input_down() {
        use crate::gui::explore_actions::{CURSOR_CONVERSE, get_object_cursor_name};
        let (mut w, area) = controlled_world();
        let member = bystander(&mut w, area);
        set_follower_state(&mut w, member, 1);
        let host = Cursors::default();
        assert_eq!(
            get_object_cursor_name(&mut w, &host, member, false, false),
            CURSOR_CONVERSE
        );
        assert_eq!(
            get_object_cursor_name(&mut w, &host, member, true, false),
            CURSOR_STANDARD
        );
    }

    /// 0x0070CE20-0x0070CE65 through the click: a hostile creature (kind 4) is "attack", and "standard" once a selected
    /// creature's effects set bit 4 of the party's common flags.
    #[test]
    fn get_object_cursor_name_0x0070cda0_a_hostile_is_attack_until_combat_is_disabled() {
        use crate::{
            game::effects::{EffectData, FLAG_DISABLE_COMBAT},
            gui::explore_actions::{CURSOR_ATTACK, get_object_cursor_name},
        };
        let (mut w, area) = controlled_world();
        let enemy = foe(&mut w, area);
        let host = Cursors::default();
        assert_eq!(
            get_object_cursor_name(&mut w, &host, enemy, false, false),
            CURSOR_ATTACK
        );
        let hero = w.hero();
        *w.effects_mut(hero).unwrap() = vec![EffectData {
            id: 1,
            kind: 1014,
            duration_type: 3,
            creator: hero,
            flags: FLAG_DISABLE_COMBAT,
            ..EffectData::default()
        }]
        .into();
        assert_eq!(
            get_object_cursor_name(&mut w, &host, enemy, false, false),
            CURSOR_STANDARD
        );
        assert_eq!(
            get_object_cursor_name(&mut w, &host, enemy, false, true),
            CURSOR_STANDARD
        );
    }

    /// 0x0070CE6F-0x0070CE93 through the click: a creature with a conversation (kind 3) is "converse", "examine" with its
    /// statue byte (+0xC94) set.
    #[test]
    fn get_object_cursor_name_0x0070cda0_a_speaker_is_converse_and_a_statue_examine() {
        use crate::gui::explore_actions::{CURSOR_CONVERSE, CURSOR_EXAMINE, get_object_cursor_name};
        let (mut w, area) = controlled_world();
        let speaker = bystander(&mut w, area);
        let host = Cursors { talkers: vec![speaker] };
        assert_eq!(
            get_object_cursor_name(&mut w, &host, speaker, false, false),
            CURSOR_CONVERSE
        );
        crate::test_support::creature_data_mut(w.get_mut(speaker).unwrap())
            .statue
            .is_statue = true;
        assert_eq!(
            get_object_cursor_name(&mut w, &host, speaker, false, false),
            CURSOR_EXAMINE
        );
    }

    /// 0x0070CE9D-0x0070CEA9 through the click: a corpse with a body bag, whose secondary kind is 8, is "chest".
    #[test]
    fn get_object_cursor_name_0x0070cda0_a_corpse_with_a_bag_is_chest() {
        use crate::gui::explore_actions::{CURSOR_CHEST, get_object_cursor_name};
        let (mut w, area) = controlled_world();
        let corpse = bystander(&mut w, area);
        let bag = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "bag",
            "bag",
            area,
            Vec3::ZERO,
        );
        crate::test_support::creature_data_mut(w.get_mut(corpse).unwrap())
            .corpse
            .body_bag = Some(bag);
        w.set_dead_for_test(corpse, true);
        let name = get_object_cursor_name(&mut w, &Cursors::default(), corpse, true, false);
        assert_eq!(name, CURSOR_CHEST);
    }

    /// 0x0070CED3 back to 0x0070CEC2 through the click: a creature with nothing to do (kind 0) is "standard".
    #[test]
    fn get_object_cursor_name_0x0070cda0_a_creature_with_no_action_is_standard() {
        use crate::gui::explore_actions::get_object_cursor_name;
        let (mut w, area) = controlled_world();
        let idle = bystander(&mut w, area);
        let host = Cursors::default();
        for secondary in [false, true] {
            assert_eq!(
                get_object_cursor_name(&mut w, &host, idle, secondary, true),
                CURSOR_STANDARD
            );
        }
    }

    /// 0x0070CEFC-0x0070CF03: a placeable whose interactive byte (+0x42C) is clear is "standard": no cell is read and the
    /// controlled creature is not asked, so no label is written.
    #[test]
    fn get_object_cursor_name_0x0070cda0_a_placeable_not_interactive_is_standard_and_asks_nothing() {
        use crate::gui::explore_actions::get_object_cursor_name;
        let (mut w, area) = controlled_world();
        let p = offering(&mut w, area, 1, 1);
        w.standing_mut(p).unwrap().interaction.interactive = false;
        let host = Cursors::default();
        for secondary in [false, true] {
            assert_eq!(
                get_object_cursor_name(&mut w, &host, p, secondary, true),
                CURSOR_STANDARD
            );
        }
        assert_eq!(label(&w, p), None);
    }

    /// 0x0070CF7D-0x0070CFAE: with input 0x32 down the cell is `CursorID`'s at GetAction(1), and the controlled creature is
    /// not asked: an Unlock it cannot do still reads `CursorID`, and no label is written.
    #[test]
    fn get_object_cursor_name_0x0070cda0_a_placeable_with_the_input_down_reads_action1_unasked() {
        use crate::gui::explore_actions::get_object_cursor_name;
        let (mut w, area) = controlled_world();
        let host = Cursors::default();
        let chest = offering(&mut w, area, 1, 4);
        assert_eq!(get_object_cursor_name(&mut w, &host, chest, true, false), "destroy");
        let locked = offering(&mut w, area, 1, 3);
        assert_eq!(get_object_cursor_name(&mut w, &host, locked, true, false), "unlock");
        assert_eq!(label(&w, chest), None);
        assert_eq!(label(&w, locked), None);
    }

    /// 0x0070CF37-0x0070CF71: with input 0x32 up the cell is at GetAction(0), `CursorID`'s where the controlled creature's
    /// `CanPerformPlaceableAction` (0x006A8860) answers true, as it does for any action but Unlock.
    #[test]
    fn get_object_cursor_name_0x0070cda0_a_placeable_reads_action0s_cursor_where_the_creature_can() {
        use crate::gui::explore_actions::get_object_cursor_name;
        let (mut w, area) = controlled_world();
        let chest = offering(&mut w, area, 1, 4);
        let name = get_object_cursor_name(&mut w, &Cursors::default(), chest, false, false);
        assert_eq!(name, "open");
    }

    /// 0x0070CF5C-0x0070CF7B: where `CanPerformPlaceableAction` answers false (an Unlock by a creature with neither the skill
    /// nor the key) the cell is `Disabledcursorid`'s at GetAction(0).
    #[test]
    fn get_object_cursor_name_0x0070cda0_a_placeable_reads_the_disabled_cursor_where_the_creature_cannot() {
        use crate::gui::explore_actions::get_object_cursor_name;
        let (mut w, area) = controlled_world();
        let locked = offering(&mut w, area, 3, 1);
        let name = get_object_cursor_name(&mut w, &Cursors::default(), locked, false, false);
        assert_eq!(name, "disabled_unlock");
    }

    /// 0x0070CF4F-0x0070CF57: with input 0x32 up `CanPerformPlaceableAction` runs, and it ends in `RefreshActionLabels` with
    /// its answer (0x006A88E2): the first label takes the enabled columns where the creature can and the disabled where not.
    #[test]
    fn get_object_cursor_name_0x0070cda0_asking_the_creature_refreshes_the_placeables_labels() {
        use crate::gui::explore_actions::get_object_cursor_name;
        let (mut w, area) = controlled_world();
        let host = Cursors::default();
        let chest = offering(&mut w, area, 1, 0);
        get_object_cursor_name(&mut w, &host, chest, false, false);
        assert_eq!(label(&w, chest).as_deref(), Some("?Label"));
        let locked = offering(&mut w, area, 3, 0);
        get_object_cursor_name(&mut w, &host, locked, false, false);
        assert_eq!(label(&w, locked).as_deref(), Some("?DisabledLabel"));
    }

    /// 0x0070CFAE then 0x0070CFB7: a cell that is the empty string makes the name empty, which is not "standard" and so
    /// takes "_pressed" with the act button down.
    #[test]
    fn get_object_cursor_name_0x0070cda0_an_empty_cell_is_the_empty_name() {
        use crate::gui::explore_actions::get_object_cursor_name;
        let (mut w, area) = controlled_world();
        let p = offering(&mut w, area, 2, 0);
        let host = Cursors::default();
        assert_eq!(get_object_cursor_name(&mut w, &host, p, false, false), "");
        assert_eq!(get_object_cursor_name(&mut w, &host, p, false, true), "_pressed");
    }

    /// 0x0070CFB0-0x0070CFF9: a name other than "standard" exactly takes "_pressed" while input 0x49 is down and is left
    /// while it is up: a creature's name, a placeable's cell, and a cell differing from "standard" only in case.
    #[test]
    fn get_object_cursor_name_0x0070cda0_puts_pressed_on_a_name_while_the_act_button_is_down() {
        use crate::gui::explore_actions::{CURSOR_ATTACK, get_object_cursor_name};
        let (mut w, area) = controlled_world();
        let host = Cursors::default();
        let enemy = foe(&mut w, area);
        assert_eq!(
            get_object_cursor_name(&mut w, &host, enemy, false, false),
            CURSOR_ATTACK
        );
        assert_eq!(
            get_object_cursor_name(&mut w, &host, enemy, false, true),
            "attack_pressed"
        );
        let chest = offering(&mut w, area, 1, 6);
        assert_eq!(get_object_cursor_name(&mut w, &host, chest, false, false), "open");
        assert_eq!(
            get_object_cursor_name(&mut w, &host, chest, false, true),
            "open_pressed"
        );
        assert_eq!(
            get_object_cursor_name(&mut w, &host, chest, true, true),
            "Standard_pressed"
        );
    }

    /// 0x0070CFB7-0x0070CFBE: "standard" never takes "_pressed", a table's cell that reads "standard" among them.
    #[test]
    fn get_object_cursor_name_0x0070cda0_never_puts_pressed_on_standard() {
        use crate::gui::explore_actions::get_object_cursor_name;
        let (mut w, area) = controlled_world();
        let host = Cursors::default();
        let p = offering(&mut w, area, 5, 0);
        assert_eq!(get_object_cursor_name(&mut w, &host, p, false, true), CURSOR_STANDARD);
        let idle = bystander(&mut w, area);
        assert_eq!(
            get_object_cursor_name(&mut w, &host, idle, false, true),
            CURSOR_STANDARD
        );
    }

    /// 0x0070CE20-0x0070CE65: kind 4 is "attack" while the party's common effect flags lack bit 4 (DISABLE_COMBAT), "standard"
    /// with it: a selected creature with combat disabled, or nobody selected (the flags all ones).
    #[test]
    fn get_object_cursor_name_0x0070cda0_attack_is_standard_while_the_party_cannot_fight() {
        use crate::{
            game::effects::{EffectData, FLAG_DISABLE_COMBAT},
            gui::explore_actions::{CURSOR_ATTACK, KIND_ATTACK},
        };
        let (mut w, area) = world();
        let target = creature(&mut w, area, 0, Vec3::ZERO);
        let hero = w.hero();
        w.party_state.selection.put(&[hero]);
        assert_eq!(creature_cursor_name(&w, None, target, KIND_ATTACK), CURSOR_ATTACK);
        *w.effects_mut(hero).unwrap() = vec![EffectData {
            id: 1,
            kind: 1014,
            duration_type: 3,
            creator: hero,
            flags: FLAG_DISABLE_COMBAT,
            ..EffectData::default()
        }]
        .into();
        assert_eq!(creature_cursor_name(&w, None, target, KIND_ATTACK), CURSOR_STANDARD);
        w.effects_mut(hero).unwrap().clear();
        w.party_state.selection.put(&[]);
        assert_eq!(
            creature_cursor_name(&w, None, target, KIND_ATTACK),
            CURSOR_STANDARD,
            "nobody selected: all ones"
        );
    }

    /// 0x0070CE6F-0x0070CE93: kind 3 is "converse", or "examine" for a creature whose statue byte (+0xC94) is set.
    #[test]
    fn get_object_cursor_name_0x0070cda0_talk_is_converse_or_examine_for_a_statue() {
        use crate::gui::explore_actions::{CURSOR_CONVERSE, CURSOR_EXAMINE, KIND_TALK};
        let (mut w, area) = world();
        let speaker = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(creature_cursor_name(&w, None, speaker, KIND_TALK), CURSOR_CONVERSE);
        crate::test_support::creature_data_mut(w.get_mut(speaker).unwrap())
            .statue
            .is_statue = true;
        assert_eq!(creature_cursor_name(&w, None, speaker, KIND_TALK), CURSOR_EXAMINE);
    }

    /// 0x0070CE9D: kind 8 is "chest".
    #[test]
    fn get_object_cursor_name_0x0070cda0_use_is_chest() {
        use crate::gui::explore_actions::{CURSOR_CHEST, KIND_USE};
        let (mut w, area) = world();
        let corpse = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(creature_cursor_name(&w, None, corpse, KIND_USE), CURSOR_CHEST);
    }

    /// 0x0070CEB3-0x0070CEDF: any kind but 4, 3, 8 and -1 (outside the party) is "standard".
    #[test]
    fn get_object_cursor_name_0x0070cda0_other_kinds_are_standard() {
        use crate::gui::explore_actions::{KIND_DESELECT, KIND_ITEM, KIND_NONE, KIND_SELECT};
        let (mut w, area) = world();
        let someone = creature(&mut w, area, 0, Vec3::ZERO);
        for kind in [KIND_NONE, KIND_SELECT, KIND_DESELECT, KIND_ITEM] {
            assert_eq!(creature_cursor_name(&w, None, someone, kind), CURSOR_STANDARD, "{kind}");
        }
    }

    /// `GameModeExplore::HandleMessage_PerformUseObjectMessage` 0x0070BC60 (0x0070BC83): `Orders::UseObject` is called with the
    /// message's object whatever it is (only -1 is skipped, 0x007F6578): a creature's use of an id that is not in the world is queued as
    /// the player's use command, where the app once dropped it before the call.
    #[test]
    fn perform_use_object_0x0070bc60_forwards_an_object_that_is_not_in_the_world() {
        let (mut w, area) = world();
        let user = creature(&mut w, area, 0, Vec3::ZERO);
        perform_use_object(&mut crate::scripting::delivery::functions(&mut w), user, 0x0BAD_0001, 2);
        let queued = w
            .orders(user)
            .unwrap()
            .commands
            .back()
            .cloned()
            .expect("a command queued");
        assert_eq!(queued.kind, crate::game::commands::USE_OBJECT);
        assert_eq!(queued.objects, [0x0BAD_0001]);
        // -1 alone is skipped (0x007F6578).
        let before = w.orders(user).unwrap().commands.len();
        perform_use_object(&mut crate::scripting::delivery::functions(&mut w), user, u32::MAX, 2);
        assert_eq!(w.orders(user).unwrap().commands.len(), before);
    }

    /// 0x0070BC6B..0x0070BC83: the message's +0x4 is `UseObject`'s user and +0x8 its object: the creature user is given the use of
    /// the placeable, with the message's action, and the placeable is given nothing.
    #[test]
    fn perform_use_object_0x0070bc60_orders_the_user_on_the_object_with_the_action() {
        let (mut w, area) = world();
        let user = creature(&mut w, area, 0, Vec3::ZERO);
        let chest = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "chest",
            "chest",
            area,
            Vec3::ZERO,
        );
        perform_use_object(&mut crate::scripting::delivery::functions(&mut w), user, chest, 2);
        let queued = w
            .orders(user)
            .unwrap()
            .commands
            .back()
            .cloned()
            .expect("a command queued");
        assert_eq!(queued.kind, crate::game::commands::USE_OBJECT);
        assert_eq!(queued.objects, [chest]);
        assert_eq!(queued.ints, [2]);
        assert!(w.orders(chest).unwrap().commands.is_empty());
    }

    /// 0x0070BC6B..0x0070BC83 with the fields swapped: a placeable as the user is no creature, so `UseObject` orders nothing
    /// (0x007F65B0): the handler does not reorder its fields.
    #[test]
    fn perform_use_object_0x0070bc60_a_user_that_is_no_creature_is_ordered_nothing() {
        let (mut w, area) = world();
        let creature_id = creature(&mut w, area, 0, Vec3::ZERO);
        let chest = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "chest",
            "chest",
            area,
            Vec3::ZERO,
        );
        perform_use_object(
            &mut crate::scripting::delivery::functions(&mut w),
            chest,
            creature_id,
            2,
        );
        assert!(w.orders(chest).unwrap().commands.is_empty());
        assert!(w.orders(creature_id).unwrap().commands.is_empty());
    }

    /// 0x0070BC64 `MOVZX ECX, word ptr [EAX+0xc]`: only the action's low 16 bits reach `UseObject`, so the use command carries
    /// the action & 0xFFFF.
    #[test]
    fn perform_use_object_0x0070bc60_passes_the_actions_low_word() {
        let (mut w, area) = world();
        let user = creature(&mut w, area, 0, Vec3::ZERO);
        let chest = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "chest",
            "chest",
            area,
            Vec3::ZERO,
        );
        perform_use_object(
            &mut crate::scripting::delivery::functions(&mut w),
            user,
            chest,
            0x0001_0002,
        );
        let queued = w
            .orders(user)
            .unwrap()
            .commands
            .back()
            .cloned()
            .expect("a command queued");
        assert_eq!(queued.kind, crate::game::commands::USE_OBJECT);
        assert_eq!(queued.ints, [2]);
    }

    /// 0x0070BC64 then `UseObject`'s `CMP BX,0x4` (0x007F6586): an action whose low word is 4 is the attack (`Orders::Attack`,
    /// 0x007F6410), whatever its high bits, not a use.
    #[test]
    fn perform_use_object_0x0070bc60_a_low_word_of_4_is_an_attack() {
        let (mut w, area) = world();
        let user = creature(&mut w, area, 0, Vec3::ZERO);
        let chest = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "chest",
            "chest",
            area,
            Vec3::ZERO,
        );
        perform_use_object(
            &mut crate::scripting::delivery::functions(&mut w),
            user,
            chest,
            0x0001_0004,
        );
        let commands = &w.orders(user).unwrap().commands;
        assert!(
            commands
                .iter()
                .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [chest])
        );
        assert!(commands.iter().all(|c| c.kind != crate::game::commands::USE_OBJECT));
    }

    /// AreaObjectsIterator::CollectCandidates 0x007C5430 (0x007C5440, 0x007C5456): with no controlled creature in an area nothing
    /// is collected; with one, only the objects of its area.
    #[test]
    fn area_objects_iterator_collect_candidates_0x007c5430_takes_only_the_controlled_creatures_area() {
        use crate::game::party::selection::set_selection;
        use crate::gui::target_cycle::AreaObjectsIterator;
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        let mut w = World::default();
        let here = w.add(ObjectType::Area, "here", "here", w.module(), Vec3::ZERO);
        let there = w.add(ObjectType::Area, "there", "there", w.module(), Vec3::ZERO);
        let near = w.add(ObjectType::Creature, "near", "near", here, Vec3::ZERO);
        let far = w.add(ObjectType::Creature, "far", "far", there, Vec3::ZERO);
        assert!(AreaObjectsIterator::new(&w).collect_candidates(&w).is_empty());
        set_selection(&mut w, near, false);
        let got = AreaObjectsIterator::new(&w).collect_candidates(&w);
        assert!(got.contains(&near) && !got.contains(&far));
    }

    /// The primary action under the cursor, through [`Cursors`]' tables.
    fn primary(w: &mut crate::world::World, target: u32) {
        let host = Cursors::default();
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&host);
        crate::gui::explore_actions::perform_primary_action(&mut f, &host, target);
    }

    /// GameModeExplore::HandleMessage_PerformPrimaryActionOnTargetUnderCursorMessage 0x007132B0 (0x007132CD, 0x007132DB): the
    /// cursor's object's primary kind is carried out: a hostile gives 4, so the selected member is ordered to attack it and
    /// has it as its attack target.
    #[test]
    fn perform_primary_action_0x007132b0_attacks_a_hostile_under_the_cursor() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let foe = foe(&mut w, area);
        primary(&mut w, foe);
        let o = w.get(hero).unwrap();
        assert!(
            w.orders(hero)
                .unwrap()
                .commands
                .iter()
                .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [foe]),
            "the hero is ordered to attack"
        );
        assert_eq!(crate::test_support::creature_data(o).combat.attack_target(), Some(foe));
    }

    /// 0x007132D5 `PUSH 0x0`: the primary click uses a placeable by its Action0, not its Action1.
    #[test]
    fn perform_primary_action_0x007132b0_uses_a_placeable_by_its_action0() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let chest = offering(&mut w, area, 3, 5);
        primary(&mut w, chest);
        let queued = w.orders(hero).unwrap().commands.back().cloned().expect("a use queued");
        assert_eq!(queued.kind, crate::game::commands::USE_OBJECT);
        assert_eq!(queued.objects, [chest]);
        assert_eq!(queued.ints, [3]);
    }

    /// 0x007132C8 / 0x007132CA: no object under the id (-1, or one not in the world), nothing is done.
    #[test]
    fn perform_primary_action_0x007132b0_does_nothing_without_an_object() {
        let (mut w, _) = controlled_world();
        let hero = w.hero();
        for id in [crate::scripting::value::OBJECT_INVALID, 0x0BAD_0001] {
            primary(&mut w, id);
            assert!(w.orders(hero).unwrap().commands.is_empty());
            assert_eq!(
                crate::test_support::creature_data(w.get(hero).unwrap())
                    .combat
                    .attack_target(),
                None
            );
            assert_eq!(w.party_state.selection.ids(), [hero]);
        }
    }

    /// 0x007132CD on the controlled creature: its kind is 0, so nothing is done.
    #[test]
    fn perform_primary_action_0x007132b0_does_nothing_on_the_controlled_creature() {
        let (mut w, _) = controlled_world();
        let hero = w.hero();
        primary(&mut w, hero);
        assert!(w.orders(hero).unwrap().commands.is_empty());
        assert_eq!(
            crate::test_support::creature_data(w.get(hero).unwrap())
                .combat
                .attack_target(),
            None
        );
        assert_eq!(w.party_state.selection.ids(), [hero]);
    }

    /// GameModeExplore::HandleMessage_PerformDefaultActionOnTargetMessage 0x00713350 (0x0071336C, 0x0071337A): the selected
    /// target's primary kind is carried out: a hostile gives 4, so the selected member is ordered to attack it and has it as
    /// its attack target.
    #[test]
    fn perform_default_action_on_target_0x00713350_attacks_a_hostile_target() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let foe = foe(&mut w, area);
        primary(&mut w, foe);
        let o = w.get(hero).unwrap();
        assert!(
            w.orders(hero)
                .unwrap()
                .commands
                .iter()
                .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [foe]),
            "the hero is ordered to attack"
        );
        assert_eq!(crate::test_support::creature_data(o).combat.attack_target(), Some(foe));
    }

    /// 0x00713374 `PUSH 0x0`: the default action uses a placeable by its Action0, not its Action1.
    #[test]
    fn perform_default_action_on_target_0x00713350_uses_a_placeable_by_its_action0() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let chest = offering(&mut w, area, 3, 5);
        primary(&mut w, chest);
        let queued = w.orders(hero).unwrap().commands.back().cloned().expect("a use queued");
        assert_eq!(queued.kind, crate::game::commands::USE_OBJECT);
        assert_eq!(queued.objects, [chest]);
        assert_eq!(queued.ints, [3]);
    }

    /// 0x0071336C calls GetPrimaryActionKind, not the secondary: a stealthed hostile gives 0, so no attack is ordered
    /// (where the secondary kind would give 4).
    #[test]
    fn perform_default_action_on_target_0x00713350_takes_the_primary_kind_so_stealth_bars_the_attack() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let foe = foe(&mut w, area);
        crate::test_support::creature_data_mut(w.get_mut(foe).unwrap())
            .concealment
            .stealth_mode = 1;
        primary(&mut w, foe);
        assert!(w.orders(hero).unwrap().commands.is_empty());
        assert_eq!(
            crate::test_support::creature_data(w.get(hero).unwrap())
                .combat
                .attack_target(),
            None
        );
    }

    /// 0x00713367 / 0x00713369: no object under the selected id (-1, or one not in the world), nothing is done.
    #[test]
    fn perform_default_action_on_target_0x00713350_does_nothing_without_an_object() {
        let (mut w, _) = controlled_world();
        let hero = w.hero();
        for id in [crate::scripting::value::OBJECT_INVALID, 0x0BAD_0003] {
            primary(&mut w, id);
            assert!(w.orders(hero).unwrap().commands.is_empty());
            assert_eq!(
                crate::test_support::creature_data(w.get(hero).unwrap())
                    .combat
                    .attack_target(),
                None
            );
            assert_eq!(w.party_state.selection.ids(), [hero]);
        }
    }

    /// 0x0071336C on the controlled creature: its primary kind is 0, so nothing is done.
    #[test]
    fn perform_default_action_on_target_0x00713350_does_nothing_on_the_controlled_creature() {
        let (mut w, _) = controlled_world();
        let hero = w.hero();
        primary(&mut w, hero);
        assert!(w.orders(hero).unwrap().commands.is_empty());
        assert_eq!(
            crate::test_support::creature_data(w.get(hero).unwrap())
                .combat
                .attack_target(),
            None
        );
        assert_eq!(w.party_state.selection.ids(), [hero]);
    }

    /// The secondary action under the cursor, through `host`'s tables.
    fn secondary(w: &mut crate::world::World, host: &Cursors, target: u32) {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(host);
        crate::gui::explore_actions::perform_secondary_action(&mut f, host, target);
    }

    /// GameModeExplore::HandleMessage_PerformSecondaryActionOnTargetUnderCursorMessage 0x00713300 (0x0071331D, 0x0071332B): the
    /// cursor's object's secondary kind is carried out: a hostile gives 4, so the selected member is ordered to attack it and
    /// has it as its attack target.
    #[test]
    fn perform_secondary_action_0x00713300_attacks_a_hostile_under_the_cursor() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let foe = foe(&mut w, area);
        secondary(&mut w, &Cursors::default(), foe);
        let o = w.get(hero).unwrap();
        assert!(
            w.orders(hero)
                .unwrap()
                .commands
                .iter()
                .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [foe]),
            "the hero is ordered to attack"
        );
        assert_eq!(crate::test_support::creature_data(o).combat.attack_target(), Some(foe));
    }

    /// 0x00713325 `PUSH 0x1`: the secondary click uses a placeable by its Action1, not its Action0.
    #[test]
    fn perform_secondary_action_0x00713300_uses_a_placeable_by_its_action1() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let chest = offering(&mut w, area, 3, 5);
        secondary(&mut w, &Cursors::default(), chest);
        let queued = w.orders(hero).unwrap().commands.back().cloned().expect("a use queued");
        assert_eq!(queued.kind, crate::game::commands::USE_OBJECT);
        assert_eq!(queued.objects, [chest]);
        assert_eq!(queued.ints, [5]);
    }

    /// 0x0071331D..0x0071332B: a placeable whose Action1 is 4 (Destroy) gives the secondary kind 4, so the selected member is
    /// ordered to attack it, not to use it.
    #[test]
    fn perform_secondary_action_0x00713300_attacks_a_placeable_whose_action1_is_destroy() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let barrel = offering(&mut w, area, 3, 4);
        secondary(&mut w, &Cursors::default(), barrel);
        let o = w.get(hero).unwrap();
        assert!(
            w.orders(hero)
                .unwrap()
                .commands
                .iter()
                .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [barrel]),
            "the hero is ordered to attack"
        );
        assert!(
            !w.orders(hero)
                .unwrap()
                .commands
                .iter()
                .any(|c| c.kind == crate::game::commands::USE_OBJECT),
            "no use"
        );
        assert_eq!(
            crate::test_support::creature_data(o).combat.attack_target(),
            Some(barrel)
        );
    }

    /// 0x00713318 / 0x0071331A: no object under the id (-1, or one not in the world), nothing is done.
    #[test]
    fn perform_secondary_action_0x00713300_does_nothing_without_an_object() {
        let (mut w, _) = controlled_world();
        let hero = w.hero();
        for id in [crate::scripting::value::OBJECT_INVALID, 0x0BAD_0001] {
            secondary(&mut w, &Cursors::default(), id);
            assert!(w.orders(hero).unwrap().commands.is_empty());
            assert_eq!(
                crate::test_support::creature_data(w.get(hero).unwrap())
                    .combat
                    .attack_target(),
                None
            );
            assert_eq!(w.party_state.selection.ids(), [hero]);
        }
    }

    /// 0x0071331D on a member of the party (kind -1, though it has a conversation) or the controlled creature (kind 0):
    /// nothing is done, no order and the selection as it was.
    #[test]
    fn perform_secondary_action_0x00713300_does_nothing_on_a_member_or_the_controlled_creature() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let member = bystander(&mut w, area);
        set_follower_state(&mut w, member, 1);
        let host = Cursors { talkers: vec![member] };
        let selection = w.party_state.selection.ids().to_vec();
        let queued = |w: &crate::world::World, c: u32| w.orders(c).unwrap().commands.len();
        let before = (queued(&w, hero), queued(&w, member));
        for target in [member, hero] {
            secondary(&mut w, &host, target);
            assert_eq!((queued(&w, hero), queued(&w, member)), before, "{target}");
            assert_eq!(
                crate::test_support::creature_data(w.get(hero).unwrap())
                    .combat
                    .attack_target(),
                None
            );
            assert_eq!(
                crate::test_support::creature_data(w.get(member).unwrap())
                    .combat
                    .attack_target(),
                None
            );
            assert_eq!(w.party_state.selection.ids(), selection);
        }
    }

    /// GameModeExplore::HandleMessage_PerformSecondaryActionOnTargetMessage 0x00713390 (0x007133AC, 0x007133BA): the selected
    /// target's secondary kind is carried out: a hostile gives 4, so the selected member is ordered to attack it and has it
    /// as its attack target.
    #[test]
    fn perform_secondary_action_on_target_0x00713390_attacks_a_hostile_target() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let foe = foe(&mut w, area);
        secondary(&mut w, &Cursors::default(), foe);
        let o = w.get(hero).unwrap();
        assert!(
            w.orders(hero)
                .unwrap()
                .commands
                .iter()
                .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [foe]),
            "the hero is ordered to attack"
        );
        assert_eq!(crate::test_support::creature_data(o).combat.attack_target(), Some(foe));
    }

    /// 0x007133B4 `PUSH 0x1`: the secondary action on the target uses a placeable by its Action1, not its Action0.
    #[test]
    fn perform_secondary_action_on_target_0x00713390_uses_a_placeable_by_its_action1() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let chest = offering(&mut w, area, 5, 3);
        secondary(&mut w, &Cursors::default(), chest);
        let queued = w.orders(hero).unwrap().commands.back().cloned().expect("a use queued");
        assert_eq!(queued.kind, crate::game::commands::USE_OBJECT);
        assert_eq!(queued.objects, [chest]);
        assert_eq!(queued.ints, [3]);
    }

    /// 0x007133AC calls GetSecondaryActionKind, which tests no stealth: a stealthed hostile still gives 4 and is attacked,
    /// where the default action (0x00713350, the primary kind) does nothing.
    #[test]
    fn perform_secondary_action_on_target_0x00713390_takes_the_secondary_kind_so_stealth_does_not_bar_the_attack() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let foe = foe(&mut w, area);
        crate::test_support::creature_data_mut(w.get_mut(foe).unwrap())
            .concealment
            .stealth_mode = 1;
        primary(&mut w, foe);
        assert!(
            w.orders(hero).unwrap().commands.is_empty(),
            "the default action does nothing"
        );
        secondary(&mut w, &Cursors::default(), foe);
        let o = w.get(hero).unwrap();
        assert!(
            w.orders(hero)
                .unwrap()
                .commands
                .iter()
                .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [foe])
        );
        assert_eq!(crate::test_support::creature_data(o).combat.attack_target(), Some(foe));
    }

    /// 0x007133A7 / 0x007133A9: no object under the selected id (-1, or one not in the world), nothing is done.
    #[test]
    fn perform_secondary_action_on_target_0x00713390_does_nothing_without_an_object() {
        let (mut w, _) = controlled_world();
        let hero = w.hero();
        for id in [crate::scripting::value::OBJECT_INVALID, 0x0BAD_0004] {
            secondary(&mut w, &Cursors::default(), id);
            assert!(w.orders(hero).unwrap().commands.is_empty());
            assert_eq!(
                crate::test_support::creature_data(w.get(hero).unwrap())
                    .combat
                    .attack_target(),
                None
            );
            assert_eq!(w.party_state.selection.ids(), [hero]);
        }
    }

    /// 0x007133AC on a member of the party (kind -1, though it has a conversation) or the controlled creature (kind 0):
    /// nothing is done, no order and the selection as it was.
    #[test]
    fn perform_secondary_action_on_target_0x00713390_does_nothing_on_a_member_or_the_controlled_creature() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let member = bystander(&mut w, area);
        set_follower_state(&mut w, member, 1);
        let host = Cursors { talkers: vec![member] };
        let selection = w.party_state.selection.ids().to_vec();
        let queued = |w: &crate::world::World, c: u32| w.orders(c).unwrap().commands.len();
        let before = (queued(&w, hero), queued(&w, member));
        for target in [member, hero] {
            secondary(&mut w, &host, target);
            assert_eq!((queued(&w, hero), queued(&w, member)), before, "{target}");
            assert_eq!(
                crate::test_support::creature_data(w.get(member).unwrap())
                    .combat
                    .attack_target(),
                None
            );
            assert_eq!(w.party_state.selection.ids(), selection);
        }
    }

    /// `kind` carried out on `target` (GameModeExplore::PerformActionOnTarget 0x00712830), `secondary` its third argument,
    /// with `data` for the tables.
    fn perform(
        w: &mut crate::world::World,
        data: &dyn crate::world::game::Data,
        target: u32,
        kind: i32,
        secondary: bool,
    ) {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(data);
        crate::gui::explore_actions::perform_action_on_target(&mut f, target, kind, secondary);
    }

    /// commands.gda, for the orders of a talk or an attack.
    fn gda() -> &'static dyn crate::world::game::Data {
        &crate::game::commands::queue::CommandsGda
    }

    /// The hero (controlled, first) and a second member, both selected.
    fn two_selected(w: &mut crate::world::World, area: u32) -> (u32, u32) {
        let hero = w.hero();
        let second = bystander(w, area);
        set_follower_state(w, second, 1);
        w.party_state.selection.put(&[hero, second]);
        (hero, second)
    }

    /// Bars `member`'s orders: an effect with `FLAG_DISABLE_INPUT` (0x80, the filter `PUSH 0x80` at 0x007128D5).
    fn bar_orders(w: &mut crate::world::World, member: u32) {
        w.effects_mut(member).unwrap().push(crate::game::effects::EffectData {
            flags: crate::game::effects::FLAG_DISABLE_INPUT,
            ..crate::game::effects::EffectData::default()
        });
    }

    fn kinds_queued(w: &crate::world::World, c: u32) -> Vec<i32> {
        w.orders(c).unwrap().commands.iter().map(|q| q.kind).collect()
    }

    /// 0x007128D0..0x00712924: kind 3 gives the first filtered member `Orders::Talk` on the target: a conversation with it.
    #[test]
    fn perform_action_on_target_0x00712830_talk_orders_the_first_member_to_converse() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let npc = bystander(&mut w, area);
        perform(&mut w, gda(), npc, crate::gui::explore_actions::KIND_TALK, false);
        let q = w
            .orders(hero)
            .unwrap()
            .commands
            .back()
            .cloned()
            .expect("a conversation queued");
        assert_eq!(q.kind, crate::game::commands::START_CONVERSATION);
        assert_eq!(q.objects, [npc]);
    }

    /// 0x007128E7 / 0x007128F6: kind 3 with no member able to take orders orders nothing.
    #[test]
    fn perform_action_on_target_0x00712830_talk_with_no_member_orders_nothing() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let npc = bystander(&mut w, area);
        bar_orders(&mut w, hero);
        perform(&mut w, gda(), npc, crate::gui::explore_actions::KIND_TALK, false);
        assert!(w.orders(hero).unwrap().commands.is_empty());
        w.party_state.selection.put(&[]);
        perform(&mut w, gda(), npc, crate::gui::explore_actions::KIND_TALK, false);
        assert!(w.orders(hero).unwrap().commands.is_empty());
    }

    /// 0x0071290C `operator[](0)`: only the first filtered member talks; a barred first member is passed over for the next.
    #[test]
    fn perform_action_on_target_0x00712830_talk_is_the_first_filtered_members_alone() {
        let (mut w, area) = controlled_world();
        let (hero, second) = two_selected(&mut w, area);
        let npc = bystander(&mut w, area);
        perform(&mut w, gda(), npc, crate::gui::explore_actions::KIND_TALK, false);
        assert_eq!(kinds_queued(&w, hero), [crate::game::commands::START_CONVERSATION]);
        assert!(kinds_queued(&w, second).is_empty());
        w.orders_mut(hero).unwrap().commands.clear();
        bar_orders(&mut w, hero);
        perform(&mut w, gda(), npc, crate::gui::explore_actions::KIND_TALK, false);
        assert!(kinds_queued(&w, hero).is_empty());
        assert_eq!(kinds_queued(&w, second), [crate::game::commands::START_CONVERSATION]);
    }

    /// 0x00712B70..0x00712C0F: kind 4 orders every filtered member to attack the target (ATTACK, object 0 the target).
    #[test]
    fn perform_action_on_target_0x00712830_attack_orders_every_member() {
        let (mut w, area) = controlled_world();
        let (hero, second) = two_selected(&mut w, area);
        let enemy = foe(&mut w, area);
        perform(&mut w, gda(), enemy, crate::gui::explore_actions::KIND_ATTACK, false);
        for m in [hero, second] {
            assert!(
                w.orders(m)
                    .unwrap()
                    .commands
                    .iter()
                    .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [enemy]),
                "{m} ordered to attack"
            );
        }
    }

    /// 0x00712BDF..0x00712C05: after its order each member's attack target (combat data +4) is the target.
    #[test]
    fn perform_action_on_target_0x00712830_attack_sets_each_members_attack_target() {
        let (mut w, area) = controlled_world();
        let (hero, second) = two_selected(&mut w, area);
        let enemy = foe(&mut w, area);
        perform(&mut w, gda(), enemy, crate::gui::explore_actions::KIND_ATTACK, false);
        for m in [hero, second] {
            assert_eq!(
                crate::test_support::creature_data(w.get(m).unwrap())
                    .combat
                    .attack_target(),
                Some(enemy)
            );
        }
    }

    /// 0x00712B60 `PUSH 0x80`: a member whose effects bar orders is neither ordered nor given the attack target.
    #[test]
    fn perform_action_on_target_0x00712830_attack_skips_a_barred_member() {
        let (mut w, area) = controlled_world();
        let (hero, second) = two_selected(&mut w, area);
        let enemy = foe(&mut w, area);
        bar_orders(&mut w, second);
        perform(&mut w, gda(), enemy, crate::gui::explore_actions::KIND_ATTACK, false);
        assert_eq!(
            crate::test_support::creature_data(w.get(hero).unwrap())
                .combat
                .attack_target(),
            Some(enemy)
        );
        assert!(w.orders(second).unwrap().commands.is_empty());
        assert_eq!(
            crate::test_support::creature_data(w.get(second).unwrap())
                .combat
                .attack_target(),
            None
        );
    }

    /// 0x00712D1E..0x00712D45: kind 5 selects the target alone (`CCParty::Select(target, 0)`).
    #[test]
    fn perform_action_on_target_0x00712830_select_selects_the_target_alone() {
        let (mut w, area) = controlled_world();
        let member = bystander(&mut w, area);
        set_follower_state(&mut w, member, 1);
        perform(&mut w, gda(), member, crate::gui::explore_actions::KIND_SELECT, false);
        assert_eq!(w.party_state.selection.ids(), [member]);
    }

    /// 0x00712D57..0x00712D7C: kind 6 takes the target out of the selection (`CCParty::Deselect`), the rest kept.
    #[test]
    fn perform_action_on_target_0x00712830_deselect_takes_the_target_out() {
        let (mut w, area) = controlled_world();
        let (hero, second) = two_selected(&mut w, area);
        perform(&mut w, gda(), second, crate::gui::explore_actions::KIND_DESELECT, false);
        assert_eq!(w.party_state.selection.ids(), [hero]);
    }

    /// 0x00712C81..0x00712CD4: kind 8 on a placeable orders the first member to use it with its action for the third
    /// argument: Action0 with 0, Action1 with 1; the second member is not ordered.
    #[test]
    fn perform_action_on_target_0x00712830_use_takes_the_placeables_action_by_the_third_argument() {
        let (mut w, area) = controlled_world();
        let (hero, second) = two_selected(&mut w, area);
        let host = Cursors::default();
        for (secondary, action) in [(false, 3), (true, 5)] {
            let chest = offering(&mut w, area, 3, 5);
            w.orders_mut(hero).unwrap().commands.clear();
            perform(&mut w, &host, chest, crate::gui::explore_actions::KIND_USE, secondary);
            let q = w.orders(hero).unwrap().commands.back().cloned().expect("a use queued");
            assert_eq!(
                (q.kind, q.objects, q.ints),
                (crate::game::commands::USE_OBJECT, vec![chest], vec![action])
            );
            assert!(w.orders(second).unwrap().commands.is_empty());
        }
    }

    /// 0x00712C9A `TEST AX,AX / JZ`: an action of 0 for the slot asked orders no use.
    #[test]
    fn perform_action_on_target_0x00712830_use_with_action_0_orders_nothing() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let host = Cursors::default();
        let chest = offering(&mut w, area, 3, 0);
        perform(&mut w, &host, chest, crate::gui::explore_actions::KIND_USE, true);
        assert!(w.orders(hero).unwrap().commands.is_empty());
        let other = offering(&mut w, area, 0, 5);
        perform(&mut w, &host, other, crate::gui::explore_actions::KIND_USE, false);
        assert!(w.orders(hero).unwrap().commands.is_empty());
    }

    /// 0x00712C14..0x00712C53: kind 8 on a dead creature whose bag link names a placeable in the world uses the bag, with
    /// the bag's action.
    #[test]
    fn perform_action_on_target_0x00712830_use_on_a_corpse_uses_its_body_bag() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let corpse = looted_corpse(&mut w, area);
        let bag = crate::test_support::creature_data(w.get(corpse).unwrap())
            .corpse
            .body_bag
            .unwrap();
        perform(
            &mut w,
            &Cursors::default(),
            corpse,
            crate::gui::explore_actions::KIND_USE,
            false,
        );
        let q = w.orders(hero).unwrap().commands.back().cloned().expect("a use queued");
        assert_eq!(
            (q.kind, q.objects, q.ints),
            (crate::game::commands::USE_OBJECT, vec![bag], vec![1])
        );
    }

    /// 0x00712C3D / 0x00712C4D: a dead creature with no bag link, or a link to an object no longer in the world, stays the
    /// target; a creature's slot 0x100 answers 0, so no use is ordered.
    #[test]
    fn perform_action_on_target_0x00712830_use_on_a_corpse_without_a_bag_orders_nothing() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let corpse = looted_corpse(&mut w, area);
        for link in [None, Some(0x0BAD_0005)] {
            match link {
                None => {
                    crate::test_support::creature_data_mut(w.get_mut(corpse).unwrap())
                        .corpse
                        .body_bag = None
                }
                Some(l) => {
                    crate::test_support::creature_data_mut(w.get_mut(corpse).unwrap())
                        .corpse
                        .body_bag = Some(l as u32)
                }
            }
            perform(
                &mut w,
                &Cursors::default(),
                corpse,
                crate::gui::explore_actions::KIND_USE,
                false,
            );
            assert!(w.orders(hero).unwrap().commands.is_empty(), "{link:?}");
        }
    }

    /// 0x00712C6C / 0x00712C7B: kind 8 with no member able to take orders orders nothing.
    #[test]
    fn perform_action_on_target_0x00712830_use_with_no_member_orders_nothing() {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let chest = offering(&mut w, area, 3, 5);
        bar_orders(&mut w, hero);
        perform(
            &mut w,
            &Cursors::default(),
            chest,
            crate::gui::explore_actions::KIND_USE,
            false,
        );
        assert!(w.orders(hero).unwrap().commands.is_empty());
    }

    /// 0x007128B5 `CMP EAX,0x5 / JA` (the default 0x00712D8E): kinds 0, 1, 2, 7 and past 8 do nothing, on a hostile and on
    /// a placeable alike: no order, no attack target, the selection as it was.
    #[test]
    fn perform_action_on_target_0x00712830_any_other_kind_does_nothing() {
        let (mut w, area) = controlled_world();
        let (hero, second) = two_selected(&mut w, area);
        let enemy = foe(&mut w, area);
        let chest = offering(&mut w, area, 3, 5);
        let host = Cursors::default();
        for kind in [
            crate::gui::explore_actions::KIND_NONE,
            1,
            2,
            crate::gui::explore_actions::KIND_ITEM,
            9,
            crate::gui::explore_actions::KIND_INVALID,
        ] {
            for target in [enemy, chest, second] {
                perform(&mut w, &host, target, kind, false);
                for m in [hero, second] {
                    assert!(w.orders(m).unwrap().commands.is_empty(), "kind {kind}");
                    assert_eq!(
                        crate::test_support::creature_data(w.get(m).unwrap())
                            .combat
                            .attack_target(),
                        None
                    );
                }
                assert_eq!(w.party_state.selection.ids(), [hero, second]);
            }
        }
    }
}
