//! What an item's stat is as a script and a movie read it (`ForScript_GetItemStat` 0x00753CE0, `GuiFSCommand::GetItemStat` 0x007152F0),
//! and the inventory size a base item gives (`CItem::GetInventorySize` 0x00A66570).

use super::*;
use crate::game::items::get_inventory_size;
use crate::scripting::commands::names::GET_ITEM_STAT;
use crate::tables::{itemstatdefines, itemstats, materialrules};

/// The base item row the stat cases give their item, the stat row they define, and the column it names.
const STAT_BASE: i32 = 400;
const STAT: i32 = 7;
/// The itemstats cell of the stat's column and the materialrules row a material type names (materialtypes' Material 4).
const CELL: f32 = 12.0;
const RULE: i32 = 4;
/// The material type that names materialrules row 4, one that names row 0 (the tables' 82), and one with no materialtypes row.
const RULED: i32 = 91;
const RULE_ZERO: i32 = 82;
const NO_MATERIAL_ROW: i32 = 99;

/// How the tables of a case of [`an_items_stat_is_its_base_items_cell_times_its_materials_factor`] are given.
enum Tweak {
    /// The stat is labelled "attack", the base item has 12 in that column and 99 in another.
    Plain,
    /// The stat is labelled "AttackBonus" and the base item's cell is in the column "attackbonus", 7.
    MixedCase,
    /// The tables define no label for the stat.
    NoLabel,
    /// The base item has no cell for the stat's column, whatever its material.
    NoCell,
    /// materialrules' row gives the stat's column the factor, and another column 3.
    Rule(i32, f32),
}

impl Tweak {
    fn apply(&self, d: &mut Tables) {
        let label = match self {
            Tweak::MixedCase => "AttackBonus",
            _ => "attack",
        };
        if !matches!(self, Tweak::NoLabel) {
            d.strings
                .insert((itemstatdefines::ID, "label".into(), STAT), label.into());
        }
        d.ints.insert((MATERIAL_TYPES, "material".into(), RULED), RULE);
        d.ints.insert((MATERIAL_TYPES, "material".into(), RULE_ZERO), 0);
        match *self {
            Tweak::MixedCase => _ = d.floats.insert((itemstats::ID, "attackbonus".into(), STAT_BASE), 7.0),
            Tweak::NoCell => _ = d.floats.insert((itemstats::ID, "attack".into(), STAT_BASE + 1), CELL),
            _ => {
                d.floats.insert((itemstats::ID, "attack".into(), STAT_BASE), CELL);
                d.floats.insert((itemstats::ID, "defense".into(), STAT_BASE), 99.0);
            }
        }
        if let Tweak::Rule(row, factor) = *self {
            d.floats.insert((materialrules::ID, "attack".into(), row), factor);
            d.floats.insert((materialrules::ID, "defense".into(), row), 3.0);
        }
    }
}

/// A case of the stat a script reads: how the tables are given, the item's material type and the stat answered.
struct Stat {
    case: &'static str,
    tweak: Tweak,
    material: i32,
    want: f32,
}

impl Stat {
    const fn new(case: &'static str, tweak: Tweak, material: i32, want: f32) -> Self {
        Self {
            case,
            tweak,
            material,
            want,
        }
    }
}

/// When a script reads an item's stat, the item script commands shall immediately answer its base item's itemstats cell in the
/// column the stat's label names times its material's factor. [`ForScript_GetItemStat` 0x00753CE0 at 0x00753CEF, 0x00753D22,
/// 0x00753D33, 0x00753D59, 0x00753D5E to 0x00753D6C; `GetStatColumnHash` 0x007530A0 at 0x0075310D, 0x00753118, 0x007530E0]
#[test]
fn an_items_stat_is_its_base_items_cell_times_its_materials_factor() {
    use Tweak::{MixedCase, NoCell, NoLabel, Plain, Rule};
    let cases = [
        Stat::new("the column is the label's", Plain, RULE_ZERO, CELL),
        Stat::new("a label in mixed case", MixedCase, RULE_ZERO, 7.0),
        Stat::new("the material's factor of the same column", Rule(RULE, 1.5), RULED, 18.0),
        Stat::new("no label reads nothing", NoLabel, RULE_ZERO, 0.0),
        Stat::new("no cell, whatever the factor", NoCell, RULED, 0.0),
        Stat::new("material 0 skips rules row 0", Rule(0, 3.0), RULE_ZERO, CELL),
        Stat::new("no row for the material", Rule(0, 3.0), NO_MATERIAL_ROW, CELL),
        Stat::new("a factor of 0 counts as 1", Rule(RULE, 0.0), RULED, CELL),
        Stat::new("a negative factor counts as 1", Rule(RULE, -2.0), RULED, CELL),
        Stat::new("a factor below 1 multiplies", Rule(RULE, 0.5), RULED, 6.0),
        Stat::new("a factor above 1 multiplies", Rule(RULE, 2.0), RULED, 24.0),
        Stat::new("no factor in the material's row", Rule(RULE + 1, 3.0), RULED, CELL),
    ];
    for Stat {
        case,
        tweak,
        material,
        want,
    } in cases
    {
        let mut b = bench();
        tweak.apply(&mut b.data);
        let c = b.stranger();
        let item = b.item_of(STAT_BASE);
        b.data(item).material = material;
        assert_eq!(b.call(c, GET_ITEM_STAT, &[O(item), I(STAT)]), [F(want)], "{case}");
    }
}

/// A case of GetItemStat over the tables' own items: the template, the stat and the answer.
struct Read {
    case: &'static str,
    resref: &'static str,
    stat: i32,
    want: f32,
}

impl Read {
    const fn new(case: &'static str, resref: &'static str, stat: i32, want: f32) -> Self {
        Self {
            case,
            resref,
            stat,
            want,
        }
    }
}

/// When a script reads a stat of an item made of leather, the item script commands shall immediately answer its base item's cell
/// times leather's factor. [`ForScript_GetItemStat` 0x00753CE0 called at 0x006656D5]
#[test]
fn get_item_stat_answers_the_cell_times_leathers_factor() {
    let cases = [
        Read::new("boots' armour", "boots", 1, 0.75 * 1.2),
        Read::new("a sword's damage", "sword", 2, 7.0 * 1.1),
        Read::new("a shield's defence, leather's factor 0", "shield", 3, 5.0),
        Read::new("boots' defence, no cell", "boots", 3, 0.0),
    ];
    for Read {
        case,
        resref,
        stat,
        want,
    } in cases
    {
        let mut b = bench();
        let c = b.stranger();
        let item = b.create(resref, c, 1);
        assert_eq!(b.call(c, GET_ITEM_STAT, &[O(item), I(stat)]), [F(want)], "{case}");
    }
}

/// When GetItemStat is run over a value on the stack, the item script commands shall immediately pop the object and then the stat and push
/// one float, the value under them left. [`GetItemStat` 0x00665670 at 0x00665685, 0x006656AC, 0x006656EC]
#[test]
fn get_item_stat_pops_the_object_then_the_stat_and_pushes_one_float() {
    let mut b = bench();
    let c = b.stranger();
    let boots = b.create("boots", c, 1);
    assert_eq!(
        b.call_over(Some(I(42)), c, GET_ITEM_STAT, &[O(boots), I(1)]),
        [I(42), F(0.75 * 1.2)]
    );
}

/// What a movie's "<item> <stat>" text names.
#[derive(Clone, Copy)]
enum Asked {
    /// The boots, stat 1.
    Item,
    /// The creature, stat 1.
    Creature,
    /// Text that names no object.
    Garbage,
}

/// A case of a movie's "<item> <stat>" text: what it names and the stat answered, none for no item.
struct Movie {
    case: &'static str,
    asked: Asked,
    want: Option<f32>,
}

impl Movie {
    const fn new(case: &'static str, asked: Asked, want: Option<f32>) -> Self {
        Self { case, asked, want }
    }
}

/// When a movie asks for "<item> <stat>", the item shall immediately answer its stat as GetItemStat does, and no value for an id no item has.
/// Lodged here, the interface's at its rollout. [`GuiFSCommand::GetItemStat` 0x007152F0 at 0x007153D5, 0x007153E5, 0x007153CC]
#[test]
fn a_movie_asking_an_items_stat_is_answered_as_the_script_command_answers() {
    let cases = [
        Movie::new("an item", Asked::Item, Some(0.75 * 1.2)),
        Movie::new("a creature's id", Asked::Creature, None),
        Movie::new("text that names no object", Asked::Garbage, None),
    ];
    let mut b = bench();
    let c = b.stranger();
    let boots = b.create("boots", c, 1);
    for Movie { case, asked, want } in cases {
        let text = match asked {
            Asked::Item => format!("{boots} 1"),
            Asked::Creature => format!("{c} 1"),
            Asked::Garbage => "x 1".to_string(),
        };
        assert_eq!(
            crate::gui::system::gui_fs_command_get_item_stat(&b.w, &b.data, &text),
            want,
            "{case}"
        );
    }
}

/// A case of a base item's inventory size: the cells the table has, the base item asked and its width and height.
struct Size {
    case: &'static str,
    cells: &'static [(i32, &'static str, i32)],
    base: i32,
    want: [i32; 2],
}

impl Size {
    const fn new(case: &'static str, cells: &'static [(i32, &'static str, i32)], base: i32, want: [i32; 2]) -> Self {
        Self {
            case,
            cells,
            base,
            want,
        }
    }
}

/// When the inventory size of a base item is asked, the item shall immediately give bitm_base's InvSlotWidth and InvSlotHeight at its row,
/// each -1 where its cell is missing. [`CItem::GetInventorySize` 0x00A66570 at 0x00A66579, 0x00A66582, 0x00A66593, 0x00A665A5;
/// `CRules::GetInt` 0x00A2CCC0]
#[test]
fn a_base_items_inventory_size_is_its_rows_width_and_height() {
    const BASE: i32 = 301;
    const CELLS: &[(i32, &str, i32)] = &[
        (BASE, "invslotwidth", 2),
        (BASE, "invslotheight", 3),
        (BASE + 1, "invslotwidth", 1),
        (BASE + 3, "invslotheight", 5),
    ];
    let cases = [
        Size::new("both cells", CELLS, BASE, [2, 3]),
        Size::new("the width alone", CELLS, BASE + 1, [1, -1]),
        Size::new("the height alone", CELLS, BASE + 3, [-1, 5]),
        Size::new("a row the table lacks", CELLS, BASE + 2, [-1, -1]),
    ];
    for Size {
        case,
        cells,
        base,
        want,
    } in cases
    {
        let mut b = bench();
        for &(row, column, v) in cells {
            b.data.ints.insert((BITM_BASE, column.into(), row), v);
        }
        assert_eq!(get_inventory_size(&b.data, base), want, "{case}");
    }
}
