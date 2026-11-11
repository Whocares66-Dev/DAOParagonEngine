//! The sync-align record of a creature in a synchronised animation (a paired kill, a held-and-thrown pair): the exe's
//! `SyncAlign` (creature +0x744, ctor 0x007C1550; its record at creature +0x750, 0x18 bytes). The record names the partner
//! the creature is bound to and the rate at which the creature's root is walked to its goal against the partner. This is the
//! record's state machine and the step toward the goal, with no engine in it: the host (the creature, its animation set, the
//! partner's record) is passed in or told what to do through [`RateEffects`].
//!
//! Read: 0x007C1550, 0x007C1570, 0x007C15C0, 0x007C1600, 0x007C1690, 0x007C1880, 0x007C1A30, 0x007C1AA0, 0x007C1B20,
//! 0x007C1EA0, 0x0069F810, 0x0069F840 (ghidra-dao, 2026-11-05), with `UpdateRecord` 0x007C17C0 and `RefreshWithPartner` 0x007C1A60
//! (DAOLib's reconciled reading) left to the host, which owns the creatures they look up. `AdjustRootMotion` 0x007C1B70 is
//! [`SyncAlign::adjust_root_motion`], ported from its disassembly (the decompilation aliases its arguments).
//! `UpdateRecord` 0x007C17C0 is [`SyncAlign::update_record`]: its two lookups (the bound creature's animation object's slot 0x7C and
//! the owner's "root" node) are the animation set's and the model's, so they are passed
//! in as closures, and the host hands in the two nodes' posed places.
//! INFERRED: that the float `SetDwarfOffsetFromTable` reads is the value it hands `SetDwarfOffset` (the decompiler lost it
//! in a return-address alias).

use super::quat::{Quat, Vec3, normalize_or_zero};

/// `1e-6`: the exe's "not zero" for a rate (the constant at 0x00B21F4C).
const EPS: f32 = 1e-6;
/// A rate above this is a flag, not a speed: the record is at its goal at once (`SetRate` 0x007C1690).
const AT_ONCE: f32 = 99.0;
/// The attach-point event kind that marks the attacker's end of a pair (`CCCreature::OnAttachPointEvent` 0x0069E5B0).
pub const ATTACKER_ATTACH_EVENT: i32 = 0x25;
/// The distance within which a pose is at its goal (`StepToGoal` 0x007C1880).
pub const GOAL_RADIUS: f32 = 0.1;

/// The record (`SyncAlign::GetRecord` 0x007C1570 makes it on first use: all zero, the dwarf offset 1.0).
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// +0: the creature it is bound to, whose own record points back (`AttachRecord`).
    pub creature: Option<u32>,
    /// +4: what the animation host answered for the creature (`UpdateRecord`).
    pub a: Option<u32>,
    /// +8: the node found by name (`UpdateRecord`).
    pub b: Option<u32>,
    /// +0xC: the rate the root is walked at; 0 is stopped.
    pub rate: f32,
    /// +0x10: the pose has reached its goal.
    pub reached: bool,
    /// +0x11: this creature is the attacker (the one `SetDwarfOffsetFromTable` is for).
    pub attacker: bool,
    /// +0x14: the dwarf offset, 1.0 until set.
    pub dwarf_offset: f32,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            creature: None,
            a: None,
            b: None,
            rate: 0.0,
            reached: false,
            attacker: false,
            dwarf_offset: 1.0,
        }
    }
}

/// What the host does after a `SetRate`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RateEffects {
    /// The partner whose link (creature +0x748) is set to -1, the record having let go of it.
    pub unlink: Option<u32>,
    /// The owner's look-at model's three flags (+0xE8, +0xE9, +0xEA) cleared.
    pub clear_look_flags: bool,
    /// The owner's root motion is rebased (`RootMotion::Rebase`, 0x120 and 0x130 of the creature): a reverse starts from where
    /// the creature is.
    pub rebase_root_motion: bool,
}

/// A creature's sync-align (+0x744): the ids it and its partner are known by and its record, made when first needed.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncAlign {
    /// +0: the creature this is attached to (-1: none).
    pub bound: Option<u32>,
    /// +4: the partner's creature id.
    pub partner: Option<u32>,
    /// +8: the owning creature.
    pub owner: u32,
    record: Option<Record>,
}

impl SyncAlign {
    /// The constructor (0x007C1550): no creature, no partner, no record.
    pub fn new(owner: u32) -> Self {
        Self {
            bound: None,
            partner: None,
            owner,
            record: None,
        }
    }

    /// `GetRecord` (0x007C1570): the record, made on the first ask.
    pub fn record_mut(&mut self) -> &mut Record {
        self.record.get_or_insert_with(Record::default)
    }

    pub fn record(&self) -> Option<&Record> {
        self.record.as_ref()
    }

    /// `IsRatePositive` (0x0069F810).
    pub fn is_rate_positive(&self) -> bool {
        self.record.as_ref().is_some_and(|r| r.rate > EPS)
    }

    /// `IsRateNegative` (0x0069F840).
    pub fn is_rate_negative(&self) -> bool {
        self.record.as_ref().is_some_and(|r| r.rate < -EPS)
    }

    /// `SetDwarfOffset` (0x007C15C0): the offset stored. The exe's tuning override (a global, 0x00C109D0, 1.0 in the data and
    /// never written by code) is not kept.
    pub fn set_dwarf_offset(&mut self, offset: f32) {
        self.record_mut().dwarf_offset = offset;
    }

    /// `SetDwarfOffsetFromTable` (0x007C1600): for a creature whose appearance row's kind (+0x58) is 3, the table row's value
    /// (the column 0xE639A8C5, 1.0 where the row has none) when it is above 1e-6. `value` is what the column gave.
    pub fn set_dwarf_offset_from_table(&mut self, kind_is_three: bool, value: f32) {
        if kind_is_three && value > EPS {
            self.set_dwarf_offset(value);
        }
    }

    /// `SetRate` (0x007C1690): the rate the root is walked at. Zero (within 1e-6) lets go: the partner unlinked, the record
    /// emptied, the root left where it is; a rate over 99 puts the pose at its goal at once; a negative one reverses from here
    /// (the host rebases root motion). A record that does not hold all of creature, `a` and `b` takes no rate.
    pub fn set_rate(&mut self, rate: f32) -> RateEffects {
        let mut effects = RateEffects::default();
        if rate.abs() <= EPS {
            let Some(r) = self.record.as_mut().filter(|r| r.rate.abs() > 0.0) else {
                return effects;
            };
            effects.unlink = r.creature.take();
            r.a = None;
            r.b = None;
            r.reached = false;
            r.rate = 0.0;
            effects.clear_look_flags = true;
            return effects;
        }
        let r = self.record_mut();
        if r.creature.is_none() || r.a.is_none() || r.b.is_none() {
            r.rate = 0.0;
            return effects;
        }
        if rate > AT_ONCE {
            r.reached = true;
        } else if rate < 0.0 {
            r.reached = false;
            effects.rebase_root_motion = true;
        }
        r.rate = rate;
        effects
    }

    /// `ReverseIfPositive` (0x007C1A30): a positive rate is turned to a reverse (-10).
    pub fn reverse_if_positive(&mut self) -> RateEffects {
        if self.is_rate_positive() {
            self.set_rate(-10.0)
        } else {
            RateEffects::default()
        }
    }

    /// `AreBothRatesStopped` (0x007C1AA0): this rate and the partner's are both at rest; the partner's counts only while its
    /// record points back at this creature.
    pub fn are_both_rates_stopped(&self, partner: Option<&SyncAlign>) -> bool {
        let partner_running = partner
            .and_then(|p| p.record())
            .is_some_and(|r| r.creature == Some(self.owner) && r.rate > EPS);
        !self.is_rate_positive() && !partner_running
    }

    /// `StopPartnerRate` (0x007C1EA0): whether the partner is still bound to this creature, in which case the host calls
    /// `set_rate(0.0)` on the partner's sync-align.
    pub fn partner_still_bound(&self, partner: Option<&SyncAlign>) -> bool {
        partner
            .and_then(|p| p.record())
            .is_some_and(|r| r.creature == Some(self.owner))
    }

    /// `AttachRecord` (0x007C1B20): the record bound to the creature named at `bound`, cleared, marked attacker or not. The
    /// host stores its link at creature +0x748 and refreshes the record (`UpdateRecord`).
    pub fn attach_record(&mut self, attacker: bool) {
        let bound = self.bound;
        let r = self.record_mut();
        r.creature = bound;
        r.a = None;
        r.reached = false;
        r.attacker = attacker;
    }

    /// `UpdateRecord` (0x007C17C0, called by `AttachRecord` and `RefreshWithPartner`): a record that has a
    /// bound creature (0x007C17EB, 0x007C17F0) takes what the animation host answers: `slot_of_bound` is the bound creature's
    /// animation object's slot 0x7C asked with 3 (0x007C180A), kept in `a` (+4: the store at 0x007C1811), and `root_of_owner` the "root" node of the owning creature's
    /// model (`Object::FindRootNodeByName`, a creature with no model giving none), kept in `b` (+8: the store at 0x007C1856). A record with none, or bound to
    /// none, is left as it is. The host calls it after [`Self::attach_record`] and when the partner's record is refreshed.
    pub fn update_record(
        &mut self,
        slot_of_bound: impl FnOnce(u32) -> Option<u32>,
        root_of_owner: impl FnOnce(u32) -> Option<u32>,
    ) {
        let owner = self.owner;
        let Some(r) = self.record.as_mut() else { return };
        let Some(bound) = r.creature else { return };
        r.a = slot_of_bound(bound);
        r.b = root_of_owner(owner);
    }

    /// `CCCreature::OnAttachPointEvent` (0x0069E5B0), the creature's handler of a synchronised clip's attach-point event (kind 0x25
    /// the attacker's, the other the victim's; its string the rate the root is walked at): nothing for a creature bound to no
    /// partner (+0x744 is -1) or with the handler's switch (a static, 1 in the shipped exe, 0x00C021D4) off. Else the rate is
    /// the string read as a float (`ForScript_StringToFloat`; INFERRED: `atof`'s, so a bad string is 0), the record attached
    /// for a rate above 0, and the rate set (`SetRate`).
    pub fn on_attach_point_event(&mut self, event_kind: i32, rate_text: &str) -> RateEffects {
        if self.bound.is_none() {
            return RateEffects::default();
        }
        let rate = rate_text.trim().parse::<f32>().unwrap_or(0.0);
        if rate > 0.0 {
            self.attach_record(event_kind == ATTACKER_ATTACH_EVENT);
        }
        self.set_rate(rate)
    }

    /// `CCCreature::OnCommandStarted` (0x006A00B0): any command but ExecuteEffect (32) beginning lets go of the partner (a rate of
    /// 0, `SetRate`).
    pub fn on_command_started(&mut self, command: i32) -> RateEffects {
        if command == crate::commands::EXECUTE_EFFECT {
            RateEffects::default()
        } else {
            self.set_rate(0.0)
        }
    }

    /// `StepToGoal` (0x007C1880): a pose moved toward its goal at the record's rate times `rate_scale` times `dt`, no further
    /// than the goal, its rotation slerped by the same share of the distance. Within [`GOAL_RADIUS`] of the goal nothing moves
    /// and the rotation is the goal's. Returns (position, rotation, reached).
    pub fn step_to_goal(
        &self,
        dt: f32,
        (pos, rot): (Vec3, Quat),
        (goal_pos, goal_rot): (Vec3, Quat),
        rate_scale: f32,
    ) -> (Vec3, Quat, bool) {
        let rate = self.record.as_ref().map_or(0.0, |r| r.rate);
        let d = [goal_pos[0] - pos[0], goal_pos[1] - pos[1], goal_pos[2] - pos[2]];
        let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let (mut step, mut out_rot, mut reached) = (0.0, goal_rot, true);
        if distance > GOAL_RADIUS {
            step = (rate * rate_scale * dt).min(distance);
            out_rot = rot.slerp(goal_rot, (step / distance).min(1.0));
            reached = false;
        }
        let n = normalize_or_zero(d);
        (
            [pos[0] + n[0] * step, pos[1] + n[1] * step, pos[2] + n[2] * step],
            out_rot,
            reached,
        )
    }
}

/// A node's place as the animation host poses it: the exe's slot +8 (position) and +0xC (rotation) of a node, each asked with the
/// identity (0, 0, 0, 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodePlace {
    pub position: Vec3,
    pub rotation: Quat,
}

fn yaw_of(q: Quat) -> f32 {
    q.to_euler_zxy().0
}

impl SyncAlign {
    /// The goal `AdjustRootMotion` (0x007C1B70) walks the root to, from the root's own place `root` (the arguments b and c), the two
    /// nodes of the record (`own`, the creature's, found at the animation host's slot 0x7C with 3; `partner`, the record's +8),
    /// and `facing`, the creature's facing vector (+0x130):
    /// - the position is the creature's node less the partner's node's offset from the root, the offset times the record's dwarf
    ///   offset (`own - dwarf * (partner - root)`, 0x007C1D5F to 0x007C1DDF);
    /// - the rotation is a yaw only: for the attacker the yaw of the creature's node less that of the partner's plus the root's
    ///   (0x007C1C86 to 0x007C1CBB); for the other the facing vector negated, as an angle (`Vector::ToAngle` 0x004EE570: the same
    ///   angle `atan2(-x, y)` that the facing is kept as).
    pub fn goal_pose(&self, root: (Vec3, Quat), own: NodePlace, partner: NodePlace, facing: Vec3) -> (Vec3, Quat) {
        let r = self.record.clone().unwrap_or_default();
        let yaw = if r.attacker {
            yaw_of(own.rotation) - (yaw_of(partner.rotation) - yaw_of(root.1))
        } else {
            (facing[0]).atan2(-facing[1])
        };
        let away = [
            partner.position[0] - root.0[0],
            partner.position[1] - root.0[1],
            partner.position[2] - root.0[2],
        ];
        let at = [
            own.position[0] - r.dwarf_offset * away[0],
            own.position[1] - r.dwarf_offset * away[1],
            own.position[2] - r.dwarf_offset * away[2],
        ];
        (at, Quat::from_yaw_pitch(yaw, 0.0))
    }

    /// `AdjustRootMotion` (0x007C1B70): the pose the root is given this frame. Once the record has reached its goal the goal is
    /// the pose (re-found each frame, so a partner that moves is followed); until then the root is stepped toward it
    /// ([`step_to_goal`](Self::step_to_goal) at a scale of 1) and the record's reached byte takes the answer.
    pub fn adjust_root_motion(
        &mut self,
        dt: f32,
        root: (Vec3, Quat),
        own: NodePlace,
        partner: NodePlace,
        facing: Vec3,
    ) -> (Vec3, Quat) {
        let goal = self.goal_pose(root, own, partner, facing);
        if self.record_mut().reached {
            return goal;
        }
        let (position, rotation, reached) = self.step_to_goal(dt, root, goal, 1.0);
        self.record_mut().reached = reached;
        (position, rotation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bound(owner: u32, partner: u32) -> SyncAlign {
        let mut s = SyncAlign::new(owner);
        s.bound = Some(partner);
        s.attach_record(true);
        let r = s.record_mut();
        r.a = Some(1);
        r.b = Some(1);
        s
    }

    /// A rate of zero lets go of the partner and leaves nothing running; the record can then take a rate again only once it is
    /// attached (`SetRate` 0x007C1690).
    /// `UpdateRecord` (0x007C17C0): a bound record takes the host's two lookups; an unbound or absent one takes none.
    #[test]
    fn update_record_fills_a_bound_record_only() {
        const OWNER: u32 = 1;
        const PARTNER: u32 = 0;
        const SLOT: u32 = 1;
        const ROOT: u32 = 0;
        let mut s = SyncAlign::new(OWNER);
        s.update_record(|_| Some(SLOT), |_| Some(ROOT));
        assert!(s.record().is_none(), "no record, nothing made");
        s.record_mut();
        s.update_record(|_| Some(SLOT), |_| Some(ROOT));
        assert!(
            s.record().is_some_and(|r| r.a.is_none() && r.b.is_none()),
            "bound to none"
        );
        s.bound = Some(PARTNER);
        s.attach_record(true);
        s.update_record(|b| (b == PARTNER).then_some(SLOT), |o| (o == OWNER).then_some(ROOT));
        assert!(s.record().is_some_and(|r| r.a == Some(SLOT) && r.b == Some(ROOT)));
    }

    #[test]
    fn stopping_lets_go_of_the_partner() {
        let mut s = bound(1, 2);
        s.set_rate(3.0);
        assert!(s.is_rate_positive());
        let fx = s.set_rate(0.0);
        assert_eq!(fx.unlink, Some(2));
        assert!(fx.clear_look_flags);
        assert!(!s.is_rate_positive());
        // Unbound: a rate asked is no rate.
        s.set_rate(3.0);
        assert!(!s.is_rate_positive() && !s.is_rate_negative());
    }

    /// A reverse starts from where the creature is: the host rebases the root motion, and the pose is not yet at its goal.
    #[test]
    fn a_reverse_rebases_and_a_flag_rate_arrives() {
        let mut s = bound(1, 2);
        assert!(s.set_rate(-10.0).rebase_root_motion);
        assert!(s.is_rate_negative());
        s.set_rate(100.0);
        assert!(s.record().unwrap().reached);
        assert!(s.reverse_if_positive().rebase_root_motion);
        assert!(!s.record().unwrap().reached);
    }

    /// A pair is at rest only when both are; a partner bound to someone else does not hold this one.
    #[test]
    fn both_must_be_at_rest() {
        let mut me = bound(1, 2);
        let mut other = bound(2, 1);
        me.set_rate(1.0);
        other.set_rate(1.0);
        assert!(!me.are_both_rates_stopped(Some(&other)));
        me.set_rate(0.0);
        assert!(!me.are_both_rates_stopped(Some(&other)));
        assert!(me.partner_still_bound(Some(&other)));
        let stranger = bound(2, 9);
        assert!(me.are_both_rates_stopped(Some(&stranger)));
    }

    /// A pose goes toward its goal and never past it; at the goal it takes the goal's facing (`StepToGoal`).
    #[test]
    fn a_step_never_passes_the_goal() {
        let mut s = bound(1, 2);
        s.set_rate(50.0);
        let turned = Quat::from_rotation_z(1.0);
        let (p, _, reached) = s.step_to_goal(1.0, ([0.0; 3], Quat::IDENTITY), ([2.0, 0.0, 0.0], turned), 1.0);
        assert_eq!(p, [2.0, 0.0, 0.0]);
        assert!(!reached);
        let (p, r, reached) = s.step_to_goal(0.01, ([1.95, 0.0, 0.0], Quat::IDENTITY), ([2.0, 0.0, 0.0], turned), 1.0);
        assert_eq!(p, [1.95, 0.0, 0.0]);
        assert_eq!(r, turned);
        assert!(reached);
    }

    /// The dwarf offset is the table's value only for the table's kind and a positive value.
    #[test]
    fn the_dwarf_offset_comes_from_the_table_for_its_kind() {
        let mut s = SyncAlign::new(1);
        s.set_dwarf_offset_from_table(false, 1.4);
        s.set_dwarf_offset_from_table(true, 0.0);
        assert_eq!(s.record_mut().dwarf_offset, 1.0);
        s.set_dwarf_offset_from_table(true, 1.4);
        assert_eq!(s.record_mut().dwarf_offset, 1.4);
    }

    /// The root is walked to a goal that puts the creature's node where the partner's is (less the dwarf offset's scaling of the
    /// way between), and faces away from the partner's facing unless it is the attacker, which takes the nodes' yaws; once there,
    /// the goal is the pose.
    #[test]
    fn the_root_is_walked_to_its_goal_and_then_held_on_it() {
        let node = |x: f32, yaw: f32| NodePlace {
            position: [x, 0.0, 0.0],
            rotation: Quat::from_rotation_z(yaw),
        };
        let mut s = bound(1, 2);
        s.attach_record(false);
        s.record_mut().a = Some(1);
        // The defender faces the negated facing vector.
        let (at, rot) = s.goal_pose(
            ([0.0; 3], Quat::IDENTITY),
            node(1.0, 0.0),
            node(3.0, 0.0),
            [0.0, 1.0, 0.0],
        );
        assert_eq!(at, [-2.0, 0.0, 0.0], "own - 1 * (partner - root)");
        let forward = rot.rotate([0.0, 1.0, 0.0]);
        assert!(forward[1] < -0.999, "turned about: {forward:?}");
        // The dwarf offset scales the way between.
        s.set_dwarf_offset(0.5);
        let (at, _) = s.goal_pose(
            ([0.0; 3], Quat::IDENTITY),
            node(1.0, 0.0),
            node(3.0, 0.0),
            [0.0, 1.0, 0.0],
        );
        assert_eq!(at, [-0.5, 0.0, 0.0]);
        // The attacker's yaw is its node's less the partner's plus the root's.
        s.attach_record(true);
        s.record_mut().a = Some(1);
        let (_, rot) = s.goal_pose(
            ([0.0; 3], Quat::from_rotation_z(0.1)),
            node(0.0, 0.5),
            node(0.0, 0.2),
            [0.0, 1.0, 0.0],
        );
        assert!((yaw_of(rot) - 0.4).abs() < 1e-5);
        // Stepping: at the record's rate, then held at the goal.
        s.set_rate(1.0);
        let start = ([0.0; 3], Quat::IDENTITY);
        let (p, _) = s.adjust_root_motion(0.5, start, node(2.0, 0.0), node(0.0, 0.0), [0.0, 1.0, 0.0]);
        assert!((p[0] - 0.5).abs() < 1e-5 && !s.record().unwrap().reached);
        let (p, r) = s.adjust_root_motion(10.0, start, node(2.0, 0.0), node(0.0, 0.0), [0.0, 1.0, 0.0]);
        assert!((p[0] - 2.0).abs() < 1e-5);
        let _ = r;
        s.record_mut().reached = true;
        let (p, _) = s.adjust_root_motion(0.1, start, node(5.0, 0.0), node(0.0, 0.0), [0.0, 1.0, 0.0]);
        assert_eq!(p, [5.0, 0.0, 0.0]);
    }

    /// `OnAttachPointEvent` (0x0069E5B0) and `OnCommandStarted` (0x006A00B0): a rate in the event's string binds the record, a new
    /// command (but the effect's) lets go.
    #[test]
    fn an_attach_point_event_sets_the_rate_and_a_new_command_lets_go() {
        let mut s = SyncAlign::new(1);
        assert_eq!(
            s.on_attach_point_event(ATTACKER_ATTACH_EVENT, "3.0"),
            RateEffects::default()
        );
        assert!(s.record().is_none(), "bound to no one: nothing");
        s.bound = Some(2);
        s.on_attach_point_event(ATTACKER_ATTACH_EVENT, "3.0");
        assert!(
            s.record().is_some_and(|r| r.attacker && r.rate == 0.0),
            "attached, but the host has not set a and b"
        );
        // The attach empties the record's partner slots for the host to refresh; a rate set after that is taken.
        s.on_attach_point_event(0x26, " 2.5 ");
        assert!(s.record().is_some_and(|r| !r.attacker && r.a.is_none()));
        s.record_mut().a = Some(1);
        s.record_mut().b = Some(1);
        s.set_rate(2.5);
        assert!(s.is_rate_positive());
        assert_eq!(
            s.on_command_started(crate::commands::EXECUTE_EFFECT),
            RateEffects::default()
        );
        assert!(s.is_rate_positive(), "an effect's command keeps the pair");
        s.on_command_started(crate::commands::PLAY_ANIMATION);
        assert!(!s.is_rate_positive());
    }
}
