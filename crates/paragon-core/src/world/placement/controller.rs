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
const SPACE_SHARE: f32 = 0.6;
/// The double at 0x00AE7D70 (0x3FB99999A0000000), the float 0.1 widened: what `CreatePhysicsController` adds to the
/// radius for the least cylinder and to the centre's height, and the step of `UpdateControllerExtents` (0x006B12FD,
/// 0x006B147B).
const TENTH: f32 = 0.1;
/// The double at 0x00AF7608 (0x3FC99999A0000000), the float 0.2 widened: what the cylinder is shortened by.
const CYLINDER_TRIM: f32 = 0.2;
/// The radius and the height `CreatePhysicsController` (0x006B1ED0) gives the capsule it makes, before
/// `UpdateControllerExtents` grows it.
pub const EXTENTS_AS_MADE: f32 = 1e-6;
/// How near its own extent a grown one counts as reached (the float at 0x00B0F2A4, the `FCOMP`s at 0x006B14CA and
/// 0x006B1525): the creature's own is then put aside (-1) and that extent is asked for no more.
const EXTENTS_REACHED: f32 = 1e-6;
/// The radius and the height `CCCreature::SnapToGround` (0x006B1790) sets a capsule to once its search has moved the
/// creature (the float at 0x00AF7498, 0x3C23D70A, read at 0x006B1933 and 0x006B1968).
pub const EXTENTS_AFTER_RESCUE: f32 = 0.01;
/// The double at 0x00AE70F8, by which `CCCreature::SyncPositionFromController` (0x006B2220) takes what the capsule's
/// height lacks of the creature's own (the `FMUL` at 0x006B2294).
const HEIGHT_LACK_SHARE: f32 = 0.5;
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
    /// is the exe's compare: a NaN keeps the value compared (the JNZ at 0x006B2066, the JP at 0x006B2099).
    /// The game thread rounds each x87 operation to 24 bits (0x00865D67).
    pub fn new(height: f32, personal_space: f32) -> Self {
        let s = personal_space * SPACE_SHARE;
        let radius = if s < LEAST_RADIUS { LEAST_RADIUS } else { s };
        let least = radius + TENTH;
        let cylinder = height - (s + s) - CYLINDER_TRIM;
        let cylinder = if cylinder < least { least } else { cylinder };
        Self {
            radius,
            height: cylinder,
            above: s + cylinder * 0.5 + TENTH,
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

    /// The capsule with the extents it last accepted, as the creature's own move steps it and reads the creature's
    /// place back from it. `CCCreature::SyncPositionFromController` (0x006B2220) puts the creature +0x784 under the
    /// controller's centre (0x006B2258) and, while its own height is still asked for (+0x780 not -1, 0x006B2266), half
    /// of what the capsule's height lacks of it higher (0x006B2279..0x006B229E): the creature stands where the capsule
    /// at its own height would put it, so one held short by a wall or an overhang, or shrunk by the snap
    /// ([`extents_after_rescue`]), rests on the ground without the creature sinking under it.
    ///
    /// Paragon keeps one place, the creature's, and each move makes its capsule over that place, so the half
    /// difference comes off the centre's height over the feet: the move starts from the capsule as the last one left
    /// it and answers the feet as the exe's sum does. The overlap tests keep [`Self::with_extents`], as
    /// `ControllerOverlaps` (0x006B1600) adds +0x784 alone to the place it is given (0x006B16D7).
    ///
    /// Left: the exe's `SetPosition` of that place measures it against the controller's less +0x784 alone
    /// (`OnPositionChanged` 0x006B5EF0, the `FSUB` at 0x006B5F36), so a half difference over the snap's distance has
    /// `SnapToGround` (0x006B1790) put the controller back at +0x784 over the ground before the next move, which then
    /// starts that much higher.
    pub fn with_extents_for_move(self, extents: Extents) -> Self {
        let held = self.with_extents(extents);
        if !extent_asked(extents.height, self.height) {
            return held;
        }
        Self {
            above: self.above - (self.height - extents.height) * HEIGHT_LACK_SHARE,
            ..held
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
    /// How far along the ray from `origin` (`direction`, any length, up to `reach`) it enters the capsule: none where it
    /// does not within `reach`, 0 where it starts inside. Standalone geometry for the controller PhysX casts against.
    pub fn ray_entry(&self, origin: Vec3, direction: Vec3, reach: f32) -> Option<f32> {
        let (base, top) = self.controller.span(self.feet.z);
        let (a, b) = (
            Vec3::new(self.feet.x, self.feet.y, base),
            Vec3::new(self.feet.x, self.feet.y, top),
        );
        ray_capsule(origin, direction, reach, a, b, self.controller.radius)
    }
}

/// Squared Euclidean distance from `point` to the closed line segment `[a, b]`.
#[inline]
pub fn point_segment_dist_sq(point: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let ab_len_sq = ab.length_squared();
    if ab_len_sq <= 1e-12 {
        return point.distance_squared(a);
    }
    let t = ((point - a).dot(ab) / ab_len_sq).clamp(0.0, 1.0);
    point.distance_squared(a + ab * t)
}

#[inline]
fn ray_sphere_entry(origin: Vec3, unit_dir: Vec3, center: Vec3, radius: f32) -> Option<f32> {
    let m = origin - center;
    let c = m.length_squared() - radius * radius;
    if c <= 0.0 {
        return Some(0.0);
    }
    let b = m.dot(unit_dir);
    if b > 0.0 {
        return None;
    }
    let discr = b * b - c;
    if discr < 0.0 {
        return None;
    }
    Some((-b - discr.sqrt()).max(0.0))
}

/// Analytic first surface-entry distance (in metres, in `0.0..=reach`) of a ray `(origin, direction)` against the
/// capsule with segment `[a, b]` and `radius`. `direction` need not be unit length. Returns `Some(0.0)` when `origin`
/// starts inside or on the capsule (even for zero-length probes with `reach == 0.0`), and `None` for non-finite inputs
/// or non-positive radii.
pub fn ray_capsule(origin: Vec3, direction: Vec3, reach: f32, a: Vec3, b: Vec3, radius: f32) -> Option<f32> {
    let finite = |v: Vec3| v.x.is_finite() && v.y.is_finite() && v.z.is_finite();
    if !finite(origin)
        || !finite(direction)
        || !finite(a)
        || !finite(b)
        || !reach.is_finite()
        || !radius.is_finite()
        || reach < 0.0
        || radius <= 0.0
    {
        return None;
    }
    if point_segment_dist_sq(origin, a, b) <= radius * radius {
        return Some(0.0);
    }
    let dir_len_sq = direction.length_squared();
    if reach <= 0.0 || dir_len_sq <= 1e-12 {
        return None;
    }
    let d = direction.divide_scalar(dir_len_sq.sqrt());
    let ab = b - a;
    let ab_len_sq = ab.length_squared();
    if ab_len_sq <= 1e-12 {
        return ray_sphere_entry(origin, d, a, radius).filter(|&t| t <= reach);
    }
    let mut best: Option<f32> = None;
    let mut consider = |t: f32| {
        if t <= reach {
            best = Some(best.map_or(t, |cur| cur.min(t)));
        }
    };
    if let Some(t) = ray_sphere_entry(origin, d, a, radius) {
        consider(t);
    }
    if let Some(t) = ray_sphere_entry(origin, d, b, radius) {
        consider(t);
    }
    // Infinite cylinder wall around axis `u`, clamped to the finite segment `[a, b]`.
    let u = ab.divide_scalar(ab_len_sq.sqrt());
    let ao = origin - a;
    let d_perp = d - u * d.dot(u);
    let m_perp = ao - u * ao.dot(u);
    let qa = d_perp.length_squared();
    if qa > 1e-12 {
        let qb = m_perp.dot(d_perp);
        let qc = m_perp.length_squared() - radius * radius;
        let discr = qb * qb - qa * qc;
        if discr >= 0.0 {
            let t_cyl = (-qb - discr.sqrt()) / qa;
            if t_cyl >= 0.0 && t_cyl <= reach {
                let h = (ao + d * t_cyl).dot(ab);
                if h >= 0.0 && h <= ab_len_sq {
                    consider(t_cyl);
                }
            }
        }
    }
    best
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
    pub(super) fn from_world(world: &'a World, object: u32) -> Self {
        use crate::world::state::{
            death_effect::PendingDeath, effects_holder::Effects, movement_controller::MovementOff,
        };

        // A placement probe reads all these components for every nearby controller.
        let entity = world.entity_of(object).and_then(|id| world.ecs().get_entity(id).ok());
        Self {
            object: entity.and_then(|e| e.get()),
            place: entity.and_then(|e| e.get()),
            model: entity.and_then(|e| e.get()),
            creature: entity.and_then(|e| e.get()),
            properties: entity.and_then(|e| e.get()),
            activity: entity.and_then(|e| e.get()),
            effects: entity.and_then(|e| e.get::<Effects>()).map(|e| &e.0),
            script_state: entity.and_then(|e| e.get()),
            movement_enabled: !entity.is_some_and(|e| e.contains::<MovementOff>()),
            in_area: world.area(object).is_some(),
            active_party: membership::is_active_party_member(world, object),
            dying: entity.is_some_and(|e| e.contains::<PendingDeath>()),
        }
    }

    /// Component-ref form of [`controller_wanted`].
    pub fn controller_wanted(&self, tables: &dyn Data) -> Controller {
        self.creature
            .and_then(|c| c.controller.built)
            .unwrap_or_else(|| self.size_for_creation(tables))
    }

    fn size_for_creation(&self, tables: &dyn Data) -> Controller {
        let height = self.object.map_or(0.0, |object| {
            objects::object_height(tables, object, self.place, self.model, self.creature, None, true)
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

    /// The creature's controller as its own move steps it: [`Self::controller`] with its centre where the last move
    /// left it ([`Controller::with_extents_for_move`]).
    pub fn controller_for_move(&self, tables: &dyn Data) -> Controller {
        let wanted = self.controller_wanted(tables);
        self.creature
            .and_then(|c| c.controller.extents)
            .map_or(wanted, |extents| wanted.with_extents_for_move(extents))
    }

    /// CreatePhysicsController's gates and dimensions, independent of any capsule it is replacing.
    pub(crate) fn for_creation(world: &World, tables: &dyn Data, creature: u32) -> Option<Controller> {
        let state = ControllerState::from_world(world, creature);
        (state.can_stand() && state.alive_or_preserved(tables) && state.creation_allowed())
            .then(|| state.size_for_creation(tables))
    }

    fn alive_or_preserved(&self, tables: &dyn Data) -> bool {
        !self.object.is_some_and(|o| is_dead_creature(o, self.properties))
            || decay::behaviour_of(tables, self.model) == 2
    }

    /// Component-ref form of [`has_controller`].
    pub fn has_controller(&self, tables: &dyn Data) -> bool {
        self.has_controller_but_for_death() && self.alive_or_preserved(tables)
    }

    /// Component-ref form of [`controller_stands`].
    pub fn controller_stands(&self, tables: &dyn Data) -> bool {
        self.has_controller_but_for_death() && (self.dying || self.alive_or_preserved(tables))
    }

    fn can_stand(&self) -> bool {
        self.in_area
            && self.movement_enabled
            && self.object.is_some_and(|o| o.kind == ObjectType::Creature)
            && self.activity.is_some_and(|a| a.active)
            && self.creature.is_some_and(|c| !c.controller.is_ghost())
    }

    fn has_controller_but_for_death(&self) -> bool {
        // A pending deactivation (+0x421) prevents creation but only SetActive(false) destroys the
        // existing controller (0x006B5ED7). A held SimulateDeath likewise blocks creation only.
        self.can_stand()
            && self
                .creature
                .is_some_and(|c| !c.controller.released && (c.controller.built.is_some() || self.creation_allowed()))
    }

    fn creation_allowed(&self) -> bool {
        // The script local the gate reads is local int 11, PHYSICS_DISABLED (`GetLocalInt` with key {0, 0xB} at
        // 0x006B1F5F, called at 0x006B1F67).
        let disabled = self
            .script_state
            .and_then(|s| s.locals.ints.get(crate::gui::PHYSICS_DISABLED).copied());
        disabled.unwrap_or(0) == 0
            && self.activity.is_some_and(Activity::is_active)
            && !self.effects.is_some_and(death::has_simulate_death)
    }
}

/// A creature's controller as it stands: the capsule of its own extents ([`controller_wanted`]) while
/// `UpdateControllerExtents` has not held it smaller ([`update_controller_extents`]), else of the radius and height
/// that function last accepted, about the same centre (+0x784 is made once, of the creature's own height).
pub fn controller_of(world: &World, tables: &dyn Data, object: u32) -> Controller {
    ControllerState::from_world(world, object).controller(tables)
}

/// One extent stepped toward the creature's own as `UpdateControllerExtents` steps it (0x006B1334..0x006B1379 the
/// radius, 0x006B1396..0x006B13EA the height): by [`TENTH`] up or down, not past its own. `None` where it is its own already,
/// or either is a NaN (both compares are false).
fn extent_stepped(now: f32, own: f32) -> Option<f32> {
    if own > now {
        Some((now + TENTH).min(own))
    } else if own < now {
        Some((now - TENTH).max(own))
    } else {
        None
    }
}

/// Whether the creature's own extent is still asked for (+0x77C or +0x780 not -1): `UpdateControllerExtents` puts it
/// aside once the capsule's has come within [`EXTENTS_REACHED`] of it (0x006B14D7, 0x006B1532). An extent that is not
/// a number is not within the tolerance, so it stays asked for.
fn extent_asked(now: f32, own: f32) -> bool {
    (own - now)
        .abs()
        .partial_cmp(&EXTENTS_REACHED)
        .is_none_or(std::cmp::Ordering::is_gt)
}

/// Part of `CCCreature::SnapToGround` (0x006B1790), what it does to the capsule once its search has moved the creature
/// (0x006B1902..0x006B1977): an extent that had reached the creature's own (+0x77C or +0x780 at -1) is asked for again
/// and the capsule's set to [`EXTENTS_AFTER_RESCUE`], so `UpdateControllerExtents` grows it back only through sizes
/// that overlap nothing where the creature now stands; an extent still growing stays as it is. `None` where neither
/// changes, as for a capsule with no extents kept yet, which starts as made and has both asked for.
pub fn extents_after_rescue(own: Controller, was: Option<Extents>) -> Option<Extents> {
    let was = was?;
    let shrunk = |now: f32, own: f32| {
        if extent_asked(now, own) {
            now
        } else {
            EXTENTS_AFTER_RESCUE
        }
    };
    let now = Extents {
        radius: shrunk(was.radius, own.radius),
        height: shrunk(was.height, own.height),
    };
    (now != was).then_some(now)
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
/// creation call itself grows a fresh capsule immediately, including on a revival between two client updates.
pub fn update_controller_extents(game: &mut crate::game::Game<'_>, creature: u32) {
    let tables = game.tables;
    let state = ControllerState::from_world(game.world, creature);
    let Some(current) = state.creature else { return };
    let was = current.controller.extents;
    if !state.controller_stands(tables) {
        if was.is_some()
            && let Some(c) = game.world.creature_mut(creature)
        {
            c.controller.extents = None;
        }
        return;
    }
    let own = Placed {
        controller: state.controller_wanted(tables),
        feet: state.place.map_or(Vec3::ZERO, |o| o.position),
    };
    if let Some(accepted) = grow_controller_extents(game.world, tables, own, was)
        && (was != Some(accepted) || current.controller.built.is_none())
        && let Some(c) = game.world.creature_mut(creature)
    {
        // A loaded creature may reach its first client update before any scripted placement.
        c.controller.built = Some(own.controller);
        c.controller.extents = Some(accepted);
    }
}

/// Step a capsule toward its full size as far as the surrounding geometry permits. Returns `None` when both extents
/// already match the full size.
pub fn grow_controller_extents(world: &World, tables: &dyn Data, own: Placed, was: Option<Extents>) -> Option<Extents> {
    let Placed { controller: own, feet } = own;
    let was = was.unwrap_or(Extents {
        radius: EXTENTS_AS_MADE,
        height: EXTENTS_AS_MADE,
    });
    // +0x77C and +0x780 are -1 once reached (0x006B14D7, 0x006B1532), and the function returns at once with both so
    // (0x006B11FE..0x006B121C).
    let (radius_asked, height_asked) = (
        extent_asked(was.radius, own.radius),
        extent_asked(was.height, own.height),
    );
    if !radius_asked && !height_asked {
        return None;
    }
    let (mut radius, mut height) = (was.radius, was.height);
    let mut accepted = was;
    loop {
        let stepped_radius = radius_asked.then(|| extent_stepped(radius, own.radius)).flatten();
        let stepped_height = height_asked.then(|| extent_stepped(height, own.height)).flatten();
        if stepped_radius.is_none() && stepped_height.is_none() {
            break;
        }
        radius = stepped_radius.unwrap_or(radius);
        height = stepped_height.unwrap_or(height);
        let overlaps = tables
            .controller_extents_overlap(world, feet, radius, height, own.above)
            .unwrap_or(false);
        if overlaps {
            break;
        }
        accepted = Extents { radius, height };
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

#[cfg(test)]
mod move_and_rescue_tests {
    use super::{
        Controller, ControllerState, EXTENTS_AFTER_RESCUE, EXTENTS_AS_MADE, Extents, Placed, extents_after_rescue,
        grow_controller_extents,
    };
    use crate::game::NoTables;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// Fixture: a creature 1.5 tall with a personal space of 0.5, its capsule of radius 0.3 and cylinder 0.7, the
    /// centre 0.75 over its feet.
    fn own() -> Controller {
        Controller::new(1.5, 0.5)
    }

    fn whole(own: Controller) -> Extents {
        Extents {
            radius: own.radius,
            height: own.height,
        }
    }

    /// While a creature's own height is still asked for, the place its move reads back shall be the controller's less
    /// +0x784 plus half of what the capsule's height lacks, and the overlap tests shall keep +0x784 alone.
    /// [CCCreature::SyncPositionFromController 0x006B2220: the compare with -1 at 0x006B2266, the half at
    /// 0x006B2294; CCCreature::ControllerOverlaps 0x006B1600: the FLD of +0x784 at 0x006B16D7]
    #[test]
    fn a_capsule_held_short_reads_its_creature_back_at_its_own_heights_place() {
        let own = own();
        let held = Extents {
            radius: own.radius,
            height: 0.2,
        };
        let moved = own.with_extents_for_move(held);
        assert_eq!((moved.radius, moved.height), (held.radius, held.height));
        // A capsule landed with its centre at z 1: the exe's sum, and the feet a move answers from this capsule.
        let centre = 1.0;
        let exe = centre - own.above + (own.height - held.height) * 0.5;
        assert!((centre - moved.above - exe).abs() < 1e-6, "{moved:?}");
        // The short capsule's cylinder starts where the whole one's does, so it rests on the same floor.
        let base = |c: Controller| c.above - c.height * 0.5;
        assert!((base(moved) - base(own)).abs() < 1e-6, "{moved:?}");
        // Without the half difference the creature would stand a quarter metre lower here.
        assert_eq!(own.with_extents(held).above, own.above);
        assert!((own.above - moved.above - 0.25).abs() < 1e-6, "{moved:?}");
    }

    /// When the capsule's height has reached the creature's own, the place read back shall be the controller's less
    /// +0x784 alone. [CCCreature::SyncPositionFromController 0x006B2220: the JNP at 0x006B2277 past the sum;
    /// CCCreature::UpdateControllerExtents 0x006B11D0: +0x780 put at -1 within 1e-6, 0x006B1532]
    #[test]
    fn a_capsule_at_its_own_height_reads_its_creature_back_by_the_centre_alone() {
        let own = own();
        assert_eq!(own.with_extents_for_move(whole(own)), own);
        let within = Extents {
            radius: EXTENTS_AS_MADE,
            height: own.height - 5e-7,
        };
        assert_eq!(own.with_extents_for_move(within).above, own.above);
    }

    /// A creature's controller for its own move shall be its controller with the half difference taken off the
    /// centre's height, and its controller for the overlap tests shall keep the centre.
    /// [CCCreature::SyncPositionFromController 0x006B2220; CCCreature::ControllerOverlaps 0x006B1600]
    #[test]
    fn a_creatures_controller_for_its_move_differs_only_while_its_height_is_held_short() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.activity_mut(c).unwrap().active = true;
        let state = ControllerState::from_world(&world, c);
        let own = state.controller_wanted(&NoTables);
        assert_eq!(state.controller_for_move(&NoTables), own, "nothing holds it short");
        let held = Extents {
            radius: own.radius,
            height: own.height * 0.5,
        };
        world.creature_mut(c).unwrap().controller.extents = Some(held);
        let state = ControllerState::from_world(&world, c);
        let (placed, moved) = (state.controller(&NoTables), state.controller_for_move(&NoTables));
        assert_eq!(placed.above, own.above);
        assert_eq!((moved.radius, moved.height), (placed.radius, placed.height));
        assert!(
            (own.above - moved.above - own.height * 0.25).abs() < 1e-6,
            "{moved:?} of {own:?}"
        );
    }

    /// When the snap's search has moved the creature, an extent that had reached the creature's own shall be set to
    /// 0.01 and asked for again, and an extent still growing shall stay as it is.
    /// [CCCreature::SnapToGround 0x006B1790: the compares with -1 at 0x006B1902 and 0x006B1944, the float 0.01 at
    /// 0x00AF7498]
    #[test]
    fn a_rescue_shrinks_only_the_extents_that_had_reached_the_creatures_own() {
        let own = own();
        let small = Extents {
            radius: EXTENTS_AFTER_RESCUE,
            height: EXTENTS_AFTER_RESCUE,
        };
        assert_eq!(extents_after_rescue(own, Some(whole(own))), Some(small));
        let growing = Extents {
            radius: own.radius,
            height: 0.4,
        };
        assert_eq!(
            extents_after_rescue(own, Some(growing)),
            Some(Extents {
                radius: EXTENTS_AFTER_RESCUE,
                height: 0.4,
            }),
            "the height is still asked for"
        );
        let as_made = Extents {
            radius: EXTENTS_AS_MADE,
            height: EXTENTS_AS_MADE,
        };
        assert_eq!(extents_after_rescue(own, Some(as_made)), None, "both still asked for");
        assert_eq!(extents_after_rescue(own, None), None, "no capsule grown yet");
    }

    /// After a rescue's shrink, the next update of the extents shall grow the capsule back to the creature's own
    /// where nothing overlaps. [CCCreature::UpdateControllerExtents 0x006B11D0: both extents asked for again]
    #[test]
    fn a_capsule_shrunk_by_a_rescue_grows_back_where_it_stands_clear() {
        let own = own();
        let shrunk = extents_after_rescue(own, Some(whole(own)));
        let placed = Placed {
            controller: own,
            feet: Vec3::ZERO,
        };
        let world = World::default();
        assert_eq!(
            grow_controller_extents(&world, &NoTables, placed, shrunk),
            Some(whole(own))
        );
    }
}
