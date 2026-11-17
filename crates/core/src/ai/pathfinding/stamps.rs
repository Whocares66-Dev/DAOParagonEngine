//! A creature's stamp on the walk grid, as the engine writes it (CCCreature::PlaceObstacle 0x006A3BC0, the obstacle
//! object's Place 0x00A629F0, Lift 0x00A627D0 and the stamper 0x00A469C0; lib-agent-2's reading, DAOLib's
//! dev/PATHFINDING.md section 12). This module is the one place the grid's creature bytes are written: kind 6 (kind 5 for
//! a ghost) over the cells of the creature's footprint and the crowding ring (bits 6 and 7) about it. When a stamp is
//! placed, lifted and by whom is the host's (`crate::ai::movement::creature_stamps`): the engine's life events (a position change, a stop, a
//! death, a revive, activation, the ghost flag) come to the same two calls here, [`WalkGrid::place_creature`] and
//! [`WalkGrid::lift_creature`].

pub(crate) use crate::ai::movement::path_search::MIN_RADIUS;
pub use crate::ai::movement::path_search::RADIUS_FACTOR;
use crate::ai::movement::path_search::{RECORD_MARGIN, get_stamp_record_size};
use crate::ai::pathfinding::grid::WalkGrid;
use crate::math::Vec2;
use std::collections::HashMap;

/// The ring's width past the radius, in metres: a hard stamp's, and a soft one's (the constant 0x00AE7104).
const HARD_BAND: f32 = 1.0;
const SOFT_BAND: f32 = 0.5;

/// The ring counter's top (the writer 0x00A491A0 saturates at 3).
const RING_MAX: u8 = 3;

/// A standing creature's core cell kind, which the stamper (`Pathfinding::World::StampCreature` 0x00A469C0) writes and skips.
const KIND_STANDING: u8 = 6;
/// A ghost's core cell kind: the stamper writes `!ghost + 5` (0x00A469C0).
const KIND_GHOST: u8 = 5;
/// The kind Lift gives a core cell back (`SetCellKind(.., 1)` in 0x00A469C0).
const KIND_LIFTED: u8 = 1;
/// The first kind the stamper never stamps: it stamps a cell whose kind is under 7 and not 6 (0x00A469C0).
const KIND_UNSTAMPED_FROM: u8 = 7;
/// A cell byte's kind bits (`Pathfinding::Grid::CellKind` 0x00A49070: `AND AL, 0xf` at 0x00A4909F).
const KIND_MASK: u8 = 0x0F;
/// The shift of a cell byte's ring counter, its top two bits (`Pathfinding::Grid::CellRingCounter` 0x00A49240: `SHR EAX, 0x6` at
/// 0x00A49286).
const RING_SHIFT: u8 = 6;

/// The core's reach past the radius, in cells squared: a cell is core when its middle is within r^2 + cell^2 x 0.5 of the point
/// (the stamper's distance test, 0x00A469C0).
const CORE_CELL_SQUARED: f32 = 0.5;

/// What a creature's stamp is made from: where it stands, its apr_base PerSpace, whether it is a ghost (`creature+0xC90`)
/// and whether it walks or runs (state `+0xB20` 1 or 2: a soft stamp, counters only).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreatureStamp {
    pub position: Vec2,
    pub personal_space: f32,
    pub ghost: bool,
    pub soft: bool,
}

impl CreatureStamp {
    /// The radius of the footprint: max(0.6 x PersonalSpace, 0.1) (0x006A2A40).
    pub fn radius(&self) -> f32 {
        (RADIUS_FACTOR * self.personal_space).max(MIN_RADIUS)
    }

    /// `CCCreature::PlaceObstacle` (0x006A3BC0): the stamp a creature places, `stamp` as it stands (its place `+0x120`, its
    /// ghost flag `+0xC90` and soft where its movement state `+0xB20` is 1 or 2, [`crate::ai::movement::movement_controller::MovementController::stamps_soft`]),
    /// or none: a dead creature (`IsDead`, slot 0x1D0, at 0x006A3BCC) or an inactive one (its byte `+0x2C5`, 0x006A3BD2) places
    /// nothing, and its stamp is left as it is. `active` is that byte alone ([`crate::world::state::object::Object::active`]), not
    /// `CCObject::IsActive` (0x00699FA0), which also asks `+0x421`: a creature whose deactivation is pending places still. The
    /// stamp is written by `MovementPath::SetObstacle` (0x00A629F0, [`WalkGrid::place_creature`]), which lifts the old one
    /// first; its owner, the creature's area (`+0x254`), is the grid it is placed on.
    ///
    /// Left: the callers that lift a stamp about a search and call this to put it back (`CCObject::RequestPath` 0x0073EA80,
    /// `CCCreature::MeleeRingSpot` 0x006A8EE0, `CSSubActionHandler::ChooseAwayGoal` 0x007A5450) write the lifted stamp again as
    /// it was ([`WalkGrid::with_lifted`]), where the exe's is made anew from the state then: a stamp left soft by a cancelled
    /// walk turns hard there. The movement state is the controller's, which those calls do not hold for the walk-to target.
    pub fn place_obstacle(dead: bool, active: bool, stamp: CreatureStamp) -> Option<CreatureStamp> {
        (!dead && active).then_some(stamp)
    }

    /// Whether a living, active creature's stamp is placed again now (`CCCreature::PlaceObstacle` 0x006A3BC0, which lifts
    /// first), `placed` the stamp it has, `now` the one it would place (its place, ghost flag and movement state as they are),
    /// `stopped` a `StopMovement` since the last placement. The callers of PlaceObstacle that are life events (DAOLib dev/
    /// PATHFINDING.md section 12, "When"):
    /// - `CCCreature::StopMovement` (0x006A9430, at 0x006A9455), with either argument: the stop that ends a walk places a hard
    ///   stamp (its state then 3 or 0), a retarget's `StopMovement(false)` a soft one (its state still 1 or 2);
    /// - a position change (`CCCreature::OnPositionChanged` 0x006B5EF0's tail, 0x006B60A3);
    /// - the ghost flag (`SetGhost` 0x006BBFC0: lift, flip +0xC90, place);
    /// - no stamp at all: `AddToArea` (0x006B3070), `SetActive` (0x006B5D90) on, a revive (0x006B3690).
    ///
    /// A change of the movement state alone places nothing (`MovementController::SetState` 0x00A63800 does no stamp work): a
    /// walk cancelled mid-way (ClearAllCommands, `RequestStop` 0x00A63AC0 without StopMovement) keeps its soft stamp until the
    /// creature next moves, and a creature that sets off keeps its hard one until its first step.
    pub fn placed_again(placed: Option<&CreatureStamp>, now: &CreatureStamp, stopped: bool) -> bool {
        stopped || placed.is_none_or(|p| p.position != now.position || p.ghost != now.ghost)
    }
}

/// What one visited cell was given, to be taken back by Lift (the stamper's bit record, 0x00A469C0 with remove set).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Write {
    /// A hard stamp's core cell: the kind. Lifted to kind 1 if the cell is still 5 or 6.
    Kind,
    /// A ring cell, or a soft stamp's core: a counter step. Lifted by one.
    Ring,
}

/// A placed stamp and the cells it wrote.
#[derive(Clone, Debug)]
pub struct Footprint {
    pub stamp: CreatureStamp,
    cells: Vec<(u32, Write)>,
    /// Its record was replaced while it was placed (`MovementPath::SetRadius` 0x00A62730 on a growth): the new buffer is filled
    /// with 0xFF (0x00A627AE, the placed byte +0x40 set), so the next Lift takes every cell of the circle back as if this stamp
    /// had written it (issue #458).
    whole: bool,
}

/// The creatures' placed stamps, by object, and the size of each creature's stamp record (`MovementPathData` +0x4C, the byte
/// SetRadius grows and never shrinks; kept across lifts, as the creature's movement path keeps it).
#[derive(Clone, Debug, Default)]
pub struct Creatures {
    placed: HashMap<u32, Footprint>,
    record_size: HashMap<u32, i32>,
}

impl WalkGrid {
    fn set_ring(&mut self, i: usize, counter: u8) {
        self.bytes[i] = (self.bytes[i] & 0x3F) | (counter << 6);
    }

    /// The cells the stamper visits for a stamp (0x00A469C0), each with what it writes there: the cells of the box about the
    /// point to the radius plus the ring's width, its corners and the point's own cell by `RowOfPoint` and `ColumnOfPoint`
    /// ([`Self::point_cell`]). The point's own cell is the core whatever its distance (0x00A46B15); another is the core where its
    /// middle is within r of the point or less than cell^2/2 past r^2 (0x00A46B7B, strict), given the kind for a hard stamp and
    /// a counter step for a soft one; one past it and within r + band is the ring, for a creature that is not a ghost. Placing
    /// and lifting walk the same cells. The box's cells off the grid are skipped: they hold nothing to write or lift.
    fn visited_cells(&self, stamp: CreatureStamp) -> Vec<(usize, Write)> {
        let r = stamp.radius();
        let band = if stamp.soft { SOFT_BAND } else { HARD_BAND };
        let reach = r + band;
        let r2 = r * r;
        let core_past = self.cell * self.cell * CORE_CELL_SQUARED;
        let reach2 = reach * reach;
        let mut cells = Vec::new();
        let (low_row, low_column) = self.point_cell(stamp.position - Vec2::new(reach, reach));
        let (high_row, high_column) = self.point_cell(stamp.position + Vec2::new(reach, reach));
        let own = self.point_cell(stamp.position);
        for row in low_row.max(0)..=high_row.min(self.rows - 1) {
            for column in low_column.max(0)..=high_column.min(self.columns - 1) {
                let Some(i) = self.index(row, column) else { continue };
                let d2 = self.centre_of(row, column).distance_squared(stamp.position);
                // 0x00A46B15: the own cell; 0x00A46B7B: d2 - r^2 < cell^2 x 0.5.
                let core = (row, column) == own || d2 <= r2 || d2 - r2 < core_past;
                if !core && (stamp.ghost || d2 > reach2) {
                    continue;
                }
                cells.push((i, if core && !stamp.soft { Write::Kind } else { Write::Ring }));
            }
        }
        cells
    }

    /// Stamps a footprint (0x00A469C0, remove clear) over its visited cells ([`Self::visited_cells`]). A cell of kind 7 and
    /// up, or already 6, is skipped and not recorded.
    fn stamp_footprint(&mut self, stamp: CreatureStamp) -> Footprint {
        let mut cells = Vec::new();
        for (i, write) in self.visited_cells(stamp) {
            let kind = self.bytes[i] & KIND_MASK;
            if kind >= KIND_UNSTAMPED_FROM || kind == KIND_STANDING {
                continue;
            }
            match write {
                Write::Kind => {
                    self.bytes[i] = (self.bytes[i] & !KIND_MASK) | if stamp.ghost { KIND_GHOST } else { KIND_STANDING }
                }
                Write::Ring => {
                    let counter = (self.bytes[i] >> RING_SHIFT).saturating_add(1).min(RING_MAX);
                    self.set_ring(i, counter);
                }
            }
            cells.push((i as u32, write));
        }
        Footprint {
            stamp,
            cells,
            whole: false,
        }
    }

    /// Takes a footprint back (0x00A627D0): the cells its record holds, or, for a record of 0xFF (`SetRadius` on a growth,
    /// issue #458: every visited cell's bit set), every cell the stamp visits, another creature's kind-6 cells included. A
    /// core cell still 5 or 6 goes to kind 1, whatever the level had there; a ring cell's counter steps down to 0.
    fn unstamp_footprint(&mut self, footprint: &Footprint) {
        let cells = if footprint.whole {
            self.visited_cells(footprint.stamp)
        } else {
            footprint.cells.iter().map(|&(i, w)| (i as usize, w)).collect()
        };
        for (i, write) in cells {
            match write {
                Write::Kind => {
                    let kind = self.bytes[i] & KIND_MASK;
                    if kind == KIND_GHOST || kind == KIND_STANDING {
                        self.bytes[i] = (self.bytes[i] & !KIND_MASK) | KIND_LIFTED;
                    }
                }
                Write::Ring => {
                    let counter = (self.bytes[i] >> RING_SHIFT).saturating_sub(1);
                    self.set_ring(i, counter);
                }
            }
        }
    }

    /// PlaceObstacle's Place (0x00A629F0): the creature's old stamp lifted first, then the new one written, so the stamp
    /// follows the creature. The record is zeroed for the new stamp (the memset of +0x48 in 0x00A629F0).
    pub fn place_creature(&mut self, object: u32, stamp: CreatureStamp) {
        self.lift_creature(object);
        let footprint = self.stamp_footprint(stamp);
        self.creatures.placed.insert(object, footprint);
    }

    /// `MovementPath::SetRadius` (0x00A62730, from `CCCreature::SetupMovementPath` 0x006A2A40 at 0x006A2A89, which BuildModel and
    /// SetLocation call): the creature's record is made the size a stamp of the new PersonalSpace needs, only where that is more
    /// than it has (0x00A62776). A bigger record is a new buffer: the old one is freed with no Lift (0x00A6277D), and where the
    /// creature is placed (+0x40) the new one is filled with 0xFF (0x00A627AE), so its next Lift takes back the whole circle
    /// of the stamp it has ([`Self::unstamp_footprint`]), other creatures' kind-6 cells included. The placed stamp itself is not
    /// moved. A vanilla fault, kept for parity: issue #458.
    pub fn set_radius(&mut self, object: u32, personal_space: f32) {
        let radius = (RADIUS_FACTOR * personal_space).max(MIN_RADIUS);
        let size = get_stamp_record_size(Some(self), radius + RECORD_MARGIN); // CALL 0x00A62766
        let held = self.creatures.record_size.get(&object).copied().unwrap_or(0);
        if size <= held {
            return;
        }
        self.creatures.record_size.insert(object, size);
        if let Some(footprint) = self.creatures.placed.get_mut(&object) {
            footprint.whole = true;
        }
    }

    /// Lift (0x00A627D0): the creature's stamp taken out, if it has one.
    pub fn lift_creature(&mut self, object: u32) {
        if let Some(footprint) = self.creatures.placed.remove(&object) {
            self.unstamp_footprint(&footprint);
        }
    }

    /// The stamp a creature has on the grid now, none if it is lifted.
    pub fn creature_stamp(&self, object: u32) -> Option<&CreatureStamp> {
        self.creatures.placed.get(&object).map(|f| &f.stamp)
    }

    /// The creatures with a stamp on the grid.
    pub fn stamped_creatures(&self) -> impl Iterator<Item = u32> + '_ {
        self.creatures.placed.keys().copied()
    }

    /// Runs `f` over the grid with a creature's own stamp lifted in place, then puts the stamp back as it was: RequestPath's
    /// `LiftObstacle` before its search (0x00A627D0 at 0x0073ED63) and `PlaceObstacle` after it whatever the answer
    /// (0x006A3BC0 at 0x0073EF7B), and the away goal's the same about its candidates (0x007A553C, 0x007A596D, 0x007A59A3).
    /// The stamp written again is the one lifted: where the call moved the creature (RequestPath's NearestFree start), the
    /// host's stamp sync moves it after (`crate::ai::movement::creature_stamps`), as the engine's SetPosition does.
    pub fn with_lifted<T>(&mut self, object: u32, f: impl FnOnce(&WalkGrid) -> T) -> T {
        let Some(stamp) = self.creatures.placed.get(&object).map(|p| p.stamp) else {
            return f(self);
        };
        self.lift_creature(object);
        let out = f(self);
        self.place_creature(object, stamp);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::pathfinding::Mover;

    fn open(side: i32) -> WalkGrid {
        WalkGrid::test_grid(vec![1u8; (side * side) as usize], side)
    }

    fn at(x: f32, y: f32, ps: f32) -> CreatureStamp {
        CreatureStamp {
            position: Vec2::new(x, y),
            personal_space: ps,
            ghost: false,
            soft: false,
        }
    }

    fn count(g: &WalkGrid, f: impl Fn(u8) -> bool) -> usize {
        g.bytes.iter().filter(|b| f(**b)).count()
    }

    /// Fixture: a human's PersonalSpace.
    const PERSONAL_SPACE: f32 = 0.35;

    /// `CCCreature::StopMovement` (0x006A9430) places at its end (0x006A9455) whatever else changed: a walk that ends in its
    /// band where the creature already stands is placed again, hard, as the stop leaves its state.
    #[test]
    fn place_obstacle_0x006a3bc0_follows_a_stop_where_nothing_else_changed() {
        let soft = CreatureStamp {
            soft: true,
            ..at(5.0, 5.0, PERSONAL_SPACE)
        };
        let hard = at(5.0, 5.0, PERSONAL_SPACE);
        assert!(CreatureStamp::placed_again(Some(&soft), &hard, true));
        assert!(!CreatureStamp::placed_again(Some(&soft), &hard, false));
    }

    /// What a caller of `PlaceObstacle` (0x006A3BC0) does with its answer: the stamp placed (`SetObstacle` 0x00A629F0), or
    /// nothing done at all.
    fn place_obstacle_on(g: &mut WalkGrid, id: u32, dead: bool, active: bool, stamp: CreatureStamp) {
        if let Some(stamp) = CreatureStamp::place_obstacle(dead, active, stamp) {
            g.place_creature(id, stamp);
        }
    }

    /// 0x006A3BCC..0x006A3BD0: `IsDead` (slot 0x1D0) answering nonzero jumps to the end: nothing placed, and the stamp the
    /// creature has stays where it was.
    #[test]
    fn place_obstacle_0x006a3bc0_a_dead_creature_places_nothing() {
        assert_eq!(
            CreatureStamp::place_obstacle(true, true, at(5.0, 5.0, PERSONAL_SPACE)),
            None
        );
        let mut g = open(20);
        g.place_creature(1, at(3.0, 3.0, PERSONAL_SPACE));
        place_obstacle_on(&mut g, 1, true, true, at(7.0, 7.0, PERSONAL_SPACE));
        assert_eq!(g.creature_stamp(1), Some(&at(3.0, 3.0, PERSONAL_SPACE)));
        assert_eq!(g.kind(6, 6), KIND_STANDING, "the old stamp is not lifted");
        assert_eq!(g.kind(14, 14), 1);
    }

    /// 0x006A3BD2: an inactive creature (byte +0x2C5 clear) places nothing, and the stamp it has stays where it was.
    #[test]
    fn place_obstacle_0x006a3bc0_an_inactive_creature_places_nothing() {
        assert_eq!(
            CreatureStamp::place_obstacle(false, false, at(5.0, 5.0, PERSONAL_SPACE)),
            None
        );
        let mut g = open(20);
        let before = g.bytes.clone();
        place_obstacle_on(&mut g, 1, false, false, at(5.0, 5.0, PERSONAL_SPACE));
        assert!(g.creature_stamp(1).is_none());
        assert_eq!(g.bytes, before);
    }

    /// 0x006A3C09: a living, active creature's stamp is placed at its own position (+0x120).
    #[test]
    fn place_obstacle_0x006a3bc0_places_a_living_active_creature_where_it_stands() {
        let stands = at(5.0, 5.0, PERSONAL_SPACE);
        assert_eq!(CreatureStamp::place_obstacle(false, true, stands), Some(stands));
        let mut g = open(20);
        place_obstacle_on(&mut g, 1, false, true, stands);
        assert_eq!(g.creature_stamp(1).map(|s| s.position), Some(Vec2::new(5.0, 5.0)));
        // A cell corner: its core is the four cells about it.
        assert_eq!(count(&g, |b| b & KIND_MASK == KIND_STANDING), 4);
        assert_eq!(g.kind(9, 9), KIND_STANDING);
    }

    /// 0x006A3BDA..0x006A3BEF: the soft byte is set for state +0xB20 1 or 2 (walking, running) alone; standing (0), stopping
    /// (3) and turning (4) place a hard stamp. A soft stamp writes no kind, a hard one kind 6.
    #[test]
    fn place_obstacle_0x006a3bc0_is_soft_only_while_walking_or_running() {
        use crate::ai::movement::Motion;
        use crate::ai::movement::movement_controller::MovementController;
        for (motion, running, soft) in [
            (Motion::Idle, false, false),
            (Motion::Moving, false, true),
            (Motion::Moving, true, true),
            (Motion::Stopping, false, false),
            (Motion::Turning, false, false),
        ] {
            let w = MovementController::<()> {
                motion,
                running,
                ..Default::default()
            };
            assert_eq!(w.stamps_soft(), soft, "{motion:?} running {running}");
            let mut g = open(20);
            let stamp = CreatureStamp {
                soft: w.stamps_soft(),
                ..at(5.0, 5.0, PERSONAL_SPACE)
            };
            place_obstacle_on(&mut g, 1, false, true, stamp);
            let cores = count(&g, |b| b & KIND_MASK == KIND_STANDING);
            assert_eq!(cores, if soft { 0 } else { 4 }, "{motion:?} running {running}");
            assert!(count(&g, |b| b >> RING_SHIFT != 0) > 0, "{motion:?}: a ring either way");
        }
    }

    /// 0x006A3BF4..0x006A3C05: the ghost byte is +0xC90 != 0: a ghost's core is kind 5 and it has no ring.
    #[test]
    fn place_obstacle_0x006a3bc0_carries_the_ghost_flag() {
        let mut g = open(20);
        let ghost = CreatureStamp {
            ghost: true,
            ..at(5.0, 5.0, PERSONAL_SPACE)
        };
        place_obstacle_on(&mut g, 1, false, true, ghost);
        assert_eq!(g.creature_stamp(1).map(|s| s.ghost), Some(true));
        assert_eq!(count(&g, |b| b & KIND_MASK == KIND_GHOST), 4);
        assert_eq!(count(&g, |b| b & KIND_MASK == KIND_STANDING), 0);
        assert_eq!(count(&g, |b| b >> RING_SHIFT != 0), 0);
    }

    /// 0x006A3BD2 reads the byte +0x2C5 alone, not `CCObject::IsActive` (0x00699FA0, which also asks +0x421): a creature
    /// whose deactivation is pending is active still and places its stamp; once the byte is clear it places none.
    #[test]
    fn place_obstacle_0x006a3bc0_asks_the_active_byte_alone_not_a_pending_deactivation() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, crate::math::Vec3::new(5.0, 5.0, 0.0));
        let o = w.get_mut(c).unwrap();
        o.active = true;
        o.deactivating = true;
        assert!(!o.is_active(), "IsActive answers false with the deactivation pending");
        let stands = at(5.0, 5.0, PERSONAL_SPACE);
        let mut g = open(20);
        place_obstacle_on(&mut g, c, false, o.active, stands);
        assert_eq!(g.creature_stamp(c), Some(&stands));
        assert_eq!(count(&g, |b| b & KIND_MASK == KIND_STANDING), 4);
        o.active = false;
        o.deactivating = false;
        place_obstacle_on(&mut g, c, false, o.active, at(7.0, 7.0, PERSONAL_SPACE));
        assert_eq!(
            g.creature_stamp(c),
            Some(&stands),
            "inactive: nothing placed, the old stamp not lifted"
        );
    }

    /// `SetObstacle` (0x00A629F0) lifts first (0x00A629FC): placing again moves the stamp, the old cells back to kind 1 and
    /// no second core left behind.
    #[test]
    fn place_obstacle_0x006a3bc0_lifts_the_old_stamp_first() {
        let mut g = open(20);
        let before = g.bytes.clone();
        place_obstacle_on(&mut g, 1, false, true, at(3.0, 3.0, PERSONAL_SPACE));
        place_obstacle_on(&mut g, 1, false, true, at(7.0, 7.0, PERSONAL_SPACE));
        assert_eq!(g.kind(6, 6), 1);
        assert_eq!(g.kind(14, 14), KIND_STANDING);
        assert_eq!(count(&g, |b| b & KIND_MASK == KIND_STANDING), 4);
        g.lift_creature(1);
        assert_eq!(g.bytes, before);
    }

    /// `MovementController::SetState` (0x00A63800) does no stamp work: a walk cancelled where the creature stands (RequestStop
    /// 0x00A63AC0 without StopMovement) keeps its soft stamp, and a creature setting off keeps its hard one, until it moves.
    #[test]
    fn place_obstacle_0x006a3bc0_is_not_called_by_a_change_of_state_alone() {
        let soft = CreatureStamp {
            soft: true,
            ..at(5.0, 5.0, PERSONAL_SPACE)
        };
        let hard = at(5.0, 5.0, PERSONAL_SPACE);
        assert!(!CreatureStamp::placed_again(Some(&soft), &hard, false));
        assert!(!CreatureStamp::placed_again(Some(&hard), &soft, false));
    }

    /// `CCCreature::OnPositionChanged` (0x006B5EF0's tail), `SetGhost` (0x006BBFC0) and the placements of a creature with no
    /// stamp (AddToArea 0x006B3070, SetActive 0x006B5D90, a revive 0x006B3690) each place; a new PersonalSpace alone does not
    /// (`SetRadius` 0x006A2A40 is no PlaceObstacle).
    #[test]
    fn place_obstacle_0x006a3bc0_follows_a_move_the_ghost_flag_and_a_first_placement() {
        let placed = at(5.0, 5.0, PERSONAL_SPACE);
        assert!(CreatureStamp::placed_again(
            Some(&placed),
            &at(5.25, 5.0, PERSONAL_SPACE),
            false
        ));
        let ghost = CreatureStamp { ghost: true, ..placed };
        assert!(CreatureStamp::placed_again(Some(&placed), &ghost, false));
        assert!(CreatureStamp::placed_again(None, &placed, false));
        let bigger = at(5.0, 5.0, PERSONAL_SPACE * 2.0);
        assert!(!CreatureStamp::placed_again(Some(&placed), &bigger, false));
    }

    /// `MovementPath::SetRadius` (0x00A62730): a bigger PersonalSpace on a placed stamp replaces its record with no lift
    /// (0x00A6277D) and fills it with 0xFF (0x00A627AE), so the next Lift takes back the whole circle, a kind-6 cell another
    /// creature stamped included (issue #458); without a growth, Lift takes back only what the stamp wrote.
    #[test]
    fn set_radius_0x00a62730_makes_the_next_lift_take_the_whole_circle() {
        /// Fixture: a human's PersonalSpace.
        const HUMAN: f32 = 0.35;
        /// Fixture: an ogre's, bigger, so the record grows.
        const OGRE: f32 = 1.5;
        /// Fixture: the cells on a side of the grid.
        const SIDE: i32 = 20;
        /// Fixture: a cell corner both creatures stand on, so each core is the four cells about it.
        const CORNER: f32 = 5.0;
        /// Fixture: the cells of that core.
        const CORE: usize = 4;
        let standing = |g: &WalkGrid| count(g, |b| b & KIND_MASK == KIND_STANDING);
        for grows in [false, true] {
            let mut g = open(SIDE);
            // Creature 2 stands first; creature 1's core is the same cells, already 6, so its stamp does not record them.
            /// Fixture: the creature that stands first.
            const FIRST: u32 = 2;
            g.place_creature(FIRST, at(CORNER, CORNER, HUMAN));
            g.set_radius(1, HUMAN);
            g.place_creature(1, at(CORNER, CORNER, HUMAN));
            assert_eq!(standing(&g), CORE);
            if grows {
                g.set_radius(1, OGRE);
            }
            g.lift_creature(1);
            assert_eq!(standing(&g), if grows { 0 } else { CORE }, "grows {grows}");
        }
    }

    /// Whether creature 1's next lift takes back the whole circle (a record SetRadius filled with 0xFF): creature 2 stands
    /// first on the cell creature 1 is then placed on, so creature 1's own record leaves that kind-6 cell, and only a whole
    /// record takes it back. `before` runs between the first SetRadius and the placing, `after` between the placing and the
    /// lift.
    fn lift_is_whole(first: f32, before: &[f32], after: &[f32]) -> bool {
        let mut g = open(20);
        let middle = at(5.25, 5.25, 0.0);
        g.place_creature(2, middle);
        g.set_radius(1, first);
        for &ps in before {
            g.set_radius(1, ps);
        }
        g.place_creature(1, middle);
        for &ps in after {
            g.set_radius(1, ps);
        }
        g.lift_creature(1);
        g.kind(10, 10) == KIND_LIFTED
    }

    /// Fixture: a PersonalSpace a little over a human's whose record is the human's 4 bytes (r 0.24 + 1.0: side 5).
    const SAME_RECORD: f32 = 0.4;
    /// Fixture: a PersonalSpace whose record is 5 bytes (r 0.3 + 1.0: side 6, 36 bits).
    const ONE_BYTE_MORE: f32 = 0.5;
    /// Fixture: an ogre's PersonalSpace, a much bigger record.
    const OGRE: f32 = 1.5;

    fn record_of(ps: f32) -> i32 {
        // On a test grid, of half-metre cells.
        get_stamp_record_size(Some(&open(4)), at(0.0, 0.0, ps).radius() + RECORD_MARGIN)
    }

    /// `MovementPath::SetRadius` (0x00A62730): the record asked for is GetStampRecordSize (0x00A468F0, CALL at 0x00A62766) of
    /// the radius plus 1.0 (FADD at 0x00A62754): a bigger PersonalSpace whose record has as many bytes grows nothing, one
    /// whose record has a byte more does.
    #[test]
    fn set_radius_0x00a62730_asks_the_record_of_the_radius_plus_a_metre() {
        assert_eq!(record_of(PERSONAL_SPACE), 4);
        assert_eq!(record_of(SAME_RECORD), 4);
        assert_eq!(record_of(ONE_BYTE_MORE), 5);
        assert!(!lift_is_whole(PERSONAL_SPACE, &[], &[SAME_RECORD]));
        assert!(lift_is_whole(PERSONAL_SPACE, &[], &[ONE_BYTE_MORE]));
    }

    /// `MovementPath::SetRadius` (0x00A62730): a record is never shrunk (JLE at 0x00A62776): a smaller PersonalSpace changes
    /// nothing, and the record stays the big one, so a later SetRadius back up to it does not grow it either.
    #[test]
    fn set_radius_0x00a62730_never_shrinks_the_record() {
        assert!(!lift_is_whole(OGRE, &[], &[PERSONAL_SPACE]));
        assert!(!lift_is_whole(OGRE, &[PERSONAL_SPACE], &[OGRE]));
    }

    /// `MovementPath::SetRadius` (0x00A62730): a growth keeps the new size (+0x4C = BL at 0x00A627A1), which later calls
    /// compare against: the same PersonalSpace again does not grow the record a second time.
    #[test]
    fn set_radius_0x00a62730_keeps_the_grown_size() {
        assert!(!lift_is_whole(PERSONAL_SPACE, &[OGRE], &[OGRE]));
        assert!(lift_is_whole(PERSONAL_SPACE, &[ONE_BYTE_MORE], &[OGRE]));
    }

    /// `MovementPath::SetRadius` (0x00A62730): a growth with no stamp placed (+0x40 clear, JZ at 0x00A627AE) fills nothing,
    /// so the stamp placed after lifts only the cells it wrote.
    #[test]
    fn set_radius_0x00a62730_a_growth_with_no_stamp_placed_fills_nothing() {
        assert!(!lift_is_whole(PERSONAL_SPACE, &[OGRE], &[]));
    }

    /// `CCCreature::SetupMovementPath` (0x006A2A40): the radius handed to SetRadius is 0.6 x PersonalSpace (0x00B0F500) raised
    /// to 0.1 (0x00AE7D70) where the product is below it; the stamp and the pathfinder's mover take the same one.
    #[test]
    fn setup_movement_path_0x006a2a40_radius_is_six_tenths_of_the_personal_space_and_at_least_a_tenth() {
        assert!((at(0.0, 0.0, 0.35).radius() - 0.21).abs() < 1e-6);
        assert!((at(0.0, 0.0, 0.5).radius() - 0.3).abs() < 1e-6);
        assert!((at(0.0, 0.0, 1.0).radius() - RADIUS_FACTOR).abs() < 1e-6);
        assert_eq!(at(0.0, 0.0, 0.0).radius(), MIN_RADIUS);
        assert_eq!(at(0.0, 0.0, 0.1).radius(), MIN_RADIUS);
        for ps in [0.0, 0.1, 0.35, 0.5, 1.5] {
            let mover = Mover {
                size: ps,
                ..Mover::default()
            };
            assert_eq!(mover.stamp_radius(), at(0.0, 0.0, ps).radius(), "ps {ps}");
        }
    }

    /// `CCCreature::SetupMovementPath` (0x006A2A40) only sets the radius (SetRadius 0x00A62730): it places nothing, so a creature
    /// with no stamp still has none, and a placed stamp keeps its place and old size after a growth until it is placed again.
    #[test]
    fn setup_movement_path_0x006a2a40_places_and_moves_no_stamp() {
        let mut g = open(20);
        let before = g.bytes.clone();
        g.set_radius(1, 1.5);
        assert_eq!(g.bytes, before);
        assert!(g.creature_stamp(1).is_none());
        let human = at(5.0, 5.0, PERSONAL_SPACE);
        g.place_creature(1, human);
        let placed = g.bytes.clone();
        g.set_radius(1, PERSONAL_SPACE * 4.0);
        assert_eq!(g.bytes, placed);
        assert_eq!(g.creature_stamp(1), Some(&human));
    }

    /// The index of a cell in a square grid of `side` cells.
    fn cell(side: i32, row: i32, column: i32) -> usize {
        (row * side + column) as usize
    }

    /// `StampCreature` (0x00A469C0): the cell the point is in by RowOfPoint and ColumnOfPoint is core whatever its distance
    /// (0x00A46B15). A point below the grid's base reads column 0 (0x00A4942F), so a creature west of the grid stamps that cell
    /// 3 m off, and no other.
    #[test]
    fn stamp_creature_0x00a469c0_the_points_own_cell_is_core_whatever_its_distance() {
        let mut g = open(20);
        g.place_creature(1, at(-3.0, 5.25, PERSONAL_SPACE));
        assert_eq!(g.kind(10, 0), KIND_STANDING);
        assert_eq!(count(&g, |b| b & KIND_MASK == KIND_STANDING), 1);
        assert_eq!(count(&g, |b| b >> RING_SHIFT != 0), 0);
    }

    /// `StampCreature` (0x00A469C0): another cell is core where its middle (index x cell + padding + base, 0x00A493B0) is within
    /// the radius (0x00A46B6C), or where d^2 - r^2 is under cell^2 x 0.5 (0x00A46B7B, strict).
    #[test]
    fn stamp_creature_0x00a469c0_a_cell_is_core_within_the_radius_or_half_a_cell_squared_past_it() {
        // The smallest radius, 0.1: the east neighbour's middle (5.75) 0.35 off, d^2 - r^2 = 0.1125 < 0.125: core.
        let mut g = open(20);
        g.place_creature(1, at(5.4, 5.25, 0.0));
        assert_eq!(g.kind(10, 10), KIND_STANDING);
        assert_eq!(g.kind(10, 11), KIND_STANDING);
        assert_eq!(count(&g, |b| b & KIND_MASK == KIND_STANDING), 2);
        // 0.38 off: d^2 - r^2 = 0.1344, past 0.125: the own cell alone.
        let mut g = open(20);
        g.place_creature(1, at(5.37, 5.25, 0.0));
        assert_eq!(g.kind(10, 11), KIND_LIFTED);
        assert_eq!(count(&g, |b| b & KIND_MASK == KIND_STANDING), 1);
        // A radius of 0.6 at a cell's middle: the four neighbours 0.5 off are within it; the diagonals (d^2 0.5, 0.14 past
        // r^2) and the cells 1 m off (0.64 past) are not.
        let mut g = open(20);
        g.place_creature(1, at(5.25, 5.25, 1.0));
        for (row, column) in [(10, 10), (9, 10), (11, 10), (10, 9), (10, 11)] {
            assert_eq!(g.kind(row, column), KIND_STANDING, "({row}, {column})");
        }
        assert_eq!(count(&g, |b| b & KIND_MASK == KIND_STANDING), 5);
    }

    /// `StampCreature` (0x00A469C0): a cell past the core and within the radius plus the band (1.0 hard, 0.5 soft: 0x00AE7104)
    /// gets a ring step (0x00A46B85); a ghost has no ring (0x00A46B8E), and a soft stamp's core is a counter step too.
    #[test]
    fn stamp_creature_0x00a469c0_the_ring_reaches_the_band_past_the_radius_and_a_ghost_has_none() {
        // Radius 0.1 at the middle of (10, 10): hard reach 1.1, soft 0.6.
        let middle = at(5.25, 5.25, 0.0);
        let mut g = open(20);
        g.place_creature(1, middle);
        assert_eq!(g.kind(10, 10), KIND_STANDING);
        assert_eq!(g.ring_of(10, 10), 0);
        assert_eq!(g.ring_of(10, 11), 1);
        assert_eq!(g.ring_of(10, 12), 1, "1.0 off, within 1.1");
        assert_eq!(g.ring_of(11, 12), 0, "d^2 1.25, past 1.21");
        assert_eq!(g.ring_of(10, 13), 0);

        let soft = CreatureStamp { soft: true, ..middle };
        let mut g = open(20);
        g.place_creature(1, soft);
        assert_eq!(g.kind(10, 10), KIND_LIFTED, "a soft stamp writes no kind");
        assert_eq!(g.ring_of(10, 10), 1);
        assert_eq!(g.ring_of(10, 11), 1, "0.5 off, within 0.6");
        assert_eq!(g.ring_of(11, 11), 0, "d^2 0.5, past 0.36");
        assert_eq!(g.ring_of(10, 12), 0);

        let ghost = CreatureStamp { ghost: true, ..middle };
        let mut g = open(20);
        g.place_creature(1, ghost);
        assert_eq!(g.kind(10, 10), KIND_GHOST);
        assert_eq!(count(&g, |b| b >> RING_SHIFT != 0), 0);

        let mut g = open(20);
        g.place_creature(1, CreatureStamp { soft: true, ..ghost });
        assert_eq!(g.ring_of(10, 10), 1, "a soft ghost's core is a counter step");
        assert_eq!(g.ring_of(10, 11), 0);
        assert_eq!(count(&g, |b| b & KIND_MASK == KIND_GHOST), 0);
    }

    /// `StampCreature` (0x00A469C0): a hard core is given kind 6, 5 for a ghost (`SETZ; ADD AL,5` at 0x00A46C2C), by
    /// `SetCellKind` (0x00A49550), which keeps the byte's top bits.
    #[test]
    fn stamp_creature_0x00a469c0_a_hard_core_takes_kind_6_or_5_for_a_ghost_keeping_the_top_bits() {
        for (ghost, kind) in [(false, KIND_STANDING), (true, KIND_GHOST)] {
            let mut g = open(20);
            g.bytes[cell(20, 10, 10)] = (2 << RING_SHIFT) | 3;
            g.place_creature(
                1,
                CreatureStamp {
                    ghost,
                    ..at(5.25, 5.25, 0.0)
                },
            );
            assert_eq!(g.kind(10, 10), kind, "ghost {ghost}");
            assert_eq!(g.ring_of(10, 10), 2, "ghost {ghost}");
        }
    }

    /// `StampCreature` (0x00A469C0): a cell of kind 7 and up, or already 6, is neither written nor recorded (0x00A46BD6,
    /// 0x00A46BDF): a ghost over a standing creature leaves its cell 6, and the ghost's lift leaves it so.
    #[test]
    fn stamp_creature_0x00a469c0_a_ghost_over_a_standing_creature_leaves_its_kind_6() {
        let mut g = open(20);
        let middle = at(5.25, 5.25, 0.0);
        g.place_creature(1, middle);
        g.place_creature(2, CreatureStamp { ghost: true, ..middle });
        assert_eq!(g.kind(10, 10), KIND_STANDING);
        g.lift_creature(2);
        assert_eq!(g.kind(10, 10), KIND_STANDING);
        g.lift_creature(1);
        assert_eq!(g.kind(10, 10), KIND_LIFTED);
    }

    /// `StampCreature` (0x00A469C0) with `AddRingCounter` (0x00A491A0): each stamp steps a ring cell's counter, which stops at
    /// 3, and leaves the cell's kind as it was.
    #[test]
    fn stamp_creature_0x00a469c0_a_ring_step_stops_at_3_and_leaves_the_kind() {
        let mut g = open(20);
        g.set_kind(10, 11, 3);
        let soft = CreatureStamp {
            soft: true,
            ..at(5.25, 5.25, 0.0)
        };
        for id in 1..=2 {
            g.place_creature(id, soft);
        }
        assert_eq!(g.ring_of(10, 11), 2);
        for id in 3..=5 {
            g.place_creature(id, soft);
        }
        assert_eq!(g.ring_of(10, 11), RING_MAX);
        assert_eq!(g.kind(10, 11), 3);
    }

    /// `AddRingCounter` (0x00A491A0): each step adds one to the ring counter while it is under 3 (`CMP EAX,3; JGE` at
    /// 0x00A491D3), and a step at 3 leaves it 3.
    #[test]
    fn add_ring_counter_0x00a491a0_steps_by_one_and_stays_at_3() {
        let mut g = open(20);
        let soft = CreatureStamp {
            soft: true,
            ..at(5.25, 5.25, 0.0)
        };
        for (id, counter) in [(1, 1), (2, 2), (3, RING_MAX), (4, RING_MAX)] {
            g.place_creature(id, soft);
            assert_eq!(g.ring_of(10, 11), counter, "stamp {id}");
        }
    }

    /// `AddRingCounter` (0x00A491A0): the step keeps the byte's low six bits, the kind and the placeable counter (bits 4 and 5)
    /// alike (`AND DL,0x3f; OR` at 0x00A491E1).
    #[test]
    fn add_ring_counter_0x00a491a0_keeps_the_low_six_bits() {
        let mut g = open(20);
        let i = cell(20, 10, 11);
        let low = (2 << 4) | 3;
        g.bytes[i] = low;
        let soft = CreatureStamp {
            soft: true,
            ..at(5.25, 5.25, 0.0)
        };
        for id in 1..=4 {
            g.place_creature(id, soft);
            assert_eq!(g.bytes[i] & 0x3F, low, "stamp {id}");
        }
        assert_eq!(g.bytes[i] >> RING_SHIFT, RING_MAX);
    }

    /// `LiftObstacle` (0x00A627D0): the stamp is taken back as it was placed (StampCreature in lift mode, PUSH 1 at
    /// 0x00A62808, with its stored position, radius, ghost and soft flags), hard, soft or a ghost's: the grid is as before.
    #[test]
    fn lift_obstacle_0x00a627d0_takes_back_the_stamp_as_placed() {
        let middle = at(5.25, 5.25, PERSONAL_SPACE);
        for stamp in [
            middle,
            CreatureStamp { soft: true, ..middle },
            CreatureStamp { ghost: true, ..middle },
            CreatureStamp {
                ghost: true,
                soft: true,
                ..middle
            },
        ] {
            let mut g = open(20);
            let before = g.bytes.clone();
            g.place_creature(1, stamp);
            assert_ne!(g.bytes, before, "{stamp:?}");
            g.lift_creature(1);
            assert_eq!(g.bytes, before, "{stamp:?}");
        }
    }

    /// `LiftObstacle` (0x00A627D0) clears the placed byte (+0x40, 0x00A627E5): the creature has no stamp after, and a second
    /// lift does nothing, not even to another creature's stamp on the same cells.
    #[test]
    fn lift_obstacle_0x00a627d0_a_second_lift_does_nothing() {
        let mut g = open(20);
        let middle = at(5.25, 5.25, PERSONAL_SPACE);
        g.place_creature(1, middle);
        g.lift_creature(1);
        assert!(g.creature_stamp(1).is_none());
        g.place_creature(2, middle);
        let placed = g.bytes.clone();
        g.lift_creature(1);
        assert_eq!(g.bytes, placed);
        assert_eq!(g.creature_stamp(2), Some(&middle));
    }

    /// `LiftObstacle` (0x00A627D0) on a creature with no placed stamp (+0x40 clear, JZ at 0x00A627DD) changes nothing.
    #[test]
    fn lift_obstacle_0x00a627d0_without_a_placed_stamp_changes_nothing() {
        let mut g = open(20);
        g.place_creature(2, at(5.0, 5.0, PERSONAL_SPACE));
        let placed = g.bytes.clone();
        g.lift_creature(1);
        assert_eq!(g.bytes, placed);
    }

    /// `LiftObstacle` (0x00A627D0) lifts at the radius stored when the stamp was placed (+0x44), not at one `SetRadius`
    /// (0x00A62730) has set since: after a growth it takes back the whole circle of the stamp as placed and no cell past it.
    #[test]
    fn lift_obstacle_0x00a627d0_lifts_at_the_radius_placed_not_a_grown_one() {
        let mut g = open(20);
        // 1.5 m east of the stamp: past a human's reach (1.21) and within an ogre's (0.9 + 1.0).
        let far = cell(20, 10, 13);
        let marked = (1 << RING_SHIFT) | KIND_STANDING;
        g.bytes[far] = marked;
        let before = g.bytes.clone();
        g.place_creature(1, at(5.25, 5.25, PERSONAL_SPACE));
        g.set_radius(1, 1.5);
        g.lift_creature(1);
        assert_eq!(g.bytes[far], marked);
        assert_eq!(g.bytes, before);
    }

    /// `SetObstacle` (0x00A629F0) lifts the old stamp first (LiftObstacle at 0x00A629FC): placed at a new spot, the creature
    /// leaves nothing at the old one.
    #[test]
    fn set_obstacle_0x00a629f0_lifts_the_old_stamp_first() {
        let mut g = open(20);
        let before = g.bytes.clone();
        g.place_creature(1, at(3.25, 3.25, PERSONAL_SPACE));
        g.place_creature(1, at(7.25, 7.25, PERSONAL_SPACE));
        assert_eq!(g.kind(6, 6), KIND_LIFTED);
        assert_eq!(g.ring_of(6, 7), 0);
        assert_eq!(g.kind(14, 14), KIND_STANDING);
        g.lift_creature(1);
        assert_eq!(g.bytes, before);
    }

    /// `SetObstacle` (0x00A629F0) writes the new stamp at the place given with its ghost (+0x4D) and soft (+0x4E) flags
    /// (StampCreature in place mode, PUSH 0 at 0x00A62A7C): a ghost's core is kind 5, a soft stamp writes counters only.
    #[test]
    fn set_obstacle_0x00a629f0_stamps_at_the_place_with_the_flags_given() {
        let middle = at(7.25, 7.25, PERSONAL_SPACE);
        let mut g = open(20);
        g.place_creature(1, CreatureStamp { ghost: true, ..middle });
        assert_eq!(g.kind(14, 14), KIND_GHOST);
        assert_eq!(g.ring_of(14, 15), 0);
        g.place_creature(1, CreatureStamp { soft: true, ..middle });
        assert_eq!(g.kind(14, 14), KIND_LIFTED);
        assert_eq!(g.ring_of(14, 14), 1);
        assert_eq!(g.ring_of(14, 15), 1);
        g.place_creature(1, middle);
        assert_eq!(g.kind(14, 14), KIND_STANDING);
        assert_eq!(g.ring_of(14, 14), 0);
    }

    /// `SetObstacle` (0x00A629F0) starts the record afresh (the memset at 0x00A62A4E): a record `SetRadius` filled with 0xFF
    /// is spent by the lift before it, and the new stamp's lift takes back only what the new stamp wrote, so another
    /// creature's kind-6 core under it survives.
    #[test]
    fn set_obstacle_0x00a629f0_starts_a_fresh_record() {
        let mut g = open(20);
        let shared = at(5.25, 5.25, PERSONAL_SPACE);
        g.place_creature(2, shared);
        g.place_creature(1, at(8.25, 8.25, PERSONAL_SPACE));
        g.set_radius(1, 1.5);
        g.place_creature(1, shared);
        g.lift_creature(1);
        assert_eq!(g.kind(10, 10), KIND_STANDING, "creature 2's core");
    }

    /// `SetObstacle` (0x00A629F0) marks the stamp placed (+0x40 = 1 at 0x00A62A56): the readers see the new stamp, and a
    /// lift takes it back.
    #[test]
    fn set_obstacle_0x00a629f0_leaves_the_stamp_placed() {
        let mut g = open(20);
        let before = g.bytes.clone();
        let stamp = at(5.25, 5.25, PERSONAL_SPACE);
        g.place_creature(1, stamp);
        assert_eq!(g.creature_stamp(1), Some(&stamp));
        assert_eq!(g.stamped_creatures().collect::<Vec<_>>(), vec![1]);
        g.lift_creature(1);
        assert!(g.creature_stamp(1).is_none());
        assert_eq!(g.bytes, before);
    }

    /// `StampCreature` (0x00A469C0) lifting: a recorded hard core cell goes to kind 1 only while it is still 5 or 6
    /// (0x00A46C74), and a ring cell's counter steps down with a floor at 0 (`RemoveRingCounter` 0x00A491F0).
    #[test]
    fn stamp_creature_0x00a469c0_a_lift_takes_back_only_a_kind_still_5_or_6_and_floors_the_counter() {
        let mut g = open(20);
        g.place_creature(1, at(5.25, 5.25, 0.0));
        g.set_kind(10, 10, 8);
        let i = cell(20, 10, 12);
        g.bytes[i] &= !(3 << RING_SHIFT);
        g.lift_creature(1);
        assert_eq!(g.kind(10, 10), 8, "a wall set since is not taken back");
        assert_eq!(g.ring_of(10, 12), 0, "no wrap below 0");
        assert_eq!(g.ring_of(10, 11), 0);
    }

    /// `StampCreature` (0x00A469C0): a cell the placing skipped (kind 6 already) is not in the record, so the lift leaves it,
    /// unless `SetRadius` (0x00A62730) filled the record with 0xFF, when the lift takes it back as well.
    #[test]
    fn stamp_creature_0x00a469c0_a_skipped_cell_is_left_by_the_lift_unless_the_record_is_whole() {
        for grows in [false, true] {
            let mut g = open(20);
            let middle = at(5.25, 5.25, 0.0);
            g.place_creature(1, middle);
            g.place_creature(2, middle);
            if grows {
                g.set_radius(2, 1.5);
            }
            g.lift_creature(2);
            assert_eq!(
                g.kind(10, 10),
                if grows { KIND_LIFTED } else { KIND_STANDING },
                "grows {grows}"
            );
        }
    }

    #[test]
    fn a_standing_human_makes_a_core_of_kind_6_and_a_ring_about_it() {
        let mut g = open(20);
        // The middle of a cell: the core is that cell alone (the neighbours' middles are 0.5 m off, past 0.41).
        g.place_creature(1, at(5.25, 5.25, 0.35));
        let core = count(&g, |b| b & 0x0F == 6);
        let ring = count(&g, |b| b >> 6 != 0);
        assert_eq!(core, 1);
        assert!(ring > 8 && ring < 40, "{ring}");
        // The ring is all outside the core.
        assert_eq!(count(&g, |b| b & 0x0F == 6 && b >> 6 != 0), 0);
        assert_eq!(g.creature_stamp(1).map(|s| s.soft), Some(false));
    }

    #[test]
    fn at_a_corner_the_core_is_four_cells() {
        let mut g = open(20);
        g.place_creature(1, at(5.0, 5.0, 0.35));
        assert_eq!(count(&g, |b| b & 0x0F == 6), 4);
    }

    #[test]
    fn lifting_returns_kind_1_and_clears_the_ring() {
        let mut g = open(20);
        let before = g.bytes.clone();
        g.place_creature(1, at(5.0, 5.0, 0.45));
        g.lift_creature(1);
        assert_eq!(g.bytes, before);
        assert!(g.creature_stamp(1).is_none());
    }

    #[test]
    fn a_lift_writes_kind_1_whatever_the_cell_was() {
        let mut g = open(20);
        g.set_kind(10, 10, 3);
        g.place_creature(1, at(5.25, 5.25, 0.35));
        assert_eq!(g.kind(10, 10), 6);
        g.lift_creature(1);
        assert_eq!(g.kind(10, 10), 1);
    }

    #[test]
    fn placing_again_moves_the_stamp() {
        let mut g = open(20);
        let before = g.bytes.clone();
        g.place_creature(1, at(3.0, 3.0, 0.35));
        g.place_creature(1, at(7.0, 7.0, 0.35));
        assert_eq!(g.kind(6, 6), 1, "the old place is lifted");
        assert_eq!(g.kind(14, 14), 6);
        g.lift_creature(1);
        assert_eq!(g.bytes, before);
    }

    #[test]
    fn a_walking_creature_writes_counters_only_in_a_narrower_band() {
        let mut g = open(20);
        let mut walking = at(5.0, 5.0, 0.35);
        walking.soft = true;
        g.place_creature(1, walking);
        assert_eq!(count(&g, |b| b & 0x0F == 6 || b & 0x0F == 5), 0, "no kind");
        let soft_cells = count(&g, |b| b >> 6 != 0);
        g.lift_creature(1);
        g.place_creature(1, at(5.0, 5.0, 0.35));
        assert!(count(&g, |b| b >> 6 != 0) > soft_cells, "the hard band is wider");
        // A soft stamp blocks no straight walk.
        let mut g = open(20);
        g.place_creature(1, walking);
        assert!(g.direct(Vec2::new(1.0, 5.0), Vec2::new(9.0, 5.0), Mover::default()));
    }

    #[test]
    fn a_ghost_writes_kind_5_and_no_ring() {
        let mut g = open(20);
        let mut ghost = at(5.0, 5.0, 0.35);
        ghost.ghost = true;
        g.place_creature(1, ghost);
        assert_eq!(count(&g, |b| b & 0x0F == 5), 4);
        assert_eq!(count(&g, |b| b >> 6 != 0), 0);
    }

    #[test]
    fn cells_of_kind_7_and_up_are_skipped_and_a_second_stamper_records_nothing_where_it_finds_6() {
        let mut g = open(20);
        g.set_kind(10, 10, 8);
        g.set_kind(9, 10, 7);
        g.place_creature(1, at(5.0, 5.0, 0.35));
        assert_eq!(g.kind(10, 10), 8);
        assert_eq!(g.kind(9, 10), 7);
        // A second creature on the same cells finds them 6 and records nothing there: lifting the first clears them.
        g.place_creature(2, at(5.0, 5.0, 0.35));
        g.lift_creature(1);
        assert_eq!(
            g.kind(9, 9),
            1,
            "the engine's quirk: the second still stands there and its core is gone"
        );
    }

    #[test]
    fn the_ring_counter_saturates_at_3_and_lifts_in_steps() {
        let mut g = open(20);
        for id in 1..=5 {
            g.place_creature(id, at(5.0, 5.0, 0.35));
        }
        assert!(g.bytes.iter().all(|b| b >> 6 <= 3));
        for id in 1..=5 {
            g.lift_creature(id);
        }
        assert_eq!(count(&g, |b| b >> 6 != 0), 0, "a floor at 0, never wrapped");
    }

    #[test]
    fn the_readers_see_them() {
        let mut g = open(20);
        let human = Mover {
            size: 0.35,
            class: 0,
            budget: None,
        };
        let ghost = Mover {
            size: 0.35,
            class: 1,
            budget: None,
        };
        g.place_creature(1, at(5.0, 5.0, 0.35));
        // A straight line through it is refused, a ghost's is not.
        let (a, b) = (Vec2::new(1.0, 5.0), Vec2::new(9.0, 5.0));
        assert!(!g.direct(a, b, human));
        assert!(g.direct(a, b, ghost));
        // The search goes round it.
        let route = g.find_route(a, b, human).expect("a route");
        assert!(route.points.len() > 2, "{:?}", route.points);
        // Lifted in place for its own search, the grid is free to walk through; the stamp is back after, and a creature
        // with no stamp lifts nothing.
        let before = g.clone();
        assert!(g.with_lifted(1, |lifted| lifted.direct(a, b, human)));
        assert!(g.same_bytes(&before) && g.creature_stamp(1).is_some());
        assert!(!g.with_lifted(2, |same| same.direct(a, b, human)));
    }

    /// #429, the Wilds wolves: a wolf whose start lies inside another standing creature's hard stamp and crowd ring (two
    /// wolves 0.15 m apart, as the t12 pair at x about 912) is answered a whole route to the team waypoint, not a short
    /// or partial one. The engine's reading (DAOLib dev/PATHFINDING.md): RequestPath's IsFree(start) ignores kinds 5 and 6
    /// and the ring (0x00A46FC0, crowd check 0), the fine step needs only from-kind < 9 and to-kind < 8 (0x00A455C0), and
    /// the ring is read only for a wide mover. So neither the stamp nor the ring cuts the search. The grid is the Wilds
    /// pair's coordinates shifted by (-900, -970).
    #[test]
    fn a_start_inside_a_standing_creatures_stamp_and_ring_still_finds_the_whole_route() {
        let mut g = open(120);
        let wolf = Mover {
            size: 0.8,
            class: 0,
            budget: None,
        };
        let (start, goal) = (Vec2::new(12.0, 8.3), Vec2::new(29.1, 18.4));
        // The other wolf stands 0.15 m off, a hard stamp (not walking), its ring over the start; the mover's own stamp
        // is there too until RequestPath lifts it.
        g.place_creature(2, at(12.1, 8.2, 0.8));
        g.place_creature(1, at(12.0, 8.3, 0.8));
        let (r, c) = g.cell_of(start);
        assert!(g.kind(r, c) >= 5, "the start cell is stamped");
        for lift in [false, true] {
            let route = if lift {
                g.with_lifted(1, |lifted| lifted.find_route(start, goal, wolf))
            } else {
                g.find_route(start, goal, wolf)
            }
            .expect("a route");
            assert!(route.barred.is_none());
            let end = route.points.last().unwrap().xy();
            assert!(
                end.distance(goal) < 0.6,
                "the whole route reaches the waypoint, ended at {end:?}"
            );
            assert!(
                route.moved_start.is_none(),
                "the creature is not moved: a stamp is not a blocked start"
            );
        }
    }

    /// A wide mover (a bear, size 1.2) that starts in another creature's crowd ring has no first step: its first fine
    /// leg drops every ring cell and stops where it began. A walk with no route nodes does not end there: RunLeg
    /// (0x00A4D1F0) counts the short leg as a failed one and returns 3 with the search going, and the next leg starts from
    /// the walk's start again with the wide filter and the penalties off (0x00A4D3C0), so the bear is answered the whole
    /// route and not a two-point path to a spot short of the goal.
    #[test]
    fn a_wide_mover_starting_in_a_crowd_ring_is_answered_the_whole_route_by_the_leg_after_the_failed_one() {
        let mut g = open(120);
        let bear = Mover {
            size: 1.2,
            class: 0,
            budget: None,
        };
        assert!(bear.is_wide(g.cell));
        let (start, goal) = (Vec2::new(12.0, 8.3), Vec2::new(29.1, 18.4));
        g.place_creature(2, at(12.1, 8.2, 0.8));
        g.place_creature(1, at(12.0, 8.3, 1.2));
        let (route, direct) = g.with_lifted(1, |lifted| {
            (
                lifted.find_route(start, goal, bear).expect("a route"),
                lifted.direct(start, goal, bear),
            )
        });
        let end = route.points.last().unwrap().xy();
        assert!(
            end.distance(goal) < 0.6,
            "the whole route reaches the goal, ended at {end:?}"
        );
        assert!(route.points.len() > 2 || direct, "{:?}", route.points);
    }

    #[test]
    fn bears_are_wide_and_humans_are_not() {
        assert!(
            Mover {
                size: 1.0,
                class: 0,
                budget: None
            }
            .is_wide(0.5)
        );
        assert!(
            !Mover {
                size: 0.45,
                class: 0,
                budget: None
            }
            .is_wide(0.5)
        );
        assert!(
            !Mover {
                size: 0.35,
                class: 0,
                budget: None
            }
            .is_wide(0.5)
        );
        assert!(
            !Mover {
                size: 0.83,
                class: 0,
                budget: None
            }
            .is_wide(0.5)
        );
        assert!(
            Mover {
                size: 0.84,
                class: 0,
                budget: None
            }
            .is_wide(0.5)
        );
    }
}
