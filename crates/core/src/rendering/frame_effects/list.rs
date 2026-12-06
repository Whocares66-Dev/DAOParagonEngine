//! A list of frame effects (`Renderer::FrameBufferEffects`, 0x14 bytes): the effects in the order they draw, and the
//! list's own switch. A list holds its effects by reference, as the exe's holds pointers; the effects themselves are
//! kept by the system ([`super::FrameEffects`]), and an owner (an area, the book's blur, a conversation, a cut's
//! action) keeps its own effect's [`EffectId`].
//!
//! A list's order is ascending layer by the game's sort ([`sort_by_layer`]), which reverses a run of equal layers every
//! time it runs: an area's list is sorted once after its file's effects are all added, the screen list at each add.

use super::Effects;

/// An effect the system keeps: what a list, an owner and a requirement hold of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EffectId(pub(super) u32);

/// One list: its effects in drawing order, and its switch.
#[derive(Clone, Debug)]
pub struct EffectList {
    effects: Vec<EffectId>,
    /// +0x10: off, the list sends nothing (`SendEvent` 0x00456C10 tests it first). On from the constructor
    /// (0x004572D0); a cut's load and teardown write the current area list's
    /// ([`super::FrameEffects::set_level_effects`]).
    switched_on: bool,
}

impl Default for EffectList {
    fn default() -> Self {
        Self {
            effects: Vec::new(),
            switched_on: true,
        }
    }
}

impl EffectList {
    pub fn ids(&self) -> &[EffectId] {
        &self.effects
    }

    pub fn switched_on(&self) -> bool {
        self.switched_on
    }

    pub(super) fn switch(&mut self, on: bool) {
        self.switched_on = on;
    }

    pub fn contains(&self, id: EffectId) -> bool {
        self.effects.contains(&id)
    }

    /// `Add` 0x00457400 with the sort: pushed at the back, then the whole list sorted.
    pub(super) fn add(&mut self, id: EffectId, effects: &Effects) {
        self.push(id);
        self.sort(effects);
    }

    /// `Add` 0x00457400 without the sort: pushed at the back.
    pub(super) fn push(&mut self, id: EffectId) {
        self.effects.push(id);
    }

    /// `Sort` 0x00457250, by each effect's layer.
    pub(super) fn sort(&mut self, effects: &Effects) {
        sort_by_layer(&mut self.effects, |id| effects[id].program().layer);
    }

    /// `Core::VectorRemoveValue` (0x004E9640), as every owner takes its effect out: the first entry of it.
    pub(super) fn remove(&mut self, id: EffectId) {
        if let Some(at) = self.effects.iter().position(|e| *e == id) {
            self.effects.remove(at);
        }
    }

    /// `Find` 0x00456CA0: the first effect whose name equals the given one without regard to case.
    pub(super) fn find(&self, name: &str, effects: &Effects) -> Option<EffectId> {
        self.effects
            .iter()
            .copied()
            .find(|id| effects[id].name().eq_ignore_ascii_case(name))
    }

    /// The list emptied, its effects given back for the system to let go (`DeleteAll` 0x00457860).
    pub(super) fn take_all(&mut self) -> Vec<EffectId> {
        std::mem::take(&mut self.effects)
    }
}

/// The game's sort of a list by layer (`FrameBufferEffects::Sort` 0x00457250, MSVC's insertion sort at 32 or fewer,
/// 0x00456900), the layer compared unsigned: an element not greater than the first goes to the front, else back past
/// every element it is not greater than, so a run of equal layers comes out reversed.
pub fn sort_by_layer<T>(list: &mut [T], layer: impl Fn(&T) -> u32) {
    for i in 1..list.len() {
        let x = layer(&list[i]);
        if x <= layer(&list[0]) {
            list[..=i].rotate_right(1);
        } else {
            let mut j = i;
            while x <= layer(&list[j - 1]) {
                j -= 1;
            }
            list[j..=i].rotate_right(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ties come out reversed (0x00456900): the Fade's .arl lists da_bloom, da_hsvmatrix, da_fade and a capture of its
    /// frame draws da_fade first (dev/FRAME_EFFECTS.md, #206).
    #[test]
    fn the_sort_reverses_ties() {
        let mut list = [("da_bloom", 10), ("da_hsvmatrix", 20), ("da_fade", 10)];
        sort_by_layer(&mut list, |e| e.1);
        assert_eq!(list.map(|e| e.0), ["da_fade", "da_bloom", "da_hsvmatrix"]);
        let mut list = [("a", 5), ("b", 1), ("c", 5), ("d", 3), ("e", 1)];
        sort_by_layer(&mut list, |e| e.1);
        assert_eq!(list.map(|e| e.0), ["e", "b", "d", "c", "a"]);
    }

    /// Sort 0x00457250 hands the whole range to _Sort (0x00457284), and the insertion sort's walk-back (0x00456950)
    /// stops only at a smaller layer: every list comes out lowest layer first; an empty or single list is left
    /// (0x00456909).
    #[test]
    fn the_sort_orders_the_whole_list_by_layer() {
        let mut list = [("a", 30), ("b", 0), ("c", 20), ("d", 10), ("e", 5), ("f", 40), ("g", 1)];
        sort_by_layer(&mut list, |e| e.1);
        assert_eq!(list.map(|e| e.0), ["b", "g", "e", "d", "c", "a", "f"]);
        let mut empty: [(&str, u32); 0] = [];
        sort_by_layer(&mut empty, |e| e.1);
        let mut one = [("a", 7)];
        sort_by_layer(&mut one, |e| e.1);
        assert_eq!(one, [("a", 7)]);
    }

    /// The compare is unsigned (`ja` at 0x00456930 and 0x0045695C): a layer written negative sorts after every other.
    #[test]
    fn a_negative_layer_sorts_last() {
        let mut list = [("negative", -1i32 as u32), ("high", 1000), ("low", 0)];
        sort_by_layer(&mut list, |e| e.1);
        assert_eq!(list.map(|e| e.0), ["low", "high", "negative"]);
    }
}
