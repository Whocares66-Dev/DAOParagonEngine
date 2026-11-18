//! A test's timeline, for the requirements whose timing is about updates and order: what was seen at each step, step 0
//! being the call under test (before it returns) and step n the n-th update after it. The asserts are named for the
//! timing words of a requirement sentence: [`Trace::happened_immediately`] (`immediately`), [`Trace::at_next_update`]
//! (`at the next update`), [`Trace::within_updates`] (`within N updates`), [`Trace::in_order`] (`in this order`),
//! [`Trace::never`] (`never`), and the two timings taken from another sighting: [`Trace::with`] (`immediately` after
//! an event) and [`Trace::at_update_after`] (`at the next update` after it). A failing assert prints the whole timeline.
//!
//! [`Seen`] is what a step of the world shows a script: the events delivered at once (each has run, or found no script)
//! and the events queued, each once, at the step it was raised.

use crate::world::World;
use std::fmt::Debug;

/// What was seen at each step: `steps[0]` the call's, `steps[n]` the n-th update's.
#[derive(Debug)]
pub(crate) struct Trace<O> {
    steps: Vec<Vec<O>>,
}

impl<O: PartialEq + Debug> Trace<O> {
    /// A timeline: `call` is step 0 and each of `updates` updates is a further step; `observe` reads what the step left
    /// (it may take what it reads, as [`seen`] takes the events, so each is seen at the step it happened).
    /// The world may be any holder of one (a stage with its bodies, a flow's scene): what the call, the update and the look
    /// are given.
    pub(crate) fn run<W>(
        world: &mut W,
        mut observe: impl FnMut(&mut W) -> Vec<O>,
        call: impl FnOnce(&mut W),
        updates: usize,
        mut update: impl FnMut(&mut W),
    ) -> Self {
        // What was there before the call is not the call's.
        observe(world);
        call(world);
        let mut steps = vec![observe(world)];
        for _ in 0..updates {
            update(world);
            steps.push(observe(world));
        }
        Self { steps }
    }

    /// The first step `o` was seen at.
    fn first(&self, o: &O) -> Option<usize> {
        self.steps.iter().position(|step| step.contains(o))
    }

    /// `immediately`: `o` was seen inside the call, before it returned.
    #[track_caller]
    pub(crate) fn happened_immediately(&self, o: &O) {
        assert_eq!(self.first(o), Some(0), "{o:?} not seen in the call: {self:#?}");
    }

    /// `at the next update`: `o` was not seen in the call and was at the first update after it.
    #[track_caller]
    pub(crate) fn at_next_update(&self, o: &O) {
        assert_eq!(
            self.first(o),
            Some(1),
            "{o:?} not first seen at the next update: {self:#?}"
        );
    }

    /// `within N updates`: `o` was seen by the n-th update after the call, and not before update `after` (0 the call).
    #[track_caller]
    pub(crate) fn within_updates(&self, after: usize, n: usize, o: &O) {
        let first = self.first(o);
        assert!(
            first.is_some_and(|at| at >= after && at <= n),
            "{o:?} first seen at {first:?}, not within updates {after}..={n}: {self:#?}"
        );
    }

    /// `in this order`: each of `order` was seen, the first sightings in that order (at the same step, in the step's own
    /// order).
    #[track_caller]
    pub(crate) fn in_order(&self, order: &[O]) {
        let flat: Vec<&O> = self.steps.iter().flatten().collect();
        let at: Vec<Option<usize>> = order.iter().map(|o| flat.iter().position(|seen| *seen == o)).collect();
        assert!(
            at.iter().all(Option::is_some) && at.windows(2).all(|pair| pair[0] < pair[1]),
            "not seen in the order {order:?} (first sightings {at:?}): {self:#?}"
        );
    }

    /// `immediately` after an event: `o` was first seen at the step `event` was first seen at, both seen.
    #[track_caller]
    pub(crate) fn with(&self, event: &O, o: &O) {
        let (at, first) = (self.first(event), self.first(o));
        assert!(
            at.is_some() && first == at,
            "{o:?} first seen at {first:?}, not with {event:?} at {at:?}: {self:#?}"
        );
    }

    /// `at the next update` after an event: `o` was first seen at the step after the one `event` was first seen at.
    #[track_caller]
    pub(crate) fn at_update_after(&self, event: &O, o: &O) {
        let (at, first) = (self.first(event), self.first(o));
        assert!(
            at.is_some_and(|at| first == Some(at + 1)),
            "{o:?} first seen at {first:?}, not at the update after {event:?} at {at:?}: {self:#?}"
        );
    }

    /// `never`: `o` was seen at no step.
    #[track_caller]
    pub(crate) fn never(&self, o: &O) {
        assert_eq!(self.first(o), None, "{o:?} was seen: {self:#?}");
    }

    /// How many times `o` was seen, over every step.
    pub(crate) fn count(&self, o: &O) -> usize {
        self.steps.iter().flatten().filter(|seen| *seen == o).count()
    }
}

/// An event as a script meets it: delivered at once (run before the raising call returned) or queued for the AIMaster's
/// update; to whom, its type, its creator and its ints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Seen {
    Delivered {
        to: u32,
        kind: i32,
        creator: u32,
        ints: Vec<i32>,
    },
    Queued {
        to: u32,
        kind: i32,
        creator: u32,
        ints: Vec<i32>,
    },
}

/// The events raised since the last look, taken: the deliveries at once in the order raised, then the queue's events in
/// the queue's order. A queued event taken here is not delivered afterwards.
pub(crate) fn seen(world: &mut World) -> Vec<Seen> {
    let mut out: Vec<Seen> = world
        .take_raised_now()
        .into_iter()
        .map(|(to, e)| Seen::Delivered {
            to,
            kind: e.kind,
            creator: e.creator,
            ints: e.data.ints().to_vec(),
        })
        .collect();
    let queued = world.take_due_for_test();
    out.extend(queued.into_iter().map(|(to, e)| Seen::Queued {
        to,
        kind: e.kind,
        creator: e.creator,
        ints: e.data.ints().to_vec(),
    }));
    out
}
