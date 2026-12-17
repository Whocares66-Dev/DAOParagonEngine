//! Physics controller sizing, lifetime, and capsule geometry.

use crate::game::combat::{CreatureData, decay};
use crate::game::effects::{EffectList, death};
use crate::game::party::membership;
use crate::math::Vec3;
use crate::world::creature::records::Extents;
use crate::world::game::Data;
use crate::world::properties::{is_dead_creature, set::CreatureProperties};
use crate::world::state::activity::Activity;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::script_variables::ScriptState;
use crate::world::{World, objects};

/// The most the creature's height is taken as (0x0069EE10's cap, the double at 0x00B0F310 and the float at 0x00B0F30C).
const HEIGHT_CAP: f32 = 1.7;

/// `CCCreature::GetControllerHeight` (0x0069EE10): the creature's `GetHeight(0)` (slot 0x1B0) where it is below 1.7,
/// else 1.7. A NaN height is unordered and takes 1.7 (`TEST AH, 0x5` / `JP` at 0x0069EE28), as `f32::min` does.
pub fn get_controller_height(height: f32) -> f32 {
    height.min(HEIGHT_CAP)
}
/// The least controller radius (`CreatePhysicsController` 0x006B1ED0: the double at 0x00AE7D70 it compares with, which
/// is the float 0.1 widened, and the float at 0x00B0F290 it stores).
pub const LEAST_RADIUS: f32 = 0.1;
/// The double at 0x00B0F500, by which `CreatePhysicsController` makes s of the personal space (0x006B2028): the float
/// 0.6 widened (0x3FE3333340000000), not the double 0.6.
const SPACE_SHARE: f64 = 0.600_000_023_841_857_9;
/// The double at 0x00AE7D70 (0x3FB99999A0000000), the float 0.1 widened: what `CreatePhysicsController` adds to the
/// radius for the least cylinder and to the centre's height, and the step of `UpdateControllerExtents` (0x006B12FD,
/// 0x006B147B).
const TENTH: f64 = 0.100_000_001_490_116_12;
/// The double at 0x00AF7608 (0x3FC99999A0000000), the float 0.2 widened: what the cylinder is shortened by.
const CYLINDER_TRIM: f64 = 0.200_000_002_980_232_24;
/// The radius and the height `CreatePhysicsController` (0x006B1ED0) gives the capsule it makes, before
/// `UpdateControllerExtents` grows it.
pub const EXTENTS_AS_MADE: f32 = 1e-6;
/// How near its own extent a grown one counts as reached (the float at 0x00B0F2A4, the `FCOMP`s at 0x006B14CA and
/// 0x006B1525): the creature's own is then put aside (-1) and that extent is asked for no more.
const EXTENTS_REACHED: f32 = 1e-6;
/// The groups mask `UpdateControllerExtents` asks `OverlapCapsule` with (`PUSH 0x11024` at 0x006B1441): placeables
/// (0x4), the level's statics (0x20), trees (0x1000) and 0x10000; not the creatures' controllers (0x10), so another
/// creature standing there does not hold the capsule small.
pub const EXTENTS_MASK: u32 = 0x0001_1024;
/// The floors of an active party member's height and personal space (0x00B0F280, 0x00B0F284).
const PARTY_HEIGHT: f32 = 1.426;
const PARTY_SPACE: f32 = 0.35;

/// A creature's controller capsule: its radius, the cylinder's height and the centre's height over the feet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controller {
    pub radius: f32,
    pub height: f32,
    pub above: f32,
}

impl Controller {
    /// Part of `CCCreature::CreatePhysicsController` (0x006B1ED0), the capsule's size from the creature's controller height (`GetControllerHeight` 0x0069EE10,
    /// capped once by the caller, [`controller_wanted`]; an active party member's then floored) and personal space: s =
    /// 0.6 PerSpace (0x006B2028); the radius s, at least [`LEAST_RADIUS`] (+0x77C, 0x006B2059..0x006B207A); the
    /// cylinder h - 2 s - 0.2, at least the radius + 0.1 (+0x780, 0x006B2082..0x006B20B1); the centre s + cylinder /
    /// 2 + 0.1 over the feet (+0x784, 0x006B20B7..0x006B20CB). The cylinder and the centre take s unfloored. Each floor
    /// is the exe's compare: a NaN keeps the value compared (the JNZ at 0x006B2066, the JP at 0x006B2099). The exe's
    /// constants are doubles (0.6 at 0x00B0F500, 0.1 at 0x00AE7D70, 0.2 at 0x00AF7608, 0.5 at 0x00AE70F8; the first
    /// three are floats widened: [`SPACE_SHARE`], [`TENTH`], [`CYLINDER_TRIM`]) and each of s, the cylinder and the
    /// centre is rounded to a float where it is stored (0x006B202E, 0x006B20A1, 0x006B20C3), so the sums are made in
    /// f64 here.
    pub fn new(height: f32, personal_space: f32) -> Self {
        let s = (f64::from(personal_space) * SPACE_SHARE) as f32;
        let radius = if s < LEAST_RADIUS { LEAST_RADIUS } else { s };
        let least = f64::from(radius) + TENTH;
        let cylinder = f64::from(height) - (f64::from(s) + f64::from(s)) - CYLINDER_TRIM;
        let cylinder = (if cylinder < least { least } else { cylinder }) as f32;
        Self {
            radius,
            height: cylinder,
            above: (f64::from(s) + f64::from(cylinder) * 0.5 + TENTH) as f32,
        }
    }

    /// The capsule a creature's appearance calls for, with the active party's minimum dimensions.
    pub fn for_appearance(tables: &dyn Data, appearance: i32, height: f32, active_party: bool) -> Self {
        let height = get_controller_height(height);
        let space = crate::game::combat::attack::reach::per_space_of(tables, appearance);
        if active_party {
            // The exe's compares keep a NaN rather than taking the floor (0x006B1FFD and 0x006B2018).
            let floor = |v: f32, least: f32| if v < least { least } else { v };
            return Self::new(floor(height, PARTY_HEIGHT), floor(space, PARTY_SPACE));
        }
        Self::new(height, space)
    }

    /// The capsule with the extents it last accepted, about the centre set by its appearance.
    pub fn with_extents(self, extents: Extents) -> Self {
        Self {
            radius: extents.radius,
            height: extents.height,
            ..self
        }
    }

    /// Whether this controller at `feet` and another at theirs share a point: two vertical capsules, the distance
    /// between their segments within the radii's sum. Standalone reference for hosts without physics; Paragon supplies
    /// PhysX through `Data::controllers_overlap`.
    pub fn overlaps(&self, feet: Vec3, other: &Self, other_feet: Vec3) -> bool {
        let (a, b) = (self.span(feet.z), other.span(other_feet.z));
        let gap = (a.0 - b.1).max(b.0 - a.1).max(0.0);
        let flat = (feet.x - other_feet.x).hypot(feet.y - other_feet.y);
        flat.hypot(gap) <= self.radius + other.radius
    }

    fn span(&self, feet_z: f32) -> (f32, f32) {
        let mid = feet_z + self.above;
        let half = self.height * 0.5;
        (mid - half, mid + half)
    }
}

/// A creature's controller where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub controller: Controller,
    pub feet: Vec3,
}

impl Placed {
    /// Whether the segment `from` to `to` touches the capsule: the distance between it and the capsule's vertical
    /// segment within the radius.
    pub fn meets_segment(&self, from: Vec3, to: Vec3) -> bool {
        let (base, top) = self.controller.span(self.feet.z);
        let base = Vec3::new(self.feet.x, self.feet.y, base);
        let top = Vec3::new(self.feet.x, self.feet.y, top);
        segment_distance(from, to, base, top) <= self.controller.radius
    }
}

/// The least distance between two segments (Ericson, Real-Time Collision Detection, 5.1.9).
fn segment_distance(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> f32 {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.dot(d1), d2.dot(d2), d2.dot(r));
    let eps = 1e-9;
    let (s, t);
    if a <= eps && e <= eps {
        (s, t) = (0.0, 0.0);
    } else if a <= eps {
        (s, t) = (0.0, (f / e).clamp(0.0, 1.0));
    } else {
        let c = d1.dot(r);
        if e <= eps {
            (s, t) = ((-c / a).clamp(0.0, 1.0), 0.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut sv = if denom > eps {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut tv = (b * sv + f) / e;
            if tv < 0.0 {
                tv = 0.0;
                sv = (-c / a).clamp(0.0, 1.0);
            } else if tv > 1.0 {
                tv = 1.0;
                sv = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t) = (sv, tv);
        }
    }
    let c1 = p1 + d1 * s;
    let c2 = p2 + d2 * t;
    (c1 - c2).dot(c1 - c2).sqrt()
}

/// Component-ref view of a creature for querying its physics controller without borrowing `&World`.
#[derive(Clone, Copy)]
pub struct ControllerState<'a> {
    pub object: Option<&'a Object>,
    pub place: Option<&'a Place>,
    pub model: Option<&'a ModelState>,
    pub creature: Option<&'a CreatureData>,
    pub properties: Option<&'a CreatureProperties>,
    pub activity: Option<&'a Activity>,
    pub effects: Option<&'a EffectList>,
    pub script_state: Option<&'a ScriptState>,
    pub movement_enabled: bool,
    pub in_area: bool,
    pub active_party: bool,
    pub dying: bool,
}

impl<'a> ControllerState<'a> {
    fn from_world(world: &'a World, object: u32) -> Self {
        Self {
            object: world.get(object),
            place: world.place(object),
            model: world.model_state(object),
            creature: world.creature(object),
            properties: world.properties(object),
            activity: world.activity(object),
            effects: world.effects(object),
            script_state: world.script_state(object),
            movement_enabled: world.movement_enabled(object),
            in_area: world.area(object).is_some(),
            active_party: membership::is_active_party_member(world, object),
            dying: world.pending_death(object).is_some(),
        }
    }

    /// Component-ref form of [`controller_wanted`].
    pub fn controller_wanted(&self, tables: &dyn Data) -> Controller {
        let height = self.object.map_or(0.0, |object| {
            objects::object_height(tables, object, self.place, self.model, self.creature, true)
        });
        Controller::for_appearance(
            tables,
            self.model.map_or(0, |o| o.appearance),
            height,
            self.active_party,
        )
    }

    /// Component-ref form of [`controller_of`].
    pub fn controller(&self, tables: &dyn Data) -> Controller {
        let wanted = self.controller_wanted(tables);
        self.creature
            .and_then(|c| c.controller.extents)
            .map_or(wanted, |extents| wanted.with_extents(extents))
    }

    /// Component-ref form of [`has_controller`].
    pub fn has_controller(&self, tables: &dyn Data) -> bool {
        if self.object.is_some_and(|o| is_dead_creature(o, self.properties))
            && decay::behaviour_of(tables, self.model) != 2
        {
            return false;
        }
        self.has_controller_but_for_death()
    }

    /// Component-ref form of [`controller_stands`].
    pub fn controller_stands(&self, tables: &dyn Data) -> bool {
        if self.dying {
            return self.has_controller_but_for_death();
        }
        self.has_controller(tables)
    }

    fn has_controller_but_for_death(&self) -> bool {
        let Some(o) = self.object else {
            return false;
        };
        if o.kind != ObjectType::Creature
            || !self.movement_enabled
            || !self.activity.is_some_and(Activity::is_active)
            || self.effects.is_some_and(death::has_simulate_death)
        {
            return false;
        }
        // The script local the gate reads is local int 11, PHYSICS_DISABLED (`GetLocalInt` with key {0, 0xB} at
        // 0x006B1F5F, called at 0x006B1F67).
        let disabled = self
            .script_state
            .and_then(|s| s.locals.ints.get(crate::gui::PHYSICS_DISABLED).copied());
        if disabled.unwrap_or(0) != 0 {
            return false;
        }
        self.in_area && self.creature.is_some_and(|c| !c.controller.is_ghost())
    }
}

/// A creature's controller as it stands: the capsule of its own extents ([`controller_wanted`]) while
/// `UpdateControllerExtents` has not held it smaller ([`update_controller_extents`]), else of the radius and height
/// that function last accepted, about the same centre (+0x784 is made once, of the creature's own height).
pub fn controller_of(world: &World, tables: &dyn Data, object: u32) -> Controller {
    ControllerState::from_world(world, object).controller(tables)
}

/// One extent stepped toward the creature's own as `UpdateControllerExtents` steps it (0x006B1334..0x006B1379 the
/// radius, 0x006B1396..0x006B13EA the height): by [`TENTH`] up or down, not past its own; the sum is the FPU's, in
/// double, and rounded to a float as it is kept. `None` where it is its own already, or either is a NaN (both compares
/// are false).
fn extent_stepped(now: f32, own: f32) -> Option<f32> {
    if own > now {
        let next = f64::from(now) + TENTH;
        Some((if f64::from(own) < next { f64::from(own) } else { next }) as f32)
    } else if own < now {
        let next = f64::from(now) - TENTH;
        Some((if f64::from(own) > next { f64::from(own) } else { next }) as f32)
    } else {
        None
    }
}

/// `CCCreature::UpdateControllerExtents` (0x006B11D0), the last call of the creature's client update (`AIUpdate`
/// 0x006BD4D0 at 0x006BD6F3) and of `CreatePhysicsController` (0x006B1ED0), which makes the capsule with a radius and a
/// height of [`EXTENTS_AS_MADE`] and leaves the creature's own in +0x77C and +0x780.
///
/// While either of the creature's own extents is still asked for, the capsule's radius and height are each stepped a
/// tenth toward it, and the stepped capsule (vertical, about the controller's centre, half the height each way:
/// 0x006B141C) is asked of `OverlapCapsule` (0x0082EC20) under [`EXTENTS_MASK`] with the creature's own shapes left out
/// (its id in the filter, 0x006B12F8). A size that overlaps nothing is accepted and stepped again; the first that
/// overlaps ends the loop, the last accepted size standing. An extent that has come within [`EXTENTS_REACHED`] of its
/// own is asked for no more; the other goes on at the next update. So a creature made against a wall or a placeable
/// keeps a smaller capsule until it stands clear.
///
/// A creature with no controller ([`has_controller`]) has no extents kept, so the next controller starts as made. The
/// controller made again while it has one (a conversation's release, a revival, an appearance set) starts as made in
/// the exe too; here the last accepted size goes on toward the creature's own, which differs only where a size it had
/// passed is blocked now. Before a creature's first update here its controller is taken at its own extents
/// ([`controller_of`]): the exe grows it inside the creation.
pub fn update_controller_extents(game: &mut crate::game::Game<'_>, creature: u32) {
    let (world, tables) = (&*game.world, game.tables);
    if !has_controller(world, tables, creature) {
        if let Some(c) = game.world.creature_mut(creature) {
            c.controller.extents = None;
        }
        return;
    }
    let own = Placed {
        controller: controller_wanted(world, tables, creature),
        feet: world.place(creature).map_or(Vec3::ZERO, |o| o.position),
    };
    let was = world.creature(creature).and_then(|c| c.controller.extents);
    if let Some(accepted) = grow_controller_extents(tables, own, was)
        && let Some(c) = game.world.creature_mut(creature)
    {
        c.controller.extents = Some(accepted);
    }
}

/// Step a capsule toward its full size as far as the surrounding geometry permits. Returns `None` when both extents
/// already match the full size.
pub fn grow_controller_extents(tables: &dyn Data, own: Placed, was: Option<Extents>) -> Option<Extents> {
    let Placed { controller: own, feet } = own;
    let was = was.unwrap_or(Extents {
        radius: EXTENTS_AS_MADE,
        height: EXTENTS_AS_MADE,
    });
    // +0x77C and +0x780 are -1 once reached (0x006B14D7, 0x006B1532), and the function returns at once with both so
    // (0x006B11FE..0x006B121C).
    // An extent not within the tolerance of its own, one that is not a number among them, is still asked for.
    let asked = |now: f32, own: f32| {
        (own - now)
            .abs()
            .partial_cmp(&EXTENTS_REACHED)
            .is_none_or(std::cmp::Ordering::is_gt)
    };
    let (radius_asked, height_asked) = (asked(was.radius, own.radius), asked(was.height, own.height));
    if !radius_asked && !height_asked {
        return None;
    }
    let (mut radius, mut height) = (was.radius, was.height);
    let mut accepted = was;
    loop {
        let stepped_radius = radius_asked.then(|| extent_stepped(radius, own.radius)).flatten();
        let stepped_height = height_asked.then(|| extent_stepped(height, own.height)).flatten();
        radius = stepped_radius.unwrap_or(radius);
        height = stepped_height.unwrap_or(height);
        let overlaps = tables
            .controller_extents_overlap(feet, radius, height, own.above)
            .unwrap_or(false);
        if overlaps {
            break;
        }
        accepted = Extents { radius, height };
        // The loop goes round only while a step changed an extent.
        if stepped_radius.is_none() && stepped_height.is_none() {
            break;
        }
    }
    Some(accepted)
}

/// A creature's controller by its height (`GetControllerHeight` 0x0069EE10 over `GetHeight(0)` 0x006A1A30: the
/// appearance's Height, Height_F for a woman, a found 0 kept, 1.8 with no cell) and its appearance's PerSpace: the
/// extents `CreatePhysicsController` (0x006B1ED0) leaves in the creature's +0x77C and +0x780 for the capsule to grow
/// to.
pub fn controller_wanted(world: &World, tables: &dyn Data, object: u32) -> Controller {
    ControllerState::from_world(world, object).controller_wanted(tables)
}

/// Whether the creature has a physics controller, which is all the IsLocationSafe ray and the overlap test can hit
/// (`CCCreature::CreatePhysicsController` 0x006B1ED0): it builds one for a creature that is active (slot 0x6C, the JZ
/// at 0x006B1F13; +0x2C5 set and +0x421 clear:
/// [`Activity::is_active`](crate::world::state::activity::Activity::is_active)), not a corpse (`IsDead` slot 0x1D0 and
/// a `DecayBehaviour` other than 2, 0x006B1F29..0x006B1F3E, the same test `DEATH` destroys it by:
/// [`crate::game::effects::death::PhysicsReleased`]), not playing dead (`HasSimulateDeath` 0x006B1F49), with script
/// local int 11 clear (0x006B1F6E), in an area (slot 0xA0 and the area's slot 8, 0x006B1F94 and 0x006B1FB1:
/// [`crate::world::World::area`]), and not a ghost (+0xC90, the JNZ at 0x006B1FC5 after `DestroyPhysicsController`: the
/// `ghost` state SetCreatureIsGhost leaves). Nor has a creature a scene holds: `Conversation::BindObjectForScene`
/// (0x007F2460) turns its movement controller off (+0xAA5 at 0x007F25BD) and destroys its physics controller
/// (`DestroyPhysicsController` 0x0069EDC0 at 0x007F25EE), and `Conversation::ReleaseObjectFromScene` (0x007F2800) turns
/// the one on (0x007F2A9D) and makes the other again (`CreatePhysicsController` at 0x007F2B00); they are the only
/// writers of that byte, so a creature whose movement controller is off ([`World::movement_enabled`]) has no physics
/// controller.
pub fn has_controller(world: &World, tables: &dyn Data, object: u32) -> bool {
    ControllerState::from_world(world, object).has_controller(tables)
}

/// Whether the creature's physics controller stands now, for another creature's sweep to meet and its own move to step:
/// [`has_controller`]'s answer, but a creature that is dying keeps the controller it had until its DEATH takes it
/// (`DestroyPhysicsController` after the event is raised, sub-action 51 0x007AAC10: `finish_death`), where the
/// creation's test (0x006B1F29) would already refuse one made anew. Its death clip's event 0x23 takes it out of the
/// others' sweeps before that by its interaction count (`DisableControllerCollision` 0x006A0DF0).
pub fn controller_stands(world: &World, tables: &dyn Data, object: u32) -> bool {
    ControllerState::from_world(world, object).controller_stands(tables)
}
