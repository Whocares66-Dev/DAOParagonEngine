use super::*;

/// MaterialObjectInstance::ApplyPassParameters 0x004F3340 (the pass block's choice by index, 0x004F334F with no
/// block vector and 0x004F335F with an index past it, is the exe's own storage: values are returned here, not
/// written into a block): nothing is applied while the instance is not enabled (0x004F3347); a request is given the
/// instance's own value (0x004F339A, 0x004F3050) and the object's only where the instance has none (0x004F33A1,
/// 0x004FF7A0); a request neither has is left out; an empty pass applies nothing (0x004F3392) and the loop ends
/// after the last request (0x004F33BB).
#[test]
fn apply_pass_parameters_0x004f3340_the_instance_value_wins_over_the_objects() {
    let requests = ["tint", "gloss", "glow"];
    let instance = |r: &&str| (*r == "tint").then_some("1 0 0 1");
    let object = |r: &&str| match *r {
        "tint" => Some("0 0 1 1"),
        "gloss" => Some("0.5"),
        _ => None,
    };
    assert!(apply_pass_parameters(false, &requests, instance, object).is_empty());
    let given = apply_pass_parameters(true, &requests, instance, object);
    assert_eq!(given, [(&"tint", "1 0 0 1"), (&"gloss", "0.5")]);
    let none: [&str; 0] = [];
    assert!(apply_pass_parameters(true, &none, instance, object).is_empty());
}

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

/// A material object's Vector4 array table (+0x90) as `Map<unsigned_int, ECDynArray<VectorUA4f>>::insert(hint, value)`
/// (0x00502060) keeps it: one entry per parameter, in ascending key order, the hint only sparing the search.
#[cfg(test)]
mod vector4_array_insert_tests {
    use super::{ParameterKind, Parameters};

    fn key(name: &str) -> (ParameterKind, String) {
        (ParameterKind::Vector4Array, name.to_owned())
    }

    fn array(x: f32) -> Vec<[f32; 4]> {
        vec![[x, x, x, x]]
    }

    /// 0x0050207F (empty map), 0x005020C8 (before the first), 0x0050210D (after the last), 0x00502155 to 0x005021E4
    /// (beside the hint), 0x005021FD (anywhere else): a key the map lacks is added with its value, and the entry
    /// answered is that key's.
    #[test]
    fn a_missing_key_is_added_with_its_value_wherever_it_falls() {
        let mut table: Parameters<Vec<[f32; 4]>> = Parameters::new();
        for (name, x) in [("m", 1.0), ("c", 2.0), ("x", 3.0), ("f", 4.0), ("p", 5.0)] {
            let entry = table.entry(key(name)).or_insert_with(|| array(x));
            assert_eq!(*entry, array(x));
        }
        assert_eq!(table.len(), 5);
        for (name, x) in [("m", 1.0), ("c", 2.0), ("x", 3.0), ("f", 4.0), ("p", 5.0)] {
            assert_eq!(table[&key(name)], array(x));
        }
    }

    /// 0x00502120, 0x0050213C, 0x0050217D, 0x005021B6: the key is linked beside the hint only where that keeps the
    /// order, so the table is in ascending key order whatever order its keys came in.
    #[test]
    fn the_table_stays_in_ascending_key_order() {
        let mut table: Parameters<Vec<[f32; 4]>> = Parameters::new();
        for (x, name) in ["d", "a", "e", "b", "c"].into_iter().enumerate() {
            table.entry(key(name)).or_insert_with(|| array(x as f32));
        }
        let names: Vec<&str> = table.keys().map(|(_, name)| name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c", "d", "e"]);
    }

    /// The JNCs at 0x005020B7, 0x005020FC, 0x0050213F, 0x00502180 and 0x005021B9 let an equal key reach the plain
    /// insert (0x00501E40), which answers the entry already there: no second entry, its value untouched.
    #[test]
    fn a_held_key_keeps_its_entry_and_value() {
        let mut table = Parameters::from([(key("a"), array(1.0)), (key("b"), array(2.0))]);
        let entry = table.entry(key("b")).or_insert_with(|| array(9.0));
        assert_eq!(*entry, array(2.0));
        assert_eq!(table.len(), 2);
        assert_eq!(table[&key("b")], array(2.0));
    }

    /// `operator[]` (0x00502610) inserts an empty array only for a key it did not find, and `SetVector4ArrayParameter`
    /// (0x00502770) then assigns the given array to the entry answered: a set name's array is replaced, a new name's
    /// added, the others left.
    #[test]
    fn set_vector4_array_parameter_replaces_a_held_array_through_the_entry() {
        let mut table = Parameters::from([(key("a"), array(1.0)), (key("b"), array(2.0))]);
        *table.entry(key("b")).or_default() = array(7.0);
        *table.entry(key("c")).or_default() = array(8.0);
        assert_eq!(table.len(), 3);
        assert_eq!(table[&key("a")], array(1.0));
        assert_eq!(table[&key("b")], array(7.0));
        assert_eq!(table[&key("c")], array(8.0));
    }
}
