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
//! (a [`Released`] each, told to it). Which effect is the other half is held nowhere: it is found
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
//! 6. **Broken off** ([`remove_sync_effects`]): a holder that is deactivated, set down elsewhere or made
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
use super::{EffectData, TYPE_DEATH};
use crate::animation::sync_align::{self, SyncRequest};
use crate::game::Game;
use crate::game::data_arrays::{Flag, Int};
use crate::game::effects::life::Notify;
use crate::game::sync::TABLE_SYNC_ABILITIES;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::resources::SyncRequests;
use crate::world::state::object::ObjectType;

/// What the apply allows beyond the ability's `Distance` before it refuses a sync effect: a metre (the double 1.0 at
/// 0x00ADE218, added at 0x007A1083).
const DISTANCE_SLACK: f32 = 1.0;
/// The engine integer by which an effect asks that its holder be taken out of the other creatures' way
/// (`GetInteger(0)` at 0x006B92CF), and the value that asks it (`CMP EAX, 0x1` at 0x006B92D4).
const UNCOLLIDE_INT: Int = Int::at(0);
const UNCOLLIDE: i32 = 1;

/// Whether an effect is a sync effect (`CGameEffect::IsSync` 0x00A653D0): a death by its script integer 0 above 0 (a
/// deathblow's sync death); any other with an ability, an animation priority above 0 and an animation, whose ability
/// has a row in the sync abilities' table with `Percentage` above 0 (the column's hash 0x414A699C).
pub(crate) fn is_sync(data: &dyn Data, e: &EffectData) -> bool {
    if e.kind == TYPE_DEATH {
        return e.script.get(super::death::DEATH_ROW) > 0;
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
        e.script.objects().get(1).copied().unwrap_or(OBJECT_INVALID)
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
            Self::Outranked => e.creator,
            Self::PartnerTooFar => partner(holder, e),
        }
    }

    /// The refusal in the log's words.
    fn reason(self) -> &'static str {
        match self {
            Self::Outranked => "its holder shows an effect as strong",
            Self::PartnerTooFar => "its holder is too far from its partner",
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
    let top = world.effects(holder).and_then(top_animation_effect);
    if top.is_some_and(|top| animation_priority(top) >= animation_priority(e)) {
        return Some(Refusal::Outranked);
    }
    let reach = data.m2da_float(TABLE_SYNC_ABILITIES, "Distance", e.ability, "")?;
    let (a, b) = (world.place(holder)?, world.place(partner(holder, e))?);
    (a.position.distance(b.position) > reach + DISTANCE_SLACK).then_some(Refusal::PartnerTooFar)
}

/// Whether the effect being applied is a sync effect that cannot play on its holder, with what that ends: step 2 of
/// the module's head (`ApplyEffect` 0x007A0E30, from 0x007A0F21 to 0x007A10FA). The caller marks the effect invalid.
/// The other half goes by the removal any script's is (`RemoveMatchingEffects` 0x007A0C90 with the matchers
/// `AbilityIs` and `CreatorIs`, at 0x007A0FCC and 0x007A10E4): each valid effect of the ability by the effect's
/// creator on the other creature is ended, its holder's script told, and an equipped, innate or death one spared.
/// Without the tables nothing is sync, and nothing is refused.
pub(super) fn refused(game: &mut Game<'_>, holder: u32, e: &EffectData) -> bool {
    let data = game.tables;
    if !data.has_install() {
        return false;
    }
    let Some(why) = refusal(game.world, data, holder, e) else {
        return false;
    };
    game.note(format!(
        "effect {} of ability {} on {holder} refused: {}",
        e.kind,
        e.ability,
        why.reason()
    ));
    let (creator, ability) = (e.creator, e.ability);
    super::life::remove_effects_where(game, why.other_half_on(holder, e), |x| {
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

impl Taken {
    /// Its engine flag, at the index its variant has.
    fn mark(self) -> Flag {
        Flag::at(self as usize)
    }
}

impl EffectData {
    /// Whether the effect's start took this of its holder and it has not been given back (the flag is 1, as the
    /// release asks it: 0x006B9373, 0x006B93E9, 0x006B941A).
    pub fn took(&self, what: Taken) -> bool {
        self.engine.get(what.mark()) == 1
    }

    fn take(&mut self, what: Taken) {
        self.engine.set(what.mark(), 1);
    }

    fn give_back(&mut self, what: Taken) {
        self.engine.set(what.mark(), 0);
    }
}

/// Starts the holder's part of the shared animation for a sync effect that stands: step 3 of the module's head (the
/// end of `ApplyEffect` 0x007A0E30, from 0x007A12A0). `events` is the holder's notify byte (+4, read at 0x007A12AE):
/// off, while the holder's effects are applied again quietly, nothing is started.
pub(super) fn start(world: &mut World, tables: &dyn Data, holder: u32, e: &mut EffectData, notify: Notify) {
    if notify == Notify::Told && tables.has_install() && may_start(world, tables, holder, e) {
        take_holder(world, tables, holder, e);
    }
}

/// Whether a sync effect's animation may be started on its holder at the apply
/// (`EffectsHolder::TryStartEffectAnimation` 0x0079F180): not for a holder that is no object of the world (its list
/// asked at 0x0079F193), not under a top effect that ranks strictly higher (the signed compare at 0x0079F1B6; here an
/// equal one passes, where the refusal of step 2 counts it), not for an effect that is not sync, and not while the
/// holder carries out a deathblow (the holder's slot 0x68, the tail jump at 0x0079F1D0).
fn may_start(world: &World, data: &dyn Data, holder: u32, e: &EffectData) -> bool {
    let Some(listed) = world.effects(holder) else {
        return false;
    };
    if top_animation_effect(listed).is_some_and(|top| animation_priority(top) > animation_priority(e)) {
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
            .and(world.model_state(e.creator))
            .and_then(|c| sync_tree_name(data, c.appearance))
            .is_some();
    if lends {
        e.take(Taken::Tree);
    }
    if let Some(o) = world.creature_mut(holder) {
        o.root_motion.clear_flags();
    }
    world
        .ecs_mut()
        .resource_mut::<SyncRequests>()
        .0
        .push(SyncRequest::ClearRootMotionFlags(holder));
    if crate::game::sync::dont_interpolate(e) && e.creator == holder {
        crate::game::sync::creator_dwarf_offset(world, data, holder, e);
    }
    e.take(Taken::Clip);
    if e.engine.get(UNCOLLIDE_INT) == UNCOLLIDE {
        e.take(Taken::Controller);
        crate::ai::movement::set_controller_interaction_count(world, holder, 0);
        if let Some(o) = world.place_mut(holder) {
            o.placement.manual = true;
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
    if !world.get(holder).is_some_and(|o| o.kind == ObjectType::Creature) {
        return;
    }
    let Some(e) = world
        .effects_mut(holder)
        .and_then(|listed| listed.valid_mut().find(|e| e.kind == kind))
    else {
        return;
    };
    if e.took(Taken::Tree) {
        e.give_back(Taken::Tree);
    }
    if looping {
        return;
    }
    if e.engine.get(Taken::Clip.mark()) != 0 {
        e.give_back(Taken::Clip);
    }
    if e.took(Taken::Controller) {
        e.give_back(Taken::Controller);
    }
}

/// What the release of a sync effect leaves the host's animation of its holder to do, the tree first, as the exe
/// does them, told to the host ([`crate::world::World::tell`]).
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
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
/// The tree and the pause are the host's to do: one [`Released`] told to it.
pub(super) fn release(world: &mut World, data: &dyn Data, holder: u32, e: &mut EffectData) {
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
            .and(world.model_state(e.creator))
            .and_then(|c| sync_tree_name(data, c.appearance));
        e.give_back(Taken::Tree);
    }
    if e.took(Taken::Controller) {
        e.give_back(Taken::Controller);
        crate::ai::movement::set_controller_interaction_count(world, holder, 1);
        world.end_manual_placement(data, holder);
    }
    if e.took(Taken::Clip) {
        e.give_back(Taken::Clip);
        released.pause = true;
        sync_align::after_play(world, holder, crate::game::performing::PAUSE_ROW, true);
    }
    if released.tree.is_some() || released.pause {
        world.tell(released);
    }
}

/// Ends every sync effect a holder holds: step 6 of the module's head (`EffectsHolder::RemoveSyncEffects`
/// 0x007A0DC0: `RemoveMatchingEffects` with the one matcher `IsSync`, the protected durations spared, so a sync
/// death, an innate or an equipped effect stays). The exe calls it as an object is deactivated
/// (`CCObject::SetActive` at 0x00698E3A), before a safe SetPosition moves a creature (0x00655643), and as a jump
/// finds its safe spot (`JumpToObject` at 0x007A3F48, `JumpToLocation` at 0x007A42AD). Without the tables
/// nothing is sync.
pub(crate) fn remove_sync_effects(game: &mut Game<'_>, holder: u32) {
    let data = game.tables;
    if data.has_install() {
        super::life::remove_effects_where(game, holder, |e| is_sync(data, e));
    }
}

#[cfg(test)]
/// A sync effect's start as the apply makes it (`EffectsManager::ApplyEffect` 0x007A0E30: `TryStartEffectAnimation`
/// 0x0079F180, then the holder's slot 0x70, `CCCreature::SEffectsHolder_OnSyncEffectApplied` 0x006B9170) and its
/// give-back at the 32's end (`Commands::ExecuteEffectEnd` 0x00747250).
mod tests {
    use crate::game::commands::CommandData;
    use crate::game::commands::EXECUTE_EFFECT;
    use crate::game::data_arrays::DataArrays;
    use crate::game::data_arrays::Lists;
    use crate::game::effects::EffectData;
    use crate::game::effects::sync_pair::Taken;
    use crate::math::Vec3;
    use crate::scripting::commands::names::ENGINE_APPLY_EFFECT_ON_OBJECT;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Engine;
    use crate::scripting::value::Value;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::state::engine_structures::EngineData;
    use std::sync::Arc;

    /// Fixture: the sync ability (a row of syncabilityanimations, table 101, with a `Percentage`).
    const ABILITY: i32 = 90;
    /// Fixture: the attacker's appearance row, whose apr_base `OverrideTree` names a sync tree.
    const ATTACKER_APPEARANCE: i32 = 40;
    /// Fixture: a scripted effect type (any of 1000 and up has no native handler).
    const SCRIPTED_TYPE: i32 = 1100;
    /// Fixture: the effect's animation priority.
    const PRIORITY: i32 = 10;
    /// Fixture: the effect's animation row.
    const ANIMATION: i32 = 600;
    /// Fixture: how long the effect lasts.
    const SECONDS: f32 = 5.0;
    /// Fixture: the row's share (`Percentage`), above 0 so the effect is sync.
    const SHARE: f32 = 0.1;
    /// Fixture: the effect's engine int 0 at 1, which takes the holder out of the controllers' sweeps (0x006B92D4).
    const UNCOLLIDE: i32 = 1;

    const TABLES: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[(crate::game::sync::TABLE_SYNC_ABILITIES, "Percentage", ABILITY, SHARE)],
        strings: &[(
            crate::TABLE_APPEARANCE,
            "OverrideTree",
            ATTACKER_APPEARANCE,
            "sync_tree",
        )],
        ..crate::test_support::Tables::NONE
    };

    #[test]
    fn removing_sync_effects_distinguishes_missing_tables_from_an_empty_install() {
        use super::{Game, TYPE_DEATH, remove_sync_effects};
        use crate::game::effects::{DURATION_TEMPORARY, death::DEATH_ROW};

        let (mut w, area) = world();
        let holder = creature(&mut w, area, 1, Vec3::ZERO);
        let mut effect = EffectData {
            id: 1,
            kind: TYPE_DEATH,
            duration_type: DURATION_TEMPORARY,
            ..Default::default()
        };
        effect.script.set(DEATH_ROW, 1);
        w.effects_mut(holder).unwrap().push(effect);

        remove_sync_effects(&mut Game::bare(&mut w), holder);
        assert_eq!(w.effects(holder).unwrap().valid().count(), 1);

        let mut game = Game::new(&mut w, &crate::test_support::Tables::NONE, None);
        remove_sync_effects(&mut game, holder);
        assert_eq!(w.effects(holder).unwrap().valid().count(), 0);
    }

    /// `ApplyEffectOnObject` run by `attacker` on `victim` with the tables: the sync effect, its engine int 0 `int0`.
    fn apply(w: &mut World, attacker: u32, victim: u32, int0: i32) {
        use Value::{Engine as E, Float, Int, Object};
        let id = EngineData::Effect(EffectData {
            kind: SCRIPTED_TYPE,
            priority: PRIORITY,
            animation: ANIMATION,
            engine: DataArrays::from(Lists {
                ints: vec![int0],
                ..Default::default()
            }),
            ..Default::default()
        });
        let effect = E(Engine::new(crate::game::effects::EFFECT, id));
        let args = [
            Int(crate::game::effects::DURATION_TEMPORARY),
            effect,
            Object(victim),
            Float(SECONDS),
            Object(attacker),
            Int(ABILITY),
        ];
        let arg_count = args.len() as u8;
        let ops = args
            .into_iter()
            .rev()
            .map(Op::Const)
            .chain([
                Op::Action {
                    command: ENGINE_APPLY_EFFECT_ON_OBJECT,
                    args: arg_count,
                },
                Op::Retn,
            ])
            .collect();
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = attacker;
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = &TABLES;
        machine.run(&script, &mut f).unwrap();
    }

    fn listed(w: &World, victim: u32) -> &EffectData {
        w.effects(victim)
            .unwrap()
            .iter()
            .find(|e| e.kind == SCRIPTED_TYPE)
            .expect("the effect is listed")
    }

    /// `OnSyncEffectApplied` (0x006B9170): flag 0 marks the clip started, flag 1 the creator's sync tree added, and an
    /// effect of int 0 at 1 takes its holder out of the other controllers' sweeps (count 0, 0x006B92E7) and places it
    /// plainly (+0x420, 0x006B92EC), flag 2 set.
    #[test]
    fn on_sync_effect_applied_0x006b9170_marks_the_start_and_uncollides_the_holder() {
        let (mut w, area) = world();
        let attacker = creature(&mut w, area, 0, Vec3::ZERO);
        let victim = creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
        w.model_state_mut(attacker).unwrap().appearance = ATTACKER_APPEARANCE;
        apply(&mut w, attacker, victim, UNCOLLIDE);
        let e = listed(&w, victim);
        for taken in [Taken::Clip, Taken::Tree, Taken::Controller] {
            assert!(e.took(taken), "{taken:?}");
        }
        let v_place = w.place(victim).unwrap();
        assert_eq!(w.creature_data(victim).controller.interaction_count, 0);
        assert!(v_place.placement.manual);
    }

    /// Without int 0 at 1 the holder keeps its controller (0x006B92D7), and a creator with no sync tree adds none
    /// (0x006B91FE).
    #[test]
    fn on_sync_effect_applied_0x006b92d7_leaves_the_controller_without_int_0() {
        let (mut w, area) = world();
        let attacker = creature(&mut w, area, 0, Vec3::ZERO);
        let victim = creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
        apply(&mut w, attacker, victim, 0);
        let e = listed(&w, victim);
        assert!(e.took(Taken::Clip));
        assert!(!e.took(Taken::Tree));
        assert!(!e.took(Taken::Controller));
        let v_place = w.place(victim).unwrap();
        assert!(!v_place.placement.manual);
        assert_ne!(w.creature_data(victim).controller.interaction_count, 0);
    }

    /// `ExecuteEffectEnd` (0x00747250): the 32's end, however it ends, counts the creature's controller in again
    /// (0x0074727F) and ends its manual placement (slot +0x178 at 0x0074728E, `EndManualPlacement` 0x006BA870), which
    /// snaps it to the ground inside the end (`SnapToGround(0)` 0x006B1790).
    #[test]
    fn execute_effect_end_0x00747250_gives_the_controller_back() {
        let (mut w, area) = world();
        let attacker = creature(&mut w, area, 0, Vec3::ZERO);
        let victim = creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
        apply(&mut w, attacker, victim, UNCOLLIDE);
        w.orders_mut(victim).unwrap().current = Some(CommandData {
            kind: EXECUTE_EFFECT,
            ..CommandData::default()
        });
        assert!(w.clear_current_command(&crate::test_support::GROUNDED, victim, true, true));
        let v_place = w.place(victim).unwrap();
        assert_eq!(w.creature_data(victim).controller.interaction_count, 1);
        assert!(!v_place.placement.manual);
        assert!(crate::test_support::snapped(&w, victim), "snapped inside the end");
    }
}
