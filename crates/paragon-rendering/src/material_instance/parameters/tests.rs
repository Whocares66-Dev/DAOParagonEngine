use super::*;

#[test]
fn has_float_parameter_0x004ff3f0() {
    let rows: &[(&[&str], &str, bool)] = &[
        // HasFloatParameter (0x004FF3F0): a name the float table holds, written as stored, is found (the found byte
        // MapTryFind 0x004F2F00 sets at 0x004F2F4B, returned at 0x004FF420).
        (&["mml_fA", "mml_fB"], "mml_fA", true),
        (&["mml_fA", "mml_fB"], "mml_fB", true),
        // 0x004F2F26, 0x004F2F49: the found byte is cleared and stays so where find gives the table's end: a name
        // the table lacks is not found, and none is in an empty table.
        (&["mml_fA"], "mml_fC", false),
        (&["mml_fA"], "", false),
        (&[], "mml_fA", false),
        // GetOrAddId (0x00506D40) finds the id by the characters as written (`Crc32Wide` 0x004CA9A0 of them, the
        // compare at 0x00A28C50): a name differing from a held one only in case is another name.
        (&["mml_fA"], "mml_fa", false),
        (&["mml_fA"], "MML_FA", false),
    ];
    for &(table, name, found) in rows {
        assert_eq!(has_float_parameter(table.iter().copied(), name), found, "{name:?}");
    }
}
