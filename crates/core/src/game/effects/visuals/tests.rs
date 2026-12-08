use super::*;

use crate::game::effects::engine_adds::VfxPlace;
use crate::world::state::effect_pictures::{ActivityChange, VfxRemoval};

/// What the rules told the host's pictures and the host has not taken ([`VisualOrder`]), kind by kind, for the
/// tests of the crate: read in place, in the order told.
pub(crate) struct VisualsTold<'a>(Vec<&'a VisualOrder>);

/// The orders told and kept, to forget some of them: what a test has read already.
pub(crate) struct VisualsKept<'a>(&'a mut World);

impl World {
    /// What the rules told the host's pictures and the host has not taken, kind by kind.
    pub(crate) fn visuals(&self) -> VisualsTold<'_> {
        VisualsTold(self.told_iter::<VisualOrder>().collect())
    }

    /// The orders told and kept, some to be forgotten.
    pub(crate) fn visuals_mut(&mut self) -> VisualsKept<'_> {
        VisualsKept(self)
    }
}

impl<'a> VisualsTold<'a> {
    /// The effects' visual orders, in the order told.
    pub(crate) fn orders(&self) -> impl Iterator<Item = &'a Order> {
        self.0.iter().copied().filter_map(|told| match told {
            VisualOrder::Visual(order) => Some(order),
            _ => None,
        })
    }

    /// The visuals the host is told to make and keep: the holder, the effect's id, the row.
    pub(crate) fn shown(&self) -> Vec<(u32, i32, i32)> {
        self.orders()
            .filter_map(|order| match *order {
                Order::Show { holder, id, row } => Some((holder, id, row)),
                _ => None,
            })
            .collect()
    }

    /// The visuals the host is told to play once: the holder and the instant effect.
    pub(crate) fn played_once(&self) -> Vec<(u32, &'a EffectData)> {
        self.orders()
            .filter_map(|order| match order {
                Order::PlayOnce { holder, effect } => Some((*holder, &**effect)),
                _ => None,
            })
            .collect()
    }

    /// The visuals the host is told to stop: the holder, the effect's id, whether at once.
    pub(crate) fn stops(&self) -> Vec<(u32, i32, bool)> {
        self.orders()
            .filter_map(|order| match *order {
                Order::Stop { holder, id, immediate } => Some((holder, id, immediate)),
                _ => None,
            })
            .collect()
    }

    /// The objects' changes of activity, in the order told.
    pub(crate) fn activity(&self) -> Vec<ActivityChange> {
        self.picked(|told| match told {
            VisualOrder::Activity(change) => Some(*change),
            _ => None,
        })
    }

    /// The objects destroyed whose visual effects the host removes, in the order told.
    pub(crate) fn removals(&self) -> Vec<VfxRemoval> {
        self.picked(|told| match told {
            VisualOrder::Removal(removal) => Some(*removal),
            _ => None,
        })
    }

    /// The engine's own placements, in the order told.
    pub(crate) fn places(&self) -> Vec<VfxPlace> {
        self.picked(|told| match told {
            VisualOrder::Place(place) => Some(*place),
            _ => None,
        })
    }

    /// What `pick` takes of each order told, in the order told.
    fn picked<T>(&self, pick: impl Fn(&'a VisualOrder) -> Option<T>) -> Vec<T> {
        self.0.iter().copied().filter_map(pick).collect()
    }
}

impl VisualsKept<'_> {
    /// The orders of the kind `kind` picks taken out of those kept, in the order told; the others kept in theirs.
    pub(crate) fn take(&mut self, kind: impl FnMut(&VisualOrder) -> bool) -> Vec<VisualOrder> {
        let (taken, kept): (Vec<_>, Vec<_>) = self.0.take_told::<VisualOrder>().into_iter().partition(kind);
        for order in kept {
            self.0.tell(order);
        }
        taken
    }

    /// Forgets the visuals shown so far.
    pub(crate) fn forget_shown(&mut self) {
        self.take(|o| matches!(o, VisualOrder::Visual(Order::Show { .. })));
    }

    /// Forgets the stops so far.
    pub(crate) fn forget_stops(&mut self) {
        self.take(|o| matches!(o, VisualOrder::Visual(Order::Stop { .. })));
    }
}
