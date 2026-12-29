//! The movement controller's transitions (#353, #351): a run's start and stop clips and the standing turn, played with
//! their root motion (creature/root_motion.rs), as `MovementController` and `MovementAnimController` choose them
//! (DAOLib dev/ANIMATION.md, "Transition clips", checked by lib-agent-2 in 745f8de and d517ac9). What the rules are;
//! walk.rs runs them each frame on the creature's [`Walker`](crate::world::level::Walker).
//!
//! - **The controller's state** (core's `Motion`, `MovementController` +0xF0): idle (0), moving (1 walk, 2 run), stopping
//!   (3: a stop clip carries the creature to its goal, speed 0, only the fast turn runs) and turning (4: a standing
//!   turn).
//! - **The clip held** (core's `Held`, `MovementAnimController` +0x5C while the root motion holds it): a start (mode
//!   4), a stop (mode 8) or a turn (mode 0x10), each from the creature's movement tree's `Transition` node by its
//!   anim_base row (`PlayTransition` 0x00A6A300); a row with no node there plays none and the mode falls back
//!   (`EndTransition` 0x00A6BF70). A human's tree has nodes for the run's starts and stops, `shuffle` and the two
//!   90-degree turns; no walk's, so a walk sets off and stops dead. The combat tree has none.
//! - **The stop's clip** is the one the clips' event 25 (`MvmtSetTransition`, `OnAnimEvent` 0x00A6BFA0) last named
//!   ([`MovementAnimEvent`]): the run cycle names the foot that is down (`runpausefr` at 0.07 s, `runpausefl` at 0.40,
//!   `runpausefr` at 0.80), a start clip names `shuffle` and then `runpausefr`, a stop clip `pause` (none).

use crate::creature::root_motion::GadTotals;
use bevy::prelude::*;
use paragon_assets::{Gad, Index};
use paragon_data::tables::Tables;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use paragon_core::math::Vec3 as CoreVec3;

/// The clips a creature's animation holds as core's stop band measures them (`StopClipTravelLeft` 0x00A636B0 and
/// `StopTriggerGuard` 0x00A6ACF0, core's `MovementController::stop_clip_travel_left` and `stop_trigger_guard`): a row's
/// clip where the creature's active movement tree has a node for it ([`Performer::active_transition`]), its `.gad` from
/// the install, and the root motion record's clip at its own time. A creature with no performer has no anim controller,
/// and no clip.
pub struct StopClips<'a> {
    pub install: Option<&'a Index>,
    pub performer: Option<&'a crate::scripting::performer::Performer>,
    pub record: Option<&'a paragon_core::ai::movement::root_motion::Record>,
}

impl paragon_core::ai::movement::frame_step::StopClip for StopClips<'_> {
    fn row_clip(&self, row: i32) -> Option<(CoreVec3, Option<CoreVec3>)> {
        let install = self.install?;
        let file = self.performer?.active_transition(row)?.1;
        let gad = crate::creature::root_motion::gad(install, file)?;
        Some((
            CoreVec3::from_array(gad.travel()),
            gad.position_at(0.0).map(CoreVec3::from_array),
        ))
    }

    fn root_clip(&self) -> Option<(CoreVec3, Option<CoreVec3>)> {
        self.performer?;
        self.record?.clip_translations()
    }
}

/// A clip event the creature's movement animation hears, for core's
/// [`MovementAnimController::on_anim_event`](paragon_core::ai::movement::anim_controller::MovementAnimController::on_anim_event)
/// (`OnAnimEvent` 0x00A6BFA0): core's hand-out passed it on (`MovementController::OnAnimEvent` 0x00A631F0, the
/// creature drawn), and the walk's reader (movement/walk/start_stop.rs `hear_anim_events`) answers which clip raised it.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct MovementAnimEvent {
    pub entity: Entity,
    pub event: paragon_core::animation::clip_events::ClipEvent,
}

#[derive(Default)]
struct AnimRowNames(OnceLock<HashMap<String, i32>>);

/// The Animations row of an animation's name, read from the install (`GdaTables::GetAnimId` 0x005CB780, core's
/// [`get_anim_id`](paragon_core::animation::rows::get_anim_id)), 0 for none. The names are the merged Animations
/// table's (`GdaStore::FindTable(0)` at 0x005CB539 of `LoadAnimNames` 0x005CB4F0: anim_base and every other part of the
/// worksheet), its rows in the table's own order, by ID.
pub(crate) fn row_named(install: &Index, name: &str) -> i32 {
    use paragon_core::tables::TABLE_ANIMATIONS;
    // Populate the `OnceLock` outside `Index::kept`'s lock so `worksheet_rows` / `GdaTables::of` cannot deadlock.
    let cache = install.kept(AnimRowNames::default);
    let load = || {
        let ids = install.worksheet_rows(TABLE_ANIMATIONS).ok()?;
        Some(ids.into_iter().map(|id| {
            let name = match install.worksheet_cell(TABLE_ANIMATIONS, id, "AnimName") {
                Ok(paragon_data::tables::Cell::Text(t)) => Some(t),
                _ => None,
            };
            (id, name)
        }))
    };
    paragon_core::animation::rows::get_anim_id(&cache.0, load, name)
}

/// A transition row's clip and its root motion for a creature of an appearance and gender (`PlayTransition`'s test that
/// the row has a node, then `RootMotion::Start`'s that its `.gad` moves), read once a run.
#[derive(Resource, Default)]
pub struct ClipMotions {
    by_row: HashMap<(i32, i32, i32), Option<(Arc<Gad>, GadTotals)>>,
    by_file: HashMap<String, Option<(Arc<Gad>, Option<GadTotals>)>>,
}

impl ClipMotions {
    pub fn of(&mut self, install: &Index, appearance: i32, gender: i32, row: i32) -> Option<(Arc<Gad>, GadTotals)> {
        self.by_row
            .entry((appearance, gender, row))
            .or_insert_with(|| {
                let file = install.anim_clip(appearance, gender, row)?;
                let gad = crate::creature::root_motion::gad(install, &file)?;
                let totals = crate::creature::root_motion::totals(install, &file)?;
                Some((gad, totals))
            })
            .clone()
    }

    /// Reads a transition clip's `.gad` and optional non-zero root-motion totals by exact `.ani` filename (used for
    /// both exploring `MovementTree` and combat `CombatMoveTree`, including clips with zero root motion).
    pub fn of_file(&mut self, install: &Index, file: &str) -> Option<(Arc<Gad>, Option<GadTotals>)> {
        if let Some(cached) = self.by_file.get(file) {
            return cached.clone();
        }
        let loaded = crate::creature::root_motion::gad(install, file)
            .map(|gad| (gad, crate::creature::root_motion::totals(install, file)));
        self.by_file.insert(file.to_owned(), loaded.clone());
        loaded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::level::hero::Walker;
    use paragon_core::ai::movement::Motion;
    use paragon_core::ai::movement::movement_controller::MovementController;

    /// A clip outside the loop rows: its event 25 names the stop in any mode (`OnAnimEvent` 0x00A6C1CB).
    const STOP_NAMER: i32 = 0;

    #[test]
    fn row_named_trims_whitespace_and_returns_zero_when_missing() {
        use crate::scripting::install_data::test_table;
        use paragon_formats::gda::Cell;

        let index = crate::test_support::fresh_empty_install();
        index.add_virtual_file(
            "test",
            "m2da_base.gda",
            test_table(&["ID", "Worksheet"], &[&[Cell::Int(0), Cell::Text("anim_base".into())]]),
        );
        index.add_virtual_file(
            "test",
            "anim_base.gda",
            test_table(
                &["ID", "AnimName"],
                &[&[Cell::Int(7), Cell::Text(" \tpause\t ".into())]],
            ),
        );

        assert_eq!(row_named(&index, "pause"), 7);
        assert_eq!(row_named(&index, "PAUSE"), 7);
        assert_eq!(row_named(&index, "missing"), 0);
    }

    /// The human's clips from the install: the run stops' travel (the band's), the turns' end yaws by their side, and
    /// the event 25 names found as rows.
    #[test]
    fn the_human_clips_from_the_install() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut motions = ClipMotions::default();
        // Appearance 1, the human male.
        for row in [74, 75] {
            let (_, t) = motions.of(&install, 1, 1, row).expect("a run stop");
            assert!(
                (t.travel - 0.0958).abs() < 0.005 && (t.length - 2.267).abs() < 0.01,
                "{row}: {t:?}"
            );
        }
        let (_, left) = motions.of(&install, 1, 1, 61).expect("turnl90");
        let (_, right) = motions.of(&install, 1, 1, 59).expect("turnr90");
        assert!(left.end_yaw > 80.0 && right.end_yaw < -80.0, "{left:?} {right:?}");
        let (_, start) = motions.of(&install, 1, 1, 84).expect("pauserunf");
        assert!((start.travel - 0.372).abs() < 0.01, "{start:?}");
        // No walk start has a node.
        assert!(install.anim_clip_in_tree("movement.anb", 85).is_none());
        assert_eq!(row_named(&install, "runpausefl"), 74);
        assert_eq!(row_named(&install, "runpausefr"), 75);
        assert_eq!(row_named(&install, "pause"), 1);
        assert_eq!(row_named(&install, "shuffle"), 97);
    }

    /// A walker at 3 m/s in `motion`.
    fn walker_at(motion: Motion) -> Walker {
        Walker {
            controller: MovementController {
                speed: 3.0,
                motion,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// `StopClipTravelLeft` (0x00A636B0) for a creature, the clip it reads: the one `GetTransitionClipId(0)` names,
    /// from its start (0x00A636E5); with none named, the root motion's clip at its own time only while stopping (state
    /// 3, 0x00A636FD-0x00A6370C), else 0 (0x00A63704); a named id with no node is 0 (0x00A63714).
    #[test]
    fn stop_clip_travel_left_reads_the_named_clip_from_its_start_or_the_root_clip_while_stopping() {
        use crate::creature::anim::{Layers, MovementGraph, MovementTreeGroups, MovementTreeNodes};
        use paragon_core::ai::movement::root_motion::Record;
        let Some(install) = crate::test_support::install() else {
            return;
        };
        // Human male's movement tree (`movement.anb`) with nodes for the run stop (74) and the run's start (84).
        let stop_file = install.anim_clip_in_tree("movement.anb", 74).unwrap();
        let start_file = install.anim_clip_in_tree("movement.anb", 84).unwrap();
        let mut graph = AnimationGraph::new();
        let layers = Layers::new_for_creature(&mut graph);
        let groups = MovementTreeGroups::new(&mut graph, layers.base);
        let node = graph.add_clip(Handle::default(), 1.0, groups.transition);
        let mut exploring = MovementTreeNodes::new(groups);
        exploring.transitions.insert(74, (node, stop_file));
        exploring.transitions.insert(84, (node, start_file.clone()));
        let mut performer = crate::scripting::performer::Performer::new(AnimationNodeIndex::new(0), Default::default());
        performer.movement = Some(MovementGraph {
            exploring,
            combat: None,
            strafe_speed: None,
            strafe_clip_speed: 1.0,
        });
        let start = crate::creature::root_motion::gad(&install, &start_file).unwrap();
        let mut record = Record::start(
            crate::creature::root_motion::record_clip(start),
            CoreVec3::ZERO,
            CoreVec3::Y,
            1.0,
            1.0,
            1.0,
        );
        let travel = |walker: &Walker, record: &Record| {
            walker.stop_clip_travel_left(&StopClips {
                install: Some(&install),
                performer: Some(&performer),
                record: Some(record),
            })
        };
        // A run stop named (row 74): its whole travel, 0.0958 m.
        let mut walker = walker_at(Motion::Idle);
        walker.anim.on_anim_event(
            paragon_core::animation::clip_events::ClipEventKind::MovementSetTransition,
            "",
            |row| row == STOP_NAMER,
            |_| 74,
        );
        let named = travel(&walker, &record);
        assert!((named - 0.0958).abs() < 0.005, "{named}");
        // None named, not stopping: 0.
        let walker = walker_at(Motion::Idle);
        assert_eq!(travel(&walker, &record), 0.0);
        // None named, stopping: the root motion's clip (pauserunf, 0.372 m) at its own time, less further on.
        let walker = walker_at(Motion::Stopping);
        let at_start = travel(&walker, &record);
        assert!((at_start - 0.372).abs() < 0.01, "{at_start}");
        record.update(200);
        let further = travel(&walker, &record);
        assert!(further < at_start && further >= 0.0, "{further} against {at_start}");
        // A named id with no node: 0, the root motion's clip not asked.
        let mut walker = walker_at(Motion::Stopping);
        walker.anim.on_anim_event(
            paragon_core::animation::clip_events::ClipEventKind::MovementSetTransition,
            "",
            |row| row == STOP_NAMER,
            |_| 99_999,
        );
        assert_eq!(travel(&walker, &record), 0.0);
    }
}
