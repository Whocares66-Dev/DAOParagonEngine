use super::EPS;

/// A rate above this is a flag, not a speed: the record is at its goal at once (`SetRate` 0x007C1690).
pub(super) const AT_ONCE: f32 = 99.0;
/// The rate `ReverseIfPositive` (0x007C1A30) turns a running rate to: the float -10.0 (0xC1200000) at 0x00AFA450,
/// loaded at 0x007C1A47 and passed to `SetRate`.
pub const REVERSE_RATE: f32 = -10.0;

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
    /// The owner's animation base's three flags (+0xE8, +0xE9, +0xEA: the root motion's position ease, yaw ease and
    /// no-clip bytes, +0x68 to +0x6A) cleared (`SetRate` 0x007C1690's byte stores to the animation base).
    pub clear_root_motion_flags: bool,
    /// The owner's root motion is rebased (`RootMotion::Rebase`, 0x120 and 0x130 of the creature): a reverse starts
    /// from where the creature is.
    pub rebase_root_motion: bool,
}

/// A creature's sync-align (+0x744): the ids it and its partner are known by and its record, made when first needed. A
/// component of the creature's entity once made ([`World::sync_align_mut`](crate::world::World::sync_align_mut)), gone
/// with it.
#[derive(Clone, Debug, PartialEq, bevy_ecs::component::Component)]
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

    /// The record where one was made (a store through `+0x750` that the exe guards with a null test, 0x0074618F).
    pub fn record_mut_if_made(&mut self) -> Option<&mut Record> {
        self.record.as_mut()
    }

    /// `IsRatePositive` (0x0069F810).
    pub fn is_rate_positive(&self) -> bool {
        self.record.as_ref().is_some_and(|r| r.rate > EPS)
    }

    /// `IsRateNegative` (0x0069F840).
    pub fn is_rate_negative(&self) -> bool {
        self.record.as_ref().is_some_and(|r| r.rate < -EPS)
    }

    /// `SetDwarfOffset` (0x007C15C0): the offset stored. The exe's tuning override (a global, 0x00C109D0, 1.0 in the
    /// data and never written by code) is not kept.
    pub fn set_dwarf_offset(&mut self, offset: f32) {
        self.record_mut().dwarf_offset = offset;
    }

    /// `SetDwarfOffsetFromTable` (0x007C1600): for a creature whose appearance row id (+0x58 of its +0x7B0 record) is
    /// 3, the table row's value (the column 0xE639A8C5) when the table's getter finds it (0x007C165E; a getter that
    /// answers false stops there, 0x007C1660) and it is above 1e-6 (the float at 0x00B21F4C, 0x007C166C). `value` is
    /// what the column gave, none (or 0) where the row or the table has none.
    pub fn set_dwarf_offset_from_table(&mut self, kind_is_three: bool, value: impl Into<Option<f32>>) {
        if let Some(value) = value.into().filter(|&v| kind_is_three && v > EPS) {
            self.set_dwarf_offset(value);
        }
    }

    /// Part of `SyncAlign::SetRate` (0x007C1690), the record's own half: the rate the root is walked at. Zero (within
    /// 1e-6) lets go: the partner unlinked, the record emptied, the root left where it is; a rate over 99 puts the pose
    /// at its goal at once; a negative one reverses from here (the owner's root motion rebased by
    /// [`crate::animation::sync_align::set_rate`]). A record that does not hold all of creature, `a` and `b` takes no
    /// rate.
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
            effects.clear_root_motion_flags = true;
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

    /// Part of `SyncAlign::ReverseIfPositive` (0x007C1A30), the record's own half: a positive rate is turned to a
    /// reverse (-10).
    pub fn reverse_if_positive(&mut self) -> RateEffects {
        if self.is_rate_positive() {
            self.set_rate(REVERSE_RATE)
        } else {
            RateEffects::default()
        }
    }

    /// Part of `SyncAlign::AreBothRatesStopped` (0x007C1AA0), the record's own half: this rate and the partner's are
    /// both at rest; the partner's counts only while its record points back at this creature.
    pub fn are_both_rates_stopped(&self, partner: Option<&Self>) -> bool {
        let partner_running = partner
            .and_then(|p| p.record())
            .is_some_and(|r| r.creature == Some(self.owner) && r.rate > EPS);
        !self.is_rate_positive() && !partner_running
    }

    /// Whether this sync-align's record is bound to `creature` (the test `StopPartnerRate` 0x007C1EA0 and
    /// `RefreshWithPartner` 0x007C1A60 make of the partner's: `record->creature == owner`, 0x007C1EC5-0x007C1EC7).
    pub fn partner_bound_to(&self, creature: u32) -> bool {
        self.record.as_ref().is_some_and(|r| r.creature == Some(creature))
    }

    /// Part of `SyncAlign::AttachRecord` (0x007C1B20), the record's own half: the record made if need be (`GetRecord`),
    /// bound to the creature named at `bound` where one is (`GetCreatureById`, `bound_exists`; none otherwise), its
    /// node `a` cleared and its reached byte; where there is one, its attacker byte takes `attacker` and the bound
    /// creature's link (+0x748) is set to this owner's id (the answer: the host stores it), and the record is refreshed
    /// (`UpdateRecord`, 0x007C17C0, the host's).
    pub fn attach_record(&mut self, attacker: bool, bound_exists: bool) -> Option<u32> {
        let bound = self.bound.filter(|_| bound_exists);
        let owner = self.owner;
        let r = self.record_mut();
        r.creature = bound;
        r.a = None;
        r.reached = false;
        bound.map(|_| {
            r.attacker = attacker;
            owner
        })
    }

    /// Part of `SyncAlign::UpdateRecord` (0x007C17C0, called by `AttachRecord` and `RefreshWithPartner`), the record's
    /// own half: a record that has a bound creature (0x007C17EB, 0x007C17F0) takes what the animation host answers:
    /// `slot_of_bound` is the bound creature's animation object's slot 0x7C asked with 3 (0x007C180A), kept in `a` (+4:
    /// the store at 0x007C1811), and `root_of_owner` the "root" node of the owning creature's model
    /// (`Object::FindRootNodeByName`, a creature with no model giving none), kept in `b` (+8: the store at 0x007C1856).
    /// A record with none, or bound to none, is left as it is. The host calls it after [`Self::attach_record`] and when
    /// the partner's record is refreshed.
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
}
