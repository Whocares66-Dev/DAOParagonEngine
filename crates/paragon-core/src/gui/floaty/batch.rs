/// The frame's lists for the movie, in the engine's set order (0x0063E96A-0x0063F820) and with its types: the creates,
/// destroys, shows and hides; the places; then each kind's data. The status lines are `DisplayStatusMessage`'s direct
/// calls.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batch {
    pub(super) create_ids: Vec<u32>,
    pub(super) create_symbols: Vec<i32>,
    pub(super) destroy_ids: Vec<u32>,
    pub(super) show_ids: Vec<u32>,
    pub(super) hide_ids: Vec<u32>,
    pub(super) update_ids: Vec<u32>,
    /// Five a floaty: x, y, the distance, the scale, the alpha.
    pub(super) update_values: Vec<f32>,
    pub(super) update_offsets: Vec<i32>,
    pub(super) message_ids: Vec<u32>,
    pub(super) message_strings: Vec<String>,
    pub(super) message_styles: Vec<i32>,
    pub(super) message_colours: Vec<u32>,
    pub(super) message_durations: Vec<f32>,
    pub(super) stats_ids: Vec<u32>,
    pub(super) stats_flags: Vec<i32>,
    pub(super) stats_names: Vec<String>,
    pub(super) stats_current: Vec<i32>,
    pub(super) stats_total: Vec<i32>,
    pub(super) stats_ranks: Vec<i32>,
    pub(super) icon_ids: Vec<u32>,
    pub(super) icon_names: Vec<String>,
    pub(super) offscreen_ids: Vec<u32>,
    pub(super) offscreen_types: Vec<i32>,
    pub(super) offscreen_xs: Vec<i32>,
    pub(super) offscreen_ys: Vec<i32>,
    /// `FloatyLayer.DisplayStatusMessage(text, colour)` (0x0063C260), in order.
    pub status: Vec<(String, u32)>,
    /// `FloatyLayer.UpdateActionBarFloatyData(id, value, held)` (`ActionBarFloaty::Update` 0x00764B20): a direct call
    /// from the floaty's own update, so made before the frame's arrays are set.
    pub bars: Vec<(u32, f32, bool)>,
}

impl Batch {
    pub(super) fn queue_destroy(&mut self, id: u32) {
        self.hide_ids.push(id);
        self.destroy_ids.push(id);
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Another frame's lists after these: what was queued while the movie could not take it is kept (0x0063E5DB).
    pub fn append(&mut self, mut other: Self) {
        fn append_list<T>(to: &mut Vec<T>, from: &mut Vec<T>) {
            if to.is_empty() && to.capacity() < from.capacity() {
                std::mem::swap(to, from);
            } else {
                to.append(from);
            }
        }
        macro_rules! all {
            ($($f:ident),*) => { $(append_list(&mut self.$f, &mut other.$f);)* };
        }
        all!(
            create_ids,
            create_symbols,
            destroy_ids,
            show_ids,
            hide_ids,
            update_ids,
            update_values,
            update_offsets,
            message_ids,
            message_strings,
            message_styles,
            message_colours,
            message_durations,
            stats_ids,
            stats_flags,
            stats_names,
            stats_current,
            stats_total,
            stats_ranks,
            icon_ids,
            icon_names,
            offscreen_ids,
            offscreen_types,
            offscreen_xs,
            offscreen_ys,
            status,
            bars
        );
    }

    /// The arrays as the movie is given them (`SetArray` through the movie view's +0x34), each group only when its
    /// first list has something, in the engine's order. The host gives each to the movie, then
    /// `FloatyLayer.ProcessBatchUpdates()` once if any was set (0x0063F96B).
    pub fn arrays(&self) -> Vec<(&'static str, BatchArray)> {
        fn ints<T: Copy + Into<f64>>(v: &[T]) -> BatchArray {
            BatchArray::Numbers(v.iter().map(|&x| x.into()).collect())
        }
        fn strings(v: &[String]) -> BatchArray {
            BatchArray::Strings(v.to_vec())
        }
        macro_rules! groups {
            ($($ids:ident => [$(($path:literal, $convert:ident, $field:ident)),+ $(,)?]),+ $(,)?) => {{
                let lengths = [$(if self.$ids.is_empty() { 0 } else { [$($path),+].len() }),+];
                let mut out = Vec::with_capacity(lengths.into_iter().sum());
                $(if !self.$ids.is_empty() {
                    out.extend([$(($path, $convert(&self.$field))),+]);
                })+
                out
            }};
        }
        groups!(
            create_ids => [
                ("FloatyLayer.BatchCreateIDs", ints, create_ids),
                ("FloatyLayer.BatchCreateSymbolIDs", ints, create_symbols),
            ],
            destroy_ids => [("FloatyLayer.BatchDestroyIDs", ints, destroy_ids)],
            show_ids => [("FloatyLayer.BatchShowIDs", ints, show_ids)],
            hide_ids => [("FloatyLayer.BatchHideIDs", ints, hide_ids)],
            update_ids => [
                ("FloatyLayer.BatchUpdateIDs", ints, update_ids),
                ("FloatyLayer.BatchUpdatePositionsScalesAlphas", ints, update_values),
                ("FloatyLayer.BatchUpdateOffsets", ints, update_offsets),
            ],
            message_ids => [
                ("FloatyLayer.BatchUpdateMessageIDs", ints, message_ids),
                ("FloatyLayer.BatchUpdateMessageStrings", strings, message_strings),
                ("FloatyLayer.BatchUpdateMessageStyles", ints, message_styles),
                ("FloatyLayer.BatchUpdateMessageColours", ints, message_colours),
                ("FloatyLayer.BatchUpdateMessageDurations", ints, message_durations),
            ],
            stats_ids => [
                ("FloatyLayer.BatchUpdateStatsIDs", ints, stats_ids),
                ("FloatyLayer.BatchUpdateStatsFlags", ints, stats_flags),
                ("FloatyLayer.BatchUpdateStatsNames", strings, stats_names),
                ("FloatyLayer.BatchUpdateStatsCurrentHealths", ints, stats_current),
                ("FloatyLayer.BatchUpdateStatsTotalHealths", ints, stats_total),
                ("FloatyLayer.BatchUpdateStatsRanks", ints, stats_ranks),
            ],
            icon_ids => [
                ("FloatyLayer.BatchUpdateIconIDs", ints, icon_ids),
                ("FloatyLayer.BatchUpdateIconNames", strings, icon_names),
            ],
            offscreen_ids => [
                ("FloatyLayer.BatchUpdateOffscreenIDs", ints, offscreen_ids),
                ("FloatyLayer.BatchUpdateOffscreenTypes", ints, offscreen_types),
                ("FloatyLayer.BatchUpdateOffscreenXs", ints, offscreen_xs),
                ("FloatyLayer.BatchUpdateOffscreenYs", ints, offscreen_ys),
            ],
        )
    }
}

/// One list of the batch as the movie is given it (`SetArray`): numbers, or strings.
#[derive(Clone, Debug, PartialEq)]
pub enum BatchArray {
    Numbers(Vec<f64>),
    Strings(Vec<String>),
}
