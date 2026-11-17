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
        return e.ints.first().copied().unwrap_or(0) > 0;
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
        e.objects.get(1).copied().unwrap_or(OBJECT_INVALID)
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
        self.marks.get(what as usize) == Some(&1)
    }

    fn take(&mut self, what: Taken) {
        put(&mut self.marks, what as usize, 0, 1);
    }

    fn give_back(&mut self, what: Taken) {
        put(&mut self.marks, what as usize, 0, 0);
    }
}

/// Starts the holder's part of the shared animation for a sync effect that stands: step 3 of the module's head (the
/// end of `ApplyEffect` 0x007A0E30, from 0x007A12A0). `events` is the holder's notify byte (+4, read at 0x007A12AE):
/// off, while the holder's effects are applied again quietly, nothing is started.
pub(super) fn start(f: &mut Functions<'_>, holder: u32, e: &mut EffectData, events: bool) {
    let Some(data) = f.data else { return };
    if may_start(f.world, data, holder, e) && events {
        take_holder(f.world, data, holder, e);
    }
}

/// Whether a sync effect's animation may be started on its holder at the apply
/// (`EffectsHolder::TryStartEffectAnimation` 0x0079F180): not for a holder that is no object of the world (its list
/// asked at 0x0079F193), not under a top effect that ranks strictly higher (the signed compare at 0x0079F1B6; here an
/// equal one passes, where the refusal of step 2 counts it), not for an effect that is not sync, and not while the
/// holder carries out a deathblow (the holder's slot 0x68, the tail jump at 0x0079F1D0).
pub(super) fn may_start(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> bool {
    let Some(o) = world.get(holder) else { return false };
    if top_animation_effect(o).is_some_and(|top| animation_priority(top) > animation_priority(e)) {
        return false;
    }
    is_sync(data, e) && !is_deathblowing(world, holder)
}

/// Whether the object is carrying out a deathblow (`CCObject::IsNotDeathblowing` 0x006953C0, which answers the
/// reverse): the command it has under way is the deathblow's (`GetCurrentCommandType` 0x0073C600 compared with 0x26
/// at 0x006953C8). One queued and not begun does not count, nor does an object with no command.
pub(super) fn is_deathblowing(world: &World, object: u32) -> bool {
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
pub(super) fn take_holder(world: &mut World, data: &dyn Data, holder: u32, e: &mut EffectData) {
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
        o.creature.lunging = false;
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
    if e.marks.get(Taken::Clip as usize).is_some_and(|&mark| mark != 0) {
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
    use crate::game::sync::{TYPE_GRABBED, TYPE_GRABBING, TYPE_OVERWHELMED, TYPE_OVERWHELMING};
    use crate::math::Vec3;

    /// effects.gda (m2da 136).
    const TABLE_EFFECTS: i32 = 136;
    /// EFFECT_TYPE_PARALYZE, a native type.
    const TYPE_PARALYZE: i32 = 8;

    /// effects.gda's rows for the sync effects: each effect type's `Priority` and `Animation`.
    const ROWS_INTS: &[(i32, &str, i32, i32)] = &[
        (TABLE_EFFECTS, "Priority", TYPE_GRABBED, 989),
        (TABLE_EFFECTS, "Priority", TYPE_GRABBING, 990),
        (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMED, 10),
        (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMING, 10),
        (TABLE_EFFECTS, "Priority", 1014, 981),
        (TABLE_EFFECTS, "Animation", TYPE_GRABBED, 2012),
        (TABLE_EFFECTS, "Animation", TYPE_GRABBING, 2009),
        (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMED, 2055),
        (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMING, 2019),
        (TABLE_EFFECTS, "Animation", 1014, 148),
    ];

    /// [`ROWS_INTS`] and syncabilityanimations.gda's ogre grab and giant spider's overwhelm.
    const ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: ROWS_INTS,
        floats: &[
            (TABLE_SYNC_ABILITIES, "Percentage", 90036, 0.001),
            (TABLE_SYNC_ABILITIES, "Distance", 90036, 2.33),
            (TABLE_SYNC_ABILITIES, "Percentage", 90133, 0.1),
            (TABLE_SYNC_ABILITIES, "Distance", 90133, 2.1),
        ],
        ..crate::test_support::Tables::NONE
    };

    fn creature(world: &mut World, at: Vec3, facing: f32) -> u32 {
        let id = world.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, at);
        world.get_mut(id).unwrap().set_facing(facing);
        id
    }

    /// An effect as made (0x00A650C0): its animation (+0x34) and priority (+0x38) from effects.gda's row for its type.
    fn effect(kind: i32, creator: u32, ability: i32, victim: u32) -> EffectData {
        EffectData {
            kind,
            creator,
            ability,
            animation: ROWS.m2da_int(TABLE_EFFECTS, "Animation", kind, "").unwrap_or(0),
            priority: ROWS.m2da_int(TABLE_EFFECTS, "Priority", kind, "").unwrap_or(0),
            objects: vec![OBJECT_INVALID, victim],
            ..EffectData::default()
        }
    }

    #[test]
    fn grabs_and_overwhelms_are_sync_by_their_rows() {
        let e = effect(TYPE_GRABBING, 1, 90036, 2);
        assert!(is_sync(&ROWS, &e));
        assert_eq!(animation_priority(&e), 990);
        // The ability makes it: a knockdown of no ability is none, one of the grab's would be.
        assert!(!is_sync(&ROWS, &effect(1014, 1, 0, 2)));
        assert!(is_sync(&ROWS, &effect(1014, 1, 90036, 2)));
        // An ability with no row.
        assert!(!is_sync(&ROWS, &effect(TYPE_GRABBING, 1, 90037, 2)));
        // The partner: object 1 for the maker, the creator for the other.
        assert_eq!(partner(1, &e), 2);
        assert_eq!(partner(2, &effect(TYPE_GRABBED, 1, 90036, 2)), 1);
    }

    #[test]
    fn the_apply_refuses_a_sync_effect_shown_over_or_out_of_reach() {
        let mut w = World::default();
        let ogre = creature(&mut w, Vec3::new(0.0, 0.0, 0.0), 0.0);
        let hero = creature(&mut w, Vec3::new(0.0, 2.0, 0.0), 180.0);
        let grabbed = effect(TYPE_GRABBED, ogre, 90036, hero);
        assert_eq!(refusal(&w, &ROWS, hero, &grabbed), None);
        // Knocked down (981) she can still be grabbed (989); an overwhelm (10) is refused.
        w.get_mut(hero)
            .unwrap()
            .effects
            .push(effect(1014, ogre, 0, OBJECT_INVALID));
        assert_eq!(refusal(&w, &ROWS, hero, &grabbed), None);
        assert!(refusal(&w, &ROWS, hero, &effect(TYPE_OVERWHELMED, ogre, 90133, hero)).is_some());
        // Farther than Distance and a metre (3.33 m) from the ogre.
        w.get_mut(hero).unwrap().effects.clear();
        w.get_mut(hero).unwrap().position = Vec3::new(0.0, 3.4, 0.0);
        assert!(refusal(&w, &ROWS, hero, &grabbed).is_some());
        // A native type is never the sync rules'.
        assert_eq!(
            refusal(&w, &ROWS, hero, &effect(TYPE_PARALYZE, ogre, 90036, hero)),
            None
        );
    }
}
