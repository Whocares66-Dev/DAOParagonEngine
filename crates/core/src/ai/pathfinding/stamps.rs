//! A creature's stamp on the walk grid, as the engine writes it (CCCreature::PlaceObstacle 0x006A3BC0, the obstacle
//! object's Place 0x00A629F0, Lift 0x00A627D0 and the stamper 0x00A469C0; lib-agent-2's reading, DAOLib's
//! dev/PATHFINDING.md section 12). This module is the one place the grid's creature bytes are written: kind 6 (kind 5
//! for a ghost) over the cells of the creature's footprint and the crowding ring (bits 6 and 7) about it. When a stamp
//! is placed, lifted and by whom is the stamps' sync's (`crate::ai::movement::creature_stamps`): the engine's life
//! events (a position change, a stop, a death, a revive, activation, the ghost flag) come to the same two calls here,
//! [`WalkGrid::place_creature`] and [`WalkGrid::lift_creature`].

use crate::ai::movement::path_search::{MIN_RADIUS, RADIUS_FACTOR, RECORD_MARGIN, get_stamp_record_size};
use crate::ai::pathfinding::grid::WalkGrid;
use crate::math::Vec2;
use std::collections::HashMap;

/// The ring's width past the radius, in metres: a hard stamp's, and a soft one's (the constant 0x00AE7104).
const HARD_BAND: f32 = 1.0;
const SOFT_BAND: f32 = 0.5;

/// The ring counter's top (the writer 0x00A491A0 saturates at 3).
const RING_MAX: u8 = 3;

/// A standing creature's core cell kind, which the stamper (`Pathfinding::World::StampCreature` 0x00A469C0) writes and
/// skips.
pub(super) const KIND_STANDING: u8 = 6;
/// A ghost's core cell kind: the stamper writes `!ghost + 5` (0x00A469C0).
pub(super) const KIND_GHOST: u8 = 5;
/// The kind Lift gives a core cell back (`SetCellKind(.., 1)` in 0x00A469C0).
const KIND_LIFTED: u8 = 1;
/// The first kind the stamper never stamps: it stamps a cell whose kind is under 7 and not 6 (0x00A469C0).
const KIND_UNSTAMPED_FROM: u8 = 7;
/// A cell byte's kind bits (`Pathfinding::Grid::CellKind` 0x00A49070: `AND AL, 0xf` at 0x00A4909F).
const KIND_MASK: u8 = 0x0F;
/// The shift of a cell byte's ring counter, its top two bits (`Pathfinding::Grid::CellRingCounter` 0x00A49240: `SHR
/// EAX, 0x6` at 0x00A49286).
const RING_SHIFT: u8 = 6;

/// The core's reach past the radius, in cells squared: a cell is core when its middle is within r^2 + cell^2 x 0.5 of
/// the point (the stamper's distance test, 0x00A469C0).
const CORE_CELL_SQUARED: f32 = 0.5;

/// What a creature's stamp is made from: where it stands, its apr_base PerSpace, whether it is a ghost
/// (`creature+0xC90`) and whether it walks or runs (state `+0xB20` 1 or 2: a soft stamp, counters only).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreatureStamp {
    pub position: Vec2,
    pub personal_space: f32,
    pub ghost: bool,
    pub soft: bool,
}

impl CreatureStamp {
    /// The radius of the footprint: [`Self::radius_of`] its PersonalSpace.
    pub fn radius(&self) -> f32 {
        Self::radius_of(self.personal_space)
    }

    /// The radius of a footprint of a PersonalSpace: max(0.6 x PersonalSpace, 0.1) (0x006A2A40).
    fn radius_of(personal_space: f32) -> f32 {
        (RADIUS_FACTOR * personal_space).max(MIN_RADIUS)
    }

    /// `CCCreature::PlaceObstacle` (0x006A3BC0): the stamp a creature places, `stamp` as it stands (its place `+0x120`,
    /// its ghost flag `+0xC90` and soft where its movement state `+0xB20` is 1 or 2,
    /// [`crate::ai::movement::movement_controller::MovementController::stamps_soft`]), or none: a dead creature
    /// (`IsDead`, slot 0x1D0, at 0x006A3BCC) or an inactive one (its byte `+0x2C5`, 0x006A3BD2) places nothing, and its
    /// stamp is left as it is. `active` is that byte alone ([`crate::world::state::activity::Activity::active`]), not
    /// `CCObject::IsActive` (0x00699FA0), which also asks `+0x421`: a creature whose deactivation is pending places
    /// still. The stamp is written by `MovementPath::SetObstacle` (0x00A629F0, [`WalkGrid::place_creature`]), which
    /// lifts the old one first; its owner, the creature's area (`+0x254`), is the grid it is placed on.
    ///
    /// Left: the callers that lift a stamp about a search and call this to put it back (`CCObject::RequestPath`
    /// 0x0073EA80, `CCCreature::MeleeRingSpot` 0x006A8EE0, `CSSubActionHandler::ChooseAwayGoal` 0x007A5450) write the
    /// lifted stamp again as it was ([`WalkGrid::with_lifted`]), where the exe's is made anew from the state then: a
    /// stamp left soft by a cancelled walk turns hard there. The movement state is the controller's, which those calls
    /// do not hold for the walk-to target.
    pub fn place_obstacle(dead: bool, active: bool, stamp: Self) -> Option<Self> {
        (!dead && active).then_some(stamp)
    }

    /// Whether a living, active creature's stamp is placed again now (`CCCreature::PlaceObstacle` 0x006A3BC0, which
    /// lifts first), `placed` the stamp it has, `now` the one it would place (its place, ghost flag and movement state
    /// as they are), `stopped` a `StopMovement` since the last placement. The callers of PlaceObstacle that are life
    /// events (DAOLib dev/ PATHFINDING.md section 12, "When"):
    /// - `CCCreature::StopMovement` (0x006A9430, at 0x006A9455), with either argument: the stop that ends a walk places
    ///   a hard stamp (its state then 3 or 0), a retarget's `StopMovement(false)` a soft one (its state still 1 or 2);
    /// - a position change (`CCCreature::OnPositionChanged` 0x006B5EF0's tail, 0x006B60A3);
    /// - the ghost flag (`SetGhost` 0x006BBFC0: lift, flip +0xC90, place);
    /// - no stamp at all: `AddToArea` (0x006B3070), `SetActive` (0x006B5D90) on, a revive (0x006B3690).
    ///
    /// A change of the movement state alone places nothing (`MovementController::SetState` 0x00A63800 does no stamp
    /// work): a walk cancelled mid-way (ClearAllCommands, `RequestStop` 0x00A63AC0 without StopMovement) keeps its soft
    /// stamp until the creature next moves, and a creature that sets off keeps its hard one until its first step.
    pub fn placed_again(placed: Option<&Self>, now: &Self, stopped: bool) -> bool {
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
    /// Its record was replaced while it was placed (`MovementPath::SetRadius` 0x00A62730 on a growth): the new buffer
    /// is filled with 0xFF (0x00A627AE, the placed byte +0x40 set), so the next Lift takes every cell of the circle
    /// back as if this stamp had written it (issue #458).
    whole: bool,
}

/// The creatures' placed stamps, by object, and the size of each creature's stamp record (`MovementPathData` +0x4C, the
/// byte SetRadius grows and never shrinks; kept across lifts, as the creature's movement path keeps it).
#[derive(Clone, Debug, Default)]
pub struct Creatures {
    placed: HashMap<u32, Footprint>,
    record_size: HashMap<u32, i32>,
    /// A buffer from a lifted stamp, reused by the next placement.
    spare_cells: Vec<(u32, Write)>,
}

impl WalkGrid {
    fn set_ring(&mut self, i: usize, counter: u8) {
        self.bytes[i] = (self.bytes[i] & 0x3F) | (counter << 6);
    }

    /// The cells the stamper visits for a stamp (0x00A469C0), each with what it writes there: the cells of the box
    /// about the point to the radius plus the ring's width, its corners and the point's own cell by `RowOfPoint` and
    /// `ColumnOfPoint` ([`Self::point_cell`]). The point's own cell is the core whatever its distance (0x00A46B15);
    /// another is the core where its middle is within r of the point or less than cell^2/2 past r^2 (0x00A46B7B,
    /// strict), given the kind for a hard stamp and a counter step for a soft one; one past it and within r + band is
    /// the ring, for a creature that is not a ghost. Placing and lifting walk the same cells. The box's cells off the
    /// grid are skipped: they hold nothing to write or lift.
    fn visit_stamp_cells(&mut self, stamp: CreatureStamp, mut visit: impl FnMut(&mut Self, usize, Write)) {
        let r = stamp.radius();
        let band = if stamp.soft { SOFT_BAND } else { HARD_BAND };
        let reach = r + band;
        let r2 = r * r;
        let core_past = self.cell * self.cell * CORE_CELL_SQUARED;
        let reach2 = reach * reach;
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
                let write = if core && !stamp.soft { Write::Kind } else { Write::Ring };
                visit(self, i, write);
            }
        }
    }

    /// Stamps a footprint (0x00A469C0, remove clear) over its visited cells. A cell of kind 7 and up, or already 6, is
    /// skipped and not recorded.
    fn stamp_footprint(&mut self, stamp: CreatureStamp) -> Footprint {
        let mut cells = std::mem::take(&mut self.creatures.spare_cells);
        self.visit_stamp_cells(stamp, |grid, i, write| {
            let kind = grid.bytes[i] & KIND_MASK;
            if kind >= KIND_UNSTAMPED_FROM || kind == KIND_STANDING {
                return;
            }
            match write {
                Write::Kind => {
                    grid.bytes[i] = (grid.bytes[i] & !KIND_MASK) | if stamp.ghost { KIND_GHOST } else { KIND_STANDING };
                }
                Write::Ring => {
                    let counter = (grid.bytes[i] >> RING_SHIFT).saturating_add(1).min(RING_MAX);
                    grid.set_ring(i, counter);
                }
            }
            cells.push((i as u32, write));
        });
        Footprint {
            stamp,
            cells,
            whole: false,
        }
    }

    /// Takes a footprint back (0x00A627D0): the cells its record holds, or, for a record of 0xFF (`SetRadius` on a
    /// growth, issue #458: every visited cell's bit set), every cell the stamp visits, another creature's kind-6 cells
    /// included. A core cell still 5 or 6 goes to kind 1, whatever the level had there; a ring cell's counter steps
    /// down to 0.
    fn unstamp_footprint(&mut self, footprint: &Footprint) {
        if footprint.whole {
            self.visit_stamp_cells(footprint.stamp, Self::unstamp_cell);
        } else {
            for &(i, write) in &footprint.cells {
                self.unstamp_cell(i as usize, write);
            }
        }
    }

    fn unstamp_cell(&mut self, i: usize, write: Write) {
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

    /// PlaceObstacle's Place (0x00A629F0): the creature's old stamp lifted first, then the new one written, so the
    /// stamp follows the creature. The record is zeroed for the new stamp (the memset of +0x48 in 0x00A629F0).
    pub fn place_creature(&mut self, object: u32, stamp: CreatureStamp) {
        self.lift_creature(object);
        let footprint = self.stamp_footprint(stamp);
        self.creatures.placed.insert(object, footprint);
    }

    /// `MovementPath::SetRadius` (0x00A62730, from `CCCreature::SetupMovementPath` 0x006A2A40 at 0x006A2A89, which
    /// BuildModel and SetLocation call): the creature's record is made the size a stamp of the new PersonalSpace needs,
    /// only where that is more than it has (0x00A62776). A bigger record is a new buffer: the old one is freed with no
    /// Lift (0x00A6277D), and where the creature is placed (+0x40) the new one is filled with 0xFF (0x00A627AE), so its
    /// next Lift takes back the whole circle of the stamp it has ([`Self::unstamp_footprint`]), other creatures' kind-6
    /// cells included. The placed stamp itself is not moved. A vanilla fault, kept for parity: issue #458.
    pub fn set_radius(&mut self, object: u32, personal_space: f32) {
        let radius = CreatureStamp::radius_of(personal_space);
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
        if let Some(mut footprint) = self.creatures.placed.remove(&object) {
            self.unstamp_footprint(&footprint);
            if footprint.cells.capacity() > self.creatures.spare_cells.capacity() {
                footprint.cells.clear();
                self.creatures.spare_cells = footprint.cells;
            }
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

    /// Runs `f` over the grid with a creature's own stamp lifted in place, then puts the stamp back as it was:
    /// RequestPath's `LiftObstacle` before its search (0x00A627D0 at 0x0073ED63) and `PlaceObstacle` after it whatever
    /// the answer (0x006A3BC0 at 0x0073EF7B), and the away goal's the same about its candidates (0x007A553C,
    /// 0x007A596D, 0x007A59A3). The stamp written again is the one lifted: where the call moved the creature
    /// (RequestPath's NearestFree start), the stamps' sync moves it after (`crate::ai::movement::creature_stamps`), as
    /// the engine's SetPosition does.
    pub fn with_lifted<T>(&mut self, object: u32, f: impl FnOnce(&Self) -> T) -> T {
        let Some(stamp) = self.creatures.placed.get(&object).map(|p| p.stamp) else {
            return f(self);
        };
        self.lift_creature(object);
        let out = f(self);
        self.place_creature(object, stamp);
        out
    }
}
