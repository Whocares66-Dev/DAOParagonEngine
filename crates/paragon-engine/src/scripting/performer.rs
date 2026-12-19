//! A creature's acting: its `Performer` (the clips loaded for it and the one playing), the animation a command asks for
//! fetched and stepped, the weapon drawn and sheathed, the overlays, the deathblow, the idle twitches, the
//! stance's pause and move, the level of detail bands, and the model's places given back to the script world.

use crate::creature::clipset::ClipSet;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use effects::Pose;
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
pub(crate) mod tests_support;
pub(crate) mod weapons;

pub(super) mod effects;

/// A creature's clips by animation row, as its animation set finds them (`paragon_core::game::performing::ClipCache`,
/// which holds the trees' order, `CCCreature::SetCombatTrees` 0x006A7F30): each row's clip is its graph node and
/// seconds. The exe's other half of the call is the movement controller's combat-speed flag (`SetCombatSpeed`, the
/// controller's +0xF9, `Performer::in_combat`). A row loaded for one order is not the other's; a row the figure was
/// built with (its idle, walk, draw and swings, chosen by their trees when it was made) is the same in both.
pub type ClipCache = paragon_core::game::performing::ClipCache<AnimationNodeIndex>;

/// A creature's animations for its commands: its pause, and each animation it has a clip for
/// by its row of the animation tables (graph node, seconds); and when what it is doing ends.
#[derive(Component)]
#[require(super::body_overlay::BodyOverlay)]
pub struct Performer {
    pub pause: AnimationNodeIndex,
    pub clips: ClipCache,
    /// The override tree of an effect's creator, loaded into this creature's trees while the effect shows
    /// (`CCCreature::vfunction29` 0x006B9170 through `0x006B5B30`(1, name, 0)), and its clips by row: a row the tree
    /// has is played from it, not from the creature's own trees (`load_row`).
    borrowed: Option<String>,
    borrowed_clips: HashMap<i32, (AnimationNodeIndex, f32)>,
    /// Its walk cycle and the rate it plays at (its walking speed over the cycle's).
    pub walk: Option<(AnimationNodeIndex, f32)>,
    /// Its command as it is carried out: what the sub-actions keep between its updates (core's `Carrying`, which
    /// `paragon_core::game::carry_out::step_commands` runs).
    pub carrying: paragon_core::game::carry_out::Carrying,
    /// Which hands' weapons the figure hangs drawn, (main, off): the combat block's bytes as `hang_weapons` last put
    /// them.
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
    /// Game_CbtSpeed on, or the exploring ones): set where the engine calls it (`stance`, `sheathing`, `finish_overlays`),
    /// applied by `stance` to the clip cache's combat trees (`ClipCache::set_combat_trees`, `in_combat()`).
    pub(super) stance_wanted: bool,
    /// Whether `stance_wanted` has been given its first value (the creature's load, 0x006BDC70 calling 0x006A7F30 with
    /// the combat state, or 0x006A8580(1, 0) with WeaponsDrawn).
    pub(super) stance_known: bool,
    /// The graph's layers (creature/anim.rs `Layers`), where it has them, and which of its clips are additive or
    /// override by their own flags (core's `Sampling`, 0x008149D0): an additive clip is played with its weight on the
    /// additive layer, an override clip at its share of the pose on the override layer, and any other as a ratio of the
    /// normal tree's.
    pub layers: Option<crate::creature::anim::Layers>,
    pub kinds: crate::creature::anim::ClipKinds,
    /// Real Bevy `AnimationNodeType::Blend` movement trees (`MovementTree` and optional `CombatMoveTree`) built into
    /// this creature's graph, including exploring `walkb`, partial combat strafe leaves, and combat transition clips.
    pub(crate) movement: Option<crate::creature::anim::MovementGraph>,
    /// Rest-pose baseline clip under `layers.base` (`REST_BASELINE_WEIGHT`), played whenever an additive clip is
    /// active so additive deltas add onto the skeleton's rest pose instead of `Vec3::ZERO`/`Quat::IDENTITY`.
    pub(crate) rest_baseline: Option<AnimationNodeIndex>,
    /// The `TreeSet::stamp()` at which combat swing rows (`SWINGS`) were last loaded into `clips`, so weapon switches
    /// or stance/mode tree changes reload swings without collapsing melee and ranged rows onto the same cached slot.
    pub(crate) swings_loaded_stamp: Option<u64>,
    /// The pose of an effect it stands under (`performer::effects::effect_poses`).
    pub(super) pose: Option<Pose>,
    /// Its trees' list built anew (a new figure, or one of another appearance: [`Self::refigure`]) and not yet given
    /// the trees its held abilities ask for (`mode_trees::apply_mode_trees`, `ReapplyAnimationTrees` 0x0071C990).
    pub(super) trees_built: bool,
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

impl Stance {
    /// A creature's fighting stance beside its `exploring` one, the hero's and a placed creature's alike: its combat
    /// trees' pause (anim_base row 1) and their run (row 70), the one cycle it walks and runs with, at the appearance's
    /// combat speeds `combat` (apr_base Game_CbtSpeed and Anim_CbtSpeed, read by
    /// `MovementAnimController::LoadAppearance` 0x00A6B2B0). The cycle starts at the rate the controller's play rate
    /// gives it at that speed (`UpdatePlayRate` 0x00A6B5D0: `ComputePlayRate` of the speed, every frame after). Without
    /// a combat run, the exploring walk with its rate and speeds; without a combat pause, the exploring pause.
    pub fn fighting(
        exploring: &Self,
        pause: Option<AnimationNodeIndex>,
        run: Option<AnimationNodeIndex>,
        combat: (f32, f32),
    ) -> Self {
        let (speed, clip_speed) = match run {
            Some(_) => combat,
            None => (exploring.speed, exploring.clip_speed),
        };
        let walk = run
            .map(|node| (node, paragon_core::ai::movement::move_rate(speed, combat, combat)))
            .or(exploring.walk);
        Self {
            pause: pause.unwrap_or(exploring.pause),
            walk,
            speed,
            clip_speed,
            run: walk,
            run_speed: speed,
            run_clip_speed: clip_speed,
        }
    }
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
            layers: None,
            kinds: Default::default(),
            movement: None,
            rest_baseline: None,
            swings_loaded_stamp: None,
            pose: None,
            trees_built: true,
        }
    }

    /// A figure drawn again (the hero's shape changed, `level::redraw_hero`): the new figure's clips, cycles, stances
    /// taken, keeping command state and pose, which
    /// names animations by row. The clips playing on the old graph (the flinch, the upper body's, a stop handing back
    /// to the pause) are dropped with it. The new figure's appearance row is the controller's as
    /// `MovementController::SetAppearanceType` (0x00A63D10, from `CCCreature::BuildModel` 0x006BDC70) keeps it: answers
    /// whether it differs from the last built (a shape taken), for which the caller stops the controller hard
    /// ([`stops::hard_stop`]); a figure of the same row (other weapons in hand, a cut's clothes) walks on.
    pub fn refigure(
        &mut self,
        figure: Self,
        file_of: impl Fn(&paragon_core::animation::trees::TreeSet, i32) -> Option<String>,
    ) -> bool {
        let changed = figure.appearance_row != self.appearance_row;
        self.appearance_row = figure.appearance_row;
        self.pause = figure.pause;
        // The trees' list is the creature's (its animation set outlives the model: `BuildModel` 0x006BDC70 loads a
        // changed appearance's trees in place, and the weapons' go through `RefreshWeaponStyleTrees` and
        // `UpdateWeaponTrees`), so a figure of the same appearance takes the clips and keeps the list; one of another
        // appearance has its own. The caller gives the new body's rows the list the clips now follow
        // ([`ClipCache::trees`](paragon_core::game::performing::ClipCache::trees)).
        let (combat_trees, trees) = (self.clips.combat_trees(), self.clips.trees().clone());
        self.clips = figure.clips;
        self.clips.set_combat_flag(combat_trees);
        if changed {
            self.trees_built = true;
        } else {
            self.clips.follow(&trees, file_of);
        }
        self.walk = figure.walk;
        self.run = figure.run;
        self.exploring = figure.exploring;
        self.fighting = figure.fighting;
        self.layers = figure.layers;
        self.kinds = figure.kinds;
        self.movement = figure.movement;
        self.rest_baseline = figure.rest_baseline;
        self.swings_loaded_stamp = None;
        // A borrowed tree stays lent but its cached node numbers belonged to the previous graph.
        self.borrowed_clips.clear();
        // BuildModel replays the effect after the new graph takes over.
        self.pose = None;
        // The new figure's weapons hang sheathed: `hang_weapons` hangs them by the creature's hands again.
        self.hung = (false, false);
        changed
    }

    /// The clip of a row and its seconds: the one fetched from a tree lent to the creature (a deathblow's sync tree),
    /// else its own.
    #[cfg(test)]
    pub(super) fn clip(&self, row: i32) -> Option<(AnimationNodeIndex, f32)> {
        self.borrowed_clips.get(&row).or_else(|| self.clips.get(&row)).copied()
    }

    /// A move's cycle, where the creature is already moving (a move retargeted, a path found again): from a standstill
    /// the movement controller sets off (movement/walk.rs: a run's start clip, else the cycle), as the engine's anim
    /// controller does when its motion begins (`MovementAnimController::UpdateMotion` 0x00A6BD80, `EnterStart`
    /// 0x00A6AE30), whatever the command.
    pub(super) fn begin_move(
        &self,
        walker: &crate::world::level::Walker,
        player: &mut AnimationPlayer,
        transitions: &mut ClipSet,
        rows: &mut paragon_core::animation::playing::PlayingRows,
    ) {
        if walker.motion != paragon_core::ai::movement::Motion::Moving {
            return;
        }
        if let Some((cycle, rate)) = self.cycle(walker.running)
            && transitions.main() != Some(cycle)
            && walker.anim.held().is_none()
        {
            transitions
                .play_movement(rows, player, cycle, MOVE_BLEND)
                .repeat()
                .set_speed(rate);
        }
    }

    /// Whether it fights (its combat trees and the movement controller's combat flag, +0xF9).
    pub fn in_combat(&self) -> bool {
        self.clips.combat_trees()
    }

    /// Whether the creature's appearance includes a `CombatMoveTree`.
    pub fn has_combat_movement_tree(&self) -> bool {
        self.movement.as_ref().is_some_and(|m| m.combat.is_some())
    }

    /// Transition clip node and `.ani` file for `row` in the creature's active movement tree (`CombatMoveTree` in
    /// combat when present, falling back to `MovementTree` when absent: `MovementAnimController::SetCombat`
    /// 0x00A6BE40 returns early without switching `currentTreeName` when `combatTreeName` is empty).
    pub(crate) fn active_transition(&self, row: i32) -> Option<(AnimationNodeIndex, &str)> {
        let movement = self.movement.as_ref()?;
        let tree = movement.active(self.in_combat());
        tree.transitions.get(&row).map(|(node, file)| (*node, file.as_str()))
    }

    /// #34: the cycle a move plays, its run's where it runs and has one.
    pub(crate) fn cycle(&self, running: bool) -> Option<(AnimationNodeIndex, f32)> {
        if running { self.run.or(self.walk) } else { self.walk }
    }
}

/// The movement tree's blend (rate 4.0, 0.25 s: animmove, MovementAnimController's [+0x50] = the float at 0x00ADEF1C),
/// for its cycles and the pause it goes back to. The controller sets it entering idle from the modes 2, 4, 8 and 0x10
/// (the byte table at 0x00A6B700, read in the exe: 0 at those, 1 at the others; 0x00A6B6C0), entering a start from 1,
/// 4, 8 and 0x10 (the table at 0x00A6B750; 0x00A6B710), and entering motion from 1, 4 and 8 (`OnEnterMotionMode`
/// 0x00A6A830: the compares at 0x00A6A865 to 0x00A6A872 and the float's store at 0x00A6A87A); a play
/// through the pause from the tree's own weights is not a mode change.
pub(crate) const MOVE_BLEND: Duration = Duration::from_millis(250);

#[cfg(test)]
mod move_blend_tests {
    use super::*;

    /// `OnEnterIdleMode` (0x00A6B6C0, 0x00A6B6DD..0x00A6B6E3) stores 4.0 (0x00ADEF1C) as the blend (+0x50) before
    /// `ClearTransition` (0x00A6A2D7 reads it) and `EnterIdle` fade the held clip and the tree over it: a quarter
    /// second, the same rate the tree's node weights move at.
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

    /// `MovementController::SetAppearanceType` (0x00A63D10, 0x00A63D18): a figure built again of the same appearance
    /// row (other weapons in hand, a cut's clothes) asks no hard stop; the walk goes on.
    #[test]
    fn the_same_appearance_row_asks_no_stop() {
        let mut performer = figure_of_row(1);
        assert!(
            !performer.refigure(figure_of_row(1), |_, _| None),
            "the same row walks on"
        );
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

    /// 0x00A63D47: a new row loads the new appearance (`LoadAppearance` 0x00A6B2B0): the performer takes the new
    /// figure's walk, run and pause.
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

    /// After switching weapon sets or applying a mode tree, the creature's live `TreeSet` order can differ from both
    /// `base` and `fighting` built on the new figure. Preloaded clips registered via `insert_file` must still resolve
    /// through `refigure` so melee/ranged attacks never silently fall back to the idle pause.
    #[test]
    fn refigure_keeps_preloaded_weapon_swing_clips_for_reordered_tree_sets() {
        use paragon_core::animation::trees::TreeSet;

        const SWING_ROW: i32 = 107;
        let mut live_trees = TreeSet::default();
        live_trees.apply(0, "mh_d_cbt", None);
        live_trees.apply(0, "hm_stealth", None);

        let mut base = TreeSet::default();
        base.apply(0, "hm_cbt_u", None);
        base.apply(0, "mh_d_cbt", None);

        let mut fighting = TreeSet::default();
        fighting.apply(0, "mh_d_cbt", None);
        fighting.apply(0, "hm_cbt_u", None);

        let mut performer = figure_of_row(1);
        performer.clips.follow(&live_trees, |_, _| None);

        let mut new = figure_of_row(1);
        let unarmed = (AnimationNodeIndex::new(10), 1.1);
        let dual_wield = (AnimationNodeIndex::new(11), 0.9);
        new.clips.follow(&base, |_, _| None);
        new.clips.insert_file("hm_cbt_u.attack_v1.ani", unarmed);
        new.clips.insert_file("mh_d_cbt.attack_v1.ani", dual_wield);
        new.clips.insert_for(base.stamp(), SWING_ROW, unarmed);
        new.clips.insert_for(fighting.stamp(), SWING_ROW, dual_wield);

        assert!(!performer.refigure(new, |set, row| {
            if row != SWING_ROW {
                return None;
            }
            set.names().next().map(|name| format!("{name}.attack_v1.ani"))
        }));
        assert_eq!(
            performer.clips.get(&SWING_ROW).copied(),
            Some(dual_wield),
            "dual-wield swing clip must remain available after refigure onto a novel TreeSet stamp"
        );
    }
}

#[cfg(test)]
mod stance_tests {
    use super::*;

    /// Fixture: an exploring stance whose walk is node 3 at its own rate and whose run is node 4.
    fn exploring() -> Stance {
        Stance {
            pause: AnimationNodeIndex::new(1),
            walk: Some((AnimationNodeIndex::new(3), 1.25)),
            speed: 1.54,
            clip_speed: 1.232,
            run: Some((AnimationNodeIndex::new(4), 1.6)),
            run_speed: 6.0,
            run_clip_speed: 3.75,
        }
    }

    /// When a creature's fighting stance is made from its combat trees, the spawner shall give its one cycle the rate
    /// the controller's play rate gives it at the combat speed (`UpdatePlayRate` 0x00A6B5D0 over Game_CbtSpeed and
    /// Anim_CbtSpeed, `LoadAppearance` 0x00A6B2B0), for the hero as for a placed creature, and walk and run with it.
    #[test]
    fn the_fighting_cycle_starts_at_combat_speed_over_its_clip_speed() {
        const COMBAT: (f32, f32) = (4.66, 2.33);
        let (pause, run) = (AnimationNodeIndex::new(8), AnimationNodeIndex::new(9));
        let fighting = Stance::fighting(&exploring(), Some(pause), Some(run), COMBAT);
        let rate = COMBAT.0 / COMBAT.1;
        assert_eq!(fighting.pause, pause);
        assert_eq!(fighting.walk.map(|(n, _)| n), Some(run));
        assert!((fighting.walk.unwrap().1 - rate).abs() < 1e-6, "{:?}", fighting.walk);
        assert_eq!(fighting.run, fighting.walk, "the combat trees have one cycle");
        assert_eq!((fighting.speed, fighting.clip_speed), COMBAT);
        assert_eq!((fighting.run_speed, fighting.run_clip_speed), COMBAT);
    }

    /// When the combat trees give no run (or no pause), the fighting stance shall keep the exploring walk at its own
    /// rate and speeds (or the exploring pause).
    #[test]
    fn without_combat_clips_the_exploring_ones_stand() {
        let exploring = exploring();
        let fighting = Stance::fighting(&exploring, None, None, (4.66, 2.33));
        assert_eq!(fighting.pause, exploring.pause);
        assert_eq!(fighting.walk, exploring.walk);
        assert_eq!(fighting.run, exploring.walk);
        assert_eq!(
            (fighting.speed, fighting.clip_speed),
            (exploring.speed, exploring.clip_speed)
        );
        assert_eq!(
            (fighting.run_speed, fighting.run_clip_speed),
            (exploring.speed, exploring.clip_speed)
        );
    }

    /// `MovementAnimController::SetCombat` (0x00A6BE40, `MovementAnimController.cpp:1170-1184`) returns early without
    /// changing `currentTreeName` when `combatTreeName` is empty. In combat without a `CombatMoveTree`,
    /// `active_transition` shall fall back to the exploring movement tree; when `CombatMoveTree` is present, it shall
    /// query only `CombatMoveTree`.
    #[test]
    fn active_transition_falls_back_to_exploring_tree_in_combat_when_combat_tree_is_absent() {
        use crate::creature::anim::{Layers, MovementGraph, MovementTreeGroups, MovementTreeNodes};

        const START_ROW: i32 = 56;
        const COMBAT_START_ROW: i32 = 57;

        let mut graph = AnimationGraph::new();
        let layers = Layers::new_for_creature(&mut graph);
        let exp_groups = MovementTreeGroups::new(&mut graph, layers.base);
        let exp_node = graph.add_clip(Handle::default(), 1.0, exp_groups.transition);
        let mut exploring_tree = MovementTreeNodes::new(exp_groups);
        exploring_tree
            .transitions
            .insert(START_ROW, (exp_node, "mov.start_f.ani".to_owned()));

        let mut performer = Performer::new(AnimationNodeIndex::new(1), HashMap::default());
        performer.movement = Some(MovementGraph {
            exploring: exploring_tree.clone(),
            combat: None,
            strafe_speed: None,
            strafe_clip_speed: 1.0,
        });
        performer.clips.set_combat_flag(true);
        assert!(performer.in_combat());
        assert_eq!(
            performer.active_transition(START_ROW),
            Some((exp_node, "mov.start_f.ani")),
            "combat without CombatMoveTree keeps MovementTree transitions"
        );

        let cbt_groups = MovementTreeGroups::new(&mut graph, layers.base);
        let cbt_node = graph.add_clip(Handle::default(), 1.0, cbt_groups.transition);
        let mut combat_tree = MovementTreeNodes::new(cbt_groups);
        combat_tree
            .transitions
            .insert(COMBAT_START_ROW, (cbt_node, "cbt.start_f.ani".to_owned()));
        performer.movement = Some(MovementGraph {
            exploring: exploring_tree,
            combat: Some(combat_tree),
            strafe_speed: None,
            strafe_clip_speed: 1.0,
        });
        assert_eq!(
            performer.active_transition(COMBAT_START_ROW),
            Some((cbt_node, "cbt.start_f.ani")),
            "combat with CombatMoveTree resolves CombatMoveTree transitions"
        );
        assert_eq!(
            performer.active_transition(START_ROW),
            None,
            "combat with CombatMoveTree does not fall back to exploring transitions"
        );
        performer.clips.set_combat_flag(false);
        assert_eq!(
            performer.active_transition(START_ROW),
            Some((exp_node, "mov.start_f.ani")),
            "exploring resolves MovementTree transitions"
        );
    }
}
