//! Death animation rows, synchronized placement and execute-effect playback.

use super::super::{DURATION_DEATH, EffectData, EffectList, TYPE_DEATH, animation};
use super::{DEATH_SYNC, DIE_ANIMATION};
use crate::game::data_arrays::Int;
use crate::tables::{syncdeathanimations, unsyncdeathanimations};
use crate::world::World;
use crate::world::game::Data;

/// `GdaTables::GetDeathAnimation` (0x005CA740): the int at `row` of table 103 `UnsyncDeathAnimations` (`unsync`) or 102
/// `SyncDeathAnimations`, in the column `CastAnim` (`cast`, the deathblow's killer: `Commands::DeathblowStart`
/// 0x00745E10) or `React` (the dying creature: the type-7 apply handler 0x007A12E0, DAOLib dev/COMBAT.md, "The
/// animation: Die, then Dead held"). A missing table or cell reads 0 (the out word zeroed at 0x005CA748), and a 0 is
/// Die (250); any other value, a negative one too, is the answer. With no tables at all (`g_rules` null, the early
/// return at 0x005CA751) it is 0.
///
/// The row is read as it is given. `Commands::DeathblowStart` asks for any row but 0 (`TEST EBP, EBP` / `JZ` at
/// 0x007462FE and 0x00746308, as at its kill, 0x007461F7), and so do Paragon's two gates there
/// (`crate::game::combat::deathblow::deathblow_start`, [`super::deathblow_death`]); -1, Paragon's own
/// `DEATHBLOW_REFUSED`,
/// reaches neither.
pub(crate) fn get_death_animation(data: &dyn Data, row: i32, unsync: bool, cast: bool) -> i32 {
    if !data.has_install() {
        return 0;
    }
    let animation = match (unsync, cast) {
        (false, false) => syncdeathanimations::react(data, row),
        (false, true) => syncdeathanimations::cast_anim(data, row),
        (true, false) => unsyncdeathanimations::react(data, row),
        (true, true) => unsyncdeathanimations::cast_anim(data, row),
    };
    match animation {
        0 => DIE_ANIMATION,
        animation => animation,
    }
}

/// The death effect's engine int (its +0x54 array's int 3) whose 1 makes its death unsync: set by the type-7 handler
/// for a script int 1 of 0 (0x007A12E0) and by a deathblow at a large creature's spot (0x0074622B); read by sub-action
/// 51 (0x007AAC10).
pub(crate) const ENGINE_INT_UNSYNC: Int = Int::at(3);

/// A creature's death effect as sub-action 51 (0x007AAC10) plays it: its animation (+0x34) and whether it is a sync
/// death (a deathblow's, played through 0x007A7290), from the first valid death effect it holds. The sub-action reads
/// engine int 3, which the type-7 handler sets to 1 exactly when script int 1 is 0; both are read, so a death effect
/// kept from before the handler set it (a save made by an older Paragon) is still told apart.
pub fn death_shown(world: &World, creature: u32) -> Option<(i32, bool)> {
    death_effect(world.effects(creature)?).map(|e| {
        let unsync = e.engine.get(ENGINE_INT_UNSYNC) == 1 || e.script.get(DEATH_SYNC) == 0;
        (e.animation, !unsync)
    })
}

/// The first valid death effect (type 7) of a holder's list: the one sub-action 51 and the death's readers take.
fn death_effect(effects: &EffectList) -> Option<&EffectData> {
    effects.valid().find(|e| e.kind == TYPE_DEATH)
}

/// Where a sync death puts its creature as its clip begins: `PlayEffectOneShotPlaced` (0x007A7290) fills the record
/// through `SyncEffectPlacement` (0x007A6DA0) and plays the clip with it (`PlayClipTimed` 0x007A4D50,
/// `ApplyAnimationPlacement` 0x007A3370), the placement of [`crate::game::sync::placement`] for the first valid death
/// effect the creature holds. None for a creature with none, or one the effect's int 3 leaves unplaced (a death `Play`
/// plays through slot 0xB0).
pub fn death_placement(world: &World, data: &dyn Data, creature: u32) -> Option<crate::game::sync::Placement> {
    let e = death_effect(world.effects(creature)?)?;
    crate::game::sync::placement(world, data, creature, e)
}

/// What `AnimationStepLength`'s event branch (0x006957A0, at 0x006957EC) adds for a creature: its own deathblow attack
/// row (`GetDeathblowAttackAnimationId` 0x006A9140, from its weapon-set record) and the death row of its killer
/// (`GetKillerDeathAnimation` 0x006BF8A0: the creator of the first death effect (type 7) it holds, its weapon-set
/// record; 0 where it holds none or the creator is no creature). The exe asks the object's slot 0x10 (0x0069584B, `CALL
/// EDX` from `[vftable + 0x10]`) for the creature and takes the step as it is where that is none, so this is `None` for
/// anything but a creature.
pub fn killer_rows(world: &World, creature: u32) -> Option<(i32, i32)> {
    let record = |c: &crate::game::combat::CreatureData| c.combat.weapon_set();
    let own_creature = world.creature(creature)?;
    let killer = world
        .effects(creature)?
        .list
        .iter()
        // CollectEffects is called with skip = 1 (0x006BF91A, the collection at 0x006BF931): no invalid-word matcher,
        // only TypeIs(7), so an invalid death effect is the first one too.
        .find(|e| e.kind == TYPE_DEATH)
        .and_then(|e| world.creature(e.creator));
    Some((
        crate::animation::get_deathblow_attack_animation_id(record(own_creature)),
        killer.map_or(0, |k| crate::animation::get_killer_death_animation(record(k))),
    ))
}

/// How sub-action 51's first tick plays an effect's row, a death's too (0x007AB18C..0x007AB30B).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathPlay {
    /// A looping row (the creature already in the row's state: SkipToStateLoop gave its loop): played at blend -2.0,
    /// the float 0x00AFF63C (a fifth of its step's length, 0x00694FE0), the step's time 0, so DEATH comes at once
    /// (0x007AB2D9..0x007AB302).
    Loop,
    /// An unsync death's row played at blend 2.5 (the float 0x00B03B08), its step the row's AnimationStepLength
    /// (0x007AB1D4..0x007AB24A).
    Once,
    /// As `Once`, at blend -3.0 (the float 0x00AF553C: a twentieth of the step's length, 0x00694FE0) for a creature of
    /// appearance 0x4E29 (the appearance record's word +0x58, as the paperdoll reads it: 0x007AB1F0..0x007AB225).
    OnceShort,
    /// A sync death (its engine int 3 is 0, 0x007AB1B5): played through 0x007A7290 (the React at 3.0,
    /// scripting/death.rs).
    Sync,
    /// The effect's flag 0 set: no row played, the step the row's AnimationStepLength, the flag cleared
    /// (0x007AB24E..0x007AB26C).
    Held,
}

/// anim_base's Dead, which `CSSubActionHandler::ExecuteEffect` (0x007AAC10, `mov [esp+0x1c], 0x3` at 0x007AB09F) puts
/// in the effect's place, an id of the exe's own.
pub(crate) const DEAD: i32 = 3;

/// Sub-action 51's first tick of a creature's death (`CSSubActionHandler::ExecuteEffect` 0x007AAC10, its death case:
/// `Game/CSSubActionHandler.cpp:3983-4048`): the row and how it is played, as [`death_step_of`] answers, played. The
/// death effect's animation (+0x34, 0x007AACD8) goes through `SkipToStateLoop` (0x00696060, at 0x007AACFD) from the
/// creature's next animation `current` (0x00695700) where the effect's flag 0 is 0, so a creature already lying in the
/// row's state goes to the state's loop. Then, through the creature's one play ([`crate::animation::play::played`]):
/// a looping row (`IsAnimationLooping` 0x00695390, made before the flag's test) is played at the code -2.0 with its
/// fourth argument and the step is 0; with the flag 0 set nothing is played, the flag is cleared and the step is the
/// row's `AnimationStepLength` (0x006957A0, [`Data::animation_step_length`]); a sync death (its int 3 clear) is played
/// placed (`PlayEffectOneShotPlaced` 0x007A7290: [`crate::game::sync::play_clip_timed`] with
/// [`crate::game::sync::play_effect_one_shot_placed`]'s record); any other is timed by its step and played at 2.5, or
/// at the code -3.0 for the appearance 0x4E29, its fourth argument 0. The step's time is when the death is due
/// (`durationMs = elapsedMs + length`, [`super::play_death`]), unless the step was kept from a load
/// ([`super::resumes_death_step`]) or its command is not under way (no due). None for a creature with no valid death
/// effect.
pub fn death_step(world: &mut World, data: &dyn Data, creature: u32, current: i32) -> Option<(i32, DeathPlay)> {
    let resumed = super::resumes_death_step(world, creature);
    let (row, play) = death_step_of(world, data, creature, current)?;
    let step_ms = animation::play_first_tick(world, data, creature, TYPE_DEATH, row, play);
    if !resumed && world.pending_death(creature).is_some_and(|d| d.due.is_some()) {
        super::play_death(world, creature, crate::ai::movement::ms_seconds(step_ms));
    }
    Some((row, play))
}

/// Each tick of a death (`CSSubActionHandler::ExecuteEffect` 0x007AAC10, its duration type 6 branch,
/// 0x007AB33D..0x007AB3B8): whether sub-action 51 plays Dead ([`DEAD`], `(3, 1.0, -2.0, loop)` through slot 0xB0) over
/// the creature's playing animation `playing` (its animation base's +0x13C, slot 0x60 at 0x007AB346). It does where
/// `playing` loops (`IsAnimationLooping` 0x00695390, at 0x007AB351) in a state other than the lying one (`GetAnimState`
/// 0x005CA710 at 0x007AB35B, `CMP EAX, 0x1` at 0x007AB363), and where `playing` is not Dead (0x007AB38A) while the
/// creature is not shown (its visible byte +0x1AC clear, 0x007AB38F). Both may fire in one tick: the second play of the
/// same looping row changes nothing, so the answer is one.
///
/// The branch is the sub-action's, so only of a creature whose ExecuteEffect (32) is under way, and of its top effect,
/// of duration type 6 (`CMP [EBP+0x28], 0x6` at 0x007AB313), whose validity the handler does not test. The exe makes
/// the tests in the first tick too, after the death's row is played; the host asks from the tick after.
///
/// Left: the handler's guards for no object, no sub-action and no data (0x007AAC63..0x007AAC76, answer -1), as the
/// command's start (0x00742B70) adds sub-action 51 with its data to a creature alone.
pub fn execute_effect_holds_dead(world: &World, data: &dyn Data, creature: u32, playing: i32) -> bool {
    if !animation::executing_effect(world, creature) {
        return false;
    }
    let (Some(model), Some(effects)) = (world.model_state(creature), world.effects(creature)) else {
        return false;
    };
    if animation::top_animation_effect(effects).is_none_or(|top| top.duration_type != DURATION_DEATH) {
        return false;
    }
    let looping_out_of_lying = animation::object_animation_loops(world, data, creature, playing)
        && !crate::animation::rows::is_lying(data, playing);
    looping_out_of_lying || (playing != DEAD && !model.scene.shown())
}

fn death_step_of(world: &World, data: &dyn Data, creature: u32, current: i32) -> Option<(i32, DeathPlay)> {
    let e = death_effect(world.effects(creature)?)?;
    let (animation, sync) = death_shown(world, creature)?;
    let mut row = animation::first_tick_row(world, data, creature, e, animation, current);
    if animation::shows_dead(world, data, creature, e, current) {
        row = DEAD;
    }
    Some((row, animation::first_tick_play(world, data, creature, e, row, sync)))
}
