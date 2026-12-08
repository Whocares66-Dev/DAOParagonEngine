/// The picture of an area's map and where it lies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaMap {
    pub texture: String,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// The part of the picture the map fills.
    pub width: f32,
    pub height: f32,
    /// The size the area map is laid out in: the picture's width and height in pixels times `width` and `height`
    /// (`MapImage_mc._width * Area.MinimapWidth`).
    pub pixels: (f32, f32),
    /// `Area.ResRef` (+0x480, named by `CCArea::CCArea` 0x00688CB0): empty as the constructor leaves it, and the area's
    /// resref only where its level has no `_mmi.gff` (`CCArea::Load` 0x0068B1B0, the one store at 0x0068BA14).
    pub resref: String,
}

/// The `_mmi.gff` field of the part of the texture the map's picture fills (`CCArea::Load` 0x0068B1B0 reads it at
/// 0x0068B757, its default (1, 1, 1) from 0x0068B733).
pub const MMI_TEXTURE_COORDS: u32 = 0xC41;
/// The `_mmi.gff` field of the map's lower left corner, x then y (`CCArea::Load` reads it at 0x0068B6B0, its default
/// 0).
pub const MMI_LOWER_LEFT: u32 = 0xC42;
/// The `_mmi.gff` field of the map's upper right corner, x then y (`CCArea::Load` reads it at 0x0068B702, its default
/// 0).
pub const MMI_UPPER_RIGHT: u32 = 0xC43;

/// How many characters of the area's resref name the map's picture of a level without a `_mmi.gff` (`CCArea::Load`
/// 0x0068B1B0: the 6 pushed to `ECString::Left` at 0x0068BA42).
const MINIMAP_RESREF_CHARS: usize = 6;

/// The fields of a level's `<layout>_mmi.gff` as they were read: the floats of each, empty where the field is absent.
#[derive(Clone, Copy, Debug, Default)]
pub struct MiniMapInfo<'a> {
    /// [`MMI_TEXTURE_COORDS`].
    pub texture_coords: &'a [f32],
    /// [`MMI_LOWER_LEFT`].
    pub lower_left: &'a [f32],
    /// [`MMI_UPPER_RIGHT`].
    pub upper_right: &'a [f32],
}

/// An area's map as `CCArea::Load` (0x0068B1B0, 0x0068B588 to 0x0068BAC2) sets it, `pixels` left for the caller to fill
/// from the picture.
///
/// `mmi` is the level's `<layout>_mmi.gff` (0x0068B616, its name made at 0x0068B629), none where it is not found. With
/// the file:
/// - The corners come from [`MMI_LOWER_LEFT`] and [`MMI_UPPER_RIGHT`], each defaulting to 0 where its field is absent.
///   The part of the picture filled comes from [`MMI_TEXTURE_COORDS`], defaulting to 1 (0x0068B788 to 0x0068B818).
/// - The texture is the layout lowered with `_mmap_ph` after it (0x0068B822 to 0x0068B861) where `has_texture` finds
///   `<texture>.dds` (`HasResource` 0x0068B8BA). Otherwise it is the lowered layout with `_mmap` after it (0x0068B8E5
///   to 0x0068B92C).
///
/// Without the file:
/// - The corners are the layout's own bounds, `layout_bounds` (left, bottom, right, top: the level's +0x64, its +0x50,
///   +0x54, +0x60, +0x64, 0x0068B94E to 0x0068B9DB), and the whole picture is filled (the 1s set at 0x0068B5EE).
/// - `Area.ResRef` (+0x480) is set to the area's resref (0x0068B9DD to 0x0068BA14); with the file it stays empty.
/// - The texture is `minimap_` and the first six characters of the area's resref (`Left(6)`, 0x0068BA2A to 0x0068BA91).
///
/// `resref` is the area's own (+0x80), read as a `CResRef` gives its text (`ResRef::ToCString` 0x00A29F40): lower case,
/// at most 32 characters ([`crate::world::pool::pool_key`]).
///
/// The map's attributes are, by the names `CCArea::CCArea` (0x00688CB0) gives them: +0x50C MinimapBottom, +0x51C
/// MinimapLeft, +0x52C MinimapTop, +0x53C MinimapRight, +0x54C MinimapWidth, +0x55C MinimapHeight, +0x4D0 Minimap.
///
/// None where there is no file and no bounds.
///
/// Left as it is:
/// - The 0s and 1s written first (0x0068B588 to 0x0068B614) are the defaults both paths replace or keep; no reader
///   comes between.
/// - The rest of the load is other Rust's: the save's record of the area and its objects (`ReadFromSave` 0x006882C0,
///   paragon's save/savegame.rs and world/level.rs), the rooms seen (0x0068B470 to 0x0068B52B, paragon's
///   world/rooms.rs), `ApplyAreaDataGrade` (0x0067AFD0, frame_effects/lists.rs) and the explored grid (0x0068BACF to
///   0x0068BDC0, [`crate::gui::panels::fog::Grid::of_area`]).
/// - +0x234, the flag of an area being read from a save (0x0068B36D), has nothing to gate: scripts run here only after
///   the load (combat/aoe.rs, `region_event`).
/// - +0x22C, the grid's byte count (0x0068B404), the reserves (0x0068B3A7, 0x0068B3B3, 0x0068B54E) and the message
///   receiver (0x0068BE0F) are the exe's own storage and plumbing.
/// - The failures (no `.are`, 0x0068B2A8; no layout, 0x0068B303; a null `operator new`, 0x0068BAE7) are not reached in
///   shipped play: every area of a list is made from an `.are` the install has (world/transition.rs, `areas_to_build`).
pub fn area_load_minimap(
    layout: &str,
    resref: &str,
    mmi: Option<MiniMapInfo>,
    has_texture: impl Fn(&str) -> bool,
    layout_bounds: impl FnOnce() -> Option<(f32, f32, f32, f32)>,
) -> Option<AreaMap> {
    let pair = |v: &[f32], default: f32| {
        (
            v.first().copied().unwrap_or(default),
            v.get(1).copied().unwrap_or(default),
        )
    };
    let Some(mmi) = mmi else {
        let (left, bottom, right, top) = layout_bounds()?;
        let resref = crate::world::pool::pool_key(resref);
        let six: String = resref.chars().take(MINIMAP_RESREF_CHARS).collect();
        return Some(AreaMap {
            texture: format!("minimap_{six}"),
            resref,
            left,
            right,
            top,
            bottom,
            width: 1.0,
            height: 1.0,
            pixels: (0.0, 0.0),
        });
    };
    let (left, bottom) = pair(mmi.lower_left, 0.0);
    let (right, top) = pair(mmi.upper_right, 0.0);
    let (width, height) = pair(mmi.texture_coords, 1.0);
    let lowered = layout.to_ascii_lowercase();
    let placeholder = format!("{lowered}_mmap_ph");
    let texture = if has_texture(&format!("{placeholder}.dds")) {
        placeholder
    } else {
        format!("{lowered}_mmap")
    };
    Some(AreaMap {
        texture,
        left,
        right,
        top,
        bottom,
        width,
        height,
        pixels: (0.0, 0.0),
        resref: String::new(),
    })
}

/// A level's own bounds, which [`area_load_minimap`] takes where the level has no `_mmi.gff`: the union of its rooms'
/// boxes (the `.arl`'s rooms, each its lower and upper corner), left, bottom, right, top. A room whose corners lack an
/// x or a y is passed over; none where no room has both.
pub fn layout_bounds<'a>(rooms: impl IntoIterator<Item = (&'a [f32], &'a [f32])>) -> Option<(f32, f32, f32, f32)> {
    let (mut left, mut bottom, mut right, mut top) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (lo, hi) in rooms {
        if let ([a, b, ..], [c, d, ..]) = (lo, hi) {
            left = left.min(*a);
            bottom = bottom.min(*b);
            right = right.max(*c);
            top = top.max(*d);
        }
    }
    (left <= right).then_some((left, bottom, right, top))
}

impl AreaMap {
    /// `GUI::WorldToMapPosition` (0x0060CA10): a place in the controlled creature's area as the movies lay it out, in
    /// the map picture's pixels: x from the left edge over the width of the rectangle, y from the top edge down (the
    /// area's Top, +0x52C, is the one taken off, over Bottom - Top, +0x50C), each times the area's map size (+0x578,
    /// +0x57C). That size is `pixels`: `CCArea::SetCurrent` (0x006880E0) writes +0x578 and +0x57C as the area's two
    /// fractions (+0x54C, +0x55C: `width` and `height`) times the map texture's width and height (0x00688273,
    /// 0x00688282).
    ///
    /// The two differences and their quotient are worked unrounded (x87, 0x0060CAA9-0x0060CAAF) and the quotient
    /// rounded to a float (0x0060CAB1) before the float product with the size.
    pub fn world_to_map_position(&self, x: f32, y: f32) -> (f32, f32) {
        let fraction = |v: f32, from: f32, to: f32| {
            let from = f64::from(from);
            ((f64::from(v) - from) / (f64::from(to) - from)) as f32
        };
        (
            fraction(x, self.left, self.right) * self.pixels.0,
            fraction(y, self.top, self.bottom) * self.pixels.1,
        )
    }
}

#[cfg(test)]
#[path = "area_tests.rs"]
mod tests;
