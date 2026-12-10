//! Sync placement spot 1 for large creatures.

use crate::world::game::Data;

macro_rules! sync_spot_table {
    ($file:ident, $id:literal) => {
        $crate::tables::table! { $file = $id {
            /// FindDeathblowSyncPlacement (0x006A3780) stops at a missing percentage.
            percentage: Float "Percentage" 0x414A699C, absent by reader;
            /// FindDeathblowSyncPlacement (0x006A3780) requires the distance. Clip placement starts at 0.0.
            distance: Float "Distance" 0x909085DA, absent by reader;
            /// FindDeathblowSyncPlacement (0x006A3780) requires the angle. Clip placement starts at 0.0.
            angle_targ: Float "AngleTarg" 0x85FFD766, absent by reader;
            /// Clip placement (0x005CA7B0) reads the attack angle into a zeroed local.
            angle_atk: Float "AngleATK" 0x92321B14, absent 0.0;
            /// SetDwarfOffsetFromTable (0x007C160E) uses 0.0 where absent.
            dwarf_offset: Float "DwarfOffset" 0xE639A8C5, absent 0.0;
        } }

        pub(super) fn spot(
            data: &dyn $crate::world::game::Data,
            row: i32,
        ) -> Option<$crate::tables::synclargecreatures1::SyncRow> {
            Some($crate::tables::synclargecreatures1::SyncRow {
                percentage: percentage(data, row)?,
                distance: distance(data, row)?,
                angle_targ: angle_targ(data, row)?,
            })
        }
    };
}
pub(super) use sync_spot_table;

sync_spot_table!(synclargecreatures1, 118);

/// A large creature's sync placement table row (`GdaTables::GetSyncPlacement` 0x005CA7B0, tables 118 to 122,
/// `synclargecreatures1` to `5`, a row per apr_base ID): where an attacker stands to finish it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncRow {
    /// `Percentage` (0x414A699C): the row exists for the search only above 0.
    pub percentage: f32,
    /// `Distance` (0x909085DA): from the target, along its orientation turned by `angle_targ`.
    pub distance: f32,
    /// `AngleTarg` (0x85FFD766), degrees.
    pub angle_targ: f32,
}

type ReadSpot = fn(&dyn Data, i32) -> Option<SyncRow>;

/// The five worksheets in the order FindDeathblowSyncPlacement (0x006A3780) examines them.
pub(crate) const SPOTS: [ReadSpot; 5] = [
    spot,
    super::synclargecreatures2::spot,
    super::synclargecreatures3::spot,
    super::synclargecreatures4::spot,
    super::synclargecreatures5::spot,
];
