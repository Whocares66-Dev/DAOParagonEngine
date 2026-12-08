//! A watched path: `SmartData::TokenStringObserver` (0x44 bytes, vftable 0x00AFFD70) with its replacer's text
//! (`TokenStringReplacer`, 0x005C7E80), the base of a movie's `GUI::ScaleformTokenObserver` (0x00524A80). The movie's
//! record holds them by id and label (paragon-gui's player); what one observer is told, and when, is this file.
//!
//! What happens, in order:
//! 1. made, or refreshed (`Refresh` 0x005C7CE0, as `AddTokenObserverWithID` 0x0051A4A0 and `Rebind` 0x00524B80 do), it
//!    walks its path at its next look and is told the value's text at once, whatever its delay (`Resolve` 0x005C7AC0
//!    ends by reading the value, 0x005C7F50): the empty string when the path does not resolve;
//! 2. an attribute on its path tells it (`OnNotified` 0x005C7550): it is dirty. The walk observes every attribute it
//!    passes (0x005C7AC0 observes the Observable of each one up to the first missing): the list or the pointer on the
//!    way (the selected character re-pointed, a list built again) tells it as the value's own does, and the walk taken
//!    again goes the new way. A step that was missing tells it when it comes (a root filed later, 0x005C6C80,
//!    0x005C6650);
//! 3. once a frame (`TokenStringObserver::UpdateAll` 0x005C6430 from `CClientExoApp::FrameUpdate` 0x005D7560) a dirty
//!    observer is told the value as it is then (`Update` 0x005C7CF0), once however many notices came; one with a delay
//!    waits until it has been dirty that long, the time counted only on the frames it is dirty.
//!
//! Here the tree does not keep its observers: a [`Walk`] is what the path's walk reaches (the notices of the lists and
//! pointers it passes, [`super::attribute::Notices`], and the value's text), and an observer sent a notice is one whose
//! walk differs from the one it last saw. The value at the end is read from its owner's view, which the frame's refresh
//! writes once: its `Set` (0x007358C0, a different value only) is the text compared with the one last told.

use super::attribute::Notices;

/// What a path's walk reaches: the notices of the lists and pointers it passes, in order, and the text of the value at
/// its end (none where the path does not resolve).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Walk {
    pub trail: Vec<Notices>,
    pub text: Option<String>,
}

/// Where an observer stands between two frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    /// Made or refreshed, its path not walked yet: told at its next look, whatever its delay.
    #[default]
    Unread,
    /// Told the value as its last walk found it.
    Told,
    /// Sent a notice since (+0x31, 0x005C7550), to be told at the frame's update once its delay has passed.
    Dirty,
}

/// One watched path.
#[derive(Clone, Debug)]
pub struct TokenObserver {
    /// The path (+0x14).
    path: String,
    state: State,
    /// What the last walk reached, the value's text the last one told (+0x44).
    seen: Walk,
    /// The least time between two tellings of a changing value (+0x3C), and the time counted toward it (+0x40).
    delay: f32,
    waited: f32,
}

impl TokenObserver {
    /// An observer of `path` (the constructor 0x005C7A20), to be told its first value at its first look.
    pub fn new(path: impl Into<String>, delay: f32) -> Self {
        Self {
            path: path.into(),
            state: State::Unread,
            seen: Walk::default(),
            delay,
            waited: 0.0,
        }
    }

    /// The path watched.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The least time between two tellings.
    pub fn delay(&self) -> f32 {
        self.delay
    }

    /// Whether it waits to be told its first value (made or refreshed since its last look).
    pub fn is_unread(&self) -> bool {
        self.state == State::Unread
    }

    /// The value as it was last told: its text, none where the path did not resolve.
    pub fn told(&self) -> Option<&str> {
        self.seen.text.as_deref()
    }

    /// `Refresh` (0x005C7CE0): the path walked again and the value told at the next look.
    pub fn refresh(&mut self) {
        self.state = State::Unread;
    }

    /// `AddTokenObserverWithID` (0x0051A4A0) on an id held: the new path taken (0x0051A59D), then refreshed
    /// (0x0051A5A4).
    pub fn retarget(&mut self, path: impl Into<String>) {
        self.path = path.into();
        self.refresh();
    }

    /// The observer's look at its path this frame, `dt` the frame's seconds: answers whether it is told, the value then
    /// [`Self::told`]. Unread, it is told at once (`Resolve` 0x005C7AC0). Otherwise a walk that differs from the last
    /// is a notice (`OnNotified` 0x005C7550); a dirty observer then waits out its delay (`Update` 0x005C7CF0: the time
    /// added while the delay is above it, then zeroed) and is told the walk as it is now.
    pub fn update(&mut self, walk: Walk, dt: f32) -> bool {
        match self.state {
            State::Unread => return self.tell(walk),
            State::Told if walk == self.seen => return false,
            State::Told => self.state = State::Dirty,
            State::Dirty => {}
        }
        if self.delay > 0.0 {
            self.waited += dt;
            if self.delay > self.waited {
                return false;
            }
            self.waited = 0.0;
        }
        self.tell(walk)
    }

    /// The value read and handed on (`TokenStringReplacer::RefreshText` 0x005C7F50, slot 4), the observer clean again.
    fn tell(&mut self, walk: Walk) -> bool {
        self.seen = walk;
        self.state = State::Told;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(text: &str) -> Walk {
        Walk {
            trail: Vec::new(),
            text: Some(text.to_owned()),
        }
    }

    /// `Resolve` 0x005C7AC0: an observer just made is told at its first look, its delay not counted.
    #[test]
    fn a_new_observer_is_told_at_once_whatever_its_delay() {
        let mut o = TokenObserver::new("A.B", 5.0);
        assert!(o.is_unread());
        assert!(o.update(walk("1"), 0.0));
        assert_eq!(o.told(), Some("1"));
        assert!(!o.update(walk("1"), 1.0), "an unchanged value tells nothing");
    }

    /// `Update` 0x005C7CF0: a dirty observer with a delay waits until the time counted reaches it, then is told the
    /// value as it is then, and counts again from 0.
    #[test]
    fn a_delay_holds_a_change_until_it_has_passed() {
        let mut o = TokenObserver::new("A.B", 1.0);
        o.update(walk("1"), 0.0);
        assert!(!o.update(walk("2"), 0.5));
        assert!(!o.update(walk("3"), 0.25));
        assert!(o.update(walk("4"), 0.25), "told once the delay is reached");
        assert_eq!(o.told(), Some("4"));
        assert!(!o.update(walk("5"), 0.5), "the count starts again");
    }

    /// `Refresh` 0x005C7CE0, as `Rebind` 0x00524B80 calls it: the value told again though it has not changed.
    #[test]
    fn a_refresh_tells_the_value_again() {
        let mut o = TokenObserver::new("A.B", 0.0);
        o.update(walk("1"), 0.0);
        o.refresh();
        assert!(o.update(walk("1"), 0.0));
    }
}
