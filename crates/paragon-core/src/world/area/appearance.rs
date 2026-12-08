//! Creature dimensions from appearance tables.

/// The gender byte `CAppearance::SizeFromAprBase` (0x00748A40) compares the appearance's +0x50 with: 2, a woman (the
/// `CMP byte ptr [ESI + 0x50], 0x2` at 0x00748A7C).
pub const FEMALE_GENDER: i32 = 2;

/// The preset radius `CAppearance::SizeFromAprBase` (0x00748A40) starts with: the float 0x3F19999A (0.6), kept where
/// its `CRules::GetFloat` finds no cell (the call at 0x00748A77, the preset stored at 0x00748A51).
pub const PRESET_RADIUS: f32 = 0.6;
/// The preset height of the same function: the float 0x3FE66666 (1.8), kept where its second `CRules::GetFloat`
/// (the call at 0x00748AAA) finds no cell.
pub const PRESET_HEIGHT: f32 = 1.8;

/// Whether an appearance's gender byte (+0x50) is a woman's, which `CAppearance::SizeFromAprBase` (0x00748A7C) tests to
/// read the female height.
pub fn is_female(gender: i32) -> bool {
    gender == FEMALE_GENDER
}

/// The apr_base column `CAppearance::SizeFromAprBase` reads the height from (by its name's hash): `Height_F` for a
/// woman (0x00748A8B, `PUSH 0x1b23d645`), else `Height` (0x00748A9C, `PUSH 0xdd1f4c1`).
pub fn height_column(female: bool) -> &'static str {
    if female { "Height_F" } else { "Height" }
}

/// An appearance's size as `CAppearance::SizeFromAprBase` leaves it: its radius (+0x60), its height (+0x64).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AprBaseSize {
    pub radius: f32,
    pub height: f32,
}

impl AprBaseSize {
    /// The diagonal `SetRadius` (0x007484A0) and `SetHeight` (0x007484E0) keep at +0x68 once both are set:
    /// sqrt((2 radius)^2 + height^2).
    pub fn size(&self) -> f32 {
        ((2.0 * self.radius).powi(2) + self.height.powi(2)).sqrt()
    }
}

/// `CAppearance::SizeFromAprBase` (0x00748A40): an appearance sized from its apr_base row (`cell` reads a column of
/// that row, `None` where it has none, as `CRules::GetFloat` 0x00A2CC80 finds no cell or there are no rules). The
/// radius is `PerSpace` (0x00748A77) over [`PRESET_RADIUS`], the height [`height_column`] of `gender` (0x00748A7C,
/// 0x00748AAA) over [`PRESET_HEIGHT`]: a found cell is taken whatever it holds, 0 too. `SetRadius` (0x00748AB9), then
/// `SetHeight` (0x00748AC8), store them.
pub fn size_from_apr_base(cell: impl Fn(&str) -> Option<f32>, gender: i32) -> AprBaseSize {
    AprBaseSize {
        radius: cell("PerSpace").unwrap_or(PRESET_RADIUS),
        height: height_from_apr_base(cell, gender),
    }
}

/// The height `CAppearance::SizeFromAprBase` (0x00748A40) hands `SetHeight` (0x00748AC8), alone, for a reader of the
/// appearance's +0x64 that has no use for its radius: the row's [`height_column`] of `gender` (0x00748A7C, the
/// `GetFloat` at 0x00748AAA), a found cell whatever it holds, [`PRESET_HEIGHT`] (0x00748A5D) where `cell` finds none.
pub fn height_from_apr_base(cell: impl Fn(&str) -> Option<f32>, gender: i32) -> f32 {
    cell(height_column(is_female(gender))).unwrap_or(PRESET_HEIGHT)
}

/// [`height_from_apr_base`] of the appearance `row` read from the tables: apr_base's `Height_F` for a woman, its
/// `Height` for anyone else (0x00748A7C), [`PRESET_HEIGHT`] (0x00748A5D) where the cell is absent.
pub fn apr_base_height(tables: &dyn crate::world::game::Data, row: i32, gender: i32) -> f32 {
    let cell = if is_female(gender) {
        crate::tables::apr_base::height_f(tables, row)
    } else {
        crate::tables::apr_base::height(tables, row)
    };
    cell.unwrap_or(PRESET_HEIGHT)
}
