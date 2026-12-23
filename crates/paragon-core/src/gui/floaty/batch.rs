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
    /// Console `FloatyCapsule` (`FLOATY_SYMBOL_CAPSULE = 6`) action icon updates for `gp_floatylayer.gfx`.
    pub(super) capsule_icon_ids: Vec<u32>,
    pub(super) capsule_icon_names: Vec<String>,
    /// Console `FloatyCapsule` stats/name/health updates for `gp_floatylayer.gfx`.
    pub(super) capsule_stats_ids: Vec<u32>,
    pub(super) capsule_stats_flags: Vec<i32>,
    pub(super) capsule_stats_names: Vec<String>,
    pub(super) capsule_stats_current: Vec<i32>,
    pub(super) capsule_stats_total: Vec<i32>,
    pub(super) capsule_stats_ranks: Vec<i32>,
    /// `FloatyLayer.DisplayStatusMessage(text, colour)` (0x0063C260), in order.
    pub status: Vec<(String, u32)>,
    /// `FloatyLayer.UpdateActionBarFloatyData(id, value, held)` (`ActionBarFloaty::Update` 0x00764B20): a direct call
    /// from the floaty's own update, so made before the frame's arrays are set.
    pub bars: Vec<(u32, f32, bool)>,
}

fn append_list<T>(to: &mut Vec<T>, from: &mut Vec<T>) {
    if to.is_empty() && to.capacity() < from.capacity() {
        std::mem::swap(to, from);
    } else {
        to.append(from);
    }
}

fn numbers<T: Copy + Into<f64>>(v: &[T]) -> BatchArray {
    BatchArray::Numbers(v.iter().map(|&x| x.into()).collect())
}

fn strings(v: &[String]) -> BatchArray {
    BatchArray::Strings(v.to_vec())
}

// Every movie array is queued, even when its group's ID list is empty. Only delivery checks the IDs.
macro_rules! batch_groups {
    ($($ids:ident => [$(($path:literal, $convert:ident, $field:ident)),+ $(,)?]),+ $(,)?) => {
        /// Keep the next frame after anything queued while the movie was unavailable (0x0063E5DB).
        pub fn append(&mut self, mut other: Self) {
            $($(append_list(&mut self.$field, &mut other.$field);)+)+
            append_list(&mut self.status, &mut other.status);
            append_list(&mut self.bars, &mut other.bars);
        }

        /// SetArray (movie view +0x34) in engine order. The host calls ProcessBatchUpdates once if any
        /// arrays were set (0x0063F96B).
        pub fn arrays(&self) -> Vec<(&'static str, BatchArray)> {
            let lengths = [$(if self.$ids.is_empty() { 0 } else { [$($path),+].len() }),+];
            let mut out = Vec::with_capacity(lengths.into_iter().sum());
            $(if !self.$ids.is_empty() {
                out.extend([$(($path, $convert(&self.$field))),+]);
            })+
            out
        }
    };
}

impl Batch {
    pub(super) fn queue_destroy(&mut self, id: u32) {
        self.hide_ids.push(id);
        self.destroy_ids.push(id);
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Creates a console `FloatyCapsule` (`FLOATY_SYMBOL_CAPSULE = 6`) on `gp_floatylayer.gfx`.
    pub fn create_console_capsule(&mut self, id: u32) {
        const FLOATY_SYMBOL_CAPSULE: i32 = 6;
        self.create_ids.push(id);
        self.create_symbols.push(FLOATY_SYMBOL_CAPSULE);
        self.show_ids.push(id);
    }

    /// Destroys a previously created console `FloatyCapsule`.
    pub fn destroy_console_capsule(&mut self, id: u32) {
        self.queue_destroy(id);
    }

    /// Updates a console `FloatyCapsule`'s stage position, circular action icon (`TargetExamine`,
    /// `TargetDialogue`, `TargetOpenContainer`, `TargetAttack`, `TargetPartyMember`, etc.),
    /// and nameplate/health stats.
    pub fn update_console_capsule(
        &mut self,
        id: u32,
        x: f32,
        y: f32,
        distance: f32,
        icon: Option<&str>,
        stats: Option<(i32, String, i32, i32, i32)>,
    ) {
        self.update_ids.push(id);
        self.update_values.extend([x, y, distance, 1.0, 1.0]);
        self.update_offsets.push(0);
        if let Some(icon_name) = icon {
            self.capsule_icon_ids.push(id);
            self.capsule_icon_names.push(icon_name.to_owned());
        }
        if let Some((flags, name, current, total, rank)) = stats {
            self.capsule_stats_ids.push(id);
            self.capsule_stats_flags.push(flags);
            self.capsule_stats_names.push(name);
            self.capsule_stats_current.push(current);
            self.capsule_stats_total.push(total);
            self.capsule_stats_ranks.push(rank);
        }
    }

    batch_groups! {
        create_ids => [
            ("FloatyLayer.BatchCreateIDs", numbers, create_ids),
            ("FloatyLayer.BatchCreateSymbolIDs", numbers, create_symbols),
        ],
        destroy_ids => [("FloatyLayer.BatchDestroyIDs", numbers, destroy_ids)],
        show_ids => [("FloatyLayer.BatchShowIDs", numbers, show_ids)],
        hide_ids => [("FloatyLayer.BatchHideIDs", numbers, hide_ids)],
        update_ids => [
            ("FloatyLayer.BatchUpdateIDs", numbers, update_ids),
            ("FloatyLayer.BatchUpdatePositionsScalesAlphas", numbers, update_values),
            ("FloatyLayer.BatchUpdateOffsets", numbers, update_offsets),
        ],
        message_ids => [
            ("FloatyLayer.BatchUpdateMessageIDs", numbers, message_ids),
            ("FloatyLayer.BatchUpdateMessageStrings", strings, message_strings),
            ("FloatyLayer.BatchUpdateMessageStyles", numbers, message_styles),
            ("FloatyLayer.BatchUpdateMessageColours", numbers, message_colours),
            ("FloatyLayer.BatchUpdateMessageDurations", numbers, message_durations),
        ],
        stats_ids => [
            ("FloatyLayer.BatchUpdateStatsIDs", numbers, stats_ids),
            ("FloatyLayer.BatchUpdateStatsFlags", numbers, stats_flags),
            ("FloatyLayer.BatchUpdateStatsNames", strings, stats_names),
            ("FloatyLayer.BatchUpdateStatsCurrentHealths", numbers, stats_current),
            ("FloatyLayer.BatchUpdateStatsTotalHealths", numbers, stats_total),
            ("FloatyLayer.BatchUpdateStatsRanks", numbers, stats_ranks),
        ],
        icon_ids => [
            ("FloatyLayer.BatchUpdateIconIDs", numbers, icon_ids),
            ("FloatyLayer.BatchUpdateIconNames", strings, icon_names),
        ],
        offscreen_ids => [
            ("FloatyLayer.BatchUpdateOffscreenIDs", numbers, offscreen_ids),
            ("FloatyLayer.BatchUpdateOffscreenTypes", numbers, offscreen_types),
            ("FloatyLayer.BatchUpdateOffscreenXs", numbers, offscreen_xs),
            ("FloatyLayer.BatchUpdateOffscreenYs", numbers, offscreen_ys),
        ],
        capsule_icon_ids => [
            ("FloatyLayer.BatchUpdateCapsuleIconIDs", numbers, capsule_icon_ids),
            ("FloatyLayer.BatchUpdateCapsuleIconNames", strings, capsule_icon_names),
        ],
        capsule_stats_ids => [
            ("FloatyLayer.BatchUpdateCapsuleStatsIDs", numbers, capsule_stats_ids),
            ("FloatyLayer.BatchUpdateCapsuleStatsFlags", numbers, capsule_stats_flags),
            ("FloatyLayer.BatchUpdateCapsuleStatsNames", strings, capsule_stats_names),
            ("FloatyLayer.BatchUpdateCapsuleStatsCurrentHealths", numbers, capsule_stats_current),
            ("FloatyLayer.BatchUpdateCapsuleStatsTotalHealths", numbers, capsule_stats_total),
            ("FloatyLayer.BatchUpdateCapsuleStatsRanks", numbers, capsule_stats_ranks),
        ],
    }
}

/// One list of the batch as the movie is given it (`SetArray`): numbers, or strings.
#[derive(Clone, Debug, PartialEq)]
pub enum BatchArray {
    Numbers(Vec<f64>),
    Strings(Vec<String>),
}
