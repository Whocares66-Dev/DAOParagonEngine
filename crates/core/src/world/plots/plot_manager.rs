//! `PlotManager`'s plots: their stored words by key.

use crate::world::World;
use std::collections::HashMap;

/// The plot manager's plots (`PlotManager` +0x8, a `std::list` of (key, four words) nodes: 0x0075CE00 walks it from the head
/// to write the save, every entry, in the order the list holds): kept in the order they were made, which a save's plot list
/// shows. A key found by hash beside the list; nothing is ever taken out but all of them (`create_party`).
#[derive(Clone, Debug, Default)]
pub(crate) struct PlotContainer {
    entries: Vec<(String, [u32; 4])>,
    index: HashMap<String, usize>,
}

impl PlotContainer {
    fn get(&self, key: &str) -> Option<[u32; 4]> {
        self.index.get(key).map(|&i| self.entries[i].1)
    }

    /// The words of `key`, the entry made at the end of the list where there is none.
    fn entry(&mut self, key: &str) -> &mut [u32; 4] {
        let i = *self.index.entry(key.to_owned()).or_insert_with(|| {
            self.entries.push((key.to_owned(), [0; 4]));
            self.entries.len() - 1
        });
        &mut self.entries[i].1
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }
}

impl World {
    /// Every plot's stored words by its key (its GUID, lowercase, or the name it was asked by), in the order the plots were
    /// made here and zero words included: what a save's plot manager keeps (`PlotManager::WriteToSave` 0x0075CE00 walks its list
    /// from the head and writes every entry; the exe's list is a hash map's, whose order nothing reads).
    pub fn plots_stored(&self) -> Vec<(String, [u32; 4])> {
        self.plots.entries.clone()
    }

    /// A plot's stored words as a save keeps them, by its GUID.
    pub fn restore_plot(&mut self, guid: &str, words: [u32; 4]) {
        self.set_plot_words(&guid.to_ascii_lowercase(), words);
    }

    /// Whether a plot's stored flag is set as kept here (plots by GUID, without case), without
    /// its file's state or its script: `Functions::plot_flag` is the engine's read.
    pub fn plot_flag(&self, plot: &str, flag: i32) -> bool {
        self.plots
            .get(&plot.to_ascii_lowercase())
            .is_some_and(|w| crate::world::plots::stored(&w, flag))
    }

    /// A plot's stored words by its key (plots.rs), `file`'s where none are kept yet.
    pub fn plot_words(&self, key: &str, file: [u32; 4]) -> [u32; 4] {
        self.plots.get(key).unwrap_or(file)
    }

    pub(crate) fn set_plot_words(&mut self, key: &str, words: [u32; 4]) {
        *self.plots.entry(key) = words;
    }

    /// Sets a plot's stored flag as kept here, without its file's state or its script:
    /// `Functions::set_plot_flag` is the engine's write.
    pub fn set_plot_flag(&mut self, plot: &str, flag: i32, set: bool) {
        let words = self.plots.entry(&plot.to_ascii_lowercase());
        if (0..crate::world::plots::FIRST_DEFINED).contains(&flag) {
            let bit = 1u32 << (flag % 32);
            let word = &mut words[(flag / 32) as usize];
            *word = if set { *word | bit } else { *word & !bit };
        }
    }
}

#[cfg(test)]
mod tests {

    /// `PlotManager::WriteToSave` (0x0075CE00): every plot of the manager's list is written, a plot whose words are all zero like
    /// the rest, and a plot set again is the same entry. The list's own order (a hash map's list, walked from its head) is the
    /// exe's and no rule of a save, so the keys are compared in sorted order.
    #[test]
    fn plot_manager_write_to_save_0x0075ce00_lists_every_plot_made() {
        let mut w = crate::world::World::default();
        w.set_plot_flag("zz-plot", 3, true);
        w.set_plot_flag("aa-plot", 1, true);
        w.set_plot_flag("mm-plot", 2, true);
        // Cleared again: the plot stays in the list, with zero words.
        w.set_plot_flag("aa-plot", 1, false);
        // A plot set again keeps its place.
        w.set_plot_flag("zz-plot", 4, true);
        let mut stored = w.plots_stored();
        stored.sort();
        let keys: Vec<&str> = stored.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["aa-plot", "mm-plot", "zz-plot"]);
        assert_eq!(stored[0].1, [0; 4]);
    }

    /// `PlotManager::WriteToSave` (0x0075CE00): the loop tests no word, so a plot whose words are all zero is written with them.
    #[test]
    fn plot_manager_write_to_save_0x0075ce00_writes_a_zero_plot_with_zero_words() {
        let mut w = crate::world::World::default();
        w.set_plot_flag("cleared", 5, true);
        w.set_plot_flag("cleared", 5, false);
        assert_eq!(w.plots_stored(), [("cleared".to_owned(), [0; 4])]);
    }

    /// `PlotManager::WriteToSave` (0x0075CE00): each plot is written with its key (0x4012) and its four words in order
    /// (0x4013 to 0x4016, node+0x2C to +0x38).
    #[test]
    fn plot_manager_write_to_save_0x0075ce00_writes_each_plots_key_and_four_words_in_order() {
        let mut w = crate::world::World::default();
        w.set_plot_flag("words", 0, true);
        w.set_plot_flag("words", 33, true);
        w.set_plot_flag("words", 66, true);
        w.set_plot_flag("words", 127, true);
        w.set_plot_flag("other", 1, true);
        let stored = w.plots_stored();
        let words = stored.iter().find(|(k, _)| k == "words").map(|(_, v)| *v);
        assert_eq!(words, Some([1, 2, 4, 1 << 31]));
        let other = stored.iter().find(|(k, _)| k == "other").map(|(_, v)| *v);
        assert_eq!(other, Some([2, 0, 0, 0]));
    }

    /// `PlotManager::WriteToSave` (0x0075CE00): the manager's list has one node per key and the loop writes each once, so a
    /// plot set many times is one entry, holding its latest words.
    #[test]
    fn plot_manager_write_to_save_0x0075ce00_a_plot_set_again_is_one_entry() {
        let mut w = crate::world::World::default();
        w.set_plot_flag("again", 1, true);
        w.set_plot_flag("again", 2, true);
        w.set_plot_flag("again", 1, false);
        assert_eq!(w.plots_stored(), [("again".to_owned(), [4, 0, 0, 0])]);
    }

    /// `PlotManager::WriteToSave` (0x0075CE00): a manager with no plots writes an empty list (`ResizeList(0)`, the jump at
    /// 0x0075CE96 past the loop).
    #[test]
    fn plot_manager_write_to_save_0x0075ce00_no_plots_writes_an_empty_list() {
        let w = crate::world::World::default();
        assert!(w.plots_stored().is_empty());
    }
}
