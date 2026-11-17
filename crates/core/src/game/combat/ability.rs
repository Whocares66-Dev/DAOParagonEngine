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

use crate::game::combat::CastRecord;
use crate::game::combat::attack::{COMMAND_PENDING, FAILED};
use crate::game::commands::{Location, USE_ABILITY};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Queued};
use crate::scripting::value::OBJECT_INVALID;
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

use crate::TABLE_ABILITIES;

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
    /// Flag 7 of the approach to within its reach (sub-action 15; the builder 0x00743F50 at 0x00744387..0x00744406): the
    /// row's own `Projectile` is not 0, over the 0 stored at 0x0074437F which `CRules::GetInt` leaves where the row has no
    /// such cell, so the approach asks a line of sight. It is the row's as
    /// read, whatever projectile the use then flies (`projectile` is the weapon's for an archer's shot).
    pub approach_sight: bool,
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
            approach_sight: int("Projectile").unwrap_or(0) != 0,
        })
    }

    /// Flag 13 of the approach to within its reach of an object (sub-action 15; the builder 0x00743F50 at
    /// 0x00744433..0x00744440): `TargetType`'s body bit (`SHR EAX, 6; AND EAX, 1`), which lets the approach go on to a dead
    /// target (`ApproachTargetValid` 0x007A59C0, its last argument). The approach of a `Range` 0 ability (sub-action 4) is
    /// given no such flag.
    pub fn approach_allows_dead(&self) -> bool {
        self.range != 0 && self.target_type & TARGET_BODY != 0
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
        (start * crate::ai::ai_slice::MS_PER_SECOND) as i32,
        (seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32,
    );
    let loop_ms = looped.map_or(0, |l| (l * crate::ai::ai_slice::MS_PER_SECOND) as i32);
    if start_ms > ms && loop_ms == 0 && ms > 0 {
        start_ms as f32 / ms as f32
    } else {
        1.0
    }
}

/// The milliseconds of the conjure's visual effect (0x00744709..0x0074473E): the conjure's ms over its speed, truncated (the
/// control word's rounding set to 0xC00, chop, around the `FISTP`).
pub fn conjure_effect_ms(seconds: f32, speed: f32) -> i32 {
    let ms = (seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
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
    let flags = crate::game::effects::effects_flags(world, data, caster);
    UseMoves {
        approach: flags & crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED == 0,
        turn: flags & crate::game::combat::attack::turn_toward::FLAG_TURN_DISABLED == 0,
    }
}

/// The sub-action `Commands::UseAbilityStart` (0x00743F50) queues to bring the caster to a target it is not: an ability of
/// `Range` 0 (the test at 0x0074427B) goes to melee reach of an object (4, 0x007442E1 not taken); one of another range to
/// within its reach of an object (15, 0x00744431 not taken); either at the ground (`ground`: the target -1) to a point (14).
pub fn approach_kind(range: i32, ground: bool) -> u32 {
    if ground {
        crate::game::commands::SUBACTION_APPROACH_POINT
    } else if range == 0 {
        crate::game::commands::SUBACTION_APPROACH_MELEE
    } else {
        crate::game::commands::SUBACTION_APPROACH_OBJECT
    }
}

/// The sub-action that turns the caster to its target: toward the ground point (40) or an object (39), by the target -1
/// (0x0074449C).
pub fn turn_kind(ground: bool) -> u32 {
    if ground {
        crate::game::commands::SUBACTION_TURN_POINT
    } else {
        crate::game::commands::SUBACTION_TURN_OBJECT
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
    crate::game::effects::effects_flags(world, data, caster) & disabled_mask(ability_type) != 0
}

/// The conjure's first run (`CSSubActionHandler::Conjure` 0x007A66A0, its flag 0 not yet set: 0x007A66F5): Err(−3) where the
/// object is not a creature (its slot 0x10 answers none, 0x007A66B4, before anything); Err(−8) where
/// [`conjure_disabled`] (0x007A66DA, before anything else); with no `ConjureAnim` (the use's int 5, 0x007A6709) done with
/// nothing started, Ok(false); else the use's held visual effect started where it has one (its int 3, 0x007A671B:
/// [`crate::game::effects::start_held_visual_effect`]) and Ok(true): the caster's walk is to be dropped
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
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Creature)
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
        crate::game::effects::start_held_visual_effect(world, caster, effect);
    }
    Ok(true)
}

/// The frame the flight PREDICTIONS ([`Flight::seconds_to`]) step at, 60 Hz. The engine steps by its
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
/// [`crate::game::combat::projectile::Flying`] flies both.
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
    /// hit ([`crate::game::combat::projectile::stuck_depth`]). 0 until the host has the model.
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

    /// One frame's speed from the running one: `|v| + Acceleration × dt`, then the floor, then the top (0x007E9170). The
    /// sum is worked by the float unit wide and rounded to a float once (`FMUL` 0x007E923B, `FADD` 0x007E924A, `FSTP`
    /// 0x007E924E); the floor is taken where the sum is not above it or not a number (`TEST AH,0x5 / JNP` 0x007E9265,
    /// 0x007E92C1), the top where it is not under the floored speed or that is not a number (`TEST AH,0x41 / JNZ`
    /// 0x007E92AC): `max` then `min`, as Rust's own leave a NaN.
    pub fn step(&self, speed: f32, dt: f32) -> f32 {
        let raw = (f64::from(speed.abs()) + f64::from(self.acceleration) * f64::from(dt)) as f32;
        raw.max(self.min).min(self.top)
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
/// - the caster there, alive (`ForScript_IsDead` 0x00695300, 0x00743FBC) and a creature (its slot 0x10 answering one,
///   0x00743FCD: a placeable told to use an ability queues nothing);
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
    if f.world
        .get(caster)
        .is_some_and(|o| o.kind != crate::world::state::object::ObjectType::Creature)
    {
        return Err((FAILED, "the caster is not a creature".into()));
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
/// cast". The use conditions' are [`crate::game::combat::REASON_RANGED`] and the others by it.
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

/// The cost `CanUseAbility` (0x0071CE90) compares with the current mana or stamina: `cost * (fatigue * 0.01 + 1.0)`, with no
/// rounding to a whole number and no difficulty term; the scripts' own `Ability_GetAbilityCost` rounds and divides by the
/// difficulty's use modifier, and is the scripts'. The multiplier is worked in doubles (0.00999999977648 at 0x00AE7FF0, 1.0
/// at 0x00ADE218) and stored as a float (`FSTP float` at 0x0071D061), then multiplied by the float cost and stored as a
/// float again (0x0071D069, 0x0071D06D): two floats' product is exact in the FPU, so one f32 multiply rounds it the same.
fn engine_cost(cost: f32, fatigue: f32) -> f32 {
    let multiplier = (f64::from(fatigue) * f64::from(0.01_f32) + 1.0) as f32;
    multiplier * cost
}

/// `CreatureAbilities::CanUseItem` (0x0062AA80): the instance of the ability and `tag` in the creature's list (`FindInList`
/// 0x0062A300, 0x0062AAB1), its `SourceItem` an item that exists (`GetItemById` 0x005D5870, 0x0062AACC), and the
/// creature's use test of that item (`ForScript_CanUseItem` 0x006AE8B0, returned at 0x0062AAD1). False where any is
/// missing.
fn can_use_item(f: &mut Functions<'_>, creature: u32, ability: i32, tag: &str) -> bool {
    let Some(item) = crate::game::party::item_abilities::instance_of(f.world, creature, ability, tag).map(|i| i.item)
    else {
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
///    [`crate::game::party::item_abilities::has_ability_source`], called at 0x0071CF19, tested at 0x0071CF20; else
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
/// 6. the use conditions, every bit asked ([`crate::game::combat::use_conditions`], `ForScript_CanUseConditionedAbility`
///    0x0071C310 with 0x7FFFFFFF, 0x0071D108), which write their reason through the same pointer, a failed weapon test's
///    even when the conditions pass (melee's at 0x0071C41D, shield's at 0x0071C43C);
/// 7. the cooldown above 0 (`ForScript_GetRemainingCooldown` 0x0071CE60, 0x0071D126), under `tag` for an item ability and
///    under the empty tag for any other (the tag is copied into the function's string only in the type-4 branch,
///    0x0071CF08), writing nothing, so the conditions' stray reason is the refusal's;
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
        if !crate::game::party::item_abilities::has_ability_source(f.world, caster, ability, tag, None) {
            return Err(no(
                FAILED,
                Some(REASON_NO_ITEM),
                "the caster has no source of that item ability (and tag)".into(),
            ));
        }
        if crate::gui::quickbar::has_party_data(f.world, caster) && !can_use_item(f, caster, ability, tag) {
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
    let mask = disabled_mask(ability_type) | crate::game::effects::FLAG_DISABLE_INPUT;
    if crate::game::effects::effects_flags(world, data, caster) & mask != 0 {
        return Err(no(
            DISABLED,
            Some(REASON_DISABLED),
            "an effect on the caster disables abilities of this type".into(),
        ));
    }
    // Its mana or stamina as the engine answers it (properties.rs), with the rows read so far.
    let rows = world.property_rows.clone().unwrap_or_default();
    let property = |p: i32, kind: i32| crate::world::properties::get(&rows, o, p, kind);
    let mana = property(crate::game::combat::MANA_STAMINA, crate::game::combat::CURRENT);
    let cost = data
        .and_then(|d| d.m2da_float(TABLE_ABILITIES, "Cost", ability, ""))
        .unwrap_or(0.0);
    let cost = engine_cost(cost, property(FATIGUE, crate::world::properties::MODIFIER));
    if !o.creature.modal.contains(&BLOOD_MAGIC) && cost > mana {
        let uses_mana = uses_mana(data, property(CURRENT_CLASS, crate::game::combat::BASE) as i32);
        return Err(no(
            FAILED,
            Some(if uses_mana { REASON_NO_MANA } else { REASON_NO_STAMINA }),
            format!("costs {cost} and the caster has {mana}"),
        ));
    }
    let (passed, written) = crate::game::combat::use_conditions(world, data, &rows, caster, ability, -1);
    if !passed {
        return Err(no(
            FAILED,
            written,
            format!("the ability's conditions are not met (reason {written:?})"),
        ));
    }
    // The cooldown kept under (ability, tag) (`CooldownManager::Find` 0x0071C250 matches both, the tag without case): a
    // cooldown under another tag is another entry. The tag looked under is the function's own string, which takes the
    // asked tag only for an item ability (`operator=` at 0x0071CF08, inside the type-4 branch); any other type looks
    // under the empty tag whatever was asked (the string pushed at 0x0071D112).
    let cooldown_tag = if ability_type == ITEM_TYPE { tag } else { "" };
    let left = crate::game::combat::for_script_get_remaining_cooldown(&o.creature, ability, cooldown_tag, world.now);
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
    point: Option<Vec3>,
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
        crate::game::commands::CommandData {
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
            ..crate::game::commands::CommandData::default()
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
/// (`Commands::IsValidAbilityTarget` 0x00742E00; DAOLib dev/ABILITIES.md names it), which ends the command at once, no
/// mana spent, where it fails. The ground bit lets no target (-1) through; an id `GetObjectById` does not find (none, the
/// module, an area, the party) is invalid. A creature (type byte 6): itself needs the self bit; one whose health (slot
/// 0x120, an int) is exactly 0, the body bit (0x00742E68: below 0 goes on as living); a living one that is not hostile
/// to the caster (`IsObjectHostile(target, caster)`, a neutral too), the friendly bit; one that is, the hostile bit,
/// except that where both are in the active party (`CCParty::IsInParty` 0x00631830, not the pool) only the 0x80 bit
/// allows it. A placeable (10) needs the placeable bit, an area of effect (12) its bit; any other object is valid. The
/// scripts' `Ability_IsAbilityTargetValid` checks only death and dying (it is not a hostility test).
pub fn target_valid(world: &World, caster: u32, target: u32, target_type: i32) -> bool {
    use crate::world::state::object::ObjectType;
    if target_type & TARGET_GROUND != 0 && target == OBJECT_INVALID {
        return true;
    }
    let Some(t) = world.object(target) else {
        return false;
    };
    match t.kind {
        ObjectType::Creature => {
            if target == caster {
                return target_type & TARGET_SELF != 0;
            }
            if world.health_of(target) == 0 {
                return target_type & TARGET_BODY != 0;
            }
            if !crate::game::combat::hostile_to(world, target, caster) {
                return target_type & TARGET_FRIENDLY != 0;
            }
            if crate::game::party::membership::in_party(world, caster)
                && crate::game::party::membership::in_party(world, target)
            {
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
    let (main, _, _) = crate::game::items::hand_types(world, Some(data), caster);
    let mode = if main == STAFF {
        i32::from(int("AbilityType") == crate::game::combat::abilities::SPELL)
    } else {
        int("AutoDraw")
    };
    match mode {
        0 => None,
        2 => Some(false),
        _ => Some(true),
    }
}

/// Sub-action 50 for an ability (`0x007A83F0`): `EVENT_TYPE_COMMAND_PENDING` run at once on the
/// caster's own script, creator the caster; int 0 the command's type (25) and 1 the ability;
/// objects the caster, the target and the item (OBJECT_INVALID for any ability but an item's);
/// location 0 the step's vector 0 (`GetVector(0)` at 0x007A846E, `SetVector(0)` at 0x007A8523), `at`: the place
/// `UseAbilityStart` (0x00743F50) wrote there, the target's position when the command began, else the ground point. The
/// target's place now is not asked. The answer `SetCommandResult` left is read back: anything but
/// `COMMAND_RESULT_SUCCESS` (1) fails the command, with −1 (the engine's step returns −1 whatever the scripts' failure).
///
/// Left: the stats' null test (0x007A857F: `check_use_why` lets only a creature begin a use, and every creature has its
/// stats), the two null allocations (0x007A868C, 0x007A86DA: nothing is allocated here) and
/// `FormPackage::AcquireForAbility` (0x00706E70 at 0x007A8779: it loads a form package's archive, which the app's loader
/// does). The queueing of sub-actions 7 and 8, the progress record's clearing and the aim are the caller's
/// (`Casting::approach`).
pub fn ability_pending(
    f: &mut Functions<'_>,
    caster: u32,
    ability: i32,
    target: u32,
    item: u32,
    at: Vec3,
) -> Result<(), i32> {
    let location = Location {
        area: f.world.get(caster).map_or(OBJECT_INVALID, |o| o.area),
        position: at,
        facing: 0.0,
        orientation: None,
    };
    // The owner's creature absent: -3 (`LEA EAX,[ESI-3]` at 0x007A8432, the same answer as the conjure's, [`NOT_A_CREATURE`]).
    if f.world.get(caster).is_none() {
        return Err(NOT_A_CREATURE);
    }
    // The command's result (+0x3D4) is read after the event (0x007A8568) and written nowhere before it: an answer left from
    // an earlier command stands where the script gives none.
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
    let has_party_data = crate::gui::quickbar::has_party_data(f.world, caster);
    let found = find_instance(f.world, f.data, caster, ability);
    if let Some(o) = f.world.get_mut(caster) {
        o.set_ability_gui_attribute(has_party_data, found, ability, 0); // 0x007A8585 (the call at 0x007A858A)
    }
    // An item ability holds its item's place for the caster (0x007A859A..0x007A8640) before the answer is looked at: a refusal
    // leaves it, as the use's end lets it go; an item that is not the caster's or a stack used in full fails the use.
    let answer = f.world.get(caster).map(|o| o.command_result);
    let item_ability = f
        .data
        .is_some_and(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", ability, "") == Some(ITEM_TYPE));
    if item_ability && !crate::game::items::can_use::reserve_for_use(f.world, caster, item) {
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
pub(crate) fn find_instance_for(
    world: &World,
    data: Option<&dyn Data>,
    who: u32,
    ability: i32,
    tag: &str,
) -> Option<u32> {
    let kind = data
        .and_then(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", ability, ""))
        .unwrap_or(0);
    if kind == 0 {
        return None;
    }
    if kind == ITEM_TYPE {
        return crate::game::party::item_abilities::instance_of(world, who, ability, tag).map(|i| i.item);
    }
    (tag.is_empty() && world.get(who).is_some_and(|o| o.abilities.contains(&ability)))
        .then_some(crate::scripting::value::OBJECT_INVALID)
}

/// `CCCreatureStats::GetAbilityGuiInfo` (0x00719A70): the instance `FindInstance` finds for the ability and tag (as
/// [`find_instance`], with the tag), by its `SourceItem`; none for stats without their `CreatureAbilities` (the party data,
/// +0x1B4 null, 0x00719A78).
pub fn get_ability_gui_info(world: &World, data: Option<&dyn Data>, who: u32, ability: i32, tag: &str) -> Option<u32> {
    if !crate::gui::quickbar::has_party_data(world, who) {
        return None;
    }
    find_instance_for(world, data, who, ability, tag)
}

/// `CSSubActionHandler::QueueAimFireIfSeen`'s test (0x007A4DD0): whether the caster sees what the use is aimed at, which decides that
/// the pending step queues the Aim (animation 0xF9), the aim's wait (sub-action 6) and Fire (0xF3) steps (the caller does that
/// only for an ability whose rules column 0xD97C90C5 has bit 0, abi_base `Flags` & 1, 0x007A8752). A target that exists:
/// `Combat::LineOfSight(caster, target, target id, 0)` (0x007A4DF3), [`attack_sight_ray`]; none: `Combat::LineOfSightToPoint(caster,
/// point, -1)` (0x007A4DE1), [`point_sight_ray`]. Seen where the host has no collision; not where the caster is in no area or gone.
pub fn queue_aim_fire_if_seen(f: &Functions<'_>, caster: u32, target: u32, point: Vec3) -> bool {
    let ray = if f.world.get(target).is_some() {
        crate::game::combat::attack::line_of_sight::attack_sight_ray(f, caster, target).map(|r| (r, target))
    } else {
        crate::game::combat::attack::line_of_sight::point_sight_ray(f.world, caster, point)
            .map(|r| (r, crate::game::combat::attack::line_of_sight::NO_IGNORE))
    };
    let Some((ray, ignore)) = ray else { return false };
    f.data
        .and_then(|d| d.attack_line_of_sight(ray.from, ray.to, ignore, ray.end, ray.mask))
        .unwrap_or(true)
}

/// Sub-action 8, the use (`0x007A7440`): −1 with no caster or no row (0x007A74B6); −8 where the use's disabled flags (its
/// int 2, `4 << AbilityType`: [`disabled_mask`]) meet the caster's effects' (0x007A74DA), before the reach; −1 for a `Range` 0
/// ability at another creature out of striking reach (attack.rs's `in_striking_reach`, 0x007A7553); else
/// `EVENT_TYPE_ABILITY_CAST_START` run at once with the script `ability_core` (`DeliverEventScript` 0x007A7606),
/// creator and object 0 the caster, object 1 the item (none), object 2 the target, int 0 the
/// ability, and no location: the event is built with `SetObject` and `SetInteger` only (0x007A75A9-0x007A75DF), and its
/// constructor (0x0069BAC0) gives it no vector. `ability_core` takes the cost here.
pub fn cast_start(f: &mut Functions<'_>, caster: u32, ability: i32, target: u32, item: u32) -> Result<(), i32> {
    // No creature (the object's slot 0x10 answers none): -3, `COMMAND_FAILED_INVALID_DATA` (0x007A747A). The exe asks no
    // health of it.
    if f.world
        .get(caster)
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Creature)
    {
        return Err(crate::game::commands::INVALID_DATA);
    }
    let row = f.data.and_then(|d| AbilityRow::read(d, ability)).ok_or(FAILED)?;
    if crate::game::effects::effects_flags(f.world, f.data, caster) & disabled_mask(row.ability_type) != 0 {
        return Err(DISABLED);
    }
    if row.range == 0
        && target != caster
        && f.world.get(target).is_some()
        && !crate::game::combat::attack::reach::in_striking_reach(f, caster, target)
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
    if let Err(error) = f.handle_event(caster, e, ABILITY_CORE) {
        f.log
            .push(format!("ABILITY_CAST_START (ability {ability}) of {caster}: {error}"));
    }
    Ok(())
}

/// The projectile's launch (the creature's vtable entry 55, `0x006AFA40`, `CCCreature::RaiseProjectileLaunched`; not
/// 0x006AFA50: DAOLib dev/ABILITIES.md), for a launch with a cast record: the look-at's loaded byte cleared (0x006AFA6F),
/// then, the projectile there (`record`, the cast record the load handed it, [`launch_record`]; 0x006AFA8F) and that
/// record's ability non-zero (0x006AFAAA), `EVENT_TYPE_ABILITY_PROJECTILE_LAUNCHED` run at once on the caster with
/// `ability_core`: creator the caster, its target the caster (`DeliverEventScript` 0x006985F0 fills a target left -1),
/// object 0 the caster and no other (only `SetObject(0)`, `SetInteger(0)` and `SetVector(0)` are called, 0x006AFB07: a
/// script reading object 1 or 2 gets none), int 0 the record's ability (0x006AFB16), location 0 the record's vector
/// (+0x10, 0x006AFB25 `SetVector(0)`) in the caster's area. `ability_core` sets a projectile ability's cooldown here. It
/// ends by popping the loaded queue (`CCObject::RaiseProjectileLaunched` 0x006985A0 at 0x006AFB69,
/// [`crate::game::end_shared::LoadedShots::launched`]), whose oldest id it answers. A weapon shot's launch has a record with no
/// ability (0), so it raises no event and is only that clear and pop, which the attack does itself.
pub fn projectile_launched(f: &mut Functions<'_>, caster: u32, record: Option<&CastRecord>) -> Option<u32> {
    if let Some(record) = record.filter(|r| r.ability != 0) {
        let ability = record.ability;
        let mut e = EventData::new(PROJECTILE_LAUNCHED);
        e.creator = caster;
        e.target = caster;
        e.ints = vec![ability];
        e.objects = vec![caster];
        e.locations = vec![Location {
            area: f.world.get(caster).map_or(OBJECT_INVALID, |o| o.area),
            position: record.point,
            facing: 0.0,
            orientation: None,
        }];
        if let Err(error) = f.handle_event(caster, e, ABILITY_CORE) {
            f.log
                .push(format!("PROJECTILE_LAUNCHED (ability {ability}) of {caster}: {error}"));
        }
    }
    f.world.get_mut(caster).and_then(|o| o.creature.loaded.launched())
}

/// The direct impact of a use with no cast animation (sub-action 8, `CSSubActionHandler::UseAbility` 0x007A7440 at
/// 0x007A76AB..0x007A77F1): `EVENT_TYPE_ABILITY_CAST_IMPACT` (0x1F, 0x007A76E5) to the caster with the script
/// `ability_core`, built from the caster's cast record (`CCCreature::GetCastRecord` 0x006A0180, read at 0x007A761E) as
/// `SetAbilityResult` filled it during CAST_START: creator and object 0 the caster (0x007A76F3, 0x007A7700), object 1 the
/// record's item (+0x3C) for an item ability and -1 for any other (`SetItemObjectForAbility` 0x006A0DA0 with the record's
/// ability, 0x007A7712), object 2 the record's target (+4, 0x007A771F); int 0 the record's ability (+0, 0x007A772C) and
/// int 1 its result (+8, 0x007A7739), no more; location 0 the record's vector (+0x10, `SetVector(0)` 0x007A7746) in the
/// caster's area. The event's target field is left at the constructor's -1 (0x0069BAC0), which the dispatcher makes the
/// caster. A cast animation's impact is [`animation_impact`]; a projectile's arrival is [`queue_ability_cast_impact`],
/// from the record the launch took ([`launch_record`]).
///
/// Sub-action 8 sends it one of two ways. An item ability (the record's ability of `AbilityType` 4, 0x007A7790) used by an
/// active member of the party (`CCCreature::IsActivePartyMember` 0x006A2CE0, 0x007A779B) has it run at once, the caster's
/// `EventHandler` called with event 10 inside the sub-action (`CALL` at 0x007A77B6), so it comes before anything already
/// queued; then, the record's item still there (`GetItemById` 0x007A77DC, 0x007A77E5), the caster's place on its stack is
/// let go (0x007A77F1). Any other is queued with no delay (`AIMaster::AddEventDeltaTime`, 0x007A781A) and its item let go at
/// the use's end. A world driven with no script runner (the core's tests) has the at-once impact delivered by the
/// dispatcher, due now, as [`Functions::run_event_script`] does.
pub fn cast_impact(f: &mut Functions<'_>, caster: u32) {
    let record = f.world.get(caster).map_or(CastRecord::RESET, |o| o.creature.cast);
    let item_ability = f
        .data
        .and_then(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", record.ability, ""))
        .unwrap_or(0)
        == ITEM_TYPE;
    let mut e = EventData::new(ABILITY_CAST_IMPACT);
    e.creator = caster;
    let item_object = if item_ability { record.item } else { OBJECT_INVALID };
    e.objects = vec![caster, item_object, record.target];
    e.ints = vec![record.ability, record.resistance];
    e.locations = vec![Location {
        area: f.world.get(caster).map_or(OBJECT_INVALID, |o| o.area),
        position: record.point,
        facing: 0.0,
        orientation: None,
    }];
    let active_member = crate::game::party::membership::is_active_party_member(f.world, caster);
    if !(item_ability && active_member) || f.scripts.is_none() {
        queue_impact(f.world, caster, e);
        if item_ability && active_member {
            crate::game::items::can_use::release_for_use(f.world, caster, record.item);
        }
        return;
    }
    let name = crate::scripting::events::event_script(f.world, f.data, caster, ABILITY_CAST_IMPACT, Some(ABILITY_CORE));
    if let Err(error) = f.deliver(caster, e, &name) {
        f.log.push(format!(
            "ABILITY_CAST_IMPACT (ability {}) of {caster}: {error}",
            record.ability
        ));
    }
    crate::game::items::can_use::release_for_use(f.world, caster, record.item);
}

/// `CProjectile::QueueAbilityCastImpact` (0x007E71C0): an ability projectile's impact, which `CProjectile::RaiseImpact`
/// 0x007E89F0 raises for a projectile whose +0x4B8 is set (an ability's), to `receiver`, the object at +0x4C4. An ability's
/// projectile leaves +0x4C4 at -1 (the launch 0x006B6F60 writes +0x4BC and +0x4B8, not it), so `RaiseImpact` makes it the
/// caster (+0x4BC, 0x007E89FD). `record` is the cast record the launch handed the projectile ([`launch_record`]; the
/// holder at +0x488, 0x007E68B0), the caster's own reset since. `EVENT_TYPE_ABILITY_CAST_IMPACT` (0x007E7221), queued to
/// the receiver with no delay with the script `ability_core` (0x007E7313, `AIMaster::AddEventDeltaTime` 0x007E7370):
/// - object 0 the receiver (+0x4C4, 0x007E7230); object 1 -1 (0x007E7240), then, where the receiver is a creature (its
///   slot +0x10, 0x007E7253), the record's item (+0x3C) for an item ability and -1 for any other
///   (`Abilities::SetItemObjectForAbility` 0x006A0DA0: abi_base `AbilityType` 4);
/// - int 0 the record's ability (+0), int 1 its result (+8), and no more (0x007E726A-0x007E727E);
/// - location 0 the projectile's own position (+0x120, 0x007E7283), location 1 its model's Y axis, the flight's direction
///   (`GetModelRotation` 0x007E6D80, `Quaternion::GetYAxis` 0x004CBD30);
/// - with no hit list (`hits` none, as `Arrive` 0x007E90B0 raises it) object 2 the record's target (+4, 0x007E72BC); with
///   one (a sweep's, 0x007E8C10) objects 2 and up its ids in order, and none at all for an empty list (0x007E72CB-0x007E7311).
///
/// The exe's creator (+0x24, 0x007E722D) is the projectile's own id; Paragon's ability projectile (the app's) is no world
/// object, so the caster stands in for it. The event's target is left unset (the constructor's -1, 0x0069BAC0), which the
/// dispatcher makes the receiver.
pub fn queue_ability_cast_impact(
    world: &mut World,
    data: Option<&dyn Data>,
    caster: u32,
    receiver: u32,
    record: &CastRecord,
    flying: &crate::game::combat::projectile::Flying,
    hits: Option<&[u32]>,
) {
    let mut e = EventData::new(ABILITY_CAST_IMPACT);
    e.creator = caster;
    let receiver_is_creature = world
        .get(receiver)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    let item_ability =
        data.and_then(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", record.ability, "")) == Some(ITEM_TYPE);
    let item = if receiver_is_creature && item_ability {
        record.item
    } else {
        OBJECT_INVALID
    };
    e.objects = vec![receiver, item];
    match hits {
        None => e.objects.push(record.target),
        Some(ids) => e.objects.extend_from_slice(ids),
    }
    e.ints = vec![record.ability, record.resistance];
    let area = world.get(caster).map_or(OBJECT_INVALID, |o| o.area);
    e.locations = vec![
        Location {
            area,
            position: flying.at,
            facing: 0.0,
            orientation: None,
        },
        Location {
            area,
            orientation: Some(flying.heading()),
            ..Default::default()
        },
    ];
    queue_impact(world, receiver, e);
}

/// The impact queued to `caster` (a projectile's, to its receiver), due now, with `ability_core` for its script:
/// `AIMaster::AddEventDeltaTime(0, 0, ...)` in `CProjectile::QueueAbilityCastImpact` (0x007E71C0, the call at 0x007E7370), a
/// queued event.
fn queue_impact(world: &mut World, caster: u32, event: EventData) {
    let at = world.now;
    world.queue_delayed_to(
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
/// copy is what the arrival's impact reads ([`queue_ability_cast_impact`]).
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
        crate::game::items::can_use::release_for_use(world, creature, record.item);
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
    // AddEventDeltaTime(0, 0, creature, creature, 10, event), the CALL at 0x006AF5C6: a queued event.
    world.queue_delayed_to(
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
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_OBJECT, SET_ABILITY_RESULT, SET_COMMAND_RESULT, SET_LOCAL_INT,
        SET_LOCAL_OBJECT,
    };
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;
    use crate::game::commands::{COMMAND_COMPLETE, CommandData};
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::state::object::ObjectType;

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
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let caster = world.add(ObjectType::Creature, "mage", "mage", area, Vec3::ZERO);
        let target = world.add(
            ObjectType::Creature,
            "target",
            "target",
            area,
            Vec3::new(10.0, 0.0, 0.0),
        );
        let o = world.get_mut(caster).unwrap();
        o.script = "mage_core".into();
        o.abilities.add_ability(ARCANE_BOLT);
        // A maximum of 20 and its current filled, as the scripts' spawn leaves them.
        o.properties
            .insert((crate::game::combat::MANA_STAMINA, crate::game::combat::BASE), 20.0);
        o.properties
            .insert((crate::game::combat::MANA_STAMINA, crate::game::combat::CURRENT), 20.0);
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

    /// `cla_data` (table 3) as `SetClassHasMana` (0x0071A070) reads it: class 1 `BUsesMana` 0, class 2 1, class 3 5, class
    /// 4 no value.
    struct ClassRows;

    impl Data for ClassRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (3, "BUsesMana", 1) => Some(0),
                (3, "BUsesMana", 2) => Some(1),
                (3, "BUsesMana", 3) => Some(5),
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

    /// `SetClassHasMana` 0x0071A070: the flag is `BUsesMana != 0` (SETNZ at 0x0071A0B2), so any non-zero value has mana,
    /// not only 1.
    #[test]
    fn set_class_has_mana_0x0071a070_a_non_zero_uses_mana_has_mana() {
        assert!(uses_mana(Some(&ClassRows), 2));
        assert!(uses_mana(Some(&ClassRows), 3));
    }

    /// `SetClassHasMana` 0x0071A070: a class whose `BUsesMana` is 0 has stamina.
    #[test]
    fn set_class_has_mana_0x0071a070_a_zero_uses_mana_has_stamina() {
        assert!(!uses_mana(Some(&ClassRows), 1));
    }

    /// `SetClassHasMana` 0x0071A070: the value read starts as 0 (0x0071A09D), so a class with no row or no value has stamina;
    /// with no table the flag keeps the stats' constructor's false (0x0071A085 skips the write).
    #[test]
    fn set_class_has_mana_0x0071a070_no_row_or_no_table_has_stamina() {
        assert!(!uses_mana(Some(&ClassRows), 4));
        assert!(!uses_mana(Some(&ClassRows), 99));
        assert!(!uses_mana(None, 2));
    }

    /// `SetClass` 0x0071B070: the class becomes CurrentClass's base, the integer's exact float (FILD 0x0071B071, the setter
    /// at 0x0071B0BC), and a read of the class answers it.
    #[test]
    fn set_class_0x0071b070_the_class_is_current_classs_base() {
        let (mut world, _, caster, _) = scene(RESULT_SUCCESS);
        let rows = crate::world::properties::Rows::default();
        crate::world::properties::set(
            &rows,
            world.get_mut(caster).unwrap(),
            CURRENT_CLASS,
            crate::game::combat::BASE,
            2.0,
        );
        let class = crate::world::properties::property(&world, caster, CURRENT_CLASS, crate::game::combat::BASE);
        assert_eq!(class, 2.0);
        assert_eq!(class as i32, 2);
    }

    /// `SetClass` 0x0071B070 calls `SetClassHasMana` (0x0071B0D3) with the class it set: changing the class from one whose
    /// `BUsesMana` is 0 to one whose is 1 gives the creature mana, and the cost it cannot pay is then REASON_NO_MANA, not
    /// REASON_NO_STAMINA.
    #[test]
    fn set_class_0x0071b070_the_mana_flag_follows_the_new_class() {
        let (mut world, _, caster, _) = scene(RESULT_SUCCESS);
        let rows = crate::world::properties::Rows::default();
        let set_class = |w: &mut World, class: f32| {
            crate::world::properties::set(
                &rows,
                w.get_mut(caster).unwrap(),
                CURRENT_CLASS,
                crate::game::combat::BASE,
                class,
            );
        };
        set_class(&mut world, 1.0);
        assert!(!crate::gui::floaty_stats::class_has_mana(
            &world,
            Some(&ClassRows),
            caster
        ));
        set_class(&mut world, 2.0);
        assert!(crate::gui::floaty_stats::class_has_mana(
            &world,
            Some(&ClassRows),
            caster
        ));
        // The can't-pay reason: Arcane Bolt costs more than the caster's 10.
        world
            .get_mut(caster)
            .unwrap()
            .properties
            .insert((crate::game::combat::MANA_STAMINA, crate::game::combat::CURRENT), 10.0);
        let reason = |w: &mut World| {
            let mut f = Functions::new(w);
            f.data = Some(&ReasonRows);
            can_use_ability(&mut f, caster, ARCANE_BOLT, "", None)
                .map(|_| ())
                .map_err(|r| r.reason)
        };
        assert_eq!(reason(&mut world), Err(Some(REASON_NO_MANA)));
        set_class(&mut world, 1.0);
        assert_eq!(reason(&mut world), Err(Some(REASON_NO_STAMINA)));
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
        set(&mut world, 27, crate::game::combat::BASE, 2.0);
        set(
            &mut world,
            crate::game::combat::MANA_STAMINA,
            crate::game::combat::CURRENT,
            10.0,
        );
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
        input.flags = crate::game::effects::FLAG_DISABLE_INPUT;
        world.get_mut(caster).unwrap().effects = vec![input].into();
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Err(Some(REASON_DISABLED)));
        world.get_mut(caster).unwrap().effects.clear();
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Err(Some(REASON_NO_MANA)));
        set(&mut world, 27, crate::game::combat::BASE, 1.0);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Err(Some(REASON_NO_STAMINA)));
        // Blood Magic excuses the cost.
        world.get_mut(caster).unwrap().creature.modal.push(10_700);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Ok(()));
        world.get_mut(caster).unwrap().creature.modal.clear();
        // Fatigue raises it: 15 × 1.5 against 20.
        set(
            &mut world,
            crate::game::combat::MANA_STAMINA,
            crate::game::combat::CURRENT,
            20.0,
        );
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Ok(()));
        // The fatigue's base does not count, only its modifier (slot 6).
        set(&mut world, 41, crate::game::combat::BASE, 50.0);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Ok(()));
        set(&mut world, 41, crate::world::properties::MODIFIER, 50.0);
        assert_eq!(reason(&mut world, ARCANE_BOLT, None), Err(Some(REASON_NO_STAMINA)));
        set(&mut world, 41, crate::world::properties::MODIFIER, 0.0);
        set(&mut world, 41, crate::game::combat::BASE, 0.0);
        // Pinning Shot without a bow: its own row's condition, 222425; a sword in the main hand is no bow.
        world.get_mut(caster).unwrap().abilities.add_ability(PINNING_SHOT);
        assert_eq!(
            reason(&mut world, PINNING_SHOT, None),
            Err(Some(crate::game::combat::REASON_RANGED))
        );
        let weapon = |w: &mut World, base: i32| {
            let item = w.add(ObjectType::Item, "w", "w", OBJECT_INVALID, Vec3::ZERO);
            w.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                base_item: base,
                stack: 1,
                ..Default::default()
            }));
            w.get_mut(caster)
                .unwrap()
                .equipped
                .insert(crate::game::items::SLOT_MAIN, item);
        };
        weapon(&mut world, 2);
        assert_eq!(
            reason(&mut world, PINNING_SHOT, None),
            Err(Some(crate::game::combat::REASON_RANGED))
        );
        // The conditions come before the cooldown, which has no text.
        world.now = 1.0;
        world.get_mut(caster).unwrap().creature.cooldowns.insert(
            (PINNING_SHOT, String::new()),
            crate::game::combat::Cooldown {
                end: 5.0,
                duration: 5.0,
            },
        );
        assert_eq!(
            reason(&mut world, PINNING_SHOT, None),
            Err(Some(crate::game::combat::REASON_RANGED))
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
    fn can_use_checks_ability_cooldown_and_mana() {
        let (mut world, _, caster, _) = scene(RESULT_SUCCESS);
        assert!(usable_with(&mut world, &Rows, caster, ARCANE_BOLT).is_ok());
        // An ability with no row is of type 0 and costs nothing: CanUseAbility passes it; the command's builder does not.
        assert!(usable_with(&mut world, &Rows, caster, 1).is_ok());
        assert!(check_with(&mut world, &Rows, caster, 1).is_err());
        world.get_mut(caster).unwrap().creature.cooldowns.insert(
            (ARCANE_BOLT, String::new()),
            crate::game::combat::Cooldown {
                end: 6.0,
                duration: 6.0,
            },
        );
        assert_eq!(usable_with(&mut world, &Rows, caster, ARCANE_BOLT), Err(FAILED));
        world.now = 7.0;
        assert!(usable_with(&mut world, &Rows, caster, ARCANE_BOLT).is_ok());
        world
            .get_mut(caster)
            .unwrap()
            .properties
            .insert((crate::game::combat::MANA_STAMINA, crate::game::combat::CURRENT), 10.0);
        assert_eq!(usable_with(&mut world, &Rows, caster, ARCANE_BOLT), Err(FAILED));
    }

    #[test]
    fn pending_runs_on_the_casters_script_and_reads_the_answer() {
        let (mut world, mut scripts, caster, target) = scene(RESULT_SUCCESS);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&Rows);
        assert_eq!(
            ability_pending(&mut f, caster, ARCANE_BOLT, target, OBJECT_INVALID, Vec3::ZERO),
            Ok(())
        );
        assert_eq!(ints(&world, caster)[..2], [USE_ABILITY, ARCANE_BOLT]);
        assert_eq!(objects(&world, caster), [caster, target, OBJECT_INVALID]);
        // A refusal (COMMAND_RESULT_FAILED_NO_RESOURCES, -5 say) fails the command with -1.
        let (mut world, mut scripts, caster, target) = scene(-5);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        assert_eq!(
            ability_pending(&mut f, caster, ARCANE_BOLT, target, OBJECT_INVALID, Vec3::ZERO),
            Err(FAILED)
        );
    }

    /// SetLocalEvent(OBJECT_SELF, "e", GetCurrentEvent()) (85 over 108), then SetCommandResult(OBJECT_SELF, `result`).
    fn event_keeper(name: &str, result: i32) -> Arc<Script> {
        let mut ops = vec![
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Const(Value::String("e".into())),
            Op::SelfObject,
            Op::Action {
                command: crate::scripting::commands::names::SET_LOCAL_EVENT,
                args: 3,
            },
        ];
        ops.extend(answer(result));
        ops.push(Op::Retn);
        Arc::new(Script::assemble(name, ops))
    }

    /// `ability_pending` of Arcane Bolt at the scene's target, the step's vector 0 `at`, the caster's script keeping the event it
    /// is given and answering `result`: the answer, the event kept, the world, the caster and the target.
    fn pending_event(result: i32, at: Vec3) -> (Result<(), i32>, Option<EventData>, World, u32, u32) {
        let (mut world, _, caster, target) = scene(result);
        let mut scripts = Table(HashMap::from([(
            "mage_core".to_owned(),
            event_keeper("mage_core", result),
        )]));
        let answer = {
            let mut f = Functions::new(&mut world);
            f.scripts = Some(&mut scripts);
            f.data = Some(&Rows);
            ability_pending(&mut f, caster, ARCANE_BOLT, target, OBJECT_INVALID, at)
        };
        let event = world.get(caster).unwrap().locals.events.get("e").cloned();
        (answer, event, world, caster, target)
    }

    /// `UseAbilityPending` (0x007A83F0): COMMAND_PENDING (0x23 at 0x007A84F6) is run on the caster's own script
    /// (`RunEventScript` 0x00698960 at 0x007A8563), its creator the caster (0x007A84EE).
    #[test]
    fn use_ability_pending_0x007a83f0_runs_command_pending_on_the_caster_as_its_creator() {
        let (answer, event, _, caster, _) = pending_event(RESULT_SUCCESS, Vec3::ZERO);
        assert_eq!(answer, Ok(()));
        let event = event.expect("the caster's script ran");
        assert_eq!(event.kind, COMMAND_PENDING);
        assert_eq!(event.creator, caster);
        assert_eq!(event.target, caster);
    }

    /// `UseAbilityPending` (0x007A83F0): the event's int 0 is the step's int 0, the command's type, and int 1 the ability
    /// (`SetInteger` at 0x007A8503 and 0x007A8513).
    #[test]
    fn use_ability_pending_0x007a83f0_its_ints_are_the_command_type_and_the_ability() {
        let (_, event, ..) = pending_event(RESULT_SUCCESS, Vec3::ZERO);
        assert_eq!(event.unwrap().ints[..2], [USE_ABILITY, ARCANE_BOLT]);
    }

    /// `UseAbilityPending` (0x007A83F0): object 0 the caster, 1 the step's target (0x007A852F, 0x007A853F), and 2 OBJECT_INVALID
    /// for an ability that is not an item's (`SetItemObjectForAbility` 0x006A0DA0, AbilityType 2 here).
    #[test]
    fn use_ability_pending_0x007a83f0_its_objects_are_the_caster_the_target_and_no_item() {
        let (_, event, _, caster, target) = pending_event(RESULT_SUCCESS, Vec3::ZERO);
        assert_eq!(event.unwrap().objects, [caster, target, OBJECT_INVALID]);
    }

    /// `UseAbilityPending` (0x007A83F0): location 0 is the step's vector 0 (`GetVector(0)` at 0x007A846E, `SetVector(0)` at
    /// 0x007A8523), the place the command's start wrote, not the target's place now (it stands at (10, 0, 0)).
    #[test]
    fn use_ability_pending_0x007a83f0_its_location_is_the_steps_vector_not_the_target_now() {
        let at = Vec3::new(3.0, 4.0, 0.5);
        let (_, event, world, caster, target) = pending_event(RESULT_SUCCESS, at);
        assert_ne!(world.get(target).unwrap().position, at);
        let event = event.unwrap();
        assert_eq!(event.locations.len(), 1);
        assert_eq!(event.locations[0].position, at);
        assert_eq!(event.locations[0].area, world.get(caster).unwrap().area);
    }

    /// `UseAbilityPending` (0x007A83F0): the ability's quickbar toggle is set back to 0 (`SetAbilityGuiAttribute` at 0x007A858A)
    /// after the event, refused or allowed.
    #[test]
    fn use_ability_pending_0x007a83f0_resets_the_abilitys_quickbar_toggle_either_way() {
        for result in [RESULT_SUCCESS, 0] {
            let (mut world, _, caster, target) = scene(result);
            world.interface.quickbars.insert(caster, Default::default());
            assert!(
                world
                    .get_mut(caster)
                    .unwrap()
                    .set_ability_gui_attribute(true, true, ARCANE_BOLT, 1)
            );
            let mut scripts = Table(HashMap::from([(
                "mage_core".to_owned(),
                recorder("mage_core", answer(result)),
            )]));
            let mut f = Functions::new(&mut world);
            f.scripts = Some(&mut scripts);
            f.data = Some(&Rows);
            let _ = ability_pending(&mut f, caster, ARCANE_BOLT, target, OBJECT_INVALID, Vec3::ZERO);
            let gui = &world.get(caster).unwrap().creature.ability_gui;
            assert_eq!(
                gui.iter().find(|g| g.ability == ARCANE_BOLT).map(|g| g.value),
                Some(0),
                "result {result}"
            );
        }
    }

    /// `UseAbilityPending` (0x007A83F0): an owner that is no creature (slot 0x10 null) answers -3 (`LEA EAX,[ESI-3]` at
    /// 0x007A8432) and runs no event.
    #[test]
    fn use_ability_pending_0x007a83f0_no_creature_answers_minus_3() {
        let (mut world, mut scripts, _, target) = scene(RESULT_SUCCESS);
        let gone = target + 1000;
        assert!(world.get(gone).is_none());
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&Rows);
        assert_eq!(
            ability_pending(&mut f, gone, ARCANE_BOLT, target, OBJECT_INVALID, Vec3::ZERO),
            Err(NOT_A_CREATURE)
        );
        assert_eq!(NOT_A_CREATURE, -3);
    }

    /// `UseAbilityPending` (0x007A83F0): any command result but 1 fails the step with -1 (`CMP [ESP+0x20], 0x1` / `JNZ` at
    /// 0x007A864E, `OR EAX, -1` at 0x007A879B), whatever the scripts' value.
    #[test]
    fn use_ability_pending_0x007a83f0_any_answer_but_success_fails_minus_1() {
        for result in [0, 2, -5, -1] {
            let (answer, ..) = pending_event(result, Vec3::ZERO);
            assert_eq!(answer, Err(FAILED), "result {result}");
        }
        assert_eq!(FAILED, -1);
    }

    /// `UseAbilityPending` (0x007A83F0) reads the command's result (+0x3D4, 0x007A8568) after the event and writes it nowhere
    /// before: a 1 left from an earlier command, with a script that sets none, allows the use; a 0 left refuses it.
    #[test]
    fn use_ability_pending_0x007a83f0_never_resets_the_command_result() {
        for (before, expected) in [(RESULT_SUCCESS, Ok(())), (0, Err(FAILED))] {
            let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
            world.get_mut(caster).unwrap().command_result = before;
            let mut scripts = Table(HashMap::from([(
                "mage_core".to_owned(),
                recorder("mage_core", Vec::new()),
            )]));
            let mut f = Functions::new(&mut world);
            f.scripts = Some(&mut scripts);
            f.data = Some(&Rows);
            assert_eq!(
                ability_pending(&mut f, caster, ARCANE_BOLT, target, OBJECT_INVALID, Vec3::ZERO),
                expected,
                "result before {before}"
            );
        }
    }

    #[test]
    fn cast_start_and_launch_run_ability_core() {
        let (mut world, mut scripts, caster, target) = scene(RESULT_SUCCESS);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&Rows);
        assert_eq!(cast_start(&mut f, caster, ARCANE_BOLT, target, OBJECT_INVALID), Ok(()));
        // ability_core, not mage_core, ran it, as the caster: object 2 the target.
        assert_eq!(ints(&world, caster)[0], ARCANE_BOLT);
        assert_eq!(objects(&world, caster), [caster, OBJECT_INVALID, target]);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&Rows);
        f.world.get_mut(caster).unwrap().locals.ints.clear();
        let record = CastRecord {
            ability: ARCANE_BOLT,
            target,
            ..CastRecord::RESET
        };
        projectile_launched(&mut f, caster, Some(&record));
        assert_eq!(ints(&world, caster)[0], ARCANE_BOLT);
        // Object 0 the caster alone (0x006AFB07).
        // An object the event does not set reads as the array's default.
        assert_eq!(objects(&world, caster), [caster, u32::MAX, u32::MAX]);
    }

    /// Sub-action 8's CAST_START (0x007A7606): run at once on `ability_core` as the caster, type ABILITY_CAST_START (0x20,
    /// 0x007A758C), creator the caster (0x007A7598); objects the caster (0x007A75A9), -1 for a spell's item (0x006A0DA0) and
    /// the target (0x007A75D3); int 0 the ability (0x007A75DF), no more; its target field the caster (0x006985F0 fills a -1),
    /// and no location: nothing sets a vector, and the constructor (0x0069BAC0) gives it none.
    #[test]
    fn use_ability_0x007a7440_cast_start_carries_the_ability_and_its_objects_and_no_location() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let mut scripts = keeper();
        world.get_mut(caster).unwrap().locals.events.clear();
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&Rows);
        assert_eq!(cast_start(&mut f, caster, ARCANE_BOLT, target, OBJECT_INVALID), Ok(()));
        let e = world
            .get(caster)
            .unwrap()
            .locals
            .events
            .get("e")
            .cloned()
            .expect("ability_core ran it");
        assert_eq!(e.kind, ABILITY_CAST_START);
        assert_eq!(e.creator, caster);
        assert_eq!(e.target, caster);
        assert_eq!(e.objects, [caster, OBJECT_INVALID, target]);
        assert_eq!(e.ints, [ARCANE_BOLT]);
        assert!(e.locations.is_empty(), "{:?}", e.locations);
    }

    /// `ability_core` keeping the event it runs on (SetLocalEvent(OBJECT_SELF, "e", GetCurrentEvent())).
    fn keeper() -> Table {
        let keeper = Arc::new(Script::assemble(
            ABILITY_CORE,
            vec![
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Const(Value::String("e".into())),
                Op::SelfObject,
                Op::Action {
                    command: crate::scripting::commands::names::SET_LOCAL_EVENT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        Table(HashMap::from([(ABILITY_CORE.to_owned(), keeper)]))
    }

    /// The launch run with ability_core keeping the event it was given (SetLocalEvent(OBJECT_SELF, "e",
    /// GetCurrentEvent())): the id popped and the event, none where no script ran.
    fn launch(world: &mut World, caster: u32, record: Option<&CastRecord>) -> (Option<u32>, Option<EventData>) {
        let keeper = Arc::new(Script::assemble(
            ABILITY_CORE,
            vec![
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Const(Value::String("e".into())),
                Op::SelfObject,
                Op::Action {
                    command: crate::scripting::commands::names::SET_LOCAL_EVENT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut scripts = Table(HashMap::from([(ABILITY_CORE.to_owned(), keeper)]));
        world.get_mut(caster).unwrap().locals.events.clear();
        let mut f = Functions::new(world);
        f.scripts = Some(&mut scripts);
        let popped = projectile_launched(&mut f, caster, record);
        (popped, world.get(caster).unwrap().locals.events.get("e").cloned())
    }

    /// A record the load hands on: its ability `ability`, its vector (1, 2, 3).
    fn handed(ability: i32, target: u32) -> CastRecord {
        CastRecord {
            ability,
            point: Vec3::new(1.0, 2.0, 3.0),
            ..filled_record(target)
        }
    }

    /// 0x006AFA6F: the look-at's loaded byte is cleared at every launch, with an event or none.
    #[test]
    fn raise_projectile_launched_clears_the_look_at_byte() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        for record in [Some(handed(ARCANE_BOLT, target)), Some(CastRecord::RESET), None] {
            world.get_mut(caster).unwrap().creature.loaded.load_look_at();
            launch(&mut world, caster, record.as_ref());
            assert!(!world.get(caster).unwrap().creature.loaded.look_loaded);
        }
    }

    /// 0x006AFA8F: no projectile behind the launch, no event; the queue is still popped (0x006AFB69).
    #[test]
    fn raise_projectile_launched_without_a_projectile_raises_nothing() {
        let (mut world, _, caster, _) = scene(RESULT_SUCCESS);
        world
            .get_mut(caster)
            .unwrap()
            .creature
            .loaded
            .on_anim_event_projectile_load(70);
        let (popped, event) = launch(&mut world, caster, None);
        assert_eq!(event, None);
        assert_eq!(popped, Some(70));
    }

    /// 0x006AFAAA: a record with no ability (a weapon shot's, or one reset) raises no event.
    #[test]
    fn raise_projectile_launched_for_a_record_with_no_ability_raises_nothing() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let record = CastRecord {
            ability: 0,
            ..handed(ARCANE_BOLT, target)
        };
        let queued = world.queue_len();
        assert_eq!(launch(&mut world, caster, Some(&record)).1, None);
        assert_eq!(launch(&mut world, caster, Some(&CastRecord::RESET)).1, None);
        assert_eq!(world.queue_len(), queued);
    }

    /// 0x006AFAE6-0x006AFB4C: PROJECTILE_LAUNCHED run at once on the caster's ability_core, the caster its creator, its target
    /// (DeliverEventScript 0x006985F0 fills the -1) and its one object.
    #[test]
    fn raise_projectile_launched_runs_the_event_at_once_on_the_caster() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let queued = world.queue_len();
        let e = launch(&mut world, caster, Some(&handed(ARCANE_BOLT, target)))
            .1
            .expect("ability_core ran");
        assert_eq!(world.queue_len(), queued, "run, not queued");
        assert_eq!(e.kind, PROJECTILE_LAUNCHED);
        assert_eq!(e.creator, caster);
        assert_eq!(e.target, caster);
        assert_eq!(e.objects, [caster]);
    }

    /// 0x006AFB0C-0x006AFB16: int 0, the only int, is the ability of the record the load handed on, not the use's.
    #[test]
    fn raise_projectile_launched_gives_the_records_ability() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let e = launch(&mut world, caster, Some(&handed(ARCANE_BOLT + 1, target)))
            .1
            .unwrap();
        assert_eq!(e.ints, [ARCANE_BOLT + 1]);
    }

    /// 0x006AFB25: location 0 is the record's vector, not the target's place (10, 0, 0), in the caster's area.
    #[test]
    fn raise_projectile_launched_is_at_the_records_vector() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let e = launch(&mut world, caster, Some(&handed(ARCANE_BOLT, target)))
            .1
            .unwrap();
        assert_eq!(e.locations.len(), 1);
        assert_eq!(e.locations[0].position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(e.locations[0].area, world.get(caster).unwrap().area);
    }

    /// 0x006AFB69 (`CCObject::RaiseProjectileLaunched` 0x006985A0): after the event the oldest loaded projectile is popped and
    /// answered, the rest kept in order.
    #[test]
    fn raise_projectile_launched_pops_the_oldest_loaded_projectile() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        for id in [70, 71, 72] {
            world
                .get_mut(caster)
                .unwrap()
                .creature
                .loaded
                .on_anim_event_projectile_load(id);
        }
        let (popped, event) = launch(&mut world, caster, Some(&handed(ARCANE_BOLT, target)));
        assert!(event.is_some());
        assert_eq!(popped, Some(70));
        assert_eq!(world.get(caster).unwrap().creature.loaded.queue, [71, 72]);
    }

    /// The clip's ABILITY_CAST_IMPACT is `AIMaster::AddEventDeltaTime(0, 0, creature, creature, 10, event)` (0x006AF430, the
    /// CALL at 0x006AF5C6): a queued event, which a delivery made while the world is held leaves on the queue.
    #[test]
    fn add_event_delta_time_0x0064ace0_queues_the_cast_impact() {
        let (mut world, _, caster, victim) = scene(RESULT_SUCCESS);
        reset_cast_record(&mut world, caster);
        effect_shown(&mut world, caster, 90129, victim);
        while world.next_due_to().is_some() {}
        world.set_held(true);
        assert!(animation_impact(&mut world, None, caster, ""));
        assert!(world.next_due_to().is_none(), "held: the impact waits");
        world.set_held(false);
        assert_eq!(
            world.next_due_to().map(|(to, q)| (to, q.event.kind)),
            Some((caster, ABILITY_CAST_IMPACT))
        );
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

    /// A record whose every field differs from the reset, for the fill's tests.
    fn filled_record(target: u32) -> CastRecord {
        CastRecord {
            ability: ARCANE_BOLT,
            target,
            resistance: 2,
            hits: 4,
            point: Vec3::new(1.0, 2.0, 3.0),
            item: 5,
            projectile_target: 7,
        }
    }

    /// 0x006A3B95: an effect with no ability (+0x44 = 0) jumps to the return; the record keeps every field.
    #[test]
    fn fill_cast_record_from_effect_with_no_ability_writes_nothing() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let record = filled_record(target);
        world.get_mut(caster).unwrap().creature.cast = record;
        effect_shown(&mut world, caster, 0, caster);
        assert_eq!(world.get(caster).unwrap().creature.cast, record);
    }

    /// 0x006A3BAE: the effect's ability goes to the record's +0, the ability the next impact raises as int 0.
    #[test]
    fn fill_cast_record_from_effect_writes_the_ability() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        reset_cast_record(&mut world, caster);
        effect_shown(&mut world, caster, 90129, target);
        assert_eq!(world.get(caster).unwrap().creature.cast.ability, 90129);
        assert!(animation_impact(&mut world, None, caster, ""));
        assert_eq!(world.next_due_to().unwrap().1.event.ints[0], 90129);
    }

    /// 0x006A3BB0-0x006A3BB5: the effect's object 1 goes to the record's +4, the impact's target and object 2.
    #[test]
    fn fill_cast_record_from_effect_writes_object_1_as_the_target() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        reset_cast_record(&mut world, caster);
        effect_shown(&mut world, caster, 90129, target);
        assert_eq!(world.get(caster).unwrap().creature.cast.target, target);
        assert!(animation_impact(&mut world, None, caster, ""));
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(q.event.target, target);
        assert_eq!(q.event.objects[2], target);
    }

    /// `CDataArrays::GetObject(1)` (0x00A5A2D9) answers -1 for an effect with fewer than two objects: the shown top effect
    /// (`top_effect`) gives OBJECT_INVALID as its partner, and the fill writes it as the target.
    #[test]
    fn fill_cast_record_from_effect_without_object_1_writes_object_invalid() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        world.get_mut(caster).unwrap().creature.cast = filled_record(target);
        world
            .get_mut(caster)
            .unwrap()
            .effects
            .push(crate::game::effects::EffectData {
                kind: 1043,
                ability: 90129,
                animation: 10,
                priority: 10,
                objects: vec![caster],
                ..crate::game::effects::EffectData::default()
            });
        let (_, _, ability, partner, _) = crate::game::effects::animation::top_effect(&world, caster).unwrap();
        assert_eq!(partner, OBJECT_INVALID);
        effect_shown(&mut world, caster, ability, partner);
        let record = world.get(caster).unwrap().creature.cast;
        assert_eq!((record.ability, record.target), (90129, OBJECT_INVALID));
    }

    /// The fill writes only +0 and +4 (0x006A3BAE, 0x006A3BB5): the result, counter, vector, item and projectile target
    /// stay, so the impacts number on from the counter as it was.
    #[test]
    fn fill_cast_record_from_effect_keeps_the_other_fields() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let before = filled_record(target);
        world.get_mut(caster).unwrap().creature.cast = before;
        effect_shown(&mut world, caster, 90129, caster);
        let after = world.get(caster).unwrap().creature.cast;
        assert_eq!(
            after,
            CastRecord {
                ability: 90129,
                target: caster,
                ..before
            }
        );
        assert!(animation_impact(&mut world, None, caster, ""));
        assert_eq!(world.next_due_to().unwrap().1.event.ints, [90129, 2, 4]);
    }

    /// Every ability's abi_base `AbilityType` is the one given.
    struct TypeRows(i32);

    impl Data for TypeRows {
        fn m2da_int(&self, table: i32, column: &str, _: i32, _: &str) -> Option<i32> {
            (table == TABLE_ABILITIES && column == "AbilityType").then_some(self.0)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The caster's record set to `record`, one impact raised with `text`: the event queued.
    fn raise(world: &mut World, data: Option<&dyn Data>, caster: u32, record: CastRecord, text: &str) -> Queued {
        world.get_mut(caster).unwrap().creature.cast = record;
        assert!(animation_impact(world, data, caster, text));
        let (to, q) = world.next_due_to().unwrap();
        assert_eq!(to, caster);
        q
    }

    /// 0x006AF488: a record with no ability raises nothing and its counter does not move.
    #[test]
    fn raise_ability_impact_with_no_ability_raises_nothing() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let record = CastRecord {
            ability: 0,
            ..filled_record(target)
        };
        world.get_mut(caster).unwrap().creature.cast = record;
        assert!(!animation_impact(&mut world, None, caster, "|PlayHit"));
        assert!(world.next_due_to().is_none());
        assert_eq!(world.get(caster).unwrap().creature.cast, record);
    }

    /// 0x006AF4DA, 0x006AF4E4, 0x006AF56F-0x006AF5C6: ABILITY_CAST_IMPACT to the creature now, on ability_core, the
    /// creature its creator and object 0.
    #[test]
    fn raise_ability_impact_queues_cast_impact_now_on_ability_core() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        world.now = 5.0;
        let q = raise(&mut world, None, caster, filled_record(target), "");
        assert_eq!(q.at, 5.0);
        assert_eq!(q.event.kind, ABILITY_CAST_IMPACT);
        assert_eq!(q.script.as_deref(), Some(ABILITY_CORE));
        assert_eq!(q.event.creator, caster);
        assert_eq!(q.event.objects[0], caster);
    }

    /// `SetItemObjectForAbility` (0x006A0DA0 at 0x006AF4F5): object 1 the record's item for an ability of type 4, -1
    /// for any other type or no row.
    #[test]
    fn raise_ability_impact_gives_the_item_only_for_an_item_ability() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let record = filled_record(target);
        let item = raise(&mut world, Some(&TypeRows(ITEM_TYPE)), caster, record, "");
        assert_eq!(item.event.objects[1], record.item);
        let spell = raise(&mut world, Some(&TypeRows(1)), caster, record, "");
        assert_eq!(spell.event.objects[1], OBJECT_INVALID);
        let none = raise(&mut world, None, caster, record, "");
        assert_eq!(none.event.objects[1], OBJECT_INVALID);
    }

    /// 0x006AF4FA-0x006AF50A: object 2 and the event's target are the record's target.
    #[test]
    fn raise_ability_impact_targets_the_records_target() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let q = raise(&mut world, None, caster, filled_record(target), "");
        assert_eq!(q.event.target, target);
        assert_eq!(q.event.objects[2], target);
        assert_eq!(q.event.objects.len(), 3);
    }

    /// 0x006AF50D-0x006AF521: int 0 the record's ability, int 1 its result.
    #[test]
    fn raise_ability_impact_gives_the_ability_and_the_result() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let q = raise(&mut world, None, caster, filled_record(target), "");
        assert_eq!(&q.event.ints[..2], [ARCANE_BOLT, 2]);
    }

    /// 0x006AF526-0x006AF534: int 2 is the counter before the raise, which then grows by 1.
    #[test]
    fn raise_ability_impact_numbers_from_the_counter() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let q = raise(&mut world, None, caster, filled_record(target), "");
        assert_eq!(q.event.ints[2], 4);
        assert_eq!(world.get(caster).unwrap().creature.cast.hits, 5);
        assert!(animation_impact(&mut world, None, caster, ""));
        assert_eq!(world.next_due_to().unwrap().1.event.ints[2], 5);
        assert_eq!(world.get(caster).unwrap().creature.cast.hits, 6);
        // After a reset the count starts at 1 (the reset's +0xC).
        reset_cast_record(&mut world, caster);
        effect_shown(&mut world, caster, ARCANE_BOLT, target);
        assert!(animation_impact(&mut world, None, caster, ""));
        assert_eq!(world.next_due_to().unwrap().1.event.ints[2], 1);
    }

    /// 0x006AF539-0x006AF55D: int 3 only for a string that is not empty; 0 only where "Left" starts it (Find == 0).
    #[test]
    fn raise_ability_impact_int_3_is_whether_the_string_does_not_start_with_left() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let record = filled_record(target);
        assert_eq!(raise(&mut world, None, caster, record, "").event.ints.len(), 3);
        assert_eq!(raise(&mut world, None, caster, record, "Left").event.ints[3..], [0]);
        assert_eq!(raise(&mut world, None, caster, record, "LeftHand").event.ints[3..], [0]);
        assert_eq!(raise(&mut world, None, caster, record, "|PlayHit").event.ints[3..], [1]);
        assert_eq!(raise(&mut world, None, caster, record, "|Left").event.ints[3..], [1]);
    }

    /// 0x006AF56A: location 0 is the record's vector.
    #[test]
    fn raise_ability_impact_is_at_the_records_vector() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let q = raise(&mut world, None, caster, filled_record(target), "");
        assert_eq!(q.event.locations.len(), 1);
        assert_eq!(q.event.locations[0].position, Vec3::new(1.0, 2.0, 3.0));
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
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = caster;
        machine.run(&script, &mut Functions::new(world)).unwrap();
    }

    /// A cast clip's impact (0x006AF430) is the record's whole, as SetAbilityResult filled it from the use: its target,
    /// its vector 0 as location 0, nHit from 1; object 1 the use's item only for an item ability (Arcane Bolt is not).
    #[test]
    fn a_cast_clips_impact_is_the_records_from_set_ability_result() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let item = world.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        {
            let c = world.get_mut(caster).unwrap().current.as_mut().unwrap();
            c.objects.push(item);
            c.location = Some(Location {
                area: OBJECT_INVALID,
                position: Vec3::new(1.0, 2.0, 3.0),
                facing: 0.0,
                orientation: None,
            });
        }
        set_result(&mut world, caster);
        let record = world.get(caster).unwrap().creature.cast;
        assert_eq!((record.item, record.point), (item, Vec3::new(1.0, 2.0, 3.0)));
        assert!(animation_impact(&mut world, Some(&Rows), caster, ""));
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(q.event.ints, [ARCANE_BOLT, 3, 1]);
        assert_eq!(q.event.objects, [caster, OBJECT_INVALID, target]);
        assert_eq!(q.event.locations[0].position, Vec3::new(1.0, 2.0, 3.0));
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
        queue_ability_cast_impact(
            &mut world,
            None,
            caster,
            caster,
            &taken,
            &crate::game::combat::projectile::Flying::new(Vec3::ZERO),
            None,
        );
        let q = world.next_due_to().unwrap().1;
        assert_eq!(q.event.ints, [ARCANE_BOLT, 3]);
        assert_eq!(q.event.objects[2], target);
    }

    /// A projectile at `at` launched toward `aim` by its first update: its heading set, its place unmoved.
    fn launched_toward(at: Vec3, aim: Vec3) -> crate::game::combat::projectile::Flying {
        let flight = Flight {
            initial: 10.0,
            acceleration: 0.0,
            min: 10.0,
            top: 10.0,
            simulation: false,
            mass: 0.0,
            static_collisions: false,
            dynamic_collisions: false,
            length: 0.0,
            width: 0.0,
        };
        let mut flying = crate::game::combat::projectile::Flying::new(at);
        flying.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
        flying
    }

    /// One projectile impact (0x007E71C0) queued: to whom and the event.
    fn projectile_impact(
        world: &mut World,
        data: Option<&dyn Data>,
        caster: u32,
        receiver: u32,
        record: &CastRecord,
        hits: Option<&[u32]>,
    ) -> (u32, Queued) {
        let flying = launched_toward(Vec3::new(4.0, 5.0, 6.0), Vec3::new(14.0, 5.0, 6.0));
        queue_ability_cast_impact(world, data, caster, receiver, record, &flying, hits);
        world.next_due_to().unwrap()
    }

    /// 0x007E7221, 0x007E736C-0x007E7370: ABILITY_CAST_IMPACT queued to the receiver with no delay, due now; its target
    /// field left at the constructor's -1 (0x0069BAC0), which the dispatcher makes the receiver.
    #[test]
    fn projectile_impact_is_queued_now_to_the_receiver() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        world.now = 5.0;
        let (to, q) = projectile_impact(&mut world, None, caster, caster, &filled_record(target), None);
        assert_eq!(to, caster);
        assert_eq!(q.at, 5.0);
        assert_eq!(q.event.kind, ABILITY_CAST_IMPACT);
        assert_eq!(q.event.target, OBJECT_INVALID);
    }

    /// 0x007E7313-0x007E7331: the event's script is ability_core.
    #[test]
    fn projectile_impact_runs_ability_core() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let (_, q) = projectile_impact(&mut world, None, caster, caster, &filled_record(target), None);
        assert_eq!(q.script.as_deref(), Some(ABILITY_CORE));
    }

    /// 0x007E7230: object 0 is the receiver (+0x4C4), whoever it is; the event goes to it, not the caster.
    #[test]
    fn projectile_impact_object_0_is_the_receiver() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let (to, q) = projectile_impact(&mut world, None, caster, target, &filled_record(target), None);
        assert_eq!(to, target);
        assert_eq!(q.event.objects[0], target);
    }

    /// 0x007E7240, 0x007E7253-0x007E7265 (`SetItemObjectForAbility` 0x006A0DA0): a creature receiver's object 1 is the
    /// record's item for an ability of type 4, -1 for any other type or no row.
    #[test]
    fn projectile_impact_gives_the_item_only_for_an_item_ability() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let record = filled_record(target);
        let (_, item) = projectile_impact(&mut world, Some(&TypeRows(ITEM_TYPE)), caster, caster, &record, None);
        assert_eq!(item.event.objects[1], record.item);
        let (_, spell) = projectile_impact(&mut world, Some(&TypeRows(1)), caster, caster, &record, None);
        assert_eq!(spell.event.objects[1], OBJECT_INVALID);
        let (_, none) = projectile_impact(&mut world, None, caster, caster, &record, None);
        assert_eq!(none.event.objects[1], OBJECT_INVALID);
    }

    /// JZ 0x007E726A: a receiver that is no creature (slot +0x10 null) skips `SetItemObjectForAbility`; object 1 stays -1
    /// even for an item ability.
    #[test]
    fn projectile_impact_to_a_non_creature_has_no_item() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let area = world.get(caster).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let (to, q) = projectile_impact(
            &mut world,
            Some(&TypeRows(ITEM_TYPE)),
            caster,
            chest,
            &filled_record(target),
            None,
        );
        assert_eq!(to, chest);
        assert_eq!(q.event.objects[1], OBJECT_INVALID);
    }

    /// 0x007E726A-0x007E727E: int 0 the record's ability, int 1 its result, and no other int.
    #[test]
    fn projectile_impact_ints_are_the_ability_and_the_result_only() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let (_, q) = projectile_impact(&mut world, None, caster, caster, &filled_record(target), None);
        assert_eq!(q.event.ints, [ARCANE_BOLT, 2]);
    }

    /// 0x007E7283-0x007E728E: location 0 is the projectile's own position (+0x120), not the record's vector or its aim.
    #[test]
    fn projectile_impact_location_0_is_the_projectiles_position() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let (_, q) = projectile_impact(&mut world, None, caster, caster, &filled_record(target), None);
        assert_eq!(q.event.locations[0].position, Vec3::new(4.0, 5.0, 6.0));
    }

    /// 0x007E7293-0x007E72B0: location 1 is the model rotation's Y axis (`GetModelRotation` 0x007E6D80,
    /// `Quaternion::GetYAxis` 0x004CBD30), the flight's heading.
    #[test]
    fn projectile_impact_location_1_is_the_flights_heading() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let flying = launched_toward(Vec3::new(4.0, 5.0, 6.0), Vec3::new(4.0, 15.0, 6.0));
        assert_ne!(flying.heading(), Vec3::ZERO);
        queue_ability_cast_impact(&mut world, None, caster, caster, &filled_record(target), &flying, None);
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(q.event.locations.len(), 2);
        assert_eq!(q.event.locations[1].orientation, Some(flying.heading()));
    }

    /// 0x007E72BC-0x007E72C4: with no hit list object 2 is the record's target, and there is no more.
    #[test]
    fn projectile_impact_with_no_hit_list_names_the_records_target() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let (_, q) = projectile_impact(&mut world, None, caster, caster, &filled_record(target), None);
        assert_eq!(q.event.objects, [caster, OBJECT_INVALID, target]);
    }

    /// 0x007E72D8-0x007E7311: a hit list's ids are objects 2 and up in order; the record's target is not written.
    #[test]
    fn projectile_impact_with_a_hit_list_names_its_ids() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let (_, q) = projectile_impact(
            &mut world,
            None,
            caster,
            caster,
            &filled_record(target),
            Some(&[30, 20][..]),
        );
        assert_eq!(q.event.objects, [caster, OBJECT_INVALID, 30, 20]);
    }

    /// JBE 0x007E7313: an empty hit list writes no object 2 at all.
    #[test]
    fn projectile_impact_with_an_empty_hit_list_has_no_object_2() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let (_, q) = projectile_impact(&mut world, None, caster, caster, &filled_record(target), Some(&[][..]));
        assert_eq!(q.event.objects, [caster, OBJECT_INVALID]);
    }

    /// A record with no field at its reset value.
    fn full_record(target: u32, item: u32) -> CastRecord {
        CastRecord {
            ability: ARCANE_BOLT,
            target,
            resistance: 2,
            hits: 4,
            point: Vec3::new(1.0, 2.0, 3.0),
            item,
            projectile_target: 7,
        }
    }

    /// The record's assignment (0x0069EBF0) copies every field, +0 to +0x40: the projectile's record is the caster's
    /// whole record as it was at the load (0x006B729A).
    #[test]
    fn the_load_hands_on_every_field_of_the_record() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        let item = world.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let record = full_record(target, item);
        world.get_mut(caster).unwrap().creature.cast = record;
        assert_eq!(launch_record(&mut world, caster), record);
    }

    /// The assignment only reads its source; the load's reset (0x00695420) then leaves the caster's record as constructed.
    #[test]
    fn after_the_load_the_casters_record_is_the_reset() {
        let (mut world, _, caster, target) = scene(RESULT_SUCCESS);
        world.get_mut(caster).unwrap().creature.cast = full_record(target, OBJECT_INVALID);
        launch_record(&mut world, caster);
        assert_eq!(world.get(caster).unwrap().creature.cast, CastRecord::RESET);
        // A second load hands on the reset record, not the first's.
        assert_eq!(launch_record(&mut world, caster), CastRecord::RESET);
    }

    /// No live caster, no record to copy: the load hands on a record as constructed.
    #[test]
    fn a_load_without_a_caster_hands_on_the_reset_record() {
        let mut world = World::default();
        assert_eq!(launch_record(&mut world, OBJECT_INVALID), CastRecord::RESET);
    }

    /// Sub-action 8's own impact (0x007A76B1..0x007A781A) is built from the caster's cast record (0x007A761E): objects the
    /// caster, -1 for a spell's item and the record's target (+4); ints only the record's ability and result (+0, +8);
    /// location 0 the record's vector (+0x10); the target field left at -1 (0x0069BAC0). Queued to the caster with no delay
    /// on `ability_core` (0x007A781A).
    #[test]
    fn impact_queued_to_the_caster_on_ability_core() {
        let (mut world, mut scripts, caster, target) = scene(RESULT_SUCCESS);
        world.now = 2.0;
        world.get_mut(caster).unwrap().creature.cast = CastRecord {
            ability: ARCANE_BOLT,
            target,
            point: Vec3::new(10.0, 0.0, 0.0),
            ..CastRecord::RESET
        };
        cast_impact(&mut Functions::new(&mut world), caster);
        let (to, q) = world.next_due_to().unwrap();
        assert_eq!(to, caster);
        assert_eq!(q.script.as_deref(), Some(ABILITY_CORE));
        assert_eq!(q.event.kind, ABILITY_CAST_IMPACT);
        // The target field is left at the constructor's -1 (0x0069BAC0).
        assert_eq!(q.event.target, OBJECT_INVALID);
        // Int 1 is the cast record's result, 0x80000000 in the record as constructed (0x00696690) until SetAbilityResult.
        assert_eq!(q.event.ints, [ARCANE_BOLT, i32::MIN]);
        assert_eq!(q.event.objects, [caster, OBJECT_INVALID, target]);
        assert_eq!(q.event.locations[0].position, Vec3::new(10.0, 0.0, 0.0));
        // Delivered by the dispatcher to ability_core as the caster.
        cast_impact(&mut Functions::new(&mut world), caster);
        let done = crate::scripting::events::dispatch(&mut world, &mut scripts, Some(&Rows));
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
    use crate::world::state::object::ObjectType;

    fn creature(world: &mut World, group: i32, tag: &str) -> u32 {
        let o = world.add(ObjectType::Creature, tag, tag, world.module(), Vec3::ZERO);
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
        let plc = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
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
        let aoe = world.add(ObjectType::AreaOfEffect, "a", "a", world.module(), Vec3::ZERO);
        assert!(target_valid(&world, hero, aoe, TARGET_AREA_OF_EFFECT));
        assert!(!target_valid(&world, hero, aoe, TARGET_HOSTILE));
    }

    /// Every bit but the ground bit.
    const ALL_BUT_GROUND: i32 = 0xFF & !TARGET_GROUND;

    fn set_health(world: &mut World, o: u32, health: f32) {
        world
            .get_mut(o)
            .unwrap()
            .properties
            .insert((crate::game::combat::HEALTH, crate::world::properties::CURRENT), health);
    }

    /// The default world's hero (ACTIVE in the party) and `n` followers made ACTIVE, every one alive.
    fn party(n: usize) -> (World, u32, Vec<u32>) {
        let mut world = World::default();
        let hero = world.hero();
        world.set_dead_for_test(hero, false);
        world.get_mut(hero).unwrap().state.insert("group", 0);
        let followers = (0..n)
            .map(|i| {
                let f = world.add(ObjectType::Creature, &format!("f{i}"), "", world.module(), Vec3::ZERO);
                crate::game::party::membership::set_follower_state(
                    &mut world,
                    f,
                    crate::game::party::membership::ACTIVE,
                );
                world.set_dead_for_test(f, false);
                f
            })
            .collect();
        (world, hero, followers)
    }

    /// 0x00742E05-0x00742E18: the ground bit with target -1 is valid before any lookup.
    #[test]
    fn is_valid_ability_target_0x00742e00_ground_bit_lets_no_target_through() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        assert!(target_valid(&world, hero, OBJECT_INVALID, TARGET_GROUND));
        assert!(target_valid(
            &world,
            hero,
            OBJECT_INVALID,
            TARGET_GROUND | TARGET_HOSTILE
        ));
    }

    /// 0x00742E20-0x00742E2D: without the ground bit, -1 finds no object and is invalid whatever the other bits.
    #[test]
    fn is_valid_ability_target_0x00742e00_no_target_without_ground_bit_is_invalid() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        assert!(!target_valid(&world, hero, OBJECT_INVALID, ALL_BUT_GROUND));
    }

    /// 0x00742E20-0x00742E2D: an id `GetObjectById` does not answer (none, an area, the module) is invalid, even with every
    /// bit; the ground bit lets only -1 through.
    #[test]
    fn is_valid_ability_target_0x00742e00_an_id_get_object_by_id_misses_is_invalid() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        assert!(!target_valid(&world, hero, area, 0xFF));
        assert!(!target_valid(&world, hero, world.module(), 0xFF));
        assert!(!target_valid(&world, hero, 9999, 0xFF));
    }

    /// 0x00742E3C-0x00742E52: the caster on itself needs only the self bit, dead or not, whatever its hostility.
    #[test]
    fn is_valid_ability_target_0x00742e00_self_needs_only_the_self_bit() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        assert!(target_valid(&world, hero, hero, TARGET_SELF));
        assert!(!target_valid(&world, hero, hero, ALL_BUT_GROUND & !TARGET_SELF));
        world.set_dead_for_test(hero, true);
        assert!(target_valid(&world, hero, hero, TARGET_SELF));
        assert!(!target_valid(&world, hero, hero, TARGET_BODY));
    }

    /// 0x00742E68-0x00742E7A: another creature at health 0 needs the body bit, hostile or friendly.
    #[test]
    fn is_valid_ability_target_0x00742e00_a_creature_at_health_zero_needs_the_body_bit() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let foe = creature(&mut world, 1, "foe");
        let friend = creature(&mut world, 0, "friend");
        set_health(&mut world, foe, 0.0);
        set_health(&mut world, friend, 0.0);
        for body in [foe, friend] {
            assert!(target_valid(&world, hero, body, TARGET_BODY));
            assert!(!target_valid(&world, hero, body, ALL_BUT_GROUND & !TARGET_BODY));
        }
        // Health is read as an int: 0.4 truncates to 0, a body.
        set_health(&mut world, foe, 0.4);
        assert!(target_valid(&world, hero, foe, TARGET_BODY));
        assert!(!target_valid(&world, hero, foe, TARGET_HOSTILE));
    }

    /// 0x00742E68: only health exactly 0 takes the body branch; a creature below 0 is tested as a living one.
    #[test]
    fn is_valid_ability_target_0x00742e00_negative_health_is_tested_as_living() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let foe = creature(&mut world, 1, "foe");
        set_health(&mut world, foe, -3.0);
        assert!(target_valid(&world, hero, foe, TARGET_HOSTILE));
        assert!(!target_valid(&world, hero, foe, TARGET_BODY));
    }

    /// 0x00742E89-0x00742E9C: a living creature not hostile to the caster (`IsObjectHostile(target, caster)`), a neutral
    /// too, needs the friendly bit.
    #[test]
    fn is_valid_ability_target_0x00742e00_a_living_non_hostile_creature_needs_the_friendly_bit() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let ally = creature(&mut world, 0, "ally");
        let neutral = creature(&mut world, 3, "neutral");
        for t in [ally, neutral] {
            assert!(target_valid(&world, hero, t, TARGET_FRIENDLY));
            assert!(!target_valid(&world, hero, t, ALL_BUT_GROUND & !TARGET_FRIENDLY));
        }
    }

    /// 0x00742ED7-0x00742EF8: a living hostile creature, the two not both in the active party, needs the hostile bit; the
    /// 0x80 bit does not allow it.
    #[test]
    fn is_valid_ability_target_0x00742e00_a_living_hostile_creature_needs_the_hostile_bit() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let foe = creature(&mut world, 1, "foe");
        assert!(target_valid(&world, hero, foe, TARGET_HOSTILE));
        assert!(!target_valid(&world, hero, foe, ALL_BUT_GROUND & !TARGET_HOSTILE));
        assert!(!target_valid(&world, hero, foe, TARGET_FOLLOWER_VS_FOLLOWER));
    }

    /// 0x00742E9D-0x00742ED6: caster and a hostile target both in the active party (`CCParty::IsInParty`) need the 0x80
    /// bit; the hostile bit alone is refused. Two members not hostile take the friendly test first.
    #[test]
    fn is_valid_ability_target_0x00742e00_party_against_party_needs_the_0x80_bit() {
        let (mut world, hero, f) = party(2);
        let (turned, ally) = (f[0], f[1]);
        // Turned on the hero: another group with reaction override 1 (IsObjectHostile 0x0064B900).
        world.get_mut(turned).unwrap().state.insert("group", 1);
        world.get_mut(turned).unwrap().state.insert("reaction_override", 1);
        assert!(crate::game::combat::hostile_to(&world, turned, hero));
        assert!(target_valid(&world, hero, turned, TARGET_FOLLOWER_VS_FOLLOWER));
        assert!(!target_valid(&world, hero, turned, TARGET_HOSTILE));
        assert!(!target_valid(
            &world,
            hero,
            turned,
            ALL_BUT_GROUND & !TARGET_FOLLOWER_VS_FOLLOWER
        ));
        assert!(target_valid(&world, hero, ally, TARGET_FRIENDLY));
        assert!(!target_valid(&world, hero, ally, TARGET_FOLLOWER_VS_FOLLOWER));
    }

    /// 0x00742EAB: the test is `IsInParty` (the active party), not the pool: a hostile follower AVAILABLE in the pool but
    /// out of the party is judged by the hostile bit.
    #[test]
    fn is_valid_ability_target_0x00742e00_a_pooled_follower_out_of_the_party_needs_the_hostile_bit() {
        let (mut world, hero, f) = party(1);
        let reserve = f[0];
        crate::game::party::membership::set_follower_state(
            &mut world,
            reserve,
            crate::game::party::membership::AVAILABLE,
        );
        assert!(crate::game::party::membership::in_pool(&world, reserve));
        world.get_mut(reserve).unwrap().state.insert("group", 1);
        world.get_mut(reserve).unwrap().state.insert("reaction_override", 1);
        assert!(target_valid(&world, hero, reserve, TARGET_HOSTILE));
        assert!(!target_valid(&world, hero, reserve, TARGET_FOLLOWER_VS_FOLLOWER));
    }

    /// 0x00742EF9-0x00742F08: a placeable (type byte 10) needs the placeable bit.
    #[test]
    fn is_valid_ability_target_0x00742e00_a_placeable_needs_the_placeable_bit() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let plc = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
        assert!(target_valid(&world, hero, plc, TARGET_PLACEABLE));
        assert!(!target_valid(&world, hero, plc, ALL_BUT_GROUND & !TARGET_PLACEABLE));
    }

    /// 0x00742F09-0x00742F11: an area of effect (type byte 12) needs its bit.
    #[test]
    fn is_valid_ability_target_0x00742e00_an_area_of_effect_needs_its_bit() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let aoe = world.add(ObjectType::AreaOfEffect, "a", "a", world.module(), Vec3::ZERO);
        assert!(target_valid(&world, hero, aoe, TARGET_AREA_OF_EFFECT));
        assert!(!target_valid(
            &world,
            hero,
            aoe,
            ALL_BUT_GROUND & !TARGET_AREA_OF_EFFECT
        ));
    }

    /// 0x00742F0C-0x00742F18: any other object `GetObjectById` finds is valid with no bit at all.
    #[test]
    fn is_valid_ability_target_0x00742e00_any_other_object_is_valid_whatever_the_bits() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        for kind in [ObjectType::Item, ObjectType::Waypoint, ObjectType::Trigger] {
            let o = world.add(kind, "o", "o", world.module(), Vec3::ZERO);
            assert!(target_valid(&world, hero, o, 0), "{kind:?}");
        }
    }

    /// Fireball's row (a spell, AutoDraw 2), Critical Strike's (a talent, AutoDraw 1) and a talent asking nothing; base item
    /// 16 is a staff (bitm_base `Type` 5), 2 a sword.
    struct StanceRows;

    impl Data for StanceRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ABILITIES, "AbilityType", 10_003) => Some(crate::game::combat::abilities::SPELL),
                (TABLE_ABILITIES, "AutoDraw", 10_003) => Some(2),
                (TABLE_ABILITIES, "AbilityType", 3) => Some(crate::game::combat::abilities::TALENT),
                (TABLE_ABILITIES, "AutoDraw", 3) => Some(1),
                (TABLE_ABILITIES, "AbilityType", 5) => Some(crate::game::combat::abilities::TALENT),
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
            let item = w.add(ObjectType::Item, "w", "w", OBJECT_INVALID, Vec3::ZERO);
            w.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                base_item: base,
                stack: 1,
                ..Default::default()
            }));
            w.get_mut(hero)
                .unwrap()
                .equipped
                .insert(crate::game::items::SLOT_MAIN, item);
        };
        hold(&mut world, 2);
        assert_eq!(stance(&world, 10_003), Some(false));
        assert_eq!(stance(&world, 3), Some(true));
        // A staff: Fireball draws, though its row sheathes; a talent asks nothing, though its row draws.
        hold(&mut world, 16);
        assert_eq!(stance(&world, 10_003), Some(true));
        assert_eq!(stance(&world, 3), None);
    }

    /// The rows' staff (bitm_base `Type` 5) and sword.
    const STAFF_BASE: i32 = 16;
    const SWORD_BASE: i32 = 2;
    /// The rows' spell (AutoDraw 2), talent (AutoDraw 1) and talent with AutoDraw 0.
    const SPELL_SHEATHES: i32 = 10_003;
    const TALENT_DRAWS: i32 = 3;
    const TALENT_ASKS_NOTHING: i32 = 5;

    /// A hero holding an item of `base` in `slot`.
    fn holding(base: i32, slot: i32) -> (World, u32) {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        let item = world.add(ObjectType::Item, "w", "w", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: base,
            stack: 1,
            ..Default::default()
        }));
        world.get_mut(hero).unwrap().equipped.insert(slot, item);
        (world, hero)
    }

    /// A staff in the main hand (`Type` 5, 0x00742F6E) and a spell (`AbilityType` 2, 0x00742F99) give 1 (0x00742FA0), which
    /// draws, though the spell's AutoDraw (2) would sheathe.
    #[test]
    fn get_ability_auto_draw_0x00742f20_a_staff_draws_for_a_spell_whatever_its_row() {
        let (world, hero) = holding(STAFF_BASE, crate::game::items::SLOT_MAIN);
        assert_eq!(ability_stance(&world, &StanceRows, hero, SPELL_SHEATHES), Some(true));
    }

    /// A staff in the main hand and an ability of another type give 0 (0x00742F9E falls to 0x00742FC6 with local_8 still 0),
    /// which leaves the weapons as they are, though the talent's AutoDraw (1) would draw.
    #[test]
    fn get_ability_auto_draw_0x00742f20_a_staff_asks_nothing_for_another_type() {
        let (world, hero) = holding(STAFF_BASE, crate::game::items::SLOT_MAIN);
        assert_eq!(ability_stance(&world, &StanceRows, hero, TALENT_DRAWS), None);
        assert_eq!(ability_stance(&world, &StanceRows, hero, TALENT_ASKS_NOTHING), None);
    }

    /// Any other main hand takes the row's AutoDraw (0x00742FAB-0x00742FC6): 1 draws, 2 sheathes, 0 asks nothing.
    #[test]
    fn get_ability_auto_draw_0x00742f20_another_main_hand_takes_the_rows_auto_draw() {
        let (world, hero) = holding(SWORD_BASE, crate::game::items::SLOT_MAIN);
        assert_eq!(ability_stance(&world, &StanceRows, hero, TALENT_DRAWS), Some(true));
        assert_eq!(ability_stance(&world, &StanceRows, hero, SPELL_SHEATHES), Some(false));
        assert_eq!(ability_stance(&world, &StanceRows, hero, TALENT_ASKS_NOTHING), None);
    }

    /// An empty main hand skips the type's read (0x00742F4D), its type 0 (local_4 cleared at 0x00742F34): the row's
    /// AutoDraw, a spell's too.
    #[test]
    fn get_ability_auto_draw_0x00742f20_an_empty_main_hand_takes_the_rows_auto_draw() {
        let mut world = World::default();
        let hero = creature(&mut world, 0, "hero");
        assert_eq!(ability_stance(&world, &StanceRows, hero, SPELL_SHEATHES), Some(false));
        assert_eq!(ability_stance(&world, &StanceRows, hero, TALENT_DRAWS), Some(true));
    }

    /// Only the main hand is asked (`ItemIn(0)`, 0x00742F41-0x00742F46): a staff in the off hand leaves the spell to its row.
    #[test]
    fn get_ability_auto_draw_0x00742f20_a_staff_in_the_off_hand_is_not_asked() {
        let (world, hero) = holding(STAFF_BASE, crate::game::items::SLOT_OFFHAND);
        assert_eq!(ability_stance(&world, &StanceRows, hero, SPELL_SHEATHES), Some(false));
        assert_eq!(ability_stance(&world, &StanceRows, hero, TALENT_DRAWS), Some(true));
    }

    /// An ability with no AutoDraw in its row gives 0 (local_8 cleared at 0x00742F2D), asking nothing of the weapons.
    #[test]
    fn get_ability_auto_draw_0x00742f20_no_auto_draw_asks_nothing() {
        let (world, hero) = holding(SWORD_BASE, crate::game::items::SLOT_MAIN);
        assert_eq!(ability_stance(&world, &StanceRows, hero, 999), None);
    }
}

#[cfg(test)]
mod item_tests {
    use crate::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_OBJECT, SET_LOCAL_OBJECT};
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::tests::check_with;
    use super::*;
    use crate::game::items::ItemData;
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::state::object::ObjectType;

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
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        let item = world.add(
            ObjectType::Item,
            "gen_im_cns_pot_hlt_01",
            "poultice",
            OBJECT_INVALID,
            Vec3::ZERO,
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
        point: Option<Vec3>,
    ) -> Result<i32, String> {
        let mut f = Functions::new(world);
        f.data = Some(&ItemRows);
        use_item(&mut f, caster, item, None, ability, point)
    }

    /// `ability_pending` of the poultice by `hero` from `item`, its script keeping the event as "e" and answering success where
    /// `allow`, else 0.
    fn item_pending(world: &mut World, hero: u32, item: u32, allow: bool) -> Result<(), i32> {
        use crate::scripting::commands::names::{SET_COMMAND_RESULT, SET_LOCAL_EVENT};
        world.get_mut(hero).unwrap().script = "hero_core".into();
        let result = if allow { RESULT_SUCCESS } else { 0 };
        let script = Arc::new(Script::assemble(
            "hero_core",
            vec![
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Const(Value::String("e".into())),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_EVENT,
                    args: 3,
                },
                Op::Const(Value::Int(result)),
                Op::SelfObject,
                Op::Action {
                    command: SET_COMMAND_RESULT,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut scripts = Table(HashMap::from([("hero_core".to_owned(), script)]));
        let mut f = Functions::new(world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&ItemRows);
        ability_pending(&mut f, hero, POULTICE, hero, item, Vec3::ZERO)
    }

    fn reservations(world: &World, item: u32) -> Vec<u32> {
        world.get(item).unwrap().item.as_ref().unwrap().reservations.clone()
    }

    /// `UseAbilityPending` (0x007A83F0): an item ability's event carries the item as object 2 (`SetItemObjectForAbility`
    /// 0x006A0DA0: AbilityType 4 sets it, `SetObject(2, item)` at 0x006A0DC2).
    #[test]
    fn use_ability_pending_0x007a83f0_an_item_abilitys_object_2_is_its_item() {
        let (mut world, hero, item) = scene(3);
        assert_eq!(item_pending(&mut world, hero, item, true), Ok(()));
        let event = world.get(hero).unwrap().locals.events.get("e").cloned().unwrap();
        assert_eq!(event.objects, [hero, hero, item]);
    }

    /// `UseAbilityPending` (0x007A83F0): the caster's own item is reserved for it (`AddReservationIfAbsent` 0x007A83C0 at
    /// 0x007A8640), once however often it is asked.
    #[test]
    fn use_ability_pending_0x007a83f0_reserves_the_casters_own_item_once() {
        let (mut world, hero, item) = scene(3);
        assert_eq!(item_pending(&mut world, hero, item, true), Ok(()));
        assert_eq!(item_pending(&mut world, hero, item, true), Ok(()));
        assert_eq!(reservations(&world, item), [hero]);
    }

    /// `UseAbilityPending` (0x007A83F0): an item held by another, neither the caster nor the party (+0x448 at 0x007A85BD, the
    /// `JNZ` at 0x007A85EC), fails the step with -1 though the scripts allowed it, and nothing is reserved.
    #[test]
    fn use_ability_pending_0x007a83f0_an_item_not_the_casters_nor_the_partys_fails() {
        let (mut world, hero, item) = scene(3);
        let other = world.add(ObjectType::Creature, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(item).unwrap().item.as_mut().unwrap().owner = other;
        assert_eq!(item_pending(&mut world, hero, item, true), Err(FAILED));
        assert!(reservations(&world, item).is_empty());
    }

    /// `UseAbilityPending` (0x007A83F0): the party's item is used by a caster active in the party (`IsActivePartyMember`
    /// 0x006A2CE0 at 0x007A85F4), and refused (-1) to one that is not (the `JZ` at 0x007A85FB).
    #[test]
    fn use_ability_pending_0x007a83f0_a_party_item_needs_an_active_party_member() {
        for (state, answer) in [(crate::game::party::membership::ACTIVE, Ok(())), (0, Err(FAILED))] {
            let (mut world, hero, item) = scene(3);
            let party = world.party();
            world.get_mut(item).unwrap().item.as_mut().unwrap().owner = party;
            world.get_mut(hero).unwrap().state.insert("follower_state", state);
            assert_eq!(
                item_pending(&mut world, hero, item, true),
                answer,
                "follower state {state}"
            );
        }
    }

    /// `UseAbilityPending` (0x007A83F0): a stack whose reservations already fill it (`GetReservationCount` 0x006A9600 not below
    /// the stack, `JL` at 0x007A861B) fails (-1) unless the caster holds one of them (`HasReservation` 0x006AE360 at 0x007A8628).
    #[test]
    fn use_ability_pending_0x007a83f0_a_stack_reserved_in_full_fails_unless_the_caster_holds_one() {
        let (mut world, hero, item) = scene(1);
        let other = world.add(ObjectType::Creature, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(item).unwrap().item.as_mut().unwrap().reservations = vec![other];
        assert_eq!(item_pending(&mut world, hero, item, true), Err(FAILED));
        assert_eq!(reservations(&world, item), [other]);
        let (mut world, hero, item) = scene(1);
        world.get_mut(item).unwrap().item.as_mut().unwrap().reservations = vec![hero];
        assert_eq!(item_pending(&mut world, hero, item, true), Ok(()));
        assert_eq!(reservations(&world, item), [hero]);
    }

    /// `UseAbilityPending` (0x007A83F0) reserves the item before it reads the answer (0x007A8640, then 0x007A8649): a use the
    /// scripts refuse fails (-1) and still holds its reservation, which the use's end lets go.
    #[test]
    fn use_ability_pending_0x007a83f0_a_refused_use_still_holds_the_reservation() {
        let (mut world, hero, item) = scene(3);
        assert_eq!(item_pending(&mut world, hero, item, false), Err(FAILED));
        assert_eq!(reservations(&world, item), [hero]);
    }

    /// `UseAbilityPending` (0x007A83F0): an item ability whose item is gone (`GetItemById` null, `JZ` at 0x007A85B7) reserves
    /// nothing and goes on to the answer.
    #[test]
    fn use_ability_pending_0x007a83f0_an_item_gone_skips_the_reservation() {
        let (mut world, hero, item) = scene(3);
        let gone = item + 1000;
        assert!(world.get(gone).is_none());
        assert_eq!(item_pending(&mut world, hero, gone, true), Ok(()));
        assert_eq!(item_pending(&mut world, hero, gone, false), Err(FAILED));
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
        let other = world.add(ObjectType::Creature, "other", "other", world.module(), Vec3::ZERO);
        assert_eq!(item_for_use(&world, other, POULTICE, "", item), Some(item));
        assert_eq!(item_for_use(&world, other, POULTICE, "", hero), None, "not an item");
        assert_eq!(item_for_use(&world, other, POULTICE, "", OBJECT_INVALID), None);
    }

    /// Another item like the scene's, tagged `tag` with `ability`, put at the end of the hero's backpack.
    fn another(world: &mut World, hero: u32, like: u32, tag: &str, ability: i32) -> u32 {
        let mut data = world.get(like).unwrap().item.clone().unwrap();
        data.ability = ability;
        let item = world.add(ObjectType::Item, tag, "item", OBJECT_INVALID, Vec3::ZERO);
        world.get_mut(item).unwrap().item = Some(data);
        world.get_mut(hero).unwrap().inventory.push(item);
        item
    }

    /// `RaiseAbilityImpact` (0x006AF5D0-0x006AF608): an item ability's impact takes the creature's reservation off its
    /// item, another's stays; another ability's impact touches no item's reservations.
    #[test]
    fn an_item_abilitys_impact_releases_the_creatures_reservation() {
        let (mut world, hero, item) = scene(1);
        let other = world.add(ObjectType::Creature, "other", "other", world.module(), Vec3::ZERO);
        let reserve = |world: &mut World| {
            world.get_mut(item).unwrap().item.as_mut().unwrap().reservations = vec![hero, other];
        };
        let record = |ability| CastRecord {
            ability,
            item,
            ..CastRecord::RESET
        };
        reserve(&mut world);
        world.get_mut(hero).unwrap().creature.cast = record(POULTICE + 1);
        assert!(animation_impact(&mut world, Some(&ItemRows), hero, ""));
        assert_eq!(
            world.get(item).unwrap().item.as_ref().unwrap().reservations,
            [hero, other]
        );
        world.get_mut(hero).unwrap().creature.cast = record(POULTICE);
        assert!(animation_impact(&mut world, Some(&ItemRows), hero, ""));
        assert_eq!(world.get(item).unwrap().item.as_ref().unwrap().reservations, [other]);
    }

    /// 0x006A645A: an empty tag answers the first item of the ability in the backpack's order, whatever its tag.
    #[test]
    fn find_ability_item_with_no_tag_answers_the_first_of_the_ability() {
        let (mut world, hero, first) = scene(1);
        another(&mut world, hero, first, "second", POULTICE);
        assert_eq!(find_ability_item(&world, hero, POULTICE, "", false), Some(first));
    }

    /// 0x006A6463: a tag equal but for case picks its item over an earlier item of the ability.
    #[test]
    fn find_ability_item_prefers_the_tag_match_ignoring_case() {
        let (mut world, hero, first) = scene(1);
        let tagged = another(&mut world, hero, first, "Second_Pot", POULTICE);
        assert_eq!(
            find_ability_item(&world, hero, POULTICE, "SECOND_pot", false),
            Some(tagged)
        );
    }

    /// 0x006A646C-0x006A6473 and 0x006A6489: no tag match, flag clear: the first item of the ability, not a later one.
    #[test]
    fn find_ability_item_falls_back_to_the_first_of_the_ability() {
        let (mut world, hero, first) = scene(1);
        another(&mut world, hero, first, "second", POULTICE);
        assert_eq!(find_ability_item(&world, hero, POULTICE, "none", false), Some(first));
    }

    /// 0x006A6487: no tag match with the flag set answers nothing, though items of the ability are held.
    #[test]
    fn find_ability_item_with_the_flag_set_has_no_fallback() {
        let (mut world, hero, first) = scene(1);
        another(&mut world, hero, first, "second", POULTICE);
        assert_eq!(find_ability_item(&world, hero, POULTICE, "none", true), None);
    }

    /// The early returns (0x006A645A, 0x006A646A) come before the flag's test: an exact match is answered with it set.
    #[test]
    fn find_ability_item_with_the_flag_set_still_answers_a_match() {
        let (mut world, hero, first) = scene(1);
        let tagged = another(&mut world, hero, first, "second", POULTICE);
        assert_eq!(find_ability_item(&world, hero, POULTICE, "second", true), Some(tagged));
        assert_eq!(find_ability_item(&world, hero, POULTICE, "", true), Some(first));
    }

    /// 0x006A6450: an item of another ability is neither a match nor the fallback, though its tag matches.
    #[test]
    fn find_ability_item_skips_items_of_another_ability() {
        let (mut world, hero, first) = scene(1);
        world.get_mut(hero).unwrap().inventory.clear();
        let other = another(&mut world, hero, first, "other", POULTICE + 1);
        assert_eq!(find_ability_item(&world, hero, POULTICE, "other", false), None);
        assert_eq!(find_ability_item(&world, hero, POULTICE, "", false), None);
        assert_eq!(find_ability_item(&world, hero, POULTICE + 1, "", false), Some(other));
    }

    /// 0x006A6411-0x006A641B: only the inventory's backpack is searched; an equipped item of the ability is not found.
    #[test]
    fn find_ability_item_does_not_search_worn_items() {
        let (mut world, hero, item) = scene(1);
        let o = world.get_mut(hero).unwrap();
        o.inventory.clear();
        o.equipped.insert(crate::game::items::SLOT_MAIN, item);
        assert_eq!(find_ability_item(&world, hero, POULTICE, "", false), None);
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
        o.creature.cooldowns.insert(
            (POULTICE, "other_potion".into()),
            crate::game::combat::Cooldown {
                end: 40.0,
                duration: 30.0,
            },
        );
        assert!(check_with(&mut world, &ItemRows, hero, POULTICE).is_ok());
        let o = world.get_mut(hero).unwrap();
        o.creature.cooldowns.insert(
            (POULTICE, "gen_im_cns_pot_hlt_01".into()),
            crate::game::combat::Cooldown {
                end: 40.0,
                duration: 30.0,
            },
        );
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
        assert_eq!(cast_start(&mut f, hero, POULTICE, hero, item), Ok(()));
        assert_eq!(objects(&world), [hero, item, hero]);
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&ItemRows);
        let record = CastRecord {
            ability: POULTICE,
            target: hero,
            item,
            ..CastRecord::RESET
        };
        projectile_launched(&mut f, hero, Some(&record));
        assert_eq!(objects(&world), [hero, u32::MAX, u32::MAX]);
        world.now = 1.0;
        world.get_mut(hero).unwrap().creature.cast = record;
        let mut f = Functions::new(&mut world);
        f.data = Some(&ItemRows);
        cast_impact(&mut f, hero);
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
        let other = world.add(ObjectType::Creature, "other", "other", world.module(), Vec3::ZERO);
        let why = use_with(&mut world, other, item, None, None).unwrap_err();
        assert!(why.contains("no source"), "{why}");
        world.get_mut(item).unwrap().item.as_mut().unwrap().ability = -1;
        let why = use_with(&mut world, hero, item, None, None).unwrap_err();
        assert!(why.contains("no ability"), "{why}");
        // An ability given is checked as any.
        assert!(use_with(&mut world, hero, item, Some(POULTICE), None).is_ok());
        // At a point with no target: target -1, which an ability without the ground bit does not take.
        let why = use_with(&mut world, hero, item, Some(POULTICE), Some(Vec3::new(1.0, 2.0, 0.0))).unwrap_err();
        assert!(why.contains("not valid"), "{why}");
    }

    /// A hero holding the poultice's item instance (tag `gen_im_cns_pot_hlt_01`), without party data.
    fn gui_info_scene() -> (World, u32, u32) {
        let (mut world, hero, item) = scene(1);
        world.party_state.item_abilities.insert(
            hero,
            vec![crate::game::party::item_abilities::ItemInstance {
                ability: POULTICE,
                tag: "gen_im_cns_pot_hlt_01".into(),
                item,
            }],
        );
        (world, hero, item)
    }

    /// `GetAbilityGuiInfo` (0x00719A70): a creature whose stats have no party data (+0x1B4 null, 0x00719A78) gets none
    /// (0x00719A7F), FindInstance not asked, though it holds an instance of that ability and tag.
    #[test]
    fn gui_info_is_none_without_party_data() {
        let (world, hero, _) = gui_info_scene();
        let data: Option<&dyn Data> = Some(&ItemRows);
        assert_eq!(
            get_ability_gui_info(&world, data, hero, POULTICE, "gen_im_cns_pot_hlt_01"),
            None
        );
        assert_eq!(get_ability_gui_info(&world, data, hero, POULTICE, ""), None);
    }

    /// `GetAbilityGuiInfo` (0x00719A70): with party data, what `FindInstance` (0x0062AF90, the JMP at 0x00719A7A) finds
    /// for the ability and tag: an item ability's instance of that tag, given by its SourceItem; the tag compared without
    /// case, and an empty tag taking the ability's first.
    #[test]
    fn gui_info_with_party_data_is_find_instances_item_for_the_tag() {
        let (mut world, hero, item) = gui_info_scene();
        let data: Option<&dyn Data> = Some(&ItemRows);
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
            get_ability_gui_info(&world, data, hero, POULTICE, ""),
            Some(item),
            "no tag"
        );
    }

    /// `GetAbilityGuiInfo` (0x00719A70): with party data, none where `FindInstance` finds none: a tag no instance of the
    /// ability has, or an ability with no AbilityType (0x0062AF9C).
    #[test]
    fn gui_info_with_party_data_is_none_where_find_instance_finds_none() {
        let (mut world, hero, _) = gui_info_scene();
        let data: Option<&dyn Data> = Some(&ItemRows);
        world.interface.quickbars.entry(hero).or_default();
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

    /// The multiplier is stored as a float before the cost multiplies it (`FSTP float` at 0x0071D061): fatigue 7 makes
    /// 1.0699999...4 in doubles, the float 8975811 / 2^23, and 5 times that is 11219764 / 2^21 (5.3500004), where the
    /// unrounded multiplier would give 11219763 / 2^21 (5.3499999).
    #[test]
    fn the_multiplier_is_a_float_before_the_cost_multiplies_it() {
        assert_eq!(engine_cost(5.0, 7.0), 11_219_764.0 / 2_097_152.0);
    }
}

/// The use of an ability, its contracts: whether a creature may use it (`CCCreatureStats::CanUseAbility` 0x0071CE90, with
/// `HasAbilitySource` 0x0071C0A0, `CreatureAbilities::CanUseItem` 0x0062AA80 and the use conditions
/// `ForScript_CanUseConditionedAbility` 0x0071C310), what the command's builder makes of the use (`Commands::UseAbilityStart`
/// 0x00743F50), its conjure (`CSSubActionHandler::Conjure` 0x007A66A0) and its use (`CSSubActionHandler::UseAbility`
/// 0x007A7440), and the engine event a save can hold for a creature (`CCCreature::EventHandler` 0x006A25C0).
#[cfg(test)]
mod abilities_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_OBJECT, HAS_ABILITY, REMOVE_ABILITY, SET_LOCAL_OBJECT, UNEQUIP_ITEM,
    };
    use std::sync::Arc;

    use crate::game::combat::ability::AbilityRow;
    use crate::game::combat::ability::NOT_A_CREATURE;
    use crate::game::combat::ability::REASON_CASTING;
    use crate::game::combat::ability::REASON_DISABLED;
    use crate::game::combat::ability::REASON_NO_ITEM;
    use crate::game::combat::ability::REASON_NO_MANA;
    use crate::game::combat::ability::Refusal;
    use crate::game::combat::ability::UseMoves;
    use crate::game::combat::ability::approach_kind;
    use crate::game::combat::ability::can_use_ability;
    use crate::game::combat::ability::cast_impact;
    use crate::game::combat::ability::cast_start;
    use crate::game::combat::ability::check_use_why;
    use crate::game::combat::ability::conjure_disabled;
    use crate::game::combat::ability::conjure_effect_ms;
    use crate::game::combat::ability::conjure_first_run;
    use crate::game::combat::ability::conjure_seconds;
    use crate::game::combat::ability::conjure_speed;
    use crate::game::combat::ability::target_valid;
    use crate::game::combat::ability::turn_kind;
    use crate::game::combat::ability::use_moves;
    use crate::game::combat::ability::use_target;
    use crate::game::commands::SUBACTION_APPROACH_MELEE;
    use crate::game::commands::SUBACTION_APPROACH_OBJECT;
    use crate::game::commands::SUBACTION_APPROACH_POINT;
    use crate::game::commands::SUBACTION_TURN_OBJECT;
    use crate::game::commands::SUBACTION_TURN_POINT;
    use crate::game::effects::EffectData;
    use crate::game::effects::add_conjure_effect;
    use crate::game::effects::remove_visual_effects;
    use crate::game::effects::start_held_visual_effect;
    use crate::game::items::ItemData;
    use crate::game::items::ItemTemplate;
    use crate::game::items::saved::Holding;
    use crate::game::items::saved::SavedItem;
    use crate::game::items::saved::restore_item;
    use crate::game::party::item_abilities::ItemInstance;
    use crate::game::party::item_abilities::has_ability_source;
    use crate::game::party::membership::set_follower_state;
    use crate::scripting::commands::Functions;
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;

    /// A spell (type 2, hostile or ground, Range 1, a conjure of anim row 40 and its visual 12), an item ability (type 4), a
    /// talent asking melee and shield, one asking shield and two-handed, one asking ranged, dual, the appearance group, the
    /// class or the mode, and one costing 50; apr_base appearances 5 (`DefaultEffectFlags` 1), 6 (2) and 7 (group 2); bitm_base
    /// 2 a sword (Type 2), 3 a shield, 5 a staff, 6 a bow, 7 a two-handed sword (`EquippableSlots` 1).
    struct Rows;

    const SPELL: i32 = 10;
    const ITEM: i32 = 20;
    const MELEE_SHIELD: i32 = 30;
    const SHIELD_TWO_HANDED: i32 = 31;
    const RANGED: i32 = 32;
    const DUAL: i32 = 33;
    const GROUP: i32 = 34;
    const WARRIOR_ONLY: i32 = 35;
    const MODE: i32 = 36;
    const COSTLY: i32 = 37;
    const SUSTAINED: i32 = 38;
    /// An ability with no type or conditions in the rows, costing 5.
    const COSTS_FIVE: i32 = 39;

    impl Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (1, "AbilityType", SPELL) => Some(2),
                (1, "AbilityType", ITEM) => Some(4),
                (1, "AbilityType", 30..=38) => Some(1),
                (1, "TargetType", SPELL | ITEM) => Some(0x24),
                (1, "TargetType", 30..=38) => Some(4),
                (1, "Range", SPELL) => Some(1),
                (1, "Range", _) => Some(0),
                (1, "ConjureAnim", SPELL) => Some(40),
                (1, "ConjureVFX", SPELL) => Some(12),
                (1, "Conditions", MELEE_SHIELD) => Some(0x1 | 0x2),
                (1, "Conditions", SHIELD_TWO_HANDED) => Some(0x2 | 0x80),
                (1, "Conditions", RANGED) => Some(0x4),
                (1, "Conditions", DUAL) => Some(0x40),
                (1, "Conditions", GROUP) => Some(0x100),
                (1, "Condition_AppGroup", GROUP) => Some(2),
                (1, "Conditions", WARRIOR_ONLY) => Some(0x800),
                (1, "Conditions", MODE) => Some(0x10),
                (1, "Condition_Mode", MODE) => Some(SUSTAINED),
                (2, "DefaultEffectFlags", 5) => Some(1),
                (2, "DefaultEffectFlags", 6) => Some(2),
                (2, "AppearanceRestrictionGroup", 7) => Some(2),
                (3, "BUsesMana", 2) => Some(1),
                (6, "Type", 2 | 7) => Some(2),
                (6, "Type", 3) => Some(3),
                (6, "Type", 5) => Some(5),
                (6, "Type", 6) => Some(6),
                (6, "EquippableSlots", 7) => Some(1),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (1, "Cost", COSTLY) => Some(50.0),
                (1, "Cost", COSTS_FIVE) => Some(5.0),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// properties.gda's value kinds: BASE (the class, property 27) and CURRENT (mana, property 8).
    const BASE: i32 = 2;
    const CURRENT: i32 = 3;

    /// A creature in `area`, alive (health 10).
    fn creature(w: &mut World, area: u32) -> u32 {
        let c = crate::test_support::creature(w, area, 0, Vec3::ZERO);
        crate::test_support::set_health(w, c, 10.0);
        c
    }

    /// The level's sight rays: clear only for a ray that ignores `ignore` and ends at `end`.
    struct SightOf {
        ignore: u32,
        end: Vec3,
    }

    impl Data for SightOf {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn attack_line_of_sight(&self, _: Vec3, _: Vec3, ignore: u32, end: Vec3, _: u32) -> Option<bool> {
            Some(ignore == self.ignore && end == self.end)
        }
    }

    /// `QueueAimFireIfSeen` (0x007A4DD0) with a target object asks `Combat::LineOfSight(caster, target, target's id, 0)`
    /// (0x007A4E0E..0x007A4E1A): the ray ends at the target and ignores it; seen, the aim steps are queued, blocked, none.
    #[test]
    fn with_a_target_the_aim_is_queued_only_where_the_target_is_seen() {
        let (mut w, area) = world();
        let me = creature(&mut w, area);
        let foe = creature(&mut w, area);
        w.get_mut(foe).unwrap().position = Vec3::new(4.0, 0.0, 0.0);
        let point = Vec3::new(0.0, 9.0, 0.0);
        let end = crate::game::combat::attack::line_of_sight::attack_sight_ray(&Functions::new(&mut w), me, foe)
            .unwrap()
            .end;
        let clear = SightOf { ignore: foe, end };
        let blocked = SightOf {
            ignore: foe,
            end: point,
        };
        let mut f = Functions::new(&mut w);
        f.data = Some(&clear);
        assert!(crate::game::combat::ability::queue_aim_fire_if_seen(&f, me, foe, point));
        f.data = Some(&blocked);
        assert!(
            !crate::game::combat::ability::queue_aim_fire_if_seen(&f, me, foe, point),
            "the point is not what a target's sight asks"
        );
    }

    /// With no target object, `Combat::LineOfSightToPoint(caster, point, -1)` (0x007A4E24..0x007A4E28): the ray to the point
    /// ignores nothing; seen, the aim steps are queued, blocked, none.
    #[test]
    fn with_no_target_the_aim_is_queued_only_where_the_point_is_seen() {
        let (mut w, area) = world();
        let me = creature(&mut w, area);
        let point = Vec3::new(0.0, 9.0, 0.0);
        let end = crate::game::combat::attack::line_of_sight::point_sight_ray(&w, me, point)
            .unwrap()
            .end;
        let clear = SightOf {
            ignore: crate::game::combat::attack::line_of_sight::NO_IGNORE,
            end,
        };
        let blocked = SightOf {
            ignore: crate::game::combat::attack::line_of_sight::NO_IGNORE,
            end: Vec3::new(1.0, 1.0, 1.0),
        };
        let mut f = Functions::new(&mut w);
        f.data = Some(&clear);
        assert!(crate::game::combat::ability::queue_aim_fire_if_seen(
            &f,
            me,
            OBJECT_INVALID,
            point
        ));
        f.data = Some(&blocked);
        assert!(!crate::game::combat::ability::queue_aim_fire_if_seen(
            &f,
            me,
            OBJECT_INVALID,
            point
        ));
    }

    /// An item of `base` with `ability`, tagged `tag`, owned by `owner`, worn in `slot` where one is given.
    fn item(w: &mut World, owner: u32, base: i32, ability: i32, tag: &str, slot: Option<i32>) -> u32 {
        let i = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: base,
            stack: 1,
            ..Default::default()
        });
        data.ability = ability;
        data.owner = owner;
        w.get_mut(i).unwrap().item = Some(data);
        if let Some(slot) = slot {
            w.get_mut(owner).unwrap().equipped.insert(slot, i);
        }
        i
    }

    /// An effect on `o` whose flags are `flags`.
    fn flags(w: &mut World, o: u32, flags: i32) {
        w.get_mut(o).unwrap().effects.push(EffectData {
            kind: 1000,
            flags,
            ..Default::default()
        });
    }

    /// `CanUseAbility` as the quickbar and the order ask it: the reason left written, or the refusal.
    fn can_use(w: &mut World, caster: u32, ability: i32, tag: &str) -> Result<Option<i32>, Refusal> {
        let mut f = Functions::new(w);
        f.data = Some(&Rows);
        can_use_ability(&mut f, caster, ability, tag, None)
    }

    fn reason(r: Result<Option<i32>, Refusal>) -> Result<Option<i32>, Option<i32>> {
        r.map_err(|r| r.reason)
    }

    /// `CanUseAbility` (0x0071CE90) asks no creature whether it has a non-item ability: type != 4 jumps to the modal test
    /// (0x0071CEF9), so a script's UseAbility or a slot of an ability the creature lacks is not refused for that. Ability 0
    /// is refused with nothing written (0x0071CED6).
    #[test]
    fn can_use_ability_0x0071ce90_does_not_ask_for_a_non_item_ability_had() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        assert!(!w.get(c).unwrap().abilities.contains(&SPELL));
        assert_eq!(reason(can_use(&mut w, c, SPELL, "")), Ok(None));
        assert_eq!(reason(can_use(&mut w, c, 0, "")), Err(None));
    }

    /// An ability with no abi_base row is of type 0 (`GetAbilityType` answers 0, read at 0x0071CEDB) and costs 0: it passes,
    /// and the type-0 bit of the disable test (`(4 << 0 | 0x80) & flags`, 0x0071CFC3) is `EFFECT_FLAG_DISABLE_COMBAT`, 4.
    #[test]
    fn can_use_ability_0x0071ce90_an_ability_without_a_row_is_type_0() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        assert_eq!(reason(can_use(&mut w, c, 999, "")), Ok(None));
        flags(&mut w, c, crate::game::effects::FLAG_DISABLE_COMBAT);
        assert_eq!(reason(can_use(&mut w, c, 999, "")), Err(Some(REASON_DISABLED)));
        // A spell's bit is not combat's.
        assert_eq!(reason(can_use(&mut w, c, SPELL, "")), Ok(None));
    }

    /// A creature with no party data asks its own ability list for an item ability (`HasAbilitySource` 0x0071C0A0: partyData
    /// null at 0x0071C0A8, `HasAbility` at 0x0071C0B8), the tag not asked, and no item test follows (0x0071CF4C): it uses an
    /// item ability it has without holding the item (0x0071CF19), and is refused one it lacks, "You no longer have this item"
    /// (0x0071CF20).
    #[test]
    fn has_ability_source_0x0071c0a0_outside_the_party_is_the_creatures_own_list() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        assert!(!has_ability_source(&w, c, ITEM, "", None));
        assert_eq!(reason(can_use(&mut w, c, ITEM, "")), Err(Some(REASON_NO_ITEM)));
        w.get_mut(c).unwrap().abilities.add_ability(ITEM);
        assert!(has_ability_source(&w, c, ITEM, "any_tag", None));
        assert_eq!(reason(can_use(&mut w, c, ITEM, "any_tag")), Ok(None));
    }

    /// A pool member (party data at +0x1B4, 0x0071C0A8) asks its item-ability instances: one holding an item is a source even
    /// where its own ability list lacks the ability.
    #[test]
    fn has_ability_source_0x0071c0a0_an_instance_holding_an_item_is_a_source_whatever_the_list() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        set_follower_state(&mut w, c, 1);
        w.get_mut(c).unwrap().abilities.remove(&ITEM);
        let instance = ItemInstance {
            ability: ITEM,
            tag: "gen_im_potion".into(),
            item: 5,
        };
        w.party_state.item_abilities.insert(c, vec![instance]);
        // `HasItemAbilitySource` 0x0062AA20: the instance's item is not −1 (0x0062AA55), the creature's own list not asked.
        assert!(has_ability_source(&w, c, ITEM, "gen_im_potion", None));
    }

    /// `HasItemAbilitySource` 0x0062AA20 for a pool member asked for an item: the instance's item must be that one (0x0062AA6A);
    /// asked for none (−1, 0x0062AA61), any item it holds will do.
    #[test]
    fn has_ability_source_0x0071c0a0_a_given_item_must_be_the_instances() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        set_follower_state(&mut w, c, 1);
        let instance = ItemInstance {
            ability: ITEM,
            tag: "gen_im_potion".into(),
            item: 5,
        };
        w.party_state.item_abilities.insert(c, vec![instance]);
        assert!(has_ability_source(&w, c, ITEM, "gen_im_potion", Some(5)));
        assert!(!has_ability_source(&w, c, ITEM, "gen_im_potion", Some(6)));
        assert!(has_ability_source(&w, c, ITEM, "gen_im_potion", None));
    }

    /// A pool member with no instance for the ability and tag has no source (`FindInList` finds none, 0x0062AA46), even with
    /// the ability in its own list and an instance under another tag or of another ability.
    #[test]
    fn has_ability_source_0x0071c0a0_no_instance_for_the_ability_and_tag_is_no_source() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        set_follower_state(&mut w, c, 1);
        w.get_mut(c).unwrap().abilities.add_ability(ITEM);
        let instance = ItemInstance {
            ability: ITEM,
            tag: "potion_a".into(),
            item: 5,
        };
        w.party_state.item_abilities.insert(c, vec![instance]);
        assert!(!has_ability_source(&w, c, ITEM, "potion_b", None));
        assert!(!has_ability_source(&w, c, ITEM + 1, "potion_a", None));
    }

    /// A creature without party data is asked neither the tag nor the item (`HasAbility(ability, 0)` at 0x0071C0B8): any
    /// item id answers as none does, its own list deciding.
    #[test]
    fn has_ability_source_0x0071c0a0_outside_the_party_the_item_is_not_asked() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        assert!(!has_ability_source(&w, c, ITEM, "t", Some(5)));
        w.get_mut(c).unwrap().abilities.add_ability(ITEM);
        assert!(has_ability_source(&w, c, ITEM, "t", Some(5)));
        assert!(has_ability_source(&w, c, ITEM, "t", Some(6)));
    }

    /// A pool member asks its item-ability instances: one whose item is −1 is no source (`HasItemAbilitySource` 0x0062AA20, the
    /// test at 0x0071C0AA's callee), whatever its own ability list holds.
    #[test]
    fn has_ability_source_0x0071c0a0_an_instance_with_no_item_is_no_source() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        set_follower_state(&mut w, c, 1);
        assert!(crate::game::party::membership::in_pool(&w, c));
        w.get_mut(c).unwrap().abilities.add_ability(ITEM);
        let instance = ItemInstance {
            ability: ITEM,
            tag: "gen_im_potion".into(),
            item: OBJECT_INVALID,
        };
        w.party_state.item_abilities.insert(c, vec![instance]);
        assert!(!has_ability_source(&w, c, ITEM, "gen_im_potion", None));
        assert_eq!(
            reason(can_use(&mut w, c, ITEM, "gen_im_potion")),
            Err(Some(REASON_NO_ITEM))
        );
    }

    /// For a creature with party data, an item ability's source must also be usable: the instance for the ability and tag
    /// (`FindInList`, 0x0062AAB1), its item there (`GetItemById`, 0x0062AACC) and `ForScript_CanUseItem` on it (returned at
    /// 0x0062AAD1), else refused with reason 0 (0x0071CF58 after 0x0071CF5F): a damaged item, or an instance whose item is gone.
    #[test]
    fn party_can_use_item_0x0062aa80_refuses_an_item_the_creature_may_not_use() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        set_follower_state(&mut w, c, 1);
        let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
        let instance = ItemInstance {
            ability: ITEM,
            tag: "gen_im_potion".into(),
            item: potion,
        };
        w.party_state.item_abilities.insert(c, vec![instance]);
        assert_eq!(reason(can_use(&mut w, c, ITEM, "gen_im_potion")), Ok(None));
        // Another tag has no instance: no source.
        assert_eq!(reason(can_use(&mut w, c, ITEM, "other")), Err(Some(REASON_NO_ITEM)));
        w.get_mut(potion).unwrap().item.as_mut().unwrap().damaged = true;
        assert_eq!(reason(can_use(&mut w, c, ITEM, "gen_im_potion")), Err(Some(0)));
        w.destroy(potion);
        w.party_state.item_abilities.insert(
            c,
            vec![ItemInstance {
                ability: ITEM,
                tag: "gen_im_potion".into(),
                item: potion,
            }],
        );
        assert_eq!(reason(can_use(&mut w, c, ITEM, "gen_im_potion")), Err(Some(0)));
    }

    /// The instances asked are the creature's own (`GetInstanceList(4)` of its party data, 0x0062AA96): another pool member's
    /// instance and a usable item of the ability in the pack give a creature with none no use of it.
    #[test]
    fn party_can_use_item_0x0062aa80_another_members_instance_does_not_count() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let d = creature(&mut w, area);
        set_follower_state(&mut w, c, 1);
        set_follower_state(&mut w, d, 1);
        let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
        w.party_state.item_abilities.insert(
            d,
            vec![ItemInstance {
                ability: ITEM,
                tag: "gen_im_potion".into(),
                item: potion,
            }],
        );
        assert_eq!(reason(can_use(&mut w, d, ITEM, "gen_im_potion")), Ok(None));
        assert_eq!(
            reason(can_use(&mut w, c, ITEM, "gen_im_potion")),
            Err(Some(REASON_NO_ITEM))
        );
    }

    /// The instance is `FindInList`'s (0x0062AAAA): an empty tag takes the ability's first instance, whatever its tag, and a
    /// tag asked matches without case.
    #[test]
    fn party_can_use_item_0x0062aa80_an_empty_tag_takes_the_first_instance() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        set_follower_state(&mut w, c, 1);
        let broken = item(&mut w, c, 1, ITEM, "a", None);
        w.get_mut(broken).unwrap().item.as_mut().unwrap().damaged = true;
        let good = item(&mut w, c, 1, ITEM, "b", None);
        w.party_state.item_abilities.insert(
            c,
            vec![
                ItemInstance {
                    ability: ITEM,
                    tag: "a".into(),
                    item: broken,
                },
                ItemInstance {
                    ability: ITEM,
                    tag: "b".into(),
                    item: good,
                },
            ],
        );
        assert_eq!(reason(can_use(&mut w, c, ITEM, "")), Err(Some(0)));
        assert_eq!(reason(can_use(&mut w, c, ITEM, "B")), Ok(None));
    }

    /// The instance's `SourceItem` must be an item (`GetItemById` 0x005D5870 answers null for an object of another type,
    /// tested at 0x0062AACC): an instance holding a creature's id is refused, reason 0.
    #[test]
    fn party_can_use_item_0x0062aa80_a_source_that_is_no_item_is_refused() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let other = creature(&mut w, area);
        set_follower_state(&mut w, c, 1);
        w.party_state.item_abilities.insert(
            c,
            vec![ItemInstance {
                ability: ITEM,
                tag: "gen_im_potion".into(),
                item: other,
            }],
        );
        assert_eq!(reason(can_use(&mut w, c, ITEM, "gen_im_potion")), Err(Some(0)));
    }

    /// The item tested is the instance's own (`SourceItem` +0xB8, 0x0062AAB3), not another of the ability and tag in the
    /// pack: an instance holding a damaged potion is refused though a sound one lies beside it.
    #[test]
    fn party_can_use_item_0x0062aa80_tests_the_instances_item_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        set_follower_state(&mut w, c, 1);
        let broken = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
        w.get_mut(broken).unwrap().item.as_mut().unwrap().damaged = true;
        item(&mut w, c, 1, ITEM, "gen_im_potion", None);
        w.party_state.item_abilities.insert(
            c,
            vec![ItemInstance {
                ability: ITEM,
                tag: "gen_im_potion".into(),
                item: broken,
            }],
        );
        assert_eq!(reason(can_use(&mut w, c, ITEM, "gen_im_potion")), Err(Some(0)));
    }

    /// The use conditions write each failed weapon test's reason through the pointer at once (melee 0x0071C41D after
    /// 0x0071C41B, shield 0x0071C43C after 0x0071C43A, dual after 0x0071C458), and a later test that passes does not take it
    /// back: the last flag decides (0x0071C4A4) or a two-handed weapon passes them all (0x0071C47A). So an ability that passes
    /// keeps the stray reason, and CanUseAbility's cooldown (0x0071D126), which writes nothing, is refused with it.
    #[test]
    fn use_conditions_0x0071c310_a_failed_weapon_test_leaves_its_reason() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        // A staff (no melee weapon, and the main hand not empty) and a shield: melee fails, shield passes.
        item(&mut w, c, 5, -1, "staff", Some(0));
        item(&mut w, c, 3, -1, "shield", Some(1));
        assert_eq!(
            reason(can_use(&mut w, c, MELEE_SHIELD, "")),
            Ok(Some(crate::game::combat::REASON_MELEE))
        );
        w.now = 1.0;
        w.get_mut(c).unwrap().creature.cooldowns.insert(
            (MELEE_SHIELD, String::new()),
            crate::game::combat::Cooldown {
                end: 5.0,
                duration: 4.0,
            },
        );
        assert_eq!(
            reason(can_use(&mut w, c, MELEE_SHIELD, "")),
            Err(Some(crate::game::combat::REASON_MELEE))
        );
        // A two-handed sword and an empty off hand: shield fails, two-handed passes.
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        item(&mut w, c, 7, -1, "greatsword", Some(0));
        assert_eq!(
            reason(can_use(&mut w, c, SHIELD_TWO_HANDED, "")),
            Ok(Some(crate::game::combat::REASON_SHIELD))
        );
    }

    /// Each condition's own refusal, in the exe's order (0x0071C310): ranged decides alone (0x0071C3CA, 0x0071C3E0); dual needs
    /// a melee weapon in both hands (0x0071C445, 0x0071C44A, 0x0071C44E); two-handed fails at once without one (0x0071C462,
    /// 0x0071C467, 0x0071C486); the appearance group (0x0071C4B8, 0x0071C4E1, 0x0071C4EB, 0x0071C4F6, 0x0071C4FA); the class
    /// (a warrior's bit 0x800, 0x0071C526, 0x0071C536, 0x0071C540, 0x0071C544; a mage 0x0071C566, 0x0071C570, 0x0071C574; a
    /// rogue 0x0071C596, 0x0071C5A0, 0x0071C5A4); the mode, its Condition_Mode active (0x0071C5C1, 0x0071C5E5, 0x0071C5ED,
    /// 0x0071C5F9, 0x0071C5FD). No condition asked passes (0x0071C35A, 0x0071C36D), as do the hands' empty reads (0x0071C3AD,
    /// 0x0071C3B8) and the melee tests (0x0071C3FB, 0x0071C400, 0x0071C405, 0x0071C409, 0x0071C417, 0x0071C42C, 0x0071C436).
    #[test]
    fn use_conditions_0x0071c310_each_condition_refuses_with_its_reason() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        assert_eq!(
            reason(can_use(&mut w, c, RANGED, "")),
            Err(Some(crate::game::combat::REASON_RANGED))
        );
        assert_eq!(
            reason(can_use(&mut w, c, DUAL, "")),
            Err(Some(crate::game::combat::REASON_DUAL))
        );
        assert_eq!(
            reason(can_use(&mut w, c, SHIELD_TWO_HANDED, "")),
            Err(Some(crate::game::combat::REASON_TWO_HANDED))
        );
        assert_eq!(
            reason(can_use(&mut w, c, GROUP, "")),
            Err(Some(crate::game::combat::REASON_APPEARANCE_GROUP))
        );
        // Mode: Condition_Mode not active.
        assert_eq!(
            reason(can_use(&mut w, c, MODE, "")),
            Err(Some(crate::game::combat::REASON_MODE))
        );
        w.get_mut(c).unwrap().creature.modal.push(SUSTAINED);
        assert_eq!(reason(can_use(&mut w, c, MODE, "")), Ok(None));
        // Class: a mage (2) is refused a warrior's ability, 0x5D8C0; a warrior (1) may.
        w.get_mut(c).unwrap().properties.insert((27, BASE), 2.0);
        assert_eq!(reason(can_use(&mut w, c, WARRIOR_ONLY, "")), Err(Some(0x5D8C0)));
        w.get_mut(c).unwrap().properties.insert((27, BASE), 1.0);
        assert_eq!(reason(can_use(&mut w, c, WARRIOR_ONLY, "")), Ok(None));
        // A bow, both swords, the appearance's group.
        item(&mut w, c, 6, -1, "bow", Some(0));
        assert_eq!(reason(can_use(&mut w, c, RANGED, "")), Ok(None));
        item(&mut w, c, 2, -1, "sword", Some(0));
        item(&mut w, c, 2, -1, "sword2", Some(1));
        assert_eq!(reason(can_use(&mut w, c, DUAL, "")), Ok(None));
        w.get_mut(c).unwrap().appearance = 7;
        assert_eq!(reason(can_use(&mut w, c, GROUP, "")), Ok(None));
    }

    /// CanUseAbility's order after the item test (0x0071CE90): an active modal ability is usable at once (0x0071CF9C); a
    /// disabling effect (0x0071CFC3, 0x0071CFCB); the cost against property 8, fatigue (41) raising it (0x0071D017, 0x0071D024,
    /// 0x0071D030, 0x0071D071, 0x0071D07E, 0x0071D088, 0x0071D0B3), Blood Magic excusing it (0x0071D0CF), mana or stamina by
    /// the class (0x0071D0D7); the conditions (0x0071D108); the cooldown (0x0071D126); conjuring this ability (0x0071D136,
    /// 0x0071D13C, 0x0071D143, 0x0071D150, 0x0071D15D, 0x0071D162, 0x0071D166). The item test's tag is copied where one is
    /// given (0x0071CF01) and its reasons written where a pointer is (0x0071CF28, 0x0071CF67).
    #[test]
    fn can_use_ability_0x0071ce90_its_tests_in_order() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        // A mage with 10 mana: Costly (50) is refused for its mana; Blood Magic (10700) excuses it.
        w.get_mut(c).unwrap().properties.insert((27, BASE), 2.0);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((crate::game::combat::MANA_STAMINA, CURRENT), 10.0);
        assert_eq!(reason(can_use(&mut w, c, COSTLY, "")), Err(Some(REASON_NO_MANA)));
        w.get_mut(c).unwrap().creature.modal.push(10_700);
        assert_eq!(reason(can_use(&mut w, c, COSTLY, "")), Ok(None));
        // An active modal ability is usable whatever its effects say.
        w.get_mut(c).unwrap().creature.modal.push(SPELL);
        flags(&mut w, c, crate::game::effects::FLAG_DISABLE_SPELLS);
        assert_eq!(reason(can_use(&mut w, c, SPELL, "")), Ok(None));
        w.get_mut(c).unwrap().creature.modal.retain(|&a| a != SPELL);
        assert_eq!(reason(can_use(&mut w, c, SPELL, "")), Err(Some(REASON_DISABLED)));
        w.get_mut(c).unwrap().effects.clear();
        // Conjuring this ability already.
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert_eq!(
            can_use_ability(&mut f, c, SPELL, "", Some(SPELL)).map_err(|r| r.reason),
            Err(Some(REASON_CASTING))
        );
        assert_eq!(
            can_use_ability(&mut f, c, SPELL, "", Some(ITEM)).map_err(|r| r.reason),
            Ok(None)
        );
    }

    /// A cooldown above 0 under (ability, tag) for `c`, from now (1.0) to 5.0.
    fn cool(w: &mut World, c: u32, ability: i32, tag: &str) {
        w.now = 1.0;
        w.get_mut(c).unwrap().creature.cooldowns.insert(
            (ability, tag.into()),
            crate::game::combat::Cooldown {
                end: 5.0,
                duration: 4.0,
            },
        );
    }

    /// Ability 0 is refused at once (0x0071CED6 jumps to the exit with EAX 0, 0x0071CF3D), nothing written.
    #[test]
    fn can_use_ability_0x0071ce90_ability_0_is_refused_with_nothing_written() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        assert_eq!(reason(can_use(&mut w, c, 0, "")), Err(None));
        assert_eq!(reason(can_use(&mut w, c, 0, "tag")), Err(None));
    }

    /// An active modal ability (the +0xF8 vector, 0x0071CF9C) is usable at once (0x0071D17F, EAX 1) with nothing written:
    /// neither a disabling effect, a cost above the mana nor a cooldown refuses it.
    #[test]
    fn can_use_ability_0x0071ce90_an_active_modal_ability_passes_every_later_test() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((crate::game::combat::MANA_STAMINA, CURRENT), 0.0);
        flags(&mut w, c, crate::game::effects::FLAG_DISABLE_INPUT);
        cool(&mut w, c, COSTLY, "");
        assert!(can_use(&mut w, c, COSTLY, "").is_err());
        w.get_mut(c).unwrap().creature.modal.push(COSTLY);
        assert_eq!(reason(can_use(&mut w, c, COSTLY, "")), Ok(None));
    }

    /// The disable test is `(4 << AbilityType | 0x80) & GetEffectsFlags` (0x0071CFA7-0x0071CFC3): the type's own bit or the
    /// input's (0x80) refuses with 0x36A90 (0x0071CFCD) and status −8; another type's bit does not.
    #[test]
    fn can_use_ability_0x0071ce90_the_types_bit_or_the_inputs_disables() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        flags(&mut w, c, crate::game::effects::FLAG_DISABLE_INPUT);
        let refusal = can_use(&mut w, c, MELEE_SHIELD, "").unwrap_err();
        assert_eq!(refusal.reason, Some(REASON_DISABLED));
        assert_eq!(refusal.status, super::DISABLED);
        w.get_mut(c).unwrap().effects.clear();
        // An ability with no row is type 0 (4 << 0 = 4): a spell's bit (4 << 2) does not stop it; a talent (type 1) is
        // stopped by 4 << 1.
        flags(&mut w, c, super::disabled_mask(2));
        assert_eq!(reason(can_use(&mut w, c, 999, "")), Ok(None));
        w.get_mut(c).unwrap().effects.clear();
        flags(&mut w, c, super::disabled_mask(1));
        assert_eq!(reason(can_use(&mut w, c, RANGED, "")), Err(Some(REASON_DISABLED)));
    }

    /// The cost (0x0071CFEB-0x0071D06D) is Cost × (fatigue's modifier × 0.01 + 1.0), the multiplier stored as a float first
    /// (0x0071D061): Cost 5 at fatigue 7 is 11219764 / 2^21. It is refused only above property 8's current (`TEST AH, 0x41`
    /// at 0x0071D0B0: equal passes), so a mana of exactly that passes and the float 5.35 (11219763 / 2^21) is refused.
    #[test]
    fn can_use_ability_0x0071ce90_the_cost_with_fatigue_against_the_current_mana() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((super::FATIGUE, crate::world::properties::MODIFIER), 7.0);
        let set_mana = |w: &mut World, v: f32| {
            w.get_mut(c)
                .unwrap()
                .properties
                .insert((crate::game::combat::MANA_STAMINA, CURRENT), v);
        };
        set_mana(&mut w, 11_219_764.0 / 2_097_152.0);
        assert_eq!(reason(can_use(&mut w, c, COSTS_FIVE, "")), Ok(None));
        set_mana(&mut w, 5.35);
        assert!(reason(can_use(&mut w, c, COSTS_FIVE, "")).is_err());
        // No fatigue: 5 against 5 passes.
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((super::FATIGUE, crate::world::properties::MODIFIER), 0.0);
        set_mana(&mut w, 5.0);
        assert_eq!(reason(can_use(&mut w, c, COSTS_FIVE, "")), Ok(None));
    }

    /// The cost's refusal is `0x5BDCC - ClassHasMana` (0x0071D0DF-0x0071D0ED): 0x5BDCB for a class whose `BUsesMana` is set
    /// (a mage, class 2, in these rows), 0x5BDCC for any other (a warrior, class 1).
    #[test]
    fn can_use_ability_0x0071ce90_the_cost_refusal_is_mana_or_stamina_by_the_class() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((crate::game::combat::MANA_STAMINA, CURRENT), 1.0);
        w.get_mut(c).unwrap().properties.insert((27, BASE), 2.0);
        assert_eq!(reason(can_use(&mut w, c, COSTLY, "")), Err(Some(REASON_NO_MANA)));
        w.get_mut(c).unwrap().properties.insert((27, BASE), 1.0);
        assert_eq!(
            reason(can_use(&mut w, c, COSTLY, "")),
            Err(Some(super::REASON_NO_STAMINA))
        );
    }

    /// Blood Magic (10700, `MOV [ESP+0x14], 0x29CC` at 0x0071D0C0) in the modal set excuses a cost above the mana
    /// (0x0071D0CF), and the later tests still run: a cooldown still refuses.
    #[test]
    fn can_use_ability_0x0071ce90_blood_magic_excuses_the_cost_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.get_mut(c)
            .unwrap()
            .properties
            .insert((crate::game::combat::MANA_STAMINA, CURRENT), 0.0);
        w.get_mut(c).unwrap().creature.modal.push(super::BLOOD_MAGIC);
        assert_eq!(reason(can_use(&mut w, c, COSTLY, "")), Ok(None));
        cool(&mut w, c, COSTLY, "");
        assert_eq!(reason(can_use(&mut w, c, COSTLY, "")), Err(None));
    }

    /// Failed use conditions refuse (0x0071D108) with the reason they wrote through the same pointer (ESI pushed at
    /// 0x0071D0F8), before the cooldown is asked.
    #[test]
    fn can_use_ability_0x0071ce90_failed_conditions_refuse_with_their_reason() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        cool(&mut w, c, RANGED, "");
        assert_eq!(
            reason(can_use(&mut w, c, RANGED, "")),
            Err(Some(crate::game::combat::REASON_RANGED))
        );
    }

    /// A cooldown above 0 refuses (0x0071D126) and writes nothing: with no stray reason of the conditions, none is written.
    #[test]
    fn can_use_ability_0x0071ce90_a_cooldown_refuses_and_writes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        assert_eq!(reason(can_use(&mut w, c, SPELL, "")), Ok(None));
        cool(&mut w, c, SPELL, "");
        let refusal = can_use(&mut w, c, SPELL, "").unwrap_err();
        assert_eq!(refusal.reason, None);
        assert_eq!(refusal.status, super::FAILED);
    }

    /// The tag is copied into the function's string only for an item ability (0x0071CF08, inside the type-4 branch), and
    /// the cooldown is looked up under that string (0x0071D112): a spell asked with a tag is refused by its cooldown under
    /// the empty tag and not by one under the tag asked.
    #[test]
    fn can_use_ability_0x0071ce90_a_non_item_ability_looks_up_its_cooldown_under_no_tag() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        cool(&mut w, c, SPELL, "slot_tag");
        assert_eq!(reason(can_use(&mut w, c, SPELL, "slot_tag")), Ok(None));
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        cool(&mut w, c, SPELL, "");
        assert_eq!(reason(can_use(&mut w, c, SPELL, "slot_tag")), Err(None));
    }

    /// An item ability looks up its cooldown under the tag asked (the string assigned at 0x0071CF08), without case
    /// (`CooldownManager::Find` 0x0071C250): a cooldown under its tag refuses it, one under the empty tag does not.
    #[test]
    fn can_use_ability_0x0071ce90_an_item_ability_looks_up_its_cooldown_under_the_tag() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.get_mut(c).unwrap().abilities.add_ability(ITEM);
        cool(&mut w, c, ITEM, "");
        assert_eq!(reason(can_use(&mut w, c, ITEM, "potion")), Ok(None));
        cool(&mut w, c, ITEM, "potion");
        assert_eq!(reason(can_use(&mut w, c, ITEM, "POTION")), Err(None));
    }

    /// The last test (0x0071D12C-0x0071D16C): a creature whose use-ability command is conjuring this ability is refused
    /// with 0x60A03; conjuring another ability passes (0x0071D150). It comes after the cooldown, which refuses first and
    /// writes nothing (0x0071D126), and an active modal ability never reaches it (0x0071CF9C).
    #[test]
    fn can_use_ability_0x0071ce90_conjuring_this_ability_is_the_last_refusal() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let conjuring = |w: &mut World, ability: i32, conjured: i32| {
            let mut f = Functions::new(w);
            f.data = Some(&Rows);
            can_use_ability(&mut f, c, ability, "", Some(conjured)).map_err(|r| r.reason)
        };
        assert_eq!(conjuring(&mut w, SPELL, SPELL), Err(Some(REASON_CASTING)));
        assert_eq!(REASON_CASTING, 0x60A03);
        assert_eq!(conjuring(&mut w, SPELL, COSTLY), Ok(None));
        cool(&mut w, c, SPELL, "");
        assert_eq!(conjuring(&mut w, SPELL, SPELL), Err(None));
        w.get_mut(c).unwrap().creature.modal.push(SPELL);
        assert_eq!(conjuring(&mut w, SPELL, SPELL), Ok(None));
    }

    /// The builder's checks before CanUseAbility (0x00743F50): the caster there, alive and a creature (0x00743FA4, 0x00743FAC,
    /// 0x00743FBC, 0x00743FCD); the row's AbilityType, TargetType and Range read (0x0074401F, 0x0074403F, 0x0074405F); for an
    /// item ability (0x0074406E) object 1 or the item found by the tag (0x00744085, 0x007440BB), which must exist (0x0074413A);
    /// then CanUseAbility, its refusal ending the build (0x0074416D).
    #[test]
    fn use_ability_start_0x00743f50_finds_the_item_before_can_use_ability() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.get_mut(c).unwrap().abilities.add_ability(ITEM);
        let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
        w.get_mut(c).unwrap().inventory.push(potion);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert_eq!(
            check_use_why(&mut f, c, ITEM, "", OBJECT_INVALID).map(|(_, i)| i),
            Ok(potion)
        );
        assert_eq!(check_use_why(&mut f, c, ITEM, "", potion).map(|(_, i)| i), Ok(potion));
        // The exe fetches a given item by its id alone (`GetItemById`, 0x0074413A): another's item is found as well.
        let other = creature(f.world, area);
        let theirs = item(f.world, other, 1, ITEM, "gen_im_potion", None);
        assert_eq!(check_use_why(&mut f, c, ITEM, "", theirs).map(|(_, i)| i), Ok(theirs));
        // `FindAbilityItem` (0x006A6400) called with its flag clear (0x007440A9): no item of the tag, so the first of the ability
        // is the one used (0x006A6487, 0x006A6489), a backpack's alone: a worn item of the ability is never found.
        assert_eq!(
            check_use_why(&mut f, c, ITEM, "other", OBJECT_INVALID).map(|(_, i)| i),
            Ok(potion)
        );
        let alone = creature(f.world, area);
        f.world.get_mut(alone).unwrap().abilities.add_ability(ITEM);
        item(f.world, alone, 1, ITEM, "worn_only", Some(0));
        assert!(check_use_why(&mut f, alone, ITEM, "", OBJECT_INVALID).is_err());
        // No row: no use, whatever CanUseAbility would say.
        assert!(check_use_why(&mut f, c, 999, "", OBJECT_INVALID).is_err());
        assert!(check_use_why(&mut f, c, SPELL, "", OBJECT_INVALID).is_ok());
        crate::test_support::set_health(f.world, c, 0.0);
        assert!(
            check_use_why(&mut f, c, SPELL, "", OBJECT_INVALID).is_err(),
            "a dead caster"
        );
    }

    /// The builder reads the caster's effects' flags once (0x00743F50): no approach where bit 1 is set (`TEST AL, 1` at
    /// 0x0074425D), so a creature that may not move (its appearance's `DefaultEffectFlags` among them) uses it from where it
    /// stands; no turn where bit 2 is (0x00744483); neither for a use on itself (0x0074424A). The attack target is written for
    /// another target only (0x007441FC).
    #[test]
    fn use_ability_start_0x00743f50_a_creature_that_may_not_move_or_turn_uses_it_where_it_is() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let t = creature(&mut w, area);
        let moves = |w: &World, target: u32| use_moves(w, Some(&Rows), c, target);
        assert_eq!(
            moves(&w, t),
            UseMoves {
                approach: true,
                turn: true
            }
        );
        assert_eq!(
            moves(&w, c),
            UseMoves {
                approach: false,
                turn: false
            }
        );
        w.get_mut(c).unwrap().appearance = 5;
        assert_eq!(
            moves(&w, t),
            UseMoves {
                approach: false,
                turn: true
            }
        );
        w.get_mut(c).unwrap().appearance = 6;
        assert_eq!(
            moves(&w, t),
            UseMoves {
                approach: true,
                turn: false
            }
        );
    }

    /// The conjure's length (0x00743F50, inside ConjureAnim != 0 at 0x007445D6): the loops of the loop clip count only where it
    /// loops (`IsAnimationLooping`, 0x0074462A), and only above 0 (0x00744659); a command time T above 0 replaces them with the
    /// start clip plus T (0x00744693). The clip's speed is the start clip over a shorter conjure with no loop clip (0x007446BC,
    /// 0x007446C3, 0x007446C7), and the visual effect lasts the conjure over that speed, truncated.
    #[test]
    fn use_ability_start_0x00743f50_the_conjure_counts_a_loop_clip_that_loops() {
        assert_eq!(conjure_seconds(1.2, None, 2, -1.0), 0.0);
        assert!((conjure_seconds(1.2, Some(0.8), 2, -1.0) - 2.8).abs() < 1e-6);
        assert_eq!(conjure_seconds(1.2, Some(0.8), 0, -1.0), 0.0);
        assert!((conjure_seconds(1.2, None, 2, 0.5) - 1.7).abs() < 1e-6);
        // A start clip longer than the conjure, with no loop clip: played faster.
        assert!((conjure_speed(1.2, None, 0.5) - 2.4).abs() < 1e-6);
        assert_eq!(conjure_speed(1.2, Some(0.8), 0.5), 1.0);
        assert_eq!(conjure_speed(1.2, None, 2.0), 1.0);
        assert_eq!(conjure_speed(1.2, None, 0.0), 1.0);
        assert_eq!(conjure_effect_ms(0.5, 2.4), 208);
        assert_eq!(conjure_effect_ms(2.8, 1.0), 2800);
    }

    /// The conjure's visual effect enters the caster's effects as the use begins (`SEffectsHolder::AddEffect`, 0x0074479A),
    /// for a ConjureVFX above 0 alone (0x007446DA), held (its engine flag and int 5, 0x00744775 and 0x00744780): scripts see it
    /// from the command's start, and nothing is drawn until the conjure starts it.
    #[test]
    fn use_ability_start_0x00743f50_adds_the_held_conjure_effect_at_once() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert_eq!(add_conjure_effect(&mut f, c, 0, SPELL, 1000), 0);
        let id = add_conjure_effect(&mut f, c, 12, SPELL, 1500);
        assert_ne!(id, 0);
        let e = w
            .get(c)
            .unwrap()
            .effects
            .iter()
            .find(|e| e.id == id)
            .cloned()
            .expect("listed at once");
        assert_eq!(
            (e.kind, e.ability, e.duration),
            (crate::game::effects::TYPE_VISUAL_EFFECT, SPELL, 1.5)
        );
        assert!(e.held());
        assert_eq!(e.visual_row(), None, "held: not drawn");
        start_held_visual_effect(&mut w, c, id);
        let e = w.get(c).unwrap().effects.iter().find(|e| e.id == id).unwrap();
        assert_eq!(e.visual_row(), Some(12));
    }

    /// A target id that no longer resolves is a ground use at the command's vector 0 (`GetObjectById` null at 0x007441B0, as
    /// for -1 at 0x007441AC): valid where the ability takes the ground (0x20); the target test then decides (0x007441F2, and
    /// the self test 0x00744218).
    #[test]
    fn use_ability_start_0x00743f50_a_gone_target_is_a_ground_use() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let t = creature(&mut w, area);
        assert_eq!(use_target(&w, t), t);
        w.destroy(t);
        assert_eq!(use_target(&w, t), OBJECT_INVALID);
        assert!(target_valid(&w, c, use_target(&w, t), 0x24));
        assert!(!target_valid(&w, c, use_target(&w, t), 0x4));
    }

    /// `GetObjectById` (0x005D5BE0) answers null for an area, the module and the party (0x005D5C11), so a use-ability command whose
    /// target id is one of them is a ground use (0x007441B0).
    #[test]
    fn get_object_by_id_0x005d5be0_gives_no_object_for_an_area_or_the_module() {
        let (w, area) = world();
        assert_eq!(use_target(&w, area), OBJECT_INVALID);
        assert_eq!(use_target(&w, w.module()), OBJECT_INVALID);
    }

    /// The conjure's first run (0x007A66A0): −8 for a disabling effect before anything (0x007A66DA); with no ConjureAnim done
    /// and nothing started (0x007A6709); else its held effect started (0x007A671B) and the walk dropped (0x007A6728). Every
    /// later run asks the effects again (0x007A66DA; the flag 0x007A66F5 and the ms 0x007A673B are the host's clip).
    #[test]
    fn conjure_0x007a66a0_drops_the_walk_and_fails_when_disabled() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let id = {
            let mut f = Functions::new(&mut w);
            f.data = Some(&Rows);
            add_conjure_effect(&mut f, c, 12, SPELL, 1500)
        };
        assert_eq!(conjure_first_run(&mut w, Some(&Rows), c, 2, 0, id), Ok(false));
        assert!(w.get(c).unwrap().effects.iter().any(|e| e.id == id && e.held()));
        assert_eq!(conjure_first_run(&mut w, Some(&Rows), c, 2, 40, id), Ok(true));
        assert!(w.get(c).unwrap().effects.iter().any(|e| e.id == id && !e.held()));
        assert!(!conjure_disabled(&w, Some(&Rows), c, 2));
        flags(&mut w, c, crate::game::effects::FLAG_DISABLE_SPELLS);
        assert!(conjure_disabled(&w, Some(&Rows), c, 2));
        assert_eq!(
            conjure_first_run(&mut w, Some(&Rows), c, 2, 40, id),
            Err(crate::game::combat::ability::DISABLED)
        );
        // A talent's bit is not a spell's.
        assert!(!conjure_disabled(&w, Some(&Rows), c, 1));
    }

    /// The use's sub-action 8 fails −8 where its disabled flags meet the caster's effects (0x007A74DA), after the row
    /// (0x007A74B6) and before the reach (0x007A7507, 0x007A750C, 0x007A7518, 0x007A7537, 0x007A7547, 0x007A7553); the
    /// creature test is 0x007A747A.
    #[test]
    fn use_ability_0x007a7440_a_disabled_caster_fails_before_cast_start() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        flags(&mut w, c, crate::game::effects::FLAG_DISABLE_SPELLS);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert_eq!(
            cast_start(&mut f, c, SPELL, c, OBJECT_INVALID),
            Err(crate::game::combat::ability::DISABLED)
        );
        assert_eq!(
            cast_start(&mut f, c, 999, c, OBJECT_INVALID),
            Err(crate::game::combat::attack::FAILED)
        );
    }

    /// `ability_core` as a recorder: object 0 of the event it runs on, kept on OBJECT_SELF as "o0".
    struct Core(Arc<Script>);

    impl Scripts for Core {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == crate::game::combat::ability::ABILITY_CORE).then(|| self.0.clone())
        }
    }

    fn core() -> Core {
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            },
            Op::Const(Value::String("o0".into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
            Op::Retn,
        ];
        Core(Arc::new(Script::assemble(
            crate::game::combat::ability::ABILITY_CORE,
            ops,
        )))
    }

    /// An active party member's item ability with no cast clip has its CAST_IMPACT run at once, inside the use (the
    /// creature's `EventHandler` called at 0x007A77B6, for type 4 at 0x007A7790 and an active member at 0x007A779B), before
    /// anything already queued, and the item's place let go after it (0x007A77E5, 0x007A77F1); any other is queued with no
    /// delay (0x007A781A). The impact's own tests: CastAnim 0 (0x007A7642) and flag 1 (0x007A76AB) are the host's choice of
    /// this path, the item test again at 0x007A77D0.
    #[test]
    fn use_ability_0x007a7440_a_party_members_item_impact_runs_at_once() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        set_follower_state(&mut w, c, 1);
        let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
        w.get_mut(potion).unwrap().item.as_mut().unwrap().reservations.push(c);
        let record = |ability, item| crate::game::combat::CastRecord {
            ability,
            target: c,
            item,
            ..crate::game::combat::CastRecord::RESET
        };
        let mut scripts = core();
        w.get_mut(c).unwrap().creature.cast = record(ITEM, potion);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        f.scripts = Some(&mut scripts);
        cast_impact(&mut f, c);
        assert!(w.next_due().is_none(), "nothing queued: it ran");
        assert_eq!(w.get(c).unwrap().locals.objects.get("o0"), Some(&c));
        assert!(w.get(potion).unwrap().item.as_ref().unwrap().reservations.is_empty());
        // A spell's impact, and an item's outside the party, are queued.
        w.get_mut(c).unwrap().creature.cast = record(SPELL, OBJECT_INVALID);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        f.scripts = Some(&mut scripts);
        cast_impact(&mut f, c);
        assert_eq!(
            w.next_due().map(|q| q.event.kind),
            Some(crate::game::combat::ability::ABILITY_CAST_IMPACT)
        );
        let other = creature(&mut w, area);
        w.get_mut(other).unwrap().creature.cast = crate::game::combat::CastRecord {
            target: other,
            ..record(ITEM, potion)
        };
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        f.scripts = Some(&mut scripts);
        cast_impact(&mut f, other);
        assert_eq!(
            w.next_due().map(|q| q.event.kind),
            Some(crate::game::combat::ability::ABILITY_CAST_IMPACT)
        );
    }

    /// A save's engine event 24 as `AIMaster::Load` queues it: its place, the creature it places, and the script record's own fields.
    fn location_event(at: f64, place: Vec3, mover: u32) -> crate::scripting::events::Queued {
        let mut event = crate::scripting::events::EventData::new(1001);
        event.floats = place.to_array().to_vec();
        event.objects = vec![mover];
        crate::scripting::events::Queued {
            at,
            event,
            script: None,
        }
    }

    /// The engine event 24 stays in the world's one event queue where the save had it, with its data, for a save to write back
    /// (`CAIEvent::WriteToSave` 0x0079BF10 writes types 10 and 24 with their data), and is taken out in queue order when due.
    #[test]
    fn ai_event_write_to_save_0x0079bf10_event_24_stays_in_the_queue_with_its_data() {
        let (mut w, area) = world();
        let receiver = creature(&mut w, area);
        let mover = creature(&mut w, area);
        let now = w.now;
        let mut script = crate::scripting::events::EventData::new(1002);
        script.target = receiver;
        w.queue_restored(
            receiver,
            crate::scripting::events::Queued {
                at: now + 5.0,
                event: script,
                script: None,
            },
        );
        w.restore_location_event(receiver, location_event(now + 5.0, Vec3::new(4.0, 5.0, 6.0), mover));
        let pending = w.pending_events();
        assert_eq!(pending.len(), 2, "one queue holds both");
        assert_eq!(pending[0].1.event.plain, None);
        let (to, e) = (pending[1].0, &pending[1].1.event);
        assert_eq!((to, e.plain), (receiver, Some(24)));
        assert_eq!(
            (e.floats.as_slice(), e.objects.as_slice()),
            (&[4.0, 5.0, 6.0][..], &[mover][..])
        );
        // Due: the script event is handed out, the engine event places the creature and is gone.
        w.now += 5.0;
        assert_eq!(w.next_due().map(|q| q.event.kind), Some(1002));
        assert!(w.next_due().is_none());
        assert_eq!(w.get(mover).unwrap().position, Vec3::new(4.0, 5.0, 6.0));
        assert!(w.pending_events().is_empty());
    }

    /// A save's engine event 24 (`CCCreature::EventHandler` 0x006A25C0, taken at 0x006A2633) runs no script: it places the
    /// creature of its object 0 at its floats 0 to 2 in the receiver's area (the call at 0x006A26AF), that creature and that
    /// area both there (0x006A267F, 0x006A2683), the facing kept; its data is freed (0x006A26B3).
    #[test]
    fn event_handler_0x006a25c0_engine_event_24_places_the_named_creature() {
        let (mut w, area) = world();
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let receiver = creature(&mut w, area);
        let mover = creature(&mut w, elsewhere);
        // Restored from the save with its first entry made, so the move to another area queues no SPAWN (0x006B6C0D).
        w.mark_spawned(mover);
        w.get_mut(mover).unwrap().set_facing(90.0);
        let now = w.now;
        w.restore_location_event(receiver, location_event(now + 1.0, Vec3::new(1.0, 2.0, 3.0), mover));
        assert!(w.next_due().is_none());
        assert_eq!(w.get(mover).unwrap().area, elsewhere, "not due yet");
        w.now += 1.0;
        assert!(w.next_due().is_none(), "no script event");
        let m = w.get(mover).unwrap();
        assert_eq!((m.area, m.position), (area, Vec3::new(1.0, 2.0, 3.0)));
        assert!((m.facing() - 90.0).abs() < 1e-3, "the facing kept");
        // A mover that is not a creature, or a receiver that is not one, places nothing.
        let placeable = w.add(ObjectType::Placeable, "p", "p", elsewhere, Vec3::ZERO);
        let now = w.now;
        w.restore_location_event(receiver, location_event(now, Vec3::new(5.0, 5.0, 5.0), placeable));
        w.restore_location_event(placeable, location_event(now, Vec3::new(5.0, 5.0, 5.0), mover));
        assert!(w.next_due().is_none());
        assert_eq!(w.get(placeable).unwrap().area, elsewhere);
        assert_eq!(w.get(mover).unwrap().position, Vec3::new(1.0, 2.0, 3.0));
    }

    /// The engine event 24's receiver with no area (`CCObject::Area` 0x00695180 answering 0, the `JZ` at 0x006A2683) places
    /// nothing, the named creature where it was; the event is still spent and runs no script (0x006A26B1).
    #[test]
    fn event_handler_0x006a25c0_engine_event_24_with_a_receiver_in_no_area_places_nothing() {
        let (mut w, area) = world();
        let receiver = creature(&mut w, area);
        let mover = creature(&mut w, area);
        w.get_mut(receiver).unwrap().area = OBJECT_INVALID;
        let before = w.get(mover).unwrap().position;
        let now = w.now;
        w.restore_location_event(receiver, location_event(now, Vec3::new(7.0, 8.0, 9.0), mover));
        assert!(w.next_due().is_none(), "no script event");
        let m = w.get(mover).unwrap();
        assert_eq!((m.area, m.position), (area, before));
        assert!(w.pending_events().is_empty(), "the event is spent");
    }

    /// The creature's handler takes event 27 to the net layer and runs nothing (0x006A25D4 not taken, the call at 0x006A25D6):
    /// a save's plain 27 for a creature changes nothing and hands no event to a script.
    #[test]
    fn event_handler_0x006a25c0_event_27_changes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let before = w.get(c).unwrap().position;
        let now = w.now;
        assert!(w.restore_plain_event(0x1B, c, c, now));
        assert!(w.next_due().is_none());
        assert_eq!(w.get(c).map(|o| (o.area, o.position)), Some((area, before)));
    }

    /// The destroy event (11) is dropped for a creature whose CharType (+0x7D4) is exactly 1 (`CMP byte [EBX+0x7D4], 1` at
    /// 0x006A2606, `JZ` at 0x006A260D) and passed to `CCObject::EventHandler` (0x00698A50, the call at 0x006A2622) for any
    /// other, which destroys a destroyable one: a CharType of 2 is not the hero's.
    #[test]
    fn event_handler_0x006a25c0_event_11_spares_char_type_1_and_destroys_any_other_creature() {
        let (mut w, area) = world();
        let hero = creature(&mut w, area);
        w.get_mut(hero)
            .unwrap()
            .state
            .insert(crate::world::creature::char_type::CHAR_TYPE, 1);
        let other = creature(&mut w, area);
        w.get_mut(other)
            .unwrap()
            .state
            .insert(crate::world::creature::char_type::CHAR_TYPE, 2);
        let plain = creature(&mut w, area);
        let now = w.now;
        for c in [hero, other, plain] {
            assert!(w.restore_plain_event(0xB, c, c, now));
        }
        assert!(w.next_due().is_none());
        assert!(w.get(hero).is_some(), "CharType 1's destroy is dropped");
        assert!(w.get(other).is_none(), "CharType 2's is carried out");
        assert!(w.get(plain).is_none(), "one with no CharType's is carried out");
    }

    /// A type `CAIEvent::ReadFromSave` (0x0079C0C0) has no case for is deleted on load, never queued.
    #[test]
    fn read_from_save_0x0079c0c0_an_unkept_plain_type_is_not_queued() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        /// Fixture: an event type outside the switch's plain cases.
        const UNKEPT: i32 = 17;
        let queued = w.queue_len();
        let now = w.now;
        assert!(!w.restore_plain_event(UNKEPT, c, c, now));
        assert_eq!(w.queue_len(), queued);
    }

    /// `AIMaster::Load` (0x0064AAD0) appends each event in file order (`AIEventList::PushBack`, 0x0064ABD9), a file not in time
    /// order included; `AddEventLater` (0x0064A740) and `AddEventNow` (0x0064A630) then walk that list as it is, from the back
    /// and from the front, not a search of a sorted queue.
    #[test]
    fn load_0x0064aad0_keeps_the_files_order() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let now = w.now;
        /// Fixture: a later due time than `now`, in seconds.
        const LATER: f64 = 5.0;
        /// Fixture: a plain type `ReadFromSave` keeps (27, one of its switch's cases).
        const KEPT: i32 = 0x1B;
        // The file holds the later event first.
        assert!(w.restore_plain_event(KEPT, c, c, now + LATER));
        assert!(w.restore_plain_event(KEPT, c, c, now));
        let due: Vec<f64> = w.pending_events().iter().map(|(_, q)| q.at).collect();
        assert_eq!(due, [now + LATER, now], "appended as read, not sorted");
    }

    /// The approach the builder queues (`Commands::UseAbilityStart` 0x00743F50): Range != 0 (0x0074427B) goes within reach of an
    /// object (15, 0x00744431 not taken), Range 0 to its melee ring (4, 0x007442E1 not taken), and either at the ground (the
    /// target -1, 0x007442E1 and 0x00744431 taken) to a point (14); the turn after it faces the ground point (40) or the object
    /// (39) by the same test (0x0074449C).
    #[test]
    fn use_ability_start_0x00743f50_the_approach_and_the_turn_follow_the_range_and_the_ground() {
        assert_eq!(approach_kind(0, false), SUBACTION_APPROACH_MELEE);
        assert_eq!(approach_kind(2, false), SUBACTION_APPROACH_OBJECT);
        assert_eq!(approach_kind(0, true), SUBACTION_APPROACH_POINT);
        assert_eq!(approach_kind(2, true), SUBACTION_APPROACH_POINT);
        assert_eq!(turn_kind(false), SUBACTION_TURN_OBJECT);
        assert_eq!(turn_kind(true), SUBACTION_TURN_POINT);
    }

    /// A caster whose slot 0x10 answers no creature (0x00743FCD) queues nothing: a placeable told to use an ability is
    /// refused before its row is read, though it is not dead and the ability's checks would pass.
    #[test]
    fn use_ability_start_0x00743f50_a_caster_that_is_not_a_creature_queues_nothing() {
        let (mut w, area) = world();
        let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let c = creature(&mut w, area);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert!(check_use_why(&mut f, c, SPELL, "", OBJECT_INVALID).is_ok());
        assert!(check_use_why(&mut f, placeable, SPELL, "", OBJECT_INVALID).is_err());
    }

    /// A dead caster (`ForScript_IsDead` 0x00695300: health not above 0, answered 1 at 0x00743FBC) queues nothing.
    #[test]
    fn use_ability_start_0x00743f50_a_dead_caster_queues_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert!(check_use_why(&mut f, c, SPELL, "", OBJECT_INVALID).is_ok());
        crate::test_support::set_health(f.world, c, 0.0);
        assert!(check_use_why(&mut f, c, SPELL, "", OBJECT_INVALID).is_err());
    }

    /// The row's AbilityType, TargetType and Range must each be read (0x0074401F, 0x0074403F, 0x0074405F): any one missing
    /// queues nothing, and the other columns are not asked for here.
    #[test]
    fn use_ability_start_0x00743f50_an_ability_without_its_three_columns_queues_nothing() {
        struct Columns(Vec<&'static str>);
        impl Data for Columns {
            fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
                self.0.contains(&column).then_some(1)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let all = ["AbilityType", "TargetType", "Range"];
        assert!(AbilityRow::read(&Columns(all.to_vec()), 1).is_some());
        for missing in all {
            let some = all.iter().copied().filter(|c| *c != missing).collect();
            assert!(AbilityRow::read(&Columns(some), 1).is_none(), "{missing}");
        }
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert!(check_use_why(&mut f, c, 999, "", OBJECT_INVALID).is_err(), "no row");
    }

    /// An item ability whose item is not found queues nothing: none of the ability in the backpack (0x007440BB), or an
    /// object 1 that is no item (`GetItemById` null, 0x0074413A).
    #[test]
    fn use_ability_start_0x00743f50_an_item_ability_without_its_item_queues_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.get_mut(c).unwrap().abilities.add_ability(ITEM);
        let other = creature(&mut w, area);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert!(
            check_use_why(&mut f, c, ITEM, "", OBJECT_INVALID).is_err(),
            "none in the backpack"
        );
        assert!(
            check_use_why(&mut f, c, ITEM, "", other).is_err(),
            "object 1 a creature"
        );
        let potion = item(f.world, c, 1, ITEM, "gen_im_potion", None);
        f.world.destroy(potion);
        assert!(check_use_why(&mut f, c, ITEM, "", potion).is_err(), "object 1 gone");
    }

    /// CanUseAbility (0x0071CE90) is asked with the item's own tag (item + 0xB8, 0x0074414B) for an item ability, whatever
    /// the command's tag, and with none for another type (0x0074415F); its refusal queues nothing (0x0074416D).
    #[test]
    fn use_ability_start_0x00743f50_asks_can_use_ability_with_the_items_tag() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.get_mut(c).unwrap().abilities.add_ability(ITEM);
        let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
        w.get_mut(c).unwrap().inventory.push(potion);
        let check = |w: &mut World, ability: i32, tag: &str| {
            let mut f = Functions::new(w);
            f.data = Some(&Rows);
            check_use_why(&mut f, c, ability, tag, OBJECT_INVALID).map(|(_, i)| i)
        };
        cool(&mut w, c, ITEM, "");
        assert_eq!(
            check(&mut w, ITEM, ""),
            Ok(potion),
            "the empty tag's cooldown is not the item's"
        );
        cool(&mut w, c, ITEM, "gen_im_potion");
        assert!(check(&mut w, ITEM, "").is_err(), "the item's tag cooldown refuses");
        // Another type: no tag, so a cooldown under the command's tag is not looked at, the empty tag's is.
        cool(&mut w, c, SPELL, "x");
        assert!(check(&mut w, SPELL, "x").is_ok());
        cool(&mut w, c, SPELL, "");
        assert!(check(&mut w, SPELL, "x").is_err());
    }

    /// A target that fails `IsValidAbilityTarget` (0x00742E00) for the ability's TargetType queues nothing (0x007441F2): the
    /// ground (no target) is valid only for a TargetType with the ground bit (0x20).
    #[test]
    fn use_ability_start_0x00743f50_an_invalid_target_queues_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        assert!(target_valid(&w, c, OBJECT_INVALID, 0x24));
        assert!(!target_valid(&w, c, OBJECT_INVALID, 0x4));
    }

    /// The caster's attack target (combat data +4) is written with the target, none for the ground, unless the caster
    /// targets itself (0x007441F8, 0x00744204), which keeps the old one.
    #[test]
    fn use_ability_start_0x00743f50_writes_the_attack_target_unless_on_itself() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let t = creature(&mut w, area);
        let attack_target = |w: &World| w.get(c).unwrap().creature.attack_target;
        w.ability_target_written(c, t);
        assert_eq!(attack_target(&w), Some(t));
        w.ability_target_written(c, c);
        assert_eq!(attack_target(&w), Some(t), "a use on itself keeps it");
        w.ability_target_written(c, OBJECT_INVALID);
        assert_eq!(attack_target(&w), None, "the ground writes none");
    }

    /// A use on the caster itself queues no approach and no turn (0x0074424A), whatever its effects.
    #[test]
    fn use_ability_start_0x00743f50_a_use_on_itself_neither_approaches_nor_turns() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let none = UseMoves {
            approach: false,
            turn: false,
        };
        assert_eq!(use_moves(&w, Some(&Rows), c, c), none);
        w.get_mut(c).unwrap().appearance = 5;
        assert_eq!(use_moves(&w, Some(&Rows), c, c), none);
    }

    /// The reach of an approach for a Range other than 0: ranges.gda's PrimaryRange of the row, 0 for a row with no such cell
    /// (the 0 stored at 0x00744338), capped at 60 by `ClampReach60` (0x0069F330: 60 for 60 or more and for NaN); Range 0
    /// has none, its approach being to melee reach or the point.
    #[test]
    fn use_ability_start_0x00743f50_the_reach_is_the_primary_range_capped_at_60() {
        struct Ranges;
        impl Data for Ranges {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                match (table, column, row) {
                    (134, "PrimaryRange", 2) => Some(5.0),
                    (134, "PrimaryRange", 3) => Some(70.0),
                    (134, "PrimaryRange", 4) => Some(f32::NAN),
                    _ => None,
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let reach = |range: i32| {
            AbilityRow {
                range,
                ..Default::default()
            }
            .reach(&Ranges)
        };
        assert_eq!(reach(0), None);
        assert_eq!(reach(2), Some(5.0));
        assert_eq!(reach(3), Some(crate::game::combat::ability::MAX_RANGE));
        assert_eq!(reach(4), Some(crate::game::combat::ability::MAX_RANGE));
        assert_eq!(reach(5), Some(0.0));
    }

    /// The turn is queued unless the effects' bit 2 is set (`TEST AL, 2` at 0x00744483), the approach's bit 1 not stopping
    /// it; toward the ground point (40) or the object (39) by the target -1 (0x0074449C).
    #[test]
    fn use_ability_start_0x00743f50_the_turn_follows_its_own_flag_and_the_ground() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let t = creature(&mut w, area);
        w.get_mut(c).unwrap().appearance = 5;
        assert!(
            use_moves(&w, Some(&Rows), c, t).turn,
            "a creature that may not move still turns"
        );
        w.get_mut(c).unwrap().appearance = 6;
        assert!(!use_moves(&w, Some(&Rows), c, t).turn);
        assert_eq!(turn_kind(true), SUBACTION_TURN_POINT);
        assert_eq!(turn_kind(false), SUBACTION_TURN_OBJECT);
    }

    /// The conjure clip's speed (0x007446AE..0x007446D1): 1, unless the start clip is longer than the conjure, the loop clip
    /// has no length and the conjure is above 0, when it is the start's length over the conjure's.
    #[test]
    fn use_ability_start_0x00743f50_the_conjure_clip_speed() {
        assert!((conjure_speed(1.2, None, 0.6) - 2.0).abs() < 1e-6);
        assert!(
            (conjure_speed(1.2, Some(0.0), 0.6) - 2.0).abs() < 1e-6,
            "a loop clip of no length"
        );
        assert_eq!(conjure_speed(1.2, Some(0.5), 0.6), 1.0, "a loop clip with a length");
        assert_eq!(conjure_speed(1.2, None, 1.2), 1.0, "not longer");
        assert_eq!(conjure_speed(1.2, None, 0.0), 1.0, "no conjure");
    }

    /// Sub-action 50's int 2 is `4 << AbilityType` (0x007447F8..0x00744804): a spell's is the spells' disable bit, type 0's
    /// the combat bit.
    #[test]
    fn use_ability_start_0x00743f50_the_use_carries_the_types_disable_mask() {
        assert_eq!(
            crate::game::combat::ability::disabled_mask(2),
            crate::game::effects::FLAG_DISABLE_SPELLS
        );
        assert_eq!(
            crate::game::combat::ability::disabled_mask(0),
            crate::game::effects::FLAG_DISABLE_COMBAT
        );
        assert_eq!(crate::game::combat::ability::disabled_mask(1), 4 << 1);
        assert_eq!(crate::game::combat::ability::disabled_mask(4), 4 << 4);
    }

    /// A row whose ConjureAnim, Speed or ConjureVFX cannot be read (0x00744576, 0x00744596, 0x007445B6) queues no sub-action 50
    /// in the builder: [`AbilityRow::conjure_unread`] says so, and the row of a fully read ability does not.
    #[test]
    fn use_ability_start_0x00743f50_a_row_with_an_unreadable_conjure_column_has_no_use() {
        struct Columns(Vec<&'static str>);
        impl Data for Columns {
            fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
                (self.0.contains(&column) || ["AbilityType", "TargetType", "Range"].contains(&column)).then_some(0)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let all = ["ConjureAnim", "Speed", "ConjureVFX"];
        assert!(!AbilityRow::read(&Columns(all.to_vec()), 1).unwrap().conjure_unread);
        for missing in 0..3 {
            let some = all
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != missing)
                .map(|(_, c)| *c)
                .collect();
            assert!(
                AbilityRow::read(&Columns(some), 1).unwrap().conjure_unread,
                "column {missing}"
            );
        }
    }

    /// The ranged approach's flag 7 (0x00744387..0x00744406): abi_base's own Projectile read over a 0 and compared with 0
    /// (`SETNZ`), so a row with a projectile asks a sight and one with 0 or no such column does not.
    #[test]
    fn use_ability_start_0x00743f50_the_approachs_sight_flag_is_the_rows_projectile_not_0() {
        struct Projectile(Option<i32>);
        impl Data for Projectile {
            fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
                match column {
                    "AbilityType" | "TargetType" | "Range" => Some(1),
                    "Projectile" => self.0,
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
        let sight = |projectile: Option<i32>| AbilityRow::read(&Projectile(projectile), 1).unwrap().approach_sight;
        assert!(sight(Some(7)));
        assert!(sight(Some(-1)), "any value but 0");
        assert!(!sight(Some(0)));
        assert!(!sight(None), "no such cell: the 0 stored at 0x0074437F stands");
    }

    /// The ranged approach's flag 13 (0x00744433..0x00744440) is TargetType's bit 6 alone, and only sub-action 15 is given
    /// it: a Range 0 ability's approach (sub-action 4) has no such flag, whatever its TargetType.
    #[test]
    fn use_ability_start_0x00743f50_the_approachs_dead_flag_is_the_target_types_bit_6() {
        let allows = |range: i32, target_type: i32| {
            AbilityRow {
                range,
                target_type,
                ..Default::default()
            }
            .approach_allows_dead()
        };
        assert!(allows(1, super::TARGET_BODY));
        assert!(allows(3, super::TARGET_BODY | super::TARGET_FRIENDLY));
        assert!(!allows(1, 0xFF & !super::TARGET_BODY), "every bit but bit 6");
        assert!(!allows(0, super::TARGET_BODY), "Range 0: sub-action 4");
    }

    /// The conjure's object that is not a creature fails -3 before anything (`CSSubActionHandler::Conjure` 0x007A66A0 at
    /// 0x007A66B4, slot 0x10 answering none): a placeable or a gone object, not a disabled caster's -8.
    #[test]
    fn conjure_0x007a66a0_a_conjure_of_no_creature_fails_minus_3() {
        let (mut w, area) = world();
        let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert_eq!(
            conjure_first_run(&mut w, Some(&Rows), placeable, 2, 40, 0),
            Err(NOT_A_CREATURE)
        );
        let c = creature(&mut w, area);
        w.destroy(c);
        assert_eq!(conjure_first_run(&mut w, Some(&Rows), c, 2, 40, 0), Err(NOT_A_CREATURE));
    }

    /// A save's engine event 16 (`CCItem::EventHandler` 0x00753B10, `param_1 == 0x10`): one of the item's stack used up, and
    /// the last one destroys the item (slots 0x1CC and 0x198); the creature's handler passes 16 on (0x006A2633 taken, 0x006A25C0)
    /// and the base handler does nothing with it, so a creature is untouched. Not before it is due.
    #[test]
    fn event_handler_0x006a25c0_event_16_uses_up_an_items_stack_and_changes_a_creature_not_at_all() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
        w.get_mut(potion).unwrap().item.as_mut().unwrap().stack = 2;
        let now = w.now;
        assert!(w.restore_plain_event(16, potion, potion, now + 1.0));
        assert!(w.restore_plain_event(16, potion, potion, now + 2.0));
        assert!(w.restore_plain_event(16, c, c, now + 1.0));
        assert!(w.next_due().is_none());
        assert_eq!(w.get(potion).unwrap().item.as_ref().unwrap().stack, 2, "not due yet");
        w.now += 1.0;
        assert!(w.next_due().is_none());
        assert_eq!(w.get(potion).unwrap().item.as_ref().unwrap().stack, 1);
        assert!(w.get(c).is_some());
        w.now += 1.0;
        assert!(w.next_due().is_none());
        assert!(w.get(potion).is_none(), "the last one destroys the item");
        assert!(w.get(c).is_some());
    }

    /// `EVENT_TYPE_ABILITY_ACQUIRED` (script.ldf), what `QueueAbilityAcquiredEvent` (0x0071A450) queues for an item ability.
    const ABILITY_ACQUIRED: i32 = 73;

    /// The hero and an active follower (both in the pool, so with party data) and an available one (in the pool, not in the
    /// active party).
    fn item_party() -> (World, u32, u32, u32) {
        let (mut w, area) = world();
        let hero = w.hero();
        let active = creature(&mut w, area);
        let idle = creature(&mut w, area);
        set_follower_state(&mut w, active, 1);
        set_follower_state(&mut w, idle, 2);
        crate::test_support::events(&mut w);
        (w, hero, active, idle)
    }

    /// An item of the item ability `ITEM` tagged `tag` put in the hero's backpack, the party's: UnequipItem (393) of an item
    /// no one holds (0x006B7690) puts it there, and the party's `OnItemAdded` (0x006313A0) follows.
    fn into_pack(w: &mut World, tag: &str) -> u32 {
        let hero = w.hero();
        let i = item(w, OBJECT_INVALID, 1, ITEM, tag, None);
        assert_eq!(
            crate::test_support::call(w, hero, UNEQUIP_ITEM, &[Value::Object(hero), Value::Object(i)]),
            [Value::Int(1)]
        );
        i
    }

    /// HasAbility (252) as a script asks it.
    fn has_ability(w: &mut World, c: u32, ability: i32) -> bool {
        crate::test_support::call(w, c, HAS_ABILITY, &[Value::Object(c), Value::Int(ability)]) == [Value::Int(1)]
    }

    /// The ABILITY_ACQUIRED events due, (to whom, ints).
    fn acquired(w: &mut World) -> Vec<(u32, Vec<i32>)> {
        crate::test_support::events(w)
            .into_iter()
            .filter(|e| e.1 == ABILITY_ACQUIRED)
            .map(|(to, _, _, ints)| (to, ints))
            .collect()
    }

    /// An item ability entering the party's pack is in each pool member's own ability list, the type-4 vector that
    /// `HasAbility` (0x0071BEC0) reads (`AddItemAbilityToMembers` 0x0062FA70 -> `AddAbility` 0x0071EAC0, its add at 0x0071EB52),
    /// and each is told once (ABILITY_ACQUIRED, int 0 the 1 of a gain, 0x0071EC97); a second item of the ability with another
    /// tag gives no member anything new to be told (the vector holds it: 0x0071EB1C).
    #[test]
    fn add_ability_0x0071eac0_an_items_ability_is_the_creatures_and_told_once() {
        let (mut w, hero, active, idle) = item_party();
        into_pack(&mut w, "potion_a");
        for c in [hero, active, idle] {
            assert!(has_ability(&mut w, c, ITEM));
        }
        let mut told = acquired(&mut w);
        told.sort();
        let mut want = vec![(hero, vec![1, ITEM]), (active, vec![1, ITEM]), (idle, vec![1, ITEM])];
        want.sort();
        assert_eq!(told, want);
        into_pack(&mut w, "potion_b");
        assert!(acquired(&mut w).is_empty());
        assert!(has_ability_source(&w, hero, ITEM, "potion_b", None));
    }

    /// The last item of an item ability leaving the pack takes the ability from every member of the active party as a whole
    /// (`RemoveItemAbilityFromMembers` 0x0062FB40: no item of the ability left, 0x0062FC5F, so `RemoveAbility` kind 3 at
    /// 0x0062FCAC): out of the vector (0x0071EFD5) and told (ABILITY_ACQUIRED with -1, 0x0071EF73). A pool member outside the
    /// active party is not asked (the loop is over the active list, +0x234) and keeps it.
    #[test]
    fn remove_item_ability_from_members_0x0062fb40_the_last_item_takes_it_from_the_active_party() {
        let (mut w, hero, active, idle) = item_party();
        let potion = into_pack(&mut w, "potion_a");
        acquired(&mut w);
        w.destroy(potion);
        assert!(!has_ability(&mut w, hero, ITEM));
        assert!(!has_ability(&mut w, active, ITEM));
        assert!(has_ability(&mut w, idle, ITEM), "not in the active party");
        let mut told = acquired(&mut w);
        told.sort();
        let mut want = vec![(hero, vec![-1, ITEM]), (active, vec![-1, ITEM])];
        want.sort();
        assert_eq!(told, want);
        // Given again, it is new to the active members only.
        into_pack(&mut w, "potion_a");
        let mut told = acquired(&mut w);
        told.sort();
        let mut want = vec![(hero, vec![1, ITEM]), (active, vec![1, ITEM])];
        want.sort();
        assert_eq!(told, want);
    }

    /// An item leaving while an item of the ability with another tag is still held lets go of its own source only
    /// (`FindAbilityItem` 0x006A6400's fallback found at 0x0062FC5F, so `RemoveAbility` kind 2, which skips the vector's erase
    /// at 0x0071EF66): the creature keeps the ability, is told nothing, and the item's tag is no source any more.
    #[test]
    fn remove_item_ability_from_members_0x0062fb40_another_tag_keeps_the_ability() {
        let (mut w, hero, ..) = item_party();
        let a = into_pack(&mut w, "potion_a");
        into_pack(&mut w, "potion_b");
        acquired(&mut w);
        w.destroy(a);
        assert!(has_ability(&mut w, hero, ITEM));
        assert!(acquired(&mut w).is_empty());
        assert!(!has_ability_source(&w, hero, ITEM, "potion_a", None));
        assert!(has_ability_source(&w, hero, ITEM, "potion_b", None));
    }

    /// A creature joining the pool takes the hero's item abilities through `AddAbility` (`AddInstancesToStats` 0x0062A8A0, each
    /// instance with a source item): they are its own and it is told of each.
    #[test]
    fn add_instances_to_stats_0x0062a8a0_a_joiner_has_and_is_told_the_heros_item_abilities() {
        let (mut w, area) = world();
        into_pack(&mut w, "potion_a");
        crate::test_support::events(&mut w);
        let late = creature(&mut w, area);
        assert!(!has_ability(&mut w, late, ITEM));
        set_follower_state(&mut w, late, 2);
        assert!(has_ability(&mut w, late, ITEM));
        assert!(has_ability_source(&w, late, ITEM, "potion_a", None));
        assert_eq!(acquired(&mut w), [(late, vec![1, ITEM])]);
    }

    /// `ForScript_GetRemainingCooldown` (0x0071CE60, used by CanUseAbility at 0x0071D126): `CooldownManager::Find` matches the ability
    /// id and the tag (0x0071CE78) for every ability type, so a cooldown kept under another tag is another entry and does not
    /// refuse an ability asked under the empty tag.
    #[test]
    fn get_remaining_cooldown_0x0071ce60_finds_the_exact_ability_and_tag_for_a_non_item_ability() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.now = 1.0;
        w.get_mut(c).unwrap().creature.cooldowns.insert(
            (MELEE_SHIELD, "other".into()),
            crate::game::combat::Cooldown {
                end: 5.0,
                duration: 4.0,
            },
        );
        item(&mut w, c, 3, -1, "shield", Some(1));
        item(&mut w, c, 5, -1, "staff", Some(0));
        let under_other_tag = reason(can_use(&mut w, c, MELEE_SHIELD, ""));
        assert!(
            !matches!(under_other_tag, Err(None)),
            "no cooldown under the empty tag: the refusal, if any, is the conditions' ({under_other_tag:?})"
        );
        w.get_mut(c).unwrap().creature.cooldowns.insert(
            (MELEE_SHIELD, String::new()),
            crate::game::combat::Cooldown {
                end: 5.0,
                duration: 4.0,
            },
        );
        assert!(can_use(&mut w, c, MELEE_SHIELD, "").is_err(), "the exact entry refuses");
    }

    /// A party's saved pack is read by `ItemLocation::LoadItemList` (0x007626C0, from `Inventory::Load` 0x00740790 after every
    /// pool member, `CCParty::Load` 0x00637D50): each item is added in the list's order through the location's `Add`
    /// (the `CALL EDX` at 0x007628F8 of the loader, `Add` 0x00762240's success tail 0x00762558 reaching the party's `OnItemAdded`
    /// 0x006313A0), so the pool is given the item abilities as an item arriving gives them. The creatures are not loading
    /// (creature +0xC58 is set only inside `CCCreature::Load` 0x006ABDC0, 0x006ABE40), so each is told of the ability, once
    /// (0x0071EC77). The first item of an ability and tag is the source; a later one of the tag is not (0x0062FACB).
    #[test]
    fn item_location_load_item_list_0x007626c0_a_saved_pack_gives_the_pool_its_item_abilities() {
        let (mut w, hero, active, idle) = item_party();
        let party = w.party();
        let saved = |tag: &str| SavedItem {
            resref: "gen_im_potion".into(),
            tag: tag.into(),
            stack: 1,
            ability: ITEM,
            ..SavedItem::default()
        };
        let mut ids = Vec::new();
        {
            let mut f = Functions::new(&mut w);
            for tag in ["potion_a", "potion_a", "potion_b"] {
                ids.push(restore_item(&mut f, party, &saved(tag), Holding::Pack).unwrap());
            }
        }
        for c in [hero, active, idle] {
            assert!(has_ability(&mut w, c, ITEM));
            assert!(has_ability_source(&w, c, ITEM, "potion_a", Some(ids[0])));
            assert!(!has_ability_source(&w, c, ITEM, "potion_a", Some(ids[1])));
            assert!(has_ability_source(&w, c, ITEM, "potion_b", Some(ids[2])));
        }
        let mut told = acquired(&mut w);
        told.sort();
        let mut want = vec![(hero, vec![1, ITEM]), (active, vec![1, ITEM]), (idle, vec![1, ITEM])];
        want.sort();
        assert_eq!(told, want);
    }

    /// A creature leaving the active party keeps its item abilities: `CCParty::Remove` (0x006377E0) calls
    /// `GuiAbilitiesRemoveIfOwner` (0x00719B50, the call at 0x006378EB) on the first active member's stats with the creature that
    /// left, and that acts only for the stats of that very creature, which the removal (0x00637828) has just taken out of the list.
    /// Nothing is taken and nobody is told.
    #[test]
    fn remove_0x006377e0_a_creature_leaving_the_active_party_keeps_its_item_abilities() {
        let (mut w, _, active, _) = item_party();
        into_pack(&mut w, "potion_a");
        acquired(&mut w);
        set_follower_state(&mut w, active, 2);
        assert!(has_ability(&mut w, active, ITEM));
        assert!(has_ability_source(&w, active, ITEM, "potion_a", None));
        assert!(acquired(&mut w).is_empty());
    }

    /// `GuiAbilitiesRemoveIfOwner` (0x00719B50) acts only when the stats are the passed creature's own (0x00719B54): the
    /// stats `CCParty::Remove` (0x006377E0) calls it on are the first remaining active member's (0x006378C3), here the
    /// hero's, which is not the creature that left. The hero keeps its item abilities with their sources, and nobody is told.
    #[test]
    fn gui_abilities_remove_if_owner_0x00719b50_the_first_active_member_keeps_its_item_abilities() {
        let (mut w, hero, active, _) = item_party();
        into_pack(&mut w, "potion_a");
        acquired(&mut w);
        set_follower_state(&mut w, active, 2);
        assert!(has_ability(&mut w, hero, ITEM));
        assert!(has_ability_source(&w, hero, ITEM, "potion_a", None));
        assert!(acquired(&mut w).is_empty());
    }

    /// A creature leaving the pool loses its party data (`RemoveFromPartyPool` 0x0063B8B0 calls `UnregisterAttributes`
    /// 0x00719B70 at 0x0063B962, which deletes it), its quick bars with it, and keeps its own abilities (nothing removes a
    /// type-4 ability). Joining again gives it new party data and the hero's item abilities (`AddToPool` 0x0063A020).
    #[test]
    fn remove_from_party_pool_0x0063b8b0_a_creature_leaving_the_pool_loses_its_party_data() {
        let (mut w, _, active, _) = item_party();
        let potion = into_pack(&mut w, "potion_a");
        w.interface.quickbars.entry(active).or_default();
        w.interface.auto_level_up.insert(active, 1);
        acquired(&mut w);
        set_follower_state(&mut w, active, 0);
        assert!(!w.interface.quickbars.contains_key(&active));
        assert!(!w.interface.auto_level_up.contains_key(&active));
        // The instances went with the party data; `HasAbilitySource` (0x0071C0A0) then asks the creature's own list, which
        // keeps the ability (0x0071C0B8).
        assert!(!w.party_state.item_abilities.contains_key(&active));
        assert!(has_ability_source(&w, active, ITEM, "potion_a", None));
        assert!(has_ability(&mut w, active, ITEM));
        assert!(acquired(&mut w).is_empty());
        set_follower_state(&mut w, active, 1);
        assert!(has_ability_source(&w, active, ITEM, "potion_a", Some(potion)));
    }

    /// `CCCreature::RaiseProjectileLaunched` (0x006AFA40): the look-at's loaded byte is cleared (0x006AFA6F) and the oldest loaded
    /// projectile popped by `CCObject::RaiseProjectileLaunched` whatever the record's ability; an ability of 0 raises no event
    /// (the gate at 0x006AFAAA), so a weapon shot's launch queues nothing for the script.
    #[test]
    fn raise_projectile_launched_0x006afa40_pops_the_queue_and_raises_no_event_for_no_ability() {
        let (mut w, area) = world();
        let caster = creature(&mut w, area);
        w.get_mut(caster)
            .unwrap()
            .creature
            .loaded
            .on_anim_event_projectile_load(70);
        w.get_mut(caster)
            .unwrap()
            .creature
            .loaded
            .on_anim_event_projectile_load(71);
        let queued = w.queue_len();
        let popped = crate::game::combat::ability::projectile_launched(
            &mut Functions::new(&mut w),
            caster,
            Some(&crate::game::combat::CastRecord::RESET),
        );
        assert_eq!(popped, Some(70));
        assert_eq!(w.queue_len(), queued, "no event for ability 0");
        assert!(!w.get(caster).unwrap().creature.loaded.look_loaded);
        assert_eq!(w.get(caster).unwrap().creature.loaded.queue, [71]);
    }

    /// The use's sub-action 8 (0x007A7440): the item is object 1 of the cast's events only for an item ability (`AbilityType` 4,
    /// 0x007A757B); a spell used with an item set leaves it invalid.
    #[test]
    fn use_ability_0x007a7440_object_1_is_the_item_only_for_an_item_ability() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
        let mut scripts = core();
        w.get_mut(c).unwrap().creature.cast = crate::game::combat::CastRecord {
            ability: SPELL,
            target: c,
            item: potion,
            ..crate::game::combat::CastRecord::RESET
        };
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        f.scripts = Some(&mut scripts);
        cast_impact(&mut f, c);
        let queued = w.next_due().expect("queued");
        assert_eq!(queued.event.objects[1], OBJECT_INVALID);
    }

    /// 0x007A747A: a use by an object that is not a creature fails -3 (`COMMAND_FAILED_INVALID_DATA`); the exe asks no health of
    /// the creature, so a dead one goes on.
    #[test]
    fn use_ability_0x007a7440_a_non_creature_fails_invalid_data_and_a_dead_creature_goes_on() {
        let (mut w, area) = world();
        let door = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let c = creature(&mut w, area);
        crate::test_support::set_health(&mut w, c, 0.0);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert_eq!(
            cast_start(&mut f, door, SPELL, c, OBJECT_INVALID),
            Err(crate::game::commands::INVALID_DATA)
        );
        assert_eq!(cast_start(&mut f, c, SPELL, c, OBJECT_INVALID), Ok(()));
    }

    /// 0x007A7509..0x007A7553: a Range 0 ability at another creature out of striking reach fails -1 before CAST_START. The
    /// reach is not asked for no target (-1, 0x007A7509), the caster itself (0x007A7518), a Range other than 0 (0x007A7537)
    /// or an object that is not a creature (`InStrikingReach` 0x006A3DC0 answers 1 where its type byte is not 6).
    #[test]
    fn use_ability_0x007a7440_a_range_0_ability_at_a_creature_out_of_reach_fails() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let far = creature(&mut w, area);
        w.get_mut(far).unwrap().position = Vec3::new(50.0, 0.0, 0.0);
        let near = creature(&mut w, area);
        w.get_mut(near).unwrap().position = Vec3::new(1.0, 0.0, 0.0);
        let lever = w.add(ObjectType::Placeable, "l", "l", area, Vec3::new(50.0, 0.0, 0.0));
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert_eq!(
            cast_start(&mut f, c, MELEE_SHIELD, far, OBJECT_INVALID),
            Err(crate::game::combat::attack::FAILED)
        );
        for target in [near, lever, c, OBJECT_INVALID] {
            assert_eq!(
                cast_start(&mut f, c, MELEE_SHIELD, target, OBJECT_INVALID),
                Ok(()),
                "target {target}"
            );
        }
        assert_eq!(cast_start(&mut f, c, SPELL, far, OBJECT_INVALID), Ok(()));
    }

    /// 0x007A74DA comes before the reach (0x007A74FE on): a disabled caster's Range 0 use at a creature out of reach fails
    /// -8, not -1.
    #[test]
    fn use_ability_0x007a7440_the_disabled_test_comes_before_the_reach() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let far = creature(&mut w, area);
        w.get_mut(far).unwrap().position = Vec3::new(50.0, 0.0, 0.0);
        flags(&mut w, c, crate::game::effects::FLAG_DISABLE_ITEMS);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        assert_eq!(
            cast_start(&mut f, c, ITEM, far, OBJECT_INVALID),
            Err(crate::game::combat::ability::DISABLED)
        );
    }

    /// An item ability's impact used by a creature outside the party is queued (0x007A781A) and the use lets go of no
    /// reservation: only the at-once path releases it (0x007A77F1).
    #[test]
    fn use_ability_0x007a7440_a_queued_item_impact_keeps_the_items_reservation() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
        w.get_mut(potion).unwrap().item.as_mut().unwrap().reservations.push(c);
        w.get_mut(c).unwrap().creature.cast = crate::game::combat::CastRecord {
            ability: ITEM,
            target: c,
            item: potion,
            ..crate::game::combat::CastRecord::RESET
        };
        let mut scripts = core();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        f.scripts = Some(&mut scripts);
        cast_impact(&mut f, c);
        let queued = w.next_due().expect("queued");
        assert_eq!(queued.event.kind, crate::game::combat::ability::ABILITY_CAST_IMPACT);
        assert_eq!(queued.event.objects[1], potion);
        assert_eq!(w.get(potion).unwrap().item.as_ref().unwrap().reservations, [c]);
    }

    /// `EffectMatcher::VfxIs` (0x00742D10): `CDataArrays::GetInteger(2)` on the effect's engine arguments (0x00742D19), compared with
    /// the row (0x00742D20). A use's end takes off the conjure effect whose engine int 2 is the row, whatever its script int 0 holds.
    #[test]
    fn effect_matcher_vfx_is_0x00742d10_compares_the_engine_int_2_not_the_script_int_0() {
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        let id = add_conjure_effect(&mut f, c, 12, SPELL, 1500);
        for e in w.get_mut(c).unwrap().effects.iter_mut().filter(|e| e.id == id) {
            assert_eq!(
                e.engine.ints.get(2),
                Some(&12),
                "the native visual's start wrote the row there"
            );
            e.ints[0] = 99;
        }
        let listed = |w: &World| w.get(c).unwrap().effects.iter().any(|e| e.id == id && !e.invalid);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        remove_visual_effects(&mut f, c, 99, SPELL);
        assert!(listed(&w), "the script int 0 is not what is compared");
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        remove_visual_effects(&mut f, c, 12, SPELL);
        assert!(!listed(&w), "the engine int 2 is");
    }

    /// `CCCreatureStats::SetAbilityGuiAttribute` (0x00719A40) over `CreatureAbilities::FindInstance` (0x0062AF90): the ability's Status
    /// is written only where the stats have their `CreatureAbilities` and an instance is found in the list of the ability's type: the
    /// creature's own abilities for a spell or mode, its item-ability instances (`GetInstanceList(4)`, 0x00629F90) for an item's.
    #[test]
    fn set_ability_gui_attribute_writes_only_for_an_instance_of_a_creature_with_party_data() {
        use crate::game::{combat::ability::find_instance, party::item_abilities::ItemInstance};
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let o = w.get_mut(c).unwrap();
        o.abilities.add_ability(MODE);
        o.creature.modal.push(MODE);
        let data: Option<&dyn Data> = Some(&Rows);
        assert!(find_instance(&w, data, c, MODE));
        assert!(!find_instance(&w, data, c, SPELL), "a spell the creature does not have");
        assert!(!find_instance(&w, data, c, 99), "no AbilityType");
        let o = w.get_mut(c).unwrap();
        assert!(
            !o.set_ability_gui_attribute(false, true, MODE, 0),
            "no CreatureAbilities"
        );
        assert!(
            !o.set_ability_gui_attribute(true, false, SPELL, 0),
            "no instance of the ability"
        );
        assert_eq!(
            o.creature.ability_status(MODE),
            1,
            "nothing written: the mode's own Status"
        );
        assert!(o.set_ability_gui_attribute(true, true, MODE, 0));
        assert_eq!(o.creature.ability_status(MODE), 0);
        // An item's ability is found in the item instances, not in the creature's abilities.
        assert!(!find_instance(&w, data, c, ITEM));
        w.party_state.item_abilities.insert(
            c,
            vec![ItemInstance {
                ability: ITEM,
                tag: "ring".into(),
                item: 5,
            }],
        );
        assert!(find_instance(&w, data, c, ITEM));
        let o = w.get_mut(c).unwrap();
        assert!(o.set_ability_gui_attribute(true, true, ITEM, 1));
        assert_eq!(o.creature.ability_status(ITEM), 1);
    }

    /// Abilities 100 + t, each of `AbilityType` t, for t in 1..=5 (5 is past the item type, 4).
    struct ByType;

    impl Data for ByType {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == crate::TABLE_ABILITIES && column == "AbilityType" && (101..=105).contains(&row))
                .then_some(row - 100)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The ability of `AbilityType` `kind` in [`ByType`].
    fn of_type(kind: i32) -> i32 {
        100 + kind
    }

    /// Gives `c` an item instance of `ability`, as the party's item abilities hold it.
    fn give_item_instance(w: &mut World, c: u32, ability: i32) {
        w.party_state.item_abilities.entry(c).or_default().push(ItemInstance {
            ability,
            tag: "ring".into(),
            item: 5,
        });
    }

    /// `CreatureAbilities::GetInstanceList` (0x00629F90, case 4 at 0x00629FAF): an item's ability is looked up in the creature's
    /// item-ability instances (+0x94), not in its own abilities.
    #[test]
    fn get_instance_list_looks_up_an_item_ability_in_the_item_instances() {
        use crate::game::combat::abilities::ITEM;
        use crate::game::combat::ability::find_instance;
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        let data: Option<&dyn Data> = Some(&ByType);
        w.get_mut(c).unwrap().abilities.add_ability(of_type(ITEM));
        assert!(
            !find_instance(&w, data, c, of_type(ITEM)),
            "held as the creature's own ability, not as an item's instance"
        );
        give_item_instance(&mut w, c, of_type(ITEM));
        assert!(find_instance(&w, data, c, of_type(ITEM)));
    }

    /// `CreatureAbilities::GetInstanceList` (0x00629F90, cases 2 and 3 at 0x00629FA9 and 0x00629FA3): a spell or a skill is
    /// looked up in the creature's own abilities: found where the creature has it, never from an item's instance of it.
    #[test]
    fn get_instance_list_looks_up_a_spell_or_skill_in_the_creatures_abilities() {
        use crate::game::combat::abilities::{SKILL, SPELL};
        use crate::game::combat::ability::find_instance;
        for kind in [SPELL, SKILL] {
            let (mut w, area) = world();
            let c = creature(&mut w, area);
            let data: Option<&dyn Data> = Some(&ByType);
            give_item_instance(&mut w, c, of_type(kind));
            assert!(
                !find_instance(&w, data, c, of_type(kind)),
                "type {kind}: an item's instance is not in this list"
            );
            w.get_mut(c).unwrap().abilities.add_ability(of_type(kind));
            assert!(find_instance(&w, data, c, of_type(kind)), "type {kind}");
        }
    }

    /// `CreatureAbilities::GetInstanceList` (0x00629F90, the default at 0x00629FB8, reached by the `JA` at 0x00629F9A for any type
    /// past 4): a talent, or a type past the item's, is looked up in the default list, the creature's own abilities.
    #[test]
    fn get_instance_list_looks_up_any_other_type_in_the_default_list() {
        use crate::game::combat::abilities::{ITEM, TALENT};
        use crate::game::combat::ability::find_instance;
        for kind in [TALENT, ITEM + 1] {
            let (mut w, area) = world();
            let c = creature(&mut w, area);
            let data: Option<&dyn Data> = Some(&ByType);
            give_item_instance(&mut w, c, of_type(kind));
            assert!(
                !find_instance(&w, data, c, of_type(kind)),
                "type {kind}: an item's instance is not in the default list"
            );
            w.get_mut(c).unwrap().abilities.add_ability(of_type(kind));
            assert!(find_instance(&w, data, c, of_type(kind)), "type {kind}");
        }
    }

    /// `CreatureAbilities::FindInstance` (0x0062AF90): an ability whose `GetAbilityType` (0x00719990) is 0, here one with no
    /// abi_base row, has no instance (0x0062AFA5), though the creature holds it and has an item's instance of it.
    #[test]
    fn find_instance_0x0062af90_an_ability_of_no_type_has_none() {
        use crate::game::combat::ability::{find_instance, get_ability_gui_info};
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.interface.quickbars.entry(c).or_default();
        let data: Option<&dyn Data> = Some(&ByType);
        let untyped = of_type(0);
        w.get_mut(c).unwrap().abilities.add_ability(untyped);
        give_item_instance(&mut w, c, untyped);
        assert!(!find_instance(&w, data, c, untyped));
        assert_eq!(get_ability_gui_info(&w, data, c, untyped, ""), None);
        assert_eq!(get_ability_gui_info(&w, data, c, untyped, "ring"), None);
    }

    /// Two item instances of one item ability, two tags.
    fn two_item_instances(w: &mut World, c: u32, ability: i32) {
        w.party_state.item_abilities.insert(
            c,
            vec![
                ItemInstance {
                    ability,
                    tag: "a".into(),
                    item: 5,
                },
                ItemInstance {
                    ability,
                    tag: "b".into(),
                    item: 6,
                },
            ],
        );
    }

    /// `FindInstance` (0x0062AF90) over `FindInList` (0x0062A300): with no tag, the first instance of the item ability in
    /// the item-ability list (0x0062A365 taken), given by its `SourceItem`.
    #[test]
    fn find_instance_0x0062af90_no_tag_finds_the_first_item_instance() {
        use crate::game::combat::abilities::ITEM;
        use crate::game::combat::ability::get_ability_gui_info;
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.interface.quickbars.entry(c).or_default();
        let data: Option<&dyn Data> = Some(&ByType);
        two_item_instances(&mut w, c, of_type(ITEM));
        assert_eq!(get_ability_gui_info(&w, data, c, of_type(ITEM), ""), Some(5));
    }

    /// `FindInstance` (0x0062AF90) with a tag: the instance whose tag equals it without case (`EqualsNoCase`, 0x0062A37B), not
    /// the ability's first; a tag no instance has finds none.
    #[test]
    fn find_instance_0x0062af90_a_tag_finds_its_own_instance_without_case() {
        use crate::game::combat::abilities::ITEM;
        use crate::game::combat::ability::get_ability_gui_info;
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.interface.quickbars.entry(c).or_default();
        let data: Option<&dyn Data> = Some(&ByType);
        two_item_instances(&mut w, c, of_type(ITEM));
        assert_eq!(get_ability_gui_info(&w, data, c, of_type(ITEM), "B"), Some(6));
        assert_eq!(get_ability_gui_info(&w, data, c, of_type(ITEM), "a"), Some(5));
        assert_eq!(get_ability_gui_info(&w, data, c, of_type(ITEM), "c"), None);
    }

    /// A creature's own ability's instance has no item tag (+0xC8 empty): `FindInstance` (0x0062AF90) finds it with no tag, its
    /// `SourceItem` none, and not with a tag (`EqualsNoCase` against the empty tag fails, 0x0062A382).
    #[test]
    fn find_instance_0x0062af90_a_creatures_own_ability_is_not_found_by_a_tag() {
        use crate::game::combat::abilities::SPELL;
        use crate::game::combat::ability::get_ability_gui_info;
        let (mut w, area) = world();
        let c = creature(&mut w, area);
        w.interface.quickbars.entry(c).or_default();
        let data: Option<&dyn Data> = Some(&ByType);
        w.get_mut(c).unwrap().abilities.add_ability(of_type(SPELL));
        assert_eq!(
            get_ability_gui_info(&w, data, c, of_type(SPELL), ""),
            Some(OBJECT_INVALID)
        );
        assert_eq!(get_ability_gui_info(&w, data, c, of_type(SPELL), "ring"), None);
    }

    /// `CCCreatureStats::RemoveAbility` 0x0071EF00 (script command 254, 0x00669BA2): the party's tracking is worked out again
    /// only for a held ability, and only for a creature in the party (`IsInParty`, tested at 0x0071EFF6): one outside it, or one
    /// that does not hold the ability, leaves the stored tracking as it is.
    #[test]
    fn remove_ability_0x0071eff6_works_out_the_tracking_only_for_a_held_ability_of_a_party_member() {
        const SURVIVAL_RANK_ONE: i32 = 100_051;
        let (mut w, area) = world();
        let member = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let outsider = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        set_follower_state(&mut w, member, 1);
        for c in [member, outsider] {
            w.get_mut(c).unwrap().abilities.add_ability(SURVIVAL_RANK_ONE);
        }
        let stale = |w: &mut World| w.survival.rank = 3;
        let remove = |w: &mut World, c: u32, ability: i32| {
            crate::test_support::call(w, c, REMOVE_ABILITY, &[Value::Object(c), Value::Int(ability)]);
        };
        stale(&mut w);
        remove(&mut w, outsider, SURVIVAL_RANK_ONE);
        assert_eq!(w.survival.rank, 3, "outside the party: not worked out");
        stale(&mut w);
        remove(&mut w, member, SURVIVAL_RANK_ONE + 1);
        assert_eq!(w.survival.rank, 3, "not held: not worked out");
        remove(&mut w, member, SURVIVAL_RANK_ONE);
        assert_eq!(w.survival.rank, 0, "a held ability of a member: worked out again");
    }
}
