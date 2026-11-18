//! The sync pair: two creatures held in one animation by an effect on each.
//!
//! An ogre lifts its victim and pounds it; a spider overwhelms its prey; a killer and the killed play one deathblow.
//! In each, two creatures move as one: the clip one plays fits the clip the other plays. The scripts make such a pair
//! of two effects of one ability, both made by the attacker: the attacker's half on itself (GRABBING, OVERWHELMING,
//! which names the victim in its object 1) and the victim's half on the victim (GRABBED, OVERWHELMED). The engine
//! knows either as a sync effect by its ability's row in the table of sync abilities. This module is what the engine
//! does so that the two halves hold together or fall together: a half that cannot play is refused and takes the other
//! half with it; a half that stands hands its holder's body to the shared animation; what was taken of the holder is
//! given back when the half is removed; and a holder that is moved by anything else loses its halves.
//!
//! What this holds: on the effect, what its start took of its holder and no one has given back ([`Taken`]: three of
//! the effect's engine flags, which a save keeps); on the world, what a release leaves the host's animation to do
//! (`World::sync_effects_removed`, a [`Released`] each). Which effect is the other half is held nowhere: it is found
//! each time by the ability and the creator the two share.
//!
//! What happens, in order:
//! 1. **Told apart and paired.** An effect is a sync effect ([`is_sync`]) when its ability has a row in the sync
//!    abilities' table and it has an animation that ranks; a death is one when its script says so (a deathblow's).
//!    Its partner ([`partner`]) is the other creature of the two: for the half its holder made, the creature named in
//!    its object 1; for the other half, its creator.
//! 2. **Refused** ([`refused`]), as a half of a scripted type is applied, before its holder's script hears of it.
//!    Outranked: the holder's animation belongs to an effect that ranks as high or higher (a victim knocked down is
//!    not overwhelmed); the half is refused and the attacker's effects of the ability are ended. Else too far: the
//!    holder stands farther from its partner than the ability's distance and a metre; the half is refused and the
//!    partner's effects of the ability are ended. Either way neither creature is left to play its half alone.
//! 3. **Started** ([`start`]), once the half stands and is queued as its holder's animation. Nothing is started for a
//!    holder whose animation belongs to an effect that ranks higher (an equal one does not hold it back here), for a
//!    holder carrying out a deathblow, nor while the holder's effects are applied again quietly. Else the holder's
//!    body is taken at once, ahead of the command that shows the effect: the attacker's animation tree is lent to
//!    it, the effect's clip is begun on it, and, where the effect asks, it is taken out of the other creatures' way.
//! 4. **Taken over** ([`taken_over_by_its_command`]): when the command that shows the effect comes to it, the command
//!    takes on what the start took, and the half's removal then owes nothing for it.
//! 5. **Released** ([`release`]), at the half's removal: what is still taken is given back. The lent tree is taken
//!    off, the holder is put back among the other creatures, and the pause is played in place of the effect's clip,
//!    which lets go of the pair.
//! 6. **Broken off** ([`Functions::remove_sync_effects`]): a holder that is deactivated, set down elsewhere or made
//!    to jump has every sync effect it holds ended, so no grab outlasts the place it was made at.
//!
//! In the exe: `CGameEffect::IsSync` 0x00A653D0 with the matcher `EffectMatcher::IsSync` 0x0079F2C0,
//! `CGameEffect::IsHolderCreator` 0x0079F4F0 and `SyncPartner` 0x0079F510 (1); the sync tests of
//! `EffectsManager::ApplyEffect` 0x007A0E30, from 0x007A0F21 to 0x007A10FA (2); `ApplyEffect`'s end from 0x007A12A0
//! with `EffectsHolder::TryStartEffectAnimation` 0x0079F180, `CCObject::IsNotDeathblowing` 0x006953C0 and the
//! holder's slot 0x70, `CCCreature::SEffectsHolder_OnSyncEffectApplied` 0x006B9170, with
//! `CCCreature::GetSyncTreeName` 0x006A51C0 (3); the flags `CSSubActionHandler::ExecuteEffect` 0x007AAC10 clears at
//! 0x007AB169, 0x007AB252 and 0x007AB2C7 (4); the holder's slot 0x74, called by `EffectsManager::RemoveEffect` at
//! 0x007A0983, `CCCreature::SEffectsHolder_OnSyncEffectRemoved` 0x006B9330 (5); `EffectsHolder::RemoveSyncEffects`
//! 0x007A0DC0 (6). Where the two creatures stand and how each is turned as the clips begin is the animation's
//! ([`crate::game::sync`], [`crate::animation::sync_align`]).
//!
//! Not ported: the exe keeps the answer of `IsSync` on the effect once asked (+0x4C); here it is asked of the tables
//! each time, and gives the same answer, because nothing changes an effect's ability, animation or rank after its
//! apply has asked.

use super::animation::{animation_priority, top_animation_effect};
use super::{EffectData, TYPE_DEATH, put};
use crate::animation::sync_align::{self, SyncRequest};
use crate::game::effects::life::Notify;
use crate::game::sync::TABLE_SYNC_ABILITIES;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// What the apply allows beyond the ability's `Distance` before it refuses a sync effect: a metre (the double 1.0 at
/// 0x00ADE218, added at 0x007A1083).
const DISTANCE_SLACK: f32 = 1.0;
/// The engine integer by which an effect asks that its holder be taken out of the other creatures' way
/// (`GetInteger(0)` at 0x006B92CF), and the value that asks it (`CMP EAX, 0x1` at 0x006B92D4).
const UNCOLLIDE_INT: usize = 0;
const UNCOLLIDE: i32 = 1;

/// Whether an effect is a sync effect (`CGameEffect::IsSync` 0x00A653D0): a death by its script integer 0 above 0 (a
/// deathblow's sync death); any other with an ability, an animation priority above 0 and an animation, whose ability
/// has a row in the sync abilities' table with `Percentage` above 0 (the column's hash 0x414A699C).
pub fn is_sync(data: &dyn Data, e: &EffectData) -> bool {
    if e.kind == TYPE_DEATH {
        return e.script.ints.first().copied().unwrap_or(0) > 0;
    }
    e.ability != 0
        && animation_priority(e) > 0
        && e.animation != 0
        && data
            .m2da_float(TABLE_SYNC_ABILITIES, "Percentage", e.ability, "")
            .is_some_and(|share| share > 0.0)
}

/// The other creature of a sync effect's pair (`CGameEffect::SyncPartner` 0x0079F510): the creature its object 1
/// names when its holder made it (`IsHolderCreator` 0x0079F4F0: the attacker's own half), else its creator (the
/// victim's half: the attacker).
pub fn partner(holder: u32, e: &EffectData) -> u32 {
    if e.creator == holder {
        e.script.objects.get(1).copied().unwrap_or(OBJECT_INVALID)
    } else {
        e.creator
    }
}

/// Why a sync effect cannot play on its holder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    /// The effect that owns the holder's animation ranks as high or higher (`JL` at 0x007A0F67 not taken).
    Outranked,
    /// The holder stands farther from its partner than the ability's `Distance` and a metre (0x007A1089).
    PartnerTooFar,
}

impl Refusal {
    /// The creature whose half goes with the refused one: the effect's creator when it is outranked (the object of
    /// the creator, 0x007A0F7C), its partner when the two stand too far apart (the object of `SyncPartner`,
    /// 0x007A104A).
    fn other_half_on(self, holder: u32, e: &EffectData) -> u32 {
        match self {
            Refusal::Outranked => e.creator,
            Refusal::PartnerTooFar => partner(holder, e),
        }
    }

    /// The refusal in the log's words.
    fn reason(self) -> &'static str {
        match self {
            Refusal::Outranked => "its holder shows an effect as strong",
            Refusal::PartnerTooFar => "its holder is too far from its partner",
        }
    }
}

/// Why the sync effect being applied cannot play on its holder, none for one that can and for an effect that is not
/// sync. The rank is asked first, and the distance only of an effect the rank let through (the test of the invalid
/// word at 0x007A0FE2); an ability with no `Distance` (the column's hash 0x909085DA), or a pair of which one is no
/// object of the world, is never too far.
fn refusal(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> Option<Refusal> {
    if !is_sync(data, e) {
        return None;
    }
    let top = world.get(holder).and_then(top_animation_effect);
    if top.is_some_and(|top| animation_priority(top) >= animation_priority(e)) {
        return Some(Refusal::Outranked);
    }
    let reach = data.m2da_float(TABLE_SYNC_ABILITIES, "Distance", e.ability, "")?;
    let (a, b) = (world.get(holder)?, world.get(partner(holder, e))?);
    (a.position.distance(b.position) > reach + DISTANCE_SLACK).then_some(Refusal::PartnerTooFar)
}

/// Whether the effect being applied is a sync effect that cannot play on its holder, with what that ends: step 2 of
/// the module's head (`ApplyEffect` 0x007A0E30, from 0x007A0F21 to 0x007A10FA). The caller marks the effect invalid.
/// The other half goes by the removal any script's is (`RemoveMatchingEffects` 0x007A0C90 with the matchers
/// `AbilityIs` and `CreatorIs`, at 0x007A0FCC and 0x007A10E4): each valid effect of the ability by the effect's
/// creator on the other creature is ended, its holder's script told, and an equipped, innate or death one spared.
/// Without the tables nothing is sync, and nothing is refused.
pub(super) fn refused(f: &mut Functions<'_>, holder: u32, e: &EffectData) -> bool {
    let Some(data) = f.data else { return false };
    let Some(why) = refusal(f.world, data, holder, e) else {
        return false;
    };
    f.log.push(format!(
        "effect {} of ability {} on {holder} refused: {}",
        e.kind,
        e.ability,
        why.reason()
    ));
    let (creator, ability) = (e.creator, e.ability);
    f.remove_effects_where(why.other_half_on(holder, e), |x| {
        x.ability == ability && x.creator == creator
    });
    true
}

/// What a sync effect's start took of its holder and no one has given back: the first three of the effect's engine
/// flags (`CDataArrays::SetFlag` 0x00A5B890 and `GetFlag` 0x00A5A280 on the array at +0x54), each at the index its
/// variant has here. A save writes them with the effect's engine flags; no script reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The holder's body: the effect's clip was begun on it by the start (flag 0, set at 0x006B92C6). Given back by
    /// the pause played in the clip's place.
    Clip = 0,
    /// A place among the holder's animation trees: the creator's sync tree is lent to the holder (flag 1, set at
    /// 0x006B9217). Given back by taking the tree off.
    Tree = 1,
    /// The holder's controller: no other creature's sweep meets it, and its root motion alone places it (flag 2, set
    /// at 0x006B92DE). Given back by counting the controller in again and ending the manual placement.
    Controller = 2,
}

impl EffectData {
    /// Whether the effect's start took this of its holder and it has not been given back (the flag is 1, as the
    /// release asks it: 0x006B9373, 0x006B93E9, 0x006B941A).
    pub fn took(&self, what: Taken) -> bool {
        self.engine.flags.get(what as usize) == Some(&1)
    }

    fn take(&mut self, what: Taken) {
        put(&mut self.engine.flags, what as usize, 0, 1);
    }

    fn give_back(&mut self, what: Taken) {
        put(&mut self.engine.flags, what as usize, 0, 0);
    }
}

/// Starts the holder's part of the shared animation for a sync effect that stands: step 3 of the module's head (the
/// end of `ApplyEffect` 0x007A0E30, from 0x007A12A0). `events` is the holder's notify byte (+4, read at 0x007A12AE):
/// off, while the holder's effects are applied again quietly, nothing is started.
pub(super) fn start(f: &mut Functions<'_>, holder: u32, e: &mut EffectData, notify: Notify) {
    let Some(data) = f.data else { return };
    if may_start(f.world, data, holder, e) && notify == Notify::Told {
        take_holder(f.world, data, holder, e);
    }
}

/// Whether a sync effect's animation may be started on its holder at the apply
/// (`EffectsHolder::TryStartEffectAnimation` 0x0079F180): not for a holder that is no object of the world (its list
/// asked at 0x0079F193), not under a top effect that ranks strictly higher (the signed compare at 0x0079F1B6; here an
/// equal one passes, where the refusal of step 2 counts it), not for an effect that is not sync, and not while the
/// holder carries out a deathblow (the holder's slot 0x68, the tail jump at 0x0079F1D0).
fn may_start(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> bool {
    let Some(o) = world.get(holder) else { return false };
    if top_animation_effect(o).is_some_and(|top| animation_priority(top) > animation_priority(e)) {
        return false;
    }
    is_sync(data, e) && !is_deathblowing(world, holder)
}

/// Whether the object is carrying out a deathblow (`CCObject::IsNotDeathblowing` 0x006953C0, which answers the
/// reverse): the command it has under way is the deathblow's (`GetCurrentCommandType` 0x0073C600 compared with 0x26
/// at 0x006953C8). One queued and not begun does not count, nor does an object with no command.
fn is_deathblowing(world: &World, object: u32) -> bool {
    crate::game::commands::current_command_type(world, object) == crate::game::commands::DEATHBLOW
}

/// The name of the animation tree a creature of an appearance lends its sync partner
/// (`CCCreature::GetSyncTreeName` 0x006A51C0): the appearance row's `OverrideTree`, none where it is empty. A
/// creature with no appearance record lends none (0x006A51C8): the caller asks for none.
pub(crate) fn sync_tree_name(data: &dyn Data, appearance: i32) -> Option<String> {
    data.m2da_string(crate::TABLE_APPEARANCE, "OverrideTree", appearance, "")
        .filter(|name| !name.is_empty())
}

/// Takes the holder's body for the sync effect ([`start`]'s deed, the holder's slot 0x70:
/// `CCCreature::SEffectsHolder_OnSyncEffectApplied` 0x006B9170; any holder that is no creature has a slot that does
/// nothing). In the exe's order:
/// - the creator's sync tree is lent to the holder, where the creator is a creature other than the holder and names
///   one (`GetCreatureById` at 0x006B91B5, the ids compared at 0x006B91EE, `ApplyAnimationTree` kind 1 at
///   0x006B9209): [`Taken::Tree`]. The host adds the tree as the pose begins;
/// - the holder's root motion stops easing and clipping (the animation's bytes +0xE8 to +0xEA cleared, 0x006B9229
///   to 0x006B9237): a lunge under way is over, and the host is asked the same of the root motion it keeps
///   ([`SyncRequest::ClearRootMotionFlags`]). This comes before the effect's clip is played, so a host that begins
///   the clip first drops the request ([`World::root_motion_replaced`]);
/// - the clip is played: placed beside the partner, or, for an effect that asks not to be placed (its engine
///   integer 3), as it is, the creator's dwarf offset set first where the holder made the effect (0x006B9242 to
///   0x006B92BE). The clip is the host's, as the pose begins; the offset is set here;
/// - [`Taken::Clip`] is marked on every branch (0x006B92C6);
/// - an effect whose engine integer 0 is 1 takes the holder out of the other creatures' way: its controller counts
///   for no sweep (`SetControllerInteractionCount(0)` at 0x006B92E7) and its root motion places it plainly (the
///   manual placement byte +0x420, 0x006B92EC): [`Taken::Controller`].
fn take_holder(world: &mut World, data: &dyn Data, holder: u32, e: &mut EffectData) {
    if !world.get(holder).is_some_and(|o| o.kind == ObjectType::Creature) {
        return;
    }
    let lends = e.creator != holder
        && world
            .get(e.creator)
            .filter(|c| c.kind == ObjectType::Creature)
            .and_then(|c| sync_tree_name(data, c.appearance))
            .is_some();
    if lends {
        e.take(Taken::Tree);
    }
    if let Some(o) = world.get_mut(holder) {
        o.creature.root_motion.clear_flags();
    }
    world.sync_requests.push(SyncRequest::ClearRootMotionFlags(holder));
    if crate::game::sync::dont_interpolate(e) && e.creator == holder {
        crate::game::sync::creator_dwarf_offset(world, data, holder, e);
    }
    e.take(Taken::Clip);
    if e.engine.ints.get(UNCOLLIDE_INT).copied() == Some(UNCOLLIDE) {
        e.take(Taken::Controller);
        crate::ai::movement::set_controller_interaction_count(world, holder, 0);
        if let Some(o) = world.get_mut(holder) {
            o.state.insert(crate::ai::movement::MANUAL_PLACEMENT, 1);
        }
    }
}

/// What the command that shows a holder's effect of `kind` takes on of what the effect's start took: step 4 of the
/// module's head (`CSSubActionHandler::ExecuteEffect` 0x007AAC10, on a creature). The effect is left owing nothing
/// for what the command took, so its removal gives back only the rest:
/// - the lent tree ([`Taken::Tree`], cleared at 0x007AB169): the command finds the tree lent and lends none itself;
/// - for an animation that does not loop (`IsAnimationLooping` 0x00695390, the jump at 0x007AB19A), the clip
///   ([`Taken::Clip`], any value but 0 read at 0x007AB1A5, cleared at 0x007AB252: the command does not play the
///   clip again) and the controller ([`Taken::Controller`], cleared at 0x007AB2C7: the command holds the creature
///   out of the others' way itself, until its own end gives it back, `Commands::ExecuteEffectEnd` 0x00747250).
///
/// A looping animation leaves the clip and the controller to the removal.
pub fn taken_over_by_its_command(world: &mut World, holder: u32, kind: i32, looping: bool) {
    let Some(o) = world.get_mut(holder).filter(|o| o.kind == ObjectType::Creature) else {
        return;
    };
    let Some(e) = o.effects.list.iter_mut().find(|e| e.kind == kind && !e.invalid) else {
        return;
    };
    if e.took(Taken::Tree) {
        e.give_back(Taken::Tree);
    }
    if looping {
        return;
    }
    if e.engine.flags.get(Taken::Clip as usize).is_some_and(|&mark| mark != 0) {
        e.give_back(Taken::Clip);
    }
    if e.took(Taken::Controller) {
        e.give_back(Taken::Controller);
    }
}

/// What the release of a sync effect leaves the host's animation of its holder to do, the tree first, as the exe
/// does them (`World::sync_effects_removed`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Released {
    pub holder: u32,
    /// The lent tree to take off (`ApplyAnimationTree` kind 2 with the creator's sync tree name, 0x006B93BF). The
    /// host takes it off, plays again a clip that was playing from it
    /// ([`crate::game::performing::lent_tree_replay`]) and begins the look-at's part clips again.
    pub tree: Option<String>,
    /// Whether the pause is played in place of the effect's clip (the creature's `Play(1, 1.0, -2.0, 1)`,
    /// 0x006B944C): a fade over a fifth of the clip's length.
    pub pause: bool,
}

/// Gives back what a sync effect's start took of its holder and no command took over: step 5 of the module's head
/// (the holder's slot 0x74, `CCCreature::SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, which
/// `EffectsManager::RemoveEffect` calls for every effect of a scripted type once the holder's script has heard of
/// the removal, 0x007A0983; a holder that is no creature has a slot that does nothing). Each is given back only
/// where it is marked taken, and its mark is cleared, in the exe's order:
/// - [`Taken::Tree`]: the tree is taken off where the creator is still a creature and names one (0x006B9382 to
///   0x006B93BF); the mark is cleared whether or not (0x006B93CA);
/// - [`Taken::Controller`]: the controller counts for the others' sweeps again
///   (`SetControllerInteractionCount(1)` at 0x006B9400) and the manual placement ends (the creature's slot 0x178,
///   0x006B940F);
/// - [`Taken::Clip`]: the pause is played (0x006B944C), whose last argument lets go of the pair
///   ([`sync_align::after_play`]).
///
/// The tree and the pause are the host's to do: one [`Released`] on `World::sync_effects_removed`.
pub(super) fn release(world: &mut World, data: Option<&dyn Data>, holder: u32, e: &mut EffectData) {
    if !world.get(holder).is_some_and(|o| o.kind == ObjectType::Creature) {
        return;
    }
    let mut released = Released {
        holder,
        tree: None,
        pause: false,
    };
    if e.took(Taken::Tree) {
        released.tree = world
            .get(e.creator)
            .filter(|c| c.kind == ObjectType::Creature)
            .and_then(|c| sync_tree_name(data?, c.appearance));
        e.give_back(Taken::Tree);
    }
    if e.took(Taken::Controller) {
        e.give_back(Taken::Controller);
        crate::ai::movement::set_controller_interaction_count(world, holder, 1);
        world.end_manual_placement(holder);
    }
    if e.took(Taken::Clip) {
        e.give_back(Taken::Clip);
        released.pause = true;
        sync_align::after_play(world, holder, crate::game::performing::PAUSE_ROW, true);
    }
    if released.tree.is_some() || released.pause {
        world.sync_effects_removed.push(released);
    }
}

impl Functions<'_> {
    /// Ends every sync effect a holder holds: step 6 of the module's head (`EffectsHolder::RemoveSyncEffects`
    /// 0x007A0DC0: `RemoveMatchingEffects` with the one matcher `IsSync`, the protected durations spared, so a sync
    /// death, an innate or an equipped effect stays). The exe calls it as an object is deactivated
    /// (`CCObject::SetActive` at 0x00698E3A), before a safe SetPosition moves a creature (0x00655643), and as a jump
    /// finds its safe spot (`JumpToObject` at 0x007A3F48, `JumpToLocation` at 0x007A42AD). Without the tables
    /// nothing is sync.
    pub fn remove_sync_effects(&mut self, holder: u32) {
        let Some(data) = self.data else { return };
        self.remove_effects_where(holder, |e| is_sync(data, e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::movement::{INTERACTION_COUNT, MANUAL_PLACEMENT, set_controller_interaction_count};
    use crate::game::combat::deathblow::{COLUMN_DWARF_OFFSET, DWARF_APPEARANCE};
    use crate::game::commands::{ATTACK, CommandData, DEATHBLOW, WAIT};
    use crate::game::effects::life::{EVENT_APPLY, EVENT_REMOVE};
    use crate::game::effects::tests::table;
    use crate::game::effects::{
        Arguments, DURATION_DEATH, DURATION_EQUIPPED, DURATION_INNATE, DURATION_PERMANENT, DURATION_TEMPORARY,
        TYPE_VISUAL_EFFECT,
    };
    use crate::game::sync::{TYPE_GRABBED, TYPE_GRABBING, TYPE_OVERWHELMED, TYPE_OVERWHELMING};
    use crate::math::Vec3;
    use crate::test_support::Tables;

    /// effects.gda (m2da 136).
    const TABLE_EFFECTS: i32 = 136;
    /// script.ldf's `EFFECT_TYPE_KNOCKDOWN`.
    const TYPE_KNOCKDOWN: i32 = 1014;
    /// The ogre's grab and the giant spider's overwhelm, the two sync abilities of [`ROWS`]; an ability with a sync
    /// row and no `Distance`; an ability with no sync row.
    const GRAB: i32 = 90036;
    const OVERWHELM: i32 = 90133;
    const NO_DISTANCE: i32 = 90200;
    const NOT_SYNC: i32 = 90037;
    /// What the grab's row allows between the two (its `Distance`).
    const GRAB_REACH: f32 = 2.33;
    /// An appearance row whose `OverrideTree` names a tree, one whose `OverrideTree` is empty, and the dwarf offset
    /// the grab's row gives.
    const TREE_APPEARANCE: i32 = 40;
    const EMPTY_TREE_APPEARANCE: i32 = 41;
    const GRAB_DWARF_OFFSET: f32 = 1.4;
    /// A dwarf offset a holder's record holds before a start.
    const HELD_OFFSET: f32 = 2.0;

    /// effects.gda's `Priority` and `Animation` of the grabs, the overwhelms and the knockdown; the sync abilities'
    /// rows; the two appearance rows.
    const ROWS: Tables = Tables {
        ints: &[
            (TABLE_EFFECTS, "Priority", TYPE_GRABBED, 989),
            (TABLE_EFFECTS, "Priority", TYPE_GRABBING, 990),
            (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMED, 10),
            (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMING, 10),
            (TABLE_EFFECTS, "Priority", TYPE_KNOCKDOWN, 981),
            (TABLE_EFFECTS, "Animation", TYPE_GRABBED, 2012),
            (TABLE_EFFECTS, "Animation", TYPE_GRABBING, 2009),
            (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMED, 2055),
            (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMING, 2019),
            (TABLE_EFFECTS, "Animation", TYPE_KNOCKDOWN, 148),
        ],
        floats: &[
            (TABLE_SYNC_ABILITIES, "Percentage", GRAB, 0.001),
            (TABLE_SYNC_ABILITIES, "Distance", GRAB, GRAB_REACH),
            (TABLE_SYNC_ABILITIES, COLUMN_DWARF_OFFSET, GRAB, GRAB_DWARF_OFFSET),
            (TABLE_SYNC_ABILITIES, "Percentage", OVERWHELM, 0.1),
            (TABLE_SYNC_ABILITIES, "Distance", OVERWHELM, 2.1),
            (TABLE_SYNC_ABILITIES, "Percentage", NO_DISTANCE, 0.1),
        ],
        strings: &[
            (crate::TABLE_APPEARANCE, "OverrideTree", TREE_APPEARANCE, "sync_tree"),
            (crate::TABLE_APPEARANCE, "OverrideTree", EMPTY_TREE_APPEARANCE, ""),
        ],
    };

    /// An effect as it is made (`ReadEffectRow` 0x00A650C0): its animation and priority from effects.gda's row for
    /// its type, permanent, by `creator` through `ability`, naming `victim` in its object 1.
    fn effect(id: i32, kind: i32, creator: u32, ability: i32, victim: u32) -> EffectData {
        EffectData {
            id,
            kind,
            creator,
            ability,
            duration_type: DURATION_PERMANENT,
            animation: ROWS.m2da_int(TABLE_EFFECTS, "Animation", kind, "").unwrap_or(0),
            priority: ROWS.m2da_int(TABLE_EFFECTS, "Priority", kind, "").unwrap_or(0),
            script: crate::game::effects::Arguments {
                objects: vec![OBJECT_INVALID, victim],
                ..crate::game::effects::Arguments::default()
            },
            ..EffectData::default()
        }
    }

    /// A creature at a place, its script the one that prints each effect event it is told.
    fn creature(w: &mut World, at: Vec3) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", 0, at);
        w.get_mut(c).unwrap().script = "keeper".into();
        c
    }

    fn command(kind: i32) -> CommandData {
        CommandData {
            kind,
            ..CommandData::default()
        }
    }

    /// Runs a step with the tables and the scripts, and answers the effect events the creatures' scripts were told,
    /// in order.
    fn events_told(w: &mut World, step: impl FnOnce(&mut Functions<'_>)) -> Vec<i32> {
        let mut scripts = table();
        let mut f = Functions::new(w);
        f.scripts = Some(&mut scripts);
        f.data = Some(&ROWS);
        step(&mut f);
        [EVENT_APPLY, EVENT_REMOVE]
            .into_iter()
            .flat_map(|event| {
                f.log
                    .iter()
                    .filter(move |line| **line == event.to_string())
                    .map(move |_| event)
            })
            .collect()
    }

    /// Whether the creature holds a valid effect of the id.
    fn holds(w: &World, creature: u32, id: i32) -> bool {
        w.get(creature).unwrap().effects.valid().any(|e| e.id == id)
    }

    fn controller_counts(w: &World, creature: u32) -> Option<i32> {
        w.get(creature).unwrap().state.get(INTERACTION_COUNT).copied()
    }

    fn placed_by_root_motion(w: &World, creature: u32) -> bool {
        w.get(creature).unwrap().state.contains_key(MANUAL_PLACEMENT)
    }

    /// What the effect's start took and has not given back, as (clip, tree, controller).
    fn taken(e: &EffectData) -> (bool, bool, bool) {
        (e.took(Taken::Clip), e.took(Taken::Tree), e.took(Taken::Controller))
    }

    /// Each case: an effect, and whether it is a sync effect (`CGameEffect::IsSync` 0x00A653D0).
    #[test]
    fn which_effects_are_sync() {
        let death = |script_int_0: i32| EffectData {
            kind: TYPE_DEATH,
            script: crate::game::effects::Arguments {
                ints: vec![script_int_0],
                ..crate::game::effects::Arguments::default()
            },
            ..EffectData::default()
        };
        let cases = [
            (
                "a grab's half, whose ability has a sync row",
                effect(1, TYPE_GRABBING, 1, GRAB, 2),
                true,
            ),
            (
                "a knockdown made by no ability",
                effect(1, TYPE_KNOCKDOWN, 1, 0, 2),
                false,
            ),
            (
                "a knockdown made by the grab's ability: the ability makes it",
                effect(1, TYPE_KNOCKDOWN, 1, GRAB, 2),
                true,
            ),
            (
                "a grab's half of an ability with no sync row",
                effect(1, TYPE_GRABBING, 1, NOT_SYNC, 2),
                false,
            ),
            (
                "an effect with no animation",
                EffectData {
                    animation: 0,
                    ..effect(1, TYPE_GRABBING, 1, GRAB, 2)
                },
                false,
            ),
            (
                "an effect whose animation does not rank",
                EffectData {
                    priority: 0,
                    ..effect(1, TYPE_GRABBING, 1, GRAB, 2)
                },
                false,
            ),
            (
                "a death whose script integer 0 is above 0, with no ability and no row",
                death(1),
                true,
            ),
            ("a death whose script integer 0 is 0", death(0), false),
        ];
        for (name, e, sync) in cases {
            assert_eq!(is_sync(&ROWS, &e), sync, "{name}");
        }
    }

    /// `SyncPartner` 0x0079F510: the attacker's own half names the victim in its object 1; the victim's half was made
    /// by the attacker.
    #[test]
    fn the_partner_is_the_named_creature_for_the_maker_and_the_maker_for_the_other() {
        let (attacker, victim) = (1, 2);
        assert_eq!(
            partner(attacker, &effect(1, TYPE_GRABBING, attacker, GRAB, victim)),
            victim
        );
        assert_eq!(
            partner(victim, &effect(1, TYPE_GRABBED, attacker, GRAB, victim)),
            attacker
        );
        let names_none = EffectData {
            script: crate::game::effects::Arguments {
                objects: Vec::new(),
                ..crate::game::effects::Arguments::default()
            },
            ..effect(1, TYPE_GRABBING, attacker, GRAB, victim)
        };
        assert_eq!(partner(attacker, &names_none), OBJECT_INVALID);
    }

    /// What the attacker and the victim hold before the half is handed over.
    #[derive(Clone, Copy)]
    enum Before {
        /// The attacker holds its half of the grab; the victim nothing.
        AttackerHoldsItsHalf,
        /// The same, and the victim holds an effect whose animation ranks at the priority given.
        VictimShows(i32),
        /// The attacker's half is an equipped effect.
        AttackerHalfEquipped,
        /// The attacker holds a grab's half made by another creature through the ability, and one it made through
        /// another ability.
        AttackerHoldsOthers,
        /// The victim holds its half; the attacker nothing.
        VictimHoldsItsHalf,
    }

    /// The ids of the test below: the attacker's half, the victim's half, the effect the victim shows.
    const ATTACKERS: i32 = 10;
    const VICTIMS: i32 = 20;
    const SHOWN: i32 = 30;

    /// Each case: an ogre and its victim some metres apart, what they hold, and one half of the grab handed to its
    /// holder; then whether it stands, whether the other's half still holds, and what the scripts were told (the
    /// refused half's holder hears nothing; the other hears its half's removal). `ApplyEffect` 0x007A0E30, 0x007A0F21
    /// to 0x007A10FA.
    #[test]
    fn what_a_half_handed_over_is_refused_for_and_what_goes_with_it() {
        const NEAR: f32 = 2.0;
        const FAR: f32 = GRAB_REACH + 1.07;
        // (the case, what is held, metres apart, the victim's half is handed (else the attacker's), it stands, the
        //  other's half holds after, the events told)
        let cases = [
            (
                "within reach of its partner and outranked by nothing, the victim's half stands",
                Before::AttackerHoldsItsHalf,
                NEAR,
                true,
                true,
                true,
                vec![EVENT_APPLY],
            ),
            (
                "a victim knocked down (981) is grabbed all the same (989)",
                Before::VictimShows(981),
                NEAR,
                true,
                true,
                true,
                vec![EVENT_APPLY],
            ),
            (
                "a victim showing an effect that ranks as high is not grabbed, and the attacker's half ends",
                Before::VictimShows(989),
                NEAR,
                true,
                false,
                false,
                vec![EVENT_REMOVE],
            ),
            (
                "nor one showing an effect that ranks higher",
                Before::VictimShows(995),
                NEAR,
                true,
                false,
                false,
                vec![EVENT_REMOVE],
            ),
            (
                "a victim farther than the ability's distance and a metre is not grabbed, and its partner's half ends",
                Before::AttackerHoldsItsHalf,
                FAR,
                true,
                false,
                false,
                vec![EVENT_REMOVE],
            ),
            (
                "a metre past the ability's distance is not too far",
                Before::AttackerHoldsItsHalf,
                GRAB_REACH + 0.93,
                true,
                true,
                true,
                vec![EVENT_APPLY],
            ),
            (
                "the rank is asked before the distance: outranked and too far, the attacker's half ends once",
                Before::VictimShows(989),
                FAR,
                true,
                false,
                false,
                vec![EVENT_REMOVE],
            ),
            (
                "the attacker's own half, too far from the victim it names, ends the victim's half",
                Before::VictimHoldsItsHalf,
                FAR,
                false,
                false,
                false,
                vec![EVENT_REMOVE],
            ),
            (
                "the attacker's own half within reach stands, and the victim keeps its half",
                Before::VictimHoldsItsHalf,
                NEAR,
                false,
                true,
                true,
                vec![EVENT_APPLY],
            ),
            (
                "an equipped half is spared by the refusal of the other",
                Before::AttackerHalfEquipped,
                FAR,
                true,
                false,
                true,
                vec![],
            ),
            (
                "only the effects of the refused one's ability by its creator go",
                Before::AttackerHoldsOthers,
                FAR,
                true,
                false,
                true,
                vec![],
            ),
        ];
        for (name, before, apart, to_victim, stands, other_holds, told) in cases {
            let mut w = World::default();
            let ogre = creature(&mut w, Vec3::ZERO);
            let victim = creature(&mut w, Vec3::new(0.0, apart, 0.0));
            let third = creature(&mut w, Vec3::ZERO);
            let attackers_half = effect(ATTACKERS, TYPE_GRABBING, ogre, GRAB, victim);
            let victims_half = effect(VICTIMS, TYPE_GRABBED, ogre, GRAB, victim);
            let (ogre_holds, victim_holds) = match before {
                Before::AttackerHoldsItsHalf => (vec![attackers_half.clone()], vec![]),
                Before::VictimShows(priority) => (
                    vec![attackers_half.clone()],
                    vec![EffectData {
                        priority,
                        ..effect(SHOWN, TYPE_KNOCKDOWN, third, 0, OBJECT_INVALID)
                    }],
                ),
                Before::AttackerHalfEquipped => (
                    vec![EffectData {
                        duration_type: DURATION_EQUIPPED,
                        ..attackers_half.clone()
                    }],
                    vec![],
                ),
                Before::AttackerHoldsOthers => (
                    vec![
                        EffectData {
                            creator: third,
                            ..attackers_half.clone()
                        },
                        EffectData {
                            id: ATTACKERS + 1,
                            ability: OVERWHELM,
                            ..attackers_half.clone()
                        },
                    ],
                    vec![],
                ),
                Before::VictimHoldsItsHalf => (vec![], vec![victims_half.clone()]),
            };
            w.get_mut(ogre).unwrap().effects = ogre_holds.into();
            w.get_mut(victim).unwrap().effects = victim_holds.into();
            let (holder, handed, other, others) = if to_victim {
                (victim, victims_half, ogre, ATTACKERS)
            } else {
                (ogre, attackers_half, victim, VICTIMS)
            };
            let handed_id = handed.id;
            let events = events_told(&mut w, |f| f.hold_effect(holder, handed));
            assert_eq!(holds(&w, holder, handed_id), stands, "{name}: the half handed over");
            assert_eq!(holds(&w, other, others), other_holds, "{name}: the other's half");
            if matches!(before, Before::AttackerHoldsOthers) {
                assert!(holds(&w, ogre, ATTACKERS + 1), "{name}: the other ability's");
            }
            assert_eq!(events, told, "{name}: the scripts");
            let listed = w.get(holder).unwrap().effects.with_invalid();
            assert!(listed.iter().any(|e| e.id == handed_id), "{name}: listed either way");
        }
    }

    /// Each case: a half handed to a victim farther from its attacker than the grab's distance and a metre, which is
    /// never refused for it: `ApplyEffect` 0x007A0E30, the tests at 0x007A0EFB (an engine type goes to its own
    /// step), 0x007A101A (the row's `Distance`), 0x007A1053 and 0x007A105B (the two objects).
    #[test]
    fn what_is_never_too_far() {
        const FAR: f32 = 9.0;
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO);
        let victim = creature(&mut w, Vec3::new(0.0, FAR, 0.0));
        const GONE: u32 = 999;
        let cases = [
            (
                "a half of an ability whose row gives no distance",
                effect(1, TYPE_GRABBED, ogre, NO_DISTANCE, victim),
            ),
            (
                "a half whose partner is no object of the world",
                effect(2, TYPE_GRABBED, GONE, GRAB, victim),
            ),
            (
                "an effect of an ability with no sync row",
                effect(3, TYPE_GRABBED, ogre, NOT_SYNC, victim),
            ),
            (
                "an effect of one of the engine's own types, whatever its ability and animation",
                EffectData {
                    kind: crate::game::effects::animation::TYPE_PARALYZE,
                    ..effect(4, TYPE_GRABBED, ogre, GRAB, victim)
                },
            ),
        ];
        // Each is handed to a victim that holds nothing: a half that stands would outrank the next.
        let empty = |w: &mut World| w.get_mut(victim).unwrap().effects = Vec::new().into();
        for (name, handed) in cases {
            let id = handed.id;
            empty(&mut w);
            events_told(&mut w, |f| f.hold_effect(victim, handed));
            assert!(holds(&w, victim, id), "{name}");
        }
        // Without the tables no effect is known as a sync effect, and none is refused.
        empty(&mut w);
        Functions::new(&mut w).hold_effect(victim, effect(5, TYPE_GRABBED, ogre, GRAB, victim));
        assert!(holds(&w, victim, 5));
    }

    /// What stands in the way of a start.
    #[derive(Clone, Copy)]
    enum Holder {
        Idle,
        /// It lists an effect whose animation ranks at the priority given.
        Shows(i32),
        /// It lists a death-duration effect, which ranks 999 whatever priority it stores.
        ShowsADeath,
        /// It lists an effect that stores a priority and has no animation: it ranks 0 and is no top.
        ListsOneThatDoesNotRank,
        /// It has the command of the type under way, and a deathblow queued behind it.
        CarriesOut(i32),
        /// It has a deathblow queued and no command begun.
        DeathblowQueued,
        /// It is no object of the world.
        Missing,
    }

    /// Each case: a victim's half of the grab (it ranks 989) that stands, and its holder; then whether the holder's
    /// part of the pair's animation is started at the apply (the clip is marked taken).
    /// `EffectsHolder::TryStartEffectAnimation` 0x0079F180 with `CCObject::IsNotDeathblowing` 0x006953C0, and the
    /// notify byte read at 0x007A12AE.
    #[test]
    fn when_a_half_that_stands_is_started_at_once() {
        // (the case, the holder, the half's ability, the holder's scripts hear of the apply, it is started)
        let cases = [
            ("on an idle holder", Holder::Idle, GRAB, true, true),
            (
                "not while the holder's effects are applied again quietly",
                Holder::Idle,
                GRAB,
                false,
                false,
            ),
            (
                "not for an effect that is not sync",
                Holder::Idle,
                NOT_SYNC,
                true,
                false,
            ),
            (
                "not for a holder that is no object of the world",
                Holder::Missing,
                GRAB,
                true,
                false,
            ),
            (
                "not under an effect that ranks higher",
                Holder::Shows(990),
                GRAB,
                true,
                false,
            ),
            (
                "under one that ranks the same it is (the refusal has turned such a half away before)",
                Holder::Shows(989),
                GRAB,
                true,
                true,
            ),
            ("under one that ranks lower", Holder::Shows(981), GRAB, true, true),
            ("not under a death", Holder::ShowsADeath, GRAB, true, false),
            (
                "an effect that does not rank is no top, whatever priority it stores",
                Holder::ListsOneThatDoesNotRank,
                GRAB,
                true,
                true,
            ),
            (
                "not while the holder carries out a deathblow",
                Holder::CarriesOut(DEATHBLOW),
                GRAB,
                true,
                false,
            ),
            (
                "a deathblow queued and not begun does not hold it back",
                Holder::DeathblowQueued,
                GRAB,
                true,
                true,
            ),
            (
                "nor does another command under way, a deathblow queued behind it",
                Holder::CarriesOut(ATTACK),
                GRAB,
                true,
                true,
            ),
            ("nor a wait", Holder::CarriesOut(WAIT), GRAB, true, true),
        ];
        for (name, state, ability, told, started) in cases {
            let mut w = World::default();
            let ogre = creature(&mut w, Vec3::ZERO);
            let victim = creature(&mut w, Vec3::ZERO);
            let mut holder = victim;
            let shown = |priority: i32, animation: i32| EffectData {
                priority,
                animation,
                ..effect(SHOWN, TYPE_KNOCKDOWN, ogre, 0, OBJECT_INVALID)
            };
            let o = w.get_mut(victim).unwrap();
            match state {
                Holder::Idle => {}
                Holder::Shows(priority) => o.effects.push(shown(priority, 148)),
                Holder::ShowsADeath => o.effects.push(EffectData {
                    duration_type: DURATION_DEATH,
                    ..shown(0, 148)
                }),
                Holder::ListsOneThatDoesNotRank => o.effects.push(shown(995, 0)),
                Holder::CarriesOut(kind) => {
                    o.current = Some(command(kind));
                    o.commands.push_back(command(DEATHBLOW));
                }
                Holder::DeathblowQueued => o.commands.push_back(command(DEATHBLOW)),
                Holder::Missing => holder = 999,
            }
            let mut half = effect(VICTIMS, TYPE_GRABBED, ogre, ability, victim);
            let mut f = Functions::new(&mut w);
            f.data = Some(&ROWS);
            let notify = if told { Notify::Told } else { Notify::Quiet };
            start(&mut f, holder, &mut half, notify);
            assert_eq!(half.took(Taken::Clip), started, "{name}");
        }
    }

    /// A half that ranks with a death (999) is started under a death: the top must rank strictly higher to hold a
    /// start back (the signed compare at 0x0079F1B6).
    #[test]
    fn a_half_that_ranks_with_the_death_is_started_under_one() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO);
        let victim = creature(&mut w, Vec3::ZERO);
        w.get_mut(victim).unwrap().effects.push(EffectData {
            duration_type: DURATION_DEATH,
            ..effect(SHOWN, TYPE_KNOCKDOWN, ogre, 0, OBJECT_INVALID)
        });
        let mut half = EffectData {
            priority: crate::game::effects::animation::DEATH_PRIORITY,
            ..effect(VICTIMS, TYPE_GRABBED, ogre, GRAB, victim)
        };
        let mut f = Functions::new(&mut w);
        f.data = Some(&ROWS);
        start(&mut f, victim, &mut half, Notify::Told);
        assert!(half.took(Taken::Clip));
    }

    /// Who made the half that is started.
    #[derive(Clone, Copy)]
    enum Maker {
        /// Another creature, whose appearance row is the one given.
        Creature(i32),
        /// The holder itself, whose appearance names a tree.
        Holder,
        /// A placeable whose appearance row names a tree.
        Placeable,
    }

    /// Each case: a sync effect started on a creature; then what the start took of it (clip, tree, controller) and
    /// whether the creature is out of the other creatures' way. `CCCreature::SEffectsHolder_OnSyncEffectApplied`
    /// 0x006B9170.
    #[test]
    fn what_a_start_takes_of_its_holder() {
        // (the case, who made it, its engine integer 0, its engine integer 3, taken: clip, tree, controller)
        let cases = [
            (
                "the clip, and the tree of an attacker that names one",
                Maker::Creature(TREE_APPEARANCE),
                0,
                0,
                (true, true, false),
            ),
            (
                "no tree of an attacker whose appearance names an empty one",
                Maker::Creature(EMPTY_TREE_APPEARANCE),
                0,
                0,
                (true, false, false),
            ),
            (
                "no tree of an attacker whose appearance has no row",
                Maker::Creature(0),
                0,
                0,
                (true, false, false),
            ),
            (
                "no tree for the half its holder made itself",
                Maker::Holder,
                0,
                0,
                (true, false, false),
            ),
            (
                "no tree of a maker that is no creature",
                Maker::Placeable,
                0,
                0,
                (true, false, false),
            ),
            (
                "the controller too, where the effect asks it (its engine integer 0 is 1)",
                Maker::Creature(TREE_APPEARANCE),
                UNCOLLIDE,
                0,
                (true, true, true),
            ),
            (
                "not the controller for any other value",
                Maker::Creature(0),
                2,
                0,
                (true, false, false),
            ),
            (
                "the clip of an effect that asks not to be placed as well",
                Maker::Creature(0),
                0,
                1,
                (true, false, false),
            ),
            (
                "and of one its holder made that asks not to be placed",
                Maker::Holder,
                UNCOLLIDE,
                1,
                (true, false, true),
            ),
        ];
        for (name, maker, int0, int3, expected) in cases {
            let mut w = World::default();
            let holder = creature(&mut w, Vec3::ZERO);
            w.get_mut(holder).unwrap().appearance = TREE_APPEARANCE;
            let other = creature(&mut w, Vec3::ZERO);
            let creator = match maker {
                Maker::Creature(appearance) => {
                    w.get_mut(other).unwrap().appearance = appearance;
                    other
                }
                Maker::Holder => holder,
                Maker::Placeable => {
                    let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
                    w.get_mut(door).unwrap().appearance = TREE_APPEARANCE;
                    door
                }
            };
            w.get_mut(holder).unwrap().creature.root_motion.run_without_clip();
            w.get_mut(other).unwrap().creature.root_motion.run_without_clip();
            let before = w.get(holder).unwrap().state.clone();
            let mut half = EffectData {
                engine: Arguments {
                    ints: vec![int0, 0, 0, int3],
                    ..Default::default()
                },
                ..effect(VICTIMS, TYPE_GRABBED, creator, GRAB, other)
            };
            let mut f = Functions::new(&mut w);
            f.data = Some(&ROWS);
            start(&mut f, holder, &mut half, Notify::Told);
            assert_eq!(taken(&half), expected, "{name}");
            if expected.2 {
                assert_eq!(controller_counts(&w, holder), Some(0), "{name}: no sweep meets it");
                assert!(
                    placed_by_root_motion(&w, holder),
                    "{name}: placed by its root motion alone"
                );
            } else {
                assert_eq!(w.get(holder).unwrap().state, before, "{name}: left among the others");
            }
            // Whatever the effect, the holder's root motion stops easing first: its lunge is over and the host is
            // asked the same, of the holder alone (0x006B9229 to 0x006B9237).
            assert!(
                !w.get(holder).unwrap().creature.root_motion.is_lunging(),
                "{name}: the lunge"
            );
            assert!(
                w.get(other).unwrap().creature.root_motion.is_lunging(),
                "{name}: only the holder's"
            );
            assert_eq!(w.sync_requests, [SyncRequest::ClearRootMotionFlags(holder)], "{name}");
        }
    }

    /// A holder that is no creature has a slot that does nothing (`SEffectsHolder`'s own slot 0x70): nothing is
    /// taken of it.
    #[test]
    fn nothing_is_taken_of_a_holder_that_is_no_creature() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::ZERO);
        w.get_mut(ogre).unwrap().appearance = TREE_APPEARANCE;
        let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
        let mut half = effect(VICTIMS, TYPE_GRABBED, ogre, GRAB, door);
        let mut f = Functions::new(&mut w);
        f.data = Some(&ROWS);
        start(&mut f, door, &mut half, Notify::Told);
        assert_eq!(taken(&half), (false, false, false));
        assert!(w.sync_requests.is_empty());
    }

    /// Each case: a start of a sync effect on a creature whose record holds a dwarf offset; then the offset after.
    /// Only the half its holder made, and only one that asks not to be placed, sets it here: back to 1.0, then the
    /// table's value against a dwarf (`OnSyncEffectApplied` 0x006B9267 to 0x006B9291; a placed clip's record sets it
    /// as the clip begins).
    #[test]
    fn which_start_sets_the_makers_dwarf_offset() {
        // (the case, the holder made it, its engine integer 3, the partner is a dwarf, the offset after)
        let cases = [
            (
                "its maker's, against a partner that is no dwarf: 1.0",
                true,
                1,
                false,
                1.0,
            ),
            (
                "its maker's, against a dwarf: the table's",
                true,
                1,
                true,
                GRAB_DWARF_OFFSET,
            ),
            ("not the other half's holder's", false, 1, true, HELD_OFFSET),
            ("not for an effect that is placed", true, 0, true, HELD_OFFSET),
        ];
        for (name, made_by_holder, int3, dwarf, after) in cases {
            let mut w = World::default();
            let holder = creature(&mut w, Vec3::ZERO);
            let other = creature(&mut w, Vec3::ZERO);
            if dwarf {
                w.get_mut(other).unwrap().appearance = DWARF_APPEARANCE;
            }
            w.sync_align_mut(holder).set_dwarf_offset(HELD_OFFSET);
            let mut half = EffectData {
                engine: Arguments {
                    ints: vec![0, 0, 0, int3],
                    ..Default::default()
                },
                ..effect(
                    1,
                    TYPE_GRABBING,
                    if made_by_holder { holder } else { other },
                    GRAB,
                    other,
                )
            };
            let mut f = Functions::new(&mut w);
            f.data = Some(&ROWS);
            start(&mut f, holder, &mut half, Notify::Told);
            let offset = w.sync_align(holder).and_then(|s| s.record()).map(|r| r.dwarf_offset);
            assert_eq!(offset, Some(after), "{name}");
        }
    }

    /// The holder's root motion is asked to stop easing before the effect's clip is played (0x006B9229 before
    /// 0x006B9251): a host that begins the clip before it has carried the request out drops it, so it never reaches
    /// the clip's placement; another creature's request and the holder's other requests stand.
    #[test]
    fn a_host_that_begins_the_clip_first_drops_the_request_to_stop_easing() {
        let mut w = World::default();
        let holder = creature(&mut w, Vec3::ZERO);
        let other = creature(&mut w, Vec3::ZERO);
        let mut f = Functions::new(&mut w);
        f.data = Some(&ROWS);
        start(
            &mut f,
            holder,
            &mut effect(1, TYPE_GRABBED, other, GRAB, holder),
            Notify::Told,
        );
        start(
            &mut f,
            other,
            &mut effect(2, TYPE_GRABBING, other, GRAB, holder),
            Notify::Told,
        );
        w.sync_requests.push(SyncRequest::RebaseRootMotion(holder));
        w.root_motion_replaced(holder);
        assert_eq!(
            w.sync_requests,
            [
                SyncRequest::ClearRootMotionFlags(other),
                SyncRequest::RebaseRootMotion(holder)
            ]
        );
    }

    /// Who made the effect that is released.
    #[derive(Clone, Copy)]
    enum Lender {
        /// A creature whose appearance row is the one given.
        Creature(i32),
        Placeable,
        /// No object of the world any more.
        Gone,
    }

    /// Each case: an effect with the marks given (clip, tree, controller) released on a creature that is out of the
    /// others' way and bound to a partner; then what the host is left to do, the marks after, and whether the
    /// creature is back among the others and still bound. `CCCreature::SEffectsHolder_OnSyncEffectRemoved`
    /// 0x006B9330.
    #[test]
    fn what_a_release_gives_back() {
        // (the case, who made it, the marks before, the host's part (the tree, the pause), the marks after, the
        //  controller is back, the pair is let go)
        let cases = [
            (
                "nothing where nothing is marked taken",
                Lender::Creature(TREE_APPEARANCE),
                [0, 0, 0],
                None,
                [0, 0, 0],
                false,
                false,
            ),
            (
                "the tree: taken off by the name its lender has",
                Lender::Creature(TREE_APPEARANCE),
                [0, 1, 0],
                Some((Some("sync_tree"), false)),
                [0, 0, 0],
                false,
                false,
            ),
            (
                "the tree of a lender that names none now: only the mark is cleared",
                Lender::Creature(EMPTY_TREE_APPEARANCE),
                [0, 1, 0],
                None,
                [0, 0, 0],
                false,
                false,
            ),
            (
                "the tree of a lender that is no creature: only the mark",
                Lender::Placeable,
                [0, 1, 0],
                None,
                [0, 0, 0],
                false,
                false,
            ),
            (
                "the tree of a lender that is gone: only the mark",
                Lender::Gone,
                [0, 1, 0],
                None,
                [0, 0, 0],
                false,
                false,
            ),
            (
                "the controller: counted in again, the manual placement ended, nothing for the host",
                Lender::Gone,
                [0, 0, 1],
                None,
                [0, 0, 0],
                true,
                false,
            ),
            (
                "the clip: the pause played in its place, which lets go of the pair",
                Lender::Gone,
                [1, 0, 0],
                Some((None, true)),
                [0, 0, 0],
                false,
                true,
            ),
            (
                "all three: the tree, then the controller, then the pause, one entry for the host",
                Lender::Creature(TREE_APPEARANCE),
                [1, 1, 1],
                Some((Some("sync_tree"), true)),
                [0, 0, 0],
                true,
                true,
            ),
            (
                "a mark that is not 1 is no taking (the engine writes 0 and 1): left as it is",
                Lender::Creature(TREE_APPEARANCE),
                [2, 2, 2],
                None,
                [2, 2, 2],
                false,
                false,
            ),
        ];
        for (name, lender, marks, host, marks_after, controller_back, let_go) in cases {
            let mut w = World::default();
            let holder = creature(&mut w, Vec3::ZERO);
            let partner = creature(&mut w, Vec3::ZERO);
            set_controller_interaction_count(&mut w, holder, 0);
            w.get_mut(holder).unwrap().state.insert(MANUAL_PLACEMENT, 1);
            let record = w.sync_align_mut(holder).record_mut();
            record.creature = Some(partner);
            record.a = Some(1);
            record.b = Some(2);
            sync_align::set_rate(&mut w, holder, 0.5);
            let creator = match lender {
                Lender::Creature(appearance) => {
                    w.get_mut(partner).unwrap().appearance = appearance;
                    partner
                }
                Lender::Placeable => {
                    let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
                    w.get_mut(door).unwrap().appearance = TREE_APPEARANCE;
                    door
                }
                Lender::Gone => 999,
            };
            let mut e = EffectData {
                engine: crate::game::effects::Arguments {
                    flags: marks.to_vec(),
                    ..crate::game::effects::Arguments::default()
                },
                ..effect(VICTIMS, TYPE_GRABBED, creator, GRAB, holder)
            };
            release(&mut w, Some(&ROWS), holder, &mut e);
            let expected: Vec<Released> = host
                .into_iter()
                .map(|(tree, pause): (Option<&str>, bool)| Released {
                    holder,
                    tree: tree.map(str::to_owned),
                    pause,
                })
                .collect();
            assert_eq!(w.sync_effects_removed, expected, "{name}: the host's part");
            assert_eq!(e.engine.flags, marks_after, "{name}: the marks");
            assert_eq!(
                controller_counts(&w, holder),
                Some(i32::from(controller_back)),
                "{name}: the controller"
            );
            assert_eq!(
                placed_by_root_motion(&w, holder),
                !controller_back,
                "{name}: the placement"
            );
            assert_eq!(w.sync_rate_runs(holder), !let_go, "{name}: the pair");
        }
    }

    /// A holder that is no creature has a slot that does nothing (`SEffectsHolder`'s own slot 0x74): its effect's
    /// marks stay.
    #[test]
    fn nothing_is_given_back_to_a_holder_that_is_no_creature() {
        let mut w = World::default();
        let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
        let mut e = EffectData {
            engine: crate::game::effects::Arguments {
                flags: vec![1, 0, 1],
                ..crate::game::effects::Arguments::default()
            },
            ..effect(1, TYPE_GRABBED, door, GRAB, door)
        };
        release(&mut w, Some(&ROWS), door, &mut e);
        assert_eq!(e.engine.flags, [1, 0, 1]);
        assert!(w.sync_effects_removed.is_empty());
    }

    /// A creature out of the others' way holding one effect of the type, its clip and its controller marked taken.
    fn holder_of_a_started_effect(w: &mut World, kind: i32) -> u32 {
        let holder = creature(w, Vec3::ZERO);
        set_controller_interaction_count(w, holder, 0);
        w.get_mut(holder).unwrap().state.insert(MANUAL_PLACEMENT, 1);
        let e = EffectData {
            engine: crate::game::effects::Arguments {
                flags: vec![1, 0, 1],
                ..crate::game::effects::Arguments::default()
            },
            ..effect(VICTIMS, kind, holder, 0, holder)
        };
        w.get_mut(holder).unwrap().effects.push(e);
        holder
    }

    /// The removal of an effect of a scripted type gives back what its start took, on a holder whose scripts are not
    /// told as well (`RemoveEffect` 0x007A08E0 calls the holder's slot 0x74 at 0x007A0983, after the event's place);
    /// the removal of an engine type returns before it (0x007A096A).
    #[test]
    fn only_the_removal_of_a_scripted_type_gives_back() {
        let mut w = World::default();
        let holder = holder_of_a_started_effect(&mut w, TYPE_GRABBED);
        Functions::new(&mut w).end_effect(holder, VICTIMS, Notify::Quiet);
        assert_eq!(
            w.sync_effects_removed,
            [Released {
                holder,
                tree: None,
                pause: true,
            }]
        );
        assert_eq!(controller_counts(&w, holder), Some(1));

        let mut w = World::default();
        let holder = holder_of_a_started_effect(&mut w, TYPE_VISUAL_EFFECT);
        Functions::new(&mut w).end_effect(holder, VICTIMS, Notify::Quiet);
        assert!(w.sync_effects_removed.is_empty());
        assert_eq!(controller_counts(&w, holder), Some(0));
    }

    /// A holder that is suspended has every removal run on effects that stay listed (`RemoveAllEffects` 0x007A1710):
    /// what is given back is cleared on the listed effect, so a second suspension gives nothing back twice.
    #[test]
    fn a_suspended_holders_effect_is_left_owing_nothing() {
        let mut w = World::default();
        let holder = holder_of_a_started_effect(&mut w, TYPE_GRABBED);
        Functions::new(&mut w).remove_all_effects_keep(holder);
        assert_eq!(taken(&w.get(holder).unwrap().effects[0]), (false, false, false));
        assert_eq!(w.sync_effects_removed.len(), 1);
        w.sync_effects_removed.clear();
        Functions::new(&mut w).remove_all_effects_keep(holder);
        assert!(w.sync_effects_removed.is_empty());
    }

    /// Each case: a creature out of the others' way holds a half whose start took all three, and the command that
    /// shows it comes to it; then what the half's removal still gives back. `CSSubActionHandler::ExecuteEffect`
    /// 0x007AAC10 at 0x007AB169, 0x007AB252 and 0x007AB2C7, then `OnSyncEffectRemoved` 0x006B9330.
    #[test]
    fn what_the_removal_owes_after_the_command_took_over() {
        // (the case, the effect's animation loops, the removal plays the pause and gives the controller back)
        let cases = [
            (
                "a clip played once: the command took all three, and the removal owes nothing",
                false,
                false,
            ),
            (
                "a looping clip: the command took the tree alone; the removal plays the pause and gives the controller back",
                true,
                true,
            ),
        ];
        for (name, looping, owed) in cases {
            let mut w = World::default();
            let holder = holder_of_a_started_effect(&mut w, TYPE_GRABBED);
            let ogre = creature(&mut w, Vec3::ZERO);
            w.get_mut(ogre).unwrap().appearance = TREE_APPEARANCE;
            let half = &mut w.get_mut(holder).unwrap().effects.list[0];
            half.creator = ogre;
            half.engine.flags = vec![1, 1, 1];
            taken_over_by_its_command(&mut w, holder, TYPE_GRABBED, looping);
            assert!(!w.get(holder).unwrap().effects[0].took(Taken::Tree), "{name}: the tree");
            let mut f = Functions::new(&mut w);
            f.data = Some(&ROWS);
            f.end_effect(holder, VICTIMS, Notify::Quiet);
            let expected: Vec<Released> = owed
                .then_some(Released {
                    holder,
                    tree: None,
                    pause: true,
                })
                .into_iter()
                .collect();
            assert_eq!(w.sync_effects_removed, expected, "{name}: the host's part");
            assert_eq!(
                controller_counts(&w, holder),
                Some(i32::from(owed)),
                "{name}: the controller"
            );
        }
    }

    /// Each case: the effects a creature holds as it is moved by something other than its pair; then the ids it
    /// still holds valid (an ended one stays listed, invalid, until the creature's update).
    /// `EffectsHolder::RemoveSyncEffects` 0x007A0DC0.
    #[test]
    fn which_effects_a_holder_moved_elsewhere_loses() {
        let half = |id: i32, ability: i32, duration_type: i32| EffectData {
            duration_type,
            ..effect(id, TYPE_GRABBED, 1, ability, 2)
        };
        let death = |id: i32, script_int_0: i32| EffectData {
            id,
            kind: TYPE_DEATH,
            duration_type: DURATION_TEMPORARY,
            script: crate::game::effects::Arguments {
                ints: vec![script_int_0],
                ..crate::game::effects::Arguments::default()
            },
            ..EffectData::default()
        };
        // (the case, the effects held, the ids kept)
        let cases = [
            (
                "every sync effect goes, temporary or permanent",
                vec![half(1, GRAB, DURATION_TEMPORARY), half(2, GRAB, DURATION_PERMANENT)],
                vec![],
            ),
            (
                "an effect that is not sync stays",
                vec![half(1, NOT_SYNC, DURATION_TEMPORARY), half(2, GRAB, DURATION_TEMPORARY)],
                vec![1],
            ),
            (
                "a sync effect of the death's, an innate or an equipped duration is spared",
                vec![
                    half(1, GRAB, DURATION_DEATH),
                    half(2, GRAB, DURATION_INNATE),
                    half(3, GRAB, DURATION_EQUIPPED),
                    half(4, GRAB, DURATION_TEMPORARY),
                ],
                vec![1, 2, 3],
            ),
            (
                "a sync death that is not of the death's duration goes; a death that is not sync stays",
                vec![death(1, 1), death(2, 0)],
                vec![2],
            ),
        ];
        for (name, held, kept) in cases {
            let mut w = World::default();
            let c = creature(&mut w, Vec3::ZERO);
            w.get_mut(c).unwrap().effects = held.into();
            let mut f = Functions::new(&mut w);
            f.data = Some(&ROWS);
            f.remove_sync_effects(c);
            let valid: Vec<i32> = w.get(c).unwrap().effects.valid().map(|e| e.id).collect();
            assert_eq!(valid, kept, "{name}");
        }
    }
}
