//! Command start and load dispatch (`CSCommandHandler::Initialize` 0x00747480, `CurrentActionQueue::Read` 0x00747100).

use super::{DrawOn, Entry, SubAction};
use crate::game::carry_out::step::approach_ranged::move_to_object_start;
use crate::game::carry_out::step::interact::interact_start;
use crate::game::carry_out::step::move_to_location::move_to_location_start;
use crate::game::carry_out::step::move_to_points::move_to_points_start;
use crate::game::carry_out::step::play_animation::{PlayAddedBy, PlayAnimationStep};
use crate::game::carry_out::step::talk::start_conversation_start;
use crate::game::carry_out::step::turn::turn_start;
use crate::game::carry_out::step::use_object::use_object_start;
use crate::game::commands::animation::PlayingAnimation;
use crate::game::commands::{CommandData, SHEATHING, SUBACTION_CONJURE, Subaction, WAIT};
use crate::game::performing;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The steps a command's start puts on its owner's list (the start handlers of `CSCommandHandler::Initialize`
/// 0x00747480, each through `AddSubAction` 0x0073D4D0), none where the start adds nothing for this owner
/// ([`adds_nothing`]). `data` is the game's tables, which a talk's and an interaction's starts read (the owner's
/// personal space, the sync table).
/// - a Wait, its one wait (`Commands::WaitStart` 0x00742950: 36 on a copy of the data, byte 0, untimed, its int 0 the
///   milliseconds);
/// - a Sheathing by a creature, the wait of its int 1 and then the draw or sheathe (`Commands::SheathingStart`
///   0x007429F0: 36 with byte 0, then 48 with byte 1);
/// - a move to a location, its delay's wait, the walk and the turn to its facing (0x00745630,
///   [`move_to_location_start`]);
/// - a turn, the turn to its facing (`Commands::TurnStart` 0x00742200, [`turn_start`]);
/// - a move to an object, the walk to it or to a placeable's use spot (0x00746F00, [`move_to_object_start`]);
/// - a use of an object, the walk to its use spot and the use (0x00745920, [`use_object_start`]);
/// - a move through places, its walk through them (0x007457C0, [`move_to_points_start`]);
/// - a conversation, the walk up to the listener, the turn and the talk (0x007452A0, [`start_conversation_start`]);
/// - an interaction, the walk, the turn and the sync animation (0x00743690, [`interact_start`]);
/// - a PlayAnimation, its play with its tree change before or after it ([`play_animation_start`]);
/// - a flight, its choice of clip (`Commands::FlyStart` 0x00742C30: 47 with byte 0);
/// - a jump, its jump (`JumpToObjectStart` 0x007426D0, `JumpToLocationStart` 0x00742770: 32 or 33 with byte 0);
/// - a weapon switch, the switch and the draw that follows it ([`switch_weapon_sets_start`]);
/// - an ExecuteEffect, its pose (`Commands::ExecuteEffectStart` 0x00742B70: 51 with byte 0);
/// - a drive, the keys' drive (`Commands::DriveStart` 0x00745870: 16 with byte 0);
/// - a deathblow, an attack and a use of an ability nothing here: their starts read the owner's body or the scripts'
///   functions (a deathblow's figures and generator; an attack's weapon and spaces, `Commands::AttackStart` 0x00742FD0;
///   a use's checks and clip lengths, `Commands::UseAbilityStart` 0x00743F50) and add their steps themselves
///   (`crate::game::carry_out::step`);
/// - any other kind nothing (`Commands::DefaultStart` 0x007425A0 adds none, and the command ends with success).
pub fn started(world: &World, tables: &dyn Data, object: u32, command: &CommandData) -> Vec<Entry> {
    use crate::game::commands::{
        DRIVE, EXECUTE_EFFECT, FLY, INTERACT, JUMP_TO_LOCATION, JUMP_TO_OBJECT, MOVE_TO_LOCATION, MOVE_TO_OBJECT,
        MOVE_TO_POINTS, PLAY_ANIMATION, START_CONVERSATION, SWITCH_WEAPON_SETS, TURN, USE_OBJECT,
    };
    if adds_nothing(world, object, command) {
        return Vec::new();
    }
    match command.kind {
        WAIT => vec![Entry::giving_way(SubAction::Wait {
            ms: command.get_integer(0),
        })],
        SHEATHING => sheathing_steps(command),
        MOVE_TO_LOCATION => move_to_location_start(world, object, command),
        TURN => turn_start(command),
        MOVE_TO_OBJECT => move_to_object_start(world, object, command),
        USE_OBJECT => use_object_start(world, object, command),
        MOVE_TO_POINTS => move_to_points_start(world, object, command),
        START_CONVERSATION => start_conversation_start(world, tables, object, command),
        INTERACT => interact_start(world, tables, object, command),
        PLAY_ANIMATION => play_animation_start(command),
        FLY => vec![Entry::giving_way(SubAction::Fly)],
        JUMP_TO_OBJECT => vec![Entry::giving_way(SubAction::JumpToObject)],
        JUMP_TO_LOCATION => vec![Entry::giving_way(SubAction::JumpToLocation)],
        SWITCH_WEAPON_SETS => switch_weapon_sets_start(world, object, command),
        EXECUTE_EFFECT => vec![Entry::giving_way(SubAction::ExecuteEffect { kept: None })],
        DRIVE => vec![Entry::giving_way(SubAction::Drive)],
        _ => Vec::new(),
    }
}

/// `Commands::PlayAnimationStart` (0x00744870): the play (37 on the copy of the command's data it makes, byte 1 unless
/// the command's flag 7 is set: `GetFlag(7) == 0`, `SETZ` at 0x0074497B; the idle twitch sets flag 7,
/// `UpdateIdleTwitch` 0x006AB6E0), with the tree change the command carries (sub-action 5, byte 0) at the front for the
/// kinds that put a tree on and at the back for the kind that takes one off
/// ([`crate::game::performing::animation_tree_order`]).
fn play_animation_start(command: &CommandData) -> Vec<Entry> {
    use crate::game::commands::queue::PLAY_INTERRUPTIBLE_FLAG;
    let play = Entry::new(
        SubAction::PlayAnimation(Box::new(PlayAnimationStep::new(
            PlayingAnimation::new(command),
            PlayAddedBy::Command,
        ))),
        !command.flag(PLAY_INTERRUPTIBLE_FLAG),
    );
    match performing::animation_tree_order(command) {
        Some((order, true)) => vec![Entry::giving_way(SubAction::ApplyTree(order)), play],
        Some((order, false)) => vec![play, Entry::giving_way(SubAction::ApplyTree(order))],
        None => vec![play],
    }
}

/// `Commands::SwitchWeaponSetsStart` (0x00743570): the switch (22 on fresh data whose int 0 is the command's, the set
/// after the active one where it has none, `PUSH 0x16` at 0x007435F2), then, where the weapons were drawn when the
/// command began (`CCCombatData::WeaponsDrawn`, CALL 0x00743601, read before either step runs), the draw (48 on fresh
/// data asking a draw, `PUSH 0x30` at 0x0074364B); both with byte 1 (`PUSH 0x1` at 0x007435EB and 0x00743644).
fn switch_weapon_sets_start(world: &World, object: u32, command: &CommandData) -> Vec<Entry> {
    /// `CommandSwitchWeaponSets`'s set when its int 0 is missing: the set after the active one
    /// (`ForScript_SwitchWeaponSet`'s -1).
    const NEXT_WEAPON_SET: i32 = -1;
    let set = command.ints.first().copied().unwrap_or(NEXT_WEAPON_SET);
    let drawn = world.creature(object).is_some_and(|o| o.combat.weapons_drawn());
    let switch = Entry::new(SubAction::SwitchWeaponSet { set }, true);
    if drawn {
        vec![
            switch,
            Entry::new(
                SubAction::DrawOrSheathe {
                    begun: false,
                    on: DrawOn::Draw,
                },
                true,
            ),
        ]
    } else {
        vec![switch]
    }
}

/// The list of a command under way put back by a load, from the sub-actions its save holds (`CurrentActionQueue::Read`
/// 0x00747100 appends each as saved and runs no start):
/// - a use of an ability whose conjure was set up before the save (flag 0 set) comes back as that step counting down
///   what is left of it ([`SubAction::CountedDown`]); any other comes back as a step that begins the use again
///   ([`SubAction::BeginAgain`]: the use's state is not in the records);
/// - any other command, an attack too, comes back with its steps as saved, each with its byte, time and data (the
///   walks' flag 0 a save writes cleared, so each walk is set up again from where its creature stands:
///   `SubAction::Write` 0x00743C70 at 0x00743C9F; an attack's blow set up counting down what is left of it); a list
///   with none of its steps left begins the command's steps again where that needs no world (a wait, a sheathing), else
///   is empty.
///
/// An empty saved list is an empty list: the command is done and ends at its owner's first step.
pub fn loaded(command: &CommandData, saved: Vec<Subaction>) -> Vec<Entry> {
    let Some(front) = saved.first() else {
        return Vec::new();
    };
    if command.kind == crate::game::commands::USE_ABILITY {
        let set_up = saved
            .iter()
            .find(|s| s.kind == SUBACTION_CONJURE && s.data.is_flag_set(0));
        return vec![match set_up {
            Some(s) => Entry {
                action: SubAction::CountedDown { kind: s.kind },
                uninterruptible: s.flag,
                spent_ms: s.elapsed_ms,
                length_ms: s.length_ms,
            },
            None => Entry::new(SubAction::BeginAgain { first: front.kind }, front.flag),
        }];
    }
    let steps: Vec<Entry> = saved.iter().filter_map(|record| Entry::read(command, record)).collect();
    if !steps.is_empty() {
        return steps;
    }
    match command.kind {
        SHEATHING => sheathing_steps(command),
        WAIT => vec![Entry::giving_way(SubAction::Wait {
            ms: command.get_integer(0),
        })],
        _ => Vec::new(),
    }
}

/// A Sheathing's two steps as its start adds them (`Commands::SheathingStart` 0x007429F0): the wait of the command's
/// int 1 milliseconds (36, byte 0, `PUSH 0` at 0x00742A5C), then the draw or sheathe on its data (48, byte 1, `PUSH
/// 0x1` at 0x00742A99).
fn sheathing_steps(command: &CommandData) -> Vec<Entry> {
    vec![
        Entry::giving_way(SubAction::Wait {
            ms: command.ints.get(1).copied().unwrap_or(0),
        }),
        Entry::new(
            SubAction::DrawOrSheathe {
                begun: false,
                on: DrawOn::Command,
            },
            true,
        ),
    ]
}

/// What a draw or sheathe (`CSSubActionHandler::DrawOrSheathe` 0x007A26E0) adds behind it once it has chosen its `step`
/// ([`performing::draw_or_sheathe_step`]): with the row's own clip (sub-action 37 at the front, 0x007A28B8, which the
/// host plays as the draw's own time) sub-action 5 with its flag 0 at the back of the owner's list, uninterruptible
/// (`AddSubAction(5, data, 0, 1, 0)` at 0x007A28CB), which takes the owner's temporary trees off once every step before
/// it is done ([`SubAction::RemoveTemporaryTrees`]); nothing for the unarmed clip or for none. The host calls it where
/// it plays the step, the standing draw's (sub-action 48 on the list) and the use's (`SetWeaponState` 0x007A4F90 with
/// its overlay clear, which puts a 48 in front) alike. Nothing for an owner with no command under way, which has no
/// list.
pub fn queue_temporary_trees_removal(world: &mut World, object: u32, step: performing::StanceStep) {
    if !matches!(step, performing::StanceStep::Clip(_)) {
        return;
    }
    if let Some(o) = world.orders_mut(object)
        && o.current.is_some()
    {
        o.sub_actions.push(Entry::new(SubAction::RemoveTemporaryTrees, true));
    }
}

/// Whether a command's start adds no step for this owner, so that the command is under way with an empty list and ends
/// with success at the owner's next step (`CSCommandHandler::Start` 0x00742DA0 ignores the start's answer;
/// `StepCommands` 0x0073D320 ends a command with an empty list): CommandEquipItem and CommandUnequipItem always (their
/// start, 0x007421D0, answers 1 and adds nothing); a move to an object that is not there (0x00746F00); and the starts
/// that add their steps only through the owner's creature cast (its slot +0x10), for an owner that is no creature: a
/// move to a location (0x00745630), through places (0x007457C0, `JZ` at 0x007457F7), to an object (0x00746F00), a
/// conversation (0x007452A0, `JZ 0x00745606` at 0x00745309), a fly (0x00742C30), a sheathing (0x007429F0), a weapon
/// switch (0x00743570), an ExecuteEffect (0x00742B70), a drive (0x00745870), an attack (0x00742FD0, at 0x00743006) and
/// a use of an ability (0x00743F50, its creature cast tested with its caster's death before anything is added).
pub(crate) fn adds_nothing(world: &World, object: u32, command: &CommandData) -> bool {
    use crate::game::commands::{
        ATTACK, DRIVE, EQUIP_ITEM, EXECUTE_EFFECT, FLY, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS,
        START_CONVERSATION, SWITCH_WEAPON_SETS, UNEQUIP_ITEM, USE_ABILITY,
    };
    let creature = world.get(object).is_some_and(|o| o.kind == ObjectType::Creature);
    match command.kind {
        EQUIP_ITEM | UNEQUIP_ITEM => true,
        MOVE_TO_OBJECT => !creature || command.objects.first().is_none_or(|&t| world.get(t).is_none()),
        MOVE_TO_LOCATION | START_CONVERSATION | MOVE_TO_POINTS | FLY | SHEATHING | SWITCH_WEAPON_SETS
        | EXECUTE_EFFECT | DRIVE | ATTACK | USE_ABILITY => !creature,
        _ => false,
    }
}
