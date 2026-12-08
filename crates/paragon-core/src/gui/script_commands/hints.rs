/// The hash of the column name `StrRef`, the immediate SETDEATHHINT gives the table's int getter (0x00660E7A).
pub const STRREF_HASH: u32 = 0x4063_41BE;

/// `ScriptCommand::SETDEATHHINT` (0x00660DC0): the StrRef of row `hint` in hint table `table` (205 `deathhints` by
/// default). The table's int getter by row ID and column hash (slot +0x28, `CALL EDX` at 0x00660E82) reads it. The
/// value is handed to `LocString::LocString` (0x004D1C70) as it was read, 0 and negative ones too, and becomes the
/// death screen's hint text (slot +0x54 on the GUI's +0xC0, 0x00660EAE). None, and the earlier hint stays, when the
/// install has no such table (`JZ` at 0x00660E6A) or the getter finds no such row or cell (`JZ` at 0x00660E86).
///
/// Left: the death GUI's lookup (scene 0x13 by the GUI manager's slot +0x60, `JZ` at 0x00660E54), a scene the client
/// always holds; the hint is `Interface::death_hint` here, the StrRef itself, as the LocString keeps the id
/// (`SetStringId` 0x004D1C50) for the screen to read its text. The temporary's destructor (0x004C0DB0, 0x00660EBC)
/// frees memory alone.
pub fn set_death_hint(data: &dyn crate::world::game::Data, table: i32, hint: i32) -> Option<u32> {
    data.m2da_int_hashed(table, STRREF_HASH as i32, hint)
        .map(|strref| strref as u32)
}

/// `ScriptCommand::SETLOADHINT` (0x00660EE0): the StrRef of row `hint` in hint table `table` (206 `loadhints` by
/// default), read as SETDEATHHINT reads its own: the table's int getter by row ID and the column hash 0x406341BE (slot
/// +0x28, `CALL EDX` at 0x00660FA2), the value handed to `LocString::LocString` (0x004D1C70) as it was read, 0 and
/// negative ones too, and on to the Loading scene's text (`ForScript_SetLoadHint` 0x00652730). None, and the earlier
/// hint stays, when the install has no such table (`JZ` at 0x00660F8A) or the getter finds no such row or cell (`JZ` at
/// 0x00660FA6).
///
/// Left: the Loading scene's lookup (scene 0x0E by the GUI manager's slot +0x60, `JZ` at 0x00660F74), a scene the
/// client always holds; the hint is `Interface::load_hint` here, the StrRef itself, as the LocString keeps the id for
/// the loading screen to read its text. The temporary's destructor (0x004C0DB0, 0x00660FD2) frees memory alone.
pub fn set_load_hint(data: &dyn crate::world::game::Data, table: i32, hint: i32) -> Option<u32> {
    data.m2da_int_hashed(table, STRREF_HASH as i32, hint)
        .map(|strref| strref as u32)
}
