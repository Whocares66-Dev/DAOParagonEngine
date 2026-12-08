use super::{Aim, AimInfo, Parts};
use crate::math::Vec3;
use crate::random::Randoms;
use crate::world::game::Data;

/// m2da_base's table 105 (`globals.gda`).
pub(super) const TABLE_GLOBALS: i32 = 105;

/// The globals table's numbers the glances read (`GetGlobalFloat` of table 105, column Value; 0x00A2CD70): rows 0 and 1
/// the time between decisions in ms, 2 the percent chance to look at the player, 3 to 6 the turn speed multipliers'
/// ranges, 9 and 10 the distance limits of the player-select and nearby-NPC slots. A row the install lacks reads 0, as
/// the exe's default is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Globals {
    pub min_time: f32,
    pub max_time: f32,
    pub percent_player: f32,
    pub look_speed: (f32, f32),
    pub away_speed: (f32, f32),
    pub player_select_distance: f32,
    pub nearby_distance: f32,
    /// Rows 7 and 8 (`MIN_/MAX_DELAY_BEFORE_PLAYER_LOOKAT`, ms): the wait before the controlled creature looks at the
    /// object under the cursor (`GameModeExplore::UpdateCursorShape` 0x0070FED1-0x0070FF7C).
    pub hover_delay: (f32, f32),
}

impl Globals {
    pub fn load(data: &dyn Data) -> Self {
        let g = |row: i32| data.m2da_float(TABLE_GLOBALS, "Value", row, "").unwrap_or(0.0);
        Self {
            min_time: g(0),
            max_time: g(1),
            percent_player: g(2),
            look_speed: (g(3), g(4)),
            away_speed: (g(5), g(6)),
            player_select_distance: g(9),
            nearby_distance: g(10),
            hover_delay: (g(7), g(8)),
        }
    }

    /// The shipped globals.gda's values, for a test.
    pub fn shipped() -> Self {
        Self {
            min_time: 1500.0,
            max_time: 4000.0,
            percent_player: 70.0,
            look_speed: (0.75, 1.0),
            away_speed: (0.4, 0.6),
            player_select_distance: 25.0,
            nearby_distance: 5.0,
            hover_delay: (250.0, 500.0),
        }
    }

    /// The squared distance limits of the four candidate slots (`InitializeLookAtThresholds` 0x006C9E80, the array at
    /// 0x00C35784): the attack target's and slot 1's 65505.0, the player-select's and the nearby NPC's the globals
    /// squared.
    pub fn slot_limits(&self) -> [f32; 4] {
        [
            SLOT_LIMIT,
            SLOT_LIMIT,
            self.player_select_distance * self.player_select_distance,
            self.nearby_distance * self.nearby_distance,
        ]
    }
}

/// The squared distance of the first two slots (0x477FE100 = 65505.0, about 256 m).
pub const SLOT_LIMIT: f32 = 65505.0;

/// What `LookAt::FillAttackTargetSlot` (0x006CACD0) makes of a creature's attack-target slot (slot 0): `slot` the
/// object it holds (the creature's attack target, the combat data's +4, none for -1), and `aim` the `aimInfo` it fills.
/// A loaded shot's front projectile (+0x158's queue) decides: with a target (its +0x4C0 not -1) the slot is that id,
/// even for an object gone from the world, and `aim.hook` its +0x4A8; with none the slot is the creature itself and
/// `aim.point` the projectile's destination (+0x4E0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AttackSlot {
    pub slot: Option<u32>,
    pub aim: AimInfo,
}

pub fn attack_slot(world: &crate::world::World, creature: u32) -> AttackSlot {
    let (Some(_), Some(loaded)) = (world.get(creature), world.loaded_shots(creature)) else {
        return AttackSlot::default();
    };
    let projectile = loaded.queue.first().and_then(|&id| world.projectile(id));
    attack_slot_from_target(
        creature,
        world.creature(creature).and_then(|c| c.combat.attack_target()),
        projectile,
    )
}

/// Fill the attack slot from the combat target and the projectile at the front of the loaded shots queue.
pub fn attack_slot_from_target(
    creature: u32,
    target: Option<u32>,
    projectile: Option<&crate::game::effects::projectiles::Projectile>,
) -> AttackSlot {
    match projectile {
        None => AttackSlot {
            slot: target,
            aim: AimInfo::default(),
        },
        Some(p) if p.target != crate::scripting::value::OBJECT_INVALID => AttackSlot {
            slot: Some(p.target),
            aim: AimInfo {
                hook: p.hook,
                point: None,
            },
        },
        Some(p) => AttackSlot {
            slot: Some(creature),
            aim: AimInfo {
                hook: 0,
                point: Some(p.point),
            },
        },
    }
}

/// The four candidate slots in order (attack target, 1, player-select, glance), the first whose object is under its
/// slot's squared distance limit ([`Globals::slot_limits`], tested strictly) and in front of the creature: the dot
/// product of `forward` (`LookAt:: Update` 0x006CAD80, 0x006CAFBA to 0x006CB0A8: (0, 1, 0) turned by the orientation
/// times the eye offset, [`Aim::place`]) and the unit direction to the object's eyes (`Vector3::Normalized` 0x00451A30,
/// so a direction under 1 mm is (1, 0, 0)) is above 0. Each slot comes with its object's eyes (none for an empty slot).
/// The place of the one chosen is what the look-at is given as its target (`SetTargetPosition` 0x006CA100);
/// `Aim::recompute` makes the angles.
pub fn pick(eye: Vec3, forward: Vec3, slots: [Option<Vec3>; 4], limits: [f32; 4]) -> Option<Vec3> {
    slots.into_iter().zip(limits).find_map(|(place, limit)| {
        let p = place?;
        let d = p - eye;
        let near = (d.x * d.x + d.y * d.y + d.z * d.z) < limit;
        let way = d.normalized();
        let ahead = forward.dot(way) > 0.0;
        (near && ahead).then_some(p)
    })
}

/// `LookAt::SetTargetSlot` (0x006CA950, through `CCCreature::SetLookAtTarget` 0x0069EAA0): what a look-at slot
/// (+0x14C + 4 x slot) holds when `object` is put in it by the creature `own`: the object, but none where it is the
/// creature itself (-1 stored, 0x006CA963 to 0x006CA969), so a creature is never its own target.
pub fn set_target_slot(own: u32, object: u32) -> Option<u32> {
    (object != own).then_some(object)
}

/// What the cursor's hover does to the controlled creature's look-at slot 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot2 {
    /// `SetLookAtTarget(id, 2)`.
    Set(u32),
    /// `SetLookAtTarget(-1, 2)`.
    Clear,
}

/// The explore mode's cursor hover timer (`GameModeExplore::UpdateCursorShape` 0x0070F600, 0x0070FE21-0x0070FF82):
/// +0x9C the object hovered last frame and +0xB0 the countdown, in ms, to looking at it. Slot 2's other writer is
/// `SelectTarget` (0x0070D147); the last of the two wins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorHover {
    pub(super) hovered: Option<u32>,
    /// +0xB0: ms left; -1 once the look was given (not repeated).
    pub(super) countdown: i32,
}

impl CursorHover {
    /// One frame with `under` the object under the cursor (+0xCC, with its stealth word +0x7F0 nonzero as the flag),
    /// none when the cursor is on the ground or the interface. The same object counts the delay down by the frame's ms
    /// (truncated, 0x0070FE5E) and, a frame after it is at 0, gives the look, once; another object is remembered with a
    /// fresh delay, `RandomBelow(max - min) + min` ms (globals rows 8 and 7), unless it is stealthed, which clears the
    /// look.
    pub fn update(
        &mut self,
        dt: f32,
        under: Option<(u32, bool)>,
        globals: &Globals,
        rng: &mut Randoms,
    ) -> Option<Slot2> {
        let Some((id, stealthed)) = under else {
            return self.clear_cursor_look_target();
        };
        if self.hovered == Some(id) {
            // 0x0070FE4F: a countdown of 1 or more is counted down by the step's ms (`FMUL` by 1000.0, 0x00AEBC00,
            // `_ftol`'s truncation, 0x0070FE58) and held at 0 (0x0070FE67 to 0x0070FE74), the look not given in that
            // frame; a countdown of 0 gives it (0x0070FE7F to 0x0070FE9E) and goes to -1.
            if self.countdown > 0 {
                self.countdown = (self.countdown - (dt * 1000.0) as i32).max(0);
            } else if self.countdown == 0 {
                self.countdown = -1;
                return Some(Slot2::Set(id));
            }
            return None;
        }
        self.hovered = Some(id);
        if stealthed {
            return self.clear_cursor_look_target();
        }
        let (least, most) = (globals.hover_delay.0 as i32, globals.hover_delay.1 as i32);
        self.countdown = rng.random_below((most - least).max(0) as u32) as i32 + least;
        None
    }

    /// `ClearCursorLookTarget` (0x0070BF00): with an object remembered, forgets it and clears slot 2; else nothing (so
    /// the cursor never undoes what `SelectTarget` put there). Called too from the mode's enter and leave.
    pub fn clear_cursor_look_target(&mut self) -> Option<Slot2> {
        self.hovered.take().map(|_| Slot2::Clear)
    }
}

/// A creature's glances (`LookAt::Update` 0x006CAD80): who it looks at (slot 3) and the milliseconds to its next
/// decision; the multiplier it draws on its turn speeds is kept by the parts (`PartLookAtController::speedMultiplier`,
/// [`Parts::set_turn_speed_multiplier`]). Its random numbers are the engine's two streams ([`Randoms`]): the
/// decision's roll and the time to the next from the shared stream (`RandomBelow` 0x0053DF70), the multiplier on
/// gaining a target from the look-at's own (`s_randomSeed`, 0x00C35780) and on losing one from the shared stream again
/// (`RandomUnitFloat` 0x0053DEF0).
#[derive(Clone, Debug, Default)]
pub struct Glance {
    /// The object it glances at (slot 3 of the four candidate slots, `LookAt::SetTargetSlot` 0x006CA950).
    pub target: Option<u32>,
    /// +0x148: the milliseconds to its next glance decision (the made look-at has 0, so the first frame decides).
    pub next: i32,
}

impl Glance {
    /// The glance decision of the automatic mode: the controlled creature has none (its slot 3 is cleared); a creature
    /// whose slot 3 is empty or the controlled creature's counts its countdown down (the frame's milliseconds,
    /// truncated) and at 0 rolls 0 to 99: under the percent chance (70) it looks at the controlled creature if it was
    /// not, and under half of it goes on looking if it was; otherwise it looks away. The next decision is a draw below
    /// the span of the two times, plus the least (1500 to 3999 ms). A slot 3 holding anything else is left alone and
    /// counts nothing.
    pub fn decide(&mut self, dt: f32, controlled: bool, player: u32, globals: &Globals, rng: &mut Randoms) {
        if controlled {
            self.target = None;
            return;
        }
        if self.target.is_some() && self.target != Some(player) {
            return;
        }
        if self.next >= 1 {
            // The float dt times the double 1000 (0x006CAF47), truncated (`_ftol2_sse` 0x008E34F0).
            self.next -= (f64::from(dt) * 1000.0) as i32;
            return;
        }
        let roll = rng.random_below(100) as i32;
        let percent = globals.percent_player as i32;
        let looking = self.target == Some(player);
        let keep = if looking { roll < percent >> 1 } else { roll < percent };
        self.target = keep.then_some(player);
        let (least, most) = (globals.min_time as i32, globals.max_time as i32);
        self.next = rng.random_below((most - least).max(0) as u32) as i32 + least;
    }

    /// The tail of `LookAt::Update` (0x006CAD80, 0x006CB1AB to 0x006CB2FC), run by every update of a near owner
    /// whatever the mode (the mode 1 block only finds the target, 0x006CAE34): the multiplier on the turn speeds is
    /// drawn as a target is acquired (`least + (most - least) * r` of the look-at's own stream, 0.75 to 1) or lost (0.4
    /// to 0.6, the shared stream's unit), against whether the aim had one (+0x130, [`Aim::is_aimed`], which a far
    /// update's `SetTargetPosition` clears too), and set on the parts (`SetTurnSpeedMultiplier` 0x006C9F10); then the
    /// target is the aim's (`SetTargetPosition` 0x006CA100 at 0x006CB2FC). Returns the multiplier when one was drawn.
    /// The two globals are floats and so is the unit (stored as one at 0x006CB221 and 0x0053DF1A), but their
    /// difference, its product with the unit and the sum are carried in double (the `FSTP double` at 0x006CB1EE,
    /// 0x006CB229, 0x006CB2AE and 0x006CB2BE) and rounded to a float once, at the end (0x006CB247, 0x006CB2DC).
    pub fn acquire(
        &self,
        aim: &mut Aim,
        parts: &mut Parts,
        target: Option<Vec3>,
        globals: &Globals,
        rng: &mut Randoms,
    ) -> Option<f32> {
        let between = |(least, most): (f32, f32), unit: f32| {
            (f64::from(least) + (f64::from(most) - f64::from(least)) * f64::from(unit)) as f32
        };
        let had = aim.is_aimed();
        let changed = if !had && target.is_some() {
            Some(between(globals.look_speed, rng.look_at_unit()))
        } else if had && target.is_none() {
            Some(between(globals.away_speed, rng.random_unit_float()))
        } else {
            None
        };
        if let Some(k) = changed {
            parts.set_turn_speed_multiplier(k);
        }
        aim.set_target_position(target);
        changed
    }
}
