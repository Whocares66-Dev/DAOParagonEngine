//! A creature's acting: its `Performer` (the clips loaded for it and the one playing), the animation a command asks for
//! fetched and stepped, the weapon drawn and sheathed, the overlays and evades, the deathblow, the idle twitches, the
//! stance's pause and move, the level of detail bands, and the model's places given back to the script world.

use crate::creature::clipset::ClipSet;
use crate::scripting::performer::weapons::Blow;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use effects::Pose;
use paragon_core::game::swing::{CombatAnimTable, SwingEvents};
use std::time::Duration;

pub(crate) mod clips;
pub(crate) mod combat_moves;
pub(crate) mod level_of_detail;
pub(crate) mod mode_trees;
pub(crate) mod places;
pub(crate) mod play_rows;
pub(crate) mod stepping;
pub(crate) mod stops;
#[cfg(test)]
mod tests_support;
pub(crate) mod weapons;

pub(super) mod effects;

/// A creature's clips by animation row, as its animation set finds them (`paragon_core::game::performing::ClipCache`, which holds the
/// trees' order, `CCCreature::SetCombatTrees` 0x006A7F30): each row's clip is its graph node and seconds. The exe's other half
/// of the call is the movement controller's combat-speed flag (`SetCombatSpeed`, the
/// controller's +0xF9, `Performer::in_combat`). A row loaded for one order is not the other's; a row the figure was built
/// with (its idle, walk, draw and swings, chosen by their trees when it was made) is the same in both.
pub type ClipCache = paragon_core::game::performing::ClipCache<AnimationNodeIndex>;

/// A creature's animations for its commands: its pause, and each animation it has a clip for
/// by its row of the animation tables (graph node, seconds); and when what it is doing ends.
#[derive(Component)]
pub struct Performer {
    pub pause: AnimationNodeIndex,
    pub clips: ClipCache,
    /// The override tree of an effect's creator, loaded into this creature's trees while the effect shows
    /// (`CCCreature::vfunction29` 0x006B9170 through `0x006B5B30`(1, name, 0)), and its clips by row: a row the tree has is
    /// played from it, not from the creature's own trees (`load_row`).
    borrowed: Option<String>,
    borrowed_clips: HashMap<i32, (AnimationNodeIndex, f32)>,
    /// Its walk cycle and the rate it plays at (its walking speed over the cycle's).
    pub walk: Option<(AnimationNodeIndex, f32)>,
    /// Its command as it is carried out: what the sub-actions keep between its updates (core's `Carrying`, which
    /// `paragon_core::game::carry_out::step_commands` runs).
    pub carrying: paragon_core::game::carry_out::Carrying,
    /// Which hands' weapons the figure hangs drawn, (main, off): the combat block's bytes as `hang_weapons` last put them.
    pub(super) hung: (bool, bool),
    /// #34: its run cycle and the rate it plays at (its running speed over the cycle's), for a
    /// move that runs (the follow's always, a click's as the party's toggle says).
    pub run: Option<(AnimationNodeIndex, f32)>,
    /// The appearance row (apr_base) its figure was last built with: the movement controller's +0xE8, which
    /// `MovementController::SetAppearanceType` (0x00A63D10) compares a new build's with ([`Performer::refigure`]).
    pub(crate) appearance_row: i32,
    /// Its stances: exploring's pause and walk, and combat's (its combat trees' pause and run, and
    /// the run's ground speed and its cycle's), swapped in as it enters and leaves combat (`stance`).
    pub exploring: Option<Stance>,
    pub fighting: Option<Stance>,
    /// The stance the engine's last call of 0x006A7F30 asked for (its combat trees, the movement controller's +0xF9 and
    /// Game_CbtSpeed on, or the exploring ones): set where the engine calls it (`stance`, `sheathing`, `move_weapons`), applied
    /// by `stance` to the clip cache's combat trees (`ClipCache::set_combat_trees`, `in_combat()`).
    pub(super) stance_wanted: bool,
    /// Whether `stance_wanted` has been given its first value (the creature's load, 0x006BDC70 calling 0x006A7F30 with
    /// the combat state, or 0x006A8580(1, 0) with WeaponsDrawn).
    pub(super) stance_known: bool,
    /// Its idle twitch: the countdown (`CCCreature` +0x7E0, milliseconds; none before the load's roll) (`idle_twitch`).
    twitch_ms: Option<i32>,
    /// The state of its small generator (`random`).
    rng: u32,
    /// Its draw and sheathing clips' events that move its weapons (3 EquipR, 4 EquipL, 5 UnequipR,
    /// 6 UnequipL), by animation row, each its time in seconds and id (`weapon_events`).
    pub events: HashMap<i32, Vec<(f32, i32)>>,
    /// The clip of its draw or sheathing under way: when it began, its row, and how many of the row's
    /// events have fired (`move_weapons`).
    pub(super) drawing: Option<(f32, i32, usize)>,
    /// Its swing clips' events by the clip (`swing_events`): the events are the played clip's own file's, so a row that is
    /// another clip in another arrangement of the list (a dual wielder's off-hand swings drawn, whose impacts say "|Left") has
    /// that clip's (`OnAnimEventAttackImpact` 0x006A6230 reads the string of the event the playing clip raised). Then whether
    /// it fights with two weapons (a DW style: each hand's swing has its own rows), and the last swing it picked (its key and
    /// index).
    pub swing_events: HashMap<AnimationNodeIndex, SwingEvents>,
    /// Its cast clips' events by row (`cast_events`: 7, 9, 10).
    pub cast_events: HashMap<i32, [Option<f32>; 3]>,
    pub dual_wield: bool,
    swing_pick: paragon_core::game::performing::SwingPick,
    /// The override layer playing over what it does (a hit's flinch, anim_base 103): its node, when it
    /// began and its length (`additive_animations`).
    flinch: Option<(AnimationNodeIndex, f32, f32)>,
    /// The graph's layers (creature/anim.rs `Layers`), where it has them, and which of its clips are additive or override by
    /// their own flags (core's `Sampling`, 0x008149D0): an additive clip is played with its weight on the additive layer, an
    /// override clip at its share of the pose on the override layer, and any other as a ratio of the normal tree's.
    pub layers: Option<crate::creature::anim::Layers>,
    pub kinds: crate::creature::anim::ClipKinds,
    /// The upper body's equip or unequip (anim_combat 108, 109) while the legs move: the same kind of layer.
    pub(super) upper: Option<(AnimationNodeIndex, f32, f32)>,
    /// A swing of its own missed at this target and reached its reaction event: the target's evade is asked
    /// (`evade`).
    pub(super) evade_for: Option<u32>,
    /// Its shots' arrows that have left the bow and fly on their own (`paragon_core::game::swing::ArrowAway`), whatever its commands
    /// do meanwhile.
    pub(super) arrows_away: Vec<paragon_core::game::swing::ArrowAway>,
    /// How it wields as its model was built (table 102's WeaponWield: 1 one weapon, 2 two, 3 two-handed): the stand-in for
    /// a creature whose weapons the script world does not hold (spawned from a template, not equipped there).
    pub wield: i32,
    /// A deathblow it gives, under way (`deathblow`).
    pub(super) blow: Option<Blow>,
    /// The pose of an effect it stands under (`effect_poses`).
    pub(super) pose: Option<Pose>,
}

/// A stance's idle, its move cycle at its rate, and the move's ground speed and its cycle's; and
/// its run's (#34; combat's is its run again, the combat trees having one cycle).
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    pub pause: AnimationNodeIndex,
    pub walk: Option<(AnimationNodeIndex, f32)>,
    pub speed: f32,
    pub clip_speed: f32,
    pub run: Option<(AnimationNodeIndex, f32)>,
    pub run_speed: f32,
    pub run_clip_speed: f32,
}

impl Performer {
    pub fn new(pause: AnimationNodeIndex, clips: HashMap<i32, (AnimationNodeIndex, f32)>) -> Self {
        Self {
            pause,
            clips: ClipCache::new(clips),
            borrowed: None,
            borrowed_clips: HashMap::default(),
            walk: None,
            carrying: Default::default(),
            hung: (false, false),
            run: None,
            appearance_row: 0,
            exploring: None,
            fighting: None,
            stance_wanted: false,
            stance_known: false,
            twitch_ms: None,
            rng: 0x9E37_79B9,
            events: HashMap::default(),
            swing_events: HashMap::default(),
            cast_events: HashMap::default(),
            dual_wield: false,
            swing_pick: Default::default(),
            flinch: None,
            layers: None,
            kinds: Default::default(),
            upper: None,
            drawing: None,
            evade_for: None,
            arrows_away: Vec::new(),
            wield: 1,
            pose: None,
            blow: None,
        }
    }

    /// A figure drawn again (the hero's shape changed, `level::redraw_hero`): the new figure's clips, cycles, stances and
    /// their events taken, everything the creature is doing kept (its commands' state, its pose, its draw), which
    /// names animations by row. The clips playing on the old graph (the flinch, the upper body's, a stop handing back to the pause) are dropped with it.
    /// The new figure's appearance row is the controller's as `MovementController::SetAppearanceType` (0x00A63D10, from
    /// `CCCreature::BuildModel` 0x006BDC70) keeps it: answers whether it differs from the last built (a shape taken), for
    /// which the caller stops the controller hard ([`stop_controller_hard`]); a figure of the same row (other weapons in hand, a
    /// cut's clothes) walks on.
    pub fn refigure(
        &mut self,
        figure: Performer,
        file_of: impl Fn(&paragon_core::animation::trees::TreeSet, i32) -> Option<String>,
    ) -> bool {
        let changed = figure.appearance_row != self.appearance_row;
        self.appearance_row = figure.appearance_row;
        self.pause = figure.pause;
        // The trees' list is the creature's (its animation set outlives the model: `BuildModel` 0x006BDC70 loads a changed
        // appearance's trees in place, and the weapons' go through `RefreshWeaponStyleTrees` and `UpdateWeaponTrees`), so a figure
        // of the same appearance takes the clips and keeps the list; one of another appearance has its own.
        let (combat_trees, trees) = (self.clips.combat_trees(), self.clips.trees().clone());
        self.clips = figure.clips;
        self.clips.set_combat_flag(combat_trees);
        if !changed {
            self.clips.replace_trees(trees, file_of);
        }
        self.walk = figure.walk;
        self.run = figure.run;
        self.exploring = figure.exploring;
        self.fighting = figure.fighting;
        self.events = figure.events;
        self.swing_events = figure.swing_events;
        self.cast_events = figure.cast_events;
        self.dual_wield = figure.dual_wield;
        self.wield = figure.wield;
        self.layers = figure.layers;
        self.kinds = figure.kinds;
        self.flinch = None;
        self.upper = None;
        // The new figure's weapons hang sheathed: `hang_weapons` hangs them by the creature's hands again.
        self.hung = (false, false);
        changed
    }

    /// The next of a small generator (xorshift), for the picks the engine makes with rand().
    pub(super) fn random(&mut self) -> u32 {
        paragon_core::game::performing::xorshift(&mut self.rng)
    }

    /// The row of a swing's clip (`CombatAnimTable::PickAnimation` 0x00A3B0D0, the picker 0x00A3AFE0, lib-agent-2 anim2-hits): of the
    /// table's rows for the swing's merged result (`paragon_core::game::combat::attack::swing::swing_key`: 1 a hit, 3 a miss, 9 a backstab, or the forced
    /// result) and the hands that landed (`mask`: 1 the main hand's, 2 the off hand's, 3 both, and for every creature that does
    /// not dual wield, which takes the rows of either hand: [`CombatAnimTable::animations_for`]), at random, never the one it
    /// last swung for the same key (with more than two, nor the one before it). The pool is the table's, whatever clips the
    /// creature has: a row it has no clip for plays Attack v1 (`0x006A41A0`'s fallback to row 107, DAOLib dev/ANIMATION.md). An
    /// empty pool (a dual wielder's mask of 0 finds no row) answers the table's row 0's animation (0x00A3B0C6,
    /// `CombatAnimTable::no_rows_animation`), played as any row is. The draws are the C runtime's `rand()` (0x008E6A8E, called
    /// at 0x00A3B057 and 0x00A3B06E), the world's shared stream.
    pub(super) fn pick_swing(
        &mut self,
        table: &CombatAnimTable,
        result: i32,
        mask: u8,
        random: &mut paragon_core::random::Randoms,
    ) -> i32 {
        self.swing_pick
            .pick_non_repeating(table, result, mask, || random.crt_rand())
    }

    /// A move's cycle, where the creature is already moving (a move retargeted, a path found again): from a standstill
    /// the movement controller sets off (movement/walk.rs: a run's start clip, else the cycle), as the engine's anim
    /// controller does when its motion begins (`MovementAnimController::UpdateMotion` 0x00A6BD80, `EnterStart`
    /// 0x00A6AE30), whatever the command.
    pub(super) fn begin_move(
        &self,
        walker: &mut crate::world::level::Walker,
        player: &mut AnimationPlayer,
        transitions: &mut ClipSet,
    ) {
        if walker.motion != paragon_core::ai::movement::Motion::Moving {
            return;
        }
        if let Some((cycle, rate)) = self.cycle(walker.running)
            && transitions.main() != Some(cycle)
            && walker.held.is_none()
        {
            transitions
                .play_movement(player, cycle, MOVE_BLEND)
                .repeat()
                .set_speed(rate);
        }
    }

    /// Whether it fights (its combat trees and the movement controller's combat flag, +0xF9): no transition clips.
    pub fn in_combat(&self) -> bool {
        self.clips.combat_trees()
    }

    /// #34: the cycle a move plays, its run's where it runs and has one.
    pub(crate) fn cycle(&self, running: bool) -> Option<(AnimationNodeIndex, f32)> {
        if running { self.run.or(self.walk) } else { self.walk }
    }
}

/// The blend from one animation into the next: a play call's rate in weight a second, so a fade
/// lasts 1 / rate, and the commands' default rate is 2.5, 0.4 s (lib-agent-2, animfade: sub-action 37
/// at 0x007A4558). A .tbi's per-pair Bezier curve (`AnimBase` 0x00A5F350, core's `WeightTween::set_curve`)
/// never replaces it in the shipped game: the pairs are keyed by clip file names no readable tree holds
/// (DAOLib dev/ANIMATION.md, "The .tbi files"), so every fade is linear.
pub(super) const BLEND: Duration = Duration::from_millis(400);

/// A clip's TransitionTo when it is done (the animation set's Done handler, 0x00696C50): blend 3.0, 1/3 s. Seen in play
/// (Eluvian's animation.played): Aim 249 -> Aim Loop 242, Fire 243 -> Withdraw 248 -> Pause 1, Cast Direct 246 -> Cast
/// Direct end 290 -> Pause, the knockdown's 148 -> 151 -> 152 -> Pause, every one at 3.0 where the commands' own plays are
/// at 2.5.
pub(super) const TRANSITION_BLEND: Duration = Duration::from_nanos(333_333_333);

/// The movement tree's blend (rate 4.0, 0.25 s: animmove, MovementAnimController's [+0x50] = the float at 0x00ADEF1C), for its
/// cycles and the pause it goes back to. The controller sets it entering idle from the modes 2, 4, 8 and 0x10 (the byte table at
/// 0x00A6B700, read in the exe: 0 at those, 1 at the others; 0x00A6B6C0), entering a start from 1, 4, 8 and 0x10 (the table at
/// 0x00A6B750; 0x00A6B710), and entering motion from 1, 4 and 8 (`OnEnterMotionMode` 0x00A6A830: the compares at 0x00A6A865 to
/// 0x00A6A872 and the float's store at 0x00A6A87A); a play
/// through the pause from the tree's own weights is not a mode change.
pub(crate) const MOVE_BLEND: Duration = Duration::from_millis(250);

#[cfg(test)]
mod move_blend_tests {
    use super::*;

    /// `OnEnterIdleMode` (0x00A6B6C0, 0x00A6B6DD..0x00A6B6E3) stores 4.0 (0x00ADEF1C) as the blend (+0x50) before
    /// `ClearTransition` (0x00A6A2D7 reads it) and `EnterIdle` fade the held clip and the tree over it: a quarter second,
    /// the same rate the tree's node weights move at.
    #[test]
    fn on_enter_idle_mode_0x00a6b6c0_blends_over_the_trees_rate() {
        let rate = paragon_core::ai::movement::WEIGHT_RATE;
        assert!((MOVE_BLEND.as_secs_f32() - 1.0 / rate).abs() < 1e-6);
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;
    use crate::scripting::performer::tests_support::figure_of_row;

    /// `MovementController::SetAppearanceType` (0x00A63D10, 0x00A63D18): a figure built again of the same appearance row (other
    /// weapons in hand, a cut's clothes) asks no hard stop; the walk goes on.
    #[test]
    fn the_same_appearance_row_asks_no_stop() {
        let mut performer = figure_of_row(1);
        performer.carrying.moving = true;
        assert!(
            !performer.refigure(figure_of_row(1), |_, _| None),
            "the same row walks on"
        );
        assert!(performer.carrying.moving);
        assert_eq!(performer.appearance_row, 1);
    }

    /// 0x00A63D21: a new row is stored, so the next build of that row counts as unchanged.
    #[test]
    fn a_new_appearance_row_is_kept_for_the_next_build() {
        let mut performer = figure_of_row(1);
        assert!(performer.refigure(figure_of_row(9), |_, _| None));
        assert_eq!(performer.appearance_row, 9);
        assert!(
            !performer.refigure(figure_of_row(9), |_, _| None),
            "the row is kept for the next build"
        );
        assert!(
            performer.refigure(figure_of_row(1), |_, _| None),
            "going back is a change again"
        );
    }

    /// 0x00A63D47: a new row loads the new appearance (`LoadAppearance` 0x00A6B2B0): the performer takes the new figure's walk,
    /// run and pause.
    #[test]
    fn a_new_appearance_row_takes_the_new_figures_cycles() {
        let mut performer = figure_of_row(1);
        performer.walk = Some((AnimationNodeIndex::new(1), 1.0));
        performer.run = Some((AnimationNodeIndex::new(2), 1.0));
        let mut new = figure_of_row(9);
        new.pause = AnimationNodeIndex::new(5);
        new.walk = Some((AnimationNodeIndex::new(6), 2.0));
        new.run = Some((AnimationNodeIndex::new(7), 3.0));
        assert!(performer.refigure(new, |_, _| None));
        assert_eq!(performer.pause, AnimationNodeIndex::new(5));
        assert_eq!(performer.walk, Some((AnimationNodeIndex::new(6), 2.0)));
        assert_eq!(performer.run, Some((AnimationNodeIndex::new(7), 3.0)));
    }
}
