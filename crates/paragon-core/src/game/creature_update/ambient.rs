use crate::game::combat::CreatureData;
use crate::math::Vec3;
use crate::tables::ambient_anim_patterns;
use crate::world::World;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::script_variables::{Locals, ScriptState};

/// sys_ambient_h's state bits.
pub(super) const AMBIENT_ENABLED: i32 = 0x01;
pub(super) const AMBIENT_SPAWNSTART: i32 = 0x02;
pub(super) const AMBIENT_RUNNING: i32 = 0x40;

/// `CCCreature::Update::s_ambientContinuePeriodMs`: the float 3000.0 at 0x00B106AC, compared at 0x006BE616 (past it
/// strictly: `TEST AH, 0x41` skips at or below), the AMBIENT_CONTINUE clock's period in milliseconds.
const AMBIENT_PERIOD_MS: f32 = 3000.0;

/// `CCParty::FindMemberWithinRange2D`'s squared range as the update asks it: the float 2500.0 at 0x00B0FC58 (loaded at
/// 0x006BE647), 50 m.
pub(super) const AMBIENT_RANGE_SQUARED: f32 = 2500.0;

fn state_flags(locals: &Locals) -> i32 {
    locals.ints.get("AMBIENT_SYSTEM_STATE").copied().unwrap_or(0)
}

/// `CCParty::FindMemberWithinRange2D` (0x00630120): the first creature of the active party, in its order (+0x234, the
/// order they joined), whose flat squared distance from `at` is strictly below `range_squared`; any area, alive or
/// dead. A member id that is no creature (`CClientExoApp::GetCreatureById` 0x005D58C0 answers null, 0x0063018E) is
/// passed over.
pub fn member_within_range_2d(world: &World, at: Vec3, range_squared: f32) -> Option<u32> {
    let ecs = world.ecs();
    world.party_state().membership.active().iter().copied().find(|&m| {
        let Some(entity) = world.entity_of(m) else {
            return false;
        };
        let Ok(entity_ref) = ecs.get_entity(entity) else {
            return false;
        };
        // 0x0063018C `TEST EAX, EAX; JZ`: no creature by that id, the next member.
        if !entity_ref
            .get::<Object>()
            .is_some_and(|o| o.kind == ObjectType::Creature)
        {
            return false;
        }
        let Some(m_place) = entity_ref.get::<Place>() else {
            return false;
        };
        // 0x00630120: `dx * dx + dy * dy + 0.0 < rangeSquared` (the update's 2500.0, 0x00B0FC58).
        let (dx, dy) = (at.x - m_place.position.x, at.y - m_place.position.y);
        dx * dx + dy * dy < range_squared
    })
}

/// Whether the creature's update takes the ambient branch (0x006BE5A0-0x006BE6D7): not in the party
/// (`CCParty::IsInParty` == 1) and its AMBIENT_SYSTEM_STATE local with ENABLED (0x01). Such a creature twitches from
/// there, whatever its Combatant and statue bytes, and not from the statue block.
pub fn ambient_branch(world: &World, id: u32) -> bool {
    !crate::game::party::membership::in_party(world, id)
        && world
            .script_state(id)
            .is_some_and(|o| state_flags(&o.locals) & AMBIENT_ENABLED != 0)
}

/// The ambient branch of one creature's update (`CCCreature::Update` 0x006BE4B0, 0x006BE5A0-0x006BE6D7), at its turn:
/// for a creature whose update runs and that takes the branch ([`ambient_branch`]), the update's milliseconds
/// (`ObjectTimer` +8) are added to its clock (+0xC84); strictly past 3000 the clock is zeroed and, unless the state has
/// RUNNING (0x40), the first member of the active party in its order within 50 m in x and y, strictly
/// (`CCParty::FindMemberWithinRange2D` 0x00630120: any area, alive or dead), is looked for. With one,
/// EVENT_TYPE_AMBIENT_CONTINUE (1026), creator and target the creature and object 0 that member, is run at once on the
/// creature's script (`RunEventScript` 0x00698960), so the creatures after it in the pass see what it did. A creature
/// that does not take the branch keeps its clock.
pub fn ambient(
    world: &mut World,
    scripts: &mut dyn crate::scripting::events::Scripts,
    data: &dyn crate::world::game::Data,
    id: u32,
    frame_ms: f32,
    done: &mut crate::scripting::events::Dispatched,
) {
    // Run where the turn's ambient flag is set ([`crate::world_update::Turn::ambient`]: 0x006BE5C2 `JNZ 0x006BE6D7`, in
    // the party; 0x006BE5EC `TEST CL, 0x1; SETG AL` ... `JZ 0x006BE6D7`, the state's ENABLED bit).
    let Some(entity) = world.entity_of(id) else { return };
    let ms = world.update_ms(id, frame_ms);
    let Ok(mut entity_mut) = world.ecs_mut().get_entity_mut(entity) else {
        return;
    };
    let Some(at) = entity_mut.get::<Place>().map(|p| p.position) else {
        return;
    };
    if !entity_mut.contains::<ScriptState>() {
        return;
    }
    let Some(mut c) = entity_mut.get_mut::<CreatureData>() else {
        return;
    };
    // 0x006BE5FE-0x006BE610: +0xC84 += the ObjectTimer ms; 0x006BE616 `FCOMP [0x00B106AC]; TEST AH, 0x41; JNZ` past it
    // only strictly; 0x006BE62A-0x006BE62C zeroed; 0x006BE627 `TEST CL, 0x40` ... 0x006BE632 `JNZ` (RUNNING sends
    // none).
    c.timers.ambient_ms += ms;
    if c.timers.ambient_ms <= AMBIENT_PERIOD_MS {
        return;
    }
    c.timers.ambient_ms = 0.0;
    let state = entity_mut.get::<ScriptState>().map_or(0, |s| state_flags(&s.locals));
    if state & AMBIENT_RUNNING != 0 {
        return;
    }
    // 0x006BE65F `CALL CCParty::FindMemberWithinRange2D`, 0x006BE664 `TEST AL, AL; JZ` (none near: nothing); the event
    // 0x402 at 0x006BE69B, creator +0x24 and target +0x28 the creature, object 0 the member (0x006BE6B8), run by
    // `CCObject::RunEventScript` at 0x006BE6CB.
    let Some(member) = member_within_range_2d(world, at, AMBIENT_RANGE_SQUARED) else {
        return;
    };
    let event = crate::scripting::event_types::ambient_continue::event(id, member);
    crate::scripting::events::run_event_now(world, scripts, data, done, id, event);
}

/// ambient_anim_patterns' number among the m2da tables (`PUSH 0xAA` at 0x006A2748).
#[cfg(test)]
pub(super) use ambient_anim_patterns::ID as TABLE_AMBIENT;

/// `CCCreature::ChooseAmbientIdle` (0x006A26D0), run at the end of a creature's instance being read (`ReadFields`
/// 0x006C06F0, at 0x006C0BB1, after `ApplySpawnDead` and only for the template's own pass, flag 2): a creature whose
/// AMBIENT_SYSTEM_STATE local has both ENABLED and SPAWNSTART stands in the first pose of its AMBIENT_ANIM_PATTERN, the
/// row ambient_anim_patterns (table 170) gives as `Action0`, as its idle: the row (truncated to an int, 0 or more)
/// followed along TransitionTo to the first looping row, five steps at most, as `CCObject::SetNextAnimation` is then
/// given it, unless that is 0. The pattern must be above 0. Answers the row to set, none where the creature does not.
/// `loops` is `CCObject::IsAnimationLooping` for the creature; `transition_to` is anim_base's TransitionTo.
pub fn ambient_idle_row(
    world: &World,
    data: &dyn crate::world::game::Data,
    creature: u32,
    loops: &dyn Fn(i32) -> bool,
    transition_to: &dyn Fn(i32) -> i32,
) -> Option<i32> {
    let entity = world.entity_of(creature)?;
    let entity_ref = world.ecs().get_entity(entity).ok()?;
    entity_ref.get::<Object>().filter(|o| o.kind == ObjectType::Creature)?;
    let locals = &entity_ref.get::<ScriptState>()?.locals;
    let state = state_flags(locals);
    if state & AMBIENT_ENABLED == 0 || state & AMBIENT_SPAWNSTART == 0 {
        return None;
    }
    let pattern = locals.ints.get("AMBIENT_ANIM_PATTERN").copied().unwrap_or(0);
    if pattern <= 0 {
        return None;
    }
    let row = ambient_anim_patterns::action0(data, pattern)? as i32;
    if row < 0 {
        return None;
    }
    let rows = crate::animation::StateRows {
        state: &|_| 0,
        loops,
        transition_to,
    };
    let row = crate::animation::first_looping_row(&rows, row);
    // SetNextAnimation (0x006956D0) refuses a one-shot even at the five-step limit.
    (row != 0)
        .then_some(row)
        .and_then(|row| crate::animation::next_animation(row, loops))
}
