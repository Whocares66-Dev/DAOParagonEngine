//! Held slots fit inline for the manager's groups, with storage for larger public choices.

use super::{Fade, LightId, MAX_GROUP_LIGHTS, Slot};

const EMPTY: Slot = Slot {
    light: LightId(0),
    fade: Fade::Held,
    time: 0.0,
    chosen: false,
};

#[derive(Clone)]
pub(super) enum Slots {
    Inline {
        slots: [Slot; MAX_GROUP_LIGHTS],
        len: usize,
    },
    Heap(Vec<Slot>),
}

impl Default for Slots {
    fn default() -> Self {
        Self::Inline {
            slots: [EMPTY; MAX_GROUP_LIGHTS],
            len: 0,
        }
    }
}

impl Slots {
    pub(super) fn as_slice(&self) -> &[Slot] {
        match self {
            Self::Inline { slots, len } => &slots[..*len],
            Self::Heap(slots) => slots,
        }
    }

    pub(super) fn as_mut_slice(&mut self) -> &mut [Slot] {
        match self {
            Self::Inline { slots, len } => &mut slots[..*len],
            Self::Heap(slots) => slots,
        }
    }

    pub(super) fn clear(&mut self) {
        match self {
            Self::Inline { len, .. } => *len = 0,
            Self::Heap(slots) => slots.clear(),
        }
    }

    pub(super) fn push(&mut self, slot: Slot) {
        match self {
            Self::Inline { slots, len } if *len < slots.len() => {
                slots[*len] = slot;
                *len += 1;
            }
            Self::Inline { slots, .. } => {
                let mut overflow = Vec::with_capacity(2 * MAX_GROUP_LIGHTS);
                overflow.extend_from_slice(slots);
                overflow.push(slot);
                *self = Self::Heap(overflow);
            }
            Self::Heap(slots) => slots.push(slot),
        }
    }

    pub(super) fn retain_mut(&mut self, mut keep: impl FnMut(&mut Slot) -> bool) {
        match self {
            Self::Inline { slots, len } => {
                let mut index = 0;
                while index < *len {
                    if keep(&mut slots[index]) {
                        index += 1;
                    } else {
                        slots.copy_within(index + 1..*len, index);
                        *len -= 1;
                    }
                }
            }
            Self::Heap(slots) => slots.retain_mut(keep),
        }
    }
}
