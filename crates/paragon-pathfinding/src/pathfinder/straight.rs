use crate::grid::STEP_HEIGHT;
use crate::grid::WalkGrid;
use crate::path_search::Mover;
use paragon_math::math::Vec2;
use paragon_math::math::Vec3;

impl WalkGrid {
    /// The straight-walk test (0x00A4BB80 through 0x00A46710/0x00A46760, flags 0 and 0; DAOLib dev/PATHFINDING.md
    /// section 3). Samples at t = 0, step, ... while t <= 1, the step half a cell of the segment's length (the end
    /// itself is a sample only if t lands on it); a sample's cell is trunc((v - padding - base) / cell + 0.5)
    /// (0x00A49410 for y, 0x00A49440 for x, the padding the grid's own AreaGridCellPadding, +0x38). At each sample: the
    /// cell's placeable counter non-zero fails; blocked are kind 8 and up, 7, kind 6 for a class 0 mover and kind 5 for
    /// any other. A wide mover (size over one cell) fails on any blocked cell of the 3 by 3; a narrow one fails if its
    /// own cell is blocked, else counts each blocked neighbour by direction in nine counters zeroed once for the whole
    /// line (0x00A4BCD8). A height step over 0.5 m between the cells of consecutive samples fails. Once, after the last
    /// sample and only if some neighbour was blocked, the ring 0, 1, 2, 5, 8, 7, 6, 3 of the 3 by 3 (row major) is
    /// walked for 12 steps, and four directions in a row with a count of 0 fail (0x00A4BE5E to 0x00A4BEF3): walls on
    /// one side refuse the line, walls on both sides let it through. This is RequestPath's own straight walk of its
    /// ends (`MovementPath::Direct(0, 0)` at 0x0073ED99): flags 0 and 0, the ends on one height (z 0 both), the mover's
    /// personal space the size `CCObject::RequestPath` (0x0073EA80) has just left in the pathfinder (daodecomp
    /// `CCObjectPath.cpp:63-64`) and its ghost flag the class; [`WalkGrid::straight_walk`] is the test whole.
    pub fn direct(&self, from: Vec2, to: Vec2, m: impl Into<Mover>) -> bool {
        let m = m.into();
        self.straight_walk(from.extend(0.0), to.extend(0.0), m.size, m.class, false, false)
    }

    /// `Pathfinding::Pathfinder::CanWalkStraight` (0x00A4BB80), as every caller reaches it (`Pathfinding::World::
    /// CanWalkStraight` 0x00A46710 and `CanWalkStraightInArea` 0x00A46760 on the grid of the area asked, none answering
    /// false; the search slice on its own grid): the test of [`WalkGrid::direct`] with the ends at their heights, for
    /// the pathfinder's mover size `mover_size` (+0xC4: the mover is wide when it is over the cell, 0x00A4BC2D) and
    /// stamp class `class` (+0xC0), and the two flags it takes after the points: `flag_a` lets a creature's stamp pass
    /// (kind 6 for class 0 and kind 5 for any other, 0x00A4BD78 and 0x00A4BD91) and `ignore_counter` leaves the
    /// placeable counter unasked (0x00A4BD2C). `CanWalkStraightInArea` (0x00A46760) from the look-ahead approach passes
    /// both.
    ///
    /// The size is the pathfinder's, not the asker's: `CCObject::RequestPath` (0x0073EA80) sets it to the creature's
    /// personal space (daodecomp `CCObjectPath.cpp:63-64`) and `Pathfinding::World::StepPath` (0x00A467A0) to the
    /// mover's stamp radius before a search slice, so a creature of personal space between one cell and 1 / 0.6 cells
    /// is wide to RequestPath's straight walk and narrow to the slice's.
    ///
    /// The step in t is half a cell over the line's length in three dimensions (`Vector3::Magnitude`'s sum of the whole
    /// difference, z too, 0x00A4BBDA-0x00A4BC08), while each sample moves half a cell along the line's unit on the
    /// ground (z cleared before `Vector3::Normalized`, 0x00A4BC76): a line that climbs takes more samples than its
    /// ground length holds, and they walk on past `to` by the difference.
    pub fn straight_walk(
        &self,
        from: Vec3,
        to: Vec3,
        mover_size: f32,
        class: u8,
        flag_a: bool,
        ignore_counter: bool,
    ) -> bool {
        const RING: [usize; 8] = [0, 1, 2, 5, 8, 7, 6, 3];

        let wide = mover_size > self.cell;
        let own_stamp = if class != 0 { 5 } else { 6 };
        let blocked = |r: i32, c: i32| {
            let kind = self.kind(r, c);
            kind >= 7 || (!flag_a && kind == own_stamp)
        };
        let length = (to - from).length();
        let step = if length > 0.0 { self.cell * 0.5 / length } else { 2.0 };
        let mut counts = [0u32; 9];
        let mut any_blocked = false;
        // The cell of the sample before: the first sample's own at the start (0x00A4BCC8, 0x00A4BCD0), then the last
        // sample's (0x00A4BE1B, 0x00A4BE1F).
        let mut previous: Option<(i32, i32)> = None;
        // The samples: the start, then the point moved each pass by half a cell along the unit of the line on the
        // ground (`Vector3::Normalized` 0x00451A30 at 0x00A4BC7C, scaled at 0x00A4BC90 to 0x00A4BCA7, added at
        // 0x00A4BE15).
        let stride = (to - from).xy().normalized() * (self.cell * 0.5);
        let mut at = from.xy();
        let mut t = 0.0f32;
        while t <= 1.0 {
            let p = at;
            at += stride;
            t += step;
            // A negative cell is taken as 0 (0x00A49410, 0x00A49440: DAOLib LY08, two readings).
            let (r, c) = self.point_cell(p);
            if previous == Some((r, c)) {
                continue;
            }
            if !ignore_counter && self.placeable_count(r, c) != 0 {
                return false;
            }
            // `CellHeightDifference` of the sample before's cell and this one's (0x00A4BDF1), more than 0.5 failing
            // (0x00A4BDF6-0x00A4BE01): off the grid or on a grid with no heights, every sample fails.
            if self.height_difference(previous.unwrap_or((r, c)), (r, c)) > STEP_HEIGHT {
                return false;
            }
            previous = Some((r, c));
            for dr in -1..=1 {
                for dc in -1..=1 {
                    if blocked(r + dr, c + dc) {
                        if wide || (dr == 0 && dc == 0) {
                            return false;
                        }
                        counts[((dr + 1) * 3 + dc + 1) as usize] += 1;
                        any_blocked = true;
                    }
                }
            }
        }
        if any_blocked {
            let mut run = 0;
            for step in 0..12 {
                run = if counts[RING[step % 8]] > 0 { 0 } else { run + 1 };
                if run >= 4 {
                    return false;
                }
            }
        }
        true
    }
}
