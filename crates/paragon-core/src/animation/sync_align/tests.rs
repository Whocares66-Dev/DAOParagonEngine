use super::record::AT_ONCE;
use super::world::ROOT_HANDLE;
use super::*;
use crate::math::{Quat, Vec3};
use crate::world::resources::SyncRequests;
/// Fixture: how far along +x the partner's hook is.
const HOOK_X: f32 = 5.0;
/// Fixture: the rate an attacker's clip event gives.
const RATE: f32 = 3.0;
/// Fixture: the rate a victim's clip event gives, and the distance a unit step of it walks.
const SLOW_RATE: f32 = 2.0;
/// Fixture: a rate with a fraction, as an event's text can give.
const FRACTION_RATE: f32 = 2.5;
/// Fixture: how far from home the model is in the reverse's test.
const AWAY: f32 = 4.0;
/// Fixture: a share of a distance a step covers.
const STEP: f32 = 0.5;
/// Fixture: one second.
const SECOND: f32 = 1.0;
/// Fixture: how far the step tests' goal is along +x, and the step that goes all the way.
const GOAL_DISTANCE: f32 = 2.0;
/// Fixture: a step shorter than the goal's distance.
const SHORT_STEP: f32 = 0.5;
/// Fixture: how close two floats of a test must be to be the same.
const TOLERANCE: f32 = 1e-5;

/// How far a step of `step` along a straight line to a goal `distance` away moves the pose: `StepToGoal`
/// (0x007C1880) multiplies the step by the direction divided by the length of (x, y, z, 1) (0x007C1984,
/// `NormalizedXYZ` 0x00462060), not by a unit vector.
fn walked(step: f32, distance: f32) -> f32 {
    step * distance / (distance * distance + 1.0).sqrt()
}

/// A creature added to `w` at `at`, its tag and resref `name`.
fn add_creature(w: &mut crate::world::World, name: &str, at: Vec3) -> u32 {
    w.add(crate::world::state::object::ObjectType::Creature, name, name, 0, at)
}

/// Fixture: where a record's place is put before a rebase, away from every creature's.
const AWAY_PLACE: Vec3 = Vec3::new(7.0, 7.0, 0.0);

/// The creature's root motion made to hold a clip whose place is [`AWAY_PLACE`], and to run without a clip (+0x6A),
/// so that a clear of its flags and a rebase on the creature's place both show on the record.
fn flagged(w: &mut crate::world::World, c: u32) {
    let motion = &mut w.creature_mut(c).unwrap().root_motion;
    *motion = crate::ai::movement::root_motion::holding_a_clip();
    motion.rebase(AWAY_PLACE);
    motion.run_without_clip();
}

/// Whether the creature's root motion flags (set by [`flagged`]) were cleared.
fn flags_cleared(w: &crate::world::World, c: u32) -> bool {
    !w.creature_data(c).root_motion.is_lunging()
}

/// Whether the creature's root motion (made by [`flagged`]) was rebased on the creature's place.
fn rebased(w: &crate::world::World, c: u32) -> bool {
    w.creature_data(c).root_motion.origin() == w.place(c).unwrap().position
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= TOLERANCE
}

fn bound(owner: u32, partner: u32) -> SyncAlign {
    let mut s = SyncAlign::new(owner);
    s.bound = Some(partner);
    s.attach_record(true, true);
    let r = s.record_mut();
    r.a = Some(1);
    r.b = Some(1);
    s
}

/// `StopPartnerRate` (0x007C1EA0) asks whether the partner is still bound to this creature (`record->creature ==
/// owner`, 0x007C1EC5-0x007C1EC7: [`SyncAlign::partner_bound_to`]), in which case the host sets the partner's rate
/// to 0; this creature's own `SetRate(0)` leaves the partner bound, and a partner bound to someone else is not.
#[test]
fn stop_partner_rate_0x007c1ea0_asks_whether_the_partner_is_still_bound() {
    let mut me = bound(1, 2);
    let mut other = bound(2, 1);
    me.set_rate(1.0);
    other.set_rate(1.0);
    me.set_rate(0.0);
    assert!(other.partner_bound_to(me.owner));
    let stranger = bound(2, 9);
    assert!(!stranger.partner_bound_to(me.owner));
}

/// A record running at `rate`, bound to a partner.
fn stepping(rate: f32) -> SyncAlign {
    let mut s = bound(1, 2);
    s.set_rate(rate);
    s
}

/// 0x007C18EE-0x007C1908: within [`GOAL_RADIUS`] of the goal the step is 0, the rotation is the goal's and the goal
/// is reached.
#[test]
fn step_to_goal_within_the_radius_stays_and_takes_the_goals_rotation() {
    let s = stepping(RATE);
    let turned = Quat::from_rotation_z(1.0);
    let at = Vec3::new(1.0, 2.0, 3.0);
    let goal = at + Vec3::new(0.0, GOAL_RADIUS / 2.0, 0.0);
    let (p, r, reached) = s.step_to_goal(SECOND, (at, Quat::IDENTITY), (goal, turned), 1.0);
    assert_eq!(p, at);
    assert_eq!(r, turned);
    assert!(reached);
}

/// 0x007C18FD-0x007C1908: the test is "above 0.1"; a goal exactly [`GOAL_RADIUS`] away is reached.
#[test]
fn step_to_goal_exactly_at_the_radius_is_reached() {
    let s = stepping(RATE);
    let turned = Quat::from_rotation_z(1.0);
    let goal = Vec3::new(GOAL_RADIUS, 0.0, 0.0);
    let (p, r, reached) = s.step_to_goal(SECOND, (Vec3::ZERO, Quat::IDENTITY), (goal, turned), 1.0);
    assert_eq!(p, Vec3::ZERO);
    assert_eq!(r, turned);
    assert!(reached);
}

/// 0x007C1895-0x007C190E: beyond the radius the step is the record's rate times the scale times `dt`, and the goal
/// is not reached.
#[test]
fn step_to_goal_steps_the_rate_times_the_scale_times_dt() {
    let s = stepping(SLOW_RATE);
    let goal = Vec3::new(GOAL_DISTANCE, 0.0, 0.0);
    // 2 * 0.5 * 0.5: a step of 0.5.
    let (p, _, reached) = s.step_to_goal(STEP, (Vec3::ZERO, Quat::IDENTITY), (goal, Quat::IDENTITY), STEP);
    assert!(near(p.x, walked(SHORT_STEP, GOAL_DISTANCE)), "{p:?}");
    assert_eq!((p.y, p.z), (0.0, 0.0));
    assert!(!reached);
}

/// 0x007C1911-0x007C191C: a step longer than the distance is cut to it, and the slerp's share is then 1.
#[test]
fn step_to_goal_caps_the_step_at_the_distance() {
    let s = stepping(RATE);
    let turned = Quat::from_rotation_z(1.0);
    let goal = Vec3::new(GOAL_DISTANCE, 0.0, 0.0);
    let (p, r, reached) = s.step_to_goal(SECOND, (Vec3::ZERO, Quat::IDENTITY), (goal, turned), 1.0);
    assert!(near(p.x, walked(GOAL_DISTANCE, GOAL_DISTANCE)), "{p:?}");
    assert_eq!(r, Quat::IDENTITY.slerp(turned, 1.0));
    assert!(!reached);
}

/// 0x007C1922-0x007C194E: the rotation is `Slerp` (0x004CBC10) from the pose's to the goal's by the step over the
/// distance.
#[test]
fn step_to_goal_slerps_by_the_share_of_the_distance_stepped() {
    let s = stepping(SLOW_RATE);
    let from = Quat::from_rotation_z(0.2);
    let turned = Quat::from_rotation_z(1.4);
    let goal = Vec3::new(GOAL_DISTANCE, 0.0, 0.0);
    // A step of 0.5 over a distance of 2.
    let (_, r, _) = s.step_to_goal(STEP, (Vec3::ZERO, from), (goal, turned), STEP);
    assert_eq!(r, from.slerp(turned, SHORT_STEP / GOAL_DISTANCE));
}

/// 0x007C197A-0x007C19DA: the move is along goal - pos, its xyz divided by the length of (x, y, z, 1)
/// (`NormalizedXYZ` 0x00462060), added to the pose's place (`AddHomogeneous` 0x004D46C0).
#[test]
fn step_to_goal_moves_along_the_difference_over_its_homogeneous_length() {
    let s = stepping(SLOW_RATE);
    let at = Vec3::new(1.0, 2.0, 3.0);
    let d = Vec3::new(3.0, 0.0, 4.0);
    // A step of 1 toward a goal 5 away: the move is d / sqrt(25 + 1).
    let (p, _, _) = s.step_to_goal(STEP, (at, Quat::IDENTITY), (at + d, Quat::IDENTITY), 1.0);
    let along = 1.0 / 26.0f32.sqrt();
    assert!(near(p.x, at.x + d.x * along), "{p:?}");
    assert!(near(p.y, at.y), "{p:?}");
    assert!(near(p.z, at.z + d.z * along), "{p:?}");
}

/// The reverse's caller (`ApplyRootMotion` 0x006A342E) passes a scale of -1.0 with a negative rate: their product
/// steps toward the goal.
#[test]
fn step_to_goal_with_a_negative_rate_and_scale_steps_toward_the_goal() {
    let s = stepping(REVERSE_RATE);
    let goal = Vec3::new(GOAL_DISTANCE, 0.0, 0.0);
    // -10 * -1 * 0.05: a step of 0.5.
    let (p, _, reached) = s.step_to_goal(0.05, (Vec3::ZERO, Quat::IDENTITY), (goal, Quat::IDENTITY), -1.0);
    assert!(near(p.x, walked(SHORT_STEP, GOAL_DISTANCE)), "{p:?}");
    assert!(!reached);
}

/// 0x007C1A33-0x007C1A35: with no record nothing is done and none is made.
#[test]
fn reverse_if_positive_without_a_record_does_nothing() {
    let mut s = SyncAlign::new(1);
    assert_eq!(s.reverse_if_positive(), RateEffects::default());
    assert!(s.record().is_none());
}

/// 0x007C1A37-0x007C1A51: a rate above 1e-6 is set to -10 (0x00AFA450) through `SetRate`, which clears reached and
/// rebases.
#[test]
fn reverse_if_positive_turns_a_running_rate_to_the_reverse() {
    let mut s = stepping(RATE);
    s.record_mut().reached = true;
    let fx = s.reverse_if_positive();
    assert_eq!(
        fx,
        RateEffects {
            rebase_root_motion: true,
            ..RateEffects::default()
        }
    );
    let r = s.record().unwrap();
    assert_eq!(r.rate, REVERSE_RATE);
    assert!(!r.reached);
    assert_eq!(r.creature, Some(2), "the partner is kept");
}

/// 0x007C1A3D-0x007C1A45: the test is strictly above 1e-6; a rate of 1e-6, 0 or a running reverse is left alone.
#[test]
fn reverse_if_positive_leaves_a_rate_at_or_below_the_epsilon() {
    for rate in [EPS, 0.0, REVERSE_RATE] {
        let mut s = bound(1, 2);
        s.record_mut().rate = rate;
        let before = s.record().cloned();
        assert_eq!(s.reverse_if_positive(), RateEffects::default(), "rate {rate}");
        assert_eq!(s.record().cloned(), before, "rate {rate}");
    }
}

/// 0x007C1A45: a NaN rate does not compare, so `JP` skips the reverse.
#[test]
fn reverse_if_positive_leaves_a_nan_rate() {
    let mut s = bound(1, 2);
    s.record_mut().rate = f32::NAN;
    assert_eq!(s.reverse_if_positive(), RateEffects::default());
    assert!(s.record().unwrap().rate.is_nan());
}

/// A flag rate above 99 (reached at once by `SetRate`) is positive too, so it is reversed and its reached cleared.
#[test]
fn reverse_if_positive_reverses_a_flag_rate() {
    let mut s = stepping(AT_ONCE + 1.0);
    assert!(s.record().unwrap().reached);
    assert!(s.reverse_if_positive().rebase_root_motion);
    let r = s.record().unwrap();
    assert_eq!(r.rate, REVERSE_RATE);
    assert!(!r.reached);
}

/// 0x007C1A51 into `SetRate`'s 0x007C16BE-0x007C1736: a running record that has lost one of its lookups takes no
/// reverse; its rate is set to 0 and the host is told nothing.
#[test]
fn reverse_if_positive_stops_a_record_missing_a_lookup() {
    let mut s = stepping(RATE);
    s.record_mut().a = None;
    assert_eq!(s.reverse_if_positive(), RateEffects::default());
    let r = s.record().unwrap();
    assert_eq!(r.rate, 0.0);
    assert_eq!(r.creature, Some(2), "the partner is kept");
}

/// `SetDwarfOffsetFromTable` (0x007C1600): a creature of appearance row 3 with a table value above 1e-6 takes that
/// value as its dwarf offset (`SetDwarfOffset` 0x007C15C0), and the record is made where it had none (`GetRecord`
/// 0x007C1570).
#[test]
fn set_dwarf_offset_from_table_takes_the_value_for_a_dwarf() {
    let mut s = SyncAlign::new(1);
    assert!(s.record().is_none());
    s.set_dwarf_offset_from_table(true, Some(1.4));
    assert_eq!(s.record().map(|r| r.dwarf_offset), Some(1.4));
    s.set_dwarf_offset_from_table(true, Some(0.5));
    assert_eq!(s.record().map(|r| r.dwarf_offset), Some(0.5));
}

/// 0x007C1639: a creature whose appearance row is not 3 takes no offset; a record it has keeps its offset, and none
/// is made.
#[test]
fn set_dwarf_offset_from_table_sets_nothing_for_another_appearance() {
    let mut s = SyncAlign::new(1);
    s.set_dwarf_offset_from_table(false, Some(1.4));
    assert!(s.record().is_none());
    s.set_dwarf_offset(0.5);
    s.set_dwarf_offset_from_table(false, Some(1.4));
    assert_eq!(s.record().map(|r| r.dwarf_offset), Some(0.5));
}

/// 0x007C166C..0x007C1675: only a value strictly above 1e-6 is taken; 0, a negative value and 1e-6 itself leave the
/// offset.
#[test]
fn set_dwarf_offset_from_table_takes_only_a_value_above_1e_6() {
    let mut s = SyncAlign::new(1);
    s.set_dwarf_offset(0.5);
    for v in [0.0, -1.0, EPS] {
        s.set_dwarf_offset_from_table(true, Some(v));
        assert_eq!(s.record().map(|r| r.dwarf_offset), Some(0.5), "{v}");
    }
    let above = EPS * 2.0;
    s.set_dwarf_offset_from_table(true, Some(above));
    assert_eq!(s.record().map(|r| r.dwarf_offset), Some(above));
}

/// 0x007C1660: a getter that finds no value sets nothing, not the 1.0 the local was preset to (0x007C1642), and
/// makes no record.
#[test]
fn set_dwarf_offset_from_table_sets_nothing_where_the_table_has_no_value() {
    let mut s = SyncAlign::new(1);
    s.set_dwarf_offset_from_table(true, None::<f32>);
    assert!(s.record().is_none());
    s.set_dwarf_offset(0.5);
    s.set_dwarf_offset_from_table(true, None::<f32>);
    assert_eq!(s.record().map(|r| r.dwarf_offset), Some(0.5));
}

/// A node at `position` turned by `yaw` degrees about z, as the animation host gives it.
fn node_at(position: Vec3, yaw: f32) -> NodePlace {
    NodePlace {
        position,
        rotation: Quat::from_yaw_pitch_roll(yaw, 0.0, 0.0),
    }
}

/// A record bound to a partner as its victim (attacker byte +0x11 clear), its nodes filled so a rate can be set.
fn victim(owner: u32, partner: u32) -> SyncAlign {
    let mut s = SyncAlign::new(owner);
    s.bound = Some(partner);
    s.attach_record(false, true);
    let r = s.record_mut();
    r.a = Some(1);
    r.b = Some(1);
    s
}

fn quat_near(a: Quat, b: Quat) -> bool {
    // q and -q are the same turn.
    let dot = a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;
    (dot.abs() - 1.0).abs() <= TOLERANCE
}

/// `AdjustRootMotion` 0x007C1BD6-0x007C1C33: a victim's goal turn is `Vector3::ToAngle` of the bound creature's
/// facing (+0x130) negated, as a yaw only (`FromYawPitchRoll` with no pitch or roll); the nodes' turns do not enter
/// it.
#[test]
fn adjust_root_motion_turns_a_victim_away_from_its_partners_facing() {
    let s = victim(1, 2);
    // Facing +x, negated -x: a bearing of 90 degrees (to_angle is atan2(-x, y)).
    let (_, rot) = s.goal_pose(
        (Vec3::ZERO, Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0)),
        node_at(Vec3::ZERO, 50.0),
        node_at(Vec3::ZERO, 20.0),
        Vec3::X,
    );
    assert!(quat_near(rot, Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0)), "{rot:?}");
    assert!((rot.yaw() - 90.0).abs() < 1e-3);
    // Facing +y: turned about to 180.
    let (_, rot) = s.goal_pose(
        (Vec3::ZERO, Quat::IDENTITY),
        node_at(Vec3::ZERO, 0.0),
        node_at(Vec3::ZERO, 0.0),
        Vec3::Y,
    );
    assert!(quat_near(rot, Quat::from_yaw_pitch_roll(180.0, 0.0, 0.0)), "{rot:?}");
}

/// 0x007C1C38-0x007C1CBB: an attacker's goal yaw is its own (hook) node's yaw less the partner (root) node's plus
/// the root's own (argument c), own - (partner - root); the facing does not enter it, and there is no pitch or
/// roll.
#[test]
fn adjust_root_motion_gives_an_attacker_the_nodes_yaw_difference() {
    let s = bound(1, 2);
    let (_, rot) = s.goal_pose(
        (Vec3::ZERO, Quat::from_yaw_pitch_roll(10.0, 0.0, 0.0)),
        node_at(Vec3::ZERO, 50.0),
        node_at(Vec3::ZERO, 20.0),
        Vec3::X,
    );
    assert!((rot.yaw() - 40.0).abs() < 1e-3, "{}", rot.yaw());
    assert!(quat_near(rot, Quat::from_yaw_pitch_roll(40.0, 0.0, 0.0)), "{rot:?}");
}

/// 0x007C1D5F-0x007C1DDF: the goal's place is the own (hook) node's position less the partner node's offset from
/// the root place (b) times the dwarf offset (+0x14): own - dwarf * (partner - b), for victim and attacker alike.
#[test]
fn adjust_root_motion_places_the_goal_by_the_dwarf_scaled_offset() {
    let root = (Vec3::new(0.5, 0.0, 0.0), Quat::IDENTITY);
    let own = node_at(Vec3::new(1.0, 2.0, 0.0), 0.0);
    let partner = node_at(Vec3::new(3.0, 1.0, 0.0), 0.0);
    let mut s = bound(1, 2);
    // A dwarf offset of 1 (the record's default).
    let (at, _) = s.goal_pose(root, own, partner, Vec3::Y);
    assert_eq!(at, Vec3::new(-1.5, 1.0, 0.0));
    s.set_dwarf_offset(2.0);
    let (at, _) = s.goal_pose(root, own, partner, Vec3::Y);
    assert_eq!(at, Vec3::new(-4.0, 0.0, 0.0));
    let mut v = victim(1, 2);
    v.set_dwarf_offset(2.0);
    assert_eq!(v.goal_pose(root, own, partner, Vec3::Y).0, Vec3::new(-4.0, 0.0, 0.0));
}

/// 0x007C1E0A-0x007C1E52: a record that has reached its goal (+0x10) is given the goal's place and turn whole,
/// however far the root is, and stays reached.
#[test]
fn adjust_root_motion_once_reached_gives_the_goal_itself() {
    let mut s = victim(1, 2);
    s.set_rate(1.0);
    s.record_mut().reached = true;
    let root = (Vec3::ZERO, Quat::IDENTITY);
    let own = node_at(Vec3::new(5.0, 0.0, 0.0), 0.0);
    let partner = node_at(Vec3::ZERO, 0.0);
    let goal = s.goal_pose(root, own, partner, Vec3::X);
    let (p, r) = s.adjust_root_motion(0.1, root, own, partner, Vec3::X);
    assert_eq!((p, r), goal);
    assert_eq!(p, Vec3::new(5.0, 0.0, 0.0));
    assert!(s.record().unwrap().reached);
}

/// 0x007C1E5E-0x007C1E83: a record not yet at its goal steps the root (b, c) toward it with `StepToGoal` at a scale
/// of 1.0 over dt (a): forward, at the record's rate.
#[test]
fn adjust_root_motion_steps_toward_the_goal_at_a_scale_of_one() {
    let mut s = victim(1, 2);
    s.set_rate(1.0);
    let root = (Vec3::ZERO, Quat::IDENTITY);
    let own = node_at(Vec3::new(GOAL_DISTANCE, 0.0, 0.0), 0.0);
    let partner = node_at(Vec3::ZERO, 0.0);
    let goal = s.goal_pose(root, own, partner, Vec3::X);
    let (want_p, want_r, _) = s.step_to_goal(SHORT_STEP, root, goal, 1.0);
    let (p, r) = s.adjust_root_motion(SHORT_STEP, root, own, partner, Vec3::X);
    assert_eq!((p, r), (want_p, want_r));
    assert!(near(p.x, walked(SHORT_STEP, GOAL_DISTANCE)), "{p:?}");
    assert!(p.x > 0.0, "a scale of 1 walks toward the goal");
}

/// 0x007C1E8D: after the step the reached byte (+0x10) takes `StepToGoal`'s answer: clear while the root is beyond
/// the goal's radius, set once it is within it.
#[test]
fn adjust_root_motion_sets_reached_from_the_steps_answer() {
    let mut s = victim(1, 2);
    s.set_rate(1.0);
    let own = node_at(Vec3::new(GOAL_DISTANCE, 0.0, 0.0), 0.0);
    let partner = node_at(Vec3::ZERO, 0.0);
    s.adjust_root_motion(SHORT_STEP, (Vec3::ZERO, Quat::IDENTITY), own, partner, Vec3::X);
    assert!(!s.record().unwrap().reached);
    // The root within the radius of the goal: partner at the root, so the goal is own's place.
    let near_root = Vec3::new(GOAL_DISTANCE - GOAL_RADIUS * 0.5, 0.0, 0.0);
    let (_, r) = s.adjust_root_motion(
        SHORT_STEP,
        (near_root, Quat::IDENTITY),
        own,
        node_at(near_root, 0.0),
        Vec3::X,
    );
    assert!(s.record().unwrap().reached);
    assert!(
        quat_near(r, Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0)),
        "the goal's turn: {r:?}"
    );
}

/// Two creatures, the owner bound to the partner; the partner's hook 3 at `hook` and the owner's "root" node at the
/// origin, as the host gives them.
fn pair(hook: Vec3) -> (crate::world::World, u32, u32) {
    let mut w = crate::world::World::default();
    let owner = add_creature(&mut w, "owner", Vec3::ZERO);
    let partner = add_creature(&mut w, "partner", hook);
    w.model_state_mut(partner).unwrap().posed.crust_nodes = vec![(HOOK_ID, hook)];
    w.model_state_mut(owner).unwrap().posed.root_node = Some((Vec3::ZERO, Quat::IDENTITY));
    w.sync_bind(owner, partner);
    (w, owner, partner)
}

/// The hook the pairs' partners hold, along +x.
const HOOK: Vec3 = Vec3::new(HOOK_X, 0.0, 0.0);

/// Two creatures each with a hook 3 and a "root" node, the owner's record bound to the partner with its nodes
/// empty; no link (+4) and no record for the partner.
fn refresh_pair() -> (crate::world::World, u32, u32) {
    let mut w = crate::world::World::default();
    let owner = add_creature(&mut w, "owner", Vec3::ZERO);
    let partner = add_creature(&mut w, "partner", HOOK);
    for c in [owner, partner] {
        let m = w.model_state_mut(c).unwrap();
        m.posed.crust_nodes = vec![(HOOK_ID, HOOK)];
        m.posed.root_node = Some((Vec3::ZERO, Quat::IDENTITY));
    }
    w.sync_align_mut(owner).unwrap().record_mut().creature = Some(partner);
    (w, owner, partner)
}

/// Whether a creature's record has taken both of `UpdateRecord`'s (0x007C17C0) lookups: the hook 3 and the "root"
/// node.
fn refreshed(w: &crate::world::World, creature: u32) -> bool {
    w.sync_align(creature)
        .and_then(|s| s.record())
        .is_some_and(|r| r.a == Some(HOOK_ID as u32) && r.b == Some(ROOT_HANDLE))
}

/// Whether a creature's record is as `refresh_pair` left it: nodes empty.
fn untouched(w: &crate::world::World, creature: u32) -> bool {
    w.sync_align(creature)
        .and_then(|s| s.record())
        .is_none_or(|r| r.a.is_none() && r.b.is_none())
}

/// `AttachRecord` (0x007C1B20): the record is made (`GetRecord` 0x007C1570) whether or not the bound creature is
/// found.
#[test]
fn attach_record_makes_the_record_found_or_not() {
    let (mut w, owner, _) = pair(HOOK);
    attach_record(&mut w, owner, true);
    assert!(w.sync_align(owner).unwrap().record().is_some());

    let mut w = crate::world::World::default();
    let owner = add_creature(&mut w, "owner", Vec3::ZERO);
    w.sync_align_mut(owner);
    attach_record(&mut w, owner, true);
    assert!(
        w.sync_align(owner).unwrap().record().is_some(),
        "bound to none: made all the same"
    );
}

/// `AttachRecord`: the record's creature is the one the sync-align is bound to where that is a creature
/// (`GetCreatureById` 0x005D58C0), none where the id names no creature or is -1.
#[test]
fn attach_record_binds_the_record_to_a_creature_or_none() {
    let (mut w, owner, partner) = pair(HOOK);
    attach_record(&mut w, owner, false);
    assert_eq!(w.sync_align(owner).unwrap().record().unwrap().creature, Some(partner));

    let (mut w, owner, partner) = pair(HOOK);
    w.sync_align_mut(owner).unwrap().record_mut().creature = Some(partner);
    let thing = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "thing",
        "thing",
        0,
        Vec3::ZERO,
    );
    w.sync_bind(owner, thing);
    attach_record(&mut w, owner, false);
    assert_eq!(
        w.sync_align(owner).unwrap().record().unwrap().creature,
        None,
        "no creature"
    );

    let (mut w, owner, partner) = pair(HOOK);
    w.sync_align_mut(owner).unwrap().record_mut().creature = Some(partner);
    w.sync_align_mut(owner).unwrap().bound = None;
    attach_record(&mut w, owner, false);
    assert_eq!(w.sync_align(owner).unwrap().record().unwrap().creature, None, "-1");
}

/// `AttachRecord`: node a and the reached byte are cleared found or not (0x007C1B42-0x007C1B45); node b and the
/// rate are kept.
#[test]
fn attach_record_clears_a_and_reached_and_keeps_b_and_the_rate() {
    const B: u32 = 7;
    for bound_to_none in [false, true] {
        let (mut w, owner, _) = pair(HOOK);
        if bound_to_none {
            w.sync_align_mut(owner).unwrap().bound = None;
        }
        let r = w.sync_align_mut(owner).unwrap().record_mut();
        r.a = Some(5);
        r.b = Some(B);
        r.reached = true;
        r.rate = RATE;
        w.model_state_mut(owner).unwrap().posed.root_node = None;
        attach_record(&mut w, owner, false);
        let r = w.sync_align(owner).unwrap().record().unwrap();
        assert!(!r.reached, "{bound_to_none}");
        assert_eq!(r.rate, RATE, "{bound_to_none}");
        if bound_to_none {
            assert_eq!((r.a, r.b), (None, Some(B)));
        }
    }
}

/// `AttachRecord`: with a creature found the attacker byte takes the flag (0x007C1B4E); with none it keeps what it
/// held.
#[test]
fn attach_record_sets_the_attacker_byte_only_when_bound() {
    let (mut w, owner, _) = pair(HOOK);
    attach_record(&mut w, owner, true);
    assert!(w.sync_align(owner).unwrap().record().unwrap().attacker);
    attach_record(&mut w, owner, false);
    assert!(!w.sync_align(owner).unwrap().record().unwrap().attacker);

    let (mut w, owner, _) = pair(HOOK);
    w.sync_align_mut(owner).unwrap().record_mut().attacker = true;
    w.sync_align_mut(owner).unwrap().bound = None;
    attach_record(&mut w, owner, false);
    assert!(w.sync_align(owner).unwrap().record().unwrap().attacker, "kept");
}

/// `AttachRecord`: with a creature found its link (+0x748) is the owner's id (0x007C1B5E); with none no link
/// changes.
#[test]
fn attach_record_links_the_bound_creature_back_to_the_owner() {
    let (mut w, owner, partner) = pair(HOOK);
    attach_record(&mut w, owner, false);
    assert_eq!(w.sync_align(partner).unwrap().partner, Some(owner));

    let (mut w, owner, partner) = pair(HOOK);
    let thing = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "thing",
        "thing",
        0,
        Vec3::ZERO,
    );
    w.sync_bind(owner, thing);
    attach_record(&mut w, owner, false);
    assert!(w.sync_align(thing).is_none_or(|s| s.partner.is_none()));
    assert!(w.sync_align(partner).is_none_or(|s| s.partner.is_none()));
}

/// `AttachRecord`: with a creature found the record is refreshed (`UpdateRecord` 0x007C17C0 at 0x007C1B64): a is
/// the bound creature's hook, b the owner's root; with none a stays cleared and b is not refreshed.
#[test]
fn attach_record_refreshes_the_record_only_when_bound() {
    let (mut w, owner, _) = pair(HOOK);
    attach_record(&mut w, owner, false);
    let r = w.sync_align(owner).unwrap().record().unwrap();
    assert_eq!((r.a, r.b), (Some(HOOK_ID as u32), Some(ROOT_HANDLE)));

    let (mut w, owner, _) = pair(HOOK);
    w.sync_align_mut(owner).unwrap().bound = None;
    attach_record(&mut w, owner, false);
    let r = w.sync_align(owner).unwrap().record().unwrap();
    assert_eq!((r.a, r.b), (None, None));
}

/// Two creatures, the owner's link (+4) naming the partner and the partner's record bound back to the owner; both
/// rates 0.
fn rates_pair() -> (crate::world::World, u32, u32) {
    let mut w = crate::world::World::default();
    let owner = add_creature(&mut w, "owner", Vec3::ZERO);
    let partner = add_creature(&mut w, "partner", HOOK);
    w.sync_align_mut(owner).unwrap().record_mut().creature = Some(partner);
    w.sync_align_mut(owner).unwrap().partner = Some(partner);
    w.sync_align_mut(partner).unwrap().record_mut().creature = Some(owner);
    (w, owner, partner)
}

fn set_rates(w: &mut crate::world::World, owner: u32, own: f32, partner: u32, theirs: f32) {
    w.sync_align_mut(owner).unwrap().record_mut().rate = own;
    w.sync_align_mut(partner).unwrap().record_mut().rate = theirs;
}

/// `AreBothRatesStopped` (0x007C1AA0): no record of its own (0x007C1AAF) and no link is stopped; so is a creature
/// with no sync-align made.
#[test]
fn are_both_rates_stopped_with_no_record_and_no_partner_is_true() {
    let mut w = crate::world::World::default();
    let owner = add_creature(&mut w, "owner", Vec3::ZERO);
    assert!(are_both_rates_stopped(&w, owner));
    w.sync_align_mut(owner);
    assert!(are_both_rates_stopped(&w, owner));
}

/// `AreBothRatesStopped`: its own rate above 1e-6 (0x007C1ABC-0x007C1AC4) is running, whatever the partner.
#[test]
fn are_both_rates_stopped_is_false_while_its_own_rate_runs() {
    let (mut w, owner, partner) = rates_pair();
    for theirs in [0.0, REVERSE_RATE, RATE] {
        set_rates(&mut w, owner, RATE, partner, theirs);
        assert!(!are_both_rates_stopped(&w, owner), "{theirs}");
    }
    w.sync_align_mut(owner).unwrap().partner = None;
    assert!(!are_both_rates_stopped(&w, owner));
}

/// `AreBothRatesStopped`: its own rate of exactly 1e-6 (0x00B21F4C), 0 or a reverse counts as stopped.
#[test]
fn are_both_rates_stopped_counts_its_own_rate_at_or_below_the_epsilon_stopped() {
    let (mut w, owner, partner) = rates_pair();
    for own in [EPS, 0.0, REVERSE_RATE] {
        set_rates(&mut w, owner, own, partner, 0.0);
        assert!(are_both_rates_stopped(&w, owner), "{own}");
    }
}

/// `AreBothRatesStopped`: the creature its link names (0x007C1AD7), bound back to this owner
/// (0x007C1AEA-0x007C1AEF), with a rate above 1e-6 (0x007C1AF7-0x007C1B02) is running.
#[test]
fn are_both_rates_stopped_is_false_while_a_partner_bound_back_runs() {
    let (mut w, owner, partner) = rates_pair();
    set_rates(&mut w, owner, 0.0, partner, RATE);
    assert!(!are_both_rates_stopped(&w, owner));
}

/// `AreBothRatesStopped`: a partner bound to someone else, or with no record (0x007C1AE8), does not count.
#[test]
fn are_both_rates_stopped_ignores_a_partner_not_bound_back() {
    const SOMEONE_ELSE: u32 = 999;
    let (mut w, owner, partner) = rates_pair();
    set_rates(&mut w, owner, 0.0, partner, RATE);
    w.sync_align_mut(partner).unwrap().record_mut().creature = Some(SOMEONE_ELSE);
    assert!(are_both_rates_stopped(&w, owner));

    let (mut w, owner, partner) = rates_pair();
    w.remove_part::<SyncAlign>(partner);
    assert!(are_both_rates_stopped(&w, owner));
    assert!(w.sync_align(partner).is_none(), "no sync-align made for the partner");
}

/// `AreBothRatesStopped`: a link naming no creature (`GetCreatureById` 0x005D58C0 null, 0x007C1ADE), or none, has
/// no partner: the answer is its own rate's.
#[test]
fn are_both_rates_stopped_with_a_link_to_no_creature_rests_on_its_own_rate() {
    let (mut w, owner, _) = rates_pair();
    let thing = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "thing",
        "thing",
        0,
        Vec3::ZERO,
    );
    let r = w.sync_align_mut(thing).unwrap().record_mut();
    r.creature = Some(owner);
    r.rate = RATE;
    w.sync_align_mut(owner).unwrap().partner = Some(thing);
    assert!(are_both_rates_stopped(&w, owner));
    w.sync_align_mut(owner).unwrap().partner = None;
    assert!(are_both_rates_stopped(&w, owner));
    w.sync_align_mut(owner).unwrap().record_mut().rate = RATE;
    assert!(!are_both_rates_stopped(&w, owner));
}

/// `AreBothRatesStopped`: a partner bound back whose rate is 1e-6, 0 or a reverse counts as stopped.
#[test]
fn are_both_rates_stopped_counts_a_partner_at_or_below_the_epsilon_stopped() {
    let (mut w, owner, partner) = rates_pair();
    for theirs in [EPS, 0.0, REVERSE_RATE] {
        set_rates(&mut w, owner, 0.0, partner, theirs);
        assert!(are_both_rates_stopped(&w, owner), "{theirs}");
    }
}

/// `RefreshWithPartner` (0x007C1A60): with no link (+4 is -1, the JZ at 0x007C1A69) only the owner's record is
/// refreshed, even where the partner's record is bound to it.
#[test]
fn refresh_with_partner_without_a_link_refreshes_only_the_owner() {
    let (mut w, owner, partner) = refresh_pair();
    w.sync_align_mut(partner).unwrap().record_mut().creature = Some(owner);
    refresh_with_partner(&mut w, owner);
    assert!(refreshed(&w, owner));
    assert!(untouched(&w, partner));
}

/// `RefreshWithPartner`: a linked creature whose record is bound to this owner (0x007C1A85-0x007C1A8A) is refreshed
/// (0x007C1A92), and the owner too (0x007C1A9A).
#[test]
fn refresh_with_partner_refreshes_a_partner_bound_back_and_the_owner() {
    let (mut w, owner, partner) = refresh_pair();
    w.sync_align_mut(owner).unwrap().partner = Some(partner);
    w.sync_align_mut(partner).unwrap().record_mut().creature = Some(owner);
    refresh_with_partner(&mut w, owner);
    assert!(refreshed(&w, partner));
    assert!(refreshed(&w, owner));
}

/// `RefreshWithPartner`: a linked creature bound to someone else, or with no record (the null test at 0x007C1A83),
/// is left as it is (no record made); the owner is still refreshed.
#[test]
fn refresh_with_partner_leaves_a_partner_bound_elsewhere_or_without_a_record() {
    const SOMEONE_ELSE: u32 = 999;
    let (mut w, owner, partner) = refresh_pair();
    w.sync_align_mut(owner).unwrap().partner = Some(partner);
    w.sync_align_mut(partner).unwrap().record_mut().creature = Some(SOMEONE_ELSE);
    refresh_with_partner(&mut w, owner);
    assert!(untouched(&w, partner));
    assert!(refreshed(&w, owner));

    let (mut w, owner, partner) = refresh_pair();
    w.sync_align_mut(owner).unwrap().partner = Some(partner);
    refresh_with_partner(&mut w, owner);
    assert!(
        w.sync_align(partner).is_none_or(|s| s.record().is_none()),
        "no record made"
    );
    assert!(refreshed(&w, owner));
}

/// `RefreshWithPartner`: a link naming no creature (`GetCreatureById` 0x005D58C0 null, the JZ at 0x007C1A79)
/// refreshes only the owner, even where the object it names has a record bound to the owner.
#[test]
fn refresh_with_partner_with_a_link_to_no_creature_refreshes_only_the_owner() {
    let (mut w, owner, _) = refresh_pair();
    let thing = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "thing",
        "thing",
        0,
        Vec3::ZERO,
    );
    w.model_state_mut(thing).unwrap().posed.root_node = Some((Vec3::ZERO, Quat::IDENTITY));
    w.sync_align_mut(thing).unwrap().record_mut().creature = Some(owner);
    w.sync_align_mut(owner).unwrap().partner = Some(thing);
    refresh_with_partner(&mut w, owner);
    assert!(untouched(&w, thing));
    assert!(refreshed(&w, owner));
}

/// `RefreshWithPartner` ends in the owner's `UpdateRecord` (0x007C17C0): its bound record takes the bound
/// creature's hook in `a` and its own root in `b`; an owner with no root node takes none in `b`, and an unbound
/// record is left as it is.
#[test]
fn refresh_with_partner_fills_the_owners_record_from_its_nodes() {
    let (mut w, owner, _) = refresh_pair();
    w.model_state_mut(owner).unwrap().posed.root_node = None;
    refresh_with_partner(&mut w, owner);
    let r = w.sync_align(owner).unwrap().record().unwrap();
    assert_eq!(r.a, Some(HOOK_ID as u32));
    assert_eq!(r.b, None);

    let (mut w, owner, _) = refresh_pair();
    w.sync_align_mut(owner).unwrap().record_mut().creature = None;
    refresh_with_partner(&mut w, owner);
    assert!(untouched(&w, owner));
}

/// A rate as an event's text gives it.
fn text(rate: f32) -> String {
    rate.to_string()
}

/// `OnAttachPointEvent` (0x0069E5B0): a creature bound to a partner takes the event's rate, its record attached to
/// the partner for a rate above 0 (the attacker's byte by the event's kind), the partner linked back (+0x748); one
/// bound to none does nothing.
#[test]
fn an_attach_point_event_attaches_the_record_and_sets_the_rate() {
    let (mut w, owner, partner) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(RATE));
    let record = w.sync_align(owner).unwrap().record().unwrap();
    assert!(record.attacker && record.rate == RATE && record.creature == Some(partner));
    assert_eq!(
        w.sync_align(partner).unwrap().partner,
        Some(owner),
        "the partner's link points back"
    );
    on_attach_point_event(&mut w, owner, VICTIM_ATTACH_EVENT, &text(SLOW_RATE));
    let record = w.sync_align(owner).unwrap().record().unwrap();
    assert!(!record.attacker && record.rate == SLOW_RATE);
    // Bound to none: nothing, not even a record.
    let loose = add_creature(&mut w, "loose", Vec3::ZERO);
    on_attach_point_event(&mut w, loose, ATTACKER_ATTACH_EVENT, &text(RATE));
    assert!(w.sync_align(loose).is_none());
}

/// `OnAttachPointEvent` (0x0069E5B0): a creature whose sync-align is bound to none (+0x744 is -1, the JZ at
/// 0x0069E5F0) neither attaches nor sets a rate, though it has a sync-align of its own.
#[test]
fn an_attach_point_event_on_a_creature_bound_to_none_does_nothing() {
    let (mut w, _, partner) = pair(HOOK);
    let loose = add_creature(&mut w, "loose", Vec3::ZERO);
    w.sync_align_mut(loose);
    w.ecs_mut().resource_mut::<SyncRequests>().0.clear();
    on_attach_point_event(&mut w, loose, ATTACKER_ATTACH_EVENT, &text(RATE));
    on_attach_point_event(&mut w, loose, VICTIM_ATTACH_EVENT, &text(-RATE));
    assert!(w.sync_align(loose).unwrap().record().is_none(), "no record made");
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty(), "no rate set");
    assert!(w.sync_align(partner).is_none_or(|s| s.partner.is_none()));
}

/// `OnAttachPointEvent` (0x0069E5B0): the event's text is read by `ForScript_StringToFloat` (0x004C09D0, `wcstod`):
/// blanks skipped, the number it starts with taken and what follows it ignored; text with no number is 0, which
/// attaches nothing.
#[test]
fn an_attach_point_events_text_is_read_as_wcstod_reads_it() {
    let (mut w, owner, partner) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, "  2.5e0 metres");
    let record = w.sync_align(owner).unwrap().record().unwrap();
    assert_eq!(record.rate, FRACTION_RATE);
    assert_eq!(record.creature, Some(partner));
    let (mut w, owner, partner) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, "fast");
    assert!(
        w.sync_align(owner).unwrap().record().is_none(),
        "no number is 0: nothing attached"
    );
    assert!(w.sync_align(partner).is_none_or(|s| s.partner.is_none()));
}

/// `OnAttachPointEvent` (0x0069E5B0): the record's attacker byte is the event's kind compared with 0x25 (SETZ at
/// 0x0069E601), set again by each attaching event.
#[test]
fn the_attacker_byte_follows_the_events_kind() {
    let (mut w, owner, _) = pair(HOOK);
    on_attach_point_event(&mut w, owner, VICTIM_ATTACH_EVENT, &text(RATE));
    assert!(!w.sync_align(owner).unwrap().record().unwrap().attacker);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(RATE));
    assert!(w.sync_align(owner).unwrap().record().unwrap().attacker);
    on_attach_point_event(&mut w, owner, VICTIM_ATTACH_EVENT, &text(SLOW_RATE));
    assert!(!w.sync_align(owner).unwrap().record().unwrap().attacker);
}

/// `OnAttachPointEvent` (0x0069E5B0): a rate of 0 or below skips `AttachRecord` (the JP at 0x0069E632): the record
/// is bound to no creature and the partner is not linked back.
#[test]
fn a_rate_of_zero_or_below_attaches_no_record() {
    for rate in [0.0, -RATE] {
        let (mut w, owner, partner) = pair(HOOK);
        on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(rate));
        assert!(
            w.sync_align(owner)
                .unwrap()
                .record()
                .is_none_or(|r| r.creature.is_none() && r.rate == 0.0),
            "{rate}: not attached, no rate taken"
        );
        assert!(w.sync_align(partner).is_none_or(|s| s.partner.is_none()), "{rate}");
        assert!(!w.sync_rate_runs(owner));
    }
}

/// `OnAttachPointEvent` (0x0069E5B0): `SetRate` (0x007C1690, CALL at 0x0069E64A) takes every bound creature's rate,
/// attached or not: after an attaching event, a negative one reverses from here (the root motion rebased) on the
/// record already attached, and a 0 lets go of the partner (its link unset, the root motion's flags cleared).
#[test]
fn every_rate_is_set_whether_or_not_the_record_is_attached() {
    let (mut w, owner, partner) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(RATE));
    flagged(&mut w, owner);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(REVERSE_RATE));
    let s = w.sync_align(owner).unwrap();
    assert!(s.is_rate_negative());
    assert_eq!(s.record().unwrap().creature, Some(partner), "still attached");
    assert!(rebased(&w, owner) && !flags_cleared(&w, owner));
    on_attach_point_event(&mut w, owner, VICTIM_ATTACH_EVENT, &text(0.0));
    let record = w.sync_align(owner).unwrap().record().unwrap();
    assert!(record.creature.is_none() && record.rate == 0.0);
    assert_eq!(
        w.sync_align(partner).unwrap().partner,
        None,
        "the partner's link let go"
    );
    assert!(flags_cleared(&w, owner));
    assert!(
        w.ecs().resource::<SyncRequests>().0.is_empty(),
        "written inside the call"
    );
}

/// `SetRate` (0x007C1690) takes no rate for a record that lacks the bound creature's hook or the owner's "root"
/// node (`UpdateRecord` found none).
#[test]
fn a_record_without_its_nodes_takes_no_rate() {
    let (mut w, owner, partner) = pair(HOOK);
    w.model_state_mut(partner).unwrap().posed.crust_nodes.clear();
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(RATE));
    assert!(!w.sync_rate_runs(owner));
}

/// `OnCommandStarted` (0x006A00B0): an ExecuteEffect (0x20, the JZ at 0x006A00B5) beginning leaves the pair as it
/// is: the rate runs, the record names its partner, the partner's link points back and nothing is asked of the
/// host.
#[test]
fn an_execute_effect_beginning_keeps_the_pair() {
    let (mut w, owner, partner) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(RATE));
    flagged(&mut w, owner);
    on_command_started(&mut w, owner, crate::game::commands::EXECUTE_EFFECT);
    assert!(w.sync_rate_runs(owner) && !flags_cleared(&w, owner));
    let record = w.sync_align(owner).unwrap().record().unwrap();
    assert!(record.rate == RATE && record.creature == Some(partner));
    assert_eq!(w.sync_align(partner).unwrap().partner, Some(owner));
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty());
}

/// `OnCommandStarted` (0x006A00B0): any other command beginning is `SetRate(0)` (0x006A00C3): the rate 0, the
/// record let go of its creature, the partner's link (+0x748) unset and the root motion's flags cleared.
#[test]
fn any_other_command_beginning_lets_go_of_the_pair() {
    for command in [
        crate::game::commands::PLAY_ANIMATION,
        crate::game::commands::EXECUTE_EFFECT + 1,
        0,
    ] {
        let (mut w, owner, partner) = pair(HOOK);
        on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(RATE));
        flagged(&mut w, owner);
        on_command_started(&mut w, owner, command);
        assert!(!w.sync_rate_runs(owner), "{command}");
        let record = w.sync_align(owner).unwrap().record().unwrap();
        assert!(record.rate == 0.0 && record.creature.is_none(), "{command}");
        assert_eq!(w.sync_align(partner).unwrap().partner, None, "{command}");
        assert!(flags_cleared(&w, owner), "{command}");
    }
}

/// Fixture: when a lunge's placement ends, ms.
const LUNGE_END_MS: i32 = 500;

/// `OnCommandStarted` (0x006A00B0)'s `SetRate(0)` clears the root motion's flags inside the call (0x007C17A8 to
/// 0x007C17AE); the swing the command then begins sets its lunge (`StartRootMotionLunge` 0x006A3C50). The lunge
/// stands: nothing is left for a later frame to clear over it.
#[test]
fn a_lunge_begun_after_a_command_lets_go_of_the_pair_stands() {
    let (mut w, owner, _) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(RATE));
    on_command_started(&mut w, owner, crate::game::commands::PLAY_ANIMATION);
    w.creature_mut(owner)
        .unwrap()
        .root_motion
        .start_lunge(HOOK, LUNGE_END_MS);
    assert!(w.creature_data(owner).root_motion.is_lunging());
    assert!(
        w.ecs().resource::<SyncRequests>().0.is_empty(),
        "nothing left to clear it later"
    );
}

/// `OnCommandStarted` (0x006A00B0) of a creature with no rate running: `SetRate(0)` finds nothing to let go and
/// asks nothing, for a creature with no record, one bound but never attached, and one already let go.
#[test]
fn a_command_beginning_with_no_rate_running_changes_nothing() {
    let (mut w, owner, partner) = pair(HOOK);
    let loose = add_creature(&mut w, "loose", Vec3::ZERO);
    on_command_started(&mut w, loose, crate::game::commands::PLAY_ANIMATION);
    assert!(w.sync_align(loose).is_none_or(|s| s.record().is_none()));
    on_command_started(&mut w, owner, crate::game::commands::PLAY_ANIMATION);
    assert!(w.sync_align(owner).unwrap().record().is_none());
    assert_eq!(w.sync_align(owner).unwrap().bound, Some(partner), "the binding stays");
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty());
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(RATE));
    on_command_started(&mut w, owner, crate::game::commands::PLAY_ANIMATION);
    w.ecs_mut().resource_mut::<SyncRequests>().0.clear();
    on_command_started(&mut w, owner, crate::game::commands::PLAY_ANIMATION);
    assert!(
        w.ecs().resource::<SyncRequests>().0.is_empty(),
        "already let go: nothing asked again"
    );
}

/// `StopPartnerRate` (0x007C1EA0): a creature whose link names a partner whose record is bound to it stops the
/// partner's rate; a partner bound to another creature is left running.
#[test]
fn stopping_a_creature_stops_its_partner_while_the_partner_is_bound_to_it() {
    let (mut w, a, b) = pair(HOOK);
    w.model_state_mut(a).unwrap().posed.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
    w.model_state_mut(b).unwrap().posed.root_node = Some((Vec3::ZERO, Quat::IDENTITY));
    w.sync_bind(b, a);
    on_attach_point_event(&mut w, a, ATTACKER_ATTACH_EVENT, &text(RATE));
    on_attach_point_event(&mut w, b, VICTIM_ATTACH_EVENT, &text(RATE));
    assert!(w.sync_rate_runs(a) && w.sync_rate_runs(b));
    // a's link is b (b attached last, so b's record named a: a's link is b); stopping a stops b.
    stop_partner_rate(&mut w, a);
    assert!(!w.sync_rate_runs(b) && w.sync_rate_runs(a));
    // b bound to someone else: a's stop does not reach it.
    on_attach_point_event(&mut w, b, VICTIM_ATTACH_EVENT, &text(RATE));
    let other = add_creature(&mut w, "other", Vec3::ZERO);
    w.sync_bind(b, other);
    w.sync_align_mut(b).unwrap().record_mut().creature = Some(other);
    stop_partner_rate(&mut w, a);
    assert!(w.sync_rate_runs(b));
}

/// Two creatures each bound to the other and both running; `a`'s link (+4) names `b`, whose record is bound back to
/// `a`.
fn both_running() -> (crate::world::World, u32, u32) {
    let (mut w, a, b) = pair(HOOK);
    w.model_state_mut(a).unwrap().posed.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
    w.model_state_mut(b).unwrap().posed.root_node = Some((Vec3::ZERO, Quat::IDENTITY));
    w.sync_bind(b, a);
    on_attach_point_event(&mut w, a, ATTACKER_ATTACH_EVENT, &text(RATE));
    on_attach_point_event(&mut w, b, VICTIM_ATTACH_EVENT, &text(RATE));
    assert_eq!(w.sync_align(a).unwrap().partner, Some(b));
    assert!(w.sync_rate_runs(a) && w.sync_rate_runs(b));
    w.ecs_mut().resource_mut::<SyncRequests>().0.clear();
    (w, a, b)
}

/// `StopPartnerRate` 0x007C1EA6-0x007C1EA9: a creature whose link names no one (-1) sets no rate anywhere.
#[test]
fn stop_partner_rate_with_no_link_changes_nothing() {
    let (mut w, a, b) = both_running();
    w.sync_align_mut(a).unwrap().partner = None;
    let before = (w.sync_align(a).cloned(), w.sync_align(b).cloned());
    stop_partner_rate(&mut w, a);
    assert_eq!((w.sync_align(a).cloned(), w.sync_align(b).cloned()), before);
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty());
    // A creature with no sync-align made has no link either.
    let lone = add_creature(&mut w, "lone", Vec3::ZERO);
    stop_partner_rate(&mut w, lone);
    assert!(w.sync_rate_runs(b) && w.ecs().resource::<SyncRequests>().0.is_empty());
}

/// 0x007C1EB2-0x007C1EB9: a link to an id `GetCreatureById` finds no creature for (an object of another type, or no
/// object) changes nothing, even where a sync-align is kept under that id bound back to this one.
#[test]
fn stop_partner_rate_with_a_link_to_no_creature_changes_nothing() {
    let (mut w, a, _) = both_running();
    let thing = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "thing",
        "thing",
        0,
        Vec3::ZERO,
    );
    {
        let s = w.sync_align_mut(thing).unwrap();
        s.bound = Some(a);
        let r = s.record_mut();
        r.creature = Some(a);
        r.a = Some(1);
        r.b = Some(1);
        s.set_rate(RATE);
    }
    w.sync_align_mut(a).unwrap().partner = Some(thing);
    stop_partner_rate(&mut w, a);
    assert!(w.sync_align(thing).unwrap().is_rate_positive());
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty());
    // An id no object has.
    let none = thing + 1000;
    w.sync_align_mut(a).unwrap().partner = Some(none);
    stop_partner_rate(&mut w, a);
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty() && w.sync_rate_runs(a));
}

/// 0x007C1EBB-0x007C1EC3: a linked creature with no record (+0x750 null) changes nothing, and is given none.
#[test]
fn stop_partner_rate_with_a_linked_creature_without_a_record_changes_nothing() {
    let (mut w, a, b) = both_running();
    let bare = add_creature(&mut w, "bare", Vec3::ZERO);
    w.sync_bind(bare, a);
    w.sync_align_mut(a).unwrap().partner = Some(bare);
    stop_partner_rate(&mut w, a);
    assert!(w.sync_align(bare).unwrap().record().is_none());
    assert!(w.sync_rate_runs(a) && w.sync_rate_runs(b));
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty());
}

/// 0x007C1EC5-0x007C1ECA: a linked creature whose record is bound to some other creature keeps its rate and its
/// creature.
#[test]
fn stop_partner_rate_leaves_a_partner_bound_to_another() {
    let (mut w, a, b) = both_running();
    let other = add_creature(&mut w, "other", Vec3::ZERO);
    w.sync_align_mut(b).unwrap().record_mut().creature = Some(other);
    stop_partner_rate(&mut w, a);
    assert!(w.sync_rate_runs(b));
    assert_eq!(w.sync_align(b).unwrap().record().unwrap().creature, Some(other));
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty());
}

/// 0x007C1ECC-0x007C1ED8: a linked creature bound back to this one is given `SetRate(0)` on its own sync-align: its
/// rate stops, it lets go of this creature (whose link, +0x748, is cleared), and its own root motion's flags are
/// cleared; this creature's rate runs on.
#[test]
fn stop_partner_rate_sets_the_bound_partners_rate_to_zero() {
    let (mut w, a, b) = both_running();
    flagged(&mut w, b);
    stop_partner_rate(&mut w, a);
    let r = w.sync_align(b).unwrap().record().unwrap();
    assert_eq!(r.rate, 0.0);
    assert_eq!(r.creature, None);
    assert!(!w.sync_rate_runs(b));
    assert_eq!(
        w.sync_align(a).unwrap().partner,
        None,
        "SetRate(0)'s unlink of the creature it let go"
    );
    assert!(flags_cleared(&w, b));
    assert!(w.sync_rate_runs(a));
    // A second stop finds no link and does nothing more.
    flagged(&mut w, b);
    stop_partner_rate(&mut w, a);
    assert!(!flags_cleared(&w, b));
}

/// `AdjustRootMotion` (0x007C1B70) through `ApplyRootMotion` (0x006A3324): a positive rate steps the model's root
/// toward the bound creature's hook; at the goal the pose is the goal.
#[test]
fn a_positive_rate_walks_the_creature_onto_its_partners_hook() {
    let (mut w, owner, _) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(SLOW_RATE));
    let model = (Vec3::ZERO, Quat::IDENTITY);
    let step = w.sync_root_pose(owner, SECOND, model, Vec3::ZERO, Vec3::Y).unwrap();
    assert!(near(step.goal.x, walked(SLOW_RATE * SECOND, HOOK_X)), "{:?}", step.goal);
    // A rate over the flag's bound is at the goal at once.
    set_rate(&mut w, owner, AT_ONCE + 1.0);
    let step = w
        .sync_root_pose(owner, f32::EPSILON, model, Vec3::ZERO, Vec3::Y)
        .unwrap();
    assert!(near(step.goal.x, HOOK.x));
}

/// `AdjustRootMotion` 0x007C1BD6: a victim's goal turn is read from the bound creature's facing (+0x130 of the
/// record's creature), negated: a victim bound to a partner facing +x is turned to face -x.
#[test]
fn a_victims_turn_is_its_bound_partners_facing_negated() {
    let (mut w, owner, partner) = pair(HOOK);
    w.place_mut(partner).unwrap().orientation = Vec3::X;
    w.place_mut(owner).unwrap().orientation = Vec3::Y;
    on_attach_point_event(&mut w, owner, VICTIM_ATTACH_EVENT, &text(AT_ONCE + 1.0));
    assert!(!w.sync_align(owner).unwrap().record().unwrap().attacker);
    let model = (Vec3::ZERO, Quat::IDENTITY);
    let step = w.sync_root_pose(owner, SECOND, model, Vec3::ZERO, Vec3::Y).unwrap();
    assert!(
        near(step.orientation.x, -1.0) && near(step.orientation.y, 0.0),
        "{:?}",
        step.orientation
    );
}

/// A negative rate (`ReverseIfPositive`, 0x007C1A30): the root is stepped back toward the creature's own place
/// (`StepToGoal` at a scale of -1, 0x006A342E), and arriving there (the second step, 0x006A35AB) sets the rate
/// to 0.
#[test]
fn a_reverse_walks_the_pose_home_and_ends_there() {
    let (mut w, owner, _) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(SLOW_RATE));
    flagged(&mut w, owner);
    reverse_if_positive(&mut w, owner);
    assert!(w.sync_align(owner).unwrap().is_rate_negative());
    assert!(rebased(&w, owner));
    // The model is away from home; a step of `dt` seconds at the reverse's rate moves it that much nearer, and not
    // yet home.
    let (away, dt) = (AWAY, STEP / REVERSE_RATE.abs());
    let model = (Vec3::new(away, 0.0, 0.0), Quat::IDENTITY);
    let step = w.sync_root_pose(owner, dt, model, Vec3::ZERO, Vec3::Y).unwrap();
    assert!(near(step.goal.x, away - walked(STEP, away)), "{:?}", step.goal);
    w.sync_reverse_step(owner, dt, model, Vec3::ZERO, 0.0, Vec3::Y);
    assert!(w.sync_align(owner).unwrap().is_rate_negative());
    // Within the goal's radius of home the step arrives and the rate is 0.
    let home = (Vec3::new(GOAL_RADIUS * STEP, 0.0, 0.0), Quat::IDENTITY);
    w.sync_reverse_step(owner, dt, home, Vec3::ZERO, 0.0, Vec3::Y);
    assert!(!w.sync_rate_runs(owner));
}

/// A pair whose owner reverses: attached at a positive rate, then `ReverseIfPositive` (0x007C1A30) to
/// [`REVERSE_RATE`].
fn reversing_pair() -> (crate::world::World, u32) {
    let (mut w, owner, _) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(SLOW_RATE));
    reverse_if_positive(&mut w, owner);
    assert!(w.sync_align(owner).unwrap().is_rate_negative());
    (w, owner)
}

/// `ApplyRootMotion` (0x006A3150) moves by the sync-align only for a creature that has a record (+0x750 tested at
/// 0x006A32BA and 0x006A32F3): one with none, or none bound, has no sync pose and its rate does not run.
#[test]
fn a_creature_with_no_record_has_no_sync_pose() {
    let mut w = crate::world::World::default();
    let loose = add_creature(&mut w, "loose", Vec3::ZERO);
    let model = (Vec3::ZERO, Quat::IDENTITY);
    assert!(!w.sync_rate_runs(loose));
    assert_eq!(w.sync_root_pose(loose, SECOND, model, Vec3::ZERO, Vec3::Y), None);
    let (mut w, owner, _) = pair(HOOK);
    assert!(!w.sync_rate_runs(owner), "bound but never attached");
    assert_eq!(w.sync_root_pose(owner, SECOND, model, Vec3::ZERO, Vec3::Y), None);
}

/// `ApplyRootMotion` (0x006A3150): a rate within 1e-6 of 0, either side and the bound itself included (`FABS` and
/// `TEST AH, 0x41` at 0x006A32C7-0x006A32D8; the strict tests at 0x006A32FC and 0x0069F840), runs no sync move, so
/// a frame whose root motion gave nothing leaves the creature where it is and one that gave a pose takes the
/// clip's.
#[test]
fn a_rate_within_the_epsilon_runs_no_sync_move() {
    let model = (Vec3::new(AWAY, 0.0, 0.0), Quat::IDENTITY);
    for rate in [0.0, EPS, -EPS] {
        let (mut w, owner, _) = pair(HOOK);
        on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(SLOW_RATE));
        w.sync_align_mut(owner).unwrap().record_mut().rate = rate;
        assert!(!w.sync_rate_runs(owner), "{rate}");
        assert_eq!(
            w.sync_root_pose(owner, SECOND, model, Vec3::ZERO, Vec3::Y),
            None,
            "{rate}"
        );
    }
}

/// `ApplyRootMotion` (0x006A3150): with no rate running the creature is moved by the root motion's own pose
/// (0x006A346E-0x006A3480), not the sync-align's: a record let go (`SetRate(0)`) gives no sync pose.
#[test]
fn with_no_rate_running_the_root_motion_moves_the_creature() {
    let (mut w, owner, _) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(SLOW_RATE));
    set_rate(&mut w, owner, 0.0);
    let model = (Vec3::ZERO, Quat::IDENTITY);
    assert_eq!(w.sync_root_pose(owner, SECOND, model, Vec3::ZERO, Vec3::Y), None);
}

/// `ApplyRootMotion` (0x006A3150): the goal's z is the ground's (+0x1C0 after `RefreshGroundCache`,
/// 0x006A3485-0x006A3499), whatever z the pose gave; with the manual placement set the creature is placed there
/// plainly (`SetPosition`, 0x006A34CA).
#[test]
fn the_goal_takes_the_grounds_z() {
    let ground_z = 0.5;
    let placed = crate::ai::movement::plain_placement(Vec3::new(1.0, 2.0, 3.0), ground_z);
    assert_eq!(placed, Vec3::new(1.0, 2.0, ground_z));
}

/// `ApplyRootMotion` (0x006A3150) tests +0x420 alone (0x006A3492): a living creature with its manual placement set
/// is placed plainly (`SetPosition`, 0x006A34CA); with it clear it goes through the controller (`MoveTo`, vtable
/// +0x11C, 0x006A34BD).
#[test]
fn the_manual_placement_alone_places_a_creature_plainly() {
    let (mut w, owner, _) = pair(HOOK);
    assert!(
        !crate::ai::movement::plain_placed(&w, &crate::game::NoTables, owner),
        "clear: the controller"
    );
    w.place_mut(owner).unwrap().placement.manual = true;
    assert!(
        crate::ai::movement::plain_placed(&w, &crate::game::NoTables, owner),
        "set: plainly"
    );
    w.place_mut(owner).unwrap().placement.manual = false;
    assert!(
        !crate::ai::movement::plain_placed(&w, &crate::game::NoTables, owner),
        "a zero byte is clear"
    );
}

/// `ApplyRootMotion` (0x006A3150): a positive rate's pose is `AdjustRootMotion`'s (0x006A3324) from the model,
/// whatever the root motion left (the place and orientation passed play no part), and its orientation is
/// `FromAngle` of the yaw of the rotation it gave (0x006A332E-0x006A3354).
#[test]
fn a_positive_rate_takes_its_pose_from_the_model_alone() {
    let (mut w, owner, _) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(SLOW_RATE));
    let model = (Vec3::ZERO, Quat::IDENTITY);
    let one = w.sync_root_pose(owner, SECOND, model, Vec3::ZERO, Vec3::Y).unwrap();
    let (mut w, owner, _) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(SLOW_RATE));
    let other = w
        .sync_root_pose(owner, SECOND, model, Vec3::new(-AWAY, AWAY, 1.0), -Vec3::X)
        .unwrap();
    assert_eq!(one, other);
    assert!(
        near(one.orientation.z, 0.0) && near(one.orientation.length(), 1.0),
        "{:?}",
        one.orientation
    );
}

/// `ApplyRootMotion` (0x006A3150): a running rate skips the early return (0x006A32DA), so the creature is moved
/// even in a frame whose root motion gave nothing: the place passed is then its own (+0x120), and the positive pose
/// is still had.
#[test]
fn a_running_rate_moves_the_creature_without_a_root_motion_update() {
    let (mut w, owner, _) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(SLOW_RATE));
    let own = Vec3::ZERO;
    let step = w
        .sync_root_pose(owner, SECOND, (own, Quat::IDENTITY), own, Vec3::Y)
        .unwrap();
    assert!(step.goal.x > own.x, "{:?}", step.goal);
}

/// `ApplyRootMotion` (0x006A3150): a negative rate steps the model (`StepToGoal` at -1.0, 0x006A342E) toward the
/// place the root motion's update left (`[ESP+0x10]`, 0x006A33C7), z and all, and the bearing of the orientation it
/// left (`ToAngle`, 0x006A33F7); the orientation set is `FromAngle` of the stepped yaw.
#[test]
fn a_reverse_steps_toward_the_pose_the_root_motion_left() {
    let (mut w, owner) = reversing_pair();
    let dt = STEP / REVERSE_RATE.abs();
    let model = (Vec3::ZERO, Quat::IDENTITY);
    let left = Vec3::new(AWAY, 0.0, 0.0);
    let step = w.sync_root_pose(owner, dt, model, left, -Vec3::X).unwrap();
    assert!(near(step.goal.x, walked(STEP, AWAY)), "{:?}", step.goal);
    assert!(near(step.goal.y, 0.0) && near(step.goal.z, 0.0), "{:?}", step.goal);
    let bearing = step.orientation.to_angle();
    let goal_bearing = (-Vec3::X).to_angle();
    assert!(
        bearing.abs() > TOLERANCE && bearing.abs() < goal_bearing.abs(),
        "{bearing}"
    );
    // The place's z counts: a place left above the model is stepped toward along z.
    let above = Vec3::new(0.0, 0.0, AWAY);
    let step = w.sync_root_pose(owner, dt, model, above, Vec3::Y).unwrap();
    assert!(near(step.goal.z, walked(STEP, AWAY)), "{:?}", step.goal);
}

/// `ApplyRootMotion` (0x006A3150): the reverse's second step (0x006A35AB) aims at the place the root motion left
/// with the ground's z (0x006A351D-0x006A3544), not the place's own z: a model at that place on the ground has
/// arrived, and the rate is set to 0 (`SetRate(0)`, 0x006A35EF).
#[test]
fn the_reverse_ends_where_the_root_motion_left_it_on_the_ground() {
    let (mut w, owner) = reversing_pair();
    let dt = STEP / REVERSE_RATE.abs();
    let (left, ground_z) = (Vec3::new(AWAY, 0.0, AWAY), 0.0);
    let on_ground = (Vec3::new(AWAY, 0.0, ground_z), Quat::IDENTITY);
    w.sync_reverse_step(owner, dt, on_ground, left, ground_z, Vec3::Y);
    assert!(!w.sync_rate_runs(owner));
}

/// `ApplyRootMotion` (0x006A3150): `SetRate(0)` is called only when the second step answers reached (0x006A35E3): a
/// model short of the place keeps its reverse running.
#[test]
fn a_reverse_short_of_its_goal_keeps_its_rate() {
    let (mut w, owner) = reversing_pair();
    let dt = STEP / REVERSE_RATE.abs();
    let model = (Vec3::ZERO, Quat::IDENTITY);
    w.sync_reverse_step(owner, dt, model, Vec3::new(AWAY, 0.0, 0.0), 0.0, Vec3::Y);
    assert!(w.sync_align(owner).unwrap().is_rate_negative());
}

/// `ApplyRootMotion` (0x006A3150): the second step and its `SetRate(0)` run only for a rate below -1e-6
/// (0x006A3509-0x006A3517): a positive rate whose model is at the place is not ended.
#[test]
fn a_positive_rate_is_not_ended_by_the_reverse_step() {
    let (mut w, owner, _) = pair(HOOK);
    on_attach_point_event(&mut w, owner, ATTACKER_ATTACH_EVENT, &text(SLOW_RATE));
    let model = (Vec3::ZERO, Quat::IDENTITY);
    w.sync_reverse_step(owner, SECOND, model, Vec3::ZERO, 0.0, Vec3::Y);
    assert!(w.sync_rate_runs(owner));
    assert!(w.sync_align(owner).unwrap().is_rate_positive());
}

/// `CCCreature::SetActive` (0x006B5D90) lets go of the pair after the base call: `SetRate(0)` (0x006B5E0B) stops
/// the creature's rate and `StopPartnerRate` (0x006B5E12) the partner's bound to it.
#[test]
fn a_creature_made_inactive_lets_go_of_its_pair() {
    let (mut w, a, b) = pair(HOOK);
    w.model_state_mut(a).unwrap().posed.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
    w.model_state_mut(b).unwrap().posed.root_node = Some((Vec3::ZERO, Quat::IDENTITY));
    w.sync_bind(b, a);
    on_attach_point_event(&mut w, a, ATTACKER_ATTACH_EVENT, &text(RATE));
    on_attach_point_event(&mut w, b, VICTIM_ATTACH_EVENT, &text(RATE));
    assert!(w.sync_rate_runs(a) && w.sync_rate_runs(b));
    w.set_active(a, false);
    assert!(!w.sync_rate_runs(a));
    assert!(!w.sync_rate_runs(b));
}

/// A pair whose two ends each run a rate, each bound to the other: `a` the attacker, `b` the victim, attached last,
/// so `a`'s link names `b`.
fn running_pair() -> (crate::world::World, u32, u32) {
    let (mut w, a, b) = pair(HOOK);
    w.model_state_mut(a).unwrap().posed.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
    w.model_state_mut(b).unwrap().posed.root_node = Some((Vec3::ZERO, Quat::IDENTITY));
    w.sync_bind(b, a);
    on_attach_point_event(&mut w, a, ATTACKER_ATTACH_EVENT, &text(RATE));
    on_attach_point_event(&mut w, b, VICTIM_ATTACH_EVENT, &text(RATE));
    assert!(w.sync_rate_runs(a) && w.sync_rate_runs(b));
    (w, a, b)
}

/// `CCCreature::Play` (0x006AA7E0): a play with its fourth argument set lets go of the pair, its own rate
/// (`SetRate(0)`, 0x006AA83B) and then its partner's (`StopPartnerRate`, 0x006AA842). `SetRate(0)` unlinks the
/// partner's link, not the player's own, so the partner is still reached.
#[test]
fn a_play_with_its_fourth_argument_lets_both_ends_of_the_pair_go() {
    let other_row = crate::game::performing::DEATHBLOW_DEFAULT_CAST;
    let (mut w, a, b) = running_pair();
    after_play(&mut w, a, other_row, true);
    assert!(!w.sync_rate_runs(a), "its own rate");
    assert!(!w.sync_rate_runs(b), "its partner's rate");
}

/// `CCCreature::Play` (0x006AA7E0): animation 1 lets go even with the fourth argument clear (`CMP EDI, 1` at
/// 0x006AA827); any other row with it clear keeps the pair running (`JNZ 0x006AA848`).
#[test]
fn a_play_of_animation_one_lets_go_and_another_row_keeps_the_pair() {
    let other_row = crate::game::performing::DEATHBLOW_DEFAULT_CAST;
    let (mut w, a, b) = running_pair();
    after_play(&mut w, a, other_row, false);
    assert!(w.sync_rate_runs(a) && w.sync_rate_runs(b), "another row keeps the pair");
    after_play(&mut w, a, crate::game::performing::PAUSE_ROW, false);
    assert!(!w.sync_rate_runs(a) && !w.sync_rate_runs(b), "animation 1 lets go");
}

/// `CCCreature::Play` (0x006AA7E0): the let-go comes before the `HasAnimation` test (0x006AA84B), so a creature
/// with no clip for the row (these creatures have none at all) still lets go of its pair.
#[test]
fn a_play_lets_go_of_the_pair_whether_or_not_the_creature_has_the_row() {
    let lacked_row = crate::game::performing::QUICK_DRAW_ANIMATION;
    let (mut w, a, b) = running_pair();
    after_play(&mut w, a, lacked_row, true);
    assert!(!w.sync_rate_runs(a) && !w.sync_rate_runs(b));
}

/// A sync-align with a record made and its rate (+0xC) set to `rate`.
fn with_rate(rate: f32) -> SyncAlign {
    let mut s = SyncAlign::new(1);
    s.record_mut().rate = rate;
    s
}

/// `IsRatePositive` (0x0069F810): with no record (the null test, JZ at 0x0069F815) the answer is false; the
/// record's rate (+0xC) is compared with 1e-6 (0x00B0F2A4, FCOMP at 0x0069F81D): only a rate strictly above it is
/// positive; 1e-6 itself, zero and a negative rate are not, nor NaN, which compares unordered (the JP at
/// 0x0069F825). `IsRateNegative` (0x0069F840) likewise against -1e-6 (JZ at 0x0069F845; 0x00B0F380, FCOMP at
/// 0x0069F84D, TEST AH,0x41 at 0x0069F852; NaN's C0, C2, C3 take the JNZ at 0x0069F855 to false).
#[test]
fn is_rate_positive_and_negative_only_strictly_past_the_epsilon() {
    let s = SyncAlign::new(1);
    assert!(s.record().is_none());
    assert!(!s.is_rate_positive() && !s.is_rate_negative());
    for rate in [1.0, REVERSE_RATE.abs(), EPS * 2.0] {
        assert!(with_rate(rate).is_rate_positive(), "{rate}");
        assert!(!with_rate(rate).is_rate_negative(), "{rate}");
        assert!(with_rate(-rate).is_rate_negative(), "{rate}");
        assert!(!with_rate(-rate).is_rate_positive(), "{rate}");
    }
    for rate in [EPS, -EPS, EPS / 2.0, -EPS / 2.0, 0.0, f32::NAN] {
        assert!(!with_rate(rate).is_rate_positive(), "{rate}");
        assert!(!with_rate(rate).is_rate_negative(), "{rate}");
    }
}

/// The constructor (0x007C1550) stores -1 at +0 and +4 (0x007C1556, 0x007C155C): bound to no creature, no partner;
/// its argument at +8 (0x007C1552, 0x007C1563): the owner; and null at +0xC (0x007C1566): no record. `GetRecord`
/// (0x007C1570) makes one on the first ask (+0xC null, 0x007C1576; stored at 0x007C15A1): +0, +4 and +8 zero
/// (0x007C158B, 0x007C1590, 0x007C1595: no creature, no a, no b), the rate 0.0 (FLDZ at 0x007C1589, FSTP at
/// 0x007C158D), the bytes +0x10 and +0x11 zero (0x007C1598, 0x007C159E: not reached, not the attacker) and the
/// dwarf offset 1.0 (FLD1 at 0x007C1593, FSTP at 0x007C159B); with a record there (JNZ at 0x007C1579 to 0x007C15AC)
/// that record is returned as it is.
#[test]
fn the_constructor_and_get_record_0x007c1570_give_the_exes_defaults() {
    let mut s = SyncAlign::new(7);
    assert_eq!((s.bound, s.partner, s.owner), (None, None, 7));
    assert!(s.record().is_none());
    let r = s.record_mut();
    assert_eq!((r.creature, r.a, r.b, r.rate), (None, None, None, 0.0));
    assert_eq!((r.reached, r.attacker, r.dwarf_offset), (false, false, 1.0));
    assert_eq!(*r, Record::default());
    r.creature = Some(2);
    r.a = Some(3);
    r.b = Some(4);
    r.rate = 2.5;
    r.reached = true;
    r.attacker = true;
    r.dwarf_offset = 0.5;
    let before = s.record().cloned();
    assert_eq!(Some(s.record_mut().clone()), before);
    let r = s.record_mut();
    assert_eq!((r.creature, r.a, r.b, r.rate), (Some(2), Some(3), Some(4), 2.5));
    assert_eq!((r.reached, r.attacker, r.dwarf_offset), (true, true, 0.5));
    assert_eq!(SyncAlign::new(0).owner, 0);
}

/// `CCCreature::CCCreature` (0x006B9ED0) makes the creature's sync-align with the creature's own id: the world's
/// first ask gives the constructor's state, owned by that creature.
#[test]
fn world_sync_align_is_made_with_the_constructors_state() {
    let mut w = crate::world::World::default();
    let c = add_creature(&mut w, "c", Vec3::ZERO);
    assert!(w.sync_align(c).is_none());
    assert_eq!(*w.sync_align_mut(c).unwrap(), SyncAlign::new(c));
    assert_eq!(w.sync_align(c).map(|s| s.owner), Some(c));
}

/// `SetDwarfOffset` (0x007C15C0) gets the record through `GetRecord` (CALL 0x007C1570 at 0x007C15C1), made with the
/// defaults where there is none, and makes one store: the argument (FLD [ESP+8] at 0x007C15F3) at the record's
/// +0x14 (0x007C15F7), the override global being 1.0; a later call replaces it, a value below 1.0 or of zero is
/// stored as it is, and every other field is kept.
#[test]
fn set_dwarf_offset_0x007c15c0_stores_the_offset_alone() {
    let mut s = SyncAlign::new(1);
    s.set_dwarf_offset(1.5);
    let made = Record {
        dwarf_offset: 1.5,
        ..Record::default()
    };
    assert_eq!(s.record(), Some(&made));
    {
        let r = s.record_mut();
        r.creature = Some(2);
        r.a = Some(3);
        r.b = Some(4);
        r.rate = 2.5;
        r.reached = true;
        r.attacker = true;
    }
    let kept = s.record().cloned().unwrap();
    for offset in [0.25, 0.0, 0.75] {
        s.set_dwarf_offset(offset);
        assert_eq!(
            s.record(),
            Some(&Record {
                dwarf_offset: offset,
                ..kept.clone()
            })
        );
    }
}

/// `SetRate` (0x007C1690): a rate within 1e-6 of zero (JNZ at 0x007C16AE) on a sync-align with no record
/// (0x007C1749) returns at once: no record is made, nothing is asked of the host. 1e-6 itself is zero.
#[test]
fn set_rate_zero_without_a_record_does_nothing() {
    for rate in [0.0, EPS, -EPS, EPS / 2.0] {
        let mut s = SyncAlign::new(1);
        assert_eq!(s.set_rate(rate), RateEffects::default(), "{rate}");
        assert!(s.record().is_none(), "{rate}");
    }
    let mut w = crate::world::World::default();
    set_rate(&mut w, 1, 0.0);
    assert!(w.sync_align(1).is_none());
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty());
}

/// `SetRate` (0x007C1690): a zero rate on a record whose rate is already 0 (JP at 0x007C1763) leaves the record as
/// it is (its creature too) and asks nothing.
#[test]
fn set_rate_zero_on_a_stopped_record_changes_nothing() {
    let mut s = bound(1, 2);
    s.record_mut().reached = true;
    let before = s.clone();
    assert_eq!(s.set_rate(0.0), RateEffects::default());
    assert_eq!(s, before);
    assert_eq!(s.record().unwrap().creature, Some(2));
}

/// `SetRate` (0x007C1690): a zero rate on a running record clears its creature (0x007C177A), a, b, reached and rate
/// (0x007C177F-0x007C1791), and the creature it named has its link (+0x748, its sync-align's partner) set to -1
/// (0x007C176D). The dwarf offset and attacker byte are not touched.
#[test]
fn set_rate_zero_on_a_running_record_lets_go_of_its_creature() {
    let mut w = crate::world::World::default();
    w.sync_align_mut(2).unwrap().partner = Some(1);
    *w.sync_align_mut(1).unwrap() = bound(1, 2);
    {
        let r = w.sync_align_mut(1).unwrap().record_mut();
        r.rate = AT_ONCE + 1.0;
        r.reached = true;
        r.dwarf_offset = 0.5;
    }
    set_rate(&mut w, 1, 0.0);
    let r = w.sync_align(1).and_then(|s| s.record()).unwrap();
    assert_eq!((r.creature, r.a, r.b), (None, None, None));
    assert!(!r.reached);
    assert_eq!(r.rate, 0.0);
    assert!(r.attacker);
    assert_eq!(r.dwarf_offset, 0.5);
    assert_eq!(w.sync_align(2).unwrap().partner, None);
    // A negative running rate is running too (|rate| > 0).
    let mut s = bound(1, 2);
    s.record_mut().rate = REVERSE_RATE;
    assert_eq!(s.set_rate(0.0).unlink, Some(2));
    assert_eq!(s.record().unwrap().rate, 0.0);
    // A running record bound to no creature: nothing to unlink, the rest still cleared (0x007C1767).
    let mut s = SyncAlign::new(1);
    s.record_mut().rate = 1.0;
    s.record_mut().a = Some(1);
    let fx = s.set_rate(0.0);
    assert_eq!(fx.unlink, None);
    assert!(fx.clear_root_motion_flags);
    assert_eq!(s.record().unwrap().a, None);
}

/// `SetRate` (0x007C1690): a zero rate on a running record clears the owner's root-motion bytes (+0x68..+0x6A of
/// its animation base, 0x007C17A8-0x007C17AE) inside the call, and does not rebase.
#[test]
fn set_rate_zero_on_a_running_record_clears_the_root_motion_flags() {
    let mut w = crate::world::World::default();
    let c = add_creature(&mut w, "c", Vec3::ZERO);
    *w.sync_align_mut(c).unwrap() = bound(c, c + 1);
    w.sync_align_mut(c).unwrap().record_mut().rate = 1.0;
    flagged(&mut w, c);
    set_rate(&mut w, c, 0.0);
    assert!(flags_cleared(&w, c) && !rebased(&w, c));
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty());
}

/// `SetRate` (0x007C1690): a non-zero rate gets the record (`GetRecord`, 0x007C16B5), made if none; a record
/// missing its creature, a or b (0x007C16BE-0x007C16CA) takes the rate 0 (0x007C1736), reached and the rest as they
/// were.
#[test]
fn set_rate_on_a_record_missing_creature_a_or_b_stores_zero() {
    let mut s = SyncAlign::new(1);
    assert_eq!(s.set_rate(3.0), RateEffects::default());
    assert_eq!(s.record(), Some(&Record::default()));
    for clear in 0..3 {
        let mut s = bound(1, 2);
        s.record_mut().reached = true;
        s.record_mut().rate = 1.0;
        match clear {
            0 => s.record_mut().creature = None,
            1 => s.record_mut().a = None,
            _ => s.record_mut().b = None,
        }
        for rate in [3.0, -3.0, AT_ONCE + 1.0] {
            assert_eq!(s.set_rate(rate), RateEffects::default(), "{clear} {rate}");
            assert_eq!(s.record().unwrap().rate, 0.0);
            assert!(s.record().unwrap().reached, "{clear} {rate}");
        }
    }
}

/// `SetRate` (0x007C1690): a rate strictly above 99 (0x00B169E8, JNZ at 0x007C16DF) sets reached (0x007C16E1) and
/// is stored; 99 itself does not set it.
#[test]
fn set_rate_above_ninety_nine_is_reached_at_once() {
    let mut s = bound(1, 2);
    assert_eq!(s.set_rate(AT_ONCE + 1.0), RateEffects::default());
    let r = s.record().unwrap();
    assert!(r.reached);
    assert_eq!(r.rate, AT_ONCE + 1.0);
    let mut s = bound(1, 2);
    s.set_rate(AT_ONCE);
    assert!(!s.record().unwrap().reached);
    assert_eq!(s.record().unwrap().rate, AT_ONCE);
}

/// `SetRate` (0x007C1690): a positive rate up to 99 is stored as it is (0x007C16E5), reached left as it was,
/// nothing asked.
#[test]
fn set_rate_positive_up_to_ninety_nine_is_stored_with_reached_kept() {
    for reached in [false, true] {
        for rate in [EPS * 2.0, 3.0, AT_ONCE] {
            let mut s = bound(1, 2);
            s.record_mut().reached = reached;
            assert_eq!(s.set_rate(rate), RateEffects::default());
            assert_eq!(s.record().unwrap().rate, rate);
            assert_eq!(s.record().unwrap().reached, reached);
        }
    }
}

/// `SetRate` (0x007C1690): a negative rate clears reached (0x007C16FA), rebases the owner's root motion
/// (`RootMotion::Rebase` 0x00A661E0 at 0x007C1722) and is stored (0x007C172C).
#[test]
fn set_rate_negative_clears_reached_and_rebases() {
    let mut w = crate::world::World::default();
    let c = add_creature(&mut w, "c", Vec3::new(1.0, 2.0, 0.0));
    *w.sync_align_mut(c).unwrap() = bound(c, c + 1);
    w.sync_align_mut(c).unwrap().record_mut().reached = true;
    flagged(&mut w, c);
    set_rate(&mut w, c, REVERSE_RATE);
    let r = w.sync_align(c).and_then(|s| s.record()).unwrap();
    assert!(!r.reached);
    assert_eq!(r.rate, REVERSE_RATE);
    assert_eq!(r.creature, Some(c + 1));
    assert!(rebased(&w, c) && !flags_cleared(&w, c));
    let mut s = bound(1, 2);
    let fx = s.set_rate(-EPS * 2.0);
    assert!(fx.rebase_root_motion && !fx.clear_root_motion_flags && fx.unlink.is_none());
    assert_eq!(s.record().unwrap().rate, -EPS * 2.0);
}

/// `UpdateRecord` (0x007C17C0): with no record (+0xC null, JZ at 0x007C17EB) nothing is asked and no record is
/// made.
#[test]
fn update_record_without_a_record_makes_none() {
    let mut s = SyncAlign::new(1);
    s.bound = Some(2);
    s.update_record(|_| panic!("slot asked"), |_| panic!("root asked"));
    assert!(s.record().is_none());
    let (mut w, owner, _) = pair(Vec3::ZERO);
    update_record(&mut w, owner);
    assert!(w.sync_align(owner).unwrap().record().is_none());
}

/// `UpdateRecord` (0x007C17C0): a record bound to no creature (+0 null, JZ at 0x007C17F0) keeps the a and b it
/// held; nothing is asked.
#[test]
fn update_record_on_an_unbound_record_keeps_a_and_b() {
    let mut s = SyncAlign::new(1);
    s.record_mut().a = Some(5);
    s.record_mut().b = Some(6);
    s.update_record(|_| panic!("slot asked"), |_| panic!("root asked"));
    let r = s.record().unwrap();
    assert_eq!((r.a, r.b), (Some(5), Some(6)));
}

/// `UpdateRecord` (0x007C17C0): a bound record's a (+4, 0x007C1811) is the bound creature's answer to slot 0x7C
/// asked with [`HOOK_ID`] (0x007C180A), asked of the bound creature (not the owner or the `bound` id), none
/// overwriting an earlier a.
#[test]
fn update_record_a_is_the_bound_creatures_hook() {
    let mut s = SyncAlign::new(1);
    s.bound = Some(9);
    s.record_mut().creature = Some(2);
    s.update_record(|c| (c == 2).then_some(7), |_| None);
    assert_eq!(s.record().unwrap().a, Some(7));
    s.update_record(|_| None, |_| None);
    assert_eq!(s.record().unwrap().a, None);
    // The world's host: the hook node 3 of the bound creature's model, none once it has none.
    let (mut w, owner, partner) = pair(Vec3::ZERO);
    attach_record(&mut w, owner, true);
    assert_eq!(w.sync_align(owner).unwrap().record().unwrap().a, Some(HOOK_ID as u32));
    w.model_state_mut(partner).unwrap().posed.crust_nodes.clear();
    update_record(&mut w, owner);
    assert_eq!(w.sync_align(owner).unwrap().record().unwrap().a, None);
}

/// `UpdateRecord` (0x007C17C0): a bound record's b (+8, 0x007C1856) is the owner's [`ROOT_NODE`]
/// (`FindRootNodeByName` 0x005426E0), asked of the owner; none where the model has none (0x005426EC), overwriting
/// an earlier b.
#[test]
fn update_record_b_is_the_owners_root_node() {
    let mut s = SyncAlign::new(1);
    s.record_mut().creature = Some(2);
    s.update_record(|_| None, |o| (o == 1).then_some(4));
    assert_eq!(s.record().unwrap().b, Some(4));
    s.update_record(|_| None, |_| None);
    assert_eq!(s.record().unwrap().b, None);
    let (mut w, owner, _) = pair(Vec3::ZERO);
    attach_record(&mut w, owner, true);
    assert!(w.sync_align(owner).unwrap().record().unwrap().b.is_some());
    w.model_state_mut(owner).unwrap().posed.root_node = None;
    update_record(&mut w, owner);
    assert_eq!(w.sync_align(owner).unwrap().record().unwrap().b, None);
}

/// `UpdateRecord` (0x007C17C0) stores only +4 and +8: the creature, rate, reached, attacker and dwarf offset are
/// kept.
#[test]
fn update_record_changes_only_a_and_b() {
    let mut s = SyncAlign::new(1);
    {
        let r = s.record_mut();
        r.creature = Some(2);
        r.rate = 2.5;
        r.reached = true;
        r.attacker = true;
        r.dwarf_offset = 0.5;
    }
    s.update_record(|_| Some(3), |_| Some(4));
    let r = s.record().unwrap();
    assert_eq!(r.creature, Some(2));
    assert_eq!(r.rate, 2.5);
    assert!(r.reached && r.attacker);
    assert_eq!(r.dwarf_offset, 0.5);
    assert_eq!((r.a, r.b), (Some(3), Some(4)));
}

/// A paired animation (`SyncAlign`): `Commands::DeathblowStart` 0x00745E10 binds the attacker to its victim and
/// places its cast (`ComputeClipPlacement` 0x007A5A30), the clips' attach-point events
/// (`CCCreature::OnAttachPointEvent` 0x0069E5B0) set the sync-align's rate (`SyncAlign::SetRate` 0x007C1690),
/// `ApplyRootMotion` (0x006A3150) walks the root by it (`AdjustRootMotion` 0x007C1B70, `StepToGoal` 0x007C1880),
/// and the deathblow's end (`Commands::DeathblowEnd` 0x00747360) reverses it.
mod paired_animation {
    use crate::animation::sync_align::{ATTACKER_ATTACH_EVENT, HOOK_ID, VICTIM_ATTACH_EVENT};
    use crate::game::combat::attack::reach::ranged_spaces;
    use crate::game::commands::CommandData;
    use crate::game::commands::DEATHBLOW;
    use crate::math::Quat;
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::world::World;

    /// Fixture: how close two floats of a test must be to be the same.
    const TOLERANCE: f32 = 1e-5;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() <= TOLERANCE
    }

    /// No tables: every appearance has the default personal space, no sync row, no dwarf offset.
    const NO_TABLES: crate::test_support::Tables = crate::test_support::Tables {
        ..crate::test_support::Tables::NONE
    };

    /// Fixture: where the victim stands, along +x.
    const VICTIM_AT: Vec3 = Vec3::new(4.0, 0.0, 0.0);
    /// Fixture: the victim's group.
    const VICTIM_GROUP: i32 = 2;
    /// Fixture: one second.
    const SECOND: f32 = 1.0;
    /// Fixture: the rate the clips' events give, as their text.
    const RATE: f32 = 2.0;

    /// An attacker at the origin and a victim along +x, each with the node the other's record asks for.
    fn deathblow_pair() -> (World, u32, u32) {
        let (mut w, area) = world();
        let attacker = creature(&mut w, area, 1, Vec3::ZERO);
        let victim = creature(&mut w, area, VICTIM_GROUP, VICTIM_AT);
        w.model_state_mut(victim).unwrap().posed.crust_nodes = vec![(HOOK_ID, VICTIM_AT)];
        w.model_state_mut(attacker).unwrap().posed.root_node = Some((Vec3::ZERO, Quat::IDENTITY));
        (w, attacker, victim)
    }

    /// A paired deathblow's placement: the start binds the attacker to its victim, sets its manual placement and
    /// places its cast the stand-off (both personal spaces and 1.2 m) from the victim, facing it, over 0.15 of the
    /// clip; its clips' events walk the root onto the victim's hook; its end gives the placement back (snapped to
    /// the ground) and turns the rate to a reverse.
    #[test]
    fn a_paired_deathblow_places_its_attacker_walks_its_root_and_ends_in_a_reverse() {
        let (mut w, attacker, victim) = deathblow_pair();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = &NO_TABLES;
        let stand_off =
            ranged_spaces(f.game.world, f.game.tables, attacker, victim) + crate::game::sync::DEATHBLOW_STAND_OFF;
        let placed = crate::game::combat::deathblow::deathblow_bind(
            f.game.world,
            f.game.tables,
            attacker,
            victim,
            0,
            Some(1),
            Some(1),
        )
        .unwrap();
        let at = placed.position.unwrap();
        assert!(
            near(at.x, VICTIM_AT.x - stand_off) && near(at.y, 0.0),
            "{at:?} for a stand-off of {stand_off}"
        );
        assert!(near(placed.facing.unwrap(), Vec3::X.to_angle()), "faces the victim");
        assert_eq!(placed.percentage, crate::game::sync::DEATHBLOW_SLIDE_SHARE);
        // Bound to the victim, its controller off (+0x420).
        assert_eq!(w.sync_align(attacker).unwrap().bound, Some(victim));
        assert_eq!(i32::from(w.place(attacker).unwrap().placement.manual), 1);

        // The attacker's clip says where the pair's root goes, at 2 m a second; the root is walked toward the
        // victim's hook.
        crate::animation::sync_align::on_attach_point_event(&mut w, attacker, ATTACKER_ATTACH_EVENT, &RATE.to_string());
        crate::animation::sync_align::on_attach_point_event(&mut w, victim, VICTIM_ATTACH_EVENT, &RATE.to_string());
        assert!(
            w.sync_rate_runs(attacker),
            "the victim is bound only once its death is shown"
        );
        let model = (Vec3::ZERO, Quat::IDENTITY);
        let step = w.sync_root_pose(attacker, SECOND, model, Vec3::ZERO, Vec3::Y).unwrap();
        // `StepToGoal` (0x007C1880) moves by the step times the direction over the length of (x, y, z, 1) (CALL
        // 0x007C1984).
        let hook = VICTIM_AT.x;
        assert!(
            near(step.goal.x, RATE * SECOND * hook / (hook * hook + 1.0).sqrt()),
            "{:?}",
            step.goal
        );

        // The command's end, however it ends: the placement given back and the rate turned to a reverse.
        w.orders_mut(attacker).unwrap().current = Some(CommandData {
            kind: DEATHBLOW,
            ..CommandData::default()
        });
        super::flagged(&mut w, attacker);
        assert!(w.clear_current_command(&crate::test_support::GROUNDED, attacker, true, true));
        assert!(!w.place(attacker).unwrap().placement.manual);
        assert!(crate::test_support::snapped(&w, attacker), "snapped inside the end");
        assert!(w.sync_align(attacker).unwrap().is_rate_negative());
        assert!(super::rebased(&w, attacker));
    }

    /// A creature that begins any other command lets go of the pair, its partner too (`OnCommandStarted`
    /// 0x006A00B0, `StopPartnerRate` 0x007C1EA0).
    #[test]
    fn a_creature_that_begins_another_command_ends_its_pairs_rate() {
        let (mut w, attacker, victim) = deathblow_pair();
        w.sync_bind(attacker, victim);
        crate::animation::sync_align::on_attach_point_event(&mut w, attacker, ATTACKER_ATTACH_EVENT, &RATE.to_string());
        assert!(w.sync_rate_runs(attacker));
        crate::animation::sync_align::on_command_started(&mut w, attacker, crate::game::commands::PLAY_ANIMATION);
        assert!(!w.sync_rate_runs(attacker));
    }

    /// A deathblow's attacker is placed plainly by the root motion (`ApplyRootMotion` 0x006A3150 tests only +0x420,
    /// 0x006A3492), alive as it is.
    #[test]
    fn a_living_attacker_with_its_manual_placement_set_is_placed_plainly() {
        let (mut w, attacker, victim) = deathblow_pair();
        assert!(!crate::ai::movement::plain_placed(&w, &NO_TABLES, attacker));
        crate::game::combat::deathblow::deathblow_bind(
            &mut w,
            &crate::game::NoTables,
            attacker,
            victim,
            0,
            Some(1),
            Some(1),
        );
        assert!(crate::ai::movement::plain_placed(&w, &NO_TABLES, attacker));
    }
}

/// `CCCreature::OnAttachPointEvent` 0x0069E5B0: the event's string is read by `ForScript_StringToFloat` 0x004C09D0
/// (the CRT's `wcstod`): a number then junk is the number, a bad string is 0 and attaches nothing.
/// `SyncAlign::SetDwarfOffsetFromTable` 0x007C1600: the column's value is taken only when the getter finds it, for
/// kind 3, above 1e-6.
#[test]
fn on_attach_point_event_0x0069e5b0_reads_its_rate_as_wcstod_does() {
    use crate::animation::sync_align::{ATTACKER_ATTACH_EVENT, SyncAlign, on_attach_point_event};
    use crate::test_support::{creature, world};
    /// Fixture: table value.
    const TABLE_VALUE: f32 = 1.4;
    /// Fixture: the owner's group.
    const OWNER_GROUP: i32 = 1;
    /// Fixture: the partner's group.
    const PARTNER_GROUP: i32 = 2;
    /// Fixture: where the partner stands, along +x.
    const PARTNER_AT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
    let (mut w, area) = world();
    let partner = creature(&mut w, area, PARTNER_GROUP, PARTNER_AT);
    let good = creature(&mut w, area, OWNER_GROUP, Vec3::ZERO);
    let bad = creature(&mut w, area, OWNER_GROUP, Vec3::ZERO);
    w.sync_bind(good, partner);
    w.sync_bind(bad, partner);
    on_attach_point_event(&mut w, good, ATTACKER_ATTACH_EVENT, "2.5e0 metres");
    assert!(
        w.sync_align(good).and_then(|s| s.record()).is_some_and(|r| r.attacker),
        "2.5 is above 0: the record is attached"
    );
    on_attach_point_event(&mut w, bad, ATTACKER_ATTACH_EVENT, "fast");
    assert!(
        w.sync_align(bad).and_then(|s| s.record()).is_none(),
        "no digits is 0: nothing attached"
    );
    let mut d = SyncAlign::new(good);
    d.set_dwarf_offset_from_table(true, None::<f32>);
    d.set_dwarf_offset_from_table(true, Some(TABLE_VALUE));
    assert_eq!(d.record().map(|r| r.dwarf_offset), Some(TABLE_VALUE));
}

/// SyncAlign::~SyncAlign 0x007C1EE0 stops the surviving record even outside an area.
#[test]
fn destroying_the_partner_stops_the_survivors_rate() {
    let (mut w, owner, partner) = rates_pair();
    set_rates(&mut w, owner, 0.0, partner, 4.0);
    w.destroy(owner).unwrap();
    assert_eq!(w.sync_align(partner).unwrap().record().unwrap().rate, 0.0);
}
