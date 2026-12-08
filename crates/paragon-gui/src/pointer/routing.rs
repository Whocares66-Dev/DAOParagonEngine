//! Pointer hit-list, drag-list, and capture routing (`MouseOverInterface` 0x00511420, `DispatchMouseDown` 0x00512340,
//! `DispatchMouseUp` 0x00512480, `StartDragging` 0x005159A0, and `SendMouseMoves` 0x00515680).

use super::scenes::{FLAG_MODAL, STATE_SHOWN};
use super::viewport::{OUTSIDE, mouse_move_target};

/// What the manager reads of a movie record when it sends the moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovieInfo {
    pub flags: u8,
    pub state: u8,
}

/// A call `SendMouseMoves` makes on a movie (by the host's index).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// A mouse move to this point (`OFF_SCREEN` lets the rollovers go).
    Move { movie: usize, to: (i32, i32) },
    /// `SyncButtons` with the input's buttons (left, middle, right).
    Sync { movie: usize, down: [bool; 3] },
}

/// The manager's pointer state: the movies under the pointer (+0x80, back to front in the set's order: the last is the
/// front), the movies being dragged (+0x90) and the capture (+0xA0, the movie that took a press).
#[derive(Default, Debug)]
pub struct Pointer {
    pub(super) hits: Vec<usize>,
    pub drag: Vec<usize>,
    pub capture: Option<usize>,
}

impl Pointer {
    /// The movie in front under the pointer: the hit list's last (what `SendKeysAndText` 0x00514C90,
    /// `ScaleformManager::Update` 0x00516760 and the mouse dispatches read).
    pub fn front(&self) -> Option<usize> {
        self.hits.last().copied()
    }

    /// The movies under the pointer, back to front.
    pub fn hits(&self) -> &[usize] {
        &self.hits
    }

    /// A movie destroyed (`RemoveUnshownMovies` 0x00515320, for each movie it deletes): taken out of the hit list
    /// (`VectorRemoveValue` on +0x80), out of the drag list (+0x90), and no longer the capture if it was (+0xA0 zeroed
    /// when it holds that movie). A movie made again in its place starts on none of them.
    pub fn forget(&mut self, movie: usize) {
        self.hits.retain(|&m| m != movie);
        self.drag.retain(|&m| m != movie);
        if self.capture == Some(movie) {
            self.capture = None;
        }
    }

    /// `MouseOverInterface` 0x00511420: false while the manager is not active (+0x15); else true unless the hit list is
    /// empty and there is no capture movie. (The capture counts: 0x00511438.)
    pub fn over_interface(&self, active: bool) -> bool {
        active && (!self.hits.is_empty() || self.capture.is_some())
    }

    /// The movies a press goes to (`DispatchMouseDown` 0x00512340): the front, then each drag-list movie other than the
    /// front (0x0051243C), then the capture when it is not the front (0x0051245F); the front becomes the capture
    /// (0x0051247F). Nothing while the pointer is outside the viewport (0x00512397), or with no front, no drag-list
    /// movie and no capture (0x0051238A).
    pub fn mouse_down_targets(&mut self, outside: bool) -> Vec<usize> {
        let targets = self.mouse_targets(outside);
        if !outside && let Some(front) = self.front() {
            self.capture = Some(front);
        }
        targets
    }

    /// The movies a release goes to (`DispatchMouseUp` 0x00512480), in the order of a press's: the front, the drag
    /// list's others (0x00512573, 0x0051258A), the capture when it is not the front (0x005125AB). Nothing while the
    /// pointer is outside the viewport (0x005124E4: the buttons stay down in the movies until the manager's moves bring
    /// them to the input's).
    pub fn mouse_up_targets(&self, outside: bool) -> Vec<usize> {
        self.mouse_targets(outside)
    }

    fn mouse_targets(&self, outside: bool) -> Vec<usize> {
        // The hit list's back (`std::vector::back`, 0x00512369 and 0x005124A9).
        let front = self.hits.last().copied();
        if outside || (front.is_none() && self.drag.is_empty() && self.capture.is_none()) {
            return Vec::new();
        }
        let cap = usize::from(front.is_some()) + self.drag.len() + usize::from(self.capture.is_some());
        let mut targets = Vec::with_capacity(cap);
        if let Some(f) = front {
            targets.push(f);
        }
        targets.extend(self.drag.iter().copied().filter(|&m| Some(m) != front));
        if let Some(c) = self.capture
            && Some(c) != front
        {
            targets.push(c);
        }
        targets
    }

    /// `StartDragging` 0x005159A0 for a movie: the capture's buttons are brought to the input's (`SyncButtons`
    /// 0x00518BD0 at 0x00515A33, whatever the drag list holds) and the movie joins the drag list unless it is on it
    /// (0x00515A4A).
    pub fn start_dragging(&mut self, movie: usize, buttons: [bool; 3]) -> Option<Call> {
        let sync = self.capture.map(|c| Call::Sync {
            movie: c,
            down: buttons,
        });
        if !self.drag.contains(&movie) {
            self.drag.push(movie);
        }
        sync
    }

    /// `SendMouseMoves` 0x00515680, once a frame, for the pointer at `cursor` (`MouseToViewport`'s answer) and the
    /// movies `under` it (`MoviesUnderPoint` 0x00515560: the active movies whose view hit-tests at the point, in set
    /// order). `buttons` is the input's left, middle and right (`Input::IsDown` 0x36, 0x37, 0x38). The calls come in
    /// the exe's order.
    pub fn send_mouse_moves(
        &mut self,
        cursor: (i32, i32),
        under: Vec<usize>,
        movies: &[MovieInfo],
        buttons: [bool; 3],
    ) -> Vec<Call> {
        let state = |m: usize| movies.get(m).map_or(0, |i| i.state);
        // Outside the viewport (0x005156C7, 0x005156CD): every movie in the list is let go and the list is emptied.
        if cursor == OUTSIDE {
            let mut calls = Vec::with_capacity(self.hits.len());
            for &m in &self.hits {
                calls.push(Call::Move {
                    movie: m,
                    to: mouse_move_target(cursor, false, state(m)),
                });
            }
            self.hits.clear();
            return calls;
        }
        let capture_shown = self.capture.filter(|&c| state(c) == STATE_SHOWN);
        let max_calls = self.hits.len() + under.len() + self.drag.len() + if capture_shown.is_some() { 2 } else { 0 };
        let mut calls = Vec::with_capacity(max_calls);
        // A movie of the old list that is not in the new one is let go (0x0051579B, the move at 0x005157C5).
        for &m in &self.hits {
            if !under.contains(&m) {
                calls.push(Call::Move {
                    movie: m,
                    to: mouse_move_target(cursor, false, state(m)),
                });
            }
        }
        // The list is the hit test's answer of this frame (0x005157D6), and the moves below are sent every frame
        // (0x0051582D), to a movie whose state is 1 as a leave all the same.
        self.hits = under;
        // Front to back; once a movie with the modal flag has been passed, those behind it are let go (0x00515856).
        let mut blocked = false;
        for &m in self.hits.iter().rev() {
            calls.push(Call::Move {
                movie: m,
                to: mouse_move_target(cursor, !blocked, state(m)),
            });
            if movies.get(m).is_some_and(|i| i.flags & FLAG_MODAL != 0) {
                blocked = true;
            }
        }
        for &m in &self.drag {
            calls.push(Call::Move {
                movie: m,
                to: mouse_move_target(cursor, true, state(m)),
            });
        }
        // The capture, when it is shown (0x005158C1, 0x005158CE): moved, its buttons brought to the input's
        // (0x00515959), and dropped once none is down (0x00515960, 0x00515966, 0x0051596C).
        if let Some(c) = capture_shown {
            calls.push(Call::Move {
                movie: c,
                to: mouse_move_target(cursor, true, STATE_SHOWN),
            });
            calls.push(Call::Sync {
                movie: c,
                down: buttons,
            });
            if !buttons.contains(&true) {
                self.capture = None;
            }
        }
        calls
    }
}
