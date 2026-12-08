use super::{EPS, RateEffects, SyncAlign};
use crate::game::combat::is_creature;
use crate::world::World;
use crate::world::resources::SyncRequests;
use crate::world::state::posed::Posed;

/// The attach-point event kind that marks the attacker's end of a pair (`CCCreature::OnAttachPointEvent` 0x0069E5B0).
pub const ATTACKER_ATTACH_EVENT: i32 = 0x25;
/// The hook point `UpdateRecord` (0x007C17C0) asks the bound creature's model for: slot 0x7C of its animation object,
/// asked with 3 (`push 3` at 0x007C180A).
pub const HOOK_ID: i32 = 3;
/// The name of the node `UpdateRecord` finds in the owner's model (`FindRootNodeByName`, the string at 0x00B21F50).
pub const ROOT_NODE: &str = "root";
/// The handle the record keeps for the owner's [`ROOT_NODE`]: the host finds the node by its name again.
pub(super) const ROOT_HANDLE: u32 = 1;
/// The attach-point event kind of the victim's end of a pair (events.gda 34: `CCCreature::OnAnimationEvent`
/// 0x006C0BF0's case 0x22 of the switch at 0x006C0C3E, which with case 0x25 goes to the attach-point handler);
/// [`ATTACKER_ATTACH_EVENT`] (37) is the attacker's.
pub const VICTIM_ATTACH_EVENT: i32 = 0x22;

/// What a sync-align's rate asks of the owner's animation base and root motion, carried out by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncRequest {
    /// `SetRate(0)`'s stores of 0 to the animation base's +0xE8, +0xE9 and +0xEA (0x007C1690): the root motion's ease
    /// flags off.
    ClearRootMotionFlags(u32),
    /// `RootMotion::Rebase` (0x00A661E0) with the creature's place and orientation (0x007C1690, a negative rate): the
    /// clip held is re-based so its place now is the creature's.
    RebaseRootMotion(u32),
    /// `CCCreature::ResetRootMotion` (0x006A2150, `RootMotion::Reset` 0x00A65CF0): the creature's root motion let go if
    /// it holds a clip, with its clock, end time and flags; the host does nothing for a creature that holds none. Asked
    /// by `RemoveFromArea` (CALL 0x006B6F52).
    ResetRootMotion(u32),
}

impl World {
    /// A creature's sync-align (creature +0x744), none for a creature that has not been bound or given a record.
    pub fn sync_align(&self, owner: u32) -> Option<&SyncAlign> {
        self.part(owner)
    }

    /// The creature's sync-align, made with the creature (`CCCreature::CCCreature` 0x006B9ED0, 0x007C1550): made at the
    /// first ask, a component of the object's entity from then. None for an id naming no object.
    pub fn sync_align_mut(&mut self, owner: u32) -> Option<&mut SyncAlign> {
        self.made_part(owner, || SyncAlign::new(owner))
    }

    /// Every object with a sync-align made, in ascending id order.
    pub fn sync_aligned(&self) -> Vec<u32> {
        self.ids_holding::<SyncAlign>()
    }

    /// The store of the creature id a creature is bound to (creature +0x744): `Commands::DeathblowStart` (0x0074635F)
    /// and the sync effect's `ExecuteEffect` (0x007AB186) bind it to its partner.
    pub fn sync_bind(&mut self, owner: u32, partner: u32) {
        if let Some(s) = self.sync_align_mut(owner) {
            s.bound = Some(partner);
        }
    }

    /// A creature's root motion was begun anew by a clip's play: a [`SyncRequest::ClearRootMotionFlags`] still waiting
    /// for the host was asked of the root motion before it (`SEffectsHolder_OnSyncEffectApplied` clears the flags at
    /// 0x006B9229..0x006B9237 and plays the effect's clip after, placed at 0x006B9251), so it is dropped and the new
    /// clip's placement stands.
    pub fn root_motion_replaced(&mut self, owner: u32) {
        self.ecs_mut()
            .resource_mut::<SyncRequests>()
            .0
            .retain(|r| *r != SyncRequest::ClearRootMotionFlags(owner));
    }

    /// What a `SetRate`'s answer asks of the world: the partner's link let go (+0x748 to -1), and the host told what to
    /// do with the owner's root motion.
    fn apply_rate_effects(&mut self, owner: u32, effects: RateEffects) {
        if let Some(partner) = effects.unlink
            && let Some(s) = self.part_mut::<SyncAlign>(partner)
        {
            s.partner = None;
        }
        if effects.clear_root_motion_flags {
            self.ecs_mut()
                .resource_mut::<SyncRequests>()
                .0
                .push(SyncRequest::ClearRootMotionFlags(owner));
        }
        if effects.rebase_root_motion {
            self.ecs_mut()
                .resource_mut::<SyncRequests>()
                .0
                .push(SyncRequest::RebaseRootMotion(owner));
        }
    }
}

/// `SyncAlign::SetRate` (0x007C1690) of a creature's sync-align.
pub fn set_rate(world: &mut World, owner: u32, rate: f32) {
    if rate.abs() <= EPS && world.sync_align(owner).is_none() {
        return;
    }
    let Some(s) = world.sync_align_mut(owner) else {
        return;
    };
    let effects = s.set_rate(rate);
    world.apply_rate_effects(owner, effects);
}

/// `SyncAlign::StopPartnerRate` (0x007C1EA0): where the creature's link names a creature whose record is bound to this
/// one, that creature's rate is set to 0.
pub fn stop_partner_rate(world: &mut World, owner: u32) {
    if let Some(link) = bound_partner(world, owner) {
        set_rate(world, link, 0.0);
    }
}

fn bound_partner(world: &World, owner: u32) -> Option<u32> {
    world
        .sync_align(owner)?
        .partner
        .filter(|&link| is_creature(world, link) && world.sync_align(link).is_some_and(|s| s.partner_bound_to(owner)))
}

/// `SyncAlign::AreBothRatesStopped` (0x007C1AA0) of a creature's sync-align: the partner is the creature its link (+4)
/// names (`GetCreatureById` 0x005D58C0 at 0x007C1AD7, none for an object that is no creature), whose record counts only
/// while it is bound back to this owner ([`SyncAlign::are_both_rates_stopped`]). A creature with no sync-align made has
/// no record and no link: stopped.
pub fn are_both_rates_stopped(world: &World, owner: u32) -> bool {
    let Some(s) = world.sync_align(owner) else {
        return true;
    };
    let partner = s
        .partner
        .filter(|&link| is_creature(world, link))
        .and_then(|link| world.sync_align(link));
    s.are_both_rates_stopped(partner)
}

/// `SyncAlign::ReverseIfPositive` (0x007C1A30) of a creature's sync-align: the deathblow's and the animation command's
/// ends (0x00747432, 0x00746EC7).
pub fn reverse_if_positive(world: &mut World, owner: u32) {
    let effects = match world.part_mut::<SyncAlign>(owner) {
        Some(s) => s.reverse_if_positive(),
        None => return,
    };
    world.apply_rate_effects(owner, effects);
}

/// A creature's model as the app last posed it; none for an object of another class (the sync-align binds creatures).
pub(super) fn posed(world: &World, creature: u32) -> Option<&Posed> {
    world.creature(creature)?;
    world.model_state(creature).map(|m| &m.posed)
}

/// `SyncAlign::UpdateRecord` (0x007C17C0) of a creature: a bound record takes the node of the bound creature's hook
/// ([`HOOK_ID`]) and the owner's [`ROOT_NODE`] from the host.
pub fn update_record(world: &mut World, owner: u32) {
    // The models' nodes are what the app last posed and gave the world (`Posed::crust_nodes`, `root_node`).
    let hook = |w: &World, creature: u32| {
        posed(w, creature)
            .is_some_and(|p| p.crust_nodes.iter().any(|(id, _)| *id == HOOK_ID))
            .then_some(HOOK_ID as u32)
    };
    let root = |w: &World, creature: u32| {
        posed(w, creature)
            .is_some_and(|p| p.root_node.is_some())
            .then_some(ROOT_HANDLE)
    };
    let bound = world
        .sync_align(owner)
        .and_then(|s| s.record())
        .and_then(|r| r.creature);
    let (a, b) = (bound.and_then(|c| hook(world, c)), root(world, owner));
    if let Some(s) = world.part_mut::<SyncAlign>(owner) {
        s.update_record(|_| a, |_| b);
    }
}

/// `SyncAlign::RefreshWithPartner` (0x007C1A60, from the creature's model load): where the link names a creature whose
/// record is bound to this one it is refreshed, then this creature's own.
pub fn refresh_with_partner(world: &mut World, owner: u32) {
    if let Some(link) = bound_partner(world, owner) {
        update_record(world, link);
    }
    update_record(world, owner);
}

/// `SyncAlign::AttachRecord` (0x007C1B20) of a creature: its record bound to the creature it names (if that is one),
/// which is linked back to it, and refreshed.
pub fn attach_record(world: &mut World, owner: u32, attacker: bool) {
    let exists = world
        .sync_align(owner)
        .and_then(|s| s.bound)
        .is_some_and(|b| is_creature(world, b));
    let Some(s) = world.sync_align_mut(owner) else {
        return;
    };
    let link = s.attach_record(attacker, exists);
    if let (Some(link), Some(bound)) = (link, world.sync_align(owner).and_then(|s| s.bound)) {
        if let Some(b) = world.sync_align_mut(bound) {
            b.partner = Some(link);
        }
        update_record(world, owner);
    }
}

/// `CCCreature::OnAttachPointEvent` (0x0069E5B0), the handler of the clip events 34 and 37 (`kind`): nothing for a
/// creature bound to none (+0x744 is -1) or with the switch `s_syncAlignAttachPointEnabled` off (a static, 1 in the
/// shipped exe: 0x00C021D4, which nothing else in the exe writes). Else the event's text is the rate
/// (`ForScript_StringToFloat` 0x004C09D0, [`wcstod_f32`](crate::scripting::strings::wcstod_f32)), the record attached
/// where it is above 0 (the attacker's where the kind is [`ATTACKER_ATTACH_EVENT`]) and the rate set.
pub fn on_attach_point_event(world: &mut World, owner: u32, kind: i32, text: &str) {
    if world.sync_align(owner).is_none_or(|s| s.bound.is_none()) {
        return;
    }
    let rate = crate::scripting::strings::wcstod_f32(text);
    if rate > 0.0 {
        attach_record(world, owner, kind == ATTACKER_ATTACH_EVENT);
    }
    set_rate(world, owner, rate);
}

/// `CCCreature::OnCommandStarted` (0x006A00B0), called by `CSCommandHandler::Start` (0x00742DA0, the call through the
/// creature's vtable +0xEC at 0x00742DD5) with the command's type: any command but ExecuteEffect (32) beginning lets go
/// of the partner (a rate of 0, `SetRate`).
pub fn on_command_started(world: &mut World, owner: u32, command: i32) {
    if command != crate::game::commands::EXECUTE_EFFECT {
        set_rate(world, owner, 0.0);
    }
}

/// The part of `CCCreature::Play` (0x006AA7E0) that is the pair's: after the play, with its fourth argument set or the
/// animation 1 (0x006AA820-0x006AA827) the creature lets go of its pair (`SetRate(0)` and `StopPartnerRate`,
/// 0x006AA83B, 0x006AA842). It runs whether or not the creature has the animation (the `HasAnimation` test comes after
/// it, 0x006AA84B).
///
/// The fourth argument is each caller's own. Called for the plays whose call was read: the PlayAnimation sub-action's
/// (0x007A4597, 0x007A47D1), the conversation's line and reply (0x0068E980, 0x0068D9A3), the bark's (0x006FE7A3),
/// `ApplyAnimationTree`'s replay (0x006B5C4F), `SetCombatTrees`' (0x006A8301), `ReplayEffectAnimation`'s (0x00696531,
/// 0x00696566), `ResetPooledCreature`'s (0x006ABA30), `PlaceParty`'s (0x006C7511) and the jump to a location's
/// (0x007A41F5): each pushes 1. Left: the plays the app makes straight on its clip set for the other commands (the
/// attack's, the ability's, the deathblow's and the like), which are those functions' own calls of slot 0xB0 or of the
/// animation base beneath it, and take this call with their caller's port.
pub fn after_play(world: &mut World, owner: u32, animation: i32, fourth: bool) {
    if fourth || animation == 1 {
        set_rate(world, owner, 0.0); // SetRate(0) 0x006AA83B
        stop_partner_rate(world, owner); // StopPartnerRate 0x006AA842
    }
}
