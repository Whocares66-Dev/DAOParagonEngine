//! The machine's requirements of a script's arrays: one array however many cells hold it, an element stored and read by
//! its index, the element type an array takes (`ScriptArray` 0x00A2D260, `ScriptArray::ElementType` 0x00A2D010,
//! `WriteArrayElement` 0x00A2EC20, `ReadArrayElement` 0x00A2F840).

use super::*;
use crate::scripting::value::{FLOATS, INTS, Kind, OBJECTS, RESOURCES, STRINGS};
use crate::test_support::structure;

/// The tag of an array of effects, a structure's: the structure type 0x13 plus 0x40 (`ScriptArray::ElementType`
/// 0x00A2D010).
const EFFECTS: u8 = 0x53;
/// A tag with no case in the element types' jump table (0x00A2ECB5).
const NO_CASE: u8 = 0x45;
/// An effect's structure type, and an event's.
const EFFECT: u8 = 0x13;
const EVENT: u8 = 0x10;
/// The highest index a script may store or read (`JA` at 0x00A2EC80 and 0x00A2F8D5).
const INDEX_MAX: i32 = 0x400;

/// The instructions of `a[index] = value` on the array at the stack's top.
fn store(value: Value, index: i32) -> Vec<Op> {
    vec![
        Op::Const(value),
        i(index),
        Op::CpSpToAl { offset: -12, size: 4 },
        Op::MovSp(-4),
    ]
}

/// An array of `tag` declared and given `writes` in turn, then `reads` read from it: how the run ended, the array as it
/// was left and the cells the reads pushed.
fn array_run(tag: u8, writes: &[(Value, i32)], reads: &[i32]) -> (Ran, Vec<Value>, Vec<Value>) {
    let mut ops = vec![Op::RsAdd(Kind::Array(tag))];
    for (value, index) in writes {
        ops.extend(store(value.clone(), *index));
    }
    for (n, index) in reads.iter().enumerate() {
        ops.extend([
            i(*index),
            Op::CpAlToPSp {
                offset: -8 - 4 * n as i32,
                size: 4,
            },
        ]);
    }
    ops.push(Op::Retn);
    let ran = run(&mut world(), OBJECT_INVALID, ops);
    let (elements, read) = match ran.stack.split_first() {
        Some((Value::Array(t, elements), read)) if *t == tag => (elements.to_vec(), read.to_vec()),
        _ => (Vec::new(), Vec::new()),
    };
    (ran, elements, read)
}

/// When a script copies an array's cell, the machine shall immediately make the copy the same array, a store through
/// one read through the other; two arrays declared share nothing. [`ScriptArray_copy` 0x00A2D260 from `CopyValue`
/// 0x00A2D4E0; `StackPushNewArray` 0x00A2F140]
#[test]
fn an_array_copied_is_the_same_array() {
    #[rustfmt::skip]
    let cases = [
        ("b = a, then b[0] = 7: a[0]", vec![Op::RsAdd(Kind::Array(INTS)), Op::CpTopSp { offset: -4, size: 4 }], I(7)),
        ("a and b declared, b[0] = 7: a[0]", vec![Op::RsAdd(Kind::Array(INTS)), Op::RsAdd(Kind::Array(INTS))], I(0)),
    ];
    for (case, declared, a0) in cases {
        let ops = [
            declared,
            store(I(7), 0),
            vec![Op::MovSp(-4), i(0), Op::CpAlToPSp { offset: -8, size: 4 }, Op::Retn],
        ]
        .concat();
        let ran = run(&mut world(), OBJECT_INVALID, ops);
        assert_eq!(ran.stack.last(), Some(&a0), "{case}: {ran:?}");
    }
}

/// A store's case: the array's tag, its writes, the elements after.
struct Stored {
    case: &'static str,
    tag: u8,
    writes: Vec<(Value, i32)>,
    elements: Vec<Value>,
}

/// When a script stores a value of an array's element type at an index up to 0x400, the machine shall immediately put
/// it there, a gap before it filled with the type's zero; a value of another type is not stored. [WriteArrayElement
/// 0x00A2EC20: the type compared at 0x00A2ECA8, the stores 0x00A2ED07..0x00A2EF40, the resize with 0 0x005AE960]
#[test]
fn an_element_of_the_arrays_type_is_stored_at_its_index() {
    let mut at_max = vec![I(0); INDEX_MAX as usize];
    at_max.push(I(7));
    let cases = vec![
        Stored {
            case: "an int replaced",
            tag: INTS,
            writes: vec![(I(1), 0), (I(2), 0)],
            elements: vec![I(2)],
        },
        Stored {
            case: "a float replaced",
            tag: FLOATS,
            writes: vec![(F(1.5), 0), (F(2.5), 0)],
            elements: vec![F(2.5)],
        },
        Stored {
            case: "a string replaced",
            tag: STRINGS,
            writes: vec![(st("a"), 0), (st("b"), 0)],
            elements: vec![st("b")],
        },
        Stored {
            case: "an object replaced",
            tag: OBJECTS,
            writes: vec![(O(1), 0), (O(2), 0)],
            elements: vec![O(2)],
        },
        Stored {
            case: "a resource replaced",
            tag: RESOURCES,
            writes: vec![(res("a.dlg"), 0), (res("b.dlg"), 0)],
            elements: vec![res("b.dlg")],
        },
        Stored {
            case: "ints past the end",
            tag: INTS,
            writes: vec![(I(7), 2)],
            elements: vec![I(0), I(0), I(7)],
        },
        Stored {
            case: "floats past the end",
            tag: FLOATS,
            writes: vec![(F(7.0), 2)],
            elements: vec![F(0.0), F(0.0), F(7.0)],
        },
        Stored {
            case: "strings past the end",
            tag: STRINGS,
            writes: vec![(st("s"), 2)],
            elements: vec![st(""), st(""), st("s")],
        },
        Stored {
            case: "objects past the end, id 0",
            tag: OBJECTS,
            writes: vec![(O(7), 2)],
            elements: vec![O(0), O(0), O(7)],
        },
        Stored {
            case: "resources past the end",
            tag: RESOURCES,
            writes: vec![(res("r"), 2)],
            elements: vec![res(""), res(""), res("r")],
        },
        Stored {
            case: "index 0x400",
            tag: INTS,
            writes: vec![(I(7), INDEX_MAX)],
            elements: at_max,
        },
        Stored {
            case: "an effect array's own structure",
            tag: EFFECTS,
            writes: vec![(structure(EFFECT, 5), 1)],
            elements: vec![structure(EFFECT, 0), structure(EFFECT, 5)],
        },
        Stored {
            case: "an event in an effect array",
            tag: EFFECTS,
            writes: vec![(structure(EVENT, 5), 0)],
            elements: vec![],
        },
        Stored {
            case: "a float and an object in an int array",
            tag: INTS,
            writes: vec![(I(7), 0), (F(1.5), 0), (O(3), 4)],
            elements: vec![I(7)],
        },
        Stored {
            case: "an int in an object array",
            tag: OBJECTS,
            writes: vec![(I(3), 1)],
            elements: vec![],
        },
        Stored {
            case: "a tag of no case",
            tag: NO_CASE,
            writes: vec![(I(7), 0)],
            elements: vec![],
        },
    ];
    for Stored {
        case,
        tag,
        writes,
        elements,
    } in cases
    {
        let (ran, stored, _) = array_run(tag, &writes, &[]);
        assert!(ran.ok(), "{case}: {ran:?}");
        assert_eq!(stored, elements, "{case}");
    }
}

/// A read's case: the array's tag, its writes, the index read and the cell pushed.
struct Read {
    case: &'static str,
    tag: u8,
    writes: Vec<(Value, i32)>,
    index: i32,
    cell: Value,
}

/// When a script reads an element at an index up to 0x400, the machine shall immediately push a copy of it, past the
/// end the type's zero, the array unchanged. [ReadArrayElement 0x00A2F840: 0x00A2F924..0x00A2FAF1; past the end
/// SetCellType's zero 0x00A2D090, OBJECT_INVALID 0x00A2D0EC]
#[test]
fn an_element_read_is_a_copy_or_the_types_zero() {
    let cases = vec![
        Read {
            case: "an int",
            tag: INTS,
            writes: vec![(I(7), 0)],
            index: 0,
            cell: I(7),
        },
        Read {
            case: "a float",
            tag: FLOATS,
            writes: vec![(F(1.5), 0)],
            index: 0,
            cell: F(1.5),
        },
        Read {
            case: "a string",
            tag: STRINGS,
            writes: vec![(st("s"), 0)],
            index: 0,
            cell: st("s"),
        },
        Read {
            case: "an object",
            tag: OBJECTS,
            writes: vec![(O(9), 0)],
            index: 0,
            cell: O(9),
        },
        Read {
            case: "a resource",
            tag: RESOURCES,
            writes: vec![(res("r.dlg"), 0)],
            index: 0,
            cell: res("r.dlg"),
        },
        Read {
            case: "an effect",
            tag: EFFECTS,
            writes: vec![(structure(EFFECT, 5), 0)],
            index: 0,
            cell: structure(EFFECT, 5),
        },
        Read {
            case: "index 0x400",
            tag: INTS,
            writes: vec![(I(7), INDEX_MAX)],
            index: INDEX_MAX,
            cell: I(7),
        },
        Read {
            case: "index 0x400 of an empty array",
            tag: INTS,
            writes: vec![],
            index: INDEX_MAX,
            cell: I(0),
        },
        Read {
            case: "an int past the end",
            tag: INTS,
            writes: vec![],
            index: 3,
            cell: I(0),
        },
        Read {
            case: "a float past the end",
            tag: FLOATS,
            writes: vec![],
            index: 3,
            cell: F(0.0),
        },
        Read {
            case: "a string past the end",
            tag: STRINGS,
            writes: vec![],
            index: 3,
            cell: st(""),
        },
        Read {
            case: "an object past the end",
            tag: OBJECTS,
            writes: vec![],
            index: 3,
            cell: O(OBJECT_INVALID),
        },
        Read {
            case: "a resource past the end",
            tag: RESOURCES,
            writes: vec![],
            index: 3,
            cell: res(""),
        },
        Read {
            case: "an effect past the end",
            tag: EFFECTS,
            writes: vec![],
            index: 3,
            cell: structure(EFFECT, 0),
        },
        Read {
            case: "an object in a gap, the write's 0",
            tag: OBJECTS,
            writes: vec![(O(9), 2)],
            index: 1,
            cell: O(0),
        },
        Read {
            case: "an object past that gap",
            tag: OBJECTS,
            writes: vec![(O(9), 2)],
            index: 3,
            cell: O(OBJECT_INVALID),
        },
    ];
    for Read {
        case,
        tag,
        writes,
        index,
        cell,
    } in cases
    {
        let (ran, after, read) = array_run(tag, &writes, &[index]);
        assert!(ran.ok(), "{case}: {ran:?}");
        assert_eq!(read, [cell], "{case}");
        let (_, before, _) = array_run(tag, &writes, &[]);
        assert_eq!(after, before, "{case}: the array unchanged by the read");
    }
}

/// ElementType (0x00A2D010) returns the input tag in its default arm. ReadArrayElement
/// (0x00A2F840) pushes that tag via SetCellType (0x00A2D090), even with no matching copy case.
#[test]
fn reading_an_unhandled_array_tag_preserves_the_tag() {
    for tag in 0x45..=0x4f {
        let (ran, _, read) = array_run(tag, &[], &[0]);
        assert!(ran.ok(), "tag {tag:#x}: {ran:?}");
        assert_eq!(read.iter().map(Value::type_byte).collect::<Vec<_>>(), [tag]);
    }
}

/// If a script stores or reads an array element at an index above 0x400, or a negative one, then the machine shall
/// immediately end the run with -649. [WriteArrayElement 0x00A2EC20, 0x00A2EC80; ReadArrayElement 0x00A2F840,
/// 0x00A2F8D5]
#[test]
fn an_index_past_0x400_ends_the_run() {
    #[rustfmt::skip]
    let cases: [(&str, &[(Value, i32)], &[i32]); 4] = [
        ("a store at 0x401", &[(I(7), INDEX_MAX + 1)], &[]),
        ("a store at -1", &[(I(7), -1)], &[]),
        ("a read at 0x401", &[], &[INDEX_MAX + 1]),
        ("a read at -1", &[(I(7), 0)], &[-1]),
    ];
    for (case, writes, reads) in cases {
        let (ran, _, _) = array_run(INTS, writes, reads);
        assert!(
            ran.result.as_ref().is_err_and(|e| e.what.contains("-649")),
            "{case}: {ran:?}"
        );
    }
}

/// If EQUAL reaches an array's cell, then the machine shall immediately end the run with -648; cells above that differ
/// answer 0 before it. [RunScriptChunk 0x00A301B0: `JA 0x00A31BCF` at 0x00A30BAA; 0x00A30B18]
#[test]
fn equal_on_an_array_cell_ends_the_run() {
    let reached = run(
        &mut world(),
        OBJECT_INVALID,
        vec![
            Op::RsAdd(Kind::Array(INTS)),
            Op::CpTopSp { offset: -4, size: 4 },
            Op::Equal(Pair::Structs(4)),
            Op::Retn,
        ],
    );
    assert!(
        reached.result.as_ref().is_err_and(|e| e.what.contains("-648")),
        "{reached:?}"
    );
    let not_reached = run(
        &mut world(),
        OBJECT_INVALID,
        vec![
            Op::RsAdd(Kind::Array(INTS)),
            i(1),
            Op::CpTopSp { offset: -8, size: 4 },
            i(2),
            Op::Equal(Pair::Structs(8)),
            Op::Retn,
        ],
    );
    assert_eq!(not_reached.stack.last(), Some(&I(0)), "{not_reached:?}");
}

/// When a script stores an array into itself, the machine shall immediately store nothing and go on, an array being no
/// element type. [WriteArrayElement 0x00A2EC20: the type compared at 0x00A2ECA8]
#[test]
fn an_array_stored_into_itself_stores_nothing() {
    let ran = run(
        &mut world(),
        OBJECT_INVALID,
        vec![
            Op::RsAdd(Kind::Array(INTS)),
            Op::CpTopSp { offset: -4, size: 4 },
            i(0),
            Op::CpSpToAl { offset: -12, size: 4 },
            Op::MovSp(-4),
            Op::Retn,
        ],
    );
    assert!(ran.ok(), "{ran:?}");
    assert_eq!(ran.stack, [Value::array(INTS, vec![])]);
}
