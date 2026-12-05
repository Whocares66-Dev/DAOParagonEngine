//! A creature's update as `CCCreature::Update` (0x006BE4B0) gates it: one place for the tests every per-creature pass
//! (perception, threat, regeneration, the heartbeat and roam checks) shares, and the two engine events that function
//! raises itself, EVENT_TYPE_HEARTBEAT2 and EVENT_TYPE_ROAM_DIST_EXCEEDED.
//!
//! The function's shape, read in the exe: nothing at all unless the creature is active (+0x2C5) and, in the dialogue
//! mode, not a participant of the conversation. `World_Update` (0x0064B010) runs it only for the objects of the AI
//! level lists, so a creature at level -1 is not updated ([`crate::ai::ai_level::updated`]). Then, in order: the idle-twitch
//! and ambient timers; the effects' ageing; corpse decay; **if `Combatant` (+0xBD4) is 0**: `UpdatePerception`, and
//! **if the statue byte (+0xC94) is 0**: the threat table, the approach timer, `CheckRoamDistance`, regeneration, the
//! melee rings and the party's update; then, outside both, the heartbeat; then the commands' step.
//!
//! The creature's other per-frame function, vtable slot 0x160 (`CCCreature` 0x006BD4D0, which the address library names
//! `RefreshIsInParty`), runs in the same frames: the throttle, then (outside the Combatant block) the in-party attribute
//! (+0x4F8, from `CCParty::IsInParty`: [`crate::game::party::membership::in_party`]), the movement-sound state ([`movement_sound_gait`]),
//! the animation events, the body tilt and look-at ([`crate::animation::tilt`], [`crate::animation::look_at`]), the corpse decay
//! ([`crate::game::combat::decay`]), the melee rings' centres ([`crate::game::combat::melee_ring`]), and, for a Combatant of 0, the combat
//! attribute (+0x508), the target (+0x518), the stats' cooldowns (`TickCooldowns`, properties.rs), the quickbar, the selection
//! ring, the pool member's state ([`refresh_input_effect_groups`] is its controlled-creature part) and the hand items' stealth; and
//! last the fade and the controller's extents. The attribute reads are the world's own state here; the rest are the host's.

use crate::game::commands::Location;
use crate::math::Vec3;
use crate::scripting::events::EventData;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// script.ldf's `EVENT_TYPE_HEARTBEAT2` and `EVENT_TYPE_ROAM_DIST_EXCEEDED`.
pub const HEARTBEAT2: i32 = crate::scripting::event_types::heartbeat2::KIND;
pub const ROAM_DIST_EXCEEDED: i32 = crate::scripting::event_types::roam_dist_exceeded::KIND;

/// `CheckRoamDistance` (0x006A2D30) looks once its timer (+0xCE8) is past this many milliseconds.
const ROAM_CHECK_MS: f32 = 2000.0;

/// The creature's per-creature timers this module keeps (not saved: the exe's are the constructor's after a load).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UpdateTimers {
    /// The heartbeat's accumulator in seconds (+0xC9C); the interval is `CreatureData::heartbeat` (+0xC98).
    pub heartbeat_s: f32,
    /// The roam check's accumulator in milliseconds (+0xCE8) and whether the creature is beyond its radius and has been
    /// told so (+0xCE4).
    pub roam_ms: f32,
    pub roam_out: bool,
    /// The AMBIENT_CONTINUE clock in milliseconds (+0xC84, [`ambient`]).
    pub ambient_ms: f32,
    /// The party byte (+0xC95, [`party_byte`]), as the statue block last made it.
    pub party_byte: bool,
    /// The hand items' stealth refresh is due (+0x7F8): set by `SetStealthEnabled`, cleared by [`refresh_hand_item_stealth`].
    pub stealth_dirty: bool,
    /// The effects-dirty byte (+0xC3D): set by `MarkEffectsDirty` (0x0069EB30) as the effect list changes and by `InitMembers` (so
    /// a new creature starts with it set), cleared by [`refresh_pool_member_state`].
    pub effects_dirty: bool,
}

impl Default for UpdateTimers {
    fn default() -> Self {
        Self {
            heartbeat_s: 0.0,
            roam_ms: 0.0,
            roam_out: false,
            ambient_ms: 0.0,
            party_byte: false,
            stealth_dirty: false,
            effects_dirty: true,
        }
    }
}

/// `CCCreature::MarkEffectsDirty` (0x0069EB30, the holder's slot 0x34): the creature's effects-dirty byte set, for the next
/// [`refresh_pool_member_state`]. Nothing for an object that is no creature (a placeable's holder has no such byte here).
pub(crate) fn mark_effects_dirty(world: &mut World, holder: u32) {
    if let Some(o) = world.creature_mut(holder) {
        o.timers.effects_dirty = true;
    }
}

/// The effects' flag bit `RefreshPoolMemberState` reads for the quickbar lock (`SHR EAX, 0x8` at 0x006BBD6D).
const FLAG_QUICKBAR_LOCK_SHIFT: u32 = 8;
/// The effects' flag bit it reads for the equipment lock (`SHR EAX, 0x9` at 0x006BBD84).
const FLAG_EQUIPMENT_LOCK_SHIFT: u32 = 9;

/// `CCCreature::RefreshPoolMemberState` (0x006BBCB0), as the client update runs it (`RefreshIsInParty` 0x006BD4D0, CALL at
/// 0x006BD6DC, in the Combatant block): [`refresh_pool_member_state`] for a creature that gets into that block
/// ([`client_update_combatant_block`]).
pub fn refresh_pool_member_state_in_update(world: &mut World, data: Option<&dyn crate::world::game::Data>, id: u32) {
    if client_update_combatant_block(world, id) {
        refresh_pool_member_state(world, data, id);
    }
}

/// `CCCreature::RefreshPoolMemberState` (0x006BBCB0), called by the client update ([`refresh_pool_member_state_in_update`])
/// and, for each member, by the party's GUI pass (`CCParty::UpdateMemberGuiStats` 0x0062FD60, CALL at 0x0062FE2A, with no
/// test of the creature's update): nothing unless the dirty byte (+0xC3D, tested at 0x006BBCE0) is set, which it clears (0x006BBCE6), a party
/// exists (0x006BBD00) and the creature is in the party's pool (`IsInPartyPool` 0x006316F0, CALL 0x006BBD13). Then the quickbar lock of its stats is the effects' flag 8
/// (`SetQuickbarLocked`, CALL 0x006BBD78), the creature's `CanChangeEquipment` (+0x5F4) is NOT flag 9 (`NOT AL` 0x006BBD87, the store
/// at 0x006BBDA3), and the summon-link pair is set from a lone effect of type 0x3F1 (the count at 0x006BBE47 and 0x006BBE55, the stores
/// to 0x006BBED3): with exactly one, `IsSummonedCreature` is 1 and the
/// `SummonedCreatureID` -1 where its object 0 is not the creature, else 0 and its object 1; with none or several, 0 and -1.
/// The paralysis and poison marks (+0x5D4, +0x5E4, `HasParalyzeEffect`, `HasPoisonEffect`), the effect list's refresh and `RebuildBar`
/// are read from the effects where they are used, not kept; the controlled creature's input groups
/// ([`refresh_input_effect_groups`]) are asked of the host by [`crate::game::party::selection::take_input_group_refreshes`]. The flags are those of the effects alone
/// (`GetEffectsFlags` 0x00A64740 adds the appearance's default word, bits 0 and 1).
pub fn refresh_pool_member_state(world: &mut World, data: Option<&dyn crate::world::game::Data>, id: u32) {
    let Some(o) = world.creature_mut(id) else { return };
    if !std::mem::take(&mut o.timers.effects_dirty) {
        return;
    }
    if world.get(world.party()).is_none() || !crate::game::party::membership::in_pool(world, id) {
        return;
    }
    // `GetEffectsFlags` (0x00A64740) starts from the holder's base flags, slot 0xC at 0x00A64749 (the appearance's
    // DefaultEffectFlags, read from the data), whatever its caller.
    let flags = crate::game::effects::queries::effects_flags(world, data, id);
    // `RefreshInputEffectGroups` (0x0069F200), called at 0x006BBDCB..0x006BBDD0 where the controlled creature (-1 with none) is this one.
    if crate::game::party::selection::controlled(world) == id {
        world.party_state.selection.ask_input_group_refresh(id);
    }
    if let Some(bar) = world.interface.quickbars.get_mut(&id) {
        bar.locked = flags >> FLAG_QUICKBAR_LOCK_SHIFT & 1 != 0;
    }
    let Some(effects) = world.effects(id) else { return };
    // The summon link is collected by its type alone (`CollectEffectsMatchingPattern` 0x00A64A80 with `TypeIs`): no validity asked.
    let summoned = crate::game::effects::holder::is_summoned_creature(effects.with_invalid(), id);
    let summoned_id = crate::game::effects::holder::summoned_creature_id(effects.with_invalid(), id);
    let Some(c) = world.creature_mut(id) else { return };
    c.gear.can_change_equipment = flags >> FLAG_EQUIPMENT_LOCK_SHIFT & 1 == 0;
    c.summon_link.is_summoned = summoned;
    c.summon_link.summoned_creature = Some(summoned_id.map_or(-1, |id| id as i32) as u32);
}

/// Whether `CCCreature::Update` runs for the creature at all: a creature in an AI level list (level 0 to 4), active,
/// and not held by a conversation or a cut (`World::update_held`).
pub(crate) fn updates(world: &World, id: u32) -> bool {
    world.get(id).is_some_and(|o| o.kind == ObjectType::Creature)
        && world.activity(id).is_some_and(|a| a.active)
        && crate::ai::ai_level::updated(world, id)
        && !world.update_skipped(id)
}

/// Whether an object's update runs at all this frame: a creature's as [`updates`] says; a placeable's, a trigger's, an item's or
/// an area of effect's (`CCPlaceable::Update` 0x0074DA40, `CCTrigger::Update` 0x00798DB0, `CCItem::Update` 0x00752B40,
/// `CCAreaOfEffectObject::Update` 0x007E4AF0) when it is active (`World_Update` 0x0064B010 skips +0x2C5 clear) and the pass has taken it (or none is made).
pub(crate) fn object_updates(world: &World, id: u32) -> bool {
    match world.get(id) {
        Some(o) if o.kind == ObjectType::Creature => updates(world, id),
        Some(_) => world.activity(id).is_some_and(|a| a.active) && !world.update_skipped(id),
        None => false,
    }
}

/// Whether the client update (slot 0x160, `CCCreature::RefreshIsInParty` 0x006BD4D0), once past its throttle, gets into its
/// `Combatant` (+0xBD4) = 0 block (`CMP [ESI+0xBD4], 0` / `JNZ` at 0x006BD600): the combat and target attributes, the
/// cooldowns, the quickbar, the selection ring, the pool member's state and the hand items' stealth. That is the creature's
/// Combatant alone: the client pass is `ClientAIMaster`'s, over its id list ([`crate::world::objects::scene::client_listed`]), not
/// `CCCreature::Update`'s, so none of [`updates`]' tests (the AI level list, active, the slice's budget, a hold) applies.
pub fn client_update_combatant_block(world: &World, id: u32) -> bool {
    world.creature(id).is_some_and(|o| o.profile.combatant == 0)
}

/// Queues an event to the creature through `AIMaster::AddEventDeltaTime` (0x0064ACE0) with no delay, the creature the
/// entry's caller and its addressee.
pub(crate) fn raise(world: &mut World, creature: u32, event: EventData) {
    world.add_event_delta_time_by(creature, creature, 0, 0, event, None);
}

/// The creature's byte +0xC95 (`CCCreature::GetPartyFlag`, `InPartyByte` 0x0069F140): set in the statue block of its update
/// (0x006BE7BF-0x006BE7E8) to its in-party attribute (+0x4F8, `CCParty::IsInParty`) or `CCParty::IsNonPartyFollower`
/// (0x00631870), and kept between: a statue, a non-combatant or a creature whose update has not run keeps the last.
/// Its readers are the push aside (`CanBePushedAside` 0x006A8D10), a UseAbility's end (0x00746BA0) and the property
/// visual's stealth test (`CCItem::ApplyPropertyVfx` 0x00758FD0), among others.
pub fn party_byte(world: &World, id: u32) -> bool {
    world.creature(id).is_some_and(|o| o.timers.party_byte)
}

/// The statue block's refresh of [`party_byte`] for one creature.
pub(crate) fn refresh_party_byte(world: &mut World, id: u32) {
    let on = crate::game::party::membership::in_party(world, id)
        || crate::game::party::membership::is_non_party_follower(world, id);
    if let Some(o) = world.creature_mut(id) {
        o.timers.party_byte = on;
    }
}

/// The head of the statue block for one creature, at its turn (`CCCreature::Update` 0x006BE4B0), which its
/// `crate::world_update::Turn` runs: the party byte refreshed ([`party_byte`]). 0x006BE7BC (the in-party attribute) `JNZ`
/// or 0x006BE7D4 `CALL CCParty::IsNonPartyFollower` set 0x006BE7E8 `MOV byte [ESI+0xC95], AL`.
pub(crate) fn statue_party_byte(world: &mut World, id: u32) {
    refresh_party_byte(world, id);
}

/// `CheckRoamDistance` (0x006A2D30, in the statue block after the threat table and the approach timer) for one creature at
/// its turn: with a radius (+0xCE0) other than 0, its timer counts the update's milliseconds; once past 2,000 ms the 3-D
/// distance from the roam centre (+0xCD0) to the creature is compared with the radius, within it the flag clears, beyond it
/// and with the flag clear ROAM_DIST_EXCEEDED (97) is queued and the flag set, and the timer is zeroed before it counts the
/// update. `ms` is the frame's, which a world with no pass gives. Run where the turn's statue block runs.
pub(crate) fn check_roam_distance(world: &mut World, id: u32, ms: f32) {
    // The creature's own update time (`ObjectTimer` +8): all the frames since its last update.
    let ms = world.update_ms(id, ms);
    let Some(at) = world.place(id).map(|p| p.position) else {
        return;
    };
    let Some(o) = world.get_mut(id) else { return };
    let (radius, centre) = (
        o.roam_radius,
        o.roam.as_ref().map_or(Vec3::ZERO, |l: &Location| l.position),
    );
    if radius == 0.0 {
        return;
    }
    let Some(c) = o.creature_data_mut() else { return };
    let t = &mut c.timers;
    let mut out = false;
    if t.roam_ms > ROAM_CHECK_MS {
        let d = centre.distance(at);
        // Only a radius below the distance is beyond it (0x006A2DAE `FCOMPP` / `TEST AH,0x5` / `JP`): an unordered compare
        // (a NaN radius or distance) clears the flag as within does.
        if radius.partial_cmp(&d) != Some(std::cmp::Ordering::Less) {
            t.roam_out = false;
        } else if !t.roam_out {
            out = true;
            t.roam_out = true;
        }
        t.roam_ms = 0.0;
    }
    t.roam_ms += ms;
    if out {
        raise(
            world,
            id,
            crate::scripting::event_types::roam_dist_exceeded::left_radius(),
        );
    }
}

/// The heartbeat of one creature's update (outside both blocks, 0x006BE889): with an interval (+0xC98) above 0, the update's
/// seconds are added to +0xC9C and, once strictly past the interval, HEARTBEAT2 (81) is queued with that sum as its float 0
/// and the sum reset to 0. Run for every creature whose update runs (`crate::world_update::turn_of`).
pub(crate) fn heartbeat(world: &mut World, id: u32, ms: f32) {
    let ms = world.update_ms(id, ms);
    let Some(o) = world.creature_mut(id) else { return };
    let Some(interval) = o.heartbeat.filter(|i| *i > 0.0) else {
        return;
    };
    let t = &mut o.timers;
    // 0x006BE89C-0x006BE8AE: the update's seconds (`secs_of_ms`, 0x006BE5B8) added to +0xC9C, as floats.
    t.heartbeat_s += crate::ai::ai_slice::secs_of_ms(ms);
    if t.heartbeat_s > interval {
        let sum = t.heartbeat_s;
        t.heartbeat_s = 0.0;
        raise(world, id, crate::scripting::event_types::heartbeat2::beat(id, sum));
    }
}

/// The statue block's head and the heartbeat for every creature, in the pass's order so far (or by id with no pass): what a
/// test of those two parts alone runs in place of the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn raise_update_events(world: &mut World, ms: f32) {
    let order = if world.slice.has_pass() {
        world.slice.order().to_vec()
    } else {
        world.ids()
    };
    for id in order {
        let Some(turn) = crate::frame::turn_of(world, id) else {
            continue;
        };
        if turn.statue_block {
            statue_party_byte(world, id);
            check_roam_distance(world, id, ms);
        }
        heartbeat(world, id, ms);
    }
}

/// sys_ambient_h's state bits.
const AMBIENT_ENABLED: i32 = 0x01;
const AMBIENT_SPAWNSTART: i32 = 0x02;
const AMBIENT_RUNNING: i32 = 0x40;

/// `CCCreature::Update::s_ambientContinuePeriodMs`: the float 3000.0 at 0x00B106AC, compared at 0x006BE616 (past it
/// strictly: `TEST AH, 0x41` skips at or below), the AMBIENT_CONTINUE clock's period in milliseconds.
const AMBIENT_PERIOD_MS: f32 = 3000.0;

/// `CCParty::FindMemberWithinRange2D`'s squared range as the update asks it: the float 2500.0 at 0x00B0FC58 (loaded at
/// 0x006BE647), 50 m.
const AMBIENT_RANGE_SQUARED: f32 = 2500.0;

/// `CCParty::FindMemberWithinRange2D` (0x00630120): the first creature of the active party, in its order (+0x234, the order
/// they joined), whose flat squared distance from `at` is strictly below `range_squared`; any area, alive or dead. A member
/// id that is no creature (`CClientExoApp::GetCreatureById` 0x005D58C0 answers null, 0x0063018E) is passed over.
pub fn member_within_range_2d(world: &World, at: Vec3, range_squared: f32) -> Option<u32> {
    crate::game::party::membership::members(world).into_iter().find(|&m| {
        world.get(m).zip(world.place(m)).is_some_and(|(m, m_place)| {
            // 0x0063018C `TEST EAX, EAX; JZ`: no creature by that id, the next member.
            if m.kind != ObjectType::Creature {
                return false;
            }
            // 0x00630120: `dx * dx + dy * dy + 0.0 < rangeSquared` (the update's 2500.0, 0x00B0FC58).
            let (dx, dy) = (at.x - m_place.position.x, at.y - m_place.position.y);
            dx * dx + dy * dy < range_squared
        })
    })
}

/// Whether the creature's update takes the ambient branch (0x006BE5A0-0x006BE6D7): not in the party (`CCParty::IsInParty`
/// == 1) and its AMBIENT_SYSTEM_STATE local with ENABLED (0x01). Such a creature twitches from there, whatever its
/// Combatant and statue bytes, and not from the statue block.
pub fn ambient_branch(world: &World, id: u32) -> bool {
    !crate::game::party::membership::in_party(world, id)
        && world
            .script_state(id)
            .and_then(|o| o.locals.ints.get("AMBIENT_SYSTEM_STATE"))
            .is_some_and(|s| s & AMBIENT_ENABLED != 0)
}

/// The ambient branch of one creature's update (`CCCreature::Update` 0x006BE4B0, 0x006BE5A0-0x006BE6D7), at its turn: for a
/// creature whose update runs and that takes the branch ([`ambient_branch`]), the update's milliseconds (`ObjectTimer` +8)
/// are added to its clock (+0xC84); strictly past 3000 the clock is zeroed and, unless the state has RUNNING (0x40), the
/// first member of the active party in its order within 50 m in x and y, strictly (`CCParty::FindMemberWithinRange2D`
/// 0x00630120: any area, alive or dead), is looked for. With one, EVENT_TYPE_AMBIENT_CONTINUE (1026), creator and target the
/// creature and object 0 that member, is run at once on the creature's script (`RunEventScript` 0x00698960), so the
/// creatures after it in the pass see what it did. A creature that does not take the branch keeps its clock.
pub fn ambient(
    world: &mut World,
    scripts: &mut dyn crate::scripting::events::Scripts,
    data: Option<&dyn crate::world::game::Data>,
    id: u32,
    frame_ms: f32,
    done: &mut crate::scripting::events::Dispatched,
) {
    // Run where the turn's ambient flag is set ([`crate::world_update::Turn::ambient`]: 0x006BE5C2 `JNZ 0x006BE6D7`, in the
    // party; 0x006BE5EC `TEST CL, 0x1; SETG AL` ... `JZ 0x006BE6D7`, the state's ENABLED bit).
    let ms = world.update_ms(id, frame_ms);
    let Some(at) = world.place(id).map(|p| p.position) else {
        return;
    };
    let Some(s) = world.script_state(id) else { return };
    let state = s.locals.ints.get("AMBIENT_SYSTEM_STATE").copied().unwrap_or(0);
    let Some(o) = world.get_mut(id) else { return };
    let Some(c) = o.creature_data_mut() else { return };
    // 0x006BE5FE-0x006BE610: +0xC84 += the ObjectTimer ms; 0x006BE616 `FCOMP [0x00B106AC]; TEST AH, 0x41; JNZ` past it
    // only strictly; 0x006BE62A-0x006BE62C zeroed; 0x006BE627 `TEST CL, 0x40` ... 0x006BE632 `JNZ` (RUNNING sends none).
    c.timers.ambient_ms += ms;
    if c.timers.ambient_ms <= AMBIENT_PERIOD_MS {
        return;
    }
    c.timers.ambient_ms = 0.0;
    if state & AMBIENT_RUNNING != 0 {
        return;
    }
    // 0x006BE65F `CALL CCParty::FindMemberWithinRange2D`, 0x006BE664 `TEST AL, AL; JZ` (none near: nothing); the event
    // 0x402 at 0x006BE69B, creator +0x24 and target +0x28 the creature, object 0 the member (0x006BE6B8), run by
    // `CCObject::RunEventScript` at 0x006BE6CB.
    let Some(member) = member_within_range_2d(world, at, AMBIENT_RANGE_SQUARED) else {
        return;
    };
    let event = crate::scripting::event_types::ambient_continue::party_near(id, member);
    crate::scripting::events::run_event_now(world, scripts, data, done, id, event);
}

/// `CCCreature::RefreshInputEffectGroups` (0x0069F200), run on the creatures [`crate::game::party::selection::take_input_group_refreshes`] gives
/// (`RefreshPoolMemberState` 0x006BBCB0 for the controlled creature whose effects changed, `CCParty::SetSelection`
/// 0x006368F0 for the creature selected): `Effect_DisableInput` and `Effect_DisableMovement` are popped from the input
/// modes (`Pop` 0x0088F8B0 at 0x0069F24A and 0x0069F281), whatever the creature, then, by the creature's effects' flags
/// (`GetEffectsFlags` 0x00A64740 at 0x0069F296, [`crate::game::effects::queries::effects_flags`]), `Effect_DisableInput` is pushed for
/// [`crate::game::effects::FLAG_DISABLE_INPUT`] (the low byte's sign bit, `TEST BL, BL; JNS` at 0x0069F29D; `Push` 0x00890D40 at
/// 0x0069F2C3) and `Effect_DisableMovement` for [`crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED`] (`TEST BL, 0x1` at
/// 0x0069F2D5, the push at 0x0069F2FC). The host's modes are handed in.
pub fn refresh_input_effect_groups(
    world: &World,
    data: Option<&dyn crate::world::game::Data>,
    id: u32,
    modes: &mut crate::input::modes::InputModes,
) {
    use crate::input::tables::Group;
    modes.pop(Group::EffectDisableInput);
    modes.pop(Group::EffectDisableMovement);
    let flags = crate::game::effects::queries::effects_flags(world, data, id);
    if flags & crate::game::effects::FLAG_DISABLE_INPUT != 0 {
        modes.push(Group::EffectDisableInput);
    }
    if flags & crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED != 0 {
        modes.push(Group::EffectDisableMovement);
    }
}

/// The draw's modulus (`MOV ECX, 0x64` before the `IDIV` in 0x006A5510).
const RUSTLE_DRAWS: u32 = 100;
/// The double 0.004 at 0x00B0F838 that scales the draw (`FMUL` at 0x006A5676).
const RUSTLE_STEP: f64 = 0.004;
/// The double 0.8 at 0x00B0F830 added to it (`FADD` at 0x006A567C).
const RUSTLE_BASE: f64 = 0.8;

/// A creature's vegetation rustle state (`CCCreature::UpdateVegetationSound` 0x006A5510): where it last rustled (+0x9F0) and the
/// squared distance past which it rustles again (+0xA00). The creature's member initialiser begins them at
/// the origin and 1.0, so the first step in vegetation far from the origin rustles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rustle {
    pub last: Vec3,
    pub threshold: f32,
}

impl Default for Rustle {
    fn default() -> Self {
        Self {
            last: Vec3::ZERO,
            threshold: 1.0,
        }
    }
}

impl Rustle {
    /// Whether a call of 0x006A5510 for a creature at `position` over ground whose vegetation row is `row` (the high nibble of the
    /// ground's byte, +0xB6C) goes on to look a sound up (and, once `Audio::ShouldPlayMovementSound` (0x006A5557) lets it, to
    /// [`Self::rustled`]).
    /// - The squared 3-D distance from the last rustle (0x006A55C9) must be above the threshold: not the path walked, nor
    ///   the horizontal distance alone, so a climb counts and a creature going to and fro rustles nowhere.
    /// - A row of 0 or less (0x006A55DA) ends the call with the place and the threshold as they were: on bare ground the
    ///   next step asks again, and the first one in vegetation rustles.
    pub fn due(&self, position: Vec3, row: i32) -> bool {
        let squared = position.distance_squared(self.last); // 0x006A55C9
        squared > self.threshold && row > 0
    }

    /// The end of a call that went on (0x006A5655), whether the table had a sound for the row or not: the place stored and the
    /// threshold drawn from the C runtime's `rand() % 100` (`draw`, the shared stream, `crt_rand`) as `0.8 + 0.004 * n`.
    pub fn rustled(&mut self, position: Vec3, draw: u32) {
        self.last = position;
        self.threshold = (f64::from(draw % RUSTLE_DRAWS) * RUSTLE_STEP + RUSTLE_BASE) as f32;
    }
}

/// `CCCreature::UpdateVegetationSound` (0x006A5510) for a creature at `position` (its own place: both callers pass none,
/// 0x006A557D) over ground whose vegetation row is `row` (`GetVegetationSoundRow` 0x006A05A0, the high nibble of +0xB6C).
/// It needs `Audio::ShouldPlayMovementSound` (0x006A554D, `allowed`), then the squared distance past the threshold and a
/// row above 0 ([`Rustle::due`]). Then it looks the row up in
/// sound_vegetation_type under the creature's sound size (`sound`, the table's slot 0x20 at 0x006A5629) and renews the place
/// and the threshold whether or not a sound was found (0x006A5649, one `rand()` of `random`'s C runtime stream). The answer is
/// the event to play at `position` (`ForScript_PlaySound(name, &position, 0, 0)` 0x006A5644), none for no sound.
pub fn update_vegetation_sound(
    rustle: &mut Rustle,
    position: Vec3,
    row: i32,
    random: &mut crate::random::Randoms,
    allowed: bool,
    sound: impl FnOnce(i32) -> Option<String>,
) -> Option<String> {
    if !allowed || !rustle.due(position, row) {
        return None;
    }
    let path = sound(row);
    rustle.rustled(position, random.crt_rand());
    path
}

/// The model level `Audio::ShouldPlayMovementSound` (0x007C4A80) quiets a medium or small creature at (`CMP EAX, 0x3` at
/// 0x007C4AA3): the farthest of the four.
pub const MOVEMENT_SOUND_QUIET_LEVEL: i32 = 3;

/// Whether a creature's footsteps, foley and vegetation sounds play (`Audio::ShouldPlayMovementSound` 0x007C4A80, called by
/// `BuildMovementSoundKey` 0x0069E818, `UpdateVegetationSound` 0x006A554D and `BuildFootDownSoundKey` 0x006AAADD): never
/// refused for a creature whose `Sound_Monster_Size` (+0x934) is not Medium or Small (the hashes 0x0D0ED12A and 0xCE0A5368,
/// DAOLib dev/AUDIO.md 8.3), nor for one whose `model_level` is not [`MOVEMENT_SOUND_QUIET_LEVEL`]: what its slot 0x64 on its
/// +0x70 interface answers (`CCObject::GetModelLodLevel` 0x00695DE0, [`crate::world::World::get_model_lod_level`]: the model's +0x150,
/// -1 for no model). At that level such a creature is heard only in a conversation or a cutscene (`GetGameMode` 0x005D5E70
/// answering 4 or 5; its -1 for no mode object is neither): the party's own footsteps are not played from the far lod of an
/// explore frame.
///
/// Left: the null `g_clientExoApp` (0x00C327EC, `JZ` at 0x007C4AB0), which answers false; the app exists for the whole of play.
pub fn should_play_movement_sound(size: &str, model_level: i32, mode: crate::gui::GameMode) -> bool {
    let medium_or_small = size.eq_ignore_ascii_case("Medium") || size.eq_ignore_ascii_case("Small");
    if medium_or_small && model_level == MOVEMENT_SOUND_QUIET_LEVEL {
        return matches!(mode, crate::gui::GameMode::Dialog | crate::gui::GameMode::Cutscene);
    }
    true
}

/// The appearance (apr_base row, the word at [+0x7B0]+0x58) whose controlled creature `BuildFootDownSoundKey` (0x006AAAA0)
/// gives no footstep while its movement-sound gait is above 0 (`CMP AX, 0xC` at 0x006AAB02).
pub const FOOT_DOWN_SILENT_APPEARANCE: i32 = 12;

/// `CCCreature::BuildFootDownSoundKey` (0x006AAAA0), after `ShouldPlayMovementSound` agreed: whether it builds the footstep key: it does not for the controlled creature (`IsControlled` 0x006A7D30, `JZ` 0x006AAAF6) of appearance 12 (`JNZ`
/// 0x006AAB06) whose gait (+0x954) is above 0 (`JNP` 0x006AAB15, taken for 0 < gait; a NaN gait builds the key).
pub fn build_foot_down_sound_key(controlled: bool, appearance: i32, gait: f32) -> bool {
    !(controlled && appearance == FOOT_DOWN_SILENT_APPEARANCE && gait > 0.0)
}

/// The movement-sound state's gait, +0x954 (`CCCreature::UpdateMovementSoundState` 0x006AD8F0, after `UpdateSoundEmitters`): by the
/// mover's state byte (+0xB20, copied to +0x958) it is 0 for states 0 and 3, runs down by the frame's seconds to 0 for states
/// 1 and 4, and builds up by them to 1 for state 2; any other state leaves it. The footstep key (`BuildFootDownSoundKey`
/// 0x006AAAA0) plays none for the controlled creature of appearance 12 while it is above 0. The states are `MovementController::SetState`'s
/// (0x00A63800): 0 idle, 1 walk, 2 run, 3 stopping, 4 turning in place; `SetMoving` 0x00A639C0 takes its argument as the run
/// flag, nonzero to state 2 and zero to state 1 (its callers 0x007A8C20 and 0x007A9130 pass the command's flag).
/// The bounds are the exe's compares, not a clamp: the run-down takes 0 only for `sum < 0` and keeps the sum otherwise, a NaN
/// too (`TEST AH, 0x41` / `JNZ` at 0x006AD93B, taken for C0 or C3, which an unordered compare sets); the build-up takes 1
/// only for `1 < sum` and keeps the sum otherwise, a NaN too (`TEST AH, 0x5` / `JNP` at 0x006AD976, taken for C0 alone).
pub fn movement_sound_gait(state: u8, gait: f32, dt: f32) -> f32 {
    match state {
        0 | 3 => 0.0,
        1 | 4 => {
            let gait = gait - dt;
            if gait < 0.0 { 0.0 } else { gait }
        }
        2 => {
            let gait = gait + dt;
            if 1.0 < gait { 1.0 } else { gait }
        }
        _ => gait,
    }
}

/// ambient_anim_patterns' number among the m2da tables (`PUSH 0xAA` at 0x006A2748).
const TABLE_AMBIENT: i32 = 170;

/// `CCCreature::ChooseAmbientIdle` (0x006A26D0), run at the end of a creature's instance being read (`ReadFields` 0x006C06F0, at
/// 0x006C0BB1, after `ApplySpawnDead` and only for the template's own pass, flag 2): a creature whose AMBIENT_SYSTEM_STATE
/// local has both ENABLED and SPAWNSTART stands in the first pose of its AMBIENT_ANIM_PATTERN, the row
/// ambient_anim_patterns (table 170) gives as `Action0`, as its idle: the row (truncated to an int, 0 or more) followed along
/// TransitionTo to the first looping row, five steps at most, as `CCObject::SetNextAnimation` is then given it, unless that is 0.
/// The pattern must be above 0. Answers the row to set, none where the creature does not. `loops` is
/// `CCObject::IsAnimationLooping` for the creature; `transition_to` is anim_base's TransitionTo.
pub fn ambient_idle_row(
    world: &World,
    data: &dyn crate::world::game::Data,
    creature: u32,
    loops: &dyn Fn(i32) -> bool,
    transition_to: &dyn Fn(i32) -> i32,
) -> Option<i32> {
    world.get(creature).filter(|o| o.kind == ObjectType::Creature)?;
    let locals = &world.script_state(creature)?.locals;
    let state = locals.ints.get("AMBIENT_SYSTEM_STATE").copied().unwrap_or(0);
    if state & AMBIENT_ENABLED == 0 || state & AMBIENT_SPAWNSTART == 0 {
        return None;
    }
    let pattern = locals.ints.get("AMBIENT_ANIM_PATTERN").copied().unwrap_or(0);
    if pattern <= 0 {
        return None;
    }
    let row = data.m2da_float(TABLE_AMBIENT, "Action0", pattern, "")? as i32;
    if row < 0 {
        return None;
    }
    let rows = crate::animation::StateRows {
        state: &|_| 0,
        loops,
        transition_to,
    };
    let row = crate::animation::first_looping_row(&rows, row);
    (row != 0).then_some(row)
}

/// `CCCreature::RefreshHandItemStealth` (0x006BC420) for one creature, as the client update runs it (`RefreshIsInParty`
/// 0x006BD4D0, the CALL at 0x006BD6E3, in the Combatant block after the in-party attribute, [`client_update_combatant_block`]):
/// see `crate::game::effects::refresh_hand_item_stealth`.
pub fn refresh_hand_item_stealth(world: &mut World, id: u32) {
    if client_update_combatant_block(world, id) {
        world.with_installed_tables(|f| crate::game::effects::hand_items::refresh_hand_item_stealth(&mut f.game, id));
    }
}

/// Property 15, the level: element 15 of the interface's attributes, which `GetLevel` (0x00630460) and the party's tracking
/// read.
pub const LEVEL: i32 = 15;

/// The rest of a creature's per-frame update once its throttle lets it run and it has moved (`CCCreature::AIUpdate`
/// 0x006BD4D0, from 0x006BD591), in the exe's order: its shown-in-room flag made again from its room's darkness
/// (0x006BD591-0x006BD5D0; the host gives `darkness`, none for a creature in no room); its melee rings' centres made again
/// from where it stands (`UpdateMeleeRingCentre` over every ring, 0x006BD5F4); and, for a combatant (+0xBD4 = 0), the
/// interface's copy of its level ([`refresh_shown_level`], `RefreshCreatureAttributes` at 0x006BD6D5), its pool member's
/// state (0x006BD6DC) and its hand items' stealth (0x006BD6E3). The combatant block's other parts are the interface's (its
/// IsDead and CombatTarget attributes, the quickbar, the selection ring) or run in their own pass (the cooldowns' tick).
/// Last, its controller's capsule is grown toward its own extents (`UpdateControllerExtents` 0x006B11D0 at 0x006BD6F3,
/// [`crate::world::placement::update_controller_extents`]; the fade before it, `ApplyFade`, is the host's).
/// Whether its shown-in-room flag turned on, which wakes its throttle (`SetShownInRoom` 0x006A0EA0).
pub fn client_update(
    world: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    id: u32,
    darkness: Option<f32>,
) -> bool {
    let woke = crate::world::creature::room_visibility::refresh_shown_in_room(world, id, darkness);
    crate::game::combat::melee_ring::update_melee_ring_centre(world, id);
    if client_update_combatant_block(world, id) {
        refresh_shown_level(world, id);
        refresh_pool_member_state(world, data, id);
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = data;
        crate::game::effects::hand_items::refresh_hand_item_stealth(&mut f.game, id);
    }
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = data;
    crate::world::placement::update_controller_extents(&mut f.game, id);
    woke
}

/// `CCCreatureStats::RefreshCreatureAttributes` (0x0071E300) for the one element a rule reads: the level's Total (element
/// 15, its +0x78) made property 15's total. The interface's other copies are read from the properties themselves.
pub fn refresh_shown_level(world: &mut World, id: u32) {
    let level = world.property(id, LEVEL, crate::world::properties::TOTAL);
    if let Some(o) = world.creature_mut(id) {
        o.shown_level = level;
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn drained(w: &mut World) -> Vec<i32> {
        w.take_due_events_for_test().iter().map(|e| e.kind).collect()
    }

    /// A creature and the hero in one area, so the creature is at an AI level and updates.
    fn setup() -> (World, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.place(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        (w, c)
    }

    /// `CCCreature::RefreshIsInParty` (0x006BD4D0): past the throttle, its last block (0x006BD600) tests the Combatant field
    /// alone, so a creature `CCCreature::Update` does not run (inactive, in no AI level list, skipped by the slice's budget)
    /// still has its pool state refreshed (CALL 0x006BD6DC, the dirty byte +0xC3D cleared) and its hand items' stealth
    /// (CALL 0x006BD6E3, the dirty byte +0x7F8 cleared).
    #[test]
    fn refresh_is_in_party_0x006bd4d0_member_block_tests_combatant_alone() {
        let mut w = World::default();
        let far = w.add(ObjectType::Creature, "f", "", 99_999, Vec3::ZERO);
        w.activity_mut(far).unwrap().active = false;
        assert!(!updates(&w, far), "CCCreature::Update would not run it");
        assert!(client_update_combatant_block(&w, far));
        let o = w.get_mut(far).unwrap();
        crate::test_support::creature_data_mut(o).timers.effects_dirty = true;
        crate::test_support::creature_data_mut(o).timers.stealth_dirty = true;
        refresh_pool_member_state_in_update(&mut w, None, far);
        refresh_hand_item_stealth(&mut w, far);
        let t = &crate::test_support::creature_data(w.get(far).unwrap()).timers;
        assert!(!t.effects_dirty, "RefreshPoolMemberState ran (0x006BBCE6)");
        assert!(!t.stealth_dirty, "RefreshHandItemStealth ran");
    }

    /// 0x006BD600 `JNZ 0x006BD6E8`: a creature whose Combatant (+0xBD4) is set skips the block; both dirty bytes stay set.
    #[test]
    fn refresh_is_in_party_0x006bd4d0_a_combatant_skips_the_member_block() {
        let (mut w, c) = setup();
        let o = w.get_mut(c).unwrap();
        crate::test_support::creature_data_mut(o).profile.combatant = 1;
        crate::test_support::creature_data_mut(o).timers.effects_dirty = true;
        crate::test_support::creature_data_mut(o).timers.stealth_dirty = true;
        assert!(!client_update_combatant_block(&w, c));
        refresh_pool_member_state_in_update(&mut w, None, c);
        refresh_hand_item_stealth(&mut w, c);
        let t = &crate::test_support::creature_data(w.get(c).unwrap()).timers;
        assert!(t.effects_dirty && t.stealth_dirty);
    }

    /// The block is a `CCCreature`'s: an object that is no creature, or none, does not get into it.
    #[test]
    fn refresh_is_in_party_0x006bd4d0_member_block_is_a_creatures() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
        assert!(!client_update_combatant_block(&w, p));
        assert!(!client_update_combatant_block(
            &w,
            crate::scripting::value::OBJECT_INVALID
        ));
    }

    /// A world for `RefreshPoolMemberState` (0x006BBCB0): the hero, in the pool and controlled, with a quickbar, its
    /// effects dirty (a new creature starts so, `InitMembers`), and another creature outside the pool.
    fn pool_world() -> (World, u32, u32) {
        let (mut w, other) = setup();
        let hero = w.hero();
        w.party_state.selection.put(&[hero]);
        crate::game::party::selection::take_input_group_refreshes(&mut w);
        w.interface.quickbars.insert(hero, Default::default());
        mark_effects_dirty(&mut w, hero);
        (w, hero, other)
    }

    fn attribute(w: &World, id: u32, key: &str) -> Option<i32> {
        w.get(id).unwrap().field(key).and_then(|v| v.word())
    }

    fn effect_of(id: i32, kind: i32, flags: i32, objects: Vec<u32>) -> crate::game::effects::EffectData {
        crate::game::effects::EffectData {
            id,
            kind,
            flags,
            script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                objects,
                ..crate::game::data_arrays::Lists::default()
            }),
            ..Default::default()
        }
    }

    fn link(id: i32, objects: Vec<u32>) -> crate::game::effects::EffectData {
        effect_of(id, crate::game::effects::holder::SUMMON_LINK, 0, objects)
    }

    /// 0x006BBCE0: with the dirty byte clear, nothing is read or set: a script's `SetCanChangeEquipment(0)` and the
    /// bar's lock stay, though the effects say otherwise.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_does_nothing_while_clean() {
        let (mut w, hero, other) = pool_world();
        refresh_pool_member_state(&mut w, None, hero);
        crate::game::party::selection::take_input_group_refreshes(&mut w);
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .gear
            .can_change_equipment = false;
        w.interface.quickbars.get_mut(&hero).unwrap().locked = true;
        w.effects_mut(hero).unwrap().push(link(1, vec![other, hero]));
        refresh_pool_member_state(&mut w, None, hero);
        assert_eq!(attribute(&w, hero, "creature.gear.can_change_equipment"), Some(0));
        assert!(w.interface.quickbars[&hero].locked);
        assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
        assert!(crate::game::party::selection::take_input_group_refreshes(&mut w).is_empty());
    }

    /// 0x006BBCE6: the dirty byte is cleared ahead of the party and pool tests, so a creature outside the pool loses it
    /// and gets nothing else.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_clears_the_dirty_byte_outside_the_pool_too() {
        let (mut w, _, other) = pool_world();
        mark_effects_dirty(&mut w, other);
        refresh_pool_member_state(&mut w, None, other);
        assert!(
            !crate::test_support::creature_data(w.get(other).unwrap())
                .timers
                .effects_dirty
        );
        assert_eq!(attribute(&w, other, "creature.gear.can_change_equipment"), Some(1));
        assert_eq!(attribute(&w, other, "creature.summon_link.is_summoned"), Some(0));
        assert_eq!(attribute(&w, other, "creature.summon_link.summoned_creature"), None);
    }

    /// 0x006BBD00 and 0x006BBD1A: no party, or a creature not in its pool, sets nothing beyond the clear.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_needs_a_party_and_the_pool() {
        let (mut w, hero, _) = pool_world();
        let party = w.party();
        w.destroy(party);
        refresh_pool_member_state(&mut w, None, hero);
        assert!(
            !crate::test_support::creature_data(w.get(hero).unwrap())
                .timers
                .effects_dirty
        );
        assert_eq!(attribute(&w, hero, "creature.gear.can_change_equipment"), Some(1));
        assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
        assert!(crate::game::party::selection::take_input_group_refreshes(&mut w).is_empty());
    }

    /// 0x006BBD6D-0x006BBD78: the bar's lock is the effects' flag bit 8, set and cleared with it.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_locks_the_quickbar_by_flag_8() {
        let (mut w, hero, _) = pool_world();
        let lock = 1 << FLAG_QUICKBAR_LOCK_SHIFT;
        w.effects_mut(hero)
            .unwrap()
            .push(effect_of(1, crate::game::effects::TYPE_VISUAL_EFFECT, lock, vec![]));
        refresh_pool_member_state(&mut w, None, hero);
        assert!(w.interface.quickbars[&hero].locked);
        w.effects_mut(hero).unwrap().clear();
        mark_effects_dirty(&mut w, hero);
        refresh_pool_member_state(&mut w, None, hero);
        assert!(!w.interface.quickbars[&hero].locked);
    }

    /// 0x006BBD84-0x006BBDA3: `CanChangeEquipment` is NOT flag bit 9: 1 with the bit clear, 0 with it set; bit 8 alone
    /// leaves the equipment free.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_can_change_equipment_is_not_flag_9() {
        let (mut w, hero, _) = pool_world();
        let kind = crate::game::effects::TYPE_VISUAL_EFFECT;
        w.effects_mut(hero)
            .unwrap()
            .push(effect_of(1, kind, 1 << FLAG_QUICKBAR_LOCK_SHIFT, vec![]));
        refresh_pool_member_state(&mut w, None, hero);
        assert_eq!(attribute(&w, hero, "creature.gear.can_change_equipment"), Some(1));
        w.effects_mut(hero)
            .unwrap()
            .push(effect_of(2, kind, 1 << FLAG_EQUIPMENT_LOCK_SHIFT, vec![]));
        mark_effects_dirty(&mut w, hero);
        refresh_pool_member_state(&mut w, None, hero);
        assert_eq!(attribute(&w, hero, "creature.gear.can_change_equipment"), Some(0));
    }

    /// 0x006BBDC9-0x006BBDCF: a pool member that is not the controlled creature asks for no input-group refresh; the
    /// controlled one does.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_refreshes_input_groups_for_the_controlled_one_only() {
        let (mut w, hero, other) = pool_world();
        crate::game::party::membership::set_follower_state(&mut w, other, crate::game::party::membership::ACTIVE);
        assert!(crate::game::party::membership::in_pool(&w, other));
        crate::game::party::selection::take_input_group_refreshes(&mut w);
        mark_effects_dirty(&mut w, other);
        refresh_pool_member_state(&mut w, None, other);
        assert_eq!(
            attribute(&w, other, "creature.gear.can_change_equipment"),
            Some(1),
            "a pool member"
        );
        assert!(crate::game::party::selection::take_input_group_refreshes(&mut w).is_empty());
        refresh_pool_member_state(&mut w, None, hero);
        assert_eq!(
            crate::game::party::selection::take_input_group_refreshes(&mut w),
            [hero]
        );
    }

    /// 0x006BBEAF-0x006BBED1: one link whose first object is another creature: summoned, no id.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_a_lone_link_to_another_is_summoned() {
        let (mut w, hero, other) = pool_world();
        w.effects_mut(hero).unwrap().push(link(1, vec![other, hero]));
        refresh_pool_member_state(&mut w, None, hero);
        assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(1));
        assert_eq!(attribute(&w, hero, "creature.summon_link.summoned_creature"), Some(-1));
    }

    /// 0x006BBE7E-0x006BBED3: one link whose first object is the creature itself: not summoned, the link's second object.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_a_lone_link_to_itself_names_its_summon() {
        let (mut w, hero, other) = pool_world();
        w.effects_mut(hero).unwrap().push(link(1, vec![hero, other]));
        refresh_pool_member_state(&mut w, None, hero);
        assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
        assert_eq!(
            attribute(&w, hero, "creature.summon_link.summoned_creature"),
            Some(other as i32)
        );
    }

    /// 0x006BBE47 and 0x006BBE55: no link, or two, give 0 and -1.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_no_link_or_several_is_neither() {
        let (mut w, hero, other) = pool_world();
        refresh_pool_member_state(&mut w, None, hero);
        assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
        assert_eq!(attribute(&w, hero, "creature.summon_link.summoned_creature"), Some(-1));
        w.effects_mut(hero).unwrap().push(link(1, vec![hero, other]));
        w.effects_mut(hero).unwrap().push(link(2, vec![hero, other]));
        mark_effects_dirty(&mut w, hero);
        refresh_pool_member_state(&mut w, None, hero);
        assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
        assert_eq!(attribute(&w, hero, "creature.summon_link.summoned_creature"), Some(-1));
    }

    /// 0x006BBDF0-0x006BBE05: only type 0x3F1 is matched; other effects beside one link leave it the lone link.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_counts_only_summon_links() {
        let (mut w, hero, other) = pool_world();
        let kind = crate::game::effects::TYPE_VISUAL_EFFECT;
        w.effects_mut(hero)
            .unwrap()
            .push(effect_of(1, kind, 0, vec![other, hero]));
        w.effects_mut(hero).unwrap().push(link(2, vec![hero, other]));
        w.effects_mut(hero)
            .unwrap()
            .push(effect_of(3, kind, 0, vec![hero, hero]));
        refresh_pool_member_state(&mut w, None, hero);
        assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
        assert_eq!(
            attribute(&w, hero, "creature.summon_link.summoned_creature"),
            Some(other as i32)
        );
    }

    /// `CCCreature::MarkEffectsDirty` (0x0069EB30, `MOV byte ptr [ECX+0xBCD], 1` on the holder at +0x70): the creature's
    /// effects-dirty byte (+0xC3D) is set and nothing else is written. A second mark leaves it set, and the pool member's next
    /// refresh (`RefreshPoolMemberState` 0x006BBCB0) takes it.
    #[test]
    fn mark_effects_dirty_0x0069eb30_sets_the_dirty_byte_alone() {
        let mut w = World::default();
        let hero = w.hero();
        refresh_pool_member_state(&mut w, None, hero);
        let timers = |w: &World| crate::test_support::creature_data(w.get(hero).unwrap()).timers;
        let clean = timers(&w);
        assert!(!clean.effects_dirty, "the refresh cleared the byte");
        let state = w.get(hero).unwrap().records();
        mark_effects_dirty(&mut w, hero);
        assert_eq!(
            timers(&w),
            UpdateTimers {
                effects_dirty: true,
                ..clean
            }
        );
        assert_eq!(w.get(hero).unwrap().records(), state, "the mark writes no attribute");
        mark_effects_dirty(&mut w, hero);
        assert!(timers(&w).effects_dirty);
        refresh_pool_member_state(&mut w, None, hero);
        assert!(!timers(&w).effects_dirty, "the refresh took it");
    }

    /// `GetEffectsFlags` (0x00A64740) starts from the base word of slot 0xC (0x00A64749), the appearance's DefaultEffectFlags,
    /// whatever its caller: `RefreshPoolMemberState` (0x006BBCB0) given the data takes the equipment lock from that word too.
    #[test]
    fn refresh_pool_member_state_0x006bbcb0_takes_the_appearances_base_flags() {
        const LOCKED: crate::test_support::Tables = crate::test_support::Tables {
            ints: &[(
                crate::TABLE_APPEARANCE,
                "DefaultEffectFlags",
                crate::test_support::ANY,
                1 << FLAG_EQUIPMENT_LOCK_SHIFT,
            )],
            ..crate::test_support::Tables::NONE
        };
        let (mut w, _) = setup();
        let hero = w.hero();
        refresh_pool_member_state(&mut w, Some(&LOCKED), hero);
        assert!(
            !crate::test_support::creature_data(w.get(hero).unwrap())
                .gear
                .can_change_equipment
        );
    }

    #[test]
    fn the_heartbeat_fires_strictly_past_its_interval() {
        let (mut w, c) = setup();
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).heartbeat = Some(1.0);
        raise_update_events(&mut w, 500.0);
        raise_update_events(&mut w, 500.0);
        assert!(drained(&mut w).is_empty(), "a sum equal to the interval is not past it");
        raise_update_events(&mut w, 1.0);
        assert_eq!(drained(&mut w), [HEARTBEAT2]);
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s,
            0.0
        );
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).heartbeat = Some(0.0);
        raise_update_events(&mut w, 5000.0);
        assert!(drained(&mut w).is_empty());
    }

    #[test]
    fn roaming_beyond_the_radius_is_told_once() {
        let (mut w, c) = setup();
        w.get_mut(c).unwrap().roam_radius = 5.0;
        w.place_mut(c).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        // The timer passes 2,000 ms on the third frame; the check runs on the fourth.
        for _ in 0..3 {
            raise_update_events(&mut w, 1000.0);
        }
        assert!(drained(&mut w).is_empty());
        raise_update_events(&mut w, 1000.0);
        assert_eq!(drained(&mut w), [ROAM_DIST_EXCEEDED]);
        for _ in 0..8 {
            raise_update_events(&mut w, 1000.0);
        }
        assert!(drained(&mut w).is_empty(), "once until back inside");
        w.place_mut(c).unwrap().position = Vec3::new(1.0, 0.0, 0.0);
        for _ in 0..4 {
            raise_update_events(&mut w, 1000.0);
        }
        w.place_mut(c).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        for _ in 0..4 {
            raise_update_events(&mut w, 1000.0);
        }
        assert_eq!(drained(&mut w), [ROAM_DIST_EXCEEDED]);
    }

    /// A creature with a roam radius and centre, at `at`, its roam timer at `timer_ms` and its told-flag `out`.
    fn roamer(radius: f32, centre: Vec3, at: Vec3, timer_ms: f32, out: bool) -> (World, u32) {
        let (mut w, c) = setup();
        let area = w.place(c).unwrap().area;
        w.place_mut(c).unwrap().position = at;
        let o = w.get_mut(c).unwrap();
        o.roam_radius = radius;
        o.roam = Some(Location {
            area,
            position: centre,
            facing: 0.0,
            orientation: None,
        });
        crate::test_support::creature_data_mut(o).timers.roam_ms = timer_ms;
        crate::test_support::creature_data_mut(o).timers.roam_out = out;
        (w, c)
    }

    fn roam_timers(w: &World, c: u32) -> (f32, bool) {
        let t = crate::test_support::creature_data(w.get(c).unwrap()).timers;
        (t.roam_ms, t.roam_out)
    }

    /// `CheckRoamDistance` (0x006A2D30): a radius of 0 (0x006A2D62 `JNP`) skips everything, the timer's count included.
    #[test]
    fn check_roam_distance_0x006a2d30_a_zero_radius_does_nothing() {
        let (mut w, c) = roamer(0.0, Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), 5000.0, false);
        check_roam_distance(&mut w, c, 100.0);
        assert_eq!(roam_timers(&w, c), (5000.0, false));
        assert_eq!(w.queue_len(), 0);
    }

    /// The timer must be past 2,000 ms (0x006A2D68 `CMP 0x7d0 / JLE`): at 2,000 it only counts the update.
    #[test]
    fn check_roam_distance_0x006a2d30_a_timer_not_past_2000_only_counts() {
        let (mut w, c) = roamer(5.0, Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), ROAM_CHECK_MS, false);
        check_roam_distance(&mut w, c, 100.0);
        assert_eq!(roam_timers(&w, c), (ROAM_CHECK_MS + 100.0, false));
        assert_eq!(w.queue_len(), 0);
    }

    /// Beyond the radius with the flag clear: ROAM_DIST_EXCEEDED (0x61) queued at once to the creature
    /// (`AddEventDeltaTime(0, 0, ..)`), naming neither creator nor target (0x006A2DF5 sets the type alone), and the flag
    /// set. The distance is 3-D: a height alone takes it beyond.
    #[test]
    fn check_roam_distance_0x006a2d30_beyond_the_radius_queues_the_event_and_sets_the_flag() {
        let (mut w, c) = roamer(5.0, Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0), ROAM_CHECK_MS + 1.0, false);
        check_roam_distance(&mut w, c, 100.0);
        assert!(roam_timers(&w, c).1);
        let (to, q) = w.next_due_to().expect("the event is due now");
        assert_eq!(to, c);
        assert_eq!(
            (q.event.kind, q.event.creator, q.event.target),
            (
                ROAM_DIST_EXCEEDED,
                crate::scripting::value::OBJECT_INVALID,
                crate::scripting::value::OBJECT_INVALID
            )
        );
        assert_eq!(w.queue_len(), 0);
    }

    /// Beyond the radius with the flag already set: nothing queued, the flag stays.
    #[test]
    fn check_roam_distance_0x006a2d30_beyond_with_the_flag_set_queues_nothing() {
        let (mut w, c) = roamer(5.0, Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), ROAM_CHECK_MS + 1.0, true);
        check_roam_distance(&mut w, c, 100.0);
        assert!(roam_timers(&w, c).1);
        assert_eq!(w.queue_len(), 0);
    }

    /// A distance equal to the radius is within: the flag clears with no event, and the next time beyond is told again.
    #[test]
    fn check_roam_distance_0x006a2d30_at_the_radius_clears_the_flag_and_rearms() {
        let (mut w, c) = roamer(5.0, Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0), ROAM_CHECK_MS + 1.0, true);
        check_roam_distance(&mut w, c, 100.0);
        assert!(!roam_timers(&w, c).1);
        assert_eq!(w.queue_len(), 0);
        w.place_mut(c).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
        let o = w.get_mut(c).unwrap();
        crate::test_support::creature_data_mut(o).timers.roam_ms = ROAM_CHECK_MS + 1.0;
        check_roam_distance(&mut w, c, 100.0);
        assert!(roam_timers(&w, c).1);
        assert_eq!(drained(&mut w), [ROAM_DIST_EXCEEDED]);
    }

    /// A check zeroes the timer (0x006A2E2F) before the update's milliseconds are added (0x006A2E42).
    #[test]
    fn check_roam_distance_0x006a2d30_a_check_leaves_the_timer_at_the_updates_ms() {
        for at in [Vec3::new(1.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0)] {
            let (mut w, c) = roamer(5.0, Vec3::ZERO, at, 2500.0, false);
            check_roam_distance(&mut w, c, 30.0);
            assert_eq!(roam_timers(&w, c).0, 30.0);
        }
    }

    /// An unordered compare (0x006A2DAE `FCOMPP` / `TEST AH,0x5` / `JP`) is taken as within: a NaN radius or a NaN
    /// distance clears the flag and queues nothing.
    #[test]
    fn check_roam_distance_0x006a2d30_an_unordered_compare_counts_as_within() {
        for (radius, at) in [
            (f32::NAN, Vec3::new(10.0, 0.0, 0.0)),
            (5.0, Vec3::new(f32::NAN, 0.0, 0.0)),
        ] {
            let (mut w, c) = roamer(radius, Vec3::ZERO, at, ROAM_CHECK_MS + 1.0, true);
            check_roam_distance(&mut w, c, 100.0);
            assert_eq!(roam_timers(&w, c), (100.0, false));
            assert_eq!(w.queue_len(), 0);
        }
    }

    /// The timer counts the creature's own update time (`ObjectTimer` +8, 0x006A2E3F), which the world pass gives, not
    /// the frame's milliseconds handed in.
    #[test]
    fn check_roam_distance_0x006a2d30_counts_the_creatures_update_time_under_a_pass() {
        const FRAME: f32 = 999_999.0;
        let mut w = World::default();
        let hero = w.hero();
        {
            let o = w.get_mut(hero).unwrap();
            o.roam_radius = 5.0;
        }
        crate::game::party::selection::restore_selected(&mut w, hero, hero);
        crate::ai::ai_level::update_all_ai_levels(&mut w);
        crate::ai::ai_slice::run_pass(&mut w, 16.0, false, &mut |_, _| {});
        crate::ai::ai_slice::run_pass(&mut w, 1000.0, false, &mut |w, id| {
            if id == hero {
                check_roam_distance(w, id, FRAME);
            }
        });
        let own = w.update_ms(hero, FRAME);
        assert_ne!(own, FRAME);
        assert_eq!(roam_timers(&w, hero).0, own);
    }

    /// A rustle last at the origin with a threshold of 1.0, as a creature begins.
    fn fresh_rustle() -> Rustle {
        Rustle {
            last: Vec3::ZERO,
            threshold: 1.0,
        }
    }

    /// `CCCreature::InitMembers` (0x006B4070): the rustle begins at the origin (+0x9F0 zeroed, 0x006B42F2) with a squared
    /// threshold of 1.0 (+0xA00, `FLD1` at 0x006B42F0), and the effects-dirty byte (+0xC3D) set (0x006B4627).
    #[test]
    fn init_members_0x006b4070_begins_the_rustle_and_marks_the_effects_dirty() {
        assert_eq!(Rustle::default(), fresh_rustle());
        assert!(UpdateTimers::default().effects_dirty);
    }

    /// The table's answer in these tests: row 2 has a sound, others none.
    fn vegetation_sound(row: i32) -> Option<String> {
        (row == 2).then(|| format!("veg/{row}"))
    }

    /// `UpdateVegetationSound` (0x006A5510): a refused movement sound (0x006A5557 `JZ`) ends the call with nothing renewed
    /// and no `rand()` drawn.
    #[test]
    fn update_vegetation_sound_0x006a5510_a_refused_movement_sound_does_nothing() {
        let mut r = fresh_rustle();
        let mut random = crate::random::Randoms::default();
        let before = random;
        let at = Vec3::new(5.0, 0.0, 0.0);
        assert_eq!(
            update_vegetation_sound(&mut r, at, 2, &mut random, false, vegetation_sound),
            None
        );
        assert_eq!(r, fresh_rustle());
        assert_eq!(random, before);
    }

    /// The squared 3-D distance must be strictly above the threshold (0x006A55C9): equal, under or unordered ends the call;
    /// a height alone counts.
    #[test]
    fn update_vegetation_sound_0x006a5510_needs_the_squared_3d_distance_past_the_threshold() {
        let mut random = crate::random::Randoms::default();
        let before = random;
        for at in [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.5, 0.5, 0.0),
            Vec3::new(f32::NAN, 0.0, 0.0),
        ] {
            let mut r = fresh_rustle();
            assert_eq!(
                update_vegetation_sound(&mut r, at, 2, &mut random, true, vegetation_sound),
                None
            );
            assert_eq!(r, fresh_rustle());
        }
        assert_eq!(random, before);
        // 0.9 m along and 0.5 m up: 1.06 squared, past 1.0.
        let mut r = fresh_rustle();
        let at = Vec3::new(0.9, 0.0, 0.5);
        assert_eq!(
            update_vegetation_sound(&mut r, at, 2, &mut random, true, vegetation_sound).as_deref(),
            Some("veg/2")
        );
    }

    /// A row of 0 or less (0x006A55DA `JLE`) ends the call with nothing renewed and no draw; the next step into vegetation
    /// rustles.
    #[test]
    fn update_vegetation_sound_0x006a5510_a_row_of_0_or_less_renews_nothing() {
        let mut r = fresh_rustle();
        let mut random = crate::random::Randoms::default();
        let before = random;
        let at = Vec3::new(5.0, 0.0, 0.0);
        for row in [0, -1] {
            assert_eq!(
                update_vegetation_sound(&mut r, at, row, &mut random, true, vegetation_sound),
                None
            );
        }
        assert_eq!(r, fresh_rustle());
        assert_eq!(random, before);
        assert_eq!(
            update_vegetation_sound(&mut r, at, 2, &mut random, true, vegetation_sound).as_deref(),
            Some("veg/2")
        );
    }

    /// Past the gates the row is looked up (0x006A5629) and its event answered to be played at the creature (0x006A5644).
    #[test]
    fn update_vegetation_sound_0x006a5510_looks_the_row_up_and_answers_its_sound() {
        let mut r = fresh_rustle();
        let mut random = crate::random::Randoms::default();
        let mut asked = None;
        let path = update_vegetation_sound(&mut r, Vec3::new(5.0, 0.0, 0.0), 3, &mut random, true, |row| {
            asked = Some(row);
            Some("veg/three".to_owned())
        });
        assert_eq!(asked, Some(3));
        assert_eq!(path.as_deref(), Some("veg/three"));
    }

    /// Past the gates the place and the threshold are renewed with one `rand()` (0x006A5655), `0.8 + 0.004 * (rand() % 100)`,
    /// whether or not the table had a sound for the row.
    #[test]
    fn update_vegetation_sound_0x006a5510_renews_with_one_draw_sound_or_not() {
        for row in [2, 3] {
            let mut r = fresh_rustle();
            let mut random = crate::random::Randoms::default();
            let mut expected = random;
            let draw = expected.crt_rand();
            let at = Vec3::new(5.0, 0.0, 1.0);
            let path = update_vegetation_sound(&mut r, at, row, &mut random, true, vegetation_sound);
            assert_eq!(path.is_some(), row == 2);
            assert_eq!(random, expected, "exactly one draw");
            assert_eq!(r.last, at);
            let threshold = (f64::from(draw % RUSTLE_DRAWS) * RUSTLE_STEP + RUSTLE_BASE) as f32;
            assert_eq!(r.threshold, threshold);
            assert!((0.8..1.2).contains(&r.threshold));
        }
    }

    #[test]
    fn a_statue_a_non_combatant_or_a_creature_in_no_level_list_runs_nothing() {
        let (mut w, c) = setup();
        let far = w.add(ObjectType::Creature, "f", "", 99_999, Vec3::ZERO);
        let statue_block = |w: &World| crate::frame::turn_of(w, c).is_some_and(|t| t.statue_block);
        assert!(statue_block(&w) && !updates(&w, far));
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .statue
            .is_statue = true;
        let combatant_block = |w: &World| crate::frame::turn_of(w, c).is_some_and(|t| t.combatant_block);
        assert!(combatant_block(&w) && !statue_block(&w));
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .combatant = 1;
        assert!(updates(&w, c) && !combatant_block(&w));
    }

    /// Every game mode, `GM_INVALID` (GetGameMode's -1 with no mode object) included.
    const ALL_MODES: [crate::gui::GameMode; 14] = {
        use crate::gui::GameMode::*;
        [
            Invalid,
            Explore,
            Combat,
            Dead,
            Gui,
            Dialog,
            Cutscene,
            FlyCam,
            Fixed,
            Pregame,
            Loading,
            Movie,
            CharGen,
            PartyPicker,
        ]
    };

    /// `Audio::ShouldPlayMovementSound` 0x007C4A80: a size other than Medium or Small (0x007C4A96's `JNZ` to answer 1) plays
    /// whatever the model level and the mode.
    #[test]
    fn a_creature_neither_medium_nor_small_always_plays_its_movement_sounds() {
        for size in ["Large", "Huge", ""] {
            for level in [
                crate::rendering::model_lod_level::NO_MODEL_LEVEL,
                0,
                1,
                2,
                MOVEMENT_SOUND_QUIET_LEVEL,
            ] {
                for mode in ALL_MODES {
                    assert!(should_play_movement_sound(size, level, mode), "{size} {level} {mode:?}");
                }
            }
        }
    }

    /// 0x007C4AA3: a Medium or Small creature at any model level but 3, no model's -1 too, plays in every mode.
    #[test]
    fn a_medium_or_small_creature_off_the_quiet_level_always_plays() {
        for size in ["Medium", "Small"] {
            for level in [
                crate::rendering::model_lod_level::NO_MODEL_LEVEL,
                0,
                1,
                2,
                MOVEMENT_SOUND_QUIET_LEVEL + 1,
            ] {
                for mode in ALL_MODES {
                    assert!(should_play_movement_sound(size, level, mode), "{size} {level} {mode:?}");
                }
            }
        }
    }

    /// 0x007C4AB7 and 0x007C4AC7: at level 3 a Medium or Small creature plays only in a cutscene (5) or a conversation (4);
    /// every other mode, `GM_INVALID` included, answers false (0x007C4ACC).
    #[test]
    fn a_far_medium_or_small_creature_plays_only_in_dialogue_and_cutscenes() {
        use crate::gui::GameMode::{Cutscene, Dialog};
        for size in ["Medium", "Small"] {
            for mode in ALL_MODES {
                assert_eq!(
                    should_play_movement_sound(size, MOVEMENT_SOUND_QUIET_LEVEL, mode),
                    matches!(mode, Dialog | Cutscene),
                    "{size} {mode:?}"
                );
            }
        }
    }

    /// The level is slot 0x64's answer, `GetModelLodLevel` (0x00695DE0): the level the world records the model drawn at
    /// (`World::get_model_lod_level`), -1 for a creature with no model, which then plays.
    #[test]
    fn the_quiet_level_is_the_level_the_model_is_drawn_at() {
        use crate::gui::GameMode::Explore;
        let mut w = World::default();
        let far = w.add(
            crate::world::state::object::ObjectType::Creature,
            "far",
            "far",
            0,
            Vec3::ZERO,
        );
        let near = w.add(
            crate::world::state::object::ObjectType::Creature,
            "near",
            "near",
            0,
            Vec3::ZERO,
        );
        let bare = w.add(
            crate::world::state::object::ObjectType::Creature,
            "bare",
            "bare",
            0,
            Vec3::ZERO,
        );
        w.model_levels.insert(far, MOVEMENT_SOUND_QUIET_LEVEL);
        w.model_levels.insert(near, 2);
        assert!(!should_play_movement_sound(
            "Medium",
            w.get_model_lod_level(far),
            Explore
        ));
        assert!(should_play_movement_sound(
            "Medium",
            w.get_model_lod_level(near),
            Explore
        ));
        assert!(should_play_movement_sound(
            "Medium",
            w.get_model_lod_level(bare),
            Explore
        ));
    }

    use crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED;
    use crate::game::effects::{EffectData, FLAG_DISABLE_INPUT};
    use crate::input::modes::InputModes;
    use crate::input::tables::Group;

    /// The creature's effects: one valid effect with these flags.
    fn with_flags(w: &mut World, id: u32, flags: i32) {
        *w.effects_mut(id).unwrap() = vec![EffectData {
            flags,
            ..EffectData::default()
        }]
        .into();
    }

    /// The two effect groups after `RefreshInputEffectGroups` on the creature: (input, movement).
    fn groups(w: &World, data: Option<&dyn crate::world::game::Data>, id: u32, modes: &mut InputModes) -> (bool, bool) {
        refresh_input_effect_groups(w, data, id, modes);
        (
            modes.is_pushed(Group::EffectDisableInput),
            modes.is_pushed(Group::EffectDisableMovement),
        )
    }

    /// 0x0069F24A, 0x0069F281: both groups are popped before the flags are read; no flag leaves both off, though they
    /// were pushed before.
    #[test]
    fn refresh_input_effect_groups_0x0069f200_with_no_flag_pops_both() {
        let (mut w, c) = setup();
        with_flags(&mut w, c, 0);
        let mut modes = InputModes::default();
        modes.push(Group::EffectDisableInput);
        modes.push(Group::EffectDisableMovement);
        assert_eq!(groups(&w, None, c, &mut modes), (false, false));
    }

    /// 0x0069F29D `TEST BL, BL; JNS`, the push at 0x0069F2C3: EFFECT_FLAG_DISABLE_INPUT pushes the input group alone.
    #[test]
    fn refresh_input_effect_groups_0x0069f200_disable_input_pushes_the_input_group() {
        let (mut w, c) = setup();
        with_flags(&mut w, c, FLAG_DISABLE_INPUT);
        assert_eq!(groups(&w, None, c, &mut InputModes::default()), (true, false));
    }

    /// 0x0069F2D5 `TEST BL, 0x1`, the push at 0x0069F2FC: EFFECT_FLAG_DISABLE_MOVEMENT pushes the movement group alone.
    #[test]
    fn refresh_input_effect_groups_0x0069f200_disable_movement_pushes_the_movement_group() {
        let (mut w, c) = setup();
        with_flags(&mut w, c, FLAG_MOVEMENT_DISABLED);
        assert_eq!(groups(&w, None, c, &mut InputModes::default()), (false, true));
    }

    /// Both flags push both groups; the other flags push neither.
    #[test]
    fn refresh_input_effect_groups_0x0069f200_both_flags_push_both_and_others_none() {
        let (mut w, c) = setup();
        with_flags(&mut w, c, FLAG_DISABLE_INPUT | FLAG_MOVEMENT_DISABLED);
        assert_eq!(groups(&w, None, c, &mut InputModes::default()), (true, true));
        with_flags(&mut w, c, !(FLAG_DISABLE_INPUT | FLAG_MOVEMENT_DISABLED));
        assert_eq!(groups(&w, None, c, &mut InputModes::default()), (false, false));
    }

    /// apr_base's `DefaultEffectFlags` for every appearance.
    fn default_flags(flags: i32) -> crate::test_support::TableRows {
        crate::test_support::TableRows::default().int(
            crate::TABLE_APPEARANCE,
            "DefaultEffectFlags",
            crate::test_support::ANY,
            flags,
        )
    }

    /// 0x0069F296 `GetEffectsFlags` (0x00A64740): the appearance's default flags count with the effects' own, and an
    /// invalid effect's do not.
    #[test]
    fn refresh_input_effect_groups_0x0069f200_reads_the_appearance_default_flags_and_valid_effects() {
        let (mut w, c) = setup();
        with_flags(&mut w, c, FLAG_MOVEMENT_DISABLED);
        let data = default_flags(FLAG_DISABLE_INPUT);
        assert_eq!(groups(&w, Some(&data), c, &mut InputModes::default()), (true, true));
        w.effects_mut(c).unwrap()[0].invalid = true;
        assert_eq!(groups(&w, None, c, &mut InputModes::default()), (false, false));
    }

    /// 0x0069F24A, 0x0069F281: a refresh for another creature replaces the groups by its flags: what the first pushed and
    /// the second has not is taken off.
    #[test]
    fn refresh_input_effect_groups_0x0069f200_a_later_refresh_replaces_the_groups() {
        let (mut w, c) = setup();
        let hero = w.hero();
        with_flags(&mut w, c, FLAG_DISABLE_INPUT | FLAG_MOVEMENT_DISABLED);
        with_flags(&mut w, hero, FLAG_MOVEMENT_DISABLED);
        let mut modes = InputModes::default();
        assert_eq!(groups(&w, None, c, &mut modes), (true, true));
        assert_eq!(groups(&w, None, hero, &mut modes), (false, true));
    }

    /// `CCCreature::RefreshInputEffectGroups` (0x0069F200) runs on events, not each frame: from `SetSelection` (0x006368F0) for the
    /// creature it selected, and from `RefreshPoolMemberState` (0x006BBCB0, 0x006BBDCB) only for the controlled creature, while its
    /// effects are dirty.
    #[test]
    fn refresh_input_effect_groups_0x0069f200_is_asked_on_a_selection_and_a_controlled_refresh() {
        let (mut w, other) = setup();
        let hero = w.hero();
        crate::game::party::selection::take_input_group_refreshes(&mut w);
        // Nobody controlled (-1): the pool member's refresh does not ask.
        w.party_state.selection.put(&[]);
        mark_effects_dirty(&mut w, hero);
        refresh_pool_member_state(&mut w, None, hero);
        assert!(crate::game::party::selection::take_input_group_refreshes(&mut w).is_empty());
        // The selection of the hero asks for it, once; the same selection again does not.
        assert!(crate::game::party::selection::set_selection(&mut w, hero, false));
        assert!(!crate::game::party::selection::set_selection(&mut w, hero, false));
        assert_eq!(
            crate::game::party::selection::take_input_group_refreshes(&mut w),
            [hero]
        );
        // The controlled creature's refresh asks (dirty only); another creature's does not.
        refresh_pool_member_state(&mut w, None, hero);
        assert!(
            crate::game::party::selection::take_input_group_refreshes(&mut w).is_empty(),
            "not dirty: nothing"
        );
        mark_effects_dirty(&mut w, hero);
        mark_effects_dirty(&mut w, other);
        refresh_pool_member_state(&mut w, None, other);
        refresh_pool_member_state(&mut w, None, hero);
        assert_eq!(
            crate::game::party::selection::take_input_group_refreshes(&mut w),
            [hero]
        );
        // A selection of no creature (-1) asks nothing: the groups stay as they were.
        crate::game::party::selection::set_selection(&mut w, crate::scripting::value::OBJECT_INVALID, false);
        assert!(crate::game::party::selection::take_input_group_refreshes(&mut w).is_empty());
    }

    /// 0x006AAB15: the controlled creature of appearance 12 with its gait above 0 builds no key.
    #[test]
    fn build_foot_down_sound_key_refuses_the_controlled_appearance_12_while_the_gait_is_up() {
        assert!(!build_foot_down_sound_key(true, FOOT_DOWN_SILENT_APPEARANCE, 0.1));
        assert!(!build_foot_down_sound_key(true, FOOT_DOWN_SILENT_APPEARANCE, 1.0));
    }

    /// 0x006AAB15 not taken for a gait of 0 or below: the key is built.
    #[test]
    fn build_foot_down_sound_key_builds_at_a_gait_of_zero_or_below() {
        assert!(build_foot_down_sound_key(true, FOOT_DOWN_SILENT_APPEARANCE, 0.0));
        assert!(build_foot_down_sound_key(true, FOOT_DOWN_SILENT_APPEARANCE, -0.5));
    }

    /// An unordered compare sets C0 and C2: the parity is even and 0x006AAB15's `JNP` is not taken, so a NaN gait builds it.
    #[test]
    fn build_foot_down_sound_key_builds_with_a_nan_gait() {
        assert!(build_foot_down_sound_key(true, FOOT_DOWN_SILENT_APPEARANCE, f32::NAN));
    }

    /// `JZ` 0x006AAAF6: a creature not controlled builds the key, whatever its appearance or gait.
    #[test]
    fn build_foot_down_sound_key_builds_for_one_not_controlled() {
        assert!(build_foot_down_sound_key(false, FOOT_DOWN_SILENT_APPEARANCE, 0.5));
        assert!(build_foot_down_sound_key(false, 3, 1.0));
    }

    /// `JNZ` 0x006AAB06: the controlled creature of another appearance builds the key, whatever its gait.
    #[test]
    fn build_foot_down_sound_key_builds_for_another_appearance() {
        assert!(build_foot_down_sound_key(true, 13, 0.5));
        assert!(build_foot_down_sound_key(true, 0, 1.0));
    }

    /// `IsControlled` (0x006A7D30) is the party's controlled creature: a member under control is refused, the hero not
    /// under control is not.
    #[test]
    fn build_foot_down_sound_key_asks_of_the_controlled_creature_not_the_hero() {
        let mut w = World::default();
        let hero = w.hero();
        let member = w.add(
            crate::world::state::object::ObjectType::Creature,
            "m",
            "m",
            1,
            crate::math::Vec3::ZERO,
        );
        w.party_state.selection.put(&[member]);
        let controlled = crate::game::party::selection::controlled(&w);
        assert!(!build_foot_down_sound_key(
            member == controlled,
            FOOT_DOWN_SILENT_APPEARANCE,
            0.5
        ));
        assert!(build_foot_down_sound_key(
            hero == controlled,
            FOOT_DOWN_SILENT_APPEARANCE,
            0.5
        ));
    }

    /// `UpdateMovementSoundState` (0x006AD8F0): states 0 and 3 store 0 (0x006AD94A), whatever the gait and the frame.
    #[test]
    fn update_movement_sound_state_0x006ad8f0_zeroes_the_gait_standing_or_stopping() {
        for state in [0, 3] {
            for gait in [0.0, 0.5, 1.0, -0.25, f32::NAN] {
                assert_eq!(
                    movement_sound_gait(state, gait, 0.25),
                    0.0,
                    "state {state}, gait {gait}"
                );
            }
        }
    }

    /// 0x006AD91B: states 1 and 4 take the frame's seconds off the gait and keep a result of 0 or more, 0 itself included.
    #[test]
    fn update_movement_sound_state_0x006ad8f0_walking_or_turning_runs_the_gait_down() {
        for state in [1, 4] {
            assert_eq!(movement_sound_gait(state, 0.75, 0.25), 0.5, "state {state}");
            assert_eq!(movement_sound_gait(state, 0.25, 0.25), 0.0, "state {state}: 0 is kept");
            assert_eq!(
                movement_sound_gait(state, 0.5, 0.0),
                0.5,
                "state {state}: no time, no change"
            );
        }
    }

    /// 0x006AD93B: in states 1 and 4 a result below 0 (C0 and C3 clear, the `JNZ` not taken) is stored as 0 at 0x006AD940;
    /// a NaN result sets C0, C2 and C3, the `JNZ` is taken and the NaN stored at 0x006AD92D is kept.
    #[test]
    fn update_movement_sound_state_0x006ad8f0_walking_or_turning_floors_the_gait_at_0_but_keeps_a_nan() {
        for state in [1, 4] {
            assert_eq!(movement_sound_gait(state, 0.25, 0.75), 0.0, "state {state}");
            assert_eq!(
                movement_sound_gait(state, -1.0, 0.0),
                0.0,
                "state {state}: a negative gait too"
            );
            assert!(movement_sound_gait(state, f32::NAN, 0.25).is_nan(), "state {state}");
            assert!(movement_sound_gait(state, 0.5, f32::NAN).is_nan(), "state {state}");
        }
    }

    /// 0x006AD956: state 2 adds the frame's seconds to the gait and keeps a sum of at most 1, 1 itself included.
    #[test]
    fn update_movement_sound_state_0x006ad8f0_running_builds_the_gait_up() {
        assert_eq!(movement_sound_gait(2, 0.25, 0.25), 0.5);
        assert_eq!(movement_sound_gait(2, 0.75, 0.25), 1.0, "1 is kept");
        assert_eq!(movement_sound_gait(2, 0.0, 0.5), 0.5);
    }

    /// 0x006AD976: state 2 stores 1 for a sum strictly above 1 (C0 alone set, `JNP` taken); a NaN sum (C0, C2 and C3 set, the
    /// parity even) is kept.
    #[test]
    fn update_movement_sound_state_0x006ad8f0_running_caps_the_gait_at_1_but_keeps_a_nan() {
        assert_eq!(movement_sound_gait(2, 0.75, 0.5), 1.0);
        assert_eq!(movement_sound_gait(2, 2.0, 0.0), 1.0, "a gait above 1 too");
        assert!(movement_sound_gait(2, f32::NAN, 0.25).is_nan());
        assert!(movement_sound_gait(2, 0.5, f32::NAN).is_nan());
    }

    /// 0x006AD912: a state byte above 4 skips the switch and leaves the gait, a NaN or one out of 0 to 1 included.
    #[test]
    fn update_movement_sound_state_0x006ad8f0_leaves_the_gait_for_a_state_above_4() {
        for state in [5, 7, 255] {
            assert_eq!(movement_sound_gait(state, 0.5, 0.25), 0.5, "state {state}");
            assert_eq!(movement_sound_gait(state, 1.5, 0.25), 1.5, "state {state}");
        }
    }

    /// 0x006AD90C: the case is the state's low byte, the controller's states 0 to 4 as `MovementController::sound_state` gives
    /// them: an idle creature with no way to go 0, a walk 1, a run 2, a stop 3, a standing turn 4.
    #[test]
    fn update_movement_sound_state_0x006ad8f0_reads_the_controllers_state_byte() {
        use crate::ai::movement::Motion;
        use crate::ai::movement::movement_controller::MovementController;
        use crate::math::Vec3;
        let gait_of = |motion: Motion, running: bool| {
            let w = MovementController::<()> {
                motion,
                running,
                path: vec![Vec3::ZERO, Vec3::X],
                next: if motion == Motion::Idle { 2 } else { 1 },
                ..Default::default()
            };
            movement_sound_gait(w.sound_state(), 0.5, 0.25)
        };
        assert_eq!(gait_of(Motion::Idle, false), 0.0);
        assert_eq!(gait_of(Motion::Moving, false), 0.25);
        assert_eq!(gait_of(Motion::Moving, true), 0.75);
        assert_eq!(gait_of(Motion::Stopping, true), 0.0);
        assert_eq!(gait_of(Motion::Turning, false), 0.25);
    }

    /// The gait is carried from one update to the next (+0x954 is the creature's): a run builds it to 1 over updates, a walk
    /// runs it back down to 0, a stop drops it at once.
    #[test]
    fn update_movement_sound_state_0x006ad8f0_carries_the_gait_across_updates() {
        let mut gait = 0.0;
        let mut seen = Vec::new();
        for _ in 0..5 {
            gait = movement_sound_gait(2, gait, 0.25);
            seen.push(gait);
        }
        assert_eq!(seen, [0.25, 0.5, 0.75, 1.0, 1.0]);
        gait = movement_sound_gait(1, gait, 0.5);
        assert_eq!(gait, 0.5);
        gait = movement_sound_gait(4, gait, 0.75);
        assert_eq!(gait, 0.0);
        gait = movement_sound_gait(2, gait, 0.5);
        assert_eq!(movement_sound_gait(3, gait, 0.0), 0.0);
    }

    /// ambient_anim_patterns with one row: pattern 5's `Action0`.
    fn action0(value: f32) -> crate::test_support::TableRows {
        crate::test_support::TableRows::default().float(TABLE_AMBIENT, "Action0", 5, value)
    }

    /// A creature with these ambient locals.
    fn ambient_creature(state: i32, pattern: i32) -> (World, u32) {
        let (mut w, c) = setup();
        let o = w.script_state_mut(c).unwrap();
        o.locals.ints.insert("AMBIENT_SYSTEM_STATE".into(), state);
        o.locals.ints.insert("AMBIENT_ANIM_PATTERN".into(), pattern);
        (w, c)
    }

    /// `ChooseAmbientIdle` on a creature, every row looping.
    fn idle_of(w: &World, data: &crate::test_support::TableRows, c: u32) -> Option<i32> {
        ambient_idle_row(w, data, c, &|_| true, &|r| r + 1)
    }

    /// 0x006A2701 `TEST AL, 0x1` and 0x006A2709 `TEST AL, 0x2`: ENABLED and SPAWNSTART both, or no idle.
    #[test]
    fn choose_ambient_idle_0x006a26d0_needs_enabled_and_spawnstart() {
        let data = action0(800.0);
        for (state, idle) in [
            (0, None),
            (AMBIENT_ENABLED, None),
            (AMBIENT_SPAWNSTART, None),
            (AMBIENT_ENABLED | AMBIENT_SPAWNSTART, Some(800)),
        ] {
            let (w, c) = ambient_creature(state, 5);
            assert_eq!(idle_of(&w, &data, c), idle, "state {state:#x}");
        }
    }

    /// 0x006A272F `TEST EAX, EAX; JLE`: a pattern of 0 or below gives no idle.
    #[test]
    fn choose_ambient_idle_0x006a26d0_needs_a_pattern_above_0() {
        let data = action0(800.0);
        for pattern in [0, -5] {
            let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, pattern);
            assert_eq!(idle_of(&w, &data, c), None, "pattern {pattern}");
        }
    }

    /// 0x006A2748 (table 0xAA, `Action0`), 0x006A2752 `CMP AL, 1; JNZ`, 0x006A275A `_ftol2_sse`: the pattern's row, truncated
    /// toward zero; a pattern with no row gives no idle.
    #[test]
    fn choose_ambient_idle_0x006a26d0_reads_action0_truncated() {
        let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 5);
        assert_eq!(idle_of(&w, &action0(800.9), c), Some(800));
        let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 6);
        assert_eq!(idle_of(&w, &action0(800.0), c), None);
    }

    /// 0x006A2761 `TEST ESI, ESI; JL`: a negative row gives no idle, before any loop test or TransitionTo; -0.5 truncates
    /// toward zero to 0, not negative, and the walk runs from it.
    #[test]
    fn choose_ambient_idle_0x006a26d0_a_negative_row_gives_none() {
        let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 5);
        let loops = |_: i32| -> bool { panic!("a negative row is not tested") };
        let next = |_: i32| -> i32 { panic!("a negative row is not followed") };
        assert_eq!(ambient_idle_row(&w, &action0(-1.0), c, &loops, &next), None);
        assert_eq!(
            ambient_idle_row(&w, &action0(-0.5), c, &|r| r == 1, &|r| r + 1),
            Some(1)
        );
    }

    /// 0x006A276B `IsAnimationLooping`, `JNZ 0x006A2793`: a looping row is set as it is, TransitionTo not asked.
    #[test]
    fn choose_ambient_idle_0x006a26d0_a_looping_row_is_set_as_it_is() {
        let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 5);
        let next = |_: i32| -> i32 { panic!("TransitionTo asked of a looping row") };
        assert_eq!(
            ambient_idle_row(&w, &action0(800.0), c, &|r| r == 800, &next),
            Some(800)
        );
    }

    /// 0x006A2774 `CMP EDI, 5; JGE`: TransitionTo is followed to the first looping row, five steps at most; with none looping
    /// the row after the fifth step is set.
    #[test]
    fn choose_ambient_idle_0x006a26d0_follows_transition_to_five_steps_at_most() {
        let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 5);
        let next = |r: i32| r + 1;
        let data = action0(800.0);
        assert_eq!(ambient_idle_row(&w, &data, c, &|r| r == 802, &next), Some(802));
        assert_eq!(ambient_idle_row(&w, &data, c, &|r| r == 805, &next), Some(805));
        assert_eq!(
            ambient_idle_row(&w, &data, c, &|r| r == 806, &next),
            Some(805),
            "five steps, no sixth"
        );
        assert_eq!(ambient_idle_row(&w, &data, c, &|_| false, &next), Some(805));
    }

    /// 0x006A2793 `TEST ESI, ESI; JZ`: a row of 0 at the end is not set.
    #[test]
    fn choose_ambient_idle_0x006a26d0_a_final_row_of_0_is_not_set() {
        let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 5);
        assert_eq!(ambient_idle_row(&w, &action0(800.0), c, &|r| r == 0, &|_| 0), None);
        assert_eq!(idle_of(&w, &action0(0.0), c), None);
    }

    /// Scripts that have none and record each one asked for, to see a script run at once.
    #[derive(Default)]
    struct Asked(Vec<String>);
    impl crate::scripting::events::Scripts for Asked {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            self.0.push(name.into());
            None
        }
    }

    fn member(w: &mut World, at: Vec3) -> u32 {
        let area = w.place(w.hero()).unwrap().area;
        let m = w.add(ObjectType::Creature, "m", "", area, at);
        crate::game::party::membership::set_follower_state(w, m, 1);
        m
    }

    /// The ambient branch of `CCCreature::Update` (0x006BE5A0-0x006BE6D7): only a creature outside the party with the system
    /// enabled counts its clock, so one enabled later does not fire at once; past 3000 ms, strictly, AMBIENT_CONTINUE runs
    /// on its script at once (`RunEventScript`), not through the queue. Branches: 0x006BE5EC (enabled), 0x006BE616 (past
    /// 3000), 0x006BE627 (RUNNING), 0x006BE5C2 (in the party), 0x006BE6CB (run at once).
    #[test]
    fn the_ambient_clock_counts_only_while_enabled_and_its_event_runs_at_once() {
        let (mut w, c) = setup();
        w.script_state_mut(c).unwrap().script = "amb".into();
        /// Fixture: one update's milliseconds.
        const TICK_MS: f32 = 1000.0;
        // The turn runs the branch only where its ambient flag is set (`Turn::ambient`).
        let tick = |w: &mut World| {
            let mut asked = Asked::default();
            let mut done = crate::scripting::events::Dispatched::default();
            if ambient_branch(w, c) {
                ambient(w, &mut asked, None, c, TICK_MS, &mut done);
            }
            asked.0
        };
        for _ in 0..5 {
            assert!(tick(&mut w).is_empty());
        }
        let enable = |w: &mut World, state: i32| {
            w.script_state_mut(c)
                .unwrap()
                .locals
                .ints
                .insert("AMBIENT_SYSTEM_STATE".into(), state);
        };
        enable(&mut w, AMBIENT_ENABLED);
        for _ in 0..3 {
            assert!(tick(&mut w).is_empty(), "3000 ms is not past the period");
        }
        let queued = w.queue_len();
        assert_eq!(tick(&mut w), ["amb"]);
        assert_eq!(w.queue_len(), queued, "run at once, not queued");
        // RUNNING (0x40): the clock goes round and nothing is sent.
        enable(&mut w, AMBIENT_ENABLED | AMBIENT_RUNNING);
        for _ in 0..8 {
            assert!(tick(&mut w).is_empty());
        }
        // A party member takes no ambient branch.
        enable(&mut w, AMBIENT_ENABLED);
        crate::game::party::membership::set_follower_state(&mut w, c, 1);
        assert!(!ambient_branch(&w, c));
    }

    /// A party of the hero, far off, then members at these places, joined in this order.
    fn party_at(w: &mut World, places: &[Vec3]) -> Vec<u32> {
        let hero = w.hero();
        w.place_mut(hero).unwrap().position = Vec3::new(1000.0, 1000.0, 0.0);
        places.iter().map(|&p| member(w, p)).collect()
    }

    /// 0x00630138, 0x006301CC: the active list is walked from its first index; the first member within range is the one
    /// answered, though a later one is nearer.
    #[test]
    fn find_member_within_range_2d_0x00630120_answers_the_first_in_party_order() {
        let (mut w, _) = setup();
        let m = party_at(&mut w, &[Vec3::new(40.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)]);
        assert_eq!(
            member_within_range_2d(&w, Vec3::ZERO, AMBIENT_RANGE_SQUARED),
            Some(m[0])
        );
        // `SetPartyLeader` moves the second to the head of the list, before the first.
        crate::game::party::membership::for_script_set_party_leader(&mut w, m[1]);
        assert_eq!(
            member_within_range_2d(&w, Vec3::ZERO, AMBIENT_RANGE_SQUARED),
            Some(m[1])
        );
    }

    /// 0x006301A2-0x006301B6: the distance is x and y alone; a member far above the place is within range.
    #[test]
    fn find_member_within_range_2d_0x00630120_the_height_does_not_count() {
        let (mut w, _) = setup();
        let m = party_at(&mut w, &[Vec3::new(30.0, 30.0, 1000.0)]);
        assert_eq!(
            member_within_range_2d(&w, Vec3::new(0.0, 0.0, -500.0), AMBIENT_RANGE_SQUARED),
            Some(m[0])
        );
    }

    /// 0x006301C0 `FCOMPP; TEST AH, 0x41; JZ`: only a sum strictly below the range is within; a member exactly at it is
    /// passed over for the next.
    #[test]
    fn find_member_within_range_2d_0x00630120_the_range_is_strict() {
        let (mut w, _) = setup();
        let m = party_at(&mut w, &[Vec3::new(30.0, 40.0, 0.0), Vec3::new(0.0, 49.0, 0.0)]);
        assert_eq!(
            member_within_range_2d(&w, Vec3::ZERO, AMBIENT_RANGE_SQUARED),
            Some(m[1])
        );
    }

    /// 0x0063021E-0x0063022A: with no member within range the answer is none (0xFFFFFFFF, false).
    #[test]
    fn find_member_within_range_2d_0x00630120_answers_none_with_no_member_near() {
        let (mut w, _) = setup();
        party_at(&mut w, &[Vec3::new(60.0, 0.0, 0.0), Vec3::new(0.0, -51.0, 0.0)]);
        assert_eq!(member_within_range_2d(&w, Vec3::ZERO, AMBIENT_RANGE_SQUARED), None);
    }

    /// 0x00630187-0x006301CA: the distance is the only test; a dead member in another area is still found.
    #[test]
    fn find_member_within_range_2d_0x00630120_any_area_alive_or_dead() {
        let (mut w, _) = setup();
        let m = party_at(&mut w, &[Vec3::new(10.0, 0.0, 0.0)]);
        let other = w.module();
        w.put_in_area(m[0], other);
        w.set_dead_for_test(m[0], true);
        assert_eq!(
            member_within_range_2d(&w, Vec3::ZERO, AMBIENT_RANGE_SQUARED),
            Some(m[0])
        );
    }

    /// The per-creature phases run in the world pass's order (`World_Update` 0x0064B010, levels 4 to 0): what they queue,
    /// a heartbeat here, comes from the controlled creature first, then the party, then the rest, and the same each run.
    #[test]
    fn the_updates_events_are_queued_in_the_pass_order() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.place(hero).unwrap().area;
        let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
        let m = member(&mut w, Vec3::ZERO);
        crate::game::party::selection::restore_selected(&mut w, hero, hero);
        crate::ai::ai_level::update_all_ai_levels(&mut w);
        for c in [hero, stranger, m] {
            crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).heartbeat = Some(0.5);
        }
        crate::ai::ai_slice::run_pass(&mut w, 16.0, false, &mut |_, _| {});
        crate::ai::ai_slice::run_pass(&mut w, 1000.0, false, &mut |w, id| {
            statue_party_byte(w, id);
            check_roam_distance(w, id, 1000.0);
            heartbeat(w, id, 1000.0);
        });
        let from: Vec<u32> = w.take_due_events_for_test().iter().map(|e| e.creator).collect();
        assert_eq!(from, [hero, m, stranger]);
    }

    /// The party byte (+0xC95) is the statue block's: a statue keeps what it had when it became one.
    #[test]
    fn the_party_byte_is_made_in_the_statue_block_and_kept_by_a_statue() {
        let (mut w, c) = setup();
        let escort = member(&mut w, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, escort, 0);
        crate::game::party::membership::add_non_party_follower(&mut w, escort);
        raise_update_events(&mut w, 16.0);
        assert!(party_byte(&w, escort) && !party_byte(&w, c));
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .statue
            .is_statue = true;
        crate::game::party::membership::set_follower_state(&mut w, c, 1);
        raise_update_events(&mut w, 16.0);
        assert!(!party_byte(&w, c), "a statue's byte is not made again");
    }

    /// `CCCreature::InPartyByte` (0x0069F140, `MOV AL, byte ptr [ECX + 0xc95]`): the byte as the update last made it, not
    /// the party as it is: a member that joined reads clear until its update, one that left reads set until its next.
    #[test]
    fn in_party_byte_0x0069f140_answers_the_kept_byte_not_the_party_now() {
        let (mut w, _) = setup();
        let m = member(&mut w, Vec3::ZERO);
        assert!(crate::game::party::membership::in_party(&w, m));
        assert!(!party_byte(&w, m), "joined, not yet updated");
        raise_update_events(&mut w, 16.0);
        assert!(party_byte(&w, m));
        crate::game::party::membership::set_follower_state(&mut w, m, 0);
        assert!(!crate::game::party::membership::in_party(&w, m));
        assert!(party_byte(&w, m), "left, not yet updated");
        raise_update_events(&mut w, 16.0);
        assert!(!party_byte(&w, m));
    }

    /// `CCCreature::InPartyByte` (0x0069F140): a load and a return, nothing written: asking a member's byte before its update
    /// does not make it.
    #[test]
    fn in_party_byte_0x0069f140_writes_nothing() {
        let (mut w, _) = setup();
        let m = member(&mut w, Vec3::ZERO);
        assert!(!party_byte(&w, m));
        assert!(!party_byte(&w, m));
        assert!(!crate::test_support::creature_data(w.get(m).unwrap()).timers.party_byte);
    }
}
