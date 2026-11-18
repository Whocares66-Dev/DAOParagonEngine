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

use crate::game::abilities::gate::can_use_ability;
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
    let flags = crate::game::effects::queries::effects_flags(world, data, caster);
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
    crate::game::effects::queries::effects_flags(world, data, caster) & disabled_mask(ability_type) != 0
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
    can_use_ability(f, caster, ability, "")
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
    if f.game.world.get(caster).is_none() || f.game.world.creature_dead(caster) {
        return Err((FAILED, "the caster is gone or dead".into()));
    }
    if f.game
        .world
        .get(caster)
        .is_some_and(|o| o.kind != crate::world::state::object::ObjectType::Creature)
    {
        return Err((FAILED, "the caster is not a creature".into()));
    }
    let row = f
        .game
        .tables
        .and_then(|d| AbilityRow::read(d, ability))
        .ok_or_else(|| (FAILED, "the ability has no readable row in abi_base".to_owned()))?;
    let (item, item_tag) = if row.ability_type == ITEM_TYPE {
        let item = item_for_use(f.game.world, caster, ability, tag, given).ok_or_else(|| {
            (
                FAILED,
                "no item of that ability (and tag) in the caster's inventory".to_owned(),
            )
        })?;
        (item, f.game.world.get(item).map(|o| o.tag.clone()).unwrap_or_default())
    } else {
        (OBJECT_INVALID, String::new())
    };
    can_use_ability(f, caster, ability, &item_tag).map_err(|r| (r.status, r.why))?;
    Ok((row, item))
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
    let world = &*f.game.world;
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
    let world = &mut *f.game.world;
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
        i32::from(int("AbilityType") == crate::game::abilities::held::SPELL)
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
        area: f.game.world.get(caster).map_or(OBJECT_INVALID, |o| o.area),
        position: at,
        facing: 0.0,
        orientation: None,
    };
    // The owner's creature absent: -3 (`LEA EAX,[ESI-3]` at 0x007A8432, the same answer as the conjure's, [`NOT_A_CREATURE`]).
    if f.game.world.get(caster).is_none() {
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
        f.game
            .print(format!("COMMAND_PENDING (ability {ability}) of {caster}: {error}"));
    }
    // `SetAbilityGuiAttribute(ability, 0)` (0x007A858A, past the event and before the item's reservation): the quickbar's toggle of
    // the ability is reset whatever the answer.
    let has_party_data = crate::gui::quickbar::has_party_data(f.game.world, caster);
    let found = find_instance(f.game.world, f.game.tables, caster, ability);
    if let Some(o) = f.game.world.get_mut(caster) {
        o.set_ability_gui_attribute(has_party_data, found, ability, 0); // 0x007A8585 (the call at 0x007A858A)
    }
    // An item ability holds its item's place for the caster (0x007A859A..0x007A8640) before the answer is looked at: a refusal
    // leaves it, as the use's end lets it go; an item that is not the caster's or a stack used in full fails the use.
    let answer = f.game.world.get(caster).map(|o| o.command_result);
    let item_ability = f
        .game
        .tables
        .is_some_and(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", ability, "") == Some(ITEM_TYPE));
    if item_ability && !crate::game::items::can_use::reserve_for_use(f.game.world, caster, item) {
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
    (tag.is_empty() && world.get(who).is_some_and(|o| o.abilities.holds(ability)))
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
    let ray = if f.game.world.get(target).is_some() {
        crate::game::combat::attack::line_of_sight::attack_sight_ray(f, caster, target).map(|r| (r, target))
    } else {
        crate::game::combat::attack::line_of_sight::point_sight_ray(f.game.world, caster, point)
            .map(|r| (r, crate::game::combat::attack::line_of_sight::NO_IGNORE))
    };
    let Some((ray, ignore)) = ray else { return false };
    f.game
        .tables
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
    if f.game
        .world
        .get(caster)
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Creature)
    {
        return Err(crate::game::commands::INVALID_DATA);
    }
    let row = f.game.tables.and_then(|d| AbilityRow::read(d, ability)).ok_or(FAILED)?;
    if crate::game::effects::queries::effects_flags(f.game.world, f.game.tables, caster)
        & disabled_mask(row.ability_type)
        != 0
    {
        return Err(DISABLED);
    }
    if row.range == 0
        && target != caster
        && f.game.world.get(target).is_some()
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
        f.game
            .print(format!("ABILITY_CAST_START (ability {ability}) of {caster}: {error}"));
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
            area: f.game.world.get(caster).map_or(OBJECT_INVALID, |o| o.area),
            position: record.point,
            facing: 0.0,
            orientation: None,
        }];
        if let Err(error) = f.handle_event(caster, e, ABILITY_CORE) {
            f.game
                .print(format!("PROJECTILE_LAUNCHED (ability {ability}) of {caster}: {error}"));
        }
    }
    f.game.world.get_mut(caster).and_then(|o| o.creature.loaded.launched())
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
/// the use's end. The at-once impact is [`Functions::run_event_script`]'s.
pub fn cast_impact(f: &mut Functions<'_>, caster: u32) {
    let record = f.game.world.get(caster).map_or(CastRecord::RESET, |o| o.creature.cast);
    let item_ability = f
        .game
        .tables
        .and_then(|d| d.m2da_int(TABLE_ABILITIES, "AbilityType", record.ability, ""))
        .unwrap_or(0)
        == ITEM_TYPE;
    let mut e = EventData::new(ABILITY_CAST_IMPACT);
    e.creator = caster;
    let item_object = if item_ability { record.item } else { OBJECT_INVALID };
    e.objects = vec![caster, item_object, record.target];
    e.ints = vec![record.ability, record.resistance];
    e.locations = vec![Location {
        area: f.game.world.get(caster).map_or(OBJECT_INVALID, |o| o.area),
        position: record.point,
        facing: 0.0,
        orientation: None,
    }];
    let active_member = crate::game::party::membership::is_active_party_member(f.game.world, caster);
    if !(item_ability && active_member) || f.game.scripts.is_none() {
        queue_impact(f.game.world, caster, e);
        if item_ability && active_member {
            crate::game::items::can_use::release_for_use(f.game.world, caster, record.item);
        }
        return;
    }
    let name = crate::scripting::events::event_script(
        f.game.world,
        f.game.tables,
        caster,
        ABILITY_CAST_IMPACT,
        Some(ABILITY_CORE),
    );
    if let Err(error) = f.deliver(caster, e, &name) {
        f.game.print(format!(
            "ABILITY_CAST_IMPACT (ability {}) of {caster}: {error}",
            record.ability
        ));
    }
    crate::game::items::can_use::release_for_use(f.game.world, caster, record.item);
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
/// - vector 0 the projectile's own position (+0x120, 0x007E7283), vector 1 its model's Y axis, the flight's direction
///   (`GetModelRotation` 0x007E6D80, `Quaternion::GetYAxis` 0x004CBD30, `SetVector(1, ..)`), each a
///   location's position here, the one part of an event's location `GetEventLocation` (0x00658470) reads;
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
            position: flying.heading(),
            facing: 0.0,
            orientation: None,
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

/// The events a save can hold for a creature or an item, as their handlers take them (`CCCreature::EventHandler`
/// 0x006A25C0, `CCItem::EventHandler` 0x00753B10), and the AI event queue's save and load (`CAIEvent::WriteToSave`
/// 0x0079BF10, `CAIEvent::ReadFromSave` 0x0079C0C0, `AIMaster::Load` 0x0064AAD0): left here for the scripting events'
/// and the creature's rollouts when the abilities' tests moved to game/abilities/contract_tests.
#[cfg(test)]
mod abilities_tests {
    use crate::game::items::ItemData;
    use crate::game::items::ItemTemplate;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    const ITEM: i32 = 20;

    /// A creature in `area`, alive (health 10).
    fn creature(w: &mut World, area: u32) -> u32 {
        let c = crate::test_support::creature(w, area, 0, Vec3::ZERO);
        crate::test_support::set_health(w, c, 10.0);
        c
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
        w.put_in_area(receiver, OBJECT_INVALID);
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
}
