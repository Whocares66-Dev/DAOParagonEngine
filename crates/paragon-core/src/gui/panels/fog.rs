//! The area map's fog of war (issue #19): the explored grid, the mask picture the map movie erases the map with. Moved
//! from the app's ui/fog.rs (#392), whose head says what was taken from where; the app keeps the map notes on their
//! objects.

mod grid;
mod mask;
mod visibility;

pub use grid::Grid;
pub use mask::compose;
pub use visibility::{PLOT_ASSIST_DESTINATIONS_SHOWN, SEEN, marking_place};

/// The double 2.0 at 0x00AE7108 `CellToClip` (0x007C9700) doubles a cell's fraction of the rectangle by.
const CLIP_SCALE: f32 = 2.0;
/// The minimap's radius, 36 m (the global 0xC38DF0), and the distance from an explored cell within which an object
/// shows on the full map: 0.95 of it (0xC38DF4, 0x007C9A50).
const RADIUS: f32 = 36.0;
