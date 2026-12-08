//! `GameModeExplore`'s box select: the drag and the list it marks.

use crate::game::party::selection::set_selection_list;
use crate::world::World;

/// The box select's list while a drag lasts (`GameModeExplore::RebuildDragSelection` 0x007121E0): the living members of
/// the active party, in its order (+0x234; `ForScript_IsDead` false, no controllable test), whose origin (+0x120), as
/// `project` puts it on the screen in whole pixels (the camera's slot +0x48 at 0x0071238E, its two ints; `None` where
/// its flag is clear, 0x007123A5: a point not in front of the camera, which is in no box), is in the box between the
/// drag's `start` (`s_dragSelectStart` 0x00C36010) and the `cursor` (`AxisPair(CursorPosition)` at 0x0071224C): its
/// left and top the two points' least, its width and height their spans (0x00712251-0x00712297), half-open
/// (integer `ContainsPointWithMargin` with no margin, 0x007123B4). With `inclusive` (input 49,
/// `InclusiveDragSelect`: IsDown at 0x0071220F) those already selected are taken too (`ForScript_IsControlled`
/// 0x007123D0, a vector-contains on the selection), wherever they are. The host marks each one for the glow
/// (`SetDragSelectHighlight` 0x0070C900). The list is the answer: the caller's is replaced, as the exe clears it first
/// (0x0071222E), and with no party (0x007122A2) it is empty, as with no members here.
///
/// Left: the scratch vector reserved to 9 (0x007122DC-0x007122EB, freed at 0x00712431), never read; the `s_default`
/// element for an index past the list (0x00712319), the index being under the list's own size (0x00712425); the skip of
/// a member id with no creature (0x00712330), [`crate::game::party::membership::members`] holding only creatures that
/// exist.
fn rebuild_drag_selection_into(
    world: &World,
    (corner, end): ([i32; 2], [i32; 2]),
    project: impl Fn(u32) -> Option<[i32; 2]>,
    inclusive: bool,
    list: &mut Vec<u32>,
) {
    // ContainsPointWithMargin (0x0070A9B0) uses signed ints, so keep whole pixels exact.
    let in_box = |m| project(m).is_some_and(|[x, y]| corner[0] <= x && x < end[0] && corner[1] <= y && y < end[1]);
    let party = world.party_state();
    let selected = party.selection.ids();
    list.clear();
    list.extend(party.membership.active().iter().copied().filter(|&m| {
        !world.creature_dead(m)
            && (in_box(m) || (inclusive && selected.contains(&m) && crate::game::combat::is_creature(world, m)))
    }));
}

/// The most twice the select hold's horizontal distance from its start may be without a box (`UpdateDragSelect`
/// 0x00712450: `CMP EAX, 0x7` at 0x00712589, `JLE` past the call at 0x0071258C).
const DRAG_SELECT_BEGIN: i32 = 7;

/// Whether the select hold, begun at `start` (`s_dragSelectStart` 0x00C36010) and now at `cursor`
/// (`AxisPair(CursorPosition)` at 0x00712575), begins the box: `UpdateDragSelect` (0x00712450) calls
/// `GameModeExplore::BeginDragSelect` (0x0070BDB0) once twice the horizontal distance exceeds [`DRAG_SELECT_BEGIN`] (4
/// pixels); x alone is loaded and compared (0x0071257A). BeginDragSelect sets the dragging flag (0x00C35E75), which
/// holds until the release (0x00712613); the box it puts at the start (0x0070BDE3) is given its corners
/// ([`drag_select_corners`]) in the same frame (0x00712654 -> 0x007126F2).
///
/// Left: the moved flag 0x00C35E76 it clears (0x0070BDBC), read only to set itself (0x007126B4-0x007126DF); the null
/// box test (0x0070BDD5), its one caller having returned on a null box (0x00712470).
fn begin_drag_select(start: [i32; 2], cursor: [i32; 2]) -> bool {
    cursor[0].wrapping_sub(start[0]).wrapping_abs().wrapping_mul(2) > DRAG_SELECT_BEGIN
}

/// The drag box's corners while it lasts (`UpdateDragSelect` 0x00712450, 0x0071267C-0x007126BF, handed
/// `SelectionBox::SetCorners` 0x00554E80 at 0x007126F2): the least and the greatest of the drag's `start` and the
/// `cursor` on each axis, top-left then bottom-right.
fn drag_select_corners(start: [i32; 2], cursor: [i32; 2]) -> ([i32; 2], [i32; 2]) {
    (
        [start[0].min(cursor[0]), start[1].min(cursor[1])],
        [start[0].max(cursor[0]), start[1].max(cursor[1])],
    )
}

/// The drag's start while it has none (`UpdateDragSelect::s_noDragStart`, 0x00C361D0 and 0x00C361D4, both set to -1 at
/// 0x007124EB on the first call). A cursor at it (`AxisPair(CursorPosition)` with no pointer) is no start either
/// (0x0071251B-0x0071252E).
const NO_DRAG_START: [i32; 2] = [-1, -1];

/// The explore mode's box select between frames (`GameModeExplore`'s statics): the drag's start (`s_dragSelectStart`
/// 0x00C36010), the dragging flag (`s_dragSelecting` 0x00C35E75), the list (`s_dragSelection` 0x00C36018) and whether
/// its members' drag-select byte (+0x430, `SetDragSelectHighlight` 0x0070C900) is set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DragSelect {
    start: Option<[i32; 2]>,
    dragging: bool,
    list: Vec<u32>,
    marked: bool,
}

impl DragSelect {
    /// A box being dragged (the dragging flag 0x00C35E75).
    pub fn dragging(&self) -> bool {
        self.dragging
    }

    /// The members whose drag-select byte is set (for the glow): the list as last marked, none once cleared.
    pub fn inside(&self) -> &[u32] {
        if self.marked { &self.list } else { &[] }
    }

    /// Whether the hold has a start (a cursor other than [`NO_DRAG_START`]).
    pub fn has_start(&self) -> bool {
        self.start.is_some()
    }

    /// One frame of `GameModeExplore::UpdateDragSelect` (0x00712450), given whether `DragSelect` (input 0x30) or
    /// `InclusiveDragSelect` (0x31) is `held`, the `cursor` (`AxisPair(CursorPosition)`, input 0x2B), whether the
    /// inclusive input is down and the members' screen pixels (`project`, for [`rebuild_drag_selection_into`]). Answers the
    /// box's corners where it is shown this frame (visible byte +0x78 set, 0x00712668), `None` where hidden
    /// (0x00712625).
    ///
    /// With no drag on, a hold with no start takes the cursor as its start (0x0071254C); one with a start begins the
    /// drag when [`begin_drag_select`] says so; no hold drops the start and clears the marks (0x00712630-0x0071264F).
    /// With a drag on, the hold rebuilds the list and marks it (0x007125AB-0x007125C5); the release clears the marks,
    /// gives the list to [`set_selection_list`] with the old selection dropped (0x00712603; an empty list changes
    /// nothing) and ends the drag with no start (0x00712608-0x0071261F). The list is kept after the release: a drag
    /// that begins and is released the next frame, never rebuilt, hands the last drag's list again.
    ///
    /// Left: the null selection box (0x00712470), the GUI system's constructor 0x00524240 always making it; the null
    /// party (0x007125E1), which [`set_selection_list`] meets as ids with no creature; the moved flag 0x00C35E76
    /// (0x007126B4-0x007126DF), set but never read to any end; the gate that only hides the box (0x0071248A-0x00712497:
    /// the camera controller's slot 0x40 false in a mode that is not combat), the explore controller's slot answering
    /// true and the caller running this in the explore and combat modes alone.
    pub fn update_drag_select(
        &mut self,
        world: &mut World,
        held: bool,
        cursor: [i32; 2],
        inclusive: bool,
        project: impl Fn(u32) -> Option<[i32; 2]>,
    ) -> Option<([i32; 2], [i32; 2])> {
        if !self.dragging {
            if !held {
                self.marked = false;
                self.start = None;
            } else if let Some(start) = self.start {
                if begin_drag_select(start, cursor) {
                    self.dragging = true;
                }
            } else {
                self.start = (cursor != NO_DRAG_START).then_some(cursor);
            }
        } else if held {
            let corners = self.start.map(|start| {
                let corners = drag_select_corners(start, cursor);
                rebuild_drag_selection_into(world, corners, project, inclusive, &mut self.list);
                corners
            });
            self.marked = true;
            return corners;
        } else {
            self.marked = false;
            set_selection_list(world, &self.list, true);
            self.dragging = false;
            self.start = None;
            return None;
        }
        self.start
            .filter(|_| self.dragging)
            .map(|start| drag_select_corners(start, cursor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::party::tests_support::party_of_three;

    fn rebuild_drag_selection(
        world: &World,
        start: [i32; 2],
        cursor: [i32; 2],
        project: impl Fn(u32) -> Option<[i32; 2]>,
        inclusive: bool,
    ) -> Vec<u32> {
        let mut list = Vec::new();
        rebuild_drag_selection_into(world, drag_select_corners(start, cursor), project, inclusive, &mut list);
        list
    }

    /// 0x00712589: the box begins once twice the horizontal distance exceeds 7, 4 pixels either way across. 0x0071258C:
    /// three pixels across (twice is 6) is no drag, and the vertical distance is never read (0x0071257A).
    #[test]
    fn begin_drag_select_0x0070bdb0_begins_four_pixels_across_and_not_up_or_down() {
        assert_eq!(DRAG_SELECT_BEGIN, 7);
        assert!(begin_drag_select([100, 50], [104, 50]));
        assert!(begin_drag_select([100, 50], [96, 50]));
        assert!(begin_drag_select([100, 50], [140, 90]));
        assert!(!begin_drag_select([100, 50], [100, 50]));
        assert!(!begin_drag_select([100, 50], [103, 50]));
        assert!(!begin_drag_select([100, 50], [97, 50]));
        assert!(!begin_drag_select([100, 50], [100, 500]));
        assert!(!begin_drag_select([100, 50], [103, -400]));
    }

    /// The box begun is given its corners the same frame (0x007126F2): the least and greatest of the start and the
    /// cursor, whichever way the drag goes, not the zero-size box at the start BeginDragSelect sets (0x0070BDE3).
    #[test]
    fn begin_drag_select_0x0070bdb0_box_spans_the_start_and_cursor_the_same_frame() {
        let (start, cursor) = ([100, 50], [104, 20]);
        assert!(begin_drag_select(start, cursor));
        assert_eq!(drag_select_corners(start, cursor), ([100, 20], [104, 50]));
        assert_eq!(drag_select_corners([10, 90], [60, 30]), ([10, 30], [60, 90]));
        assert_eq!(drag_select_corners([60, 30], [10, 90]), ([10, 30], [60, 90]));
        // Through the caller: the frame that begins shows the box between the two points, and rebuilds no list
        // (0x00712599 jumps past 0x007125B7), a member inside it or not.
        let (mut w, hero, ..) = party_of_three();
        let points = [(hero, [102, 30])];
        let mut d = DragSelect::default();
        assert_eq!(d.update_drag_select(&mut w, true, start, false, seen_at(&points)), None);
        assert_eq!(
            d.update_drag_select(&mut w, true, cursor, false, seen_at(&points)),
            Some(([100, 20], [104, 50]))
        );
        assert!(d.dragging());
        assert!(d.inside().is_empty());
    }

    /// The dragging flag set (0x0070BDB5) holds while the hold lasts, the cursor back at the start or not: only the
    /// release clears it (0x00712613).
    #[test]
    fn begin_drag_select_0x0070bdb0_drag_holds_until_the_release() {
        let (mut w, ..) = party_of_three();
        let mut d = DragSelect::default();
        d.update_drag_select(&mut w, true, [100, 50], false, |_| None);
        assert!(!d.dragging());
        d.update_drag_select(&mut w, true, [104, 50], false, |_| None);
        assert!(d.dragging());
        assert!(!begin_drag_select([100, 50], [100, 50]));
        assert_eq!(
            d.update_drag_select(&mut w, true, [100, 50], false, |_| None),
            Some(([100, 50], [100, 50]))
        );
        assert!(d.dragging());
        assert_eq!(d.update_drag_select(&mut w, false, [100, 50], false, |_| None), None);
        assert!(!d.dragging());
    }

    /// The box the drag begins holds what `RebuildDragSelection` (0x007121E0) takes between the same two points.
    #[test]
    fn begin_drag_select_0x0070bdb0_box_is_the_one_the_list_is_built_from() {
        let (w, hero, a, b) = party_of_three();
        let (start, cursor) = ([90, 120], [10, 20]);
        assert!(begin_drag_select(start, cursor));
        let (low, high) = drag_select_corners(start, cursor);
        let points = [(hero, low), (a, [high[0] - 1, high[1] - 1]), (b, high)];
        assert_eq!(
            rebuild_drag_selection(&w, start, cursor, seen_at(&points), false),
            [hero, a]
        );
    }

    /// One frame of the box select, the inclusive input up.
    fn drag_frame(
        d: &mut DragSelect,
        w: &mut World,
        held: bool,
        cursor: [i32; 2],
        points: &[(u32, [i32; 2])],
    ) -> Option<([i32; 2], [i32; 2])> {
        d.update_drag_select(w, held, cursor, false, seen_at(points))
    }

    /// 0x0071254C: the first held frame with no start takes the cursor; the box stays hidden and, the start being that
    /// same cursor, no drag begins.
    #[test]
    fn update_drag_select_0x00712450_first_hold_takes_the_start() {
        let (mut w, ..) = party_of_three();
        let mut d = DragSelect::default();
        assert!(!d.has_start());
        assert_eq!(drag_frame(&mut d, &mut w, true, [100, 50], &[]), None);
        assert!(d.has_start() && !d.dragging());
        // The start is the first frame's cursor: 3 across from it is no drag, 4 is.
        assert_eq!(drag_frame(&mut d, &mut w, true, [103, 50], &[]), None);
        assert!(!d.dragging());
        assert_eq!(
            drag_frame(&mut d, &mut w, true, [104, 70], &[]),
            Some(([100, 50], [104, 70]))
        );
    }

    /// 0x00712589: once twice the horizontal distance exceeds 7 the drag begins, and the box is shown that frame
    /// between the start and the cursor (0x007126F2); under it, hidden with the start kept, x alone compared
    /// (0x0071257A).
    #[test]
    fn update_drag_select_0x00712450_begins_and_shows_the_box_four_pixels_across() {
        let (mut w, ..) = party_of_three();
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [100, 50], &[]);
        assert_eq!(drag_frame(&mut d, &mut w, true, [101, 400], &[]), None);
        assert_eq!(drag_frame(&mut d, &mut w, true, [97, 0], &[]), None);
        assert!(!d.dragging());
        assert_eq!(
            drag_frame(&mut d, &mut w, true, [96, 10], &[]),
            Some(([96, 10], [100, 50]))
        );
        assert!(d.dragging());
        // The drag holds as the pointer comes back within the 4 pixels.
        assert_eq!(
            drag_frame(&mut d, &mut w, true, [100, 60], &[]),
            Some(([100, 50], [100, 60]))
        );
        assert!(d.dragging());
    }

    /// The begin frame takes the start-less branch (0x00712507 not taken): no rebuild, nothing marked; the next held
    /// frame rebuilds (0x007125B7) and marks (0x007125C5).
    #[test]
    fn update_drag_select_0x00712450_begin_frame_marks_nothing() {
        let (mut w, hero, a, _) = party_of_three();
        let points = [(hero, [10, 10]), (a, [20, 20])];
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [0, 0], &points);
        assert!(drag_frame(&mut d, &mut w, true, [50, 50], &points).is_some());
        assert!(d.dragging());
        assert!(d.inside().is_empty());
        drag_frame(&mut d, &mut w, true, [50, 50], &points);
        assert_eq!(d.inside(), [hero, a]);
    }

    /// While held the list is rebuilt each frame from the start and the cursor, the old marks replaced
    /// (0x007125AB-0x007125C5).
    #[test]
    fn update_drag_select_0x00712450_rebuilds_and_marks_while_held() {
        let (mut w, hero, a, b) = party_of_three();
        let points = [(hero, [10, 10]), (a, [30, 30]), (b, [200, 200])];
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [0, 0], &points);
        drag_frame(&mut d, &mut w, true, [20, 20], &points);
        drag_frame(&mut d, &mut w, true, [20, 20], &points);
        assert_eq!(d.inside(), [hero]);
        drag_frame(&mut d, &mut w, true, [40, 40], &points);
        assert_eq!(d.inside(), [hero, a]);
        // Back over a smaller box: the one left out is no longer marked.
        drag_frame(&mut d, &mut w, true, [5, 5], &points);
        assert!(d.inside().is_empty());
    }

    /// The release: marks cleared (0x007125CF), the list replaces the selection (0x00712603), the drag ends with no
    /// start (0x00712608-0x0071261F) and the box is hidden (0x00712625).
    #[test]
    fn update_drag_select_0x00712450_release_replaces_the_selection() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero], true));
        let points = [(hero, [500, 500]), (a, [10, 10]), (b, [20, 20])];
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [0, 0], &points);
        drag_frame(&mut d, &mut w, true, [50, 50], &points);
        drag_frame(&mut d, &mut w, true, [50, 50], &points);
        assert_eq!(drag_frame(&mut d, &mut w, false, [50, 50], &points), None);
        assert_eq!(crate::game::party::selection::selection(&w), [a, b]);
        assert_eq!(crate::game::party::selection::controlled(w.party_state()), a);
        assert!(!d.dragging() && !d.has_start());
        assert!(d.inside().is_empty());
    }

    /// An empty list at the release changes nothing (0x007125F8): a box never deselects.
    #[test]
    fn update_drag_select_0x00712450_empty_release_keeps_the_selection() {
        let (mut w, hero, a, _) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero, a], true));
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [0, 0], &[]);
        drag_frame(&mut d, &mut w, true, [50, 50], &[]);
        drag_frame(&mut d, &mut w, true, [50, 50], &[]);
        assert_eq!(drag_frame(&mut d, &mut w, false, [50, 50], &[]), None);
        assert_eq!(crate::game::party::selection::selection(&w), [hero, a]);
        assert!(!d.dragging());
    }

    /// The list outlives the release: a drag begun and released the next frame, never rebuilt, hands the last drag's
    /// list to SetSelection again (0x00712603 with 0x00C36018 as it was).
    #[test]
    fn update_drag_select_0x00712450_drag_released_unbuilt_gives_the_last_list() {
        let (mut w, hero, a, b) = party_of_three();
        let points = [(hero, [500, 500]), (a, [10, 10]), (b, [500, 500])];
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [0, 0], &points);
        drag_frame(&mut d, &mut w, true, [50, 50], &points);
        drag_frame(&mut d, &mut w, true, [50, 50], &points);
        drag_frame(&mut d, &mut w, false, [50, 50], &points);
        assert_eq!(crate::game::party::selection::selection(&w), [a]);
        assert!(set_selection_list(&mut w, &[hero, b], true));
        // A second drag over nobody, begun and at once released.
        drag_frame(&mut d, &mut w, true, [300, 300], &[]);
        drag_frame(&mut d, &mut w, true, [350, 350], &[]);
        assert!(d.dragging());
        drag_frame(&mut d, &mut w, false, [350, 350], &[]);
        assert_eq!(crate::game::party::selection::selection(&w), [a]);
    }

    /// No drag and no hold: the marks are cleared (0x00712639) and the start dropped (0x0071263E-0x0071264F), so the
    /// next hold takes a new start.
    #[test]
    fn update_drag_select_0x00712450_no_hold_drops_the_start() {
        let (mut w, ..) = party_of_three();
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, [100, 50], &[]);
        assert_eq!(drag_frame(&mut d, &mut w, false, [100, 50], &[]), None);
        assert!(!d.has_start());
        // A new hold at 200: 4 across from the old start is now no drag.
        drag_frame(&mut d, &mut w, true, [200, 50], &[]);
        assert_eq!(
            drag_frame(&mut d, &mut w, true, [104, 50], &[]),
            Some(([104, 50], [200, 50]))
        );
        let mut e = DragSelect::default();
        drag_frame(&mut e, &mut w, true, [100, 50], &[]);
        drag_frame(&mut e, &mut w, false, [100, 50], &[]);
        drag_frame(&mut e, &mut w, true, [200, 50], &[]);
        assert_eq!(drag_frame(&mut e, &mut w, true, [202, 50], &[]), None);
        assert!(!e.dragging());
    }

    /// A start at the sentinel is no start (0x0071251B-0x0071252E): the next held frame takes the cursor again.
    #[test]
    fn update_drag_select_0x00712450_a_start_at_the_sentinel_is_taken_again() {
        let (mut w, ..) = party_of_three();
        let mut d = DragSelect::default();
        drag_frame(&mut d, &mut w, true, NO_DRAG_START, &[]);
        assert!(!d.has_start());
        // Taken as the start, not tested against the sentinel (which would begin: 2 * 101 > 7).
        assert_eq!(drag_frame(&mut d, &mut w, true, [100, -1], &[]), None);
        assert!(d.has_start() && !d.dragging());
    }

    /// With the inclusive input the rebuild keeps those already selected, wherever they are (0x007125B7 ->
    /// `RebuildDragSelection`'s IsDown(0x31) at 0x0071220F), and the release keeps them.
    #[test]
    fn update_drag_select_0x00712450_inclusive_keeps_the_selected() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[b], true));
        let points = [(hero, [10, 10]), (a, [500, 500]), (b, [500, 500])];
        let mut d = DragSelect::default();
        for cursor in [[0, 0], [50, 50], [50, 50]] {
            d.update_drag_select(&mut w, true, cursor, true, seen_at(&points));
        }
        assert_eq!(d.inside(), [hero, b]);
        d.update_drag_select(&mut w, false, [50, 50], true, seen_at(&points));
        assert_eq!(crate::game::party::selection::selection(&w), [hero, b]);
    }

    /// A projection of the listed creatures to the given pixels; any other is unseen.
    fn seen_at(points: &[(u32, [i32; 2])]) -> impl Fn(u32) -> Option<[i32; 2]> + '_ {
        move |m| points.iter().find(|(o, _)| *o == m).map(|(_, p)| *p)
    }

    /// 0x0071222E clears the list before it is filled: with no member in the box and no inclusive key, the list is
    /// empty.
    #[test]
    fn rebuild_drag_selection_0x007121e0_with_none_in_the_box_is_empty() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero, a, b], true));
        let far = [(hero, [500, 500]), (a, [600, 600]), (b, [700, 700])];
        assert!(rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&far), false).is_empty());
    }

    /// The members come in the party's order (+0x234), not the order they are projected or selected, each once.
    #[test]
    fn rebuild_drag_selection_0x007121e0_keeps_the_partys_order_once_each() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[b, a], true));
        let points = [(b, [10, 10]), (a, [20, 20]), (hero, [30, 30])];
        assert_eq!(
            rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), true),
            [hero, a, b]
        );
    }

    /// A dead member (ForScript_IsDead, 0x00712338) is never taken: not in the box, not selected with the inclusive
    /// key.
    #[test]
    fn rebuild_drag_selection_0x007121e0_never_takes_a_dead_member() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a], true));
        w.set_dead_for_test(a, true);
        w.set_dead_for_test(b, true);
        let points = [(hero, [10, 10]), (a, [10, 10]), (b, [10, 10])];
        assert_eq!(
            rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), true),
            [hero]
        );
    }

    /// The box is the two points' least corner and their spans (0x00712251-0x00712297): a drag in any direction makes
    /// it.
    #[test]
    fn rebuild_drag_selection_0x007121e0_makes_the_same_box_in_every_direction() {
        let (w, hero, a, b) = party_of_three();
        let points = [(hero, [50, 50]), (a, [5, 50]), (b, [50, 150])];
        for (start, cursor) in [
            ([10, 20], [90, 120]),
            ([90, 120], [10, 20]),
            ([10, 120], [90, 20]),
            ([90, 20], [10, 120]),
        ] {
            assert_eq!(
                rebuild_drag_selection(&w, start, cursor, seen_at(&points), false),
                [hero],
                "{start:?} to {cursor:?}"
            );
        }
    }

    /// The box is half-open (0x007123B4, no margin): the left and top edges are in it, left + width and top + height
    /// not.
    #[test]
    fn rebuild_drag_selection_0x007121e0_box_is_half_open() {
        let (w, hero, a, b) = party_of_three();
        let edges = [(hero, [10, 20]), (a, [90, 50]), (b, [50, 120])];
        assert_eq!(
            rebuild_drag_selection(&w, [90, 120], [10, 20], seen_at(&edges), false),
            [hero]
        );
        let inside = [(a, [89, 119]), (b, [89, 20])];
        assert_eq!(
            rebuild_drag_selection(&w, [10, 20], [90, 120], seen_at(&inside), false),
            [a, b]
        );
    }

    #[test]
    fn integer_box_edges_remain_exact_beyond_float_pixel_precision() {
        let (w, hero, a, b) = party_of_three();
        let edge = 1 << 24;
        let points = [
            (hero, [edge + 1, edge + 1]),
            (a, [edge + 3, edge + 1]),
            (b, [edge, edge]),
        ];
        assert_eq!(
            rebuild_drag_selection(&w, [edge + 1, edge + 1], [edge + 3, edge + 3], seen_at(&points), false),
            [hero]
        );
        assert_eq!(
            rebuild_drag_selection(&w, [i32::MIN, i32::MIN], [i32::MAX, i32::MAX], seen_at(&points), false),
            [hero, a, b]
        );
    }

    /// A box with no width or no height holds nothing (0x0070A9B0: left <= x < left + 0 is never so), its own corner
    /// neither.
    #[test]
    fn rebuild_drag_selection_0x007121e0_an_empty_box_holds_nothing() {
        let (w, hero, a, b) = party_of_three();
        let points = [(hero, [40, 40]), (a, [40, 60]), (b, [60, 40])];
        assert!(rebuild_drag_selection(&w, [40, 40], [40, 40], seen_at(&points), false).is_empty());
        assert!(rebuild_drag_selection(&w, [40, 40], [40, 90], seen_at(&points), false).is_empty());
        assert!(rebuild_drag_selection(&w, [40, 40], [90, 40], seen_at(&points), false).is_empty());
    }

    /// A living member seen in the box is taken (0x007123B4 to 0x007123F3), selected or not, with the inclusive input
    /// or without.
    #[test]
    fn rebuild_drag_selection_0x007121e0_takes_a_living_member_seen_in_the_box() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a], true));
        let points = [(hero, [500, 500]), (a, [30, 40]), (b, [50, 60])];
        for inclusive in [false, true] {
            assert_eq!(
                rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), inclusive),
                [a, b],
                "inclusive {inclusive}"
            );
        }
    }

    /// A member the camera does not see (the projection's flag false, 0x007123A5) is in no box, wherever the box is.
    #[test]
    fn rebuild_drag_selection_0x007121e0_an_unseen_member_is_in_no_box() {
        let (w, hero, a, _) = party_of_three();
        let points = [(hero, [10, 10])];
        assert_eq!(
            rebuild_drag_selection(
                &w,
                [i32::MIN / 2, i32::MIN / 2],
                [i32::MAX / 2, i32::MAX / 2],
                seen_at(&points),
                false
            ),
            [hero]
        );
        assert!(!rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), false).contains(&a));
    }

    /// With the inclusive input (49, 0x00712220) a selected member is kept off the box or unseen
    /// (ForScript_IsControlled, 0x007123EA); without it, it is not.
    #[test]
    fn rebuild_drag_selection_0x007121e0_the_inclusive_input_keeps_the_selected() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[a, b], true));
        let points = [(hero, [10, 10]), (a, [500, 500])];
        assert_eq!(
            rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), false),
            [hero]
        );
        assert_eq!(
            rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), true),
            [hero, a, b],
            "a off the box, b unseen"
        );
    }

    /// A member neither selected nor in the box is not taken, with the inclusive input or without.
    #[test]
    fn rebuild_drag_selection_0x007121e0_skips_an_unselected_member_off_the_box() {
        let (mut w, hero, a, b) = party_of_three();
        assert!(set_selection_list(&mut w, &[hero], true));
        let points = [(hero, [500, 500]), (a, [500, 500]), (b, [10, 10])];
        for inclusive in [false, true] {
            let got = rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), inclusive);
            assert!(!got.contains(&a), "inclusive {inclusive}");
        }
        assert_eq!(
            rebuild_drag_selection(&w, [0, 0], [100, 100], seen_at(&points), true),
            [hero, b]
        );
    }
}
