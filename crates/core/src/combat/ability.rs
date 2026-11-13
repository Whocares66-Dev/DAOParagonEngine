//! The use-ability command, the scripts' side (milestone S5; DAOLib dev/ABILITIES.md, read in the
//! exe by lib-agent-2, and dev/TURN_BASED.md, "A command's timed phases"). One
//! `CommandUseAbility` (582, `COMMAND_TYPE_USE_ABILITY` 25) is one use: the engine checks the
//! caster may use it ([`can_use`], the step at `0x00743F50`), walks into its range and turns, runs
//! `EVENT_TYPE_COMMAND_PENDING` at once on the caster's own script ([`ability_pending`];
//! `rules_core` hands it to `ability_core`, which answers with `SetCommandResult`), conjures, runs
//! `EVENT_TYPE_ABILITY_CAST_START` at once on `ability_core` ([`cast_start`]; the scripts take the
//! cost there), plays the cast, and at its impact queues `EVENT_TYPE_ABILITY_CAST_IMPACT` to the
//! caster with the script `ability_core` ([`cast_impact`]), which runs the spell's own script.
//! An ability with a projectile sends `EVENT_TYPE_ABILITY_PROJECTILE_LAUNCHED` at the launch
//! ([`projectile_launched`]; `ability_core` sets the cooldown there) and its impact comes when the
//! projectile arrives ([`Flight::seconds_to`]). The cost and the cooldown are the scripts', never
//! set here. The host walks, turns, plays the clips and times the phases; the rows and events are
//! made here.

use crate::combat::CastRecord;
use crate::combat::attack::{COMMAND_PENDING, FAILED};
use crate::commands::{Location, USE_ABILITY};
use crate::vm::events::{EventData, Queued};
use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;

/// script.ldf's `EVENT_TYPE_ABILITY_CAST_IMPACT` and `EVENT_TYPE_ABILITY_CAST_START`; and
/// `EVENT_TYPE_ABILITY_PROJECTILE_LAUNCHED`, not in script.ldf (`ability_core`'s `case 93`).
pub const ABILITY_CAST_IMPACT: i32 = 31;
pub const ABILITY_CAST_START: i32 = 32;
pub const PROJECTILE_LAUNCHED: i32 = 93;

/// The script the engine names for an ability's cast and impact (`0x006985F0`, given the name).
pub const ABILITY_CORE: &str = "ability_core";

/// script.ldf's `COMMAND_RESULT_SUCCESS`, what `ability_core` answers COMMAND_PENDING with when the
/// ability may go on.
pub const RESULT_SUCCESS: i32 = 1;

/// script.ldf's `COMMAND_FAILED_DISABLED` (−8): the caster may not use abilities of the type.
pub const DISABLED: i32 = -8;
/// The conjure's answer where its object is not a creature (`CSSubActionHandler::Conjure` 0x007A66A0 returns -3 at 0x007A66B4).
pub const NOT_A_CREATURE: i32 = -3;

/// The farthest an ability is used from: a ranges.gda `PrimaryRange` is capped here
/// (`0x0069F330`).
pub const MAX_RANGE: f32 = 60.0;

use crate::tables::TABLE_ABILITIES;

/// m2da_base's numbers of the tables read (the scripts' `TABLE_*`; DAOLib dev/gda_tables.csv):
/// ranges, spellconjuringspeeds, anim_* (Animations), prj_base (Projectiles).
const TABLE_RANGES: i32 = 134;
const TABLE_CONJURING_SPEEDS: i32 = 135;
const TABLE_ANIMATIONS: i32 = 0;
const TABLE_PROJECTILES: i32 = 1006;
/// prj_base's table number, for the hosts that read its rows themselves.
pub const PROJECTILES_TABLE: i32 = TABLE_PROJECTILES;

/// The columns of an ability's abi_* row the engine reads to carry it out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AbilityRow {
    pub id: i32,
    /// 1 talent, 2 spell, 3 skill, 4 item (`ABILITY_TYPE_*`).
    pub ability_type: i32,
    pub cost: f32,
    pub target_type: i32,
    /// Its ranges.gda row; 0 for melee reach.
    pub range: i32,
    /// Its spellconjuringspeeds.gda row.
    pub speed: i32,
    /// anim_* rows of its conjure and its cast, 0 for none.
    pub conjure_anim: i32,
    pub cast_anim: i32,
    /// Its prj_base row, 0 for none.
    pub projectile: i32,
    /// Its conjure's visual effect (ConjureVFX, a row of the visual effects table), 0 for none.
    pub conjure_vfx: i32,
    /// Crust_ID: the caster's crust hook its projectile is held at before its release (crusts.gda's:
    /// 2 Right Cast, 3 Left Cast, 5 Head; 0 the node Prop01), read by the projectile's maker alone.
    pub crust: i32,
    pub flags: i32,
    /// `ConjureAnim`, `Speed` or `ConjureVFX` could not be read: the builder (0x00743F50) then queues no sub-action 50
    /// (0x00744576, 0x00744596, 0x007445B6), its approach and turn left to run and the command to end after them.
    pub conjure_unread: bool,
}

impl AbilityRow {
    /// The ability's row; none where `AbilityType`, `TargetType` or `Range` cannot be read (the
    /// step then queues nothing and the command ends, `0x00743F50`).
    pub fn read(data: &dyn Data, ability: i32) -> Option<Self> {
        let int = |c: &str| data.m2da_int(TABLE_ABILITIES, c, ability, "");
        Some(Self {
            id: ability,
            ability_type: int("AbilityType")?,
            target_type: int("TargetType")?,
            range: int("Range")?,
            cost: data.m2da_float(TABLE_ABILITIES, "Cost", ability, "").unwrap_or(0.0),
            speed: int("Speed").unwrap_or(0),
            conjure_anim: int("ConjureAnim").unwrap_or(0),
            cast_anim: int("CastAnim").unwrap_or(0),
            projectile: int("Projectile").unwrap_or(0),
            conjure_vfx: int("ConjureVFX").unwrap_or(0),
            crust: int("Crust_ID").unwrap_or(0),
            flags: int("Flags").unwrap_or(0),
            conjure_unread: ["ConjureAnim", "Speed", "ConjureVFX"].iter().any(|c| int(c).is_none()),
        })
    }

    /// The distance it is used from: ranges.gda's `PrimaryRange` of its `Range`, capped at 60 m;
    /// none for `Range` 0, used from melee reach (attack.rs's `reach`).
    pub fn reach(&self, data: &dyn Data) -> Option<f32> {
        (self.range != 0).then(|| {
            data.m2da_float(TABLE_RANGES, "PrimaryRange", self.range, "")
                .unwrap_or(0.0)
                // `ClampReach60` (0x0069F330) caps the top only: x below 60 passes whatever its sign, 60 for x >= 60 or NaN
                // (0x0069F33F, the x87 flag test).
                .min(MAX_RANGE)
        })
    }

    /// How many loops of its conjure's loop clip it plays: spellconjuringspeeds.gda's `Speed` of
    /// its `Speed` row (1 Instant 0, 2 Fast 1, 3 Normal 2, 4 Slow 4, 5 Ritual 6).
    pub fn conjure_loops(&self, data: &dyn Data) -> i32 {
        data.m2da_int(TABLE_CONJURING_SPEEDS, "Speed", self.speed, "")
            .unwrap_or(0)
            .max(0)
    }

    /// The anim_* row of its conjure's loop clip: anim_*'s `TransitionTo` of `ConjureAnim`
    /// (`0x005CA6B0`); none without a conjure.
    pub fn conjure_loop_anim(&self, data: &dyn Data) -> Option<i32> {
        (self.conjure_anim > 0)
            .then(|| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", self.conjure_anim, ""))
            .flatten()
            .filter(|r| *r > 0)
    }
}

/// The conjure's seconds (the step's int 4; the builder `Commands::UseAbilityStart` 0x00743F50, read again 2026-11-07; DAOLib
/// dev/ABILITIES.md, "Conjure time arithmetic"). The whole of it is inside "ConjureAnim is not 0" (0x007445D6). `looped` is
/// the loop clip's length (0x005CA6B0 names the clip, 0x00694E50 measures it) where that clip loops on the caster
/// (`CCObject::IsAnimationLooping` 0x00695390, 0x0074462A), none where it does not: then the loop's length is taken as 0 and
/// the loops are not counted. With loops > 0 (0x00744659) it is `loops` of the loop clip's length plus the start clip's,
/// else 0 (IMUL then ADD, 0x0074465B). A command time T above 0 (0x00744693), the command's own FLOAT 0
/// (`CDataArrays::GetFloat(0)`, 0x00744679), gives `start - (int)(T × −1000.0)` ms (the double at 0x00B0ECF8, converted by
/// the truncating 0x008E34F0): the start clip's length plus T in whole milliseconds, the loops' result discarded. Times
/// here are seconds.
pub fn conjure_seconds(start: f32, looped: Option<f32>, loops: i32, command_time: f32) -> f32 {
    let start_ms = (start * 1000.0) as i32;
    let mut ms = match looped {
        Some(l) if loops > 0 => (l * 1000.0) as i32 * loops + start_ms,
        _ => 0,
    };
    if command_time > 0.0 {
        ms = start_ms + (command_time as f64 * 1000.0) as i32;
    }
    ms as f32 / 1000.0
}

/// The conjure clip's speed, the step's float 0 (the builder 0x00743F50 at 0x007446AE..0x007446D1): 1, unless the start clip
/// is longer than the conjure (0x007446BC), the loop clip has no length (`looped` none or 0: 0x007446C3) and the conjure is
/// above 0 (0x007446C7), when it is the start clip's length over the conjure's, so the start clip is played within a command
/// time shorter than it. `seconds` is [`conjure_seconds`].
pub fn conjure_speed(start: f32, looped: Option<f32>, seconds: f32) -> f32 {
    let (start_ms, ms) = (
        (start * crate::ai_slice::MS_PER_SECOND) as i32,
        (seconds * crate::ai_slice::MS_PER_SECOND).round() as i32,
    );
    let loop_ms = looped.map_or(0, |l| (l * crate::ai_slice::MS_PER_SECOND) as i32);
    if start_ms > ms && loop_ms == 0 && ms > 0 {
        start_ms as f32 / ms as f32
    } else {
        1.0
    }
}

/// The milliseconds of the conjure's visual effect (0x00744709..0x0074473E): the conjure's ms over its speed, truncated (the
/// control word's rounding set to 0xC00, chop, around the `FISTP`).
pub fn conjure_effect_ms(seconds: f32, speed: f32) -> i32 {
    let ms = (seconds * crate::ai_slice::MS_PER_SECOND).round() as i32;
    (ms as f32 / speed) as i32
}

/// The sub-actions `Commands::UseAbilityStart` (0x00743F50) queues before the use's sub-action 50, by the caster's effects'
/// flags as the builder reads them (`GetEffectsFlags`, the appearance's `DefaultEffectFlags` among them): none for a use on
/// the caster itself (0x0074424A); else the approach (4, 14 or 15) unless bit 1 (`EFFECT_FLAG_DISABLE_MOVEMENT`) is set
/// (`TEST AL, 1` at 0x0074425D), so a creature that may not move uses it from where it stands; and the turn to face (39 or
/// 40) unless bit 2 is set (`TEST AL, 2` at 0x00744483), so one that may not turn uses it unturned. Read once, at the start:
/// an effect taken or given later changes neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseMoves {
    pub approach: bool,
    pub turn: bool,
}

pub fn use_moves(world: &World, data: Option<&dyn Data>, caster: u32, target: u32) -> UseMoves {
    if target == caster {
        return UseMoves {
            approach: false,
            turn: false,
        };
    }
    let flags = crate::effects::effects_flags(world, data, caster);
    UseMoves {
        approach: flags & crate::combat::attack::FLAG_MOVEMENT_DISABLED == 0,
        turn: flags & crate::combat::attack::FLAG_TURN_DISABLED == 0,
    }
}

/// The sub-action `Commands::UseAbilityStart` (0x00743F50) queues to bring the caster to a target it is not: an ability of
/// `Range` 0 (the test at 0x0074427B) goes to melee reach of an object (4, 0x007442E1 not taken); one of another range to
/// within its reach of an object (15, 0x00744431 not taken); either at the ground (`ground`: the target -1) to a point (14).
pub fn approach_kind(range: i32, ground: bool) -> u32 {
    if ground {
        crate::commands::SUBACTION_APPROACH_POINT
    } else if range == 0 {
        crate::commands::SUBACTION_APPROACH_MELEE
    } else {
        crate::commands::SUBACTION_APPROACH_OBJECT
    }
}

/// The sub-action that turns the caster to its target: toward the ground point (40) or an object (39), by the target -1
/// (0x0074449C).
pub fn turn_kind(ground: bool) -> u32 {
    if ground {
        crate::commands::SUBACTION_TURN_POINT
    } else {
        crate::commands::SUBACTION_TURN_OBJECT
    }
}

/// The target a use-ability command is carried out on (`Commands::UseAbilityStart` 0x00743F50 at 0x007441AC..0x007441D4): its
/// object 0 while an object of that id exists (`GetObjectById` 0x005D5BE0, 0x007441B0: not an area, the module or the party); else, gone or never given,
/// `OBJECT_INVALID`, a use on the ground at the command's vector 0, which the target test then judges by the ground bit.
pub fn use_target(world: &World, target: u32) -> u32 {
    if world.object(target).is_some() {
        target
    } else {
        OBJECT_INVALID
    }
}

/// Whether the conjure's run fails −8 (`CSSubActionHandler::Conjure` 0x007A66A0 at 0x007A66DA, on every run of the
/// sub-action, the first and each after): the use's int 2, `4 << AbilityType` ([`disabled_mask`]), meets the caster's
/// effects' flags now, so an effect that disables the caster after the use began ends it in its conjure.
pub fn conjure_disabled(world: &World, data: Option<&dyn Data>, caster: u32, ability_type: i32) -> bool {
    crate::effects::effects_flags(world, data, caster) & disabled_mask(ability_type) != 0
}

/// The conjure's first run (`CSSubActionHandler::Conjure` 0x007A66A0, its flag 0 not yet set: 0x007A66F5): Err(−3) where the
/// object is not a creature (its slot 0x10 answers none, 0x007A66B4, before anything); Err(−8) where
/// [`conjure_disabled`] (0x007A66DA, before anything else); with no `ConjureAnim` (the use's int 5, 0x007A6709) done with
/// nothing started, Ok(false); else the use's held visual effect started where it has one (its int 3, 0x007A671B:
/// [`crate::effects::start_held_visual_effect`]) and Ok(true): the caster's walk is to be dropped
/// (`CCCreature::DropWalk`, the call at 0x007A6728: its path cleared and its movement state 0, the host's walker), so a
/// caster still walking stops as its conjure begins.
pub fn conjure_first_run(
    world: &mut World,
    data: Option<&dyn Data>,
    caster: u32,
    ability_type: i32,
    conjure_anim: i32,
    effect: i32,
) -> Result<bool, i32> {
    if world
        .get(caster)
        .is_none_or(|o| o.kind != crate::world::ObjectType::Creature)
    {
        return Err(NOT_A_CREATURE);
    }
    if conjure_disabled(world, data, caster, ability_type) {
        return Err(DISABLED);
    }
    if conjure_anim == 0 {
        return Ok(false);
    }
    if effect != 0 {
        crate::effects::start_held_visual_effect(world, caster, effect);
    }
    Ok(true)
}

/// The frame the flight PREDICTIONS ([`Flight::seconds_to`], [`Flight::speed_at`]) step at, 60 Hz. The engine steps by its
/// own frame's `dt` (`CProjectile::UpdateFlying`, 0x007E9170), and Paragon's ability projectiles do too (scripting.rs,
/// [`Flight::step`] with the frame's dt); a prediction is a frame's quantum off.
const FLIGHT_STEP: f32 = 1.0 / 60.0;

/// A projectile's flight, prj_base's `InitialSpeed`, `Acceleration`, `MinSpeed` and `TopSpeed` (m/s and m/s²), the
/// engine's own integration (`CProjectile::UpdateFlying`, 0x007E9170, launch 0x007E80E0; DAOLib dev/EFFECTS.md, "Flight
/// integration", read 2026-10-22): the launch sets the velocity to `InitialSpeed` × the direction and moves nothing;
/// each later frame the speed is `|v| + Acceleration × dt`, raised to `MinSpeed` and cut to `TopSpeed`, the velocity
/// re-aimed at the destination, and the position moved by `v × dt`, or set to the destination when the remainder is
/// under a step. The speed is kept from frame to frame, so the floor lifts it once and the acceleration is added on top:
/// Arcane Bolt (InitialSpeed 5, MinSpeed 15, Acceleration 10) flies 15 + 10 t, not max(15, 5 + 10 t). The swept
/// collision and the over-1000 m removal are the host's. A `Simulation` row skips all that: its velocity gains `Mass` x
/// (0, 0, -9.81) x dt (the three floats at 0x00C11840, read 2026-11-02), nothing re-aims it and no arrival test ends it;
/// [`crate::combat::attack::Flying`] flies both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub initial: f32,
    pub acceleration: f32,
    pub min: f32,
    pub top: f32,
    /// prj_base's `Simulation` (ballistic): the velocity falls by `mass` x gravity, the speed rules are not used.
    pub simulation: bool,
    /// prj_base's `Mass` (read at the launch, 0x007E80E0): the ballistic path's scale, not a force's.
    pub mass: f32,
    /// prj_base's `StaticCollisions` (+0x38): whether the flight is swept against the level (0x007E8C10).
    pub static_collisions: bool,
    /// prj_base's `DynamicCollisions` (+0x39): whether the flight is also swept for the objects it passes through
    /// (0x007E8C10 part 2: the traps' and ballistas' bolts hit a creature in their way though no static shape stops them).
    pub dynamic_collisions: bool,
    /// The row's model's length (+0x46C, `LoadModel` 0x007E7390): a stopped projectile sits that far, in part, into what it
    /// hit ([`crate::combat::attack::stuck_depth`]). 0 where the host has not read the model.
    pub length: f32,
    /// The row's model's width (+0x470, `LoadModel` 0x007E7633): above 0.1 (the double at 0x00AE7D70) the dynamic sweep casts two more rays
    /// that far to either side (0x007E8D87). 0 when the host reads no models.
    pub width: f32,
}

impl Flight {
    /// A prj_base row's flight; none for row 0 or one not read. The columns are those `ProjectileCache::ProjectileEntry::Load`
    /// (0x007E68C0) reads into the cache entry (ModelName, Acceleration, MinSpeed, TopSpeed, ImpactTimeout, the two collisions,
    /// Simulation, AlphaFade); the cache itself (`CreateEntry` 0x007E8B30) is the M2DA reads' own.
    pub fn read(data: &dyn Data, projectile: i32) -> Option<Self> {
        if projectile <= 0 {
            return None;
        }
        let float = |c: &str| data.m2da_float(TABLE_PROJECTILES, c, projectile, "");
        let initial = float("InitialSpeed")?;
        let acceleration = float("Acceleration").unwrap_or(0.0);
        let top = float("TopSpeed").filter(|t| *t > 0.0).unwrap_or(initial.max(1.0));
        let min = float("MinSpeed").unwrap_or(0.0).max(0.0);
        let simulation = data
            .m2da_int(TABLE_PROJECTILES, "Simulation", projectile, "")
            .is_some_and(|s| s != 0);
        let mass = float("Mass").unwrap_or(0.0);
        let static_collisions = data
            .m2da_int(TABLE_PROJECTILES, "StaticCollisions", projectile, "")
            .is_some_and(|s| s != 0);
        let dynamic_collisions = data
            .m2da_int(TABLE_PROJECTILES, "DynamicCollisions", projectile, "")
            .is_some_and(|s| s != 0);
        Some(Self {
            initial,
            acceleration,
            min,
            top,
            simulation,
            mass,
            static_collisions,
            dynamic_collisions,
            length: data.projectile_length(projectile).unwrap_or(0.0),
            width: data.projectile_width(projectile).unwrap_or(0.0),
        })
    }

    /// One frame's speed from the running one: `|v| + Acceleration × dt`, then the floor, then the top (0x007E9170).
    pub fn step(&self, speed: f32, dt: f32) -> f32 {
        (speed.abs() + self.acceleration * dt).max(self.min).min(self.top)
    }

    /// The speed after `t` seconds of frames (the launch frame's `InitialSpeed` before the first).
    pub fn speed_at(&self, t: f32) -> f32 {
        let mut v = self.initial;
        for _ in 0..(t.max(0.0) / FLIGHT_STEP) as usize {
            v = self.step(v, FLIGHT_STEP);
        }
        v
    }

    /// The seconds the projectile takes to fly `distance` metres, frame by frame: it arrives on the frame whose step
    /// is more than the remainder (the position snaps to the destination). A straight flight at a fixed destination.
    pub fn seconds_to(&self, distance: f32) -> f32 {
        let mut remaining = distance.max(0.0);
        let mut v = self.initial;
        let mut frames = 0u32;
        // An hour at most: a flight that never moves ends there.
        for _ in 0..216_000 {
            v = self.step(v, FLIGHT_STEP);
            frames += 1;
            let step = v * FLIGHT_STEP;
            if remaining <= step {
                break;
            }
            remaining -= step;
        }
        frames as f32 * FLIGHT_STEP
    }
}

/// The `EFFECT_FLAG_DISABLE_*` bit that stops abilities of a type: the command's mask is `4 << AbilityType` (`MOV EDX, 4;
/// SHL EDX, CL` at 0x007447F8, ABILITIES.md "Sub-action 50", and CanUseAbility's own shift): talents 8, spells 16, skills
/// 32, items 64, and 4 (`EFFECT_FLAG_DISABLE_COMBAT`) for type 0, which an ability with no row reads as. SHL takes the
/// count modulo 32, as `wrapping_shl` does.
pub fn disabled_mask(ability_type: i32) -> i32 {
    4_i32.wrapping_shl(ability_type as u32)
}

/// The item an item ability is used from (the UseAbility step, `0x00743F50`: "object 1, or found by the string 0's tag
/// through `0x006A6400`", which looks in the user's inventory by ability and tag; DAOLib dev/ABILITIES.md and
/// script_commands/inventory.md). `given` is the command's object 1: the exe fetches it with `GetItemById` alone (0x0074413A,
/// 0x005D5870), so any item that exists, whoever holds it; else [`find_ability_item`] over the caster's backpack, called with
/// its flag clear (`PUSH 0` at 0x007440A9, before the `CALL` at 0x007440B4).
pub fn item_for_use(world: &World, caster: u32, ability: i32, tag: &str, given: u32) -> Option<u32> {
    if given != OBJECT_INVALID {
        return world.get(given).and_then(|o| o.item.as_ref()).map(|_| given);
    }
    find_ability_item(world, caster, ability, tag, false)
}

/// `CCCreature::FindAbilityItem` (0x006A6400): in the creature's backpack alone (its inventory's +8 `ItemLocation`, never the
/// worn items), the first item that carries `ability` and, where `tag` is not empty, has that tag (case-blind,
/// `EqualsNoCase`). Failing a tag match, the first item of the ability whose tag differs is the answer unless `exact_only`
/// (the exe's flag byte, set by `RemoveItemAbilityFromMembers`, clear for `UseAbilityStart` and `SetQuickslot`).
pub fn find_ability_item(world: &World, holder: u32, ability: i32, tag: &str, exact_only: bool) -> Option<u32> {
    let mut fallback = None;
    for &item in world.backpack(holder) {
        let Some(o) = world
            .get(item)
            .filter(|o| o.item.as_ref().is_some_and(|i| i.ability == ability))
        else {
            continue;
        };
        if tag.is_empty() || o.tag.eq_ignore_ascii_case(tag) {
            return Some(item);
        }
        fallback = fallback.or(Some(item));
    }
    fallback.filter(|_| !exact_only)
}

/// `CanUseAbility(ability, 0, 0)` as the aim's check asks it (`GameModeExplore::CheckTargeting` 0x00711E80): no reason
/// kept and no tag ([`can_use_ability`]). Err is the −1 of a refusal.
pub fn usable(f: &mut Functions<'_>, caster: u32, ability: i32) -> Result<(), i32> {
    can_use_ability(f, caster, ability, "", None)
        .map(|_| ())
        .map_err(|r| r.status)
}

/// The checks of one use as the command's builder makes them (`Commands::UseAbilityStart` 0x00743F50), with the item it
/// carries (`tag`, the command's string 0, and `given`, its object 1), before anything is queued:
/// - the caster there and alive;
/// - the row's `AbilityType`, `TargetType` and `Range` read (0x0074401F, 0x0074403F, 0x0074405F), none refusing;
/// - for an item ability (0x0074406E), the item: object 1, else found by the tag ([`item_for_use`], 0x00744085, 0x007440BB),
///   which must exist (0x0074413A);
/// - [`can_use_ability`] with that item's tag (`item + 0xB8` pushed at 0x00744151), or none for another type (0x0074415F),
///   and no reason (0x00744161).
///
/// Ok is the row and the item (`OBJECT_INVALID` where the ability is not an item's); Err the command's status and the
/// refusal in words, for a caller that answers a person (the remote control).
pub fn check_use_why(
    f: &mut Functions<'_>,
    caster: u32,
    ability: i32,
    tag: &str,
    given: u32,
) -> Result<(AbilityRow, u32), (i32, String)> {
    if f.world.get(caster).is_none() || f.world.creature_dead(caster) {
        return Err((FAILED, "the caster is gone or dead".into()));
    }
    let row = f
        .data
        .and_then(|d| AbilityRow::read(d, ability))
        .ok_or_else(|| (FAILED, "the ability has no readable row in abi_base".to_owned()))?;
    let (item, item_tag) = if row.ability_type == ITEM_TYPE {
        let item = item_for_use(f.world, caster, ability, tag, given).ok_or_else(|| {
            (
                FAILED,
                "no item of that ability (and tag) in the caster's inventory".to_owned(),
            )
        })?;
        (item, f.world.get(item).map(|o| o.tag.clone()).unwrap_or_default())
    } else {
        (OBJECT_INVALID, String::new())
    };
    can_use_ability(f, caster, ability, &item_tag, None).map_err(|r| (r.status, r.why))?;
    Ok((row, item))
}

/// `CanUseAbility`'s talk-table reasons (DAOLib dev/ABILITIES.md, "Why an ability is greyed"; `dao/Addresses.h`,
/// kCCCreatureStats_CanUseAbility): an item ability whose item is gone, "You no longer have this item"; an effect
/// disabling the ability's type; the cost, of mana or of stamina; conjuring this ability already, "Ability is being
/// cast". The use conditions' are [`crate::combat::REASON_RANGED`] and the others by it.
pub const REASON_NO_ITEM: i32 = 244_342;
pub const REASON_DISABLED: i32 = 223_888;
pub const REASON_NO_MANA: i32 = 376_267;
pub const REASON_NO_STAMINA: i32 = 376_268;
pub const REASON_CASTING: i32 = 395_779;

/// Blood Magic, the modal ability whose being active excuses the cost (`dao/Addresses.h`, kCCCreatureStats_CanUseAbility).
const BLOOD_MAGIC: i32 = 10_700;

/// properties.gda's fatigue (41), raising the cost, and CurrentClass (27).
const FATIGUE: i32 = 41;
/// The property `CCCreatureStats::GetClass` (0x0071B010) reads, `push 0x1b` at 0x0071B036.
pub const CURRENT_CLASS: i32 = 27;

/// A refusal of [`can_use_ability`]: the command's status (−1, or −8 for a disabling effect), the talk-table reason the
/// exe leaves in its reason (none where nothing was written: a cooldown, a missing caster; `CanUseItem`'s writes 0), and
/// the reason in words.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub status: i32,
    pub reason: Option<i32>,
    pub why: String,
}

/// The cost `CanUseAbility` (0x0071CE90) compares with the current mana or stamina: `cost * (fatigue * 0.01 + 1.0)`, in
/// doubles (0.00999999977648 at 0x00AE7FF0, 1.0 at 0x00ADE218), with no rounding and no difficulty term; the scripts' own
/// `Ability_GetAbilityCost` rounds and divides by the difficulty's use modifier, and is the scripts'.
fn engine_cost(cost: f32, fatigue: f32) -> f32 {
    (f64::from(cost) * (f64::from(fatigue) * f64::from(0.01_f32) + 1.0)) as f32
}

/// `CreatureAbilities::CanUseItem` (0x0062AA80): the instance of the ability and `tag` in the creature's list (`FindInList`
/// 0x0062A300, 0x0062AAB1), its `SourceItem` an item that exists (`GetItemById` 0x005D5870, 0x0062AACC), and the
/// creature's use test of that item (`ForScript_CanUseItem` 0x006AE8B0, returned at 0x0062AAD1). False where any is
/// missing.
fn can_use_item(f: &mut Functions<'_>, creature: u32, ability: i32, tag: &str) -> bool {
    let Some(item) = crate::party::item_abilities::instance_of(f.world, creature, ability, tag).map(|i| i.item) else {
        return false;
    };
    if f.world.get(item).is_none_or(|o| o.item.is_none()) {
        return false;
    }
    f.can_use_item(creature, item)
}

/// `CCCreatureStats::CanUseAbility(ability, int* reason, wstring* tag)` (0x0071CE90; DAOLib dev/ABILITIES.md, "Why an
/// ability is greyed"): the one rule the use-ability command's builder (0x00743F50), the player's order (0x00711B50), the
/// aim's check (0x00711E80) and the quickbar's refresh (0x0071D1B0) ask, in the exe's order:
/// 1. ability 0 is refused, nothing written (0x0071CED6);
/// 2. the type is abi_base's `AbilityType`, 0 where the row has none (`GetAbilityType` 0x00719990, read at 0x0071CEDB); an
///    item ability (type 4, 0x0071CEF9) needs a source for `tag` (`HasAbilitySource` 0x0071C0A0 with no item id,
///    [`crate::party::item_abilities::has_ability_source`], called at 0x0071CF19, tested at 0x0071CF20; else
///    [`REASON_NO_ITEM`]) and, for a creature with the party's data (0x0071CF4C), its item usable
///    ([`party_can_use_item`], 0x0071CF5F; else reason 0, written at 0x0071CF58); no other type is asked whether the
///    creature has it;
/// 3. an active modal ability (the +0xF8 set, 0x0071CF9C) is usable with no more said, so a sustained one can be turned off;
/// 4. an effect disabling the type or the input: `(4 << type | 0x80) & GetEffectsFlags` (0x0071CFC3), [`REASON_DISABLED`]
///    and status −8;
/// 5. the cost, abi_base's `Cost` (0 where the row has none, `CRules::GetFloat`) × (1 + fatigue (property 41)'s MODIFIER /
///    100: the property's slot 6, +0x18) against property 8's current value (0x0071D0B3), Blood Magic (10700) in the modal
///    set excusing it (0x0071D0CF): [`REASON_NO_MANA`] where the stats' bool +0x6C is set, else [`REASON_NO_STAMINA`]
///    (`0x5BDCC - flag`; the flag read by 0x0071A060, written by 0x0071A070 from the class's row of `cla_data`'s
///    `BUsesMana`, column hash 0x34E302CF, the class being property 27's BASE);
/// 6. the use conditions, every bit asked ([`crate::combat::use_conditions`], `ForScript_CanUseConditionedAbility`
///    0x0071C310 with 0x7FFFFFFF, 0x0071D108), which write their reason through the same pointer, a failed weapon test's
///    even when the conditions pass (melee's at 0x0071C41D, shield's at 0x0071C43C);
/// 7. the cooldown under `tag` above 0 (`ForScript_GetRemainingCooldown` 0x0071CE60, 0x0071D126), writing nothing, so the
///    conditions' stray reason is the refusal's;
/// 8. conjuring this ability already (0x0071D15D, 0x0071D162): [`REASON_CASTING`]; `conjuring` is the ability the caster's
///    use is conjuring (the host's), none for a command's own check (its builder runs once the use before it is over).
///
/// Ok is the reason the pass leaves written (the conditions' stray one, or none).
pub fn can_use_ability(
    f: &mut Functions<'_>,
    caster: u32,
    ability: i32,
    tag: &str,
    conjuring: Option<i32>,
) -> Result<Option<i32>, Refusal> {
    let no = |status: i32, reason: Option<i32>, why: String| Refusal { status, reason, why };
    if ability == 0 {
        return Err(no(FAILED, None, "no ability".into()));
    }
    if f.world.get(caster).is_none() {
        return Err(no(FAILED, None, "the caster is gone".into()));
    }
    let data = f.data;
    let ability_type = data
        .and_then(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", ability, ""))
        .unwrap_or(0);
    if ability_type == ITEM_TYPE {
        if !crate::party::item_abilities::has_ability_source(f.world, caster, ability, tag, None) {
            return Err(no(
                FAILED,
                Some(REASON_NO_ITEM),
                "the caster has no source of that item ability (and tag)".into(),
            ));
        }
        if crate::interface::quickbar::has_party_data(f.world, caster) && !can_use_item(f, caster, ability, tag) {
            return Err(no(FAILED, Some(0), "the caster may not use the ability's item".into()));
        }
    }
    let world = &*f.world;
    let Some(o) = world.get(caster) else {
        return Err(no(FAILED, None, "the caster is gone".into()));
    };
    if o.creature.modal.contains(&ability) {
        return Ok(None);
    }
    let mask = disabled_mask(ability_type) | crate::effects::FLAG_DISABLE_INPUT;
    if crate::effects::effects_flags(world, data, caster) & mask != 0 {
        return Err(no(
            DISABLED,
            Some(REASON_DISABLED),
            "an effect on the caster disables abilities of this type".into(),
        ));
    }
    // Its mana or stamina as the engine answers it (properties.rs), with the rows read so far.
    let rows = world.property_rows.clone().unwrap_or_default();
    let property = |p: i32, kind: i32| crate::world::properties::get(&rows, o, p, kind);
    let mana = property(crate::combat::MANA_STAMINA, crate::combat::CURRENT);
    let cost = data
        .and_then(|d| d.m2da_float(TABLE_ABILITIES, "Cost", ability, ""))
        .unwrap_or(0.0);
    let cost = engine_cost(cost, property(FATIGUE, crate::world::properties::MODIFIER));
    if !o.creature.modal.contains(&BLOOD_MAGIC) && cost > mana {
        let uses_mana = uses_mana(data, property(CURRENT_CLASS, crate::combat::BASE) as i32);
        return Err(no(
            FAILED,
            Some(if uses_mana { REASON_NO_MANA } else { REASON_NO_STAMINA }),
            format!("costs {cost} and the caster has {mana}"),
        ));
    }
    let (passed, written) = crate::combat::use_conditions(world, data, &rows, caster, ability, -1);
    if !passed {
        return Err(no(
            FAILED,
            written,
            format!("the ability's conditions are not met (reason {written:?})"),
        ));
    }
    // The cooldown kept under the (ability, tag) asked, whatever the ability's type (`CooldownManager::Find` 0x0071CE78 matches
    // both, the tag without case): a cooldown under another tag is another entry (0x0071C250).
    let left = o
        .creature
        .cooldowns
        .get(&(ability, tag.to_ascii_lowercase()))
        .map_or(0.0, |&end| (end - world.now).max(0.0));
    if left > 0.0 {
        return Err(no(FAILED, written, format!("on cooldown, {left:.1} s left")));
    }
    if conjuring == Some(ability) {
        return Err(no(FAILED, Some(REASON_CASTING), "the ability is being cast".into()));
    }
    Ok(written)
}

/// Whether a creature of `class` has mana rather than stamina (`SetClass` 0x0071B070 stores the class as property 27's base and then
/// the name and this flag, 0x0071A070; here worked out from property 27 where it is asked): the stats' bool +0x6C (false when made, the stats'
/// constructor 0x0071E940), set by 0x0071A070 to `cla_data` (table 3) `BUsesMana` (hash 0x34E302CF) != 0 at the class's
/// row, each time the class (property 27) is set (0x0071B0D3, 0x0071E3FC). Wizard and its specialisations 1, the rest 0.
pub fn uses_mana(data: Option<&dyn crate::world::game::Data>, class: i32) -> bool {
    data.and_then(|d| d.m2da_int(3, "BUsesMana", class, "")).unwrap_or(0) != 0
}

/// One use of an item, ordered as the quickbar's click or the remote control does: the item's ability (`ability`, or
/// where `None` the item's own, `GetItemAbilityId`) on `target` (the caster itself where `None`), or at `point` with no
/// target (the ground the player aimed at, #340: `Orders::UseAbility` 0x007F6690 puts the point in the command's vector 0
/// and target -1 in its object 0), as a `CommandUseAbility` carrying the item (object 1 and its tag), put in place of
/// what the caster was doing. Err is the
/// reason in words when the use is refused at once (the item not the caster's, with no ability, no stack, a cooldown,
/// a disabling effect, a target the ability does not take); the scripts' own refusals (COMMAND_PENDING) come later, as
/// the command's status. Ok is the ability used.
pub fn use_item(
    f: &mut Functions<'_>,
    caster: u32,
    item: u32,
    target: Option<u32>,
    ability: Option<i32>,
    point: Option<[f32; 3]>,
) -> Result<i32, String> {
    let world = &*f.world;
    let tag = {
        let o = world
            .get(item)
            .filter(|o| o.item.is_some())
            .ok_or("that object is not an item")?;
        o.tag.clone()
    };
    let own = world.get(item).and_then(|o| o.item.as_ref()).map_or(-1, |i| i.ability);
    let ability = ability.unwrap_or(own);
    if ability <= 0 {
        return Err("the item has no ability".into());
    }
    let (row, _) = check_use_why(f, caster, ability, &tag, item).map_err(|(_, why)| why)?;
    let world = &mut *f.world;
    let target = match (target, point) {
        (Some(t), _) => t,
        (None, Some(_)) => OBJECT_INVALID,
        (None, None) => caster,
    };
    if !target_valid(world, caster, target, row.target_type) {
        return Err(format!(
            "the target is not valid for the ability (its TargetType is {})",
            row.target_type
        ));
    }
    world.clear_all_commands(caster);
    world.add_command(
        caster,
        crate::commands::CommandData {
            kind: USE_ABILITY,
            ints: vec![ability],
            floats: vec![-1.0],
            objects: vec![target, item],
            strings: vec![tag],
            location: point.map(|position| Location {
                area: world.get(caster).map_or(OBJECT_INVALID, |o| o.area),
                position,
                ..Location::default()
            }),
            ..crate::commands::CommandData::default()
        },
    );
    Ok(ability)
}

/// abi_base's `AbilityType` of an item ability (`ABILITY_TYPE_ITEM`).
pub const ITEM_TYPE: i32 = 4;

/// An ability's `TargetType` bits (ABI_base; the scripts' `TARGET_TYPE_*`): the engine's target test reads them.
pub const TARGET_SELF: i32 = 0x01;
pub const TARGET_FRIENDLY: i32 = 0x02;
pub const TARGET_HOSTILE: i32 = 0x04;
pub const TARGET_PLACEABLE: i32 = 0x08;
pub const TARGET_AREA_OF_EFFECT: i32 = 0x10;
pub const TARGET_GROUND: i32 = 0x20;
pub const TARGET_BODY: i32 = 0x40;
/// Set on an ability that may be used by one follower on another that is hostile to it (an enemy follower).
pub const TARGET_FOLLOWER_VS_FOLLOWER: i32 = 0x80;

/// Whether `target` is valid for an ability of `target_type` cast by `caster`: the engine's test after the cast's checks
/// (`0x00742E00`, read in the exe 2026-10-20; DAOLib dev/ABILITIES.md names it), which ends the command at once, no mana
/// spent, where it fails. The ground bit lets no target (-1) through. A creature: itself needs the self bit; a dead
/// one, the body bit; a living one that is not hostile to the caster (a neutral too), the friendly bit; one that is, the
/// hostile bit, except that a follower against a follower is allowed only by the 0x80 bit. A placeable needs the
/// placeable bit. The scripts' `Ability_IsAbilityTargetValid` checks only death and dying (it is not a hostility test).
pub fn target_valid(world: &World, caster: u32, target: u32, target_type: i32) -> bool {
    use crate::world::ObjectType;
    if target_type & TARGET_GROUND != 0 && target == OBJECT_INVALID {
        return true;
    }
    let Some(t) = world.get(target) else {
        return false;
    };
    match t.kind {
        ObjectType::Creature => {
            if target == caster {
                return target_type & TARGET_SELF != 0;
            }
            if world.creature_dead(target) {
                return target_type & TARGET_BODY != 0;
            }
            if !crate::combat::hostile_to(world, target, caster) {
                return target_type & TARGET_FRIENDLY != 0;
            }
            if crate::party::in_pool(world, caster) && crate::party::in_pool(world, target) {
                return target_type & TARGET_FOLLOWER_VS_FOLLOWER != 0;
            }
            target_type & TARGET_HOSTILE != 0
        }
        ObjectType::Placeable => target_type & TARGET_PLACEABLE != 0,
        ObjectType::AreaOfEffect => target_type & TARGET_AREA_OF_EFFECT != 0,
        _ => true,
    }
}

/// bitm_base's `Type` of a mage's staff.
const STAFF: i32 = 5;

/// The stance a use of `ability` asks of `caster`: `Some(true)` draws, `Some(false)` sheathes, `None` leaves the weapons
/// as they are (`0x00742F20`, the value `Commands::UseAbilityStart` 0x00743F50 gives its approach as int 2 and its
/// sub-action 50 as int 6). A staff in the main hand draws for a spell and asks nothing of any other ability, whatever
/// its row says; any other hand, or none, takes abi_base's `AutoDraw` (1 draws, 2 sheathes: `0x007A4F90`, where anything
/// but 2 draws).
pub fn ability_stance(world: &World, data: &dyn Data, caster: u32, ability: i32) -> Option<bool> {
    let int = |column: &str| data.m2da_int(TABLE_ABILITIES, column, ability, "").unwrap_or(0);
    let (main, _, _) = crate::items::hand_types(world, Some(data), caster);
    let mode = if main == STAFF {
        i32::from(int("AbilityType") == crate::combat::abilities::SPELL)
    } else {
        int("AutoDraw")
    };
    match mode {
        0 => None,
        2 => Some(false),
        _ => Some(true),
    }
}

/// The location an ability's events carry: the target's position, else the ground point, in the
/// caster's area.
fn location_of(world: &World, caster: u32, target: u32, point: [f32; 3]) -> Location {
    Location {
        area: world.get(caster).map_or(OBJECT_INVALID, |o| o.area),
        position: world.get(target).map_or(point, |o| o.position),
        facing: 0.0,
        orientation: None,
    }
}

/// Sub-action 50 for an ability (`0x007A83F0`): `EVENT_TYPE_COMMAND_PENDING` run at once on the
/// caster's own script, creator the caster; int 0 the command's type (25) and 1 the ability;
/// objects the caster, the target and the item (OBJECT_INVALID for any ability but an item's);
/// location 0 the target's position or the ground point. The answer `SetCommandResult` left is
/// read back: anything but `COMMAND_RESULT_SUCCESS` (1) fails the command, with −1 (the engine's
/// step returns −1 whatever the scripts' failure).
pub fn ability_pending(
    f: &mut Functions<'_>,
    caster: u32,
    ability: i32,
    target: u32,
    item: u32,
    point: [f32; 3],
) -> Result<(), i32> {
    let location = location_of(f.world, caster, target, point);
    // The owner's creature absent: -3 (`LEA EAX,[ESI-3]` at 0x007A8432, the same answer as the conjure's, [`NOT_A_CREATURE`]).
    let Some(o) = f.world.get_mut(caster) else {
        return Err(NOT_A_CREATURE);
    };
    o.command_result = 0;
    let mut e = EventData::new(COMMAND_PENDING);
    e.creator = caster;
    e.target = caster;
    e.ints = vec![USE_ABILITY, ability];
    e.objects = vec![caster, target, item];
    e.locations = vec![location];
    if let Err(error) = f.run_on_object(caster, e) {
        f.log
            .push(format!("COMMAND_PENDING (ability {ability}) of {caster}: {error}"));
    }
    // `SetAbilityGuiAttribute(ability, 0)` (0x007A858A, past the event and before the item's reservation): the quickbar's toggle of
    // the ability is reset whatever the answer.
    let has_party_data = crate::interface::quickbar::has_party_data(f.world, caster);
    let found = find_instance(f.world, f.data, caster, ability);
    if let Some(o) = f.world.get_mut(caster) {
        o.set_ability_gui_attribute(has_party_data, found, ability, 0); // 0x007A8585 (the call at 0x007A858A)
    }
    // An item ability holds its item's place for the caster (0x007A8715..0x007A8790) before the answer is looked at: a refusal
    // leaves it, as the use's end lets it go; an item that is not the caster's or a stack used in full fails the use.
    let answer = f.world.get(caster).map(|o| o.command_result);
    let item_ability = f
        .data
        .is_some_and(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", ability, "") == Some(ITEM_TYPE));
    if item_ability && !crate::items::can_use::reserve_for_use(f.world, caster, item) {
        return Err(FAILED);
    }
    match answer {
        Some(RESULT_SUCCESS) => Ok(()),
        _ => Err(FAILED),
    }
}

/// `CreatureAbilities::FindInstance(ability, no tag)` (0x0062AF90): none for an ability with no `AbilityType` (0x0062AF9C); else the
/// instance list of its type (`GetInstanceList`, 0x00629F90: types 2, 3 and 4 have their own, any other the default list), walked
/// by the ability alone (`AbilityInstance::FindInList`). Type 4, an item's ability, is the creature's item-ability instances (the
/// party's `item_abilities`); the others are the abilities the creature has. Whether one was found.
pub fn find_instance(world: &World, data: Option<&dyn Data>, who: u32, ability: i32) -> bool {
    find_instance_for(world, data, who, ability, "").is_some()
}

/// `CreatureAbilities::FindInstance(ability, tag)` (0x0062AF90) with an item's tag: as [`find_instance`], the list walked by
/// `AbilityInstance::FindInList` for the ability and the tag (equal without case; an empty tag takes the ability's first).
/// The creature's own abilities have instances with no tag, so a tag finds none of them. The instance found is given by its
/// `SourceItem` (+0xB8): an item instance's item, `OBJECT_INVALID` for one of the creature's own abilities.
fn find_instance_for(world: &World, data: Option<&dyn Data>, who: u32, ability: i32, tag: &str) -> Option<u32> {
    let kind = data
        .and_then(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", ability, ""))
        .unwrap_or(0);
    if kind == 0 {
        return None;
    }
    if kind == ITEM_TYPE {
        return crate::party::item_abilities::instance_of(world, who, ability, tag).map(|i| i.item);
    }
    (tag.is_empty() && world.get(who).is_some_and(|o| o.abilities.contains(&ability)))
        .then_some(crate::vm::value::OBJECT_INVALID)
}

/// `CCCreatureStats::GetAbilityGuiInfo` (0x00719A70): the instance `FindInstance` finds for the ability and tag (as
/// [`find_instance`], with the tag), by its `SourceItem`; none for stats without their `CreatureAbilities` (the party data,
/// +0x1B4 null, 0x00719A78).
pub fn get_ability_gui_info(world: &World, data: Option<&dyn Data>, who: u32, ability: i32, tag: &str) -> Option<u32> {
    if !crate::interface::quickbar::has_party_data(world, who) {
        return None;
    }
    find_instance_for(world, data, who, ability, tag)
}

/// `CSSubActionHandler::QueueAimFireIfSeen`'s test (0x007A4DD0): whether the caster sees what the use is aimed at, which decides that
/// the pending step queues the Aim (animation 0xF9), the aim's wait (sub-action 6) and Fire (0xF3) steps (the caller does that
/// only for an ability whose rules column 0xD97C90C5 has bit 0, abi_base `Flags` & 1, 0x007A8752). A target that exists:
/// `Combat::LineOfSight(caster, target, target id, 0)` (0x007A4DF3), [`attack_sight_ray`]; none: `Combat::LineOfSightToPoint(caster,
/// point, -1)` (0x007A4DE1), [`point_sight_ray`]. Seen where the host has no collision; not where the caster is in no area or gone.
pub fn queue_aim_fire_if_seen(f: &Functions<'_>, caster: u32, target: u32, point: [f32; 3]) -> bool {
    let ray = if f.world.get(target).is_some() {
        crate::combat::attack::attack_sight_ray(f, caster, target).map(|r| (r, target))
    } else {
        crate::combat::attack::point_sight_ray(f.world, caster, point).map(|r| (r, crate::combat::attack::NO_IGNORE))
    };
    let Some((ray, ignore)) = ray else { return false };
    f.data
        .and_then(|d| d.attack_line_of_sight(ray.from, ray.to, ignore, ray.end, ray.mask))
        .unwrap_or(true)
}

/// Sub-action 8, the use (`0x007A7440`): −1 with no caster or no row (0x007A74B6); −8 where the use's disabled flags (its
/// int 2, `4 << AbilityType`: [`disabled_mask`]) meet the caster's effects' (0x007A74DA), before the reach; −1 for a `Range` 0
/// ability at another creature out of striking reach (attack.rs's `in_striking_reach`, 0x007A7553); else
/// `EVENT_TYPE_ABILITY_CAST_START` run at once with the script `ability_core`,
/// creator and object 0 the caster, object 1 the item (none), object 2 the target, int 0 the
/// ability, location 0 the target's place or the point. `ability_core` takes the cost here.
pub fn cast_start(
    f: &mut Functions<'_>,
    caster: u32,
    ability: i32,
    target: u32,
    item: u32,
    point: [f32; 3],
) -> Result<(), i32> {
    // No creature (the object's slot 0x10 answers none): -3, `COMMAND_FAILED_INVALID_DATA` (0x007A747A). The exe asks no
    // health of it.
    if f.world
        .get(caster)
        .is_none_or(|o| o.kind != crate::world::ObjectType::Creature)
    {
        return Err(crate::commands::INVALID_DATA);
    }
    let row = f.data.and_then(|d| AbilityRow::read(d, ability)).ok_or(FAILED)?;
    if crate::effects::effects_flags(f.world, f.data, caster) & disabled_mask(row.ability_type) != 0 {
        return Err(DISABLED);
    }
    if row.range == 0
        && target != caster
        && f.world.get(target).is_some()
        && !crate::combat::attack::in_striking_reach(f, caster, target)
    {
        return Err(FAILED);
    }
    let mut e = EventData::new(ABILITY_CAST_START);
    e.creator = caster;
    e.target = caster;
    e.ints = vec![ability];
    // Object 1 is the item only for an item ability (`AbilityType` 4, 0x007A757B), else invalid.
    let item_object = if row.ability_type == ITEM_TYPE {
        item
    } else {
        OBJECT_INVALID
    };
    e.objects = vec![caster, item_object, target];
    e.locations = vec![location_of(f.world, caster, target, point)];
    if let Err(error) = f.handle_event(caster, e, ABILITY_CORE) {
        f.log
            .push(format!("ABILITY_CAST_START (ability {ability}) of {caster}: {error}"));
    }
    Ok(())
}

/// The projectile's launch (the creature's vtable entry 55, `0x006AFA40`, `CCCreature::RaiseProjectileLaunched`; not
/// 0x006AFA50: DAOLib dev/ABILITIES.md), for a launch with a cast record: the look-at's loaded byte cleared (0x006AFA6F),
/// then, the projectile there (0x006AFA8F) and its record's ability non-zero (0x006AFAAA), `EVENT_TYPE_ABILITY_PROJECTILE_
/// LAUNCHED` run at once on the caster with `ability_core`: creator the caster, object 0 the caster and no other (only
/// `SetObject(0)`, `SetInteger(0)` and `SetVector(0)` are called, 0x006AFB07: a script reading object 1 or 2 gets none),
/// int 0 the ability, location 0 the projectile's target point (the engine's vector 0 is the record's dwords
/// from +0x10, 0x006AFB07 `SetVector(0)`). `ability_core` sets a projectile ability's cooldown here. It ends by popping the loaded queue
/// (`CCObject::RaiseProjectileLaunched`, [`crate::end_shared::LoadedShots::launched`]), whose oldest id it answers. A weapon
/// shot's launch has a record with no ability (0), so it raises no event and is only that clear and pop, which the attack
/// does itself.
pub fn projectile_launched(
    f: &mut Functions<'_>,
    caster: u32,
    ability: i32,
    target: u32,
    point: [f32; 3],
) -> Option<u32> {
    if ability != 0 {
        let mut e = EventData::new(PROJECTILE_LAUNCHED);
        e.creator = caster;
        e.target = caster;
        e.ints = vec![ability];
        e.objects = vec![caster];
        e.locations = vec![location_of(f.world, caster, target, point)];
        if let Err(error) = f.handle_event(caster, e, ABILITY_CORE) {
            f.log
                .push(format!("PROJECTILE_LAUNCHED (ability {ability}) of {caster}: {error}"));
        }
    }
    f.world.get_mut(caster).and_then(|o| o.creature.loaded.launched())
}

/// The direct impact of a use with no cast animation (sub-action 8, `CSSubActionHandler::UseAbility` 0x007A7440 at
/// 0x007A76AB..0x007A77F1), and a projectile's arrival (`0x007E71C0`, [`cast_impact_with`]): `EVENT_TYPE_ABILITY_CAST_IMPACT`
/// to the caster with the script `ability_core`: creator and object 0 the caster, object 1 the item (none), object 2 the
/// target and 3 and up any more hit; its target field the target. Ints as `ability_core` reads them: 0 the ability (also
/// read as the legacy "resistance"), 1 the combat result (the cast record's +8, as `SetAbilityResult` set it), 2 and 3
/// written as 0 (the scripts read `nHit` 0 and the main hand); location 0 the impact's place (the projectile's position, or
/// the target's, or the point). A cast animation's impact is [`animation_impact`]; a projectile's arrival reads the record
/// the launch took ([`launch_record`], [`cast_impact_with`]).
///
/// Sub-action 8 sends it one of two ways. An item ability (`AbilityType` 4, 0x007A7790) used by an active member of the
/// party (`CCCreature::IsActivePartyMember` 0x006A2CE0, 0x007A779B) has it run at once, the caster's `EventHandler` called
/// with event 10 inside the sub-action (`CALL` at 0x007A77B6), so it comes before anything already queued; then, the item
/// still there (0x007A77E5), the caster's place on its stack is let go (0x007A77F1). Any other is queued with no delay
/// (`AIMaster::AddEventDeltaTime`, 0x007A781A) and its item let go at the use's end. A world driven with no script runner
/// (the core's tests) has the at-once impact delivered by the dispatcher, due now, as [`Functions::run_event_script`] does.
pub fn cast_impact(
    f: &mut Functions<'_>,
    caster: u32,
    ability: i32,
    target: u32,
    item: u32,
    point: [f32; 3],
    more: &[u32],
) {
    // Int 1 from the caster's cast record, as SetAbilityResult filled it (combat.rs's CastRecord; 0 for no creature).
    let result = f.world.get(caster).map_or(0, |o| o.creature.cast.resistance);
    let item_ability = f
        .data
        .and_then(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", ability, ""))
        .unwrap_or(0)
        == ITEM_TYPE;
    // Object 1 of the event is the item only for an item ability (0x007A757B's test, `AbilityType` 4), else invalid.
    let item_object = if item_ability { item } else { OBJECT_INVALID };
    let e = impact_event(f.world, caster, ability, target, item_object, point, more, result);
    if !(item_ability && crate::party::in_party(f.world, caster)) || f.scripts.is_none() {
        queue_impact(f.world, caster, e);
        if item_ability && crate::party::in_party(f.world, caster) {
            crate::items::can_use::release_for_use(f.world, caster, item);
        }
        return;
    }
    let name = crate::vm::events::event_script(f.world, f.data, caster, ABILITY_CAST_IMPACT, Some(ABILITY_CORE));
    if let Err(error) = f.deliver(caster, e, &name) {
        f.log
            .push(format!("ABILITY_CAST_IMPACT (ability {ability}) of {caster}: {error}"));
    }
    crate::items::can_use::release_for_use(f.world, caster, item);
}

/// [`cast_impact`] with the combat result given: a projectile's arrival (`0x007E71C0`), whose record is the copy the
/// launch took ([`launch_record`]), the caster's own reset since; always queued with no delay.
#[allow(clippy::too_many_arguments)]
pub fn cast_impact_with(
    world: &mut World,
    caster: u32,
    ability: i32,
    target: u32,
    item: u32,
    point: [f32; 3],
    more: &[u32],
    result: i32,
) {
    let e = impact_event(world, caster, ability, target, item, point, more, result);
    queue_impact(world, caster, e);
}

/// The CAST_IMPACT event [`cast_impact`] and [`cast_impact_with`] send.
#[allow(clippy::too_many_arguments)]
fn impact_event(
    world: &World,
    caster: u32,
    ability: i32,
    target: u32,
    item: u32,
    point: [f32; 3],
    more: &[u32],
    result: i32,
) -> EventData {
    let mut e = EventData::new(ABILITY_CAST_IMPACT);
    e.creator = caster;
    e.target = target;
    e.ints = vec![ability, result, 0, 0];
    e.objects = vec![caster, item, target];
    e.objects.extend_from_slice(more);
    e.locations = vec![Location {
        area: world.get(caster).map_or(OBJECT_INVALID, |o| o.area),
        position: point,
        facing: 0.0,
        orientation: None,
    }];
    e
}

/// The impact queued to the caster, due now, with `ability_core` for its script.
fn queue_impact(world: &mut World, caster: u32, event: EventData) {
    let at = world.now;
    world.queue_to(
        caster,
        Queued {
            at,
            event,
            script: Some(ABILITY_CORE.to_owned()),
        },
    );
}

/// An ability's projectile launched (`0x006B6F60` for a use-ability command, 0x006B729A..0x006B72B3): the caster's cast
/// record handed on to the projectile (0x0069EBF0) and the caster's reset (0x00695420; spells_combat.md, "Readers"). The
/// copy is what the arrival's impact reads ([`cast_impact_with`]).
pub fn launch_record(world: &mut World, caster: u32) -> CastRecord {
    let Some(o) = world.get_mut(caster) else {
        return CastRecord::RESET;
    };
    std::mem::replace(&mut o.creature.cast, CastRecord::RESET)
}

/// The animation event that is an ability's impact: 7, "Ability Cast Impact" (`CCCreature::OnAnimationEvent`
/// 0x006C0BF0, case 7 at 0x006C0C5F, calls 0x006AF430; DAOLib dev/ANIMATION.md, "Impact timing").
pub const ANIMATION_EVENT_ABILITY_IMPACT: u32 = 7;

/// The creature's cast record put back to its defaults (`CastRecord::Reset` 0x00695420), as `Commands::EndShared`
/// 0x00746900 does at 0x00746AB8-0x00746ABF for a creature; every end handler of the commands' table (0x00747480)
/// reaches it (spells_combat.md, "Reset at every command's end").
pub fn reset_cast_record(world: &mut World, creature: u32) {
    if let Some(o) = world.get_mut(creature) {
        o.creature.cast = CastRecord::RESET;
    }
}

/// An effect shown by ExecuteEffect's sub-action 51 (0x007AAC10, its call at 0x007AB171, when a new top effect with an
/// animation begins to show on a creature): `CCCreature::FillCastRecordFromEffect` 0x006A3B90 writes the record's
/// ability (+0) from the effect's ability (+0x44) and its target (+4) from the effect's object 1, the partner; an
/// effect with no ability writes nothing. The counter is left as it is.
pub fn effect_shown(world: &mut World, creature: u32, ability: i32, partner: u32) {
    if ability == 0 {
        return;
    }
    if let Some(o) = world.get_mut(creature) {
        let record = &mut o.creature.cast;
        record.ability = ability;
        record.target = partner;
    }
}

/// An animation's ability impact (event 7 of the clip the creature plays now) as `CCCreature::RaiseAbilityImpact`
/// 0x006AF430 raises it from the cast record (`0x006A0180`): nothing when the record has no ability, or when the
/// event's clip (0x00694C40, its name made an id) is not the creature's current animation (its controller's +0x13C),
/// which the host keeps to by raising only the events of the clip the pose shows. Else
/// `EVENT_TYPE_ABILITY_CAST_IMPACT` queued to the creature, no delay (`AIMaster::AddEventDeltaTime`), with the script
/// `ability_core`: creator and object 0 the creature, object 2 and the target field the record's target (+4); int 0 the
/// ability (+0), int 1 the result (+8), int 2 the counter (+0xC), which then grows by 1; int 3 only when the event's
/// string is not empty (the record's string, +0x20, given the event's at 0x006C0C6D; its length +0x34 tested at
/// 0x006AF539), 1 unless the string begins with "Left" (`wstring::find` 0x004C0FB0 of 0x00B0F840 tested against 0, so
/// "|PlayHit" and "|Left" both give 1, as the vanilla log of #262 has it: hits 3 and 4 of an Overwhelm, '|PlayHit',
/// carry int 3 = 1). Object 1, the item, is the record's +0x3C only for an item ability (abi_base `AbilityType` 4,
/// 0x00719990; ABILITIES.md): -1 after the reset, which 0x006A3B90 does not write; `SetAbilityResult` writes it from the
/// use's object 1. Location 0 is the record's vector (+0x10): the use's vector 0 by `SetAbilityResult`, 0 after the
/// reset. Whether it raised one.
pub fn animation_impact(world: &mut World, data: Option<&dyn Data>, creature: u32, event_text: &str) -> bool {
    let Some(o) = world.get_mut(creature) else {
        return false;
    };
    let record = &mut o.creature.cast;
    if record.ability == 0 {
        return false;
    }
    let hit = record.hits;
    record.hits += 1;
    let record = *record;
    let area = o.area;
    if data.and_then(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", record.ability, "")) == Some(ITEM_TYPE) {
        crate::items::can_use::release_for_use(world, creature, record.item);
    }
    let mut e = EventData::new(ABILITY_CAST_IMPACT);
    e.creator = creature;
    e.target = record.target;
    e.ints = vec![record.ability, record.resistance, hit];
    if !event_text.is_empty() {
        e.ints.push(i32::from(!event_text.starts_with("Left")));
    }
    let item = if data.and_then(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", record.ability, "")) == Some(ITEM_TYPE) {
        record.item
    } else {
        OBJECT_INVALID
    };
    e.objects = vec![creature, item, record.target];
    e.locations = vec![Location {
        area,
        position: record.point,
        facing: 0.0,
        orientation: None,
    }];
    let at = world.now;
    world.queue_to(
        creature,
        Queued {
            at,
            event: e,
            script: Some(ABILITY_CORE.to_owned()),
        },
    );
    true
}

#[cfg(test)]
mod tests {
    use crate::vm::commands::{
        GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_OBJECT, SET_ABILITY_RESULT, SET_COMMAND_RESULT, SET_LOCAL_INT,
        SET_LOCAL_OBJECT,
    };
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;
    use crate::commands::{COMMAND_COMPLETE, CommandData};
    use crate::vm::events::Scripts;
    use crate::vm::machine::{Op, Script};
    use crate::vm::value::Value;
    use crate::world::ObjectType;

    const ARCANE_BOLT: i32 = 200254;

    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// Arcane Bolt's rows as the install has them.
    struct Rows;

    impl Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ABILITIES, "AbilityType", ARCANE_BOLT) => Some(2),
                (TABLE_ABILITIES, "TargetType", ARCANE_BOLT) => Some(4),
                (TABLE_ABILITIES, "Range", ARCANE_BOLT) => Some(4),
                (TABLE_ABILITIES, "Speed", ARCANE_BOLT) => Some(1),
                (TABLE_ABILITIES, "ConjureAnim", ARCANE_BOLT) => Some(244),
                (TABLE_ABILITIES, "CastAnim", ARCANE_BOLT) => Some(246),
                (TABLE_ABILITIES, "Projectile", ARCANE_BOLT) => Some(137),
                (TABLE_ABILITIES, "Flags", ARCANE_BOLT) => Some(0),
                (TABLE_CONJURING_SPEEDS, "Speed", 1) => Some(0),
                (TABLE_CONJURING_SPEEDS, "Speed", 2) => Some(1),
                (TABLE_ANIMATIONS, "TransitionTo", 244) => Some(264),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (TABLE_ABILITIES, "Cost", ARCANE_BOLT) => Some(15.0),
                (TABLE_RANGES, "PrimaryRange", 4) => Some(35.0),
                (TABLE_PROJECTILES, "InitialSpeed", 137) => Some(5.0),
                (TABLE_PROJECTILES, "Acceleration", 137) => Some(10.0),
                (TABLE_PROJECTILES, "MinSpeed", 137) => Some(15.0),
                (TABLE_PROJECTILES, "TopSpeed", 137) => Some(40.0),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The current event's ints 0..4 and objects 0..4 stored on OBJECT_SELF as locals "i0".. and
    /// "o0".. (GetEventInteger 113 and GetEventObject 117 over GetCurrentEvent 108; SetLocalInt 64,
    /// SetLocalObject 73); then `tail`.
    fn recorder(name: &str, tail: Vec<Op>) -> Arc<Script> {
        let mut ops = Vec::new();
        for i in 0..4 {
            // SetLocalInt(OBJECT_SELF, "i<n>", GetEventInteger(GetCurrentEvent(), n)): pushed last
            // argument first.
            ops.push(Op::Const(Value::Int(i)));
            ops.push(Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            });
            ops.push(Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            });
            ops.push(Op::Const(Value::String(format!("i{i}").into())));
            ops.push(Op::SelfObject);
            ops.push(Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            });
            ops.push(Op::Const(Value::Int(i)));
            ops.push(Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            });
            ops.push(Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            });
            ops.push(Op::Const(Value::String(format!("o{i}").into())));
            ops.push(Op::SelfObject);
            ops.push(Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            });
        }
        ops.extend(tail);
        ops.push(Op::Retn);
        Arc::new(Script::assemble(name, ops))
    }

    /// SetCommandResult(OBJECT_SELF, result) (716).
    fn answer(result: i32) -> Vec<Op> {
        vec![
            Op::Const(Value::Int(result)),
            Op::SelfObject,
            Op::Action {
                command: SET_COMMAND_RESULT,
                args: 2,
            },
        ]
    }

    /// A caster with Arcane Bolt and 20 mana whose script answers COMMAND_PENDING with `result`,
    /// a target 10 m away, and ability_core recording what it is given.
    fn scene(result: i32) -> (World, Table, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let caster = world.add(ObjectType::Creature, "mage", "mage", area, [0.0; 3]);
        let target = world.add(ObjectType::Creature, "target", "target", area, [10.0, 0.0, 0.0]);
        let o = world.get_mut(caster).unwrap();
        o.script = "mage_core".into();
        o.abilities.add_ability(ARCANE_BOLT);
        // A maximum of 20 and its current filled, as the scripts' spawn leaves them.
        o.properties
            .insert((crate::combat::MANA_STAMINA, crate::combat::BASE), 20.0);
        o.properties
            .insert((crate::combat::MANA_STAMINA, crate::combat::CURRENT), 20.0);
        world.add_command(
            caster,
            CommandData {
                kind: USE_ABILITY,
                ints: vec![ARCANE_BOLT],
                floats: vec![-1.0],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        world.start_next(caster);
        let scripts = Table(HashMap::from([
            ("mage_core".to_owned(), recorder("mage_core", answer(result))),
            (ABILITY_CORE.to_owned(), recorder(ABILITY_CORE, Vec::new())),
        ]));
        (world, scripts, caster, target)
    }

    fn ints(world: &World, o: u32) -> Vec<i32> {
        (0..4)
            .map(|i| {
                world
                    .get(o)
                    .unwrap()
                    .locals
                    .ints
                    .get(&format!("i{i}"))
                    .copied()
                    .unwrap_or(-99)
            })
            .collect()
    }

    fn objects(world: &World, o: u32) -> Vec<u32> {
        (0..3)
            .map(|i| {
                world
                    .get(o)
                    .unwrap()
                    .locals
                    .objects
                    .get(&format!("o{i}"))
                    .copied()
                    .unwrap_or(0)
            })
            .collect()
    }

    /// effects.gda's rows of a paralysis (8) and a stun (1027): their `Flags` and `Animation`.
    struct EffectRows;

    impl Data for EffectRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
            match (table, column, row) {
                (136, "Flags", 8) => Some(1023),
                (136, "Flags", 1027) => Some(543),
                (136, "Animation", 1027) => Some(271),
                _ => Rows.m2da_int(table, column, row, file),
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
            Rows.m2da_float(table, column, row, file)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// `usable` over a world and its tables.
    fn usable_with(world: &mut World, data: &dyn Data, caster: u32, ability: i32) -> Result<(), i32> {
        let mut f = Functions::new(world);
        f.data = Some(data);
        usable(&mut f, caster, ability)
    }

    /// `check_use_why` over a world and its tables.
    pub(super) fn check_with(
        world: &mut World,
        data: &dyn Data,
        caster: u32,
        ability: i32,
    ) -> Result<(AbilityRow, u32), (i32, String)> {
        let mut f = Functions::new(world);
        f.data = Some(data);
        check_use_why(&mut f, caster, ability, "", OBJECT_INVALID)
    }

    /// An effect of a scripted type takes its row's flags and animation from effects.gda (`ReadEffectRow` 0x00A650C0; a native type
    /// none, the paralysis's handler setting its own), and a creature under one that disables its type's abilities may not use
    /// them (-8), until the effect is gone.
    #[test]
    fn a_paralysed_creature_uses_no_ability() {
        let (mut world, _scripts, caster, _) = scene(RESULT_SUCCESS);
        assert!(usable_with(&mut world, &EffectRows, caster, ARCANE_BOLT).is_ok());
        let mut f = Functions::new(&mut world);
        f.data = Some(&EffectRows);
        let stun = f.new_effect(1027, caster);
        let paralysis = f.new_effect(8, caster);
        assert_eq!((stun.flags, stun.animation), (543, 271));
        assert_eq!((paralysis.flags, paralysis.animation), (0, 0));
        assert_eq!(f.new_effect(0, caster).flags, 0);
        f.apply_effect_on_object(caster, paralysis);
        assert_eq!(f.world.get(caster).unwrap().effects[0].flags, 0xFF);
        // Spells (bit 16) are among both effects' flags.
        assert_eq!(
            usable_with(&mut world, &EffectRows, caster, ARCANE_BOLT).err(),
            Some(DISABLED)
        );
        world
            .get_mut(caster)
            .unwrap()
            .effects
            .iter_mut()
            .for_each(|e| e.invalid = true);
        assert!(usable_with(&mut world, &EffectRows, caster, ARCANE_BOLT).is_ok());
    }

    /// Arcane Bolt's rows, with Pinning Shot (803: a talent, Conditions 4, a ranged weapon) and a bow (bitm_base row 9,
    /// Type 6) and a longsword (row 2, Type 2).
    struct ReasonRows;

    const PINNING_SHOT: i32 = 803;

    impl Data for ReasonRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ABILITIES, "AbilityType", PINNING_SHOT) => Some(1),
                (TABLE_ABILITIES, "TargetType", PINNING_SHOT) => Some(4),
                (TABLE_ABILITIES, "Range", PINNING_SHOT) => Some(0),
                (TABLE_ABILITIES, "Conditions", PINNING_SHOT) => Some(4),
                (6, "Type", 9) => Some(6),
                (6, "Type", 2) => Some(2),
                (3, "BUsesMana", 2) => Some(1),
                (3, "BUsesMana", _) => Some(0),
                _ => EffectRows.m2da_int(table, column, row, file),
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
            Rows.m2da_float(table, column, row, file)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// CanUseAbility's reasons in the exe's order (DAOLib dev/ABILITIES.md, "Why an ability is greyed"): a disabling
    /// effect (223888) before the cost (376267 mana for a mage, 376268 stamina), the cost before the conditions (Pinning
    /// Shot without a bow: 222425), the conditions before the cooldown (no text), the cooldown before conjuring (395779);
    /// an active modal ability is usable whatever follows, and Blood Magic excuses the cost.
    #[test]
    fn cant_use_reasons_come_in_the_exes_order() {
        let (mut world, _, caster, _) = scene(RESULT_SUCCESS);
        let reason = |w: &mut World, ability: i32, conjuring: Option<i32>| {
            let mut f = Functions::new(w);
            f.data = Some(&ReasonRows);
            can_use_ability(&mut f, caster, ability, "", conjuring)
                .map(|_| ())
                .map_err(|r| r.reason)
        };
        let set = |w: &mut World, property: i32, kind: i32, v: f32| {
            w.get_mut(caster).unwrap().properties.insert((property, kind), v);
        };
        set(&mut world, 27, crate::combat::BASE, 2.0);
        set(&mut world, crate::combat::MANA_STAMINA, crate::combat::CURRENT, 10.0);
        let paralysis = {
            let mut f = Functions::new(&mut world);
            f.data = Some(&EffectRows);
            f.new_effect(8, caster)
        };
        Functions::new(&mut world).apply_effect_on_object(caster, paralysis);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Err(Some(REASON_DISABLED)));
        // An active modal ability is usable with no more said (so it can be turned off).
        world.get_mut(caster).unwrap().creature.modal.push(ARCANE_BOLT);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Ok(()));
        world.get_mut(caster).unwrap().creature.modal.clear();
        // EFFECT_FLAG_DISABLE_INPUT alone disables every type (CanUseAbility's 0x80).
        let mut input = world.get(caster).unwrap().effects[0].clone();
        input.flags = crate::effects::FLAG_DISABLE_INPUT;
        world.get_mut(caster).unwrap().effects = vec![input];
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Err(Some(REASON_DISABLED)));
        world.get_mut(caster).unwrap().effects.clear();
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Err(Some(REASON_NO_MANA)));
        set(&mut world, 27, crate::combat::BASE, 1.0);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Err(Some(REASON_NO_STAMINA)));
        // Blood Magic excuses the cost.
        world.get_mut(caster).unwrap().creature.modal.push(10_700);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Ok(()));
        world.get_mut(caster).unwrap().creature.modal.clear();
        // Fatigue raises it: 15 × 1.5 against 20.
        set(&mut world, crate::combat::MANA_STAMINA, crate::combat::CURRENT, 20.0);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Ok(()));
        // The fatigue's base does not count, only its modifier (slot 6).
        set(&mut world, 41, crate::combat::BASE, 50.0);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Ok(()));
        set(&mut world, 41, crate::world::properties::MODIFIER, 50.0);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Err(Some(REASON_NO_STAMINA)));
        set(&mut world, 41, crate::world::properties::MODIFIER, 0.0);
        set(&mut world, 41, crate::combat::BASE, 0.0);
        // Pinning Shot without a bow: its own row's condition, 222425; a sword in the main hand is no bow.
        world.get_mut(caster).unwrap().abilities.add_ability(PINNING_SHOT);
        assert_eq!(
            reason(&mut world, PINNING_SHOT, None),
            Err(Some(crate::combat::REASON_RANGED))
        );
        let weapon = |w: &mut World, base: i32| {
            let item = w.add(ObjectType::Item, "w", "w", OBJECT_INVALID, [0.0; 3]);
            w.get_mut(item).unwrap().item = Some(crate::items::ItemData::of(&crate::items::ItemTemplate {
                base_item: base,
                stack: 1,
                ..Default::default()
            }));
            w.get_mut(caster)
                .unwrap()
                .equipped
                .insert(crate::items::SLOT_MAIN, item);
        };
        weapon(&mut world, 2);
        assert_eq!(
            reason(&mut world, PINNING_SHOT, None),
            Err(Some(crate::combat::REASON_RANGED))
        );
        // The conditions come before the cooldown, which has no text.
        world.now = 1.0;
        world
            .get_mut(caster)
            .unwrap()
            .creature
            .cooldowns
            .insert((PINNING_SHOT, String::new()), 5.0);
        assert_eq!(
            reason(&mut world, PINNING_SHOT, None),
            Err(Some(crate::combat::REASON_RANGED))
        );
        weapon(&mut world, 9);
        assert_eq!(reason(&mut world, PINNING_SHOT, None), Err(None));
        // The cooldown before conjuring; conjuring this ability already, 395779; another, nothing.
        world.now = 6.0;
        assert_eq!(
            reason(&mut world, PINNING_SHOT, Some(PINNING_SHOT)),
            Err(Some(REASON_CASTING))
        );
        assert_eq!(reason(&mut world, PINNING_SHOT, Some(ARCANE_BOLT)), Ok(()));
        // The command's own check gives the same answer, without the conjure.
        assert!(check_with(&mut world, &ReasonRows, caster, PINNING_SHOT).is_ok());
    }

    #[test]
    fn rows_read() {
        let row = AbilityRow::read(&Rows, ARCANE_BOLT).unwrap();
        assert_eq!(
            (row.ability_type, row.range, row.projectile, row.cast_anim),
            (2, 4, 137, 246)
        );
        assert_eq!(row.reach(&Rows), Some(35.0));
        // `ClampReach60` (0x0069F330, jump at 0x0069F33F): a range of 60 and over, or NaN, is 60; none is raised from below.
        /// Fixture: a range past the cap.
        const FAR: f32 = 80.0;
        /// Fixture: a negative range.
        const BELOW: f32 = -3.0;
        /// Fixture: the Range row Arcane Bolt's `Range` names.
        const RANGE_ROW: i32 = 4;
        for (read, want) in [(FAR, MAX_RANGE), (f32::NAN, MAX_RANGE), (BELOW, BELOW)] {
            struct One(f32);
            impl Data for One {
                fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                    None
                }
                fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                    None
                }
                fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                    (table == TABLE_RANGES && column == "PrimaryRange" && row == RANGE_ROW).then_some(self.0)
                }
            }
            assert_eq!(row.reach(&One(read)), Some(want));
        }
        assert_eq!(row.conjure_loops(&Rows), 0);
        assert_eq!(row.conjure_loop_anim(&Rows), Some(264));
        assert!(AbilityRow::read(&Rows, 1).is_none());
        // Instant: no timed conjure; one loop: start and loop; a command's time T is added to the start clip's
        // length, in whole milliseconds, and the loops' result is dropped (0x00744679).
        assert_eq!(conjure_seconds(1.2, Some(0.8), 0, -1.0), 0.0);
        assert!((conjure_seconds(1.2, Some(0.8), 2, -1.0) - 2.8).abs() < 1e-6);
        assert!((conjure_seconds(1.2, Some(0.8), 2, 0.5) - 1.7).abs() < 1e-6);
        assert!((conjure_seconds(1.2, Some(0.8), 0, 0.5) - 1.7).abs() < 1e-6);
        assert_eq!(conjure_seconds(1.2, None, 0, 0.0), 0.0);
    }

    #[test]
    fn flight_speeds_up_to_its_top() {
        let flight = Flight::read(&Rows, 137).unwrap();
        // Frame by frame (60 Hz): the floor lifts 5 to 15 on the first frame, then 10 m/s² on top: 15t + 5t² = 10 is
        // 0.5616 s, to a frame's quantum.
        assert!((flight.seconds_to(10.0) - 0.56155).abs() < 0.02);
        // 2.5 m: 0.158 s, not the 0.37 s of a start at 5 m/s.
        assert!((flight.seconds_to(2.5) - 0.15831).abs() < 0.02);
        // Top speed (40) at 2.5 s after 68.75 m; 40 m more at 40 m/s.
        assert!((flight.seconds_to(108.75) - 3.5).abs() < 0.03);
        // The launch frame's speed is InitialSpeed; the first frame after it is the floor's 15 (+ 10 dt).
        assert_eq!(flight.speed_at(0.0), 5.0);
        assert!((flight.speed_at(1.0 / 60.0) - 15.0).abs() < 1e-3);
        assert!((flight.speed_at(1.0) - 25.0).abs() < 0.4);
        assert_eq!(flight.speed_at(10.0), 40.0);
        assert!(Flight::read(&Rows, 0).is_none());
    }

    #[test]
    fn can_use_checks_ability_cooldown_and_mana() {
        let (mut world, _, caster, _) = scene(RESULT_SUCCESS);
        assert!(usable_with(&mut world, &Rows, caster, ARCANE_BOLT).is_ok());
        // An ability with no row is of type 0 and costs nothing: CanUseAbility passes it; the command's builder does not.
        assert!(usable_with(&mut world, &Rows, caster, 1).is_ok());
        assert!(check_with(&mut world, &Rows, caster, 1).is_err());
        world
            .get_mut(caster)
            .unwrap()
            .creature
            .cooldowns
            .insert((ARCANE_BOLT, String::new()), 6.0);
        assert_eq!(usable_with(&mut world, &Rows, caster, ARCANE_BOLT), Err(FAILED));
        world.now = 7.0;
        assert!(usable_with(&mut world, &Rows, caster, ARCANE_BOLT).is_ok());
        world
            .get_mut(caster)
            .unwrap()
            .properties
            .insert((crate::combat::MANA_STAMINA, crate::combat::CURRENT), 10.0);
        assert_eq!(usable_with(&mut world, &Rows, caster, ARCANE_BOLT), Err(FAILED));
    }

    #[test]
    fn pending_runs_on_the_casters_script_and_reads_the_answer() {
        let (mut world, mut scripts, caster, target) = scene(RESULT_SUCCESS);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&Rows);
        assert_eq!(
            ability_pending(&mut f, caster, ARCANE_BOLT, target, OBJECT_INVALID, [0.0; 3]),
            Ok(())
        );
        assert_eq!(ints(&world, caster)[..2], [USE_ABILITY, ARCANE_BOLT]);
        assert_eq!(objects(&world, caster), [caster, target, OBJECT_INVALID]);
        // A refusal (COMMAND_RESULT_FAILED_NO_RESOURCES, -5 say) fails the command with -1.
        let (mut world, mut scripts, caster, target) = scene(-5);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        assert_eq!(
            ability_pending(&mut f, caster, ARCANE_BOLT, target, OBJECT_INVALID, [0.0; 3]),
            Err(FAILED)
        );
    }

    #[test]
    fn cast_start_and_launch_run_ability_core() {
        let (mut world, mut scripts, caster, target) = scene(RESULT_SUCCESS);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&Rows);
        assert_eq!(
            cast_start(&mut f, caster, ARCANE_BOLT, target, OBJECT_INVALID, [0.0; 3]),
            Ok(())
        );
        // ability_core, not mage_core, ran it, as the caster: object 2 the target.
        assert_eq!(ints(&world, caster)[0], ARCANE_BOLT);
        assert_eq!(objects(&world, caster), [caster, OBJECT_INVALID, target]);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&Rows);
        f.world.get_mut(caster).unwrap().locals.ints.clear();
        projectile_launched(&mut f, caster, ARCANE_BOLT, target, [0.0; 3]);
        assert_eq!(ints(&world, caster)[0], ARCANE_BOLT);
        // Object 0 the caster alone (0x006AFB07).
        // An object the event does not set reads as the array's default.
        assert_eq!(objects(&world, caster), [caster, u32::MAX, u32::MAX]);
    }

    /// An effect's clip with N impact events raises hits 1..N to ability_core, as the vanilla log of #262 has
    /// Overwhelm's (90129 on a shadow werewolf): ints [90129, INT_MIN, n] and a fourth, 1, only for an event with a
    /// string; the record reset by the command's end first, then filled from the effect (0x006A3B90), the counter from
    /// 1 (0x006AF430); a record with no ability raises nothing, and the next command's end starts the count again.
    #[test]
    fn an_effect_clip_raises_numbered_impacts() {
        const OVERWHELM: i32 = 90129;
        let (mut world, _, caster, victim) = scene(RESULT_SUCCESS);
        reset_cast_record(&mut world, caster);
        assert!(!animation_impact(&mut world, None, caster, ""));
        assert!(world.next_due_to().is_none());
        effect_shown(&mut world, caster, 0, victim);
        assert!(!animation_impact(&mut world, None, caster, ""));
        effect_shown(&mut world, caster, OVERWHELM, victim);
        // The enter clip's six events: 0.00, 0.60 with no string, 1.43 and 1.90 '|PlayHit', 2.53 and 3.13 none.
        for text in ["", "", "|PlayHit", "|PlayHit", "", ""] {
            assert!(animation_impact(&mut world, None, caster, text));
        }
        let mut seen = Vec::new();
        while let Some((to, q)) = world.next_due_to() {
            assert_eq!(to, caster);
            assert_eq!(q.script.as_deref(), Some(ABILITY_CORE));
            assert_eq!(q.event.kind, ABILITY_CAST_IMPACT);
            assert_eq!(q.event.target, victim);
            assert_eq!(q.event.objects, [caster, OBJECT_INVALID, victim]);
            seen.push(q.event.ints);
        }
        let m = i32::MIN;
        assert_eq!(
            seen,
            [
                vec![OVERWHELM, m, 1],
                vec![OVERWHELM, m, 2],
                vec![OVERWHELM, m, 3, 1],
                vec![OVERWHELM, m, 4, 1],
                vec![OVERWHELM, m, 5],
                vec![OVERWHELM, m, 6],
            ]
        );
        // "Left" at the string's start is the one string that gives int 3 = 0 (find == 0).
        assert!(animation_impact(&mut world, None, caster, "Left"));
        assert_eq!(world.next_due_to().unwrap().1.event.ints, [OVERWHELM, m, 7, 0]);
        reset_cast_record(&mut world, caster);
        assert!(!animation_impact(&mut world, None, caster, ""));
        effect_shown(&mut world, caster, OVERWHELM, victim);
        assert!(animation_impact(&mut world, None, caster, ""));
        assert_eq!(world.next_due_to().unwrap().1.event.ints, [OVERWHELM, m, 1]);
    }

    /// The record as SetAbilityResult (715) fills it from the use under way: SetAbilityResult(caster, 3, 0).
    fn set_result(world: &mut World, caster: u32) {
        let script = Arc::new(Script::assemble(
            "cast",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(3)),
                Op::Const(Value::Object(caster)),
                Op::Action {
                    command: SET_ABILITY_RESULT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = crate::vm::machine::Machine::default();
        machine.caller = caster;
        machine.run(&script, &mut Functions::new(world)).unwrap();
    }

    /// A cast clip's impact (0x006AF430) is the record's whole, as SetAbilityResult filled it from the use: its target,
    /// its vector 0 as location 0, nHit from 1; object 1 the use's item only for an item ability (Arcane Bolt is not).
    #[test]
    fn a_cast_clips_impact_is_the_records_from_set_ability_result() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let item = world.add(ObjectType::Item, "i", "i", OBJECT_INVALID, [0.0; 3]);
        {
            let c = world.get_mut(caster).unwrap().current.as_mut().unwrap();
            c.objects.push(item);
            c.location = Some(Location {
                area: OBJECT_INVALID,
                position: [1.0, 2.0, 3.0],
                facing: 0.0,
                orientation: None,
            });
        }
        set_result(&mut world, caster);
        let record = world.get(caster).unwrap().creature.cast;
        assert_eq!((record.item, record.point), (item, [1.0, 2.0, 3.0]));
        assert!(animation_impact(&mut world, Some(&Rows), caster, ""));
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(q.event.ints, [ARCANE_BOLT, 3, 1]);
        assert_eq!(q.event.objects, [caster, OBJECT_INVALID, target]);
        assert_eq!(q.event.locations[0].position, [1.0, 2.0, 3.0]);
    }

    /// The launch (0x006B6F60) hands the caster's record to the projectile and resets the caster's: the arrival's impact
    /// carries the result the launch took.
    #[test]
    fn a_launch_takes_the_record_and_resets_the_casters() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        set_result(&mut world, caster);
        let taken = launch_record(&mut world, caster);
        assert_eq!(
            (taken.ability, taken.target, taken.resistance),
            (ARCANE_BOLT, target, 3)
        );
        assert_eq!(world.get(caster).unwrap().creature.cast, CastRecord::RESET);
        cast_impact_with(
            &mut world,
            caster,
            ARCANE_BOLT,
            target,
            OBJECT_INVALID,
            [0.0; 3],
            &[],
            taken.resistance,
        );
        assert_eq!(world.next_due_to().unwrap().1.event.ints, [ARCANE_BOLT, 3, 0, 0]);
    }

    #[test]
    fn impact_queued_to_the_caster_on_ability_core() {
        let (mut world, mut scripts, caster, target) = scene(RESULT_SUCCESS);
        world.now = 2.0;
        cast_impact(
            &mut Functions::new(&mut world),
            caster,
            ARCANE_BOLT,
            target,
            OBJECT_INVALID,
            [10.0, 0.0, 0.0],
            &[],
        );
        let (to, q) = world.next_due_to().unwrap();
        assert_eq!(to, caster);
        assert_eq!(q.script.as_deref(), Some(ABILITY_CORE));
        assert_eq!(q.event.kind, ABILITY_CAST_IMPACT);
        assert_eq!(q.event.target, target);
        // Int 1 is the cast record's result, 0x80000000 in the record as constructed (0x00696690) until SetAbilityResult.
        assert_eq!(q.event.ints, [ARCANE_BOLT, i32::MIN, 0, 0]);
        assert_eq!(q.event.objects, [caster, OBJECT_INVALID, target]);
        assert_eq!(q.event.locations[0].position, [10.0, 0.0, 0.0]);
        // Delivered by the dispatcher to ability_core as the caster.
        cast_impact(
            &mut Functions::new(&mut world),
            caster,
            ARCANE_BOLT,
            target,
            OBJECT_INVALID,
            [10.0, 0.0, 0.0],
            &[],
        );
        let done = crate::vm::events::dispatch(&mut world, &mut scripts, Some(&Rows));
        assert_eq!(done.ran.len(), 1);
        assert_eq!(done.ran[0].0, ABILITY_CORE);
        assert_eq!(done.ran[0].1, caster);
        assert_eq!(ints(&world, caster), [ARCANE_BOLT, i32::MIN, 0, 0]);
    }

    #[test]
    fn complete_carries_the_ability() {
        let (mut world, _, caster, _) = scene(RESULT_SUCCESS);
        world.complete(caster, 1);
        // Its sub-actions done, it ends at the next step (StepCommands' head, 0x0073D320).
        assert!(world.next_due_to().is_none());
        world.advance_step();
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(q.event.kind, COMMAND_COMPLETE);
        assert_eq!(q.event.ints, [USE_ABILITY, 1, ARCANE_BOLT]);
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;
    use crate::world::ObjectType;

    fn creature(world: &mut World, group: i32, tag: &str) -> u32 {
        let o = world.add(ObjectType::Creature, tag, tag, world.module(), [0.0; 3]);
        world.get_mut(o).unwrap().state.insert("group", group);
        world.set_dead_for_test(o, false);
        o
    }

    #[test]
    fn a_neutral_target_is_not_a_hostile_abilitys() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let foe = creature(&mut world, 1, "foe");
        let neutral = creature(&mut world, 3, "neutral");
        // Group 0 (the party's) is hostile to 1 and not to 3 (2 and 3 are the game's neutral groups).
        assert!(target_valid(&world, hero, foe, TARGET_HOSTILE));
        assert!(!target_valid(&world, hero, foe, TARGET_FRIENDLY));
        assert!(
            !target_valid(&world, hero, neutral, TARGET_HOSTILE),
            "a neutral is no hostile one"
        );
        assert!(target_valid(&world, hero, neutral, TARGET_HOSTILE | TARGET_FRIENDLY));
    }

    #[test]
    fn self_ground_body_and_placeable_targets() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let plc = world.add(ObjectType::Placeable, "p", "p", world.module(), [0.0; 3]);
        assert!(target_valid(&world, hero, hero, TARGET_SELF));
        assert!(!target_valid(&world, hero, hero, TARGET_FRIENDLY | TARGET_HOSTILE));
        assert!(target_valid(
            &world,
            hero,
            OBJECT_INVALID,
            TARGET_GROUND | TARGET_HOSTILE
        ));
        assert!(!target_valid(&world, hero, OBJECT_INVALID, TARGET_HOSTILE));
        let corpse = creature(&mut world, 1, "corpse");
        world.set_dead_for_test(corpse, true);
        assert!(
            !target_valid(&world, hero, corpse, TARGET_HOSTILE),
            "a body needs the body bit"
        );
        assert!(target_valid(&world, hero, corpse, TARGET_BODY));
        assert!(target_valid(&world, hero, plc, TARGET_PLACEABLE));
        assert!(!target_valid(&world, hero, plc, TARGET_HOSTILE));
        let aoe = world.add(ObjectType::AreaOfEffect, "a", "a", world.module(), [0.0; 3]);
        assert!(target_valid(&world, hero, aoe, TARGET_AREA_OF_EFFECT));
        assert!(!target_valid(&world, hero, aoe, TARGET_HOSTILE));
    }

    /// Fireball's row (a spell, AutoDraw 2), Critical Strike's (a talent, AutoDraw 1) and a talent asking nothing; base item
    /// 16 is a staff (bitm_base `Type` 5), 2 a sword.
    struct StanceRows;

    impl Data for StanceRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ABILITIES, "AbilityType", 10_003) => Some(crate::combat::abilities::SPELL),
                (TABLE_ABILITIES, "AutoDraw", 10_003) => Some(2),
                (TABLE_ABILITIES, "AbilityType", 3) => Some(crate::combat::abilities::TALENT),
                (TABLE_ABILITIES, "AutoDraw", 3) => Some(1),
                (TABLE_ABILITIES, "AbilityType", 5) => Some(crate::combat::abilities::TALENT),
                (TABLE_ABILITIES, "AutoDraw", 5) => Some(0),
                (6, "Type", 16) => Some(5),
                (6, "Type", 2) => Some(2),
                _ => None,
            }
        }

        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }

        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn a_staff_draws_for_a_spell_alone_and_any_other_hand_goes_by_the_row() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let stance = |w: &World, ability| ability_stance(w, &StanceRows, hero, ability);
        // Empty hands, and a sword: the row's AutoDraw.
        assert_eq!(stance(&world, 10_003), Some(false));
        assert_eq!(stance(&world, 3), Some(true));
        assert_eq!(stance(&world, 5), None);
        let hold = |w: &mut World, base| {
            let item = w.add(ObjectType::Item, "w", "w", OBJECT_INVALID, [0.0; 3]);
            w.get_mut(item).unwrap().item = Some(crate::items::ItemData::of(&crate::items::ItemTemplate {
                base_item: base,
                stack: 1,
                ..Default::default()
            }));
            w.get_mut(hero).unwrap().equipped.insert(crate::items::SLOT_MAIN, item);
        };
        hold(&mut world, 2);
        assert_eq!(stance(&world, 10_003), Some(false));
        assert_eq!(stance(&world, 3), Some(true));
        // A staff: Fireball draws, though its row sheathes; a talent asks nothing, though its row draws.
        hold(&mut world, 16);
        assert_eq!(stance(&world, 10_003), Some(true));
        assert_eq!(stance(&world, 3), None);
    }
}

#[cfg(test)]
mod item_tests {
    use crate::vm::commands::{GET_CURRENT_EVENT, GET_EVENT_OBJECT, SET_LOCAL_OBJECT};
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::tests::check_with;
    use super::*;
    use crate::items::ItemData;
    use crate::vm::events::Scripts;
    use crate::vm::machine::{Op, Script};
    use crate::vm::value::Value;
    use crate::world::ObjectType;

    /// A health poultice's ability: any item ability's row will do.
    const POULTICE: i32 = 300_001;

    /// An item ability's row: type 4, targets itself or a friend, no range, and a cost that would stop a creature with
    /// no mana were it charged (an item's is the item).
    struct ItemRows;

    impl Data for ItemRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ABILITIES, "AbilityType", POULTICE) => Some(ITEM_TYPE),
                (TABLE_ABILITIES, "TargetType", POULTICE) => Some(TARGET_SELF | TARGET_FRIENDLY),
                (TABLE_ABILITIES, "Range", POULTICE) => Some(0),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            // Every item ability's `Cost` is 0 in abi_base; CanUseAbility asks the cost of every type (0x0071CE90).
            matches!((table, column, row), (TABLE_ABILITIES, "Cost", POULTICE)).then_some(0.0)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// A creature with `stack` poultices in its pack (an item tagged "gen_im_cns_pot_hlt_01"), and the item.
    fn scene(stack: i32) -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let hero = world.add(ObjectType::Creature, "hero", "hero", area, [0.0; 3]);
        let item = world.add(
            ObjectType::Item,
            "gen_im_cns_pot_hlt_01",
            "poultice",
            OBJECT_INVALID,
            [0.0; 3],
        );
        world.get_mut(item).unwrap().item = Some(ItemData {
            base_item: 1,
            variation: 0,
            material: 0,
            material_progress: 0,
            stack,
            owner: hero,
            droppable: true,
            stealable: false,
            indestructible: false,
            irremovable: false,
            plot: false,
            unique: false,
            damaged: false,
            made: false,
            no_template: false,
            heraldry: 0,
            newly_acquired: false,
            value: 0,
            base_cost: 0,
            sub_group: 0,
            trade: 0,
            ability: POULTICE,
            applied: Vec::new(),
            props: Default::default(),
            runes: Vec::new(),
            reservations: Vec::new(),
            property_vfx: Default::default(),
        });
        world.get_mut(hero).unwrap().inventory.push(item);
        // Outside the party it has no party data, so its item ability is its own list's (`HasAbilitySource` 0x0071C0A0).
        world.get_mut(hero).unwrap().abilities.add_ability(POULTICE);
        (world, hero, item)
    }

    /// `use_item` over a world and the item rows.
    fn use_with(
        world: &mut World,
        caster: u32,
        item: u32,
        ability: Option<i32>,
        point: Option<[f32; 3]>,
    ) -> Result<i32, String> {
        let mut f = Functions::new(world);
        f.data = Some(&ItemRows);
        use_item(&mut f, caster, item, None, ability, point)
    }

    #[test]
    fn an_item_ability_is_used_from_the_item_found_by_tag_or_given() {
        let (mut world, hero, item) = scene(3);
        assert_eq!(item_for_use(&world, hero, POULTICE, "", OBJECT_INVALID), Some(item));
        assert_eq!(
            item_for_use(&world, hero, POULTICE, "GEN_IM_CNS_POT_HLT_01", OBJECT_INVALID),
            Some(item)
        );
        // Failing a tag, the first item of the ability (`FindAbilityItem` 0x006A6400 with its flag clear).
        assert_eq!(
            item_for_use(&world, hero, POULTICE, "other", OBJECT_INVALID),
            Some(item)
        );
        assert_eq!(item_for_use(&world, hero, POULTICE + 1, "", OBJECT_INVALID), None);
        assert_eq!(item_for_use(&world, hero, POULTICE, "", item), Some(item));
        // The exe fetches a given item by its id alone (GetItemById, 0x0074413A): whoever holds it. A search by ability
        // looks in the caster's own items only.
        let other = world.add(ObjectType::Creature, "other", "other", world.module(), [0.0; 3]);
        assert_eq!(item_for_use(&world, other, POULTICE, "", item), Some(item));
        assert_eq!(item_for_use(&world, other, POULTICE, "", hero), None, "not an item");
        assert_eq!(item_for_use(&world, other, POULTICE, "", OBJECT_INVALID), None);
    }

    /// The builder finds the item (0x00744085, 0x007440BB) and asks CanUseAbility with its tag; no item, no use.
    #[test]
    fn the_builder_finds_the_item_before_can_use_ability() {
        let (mut world, hero, item) = scene(3);
        let (row, found) = check_with(&mut world, &ItemRows, hero, POULTICE).unwrap();
        assert_eq!((row.ability_type, found), (ITEM_TYPE, item));
        world.get_mut(hero).unwrap().inventory.retain(|i| *i != item);
        let why = check_with(&mut world, &ItemRows, hero, POULTICE).unwrap_err();
        assert!(why.1.contains("no item"), "{}", why.1);
    }

    #[test]
    fn an_item_abilitys_cooldown_is_the_items_tag() {
        let (mut world, hero, _) = scene(2);
        world.now = 10.0;
        let o = world.get_mut(hero).unwrap();
        // Cooling under another tag: this poultice is free. Under its own: not.
        o.creature.cooldowns.insert((POULTICE, "other_potion".into()), 40.0);
        assert!(check_with(&mut world, &ItemRows, hero, POULTICE).is_ok());
        let o = world.get_mut(hero).unwrap();
        o.creature
            .cooldowns
            .insert((POULTICE, "gen_im_cns_pot_hlt_01".into()), 40.0);
        let why = check_with(&mut world, &ItemRows, hero, POULTICE).unwrap_err();
        assert!(why.1.contains("cooldown"), "{}", why.1);
        world.now = 41.0;
        assert!(check_with(&mut world, &ItemRows, hero, POULTICE).is_ok());
    }

    /// ability_core as a recorder of the event objects (the layout it reads: 1 the item at the start and the impact, the
    /// target 2; at the pending and the launch 1 the target and 2 the item).
    #[test]
    fn the_events_carry_the_item() {
        let (mut world, hero, item) = scene(2);
        let mut ops = Vec::new();
        for i in 0..3 {
            ops.push(Op::Const(Value::Int(i)));
            ops.push(Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            });
            ops.push(Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            });
            ops.push(Op::Const(Value::String(format!("o{i}").into())));
            ops.push(Op::SelfObject);
            ops.push(Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            });
        }
        ops.push(Op::Retn);
        let mut scripts = Table(HashMap::from([(
            ABILITY_CORE.to_owned(),
            Arc::new(Script::assemble(ABILITY_CORE, ops)),
        )]));
        let objects = |world: &World| -> Vec<u32> {
            (0..3)
                .map(|i| {
                    world
                        .get(hero)
                        .unwrap()
                        .locals
                        .objects
                        .get(&format!("o{i}"))
                        .copied()
                        .unwrap_or(0)
                })
                .collect()
        };
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&ItemRows);
        assert_eq!(cast_start(&mut f, hero, POULTICE, hero, item, [0.0; 3]), Ok(()));
        assert_eq!(objects(&world), [hero, item, hero]);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&ItemRows);
        projectile_launched(&mut f, hero, POULTICE, hero, [0.0; 3]);
        assert_eq!(objects(&world), [hero, u32::MAX, u32::MAX]);
        world.now = 1.0;
        let mut f = Functions::new(&mut world);
        f.data = Some(&ItemRows);
        cast_impact(&mut f, hero, POULTICE, hero, item, [0.0; 3], &[]);
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(q.event.objects, [hero, item, hero]);
    }

    #[test]
    fn use_item_orders_the_use_or_says_why_not() {
        let (mut world, hero, item) = scene(2);
        // The ability is the item's, the target the user.
        assert_eq!(use_with(&mut world, hero, item, None, None), Ok(POULTICE));
        let cmd = world.get(hero).unwrap().commands.front().cloned().expect("a command");
        assert_eq!(cmd.kind, USE_ABILITY);
        assert_eq!(cmd.ints, [POULTICE]);
        assert_eq!(cmd.objects, [hero, item]);
        assert_eq!(cmd.strings, ["gen_im_cns_pot_hlt_01"]);
        // Not an item; a creature that has no source of the ability; an item with no ability.
        let why = use_with(&mut world, hero, hero, None, None).unwrap_err();
        assert!(why.contains("not an item"), "{why}");
        let other = world.add(ObjectType::Creature, "other", "other", world.module(), [0.0; 3]);
        let why = use_with(&mut world, other, item, None, None).unwrap_err();
        assert!(why.contains("no source"), "{why}");
        world.get_mut(item).unwrap().item.as_mut().unwrap().ability = -1;
        let why = use_with(&mut world, hero, item, None, None).unwrap_err();
        assert!(why.contains("no ability"), "{why}");
        // An ability given is checked as any.
        assert!(use_with(&mut world, hero, item, Some(POULTICE), None).is_ok());
        // At a point with no target: target -1, which an ability without the ground bit does not take.
        let why = use_with(&mut world, hero, item, Some(POULTICE), Some([1.0, 2.0, 0.0])).unwrap_err();
        assert!(why.contains("not valid"), "{why}");
    }

    /// `GetAbilityGuiInfo` (0x00719A70), which `Refresh` (0x007FB9CB) gives each entry as its AbilityInstance: none for a
    /// creature without party data (+0x1B4 null, 0x00719A78); else `FindInstance` (0x0062AF90) for the ability and the
    /// item's tag, an item ability's instance being the one of that tag, given by its SourceItem.
    #[test]
    fn an_entrys_ability_instance_is_the_creatures_for_the_items_ability_and_tag() {
        let (mut world, hero, item) = scene(1);
        let data: Option<&dyn Data> = Some(&ItemRows);
        world.party_state.item_abilities.insert(
            hero,
            vec![crate::party::item_abilities::ItemInstance {
                ability: POULTICE,
                tag: "gen_im_cns_pot_hlt_01".into(),
                item,
            }],
        );
        assert_eq!(
            get_ability_gui_info(&world, data, hero, POULTICE, "gen_im_cns_pot_hlt_01"),
            None,
            "no party data"
        );
        world.interface.quickbars.entry(hero).or_default();
        assert_eq!(
            get_ability_gui_info(&world, data, hero, POULTICE, "gen_im_cns_pot_hlt_01"),
            Some(item)
        );
        assert_eq!(
            get_ability_gui_info(&world, data, hero, POULTICE, "GEN_IM_CNS_POT_HLT_01"),
            Some(item),
            "tags compare without case"
        );
        assert_eq!(
            get_ability_gui_info(&world, data, hero, POULTICE, "other"),
            None,
            "another tag's instance"
        );
        assert_eq!(get_ability_gui_info(&world, data, hero, 5, ""), None, "no AbilityType");
    }
}

#[cfg(test)]
mod engine_cost_tests {
    use super::engine_cost;

    /// CanUseAbility's cost (0x0071CE90): unrounded, `cost * (fatigue * 0.01 + 1.0)`.
    #[test]
    fn the_engines_cost_is_not_rounded() {
        assert_eq!(engine_cost(15.0, 25.0), 18.75);
        assert_eq!(engine_cost(15.0, 0.0), 15.0);
    }
}
