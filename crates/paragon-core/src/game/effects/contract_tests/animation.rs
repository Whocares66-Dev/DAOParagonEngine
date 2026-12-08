//! The effects' requirements: the animation an effect owns and the command that plays it (`EffectList`'s top,
//! `EffectsManager::ApplyEffect`'s animation step, `CCObject::QueueEffectAnimation` and `QueueExecuteEffect`, the
//! pending-effect block of `CCCreature::Update`, sub-action 51, `ReplayEffectAnimation`, `ResumeEffects`' tail, the
//! paralysis handler) and the sync pair (`sync_pair.rs`).

use super::*;
use crate::game::commands::{ATTACK, CLEARED, COMMAND_COMPLETE, CommandData, WAIT};
use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::animation::{
    DEATH_PRIORITY, PARALYZE_PRIORITY, TYPE_PARALYZE, animation_priority, update_execute_effect,
};
use crate::game::effects::life::{EVENT_APPLY, Notify};
use crate::game::effects::sync_pair::{Taken, partner};
use crate::game::effects::{DURATION_EQUIPPED, TYPE_VISUAL_EFFECT};
use crate::game::performing::PAUSE_ROW;
use crate::game::sync::{TYPE_GRABBED, TYPE_GRABBING};

mod creature_update;
mod duration;
mod paralysis;
mod pose;
mod priority;
mod queueing;
mod replay;
mod sync_application;
mod sync_fixtures;
mod sync_release;
mod sync_start;

/// script.ldf's EFFECT_TYPE_KNOCKDOWN (effects.gda: Priority 981, Animation 148) and EFFECT_TYPE_FEIGN_DEATH (Priority
/// 997), the stun (Priority 1, the looping 271) and EffectConeCasting (Priority 2, the looping 258).
const KNOCKDOWN: i32 = 1014;

const FEIGN_DEATH: i32 = 1041;

const STUN: i32 = 1027;

const CONE_CASTING: i32 = 1030;

/// Fixture: an anim_base row that loops and one that plays once (the `Type` bit 0).
const LOOP_ROW: i32 = 600;

const ONE_SHOT_ROW: i32 = 601;

const CONE_USE: i32 = 13002;

/// effects.gda's stun and feign death rows, and the two anim_base rows.
const ANIM_ROWS: Tables = Tables {
    ints: &[
        (136, "Priority", STUN, 1),
        (136, "Priority", FEIGN_DEATH, 997),
        (0, "Type", LOOP_ROW, 1),
        (0, "Type", ONE_SHOT_ROW, 0),
    ],
    ..Tables::NONE
};

/// An effect of the feign death's type with an animation at a stored priority, temporary.
fn ranked(id: i32, animation: i32, priority: i32) -> EffectData {
    EffectData {
        id,
        kind: FEIGN_DEATH,
        animation,
        priority,
        duration_type: DURATION_TEMPORARY,
        ..EffectData::default()
    }
}

/// A creature in no area listing `effects`, in order.
fn listing(effects: Vec<EffectData>) -> (World, u32) {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
    *w.effects_mut(c).unwrap() = effects.into();
    (w, c)
}

/// A creature in an area of its own world, with no command.
fn idle(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
}

/// A world whose installed tables are commands.gda's add behaviours (row 32, ExecuteEffect's: 2, a hard clear), which
/// `QueueExecuteEffect` (0x00695F20) reads for the override -1 it passes.
fn world_with_commands() -> World {
    let mut w = World::default();
    crate::test_support::install_scripts(
        &mut w,
        crate::test_support::NoScript,
        Some(&crate::game::commands::queue::CommandsGda),
    );
    w
}

/// A command of a type, nothing else set.
fn command(kind: i32) -> CommandData {
    CommandData {
        kind,
        ..CommandData::default()
    }
}

/// The kinds of the creature's queued commands, in order.
fn queue_kinds(w: &World, c: u32) -> Vec<i32> {
    commands_of(w, c).iter().map(|q| q.kind).collect()
}

/// effects.gda's knockdown (priority 981, animation 148) and damage rows; the clip of row 148 is 7/6 s in appearance
/// 27's tree (Eluvian read it on the Harrowing's demon) and 1.367 s in the others'.
const KNOCKDOWN_ROWS: Tables = Tables {
    ints: &[
        (136, "Priority", 1014, 981),
        (136, "Animation", 1014, 148),
        // The stun: priority 1, the looping 'dazed' (anim_base 271, Type 1).
        (136, "Priority", 1027, 1),
        (136, "Animation", 1027, 271),
        (0, "Type", 271, 1),
        (104, "Type", 148, 4096),
    ],
    ..Tables::NONE
};

/// The clips of [`KNOCKDOWN_ROWS`]'s row 148.
fn knockdown_clips() -> Clips {
    Clips::default().length(27, 148, 7.0 / 6.0).length(ANY, 148, 1.367)
}

/// effects.gda's EFFECT_TYPE_OVERWHELMING (1043: Priority 10, Animation 2019 `talent_overwhelm`, a one-shot of 3.567 s
/// in the shadow werewolf's tree, `c_shka.tal_ovlm_en_w`) beside the knockdown's and the stun's rows.
const OVERWHELMING: i32 = 1043;

/// The overwhelming effect's rows after `first`'s, then the knockdown's and the stun's.
fn overwhelm_tables(first: TableRows) -> TableRows {
    first
        .int(136, "Priority", OVERWHELMING, 10)
        .int(136, "Animation", OVERWHELMING, 2019)
        .int(104, "Type", 2019, 4096)
        .with(&KNOCKDOWN_ROWS)
}

fn overwhelm_rows() -> Fixture {
    let mut clips = Clips::default().length(ANY, 2019, 3.567);
    clips.0.extend(knockdown_clips().0);
    Fixture::default()
        .tables(overwhelm_tables(TableRows::default()))
        .clips(clips)
}

/// effects.gda's EFFECT_TYPE_CONECASTING (1030: Priority 2, Animation 258 `ua_dcast_loop`, anim_base Type 4097: a loop;
/// read in the GOG install through Eluvian's GetM2DAInt, 2026-10-30).
fn cone_rows() -> Fixture {
    Fixture::default()
        .tables(
            TableRows::default()
                .int(136, "Priority", 1030, 2)
                .int(136, "Animation", 1030, 258)
                .int(0, "Type", 258, 4097),
        )
        .clips(Clips::default().length(ANY, ANY, 0.8))
}

/// How many ExecuteEffect commands an object has, current or queued.
fn execute_effects(world: &World, object: u32) -> usize {
    let o = world.orders(object).unwrap();
    o.current
        .iter()
        .chain(&o.commands)
        .filter(|x| x.kind == EXECUTE_EFFECT)
        .count()
}

/// A paralysis held as `hold_effect` (`EffectsManager::AddEffect` 0x007A1920) lists it, after the handler's apply.
fn held_paralysis(e: EffectData) -> (World, u32) {
    let mut world = World::default();
    let c = drawn(&mut world, "");
    hand(&mut world, None, c, e);
    (world, c)
}

/// An ExecuteEffect (32), static, so a hard clear leaves it.
fn execute_effect_command() -> CommandData {
    CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..Default::default()
    }
}
