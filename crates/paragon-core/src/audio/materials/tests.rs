use super::appearance::{CHEST_APPEARANCE_SLOT, DEFAULT_VARIATION_SHEET};
use super::clip_sounds::SPIDER_FOOTSTEP_TYPE;
use super::impacts::{INVALID_LABEL, NO_ATTACK};
use super::*;
use crate::animation::character::{NO_BASE_ITEM, slot_of_inventory_slot};
use crate::game::combat::CreatureData;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::projectile::RESULT_BLOCKED;
use crate::game::combat::projectile::RESULT_NO_TARGET;
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND};
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::{Object, ObjectType};
use std::collections::HashMap;

/// Cells by (table file or worksheet number, row, column in lower case).
#[derive(Default)]
struct Cells {
    ints: HashMap<(String, i32, String), i32>,
    texts: HashMap<(String, i32, String), String>,
}

impl Cells {
    fn key(table: i32, file: &str, row: i32, column: &str) -> (String, i32, String) {
        let table = if table == -1 {
            file.to_owned()
        } else {
            table.to_string()
        };
        (table, row, column.to_ascii_lowercase())
    }

    fn int(mut self, table: &str, row: i32, column: &str, v: i32) -> Self {
        self.ints.insert((table.into(), row, column.to_ascii_lowercase()), v);
        self
    }

    fn text(mut self, table: &str, row: i32, column: &str, v: &str) -> Self {
        self.texts
            .insert((table.into(), row, column.to_ascii_lowercase()), v.into());
        self
    }
}

impl Data for Cells {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.ints.get(&Self::key(table, file, row, column)).copied()
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.texts.get(&Self::key(table, file, row, column)).cloned()
    }
}

/// Fixture: an appearance row, a base item for the main hand and one for the chest, a chest material type.
const APPEARANCE: i32 = 14;
const SWORD: u16 = 7;
const CHEST: u16 = 30;
const CHAIN_MATERIAL: i32 = 5;

/// A creature of the fixture's appearance in a world of its own: its main hand's base item, its chest's material
/// and variation.
fn creature_in(world: &mut World, main: Option<u16>, chest_material: i32, chest_variation: u8) -> u32 {
    let id = world.add(ObjectType::Creature, "creature", "", 0, Vec3::ZERO);
    world.model_state_mut(id).expect("the creature").appearance = APPEARANCE;
    let looks = &mut world.creature_data_mut(id).slot_looks;
    if let Some(item) = main {
        looks.base_item[usize::from(slot_of_inventory_slot(SLOT_MAIN))] = item;
    }
    looks.base_item[usize::from(CHEST_APPEARANCE_SLOT)] = CHEST;
    looks.material[usize::from(CHEST_APPEARANCE_SLOT)] = chest_material;
    looks.variation[usize::from(CHEST_APPEARANCE_SLOT)] = chest_variation;
    id
}

fn creature(main: Option<u16>, chest_material: i32, chest_variation: u8) -> CreatureData {
    let mut world = World::default();
    let id = creature_in(&mut world, main, chest_material, chest_variation);
    world.creature_data(id).clone()
}

/// A creature's materials (`CCCreature::SetSoundMaterials` 0x006A0910 makes them for a creature alone).
#[track_caller]
fn materials(data: &dyn Data, o: &CreatureData) -> Materials {
    set_sound_materials(data, o, &fixture_model()).expect("a creature's materials")
}

/// The model state [`creature_in`] gives its creature: the fixture's appearance.
fn fixture_model() -> ModelState {
    ModelState {
        appearance: APPEARANCE,
        ..ModelState::default()
    }
}

fn tables() -> Cells {
    Cells::default()
        .text("2", APPEARANCE, "Sound_Footstep_Type", " Humanoid_Large ")
        .int("2", APPEARANCE, "Sound_Unarmed", 9)
        .int("2", APPEARANCE, "Sound_Default_Armor", 17)
        .int("6", i32::from(SWORD), "InvSoundType", 1)
        .int("89", CHAIN_MATERIAL, "Sound_MatType", 12)
        .text("153", 12, "Label", "Armor-Chain")
        .text("153", 0, "Label", "INVALID")
        .text("sound_weapon_hits", 1, "Armor-Chain", "hits/sword/chain")
        .text("sound_weapon_hits", 1, "Unknown", "hits/sword/unknown")
}

/// 0x006A0910: the labels with their "Unknown" default, a held item's InvSoundType, an empty hand's Sound_Unarmed,
/// the chest's material over the default armour.
#[test]
fn set_sound_materials_reads_the_appearance_the_hands_and_the_chest() {
    let m = materials(&tables(), &creature(Some(SWORD), CHAIN_MATERIAL, 0xFF));
    assert_eq!(m.footstep, "Humanoid_Large", "trimmed");
    assert_eq!(m.size, "Unknown", "the default where the row lacks the cell");
    assert_eq!(
        (m.right, m.left),
        (1, 9),
        "the sword's material, the empty hand's unarmed"
    );
    assert_eq!(m.armour, 12);
    // No material on the chest: the appearance's default armour.
    assert_eq!(materials(&tables(), &creature(None, 0, 0xFF)).armour, 17);
}

/// 0x006A0ABE and 0x006A0BF3: a hand whose cell cannot be read stays at -1.
#[test]
fn set_sound_materials_leaves_a_hand_at_minus_one_where_its_cell_is_missing() {
    let bare = Cells::default();
    let m = materials(&bare, &creature(Some(SWORD), 0, 0xFF));
    assert_eq!((m.right, m.left), (-1, -1));
    assert_eq!(
        m.armour, 16,
        "no default armour is 0, which the tables have no row for: Flesh"
    );
}

/// 0x006A0C5C: the material's Sound_MatType is written over the armour as it is read, so one of 0 leaves the tables
/// no row and the armour is Flesh, not the appearance's default; and Disabled_Armor_Sounds keeps the default.
#[test]
fn set_sound_materials_takes_the_materials_sound_type_whatever_its_value() {
    let zero = tables().int("89", CHAIN_MATERIAL, "Sound_MatType", 0);
    let m = materials(&zero, &creature(None, CHAIN_MATERIAL, 0xFF));
    assert_eq!(m.armour, 16, "not the default armour's 17");
    let silent = tables().int("2", APPEARANCE, "Disabled_Armor_Sounds", 1);
    assert_eq!(materials(&silent, &creature(None, CHAIN_MATERIAL, 0xFF)).armour, 17);
}

/// 0x006A096E and 0x006A0A00: a label the row lacks is "Unknown"; one it holds is read as it is.
#[test]
fn set_sound_materials_reads_the_footstep_type_and_size_or_unknown() {
    let t = tables().text("2", APPEARANCE, "Sound_Monster_Size", "Large");
    let m = materials(&t, &creature(None, 0, 0xFF));
    assert_eq!((m.footstep.as_str(), m.size.as_str()), ("Humanoid_Large", "Large"));
    let bare = materials(&Cells::default(), &creature(None, 0, 0xFF));
    assert_eq!((bare.footstep.as_str(), bare.size.as_str()), ("Unknown", "Unknown"));
}

/// 0x006A09B0 and 0x006A0A44: the labels are cut of spaces and tabs at their ends only; a newline and what lies
/// between are kept, and a label of only spaces and tabs is the empty one (`ECString::Trim` 0x004C3310, whose
/// `CheckedSubstring` 0x004C3250 gives it for an offset past the end), not the "Unknown" of a missing cell.
#[test]
fn set_sound_materials_trims_only_spaces_and_tabs_from_the_labels() {
    let t = tables()
        .text("2", APPEARANCE, "Sound_Footstep_Type", "\t Humanoid Large \t")
        .text("2", APPEARANCE, "Sound_Monster_Size", " Large\n");
    let m = materials(&t, &creature(None, 0, 0xFF));
    assert_eq!(m.footstep, "Humanoid Large");
    assert_eq!(m.size, "Large\n");
    let blank =
        tables()
            .text("2", APPEARANCE, "Sound_Footstep_Type", " \t ")
            .text("2", APPEARANCE, "Sound_Monster_Size", "");
    let m = materials(&blank, &creature(None, 0, 0xFF));
    assert_eq!((m.footstep.as_str(), m.size.as_str()), ("", ""));
}

/// 0x006A0B63 to 0x006A0BF9: a held item's InvSoundType, each hand from its own slot (3 the right, 4 the left), -1
/// where the cell is missing.
#[test]
fn a_held_items_hand_takes_its_inventory_sound_type_or_minus_one() {
    const SHIELD: u16 = 8;
    let t = tables().int("6", i32::from(SHIELD), "InvSoundType", 4);
    let mut o = creature(Some(SWORD), 0, 0xFF);
    o.slot_looks.base_item[usize::from(slot_of_inventory_slot(SLOT_OFFHAND))] = SHIELD;
    let m = materials(&t, &o);
    assert_eq!((m.right, m.left), (1, 4));
    assert_eq!((m.hand(false), m.hand(true)), (1, 4));
    let mut unknown = creature(Some(99), 0, 0xFF);
    unknown.slot_looks.base_item[usize::from(slot_of_inventory_slot(SLOT_OFFHAND))] = SHIELD;
    let m = materials(&tables(), &unknown);
    assert_eq!((m.right, m.left), (-1, -1));
}

/// SetSoundMaterials (0x006A0910, 0x006A0AFC..0x006A0B58) reads Sound_Unarmed for
/// empty hands and for both hands when weapon sounds are disabled.
#[test]
fn empty_or_disabled_hands_use_unarmed_or_minus_one() {
    let disabled = |t: Cells| t.int("2", APPEARANCE, "Disabled_Weapon_Sounds", 1);
    for (t, main, expected) in [
        (tables(), None, 9),
        (Cells::default(), None, -1),
        (disabled(tables()), Some(SWORD), 9),
        (
            disabled(Cells::default().int("6", i32::from(SWORD), "InvSoundType", 1)),
            Some(SWORD),
            -1,
        ),
    ] {
        let m = materials(&t, &creature(main, 0, 0xFF));
        assert_eq!((m.right, m.left), (expected, expected), "{main:?}");
    }
}

/// 0x006A0C0D and 0x006A0C29: the armour is Sound_Default_Armor where the row has it, else 0 (which is Flesh).
#[test]
fn the_armour_starts_at_the_default_armour_or_zero() {
    let t = tables().int("2", APPEARANCE, "Sound_Default_Armor", 11);
    assert_eq!(materials(&t, &creature(None, 0, 0xFF)).armour, 11);
    assert_eq!(materials(&Cells::default(), &creature(None, 0, 0xFF)).armour, 16);
}

/// 0x006A0C52: a chest material of 0 or below (a cleared slot's -1) reads neither materialtypes nor the variation.
#[test]
fn a_chest_material_not_above_zero_keeps_the_default_armour() {
    const SHEET: i32 = 400;
    let t = tables()
        .int("89", -1, "Sound_MatType", 12)
        .int("89", 0, "Sound_MatType", 12)
        .int("6", i32::from(CHEST), "Variation_Worksheet", SHEET)
        .int(&SHEET.to_string(), 3, "SoundMatType", 23);
    for material in [0, -1] {
        assert_eq!(materials(&t, &creature(None, material, 3)).armour, 17);
    }
}

/// 0x006A0C89 to 0x006A0CA9: an armour the sound tables have no row for (below 10, 14, 15, 19 to 22, above 25) is
/// Flesh, 16.
#[test]
fn an_armour_outside_the_sound_tables_rows_is_flesh() {
    for (default, armour) in [
        (9, 16),
        (10, 10),
        (13, 13),
        (14, 16),
        (15, 16),
        (18, 18),
        (19, 16),
        (22, 16),
        (23, 23),
        (25, 25),
        (26, 16),
        (-5, 16),
    ] {
        let t = Cells::default().int("2", APPEARANCE, "Sound_Default_Armor", default);
        assert_eq!(materials(&t, &creature(None, 0, 0xFF)).armour, armour, "{default}");
    }
}

/// Fixture for `EquipmentVariationTable` (0x00748550): the chest's own worksheet, and the variation the slot holds.
const SHEET: i32 = 400;
const VARIATION: u8 = 3;

/// The chest's armour where its base item's worksheet's rows answer 23 and the default worksheet's 24, both at the
/// variation and at 0xFF; the materialtypes row alone would give 12.
fn armour_by_sheet(t: Cells, base_item: u16, variation: u8) -> i32 {
    let t = t
        .int(&SHEET.to_string(), i32::from(VARIATION), "SoundMatType", 23)
        .int(&SHEET.to_string(), 0xFF, "SoundMatType", 23)
        .int(
            &DEFAULT_VARIATION_SHEET.to_string(),
            i32::from(VARIATION),
            "SoundMatType",
            24,
        )
        .int(&DEFAULT_VARIATION_SHEET.to_string(), 0xFF, "SoundMatType", 24);
    let mut o = creature(None, CHAIN_MATERIAL, variation);
    o.slot_looks.base_item[usize::from(CHEST_APPEARANCE_SLOT)] = base_item;
    materials(&t, &o).armour
}

fn with_sheet() -> Cells {
    tables().int("6", i32::from(CHEST), "Variation_Worksheet", SHEET)
}

/// `EquipmentVariationTable` (0x00748550) chooses the worksheet the chest's armour is read from, a row each:
/// - 0x00748567 and 0x007485A9: no variation (0xFF) reads the default worksheet 0x50, though the base item names
///   its own;
/// - 0x0074856B and 0x007485A9: no base item (0xFFFF) reads the default worksheet 0x50, whatever the variation;
/// - 0x00748572 to 0x0074859F: a base item and a variation read the worksheet bitm_base's Variation_Worksheet
///   names;
/// - 0x0074858F and 0x007485C1: a base item with no Variation_Worksheet cell has no worksheet, not the default one:
///   the materialtypes' value stands;
/// - 0x0074859F: a worksheet number the store has no table for reads nothing: the materialtypes' value stands.
#[test]
fn equipment_variation_table_0x00748550_chooses_the_chests_worksheet() {
    let no_table = tables().int("6", i32::from(CHEST), "Variation_Worksheet", 999);
    for (t, base_item, variation, armour) in [
        (with_sheet(), CHEST, 0xFF, 24),
        (with_sheet(), NO_BASE_ITEM, VARIATION, 24),
        (with_sheet(), CHEST, VARIATION, 23),
        (tables(), CHEST, VARIATION, 12),
        (no_table, CHEST, VARIATION, 12),
    ] {
        assert_eq!(
            armour_by_sheet(t, base_item, variation),
            armour,
            "{base_item} {variation}"
        );
    }
}

/// The chest's armour with its variation `variation` and the item's worksheet's SoundMatType cells `cells`; the
/// materialtypes row alone gives 12.
fn armour_by_variation(variation: u8, cells: &[(i32, i32)]) -> i32 {
    let t = cells.iter().fold(with_sheet(), |t, (row, v)| {
        t.int(&SHEET.to_string(), *row, "SoundMatType", *v)
    });
    materials(&t, &creature(None, CHAIN_MATERIAL, variation)).armour
}

/// 0x007485D0 over 0x00748550: the variation's row of the base item's worksheet replaces the armour where above 0;
/// a slot with no variation reads the default worksheet 0x50. 0x007485F0 to 0x00748610: the row is the variation
/// byte read unsigned, a byte above 0x7F its own row; 0xFF is row 255 of the default worksheet.
#[test]
fn the_sound_mat_type_row_is_the_variation_read_unsigned() {
    assert_eq!(armour_by_variation(200, &[(200, 25), (-56, 23)]), 25);
    assert_eq!(armour_by_variation(VARIATION, &[(i32::from(VARIATION), 23)]), 23);
    let default = with_sheet().int(&DEFAULT_VARIATION_SHEET.to_string(), 255, "SoundMatType", 24);
    assert_eq!(materials(&default, &creature(None, CHAIN_MATERIAL, 0xFF)).armour, 24);
    // No variation (0xFF) and no worksheet for the chest's base item: the default sheet's row 0xFF all the same.
    let default = tables().int(&DEFAULT_VARIATION_SHEET.to_string(), 0xFF, "SoundMatType", 24);
    assert_eq!(materials(&default, &creature(None, CHAIN_MATERIAL, 0xFF)).armour, 24);
}

/// GetSlotSoundMatType (0x007485D0) replaces the material only on a positive
/// answer from the variation's own row. A missing worksheet is covered above.
#[test]
fn only_a_positive_sound_mat_type_overrides_the_material() {
    for (row, value, expected) in [(3, 0, 12), (3, -1, 12), (3, -5, 12), (4, 23, 12), (3, 1, 16)] {
        assert_eq!(
            armour_by_variation(VARIATION, &[(row, value)]),
            expected,
            "{row} {value}"
        );
    }
}

/// The impact a thing of the sword's material makes on a creature whose chest holds `chest_material`, as the
/// creature's `PlayImpactSound` (0x006A0220) plays it for a projectile that strikes it. (A blow's own impact, clip
/// event 1, is keyed by the struck creature's body material instead: `BuildAttackImpactSoundKey` 0x006A04A0.)
fn impact_on(t: &Cells, chest_material: i32) -> Option<String> {
    /// Fixture: the sword's row of sound_weapon_hits (its bitm_base InvSoundType in `tables`).
    const SWORD_SOUND: i32 = 1;
    let mut world = World::default();
    let c = creature_in(&mut world, None, chest_material, 0xFF);
    play_impact_sound(t, &world, c, SWORD_SOUND)
}

/// The creature's `PlayImpactSound` (0x006A0220) reads its armour's label, a row each:
/// - 0x006A026B: the material is the chest appearance slot's (slot 0), not another slot's;
/// - 0x006A0287 to 0x006A029D: materialtypes' Sound_MatType replaces the material where the row has it; a material
///   with no materialtypes row is looked up as it is;
/// - 0x006A02DF: the label is the row's Label in sound_item_materials; a row the table cannot read leaves it empty,
///   which is "Unknown";
/// - 0x006A02E1 to 0x006A035E: an empty label or one that is exactly "INVALID" is "Unknown";
/// - 0x006A02E1 then 0x006A0382: the INVALID test is on the label as stored; only then are spaces and tabs cut from
///   its ends, so " INVALID" is the column "INVALID", not "Unknown"; what lies between and other blanks are kept;
/// - 0x006A0382: a label of only spaces and tabs trims to the empty column, which the hits table lacks: nothing plays.
#[test]
fn the_impact_label_is_the_chest_materials_label_trimmed_or_unknown() {
    let labels = [
        (13, "Armor-Plate"),
        (30, "Armor-Leather"),
        (31, "\t Armor-Chain "),
        (32, " Armor Chain\n"),
        (33, ""),
        (34, " INVALID"),
        (35, " \t "),
    ];
    let t = labels
        .iter()
        .fold(tables(), |t, &(row, label)| t.text("153", row, "Label", label));
    let mut o = creature(None, CHAIN_MATERIAL, 0xFF);
    o.slot_looks.material[1] = 13;
    assert_eq!(impact_armour_label(&t, &o), "Armor-Chain");
    for (material, label) in [
        (CHAIN_MATERIAL, "Armor-Chain"),
        (12, "Armor-Chain"),
        (30, "Armor-Leather"),
        (77, UNKNOWN_LABEL),
        (33, UNKNOWN_LABEL),
        (0, UNKNOWN_LABEL),
        (34, INVALID_LABEL),
        (31, "Armor-Chain"),
        (32, "Armor Chain\n"),
        (35, ""),
    ] {
        let o = creature(None, material, 0xFF);
        assert_eq!(impact_armour_label(&t, &o), label, "{material}");
    }
    assert_eq!(impact_on(&t, 35), None);
}

/// 0x006A0397 to 0x006A040A: the label is lowercased into sound_weapon_hits' column, the row the weapon's material.
#[test]
fn the_impact_is_the_weapons_row_under_the_label_ignoring_case() {
    let t = tables().text("153", 30, "Label", "ARMOR-chain");
    assert_eq!(impact_on(&t, 30).as_deref(), Some("hits/sword/chain"));
    assert_eq!(impact_on(&t, CHAIN_MATERIAL).as_deref(), Some("hits/sword/chain"));
    assert_eq!(
        impact_on(&t, 0).as_deref(),
        Some("hits/sword/unknown"),
        "INVALID is Unknown"
    );
}

/// 0x006A040C: no cell at the weapon's material and the label plays nothing.
#[test]
fn an_impact_the_hits_table_lacks_plays_nothing() {
    let t = tables().text("153", 30, "Label", "Armor-Leather");
    assert_eq!(impact_on(&t, 30), None);
}

/// `CProjectile::PlaySurfaceHitSound` (0x007E67F0) hands `PlayWeaponHitSound` (0x005BCAB0) the SoundMatType as the
/// row of sound_weapon_hits and the surface, whose sound_geometry_mat_types Label names the column (0x007E682F,
/// 0x007E6830); a row each:
/// - a projectile whose prj_base row has no SoundMatType cell (`CRules::GetInt` false, 0x007E6818) plays nothing,
///   where the same wall sounds for one that has it;
/// - the cell of sound_weapon_hits at the material's row under the surface's Label;
/// - 0x005BCB2A: a surface whose Label cannot be read plays nothing, though the hits table has an Unknown column;
/// - 0x005BCB30: an empty Label is the "Unknown" column;
/// - 0x005BCB5E: a Label equal to "INVALID" is the "Unknown" column; the test is exact and before the trim, so a
///   padded INVALID is trimmed into the column "INVALID" itself;
/// - 0x005BCBCC: any other Label is cut of spaces and tabs at both ends before it names the column; one of only
///   spaces and tabs is the empty column, which the hits table lacks: nothing plays, not even Unknown;
/// - 0x005BCBE1: the column is lowercased into its hash, so the Label's case does not matter;
/// - 0x005B6BBC, 0x005BCC49: a negative row, a row the table lacks or a cell it lacks plays nothing;
/// - 0x005BCC53: the event is played as the table holds it, not trimmed;
/// - 0x005BC7F0 returns at once on an empty path: an empty cell plays nothing.
#[test]
fn play_weapon_hit_sound_plays_the_hits_cell_at_the_material_under_the_surfaces_label() {
    let surfaces = [
        (3, "Stone"),
        (4, "Wood"),
        (5, " \tArmor-Chain\t "),
        (6, ""),
        (7, " INVALID "),
        (8, "Marble"),
        (9, INVALID_LABEL),
        (10, " \t "),
        (11, "Gravel"),
        (12, "ARMOR-chain"),
        (13, "Sand"),
    ];
    let hits = [
        (1, "Stone", "arrow/stone"),
        (1, "Wood", "arrow/wood"),
        (2, "Stone", "bolt/stone"),
        (2, "Wood", "bolt/wood"),
        (1, INVALID_LABEL, "hits/sword/invalid"),
        (1, "Marble", " hits/sword/stone\t"),
        (1, "Sand", ""),
        (-1, "Armor-Chain", "hits/negative"),
    ];
    let t = surfaces
        .iter()
        .fold(tables(), |t, &(row, label)| t.text("156", row, "Label", label));
    let t = hits.iter().fold(t, |t, &(row, column, event)| {
        t.text("sound_weapon_hits", row, column, event)
    });
    for (material, surface, event) in [
        (None, 5, None),
        (Some(1), 5, Some("hits/sword/chain")),
        (Some(1), 3, Some("arrow/stone")),
        (Some(1), 4, Some("arrow/wood")),
        (Some(2), 3, Some("bolt/stone")),
        (Some(2), 4, Some("bolt/wood")),
        (Some(1), 99, None),
        (Some(1), 6, Some("hits/sword/unknown")),
        (Some(1), 9, Some("hits/sword/unknown")),
        (Some(1), 7, Some("hits/sword/invalid")),
        (Some(1), 10, None),
        (Some(1), 12, Some("hits/sword/chain")),
        (Some(-1), 5, None),
        (Some(40), 5, None),
        (Some(1), 11, None),
        (Some(1), 8, Some(" hits/sword/stone\t")),
        (Some(1), 13, None),
    ] {
        assert_eq!(
            wall_impact(&t, material, surface).as_deref(),
            event,
            "{material:?} {surface}"
        );
    }
}

#[test]
fn the_grounds_sound_byte_holds_the_surface_low_and_the_vegetation_high() {
    assert_eq!((surface_of(0x35), vegetation_of(0x35)), (5, 3));
    assert_eq!(vegetation_of(0x05), 0);
}

#[test]
fn a_clips_sound_events_name_their_tables_rows_and_columns() {
    let t = tables()
        .text("sound_movement_footsteps", 5, "Humanoid_Large", "fs/large/stone")
        .text("149", 5, "ScuffingSound", "fs/scuff/stone")
        .text("sound_movement_foley", 12, "Run", "foley/chain/run")
        .text("sound_bodyfall_creat_size", 5, "Unknown", "fall/unknown/stone")
        .text("sound_bodyfall_foley", 5, "Armor-Chain", "fall/chain/stone")
        .text("sound_weapon_actions", 1, "Swish", "sword/swish")
        .text("sound_weapon_actions", 9, "Swish", "fist/swish")
        .text("sound_vegetation_type", 2, "Unknown", "veg/grass")
        .text("placeable_types", 40, "ClosedToOpened", "door/open");
    let m = materials(&t, &creature(Some(SWORD), CHAIN_MATERIAL, 0xFF));
    assert_eq!(footstep(&t, &m, 5, "").as_deref(), Some("fs/large/stone"));
    assert_eq!(footstep(&t, &m, 5, SCUFF_MARK).as_deref(), Some("fs/scuff/stone"));
    assert_eq!(foley(&t, &m, " Run ").as_deref(), Some("foley/chain/run"));
    assert_eq!(foley(&t, &m, "\nRun"), None, "only spaces and tabs are cut");
    assert_eq!(
        bodyfall(&t, &m, 5),
        [Some("fall/unknown/stone".into()), Some("fall/chain/stone".into())]
    );
    assert_eq!(weapon_action(&t, &m, false, "Swish").as_deref(), Some("sword/swish"));
    assert_eq!(weapon_action(&t, &m, true, "Swish").as_deref(), Some("fist/swish"));
    assert_eq!(vegetation(&t, &m.size, 2).as_deref(), Some("veg/grass"));
    assert_eq!(placeable_sound(&t, 40, " ClosedToOpened").as_deref(), Some("door/open"));
    assert_eq!(footstep(&t, &m, 6, ""), None, "a surface the table has no row for");
}

/// A placeable's clip sound (event 27), a row each:
/// - 0x0074C47F..0x0074C48D: the cell of the appearance's row under the column its text names;
/// - 0x0074C43A: `ECString::Trim` with the set at 0x00ADEE0C cuts spaces and tabs at the ends, and nothing else: a
///   newline stays in the column's name, which then names no column; only the ends are cut;
/// - 0x0074C459, 0x0074C47A: the trimmed text is lowercased before it is hashed, so the column matches in any case;
/// - 0x0074C3DD: an empty text returns before the table is read (though a column with an empty name, which only a
///   text not refused could read, is there); one of only spaces and tabs passes the test and trims to that empty
///   column (`ECString::Trim` 0x004C3310);
/// - 0x0074C491: the table's read failing (no such cell in the row, or no such row) plays nothing.
#[test]
fn a_placeables_sound_is_its_placeable_types_row_under_the_column_the_text_names() {
    let t = Cells::default()
        .text("placeable_types", 40, "ClosedToOpened", "door/open")
        .text("placeable_types", 41, "ClosedToOpened", "gate/open")
        .text("placeable_types", 40, "", "door/none");
    for (row, text, sound) in [
        (40, "ClosedToOpened", Some("door/open")),
        (41, "ClosedToOpened", Some("gate/open")),
        (40, " \tClosedToOpened\t ", Some("door/open")),
        (40, "ClosedToOpened\n", None),
        (40, "\r\nClosedToOpened", None),
        (40, "Closed ToOpened", None),
        (40, "CLOSEDTOOPENED", Some("door/open")),
        (40, "closedtoopened", Some("door/open")),
        (40, "", None),
        (40, " \t ", Some("door/none")),
        (40, "OpenedToClosed", None),
        (39, "ClosedToOpened", None),
    ] {
        assert_eq!(placeable_sound(&t, row, text).as_deref(), sound, "{row} {text:?}");
    }
}

/// 0x006B6445: the footstep type's column hash against `Spider`'s (0x9378FA6A); the label is hashed lowered, so any
/// case of it matches, and any other type takes its foot's slot.
#[test]
fn only_a_spider_footstep_type_takes_a_new_instance_each_step() {
    let with_type = |label: &str| {
        let t = Cells::default().text("2", APPEARANCE, "Sound_Footstep_Type", label);
        materials(&t, &creature(None, 0, 0xFF))
    };
    assert!(steps_take_new_instances(&with_type(SPIDER_FOOTSTEP_TYPE)));
    assert!(steps_take_new_instances(&with_type("spider")));
    assert!(
        steps_take_new_instances(&with_type(" SPIDER\t")),
        "trimmed of spaces and tabs first"
    );
    assert!(!steps_take_new_instances(&with_type("Humanoid_Large")));
    assert!(!steps_take_new_instances(&with_type("Spiders")));
    assert!(
        !steps_take_new_instances(&materials(&Cells::default(), &creature(None, 0, 0xFF))),
        "no cell is Unknown"
    );
}

/// 0x006B6445: the literal the footstep type's hash is compared with, 0x9378FA6A, is `Crc32Wide` (0x004CA9A0) of
/// the lowered `Spider`, the hash a column's name is kept as.
#[test]
fn the_hash_the_handler_compares_the_footstep_type_with_is_spiders() {
    let lowered: Vec<u16> = SPIDER_FOOTSTEP_TYPE.to_ascii_lowercase().encode_utf16().collect();
    assert_eq!(paragon_formats::gda::crc32_wide(lowered.iter().copied()), 0x9378_FA6A);
}

/// `BuildFootDownSoundKey` (0x006AAAA0): the key's scuff flag is `|Scuff` found anywhere in the event's text, case
/// and all (0x006AAB33-0x006AAB4A); a scuff reads sound_movement_scuffing by the surface, else
/// sound_movement_footsteps' row under the footstep type (+0x950).
#[test]
fn build_foot_down_sound_key_scuffs_where_the_text_holds_the_mark() {
    let t = tables()
        .text("sound_movement_footsteps", 5, "Humanoid_Large", "fs/large/stone")
        .text("149", 5, "ScuffingSound", "fs/scuff/stone");
    let m = materials(&t, &creature(Some(SWORD), CHAIN_MATERIAL, 0xFF));
    assert_eq!(footstep(&t, &m, 5, "Left|Scuff").as_deref(), Some("fs/scuff/stone"));
    assert_eq!(footstep(&t, &m, 5, "|Scuff|Right").as_deref(), Some("fs/scuff/stone"));
    assert_eq!(
        footstep(&t, &m, 5, "Left|scuff").as_deref(),
        Some("fs/large/stone"),
        "case-sensitive"
    );
    assert_eq!(
        footstep(&t, &m, 5, "Left Scuff").as_deref(),
        Some("fs/large/stone"),
        "the bar is part of it"
    );
    assert_eq!(footstep(&t, &m, 5, "Left").as_deref(), Some("fs/large/stone"));
}

/// `GetSurfaceSoundRow` (0x006A0590), the key's surface: the sound byte's low nibble, whatever vegetation is above
/// it.
#[test]
fn build_foot_down_sound_key_takes_the_surface_from_the_low_nibble() {
    let t = tables().text("sound_movement_footsteps", 5, "Humanoid_Large", "fs/large/stone");
    let m = materials(&t, &creature(Some(SWORD), CHAIN_MATERIAL, 0xFF));
    assert_eq!(surface_of(0x05), 5);
    assert_eq!(surface_of(0xF5), 5);
    assert_eq!(
        footstep(&t, &m, surface_of(0x75), "").as_deref(),
        Some("fs/large/stone")
    );
}

/// Fixture: the default armour of the fixture's appearance, a beast's hide.
const FUR: i32 = 17;

/// The hit tables: a sword (material 1) against chain, fur and material 0, and against a crate.
fn hit_tables() -> Cells {
    tables()
        .text("153", FUR, "Label", "Fur")
        .text("153", 1, "Label", "Sword")
        .text("sound_weapon_hits", 1, "Fur", "hits/sword/fur")
        .text("sound_weapon_hits", 1, "INVALID", "hits/sword/nothing")
        .text("placeable_types", 40, "Sword", "crate/hit")
}

fn hit_target(world: &World, target: u32) -> Option<(&Object, &ModelState, Option<&CreatureData>)> {
    Some((world.get(target)?, world.model_state(target)?, world.creature(target)))
}

/// A melee blow that lands shall sound as the weapon against what the struck creature's body is made of, its
/// appearance's own hide where it wears no armour, and as the struck placeable's own sound for the weapon; a hand
/// that made no attack, missed or had no target shall ask for no sound (`BuildAttackImpactSoundKey` 0x006A04A0).
#[test]
fn a_blows_impact_sounds_by_the_struck_creatures_body_or_the_struck_placeable() {
    const HIT: i32 = 1;

    let t = hit_tables();
    let mut world = World::default();
    let armoured = creature_in(&mut world, None, CHAIN_MATERIAL, 0xFF);
    let beast = creature_in(&mut world, None, 0, 0xFF);
    let crate_ = world.add(ObjectType::Placeable, "crate", "", 0, Vec3::ZERO);
    world.model_state_mut(crate_).expect("the crate").appearance = 40;
    let attacker = creature_in(&mut world, Some(SWORD), 0, 0xFF);
    let m = materials(&t, world.creature_data(attacker));
    let mut struck = |target: u32, result: i32| {
        let hand = &mut world.creature_data_mut(attacker).attack.hands[0];
        (hand.target, hand.result) = (target, result);
        hit(
            &t,
            world.creature_data(attacker),
            attacker,
            &m,
            EVENT_IMPACT,
            "",
            |id| hit_target(&world, id),
        )
    };
    assert_eq!(struck(armoured, HIT), Some(Some("hits/sword/chain".into())));
    assert_eq!(
        struck(beast, HIT),
        Some(Some("hits/sword/fur".into())),
        "no armour worn: the appearance's default armour, not the unknown material"
    );
    assert_eq!(struck(armoured, RESULT_BLOCKED), Some(Some("hits/sword/chain".into())));
    assert_eq!(struck(crate_, HIT), Some(Some("crate/hit".into())));
    assert_eq!(
        struck(crate::scripting::value::OBJECT_INVALID, HIT),
        Some(None),
        "a blow on no object has no event"
    );
    for silent in [NO_ATTACK, RESULT_MISS, RESULT_NO_TARGET] {
        assert_eq!(struck(armoured, silent), None);
    }
}

/// SwingIsMainHand (0x0069E690) selects both the attack record and the weapon material.
#[test]
fn a_left_hit_uses_the_left_hands_record_and_material() {
    let t = hit_tables().text("sound_weapon_hits", 9, "Fur", "hits/unarmed/fur");
    let mut world = World::default();
    let beast = creature_in(&mut world, None, 0, 0xFF);
    let attacker = creature_in(&mut world, Some(SWORD), 0, 0xFF);
    let hand = &mut world.creature_data_mut(attacker).attack.hands[1];
    (hand.target, hand.result) = (beast, 1);
    let records = world.creature_data(attacker);
    let m = materials(&t, records);
    let strike = |text| {
        hit(&t, records, attacker, &m, EVENT_IMPACT, text, |id| {
            hit_target(&world, id)
        })
    };
    assert_eq!(strike("x|Left"), Some(Some("hits/unarmed/fur".into())));
    assert_eq!(strike("x"), None);
}

/// A cast's hit shall sound only where its clip event says `|PlayHit`, as the caster's weapon against the body of
/// the creature its cast record names, against material 0 where that names no creature, and not at all where the
/// caster cast on itself; whom its hand last attacked shall play no part (`MakeAbilityCastSoundKey` 0x006A5B00).
#[test]
fn a_casts_hit_sounds_by_the_cast_records_target_and_never_for_a_cast_on_oneself() {
    let t = hit_tables();
    let mut world = World::default();
    let armoured = creature_in(&mut world, None, CHAIN_MATERIAL, 0xFF);
    let beast = creature_in(&mut world, None, 0, 0xFF);
    let caster = creature_in(&mut world, Some(SWORD), 0, 0xFF);
    // The caster's hand last struck the armoured one.
    let hand = &mut world.creature_data_mut(caster).attack.hands[0];
    (hand.target, hand.result) = (armoured, 1);
    let mut cast_at = |target: u32, text: &str| {
        world.creature_data_mut(caster).cast.target = target;
        hit(
            &t,
            world.creature_data(caster),
            caster,
            &materials(&t, world.creature_data(caster)),
            EVENT_CAST,
            text,
            |id| hit_target(&world, id),
        )
    };
    assert_eq!(cast_at(beast, "x|PlayHit"), Some(Some("hits/sword/fur".into())));
    assert_eq!(cast_at(beast, "x"), None, "no |PlayHit");
    assert_eq!(cast_at(caster, "x|PlayHit"), None, "a cast on oneself");
    assert_eq!(
        cast_at(crate::scripting::value::OBJECT_INVALID, "x|PlayHit"),
        Some(Some("hits/sword/nothing".into())),
        "no creature: material 0's label names the column"
    );
}

/// Fixture: a placeable's appearance row and a material row.
const CRATE: i32 = 40;
const WOOD: i32 = 3;

/// An object of `kind` with the appearance [`CRATE`], and its model state.
fn struck_object(kind: ObjectType) -> (World, u32) {
    let mut world = World::default();
    let id = world.add(kind, "o", "", 0, Vec3::ZERO);
    world.model_state_mut(id).expect("the object").appearance = CRATE;
    (world, id)
}

/// [`play_impact_sound`] of [`WOOD`] on an object of `kind` made by [`struck_object`].
fn impact_on_kind(t: &Cells, kind: ObjectType) -> Option<String> {
    let (w, o) = struck_object(kind);
    play_impact_sound(t, &w, o, WOOD)
}

/// The placeable's sound for [`WOOD`] where sound_item_materials' Label is `label` and placeable_types' row
/// [`CRATE`] holds `event` under the column `column`.
fn placeable_impact(label: Option<&str>, column: &str, event: &str) -> Option<String> {
    let mut t = Cells::default().text("placeable_types", CRATE, column, event);
    if let Some(label) = label {
        t = t.text("153", WOOD, "Label", label);
    }
    impact_on_kind(&t, ObjectType::Placeable)
}

/// `CCPlaceable::PlayImpactSound` (0x0074C110): the placeable_types cell at its appearance row (+0x4F0, 0x0074C15F)
/// under the column sound_item_materials' Label of the material names (0x0074C1B0, 0x0074C229).
#[test]
fn play_impact_sound_0x0074c110_plays_the_appearance_rows_cell_under_the_materials_label() {
    let t = Cells::default()
        .text("153", WOOD, "Label", "Wood")
        .text("153", 4, "Label", "Stone")
        .text("placeable_types", CRATE, "Wood", "crate/wood")
        .text("placeable_types", CRATE, "Stone", "crate/stone")
        .text("placeable_types", 41, "Wood", "barrel/wood");
    let (w, o) = struck_object(ObjectType::Placeable);
    assert_eq!(play_impact_sound(&t, &w, o, WOOD).as_deref(), Some("crate/wood"));
    assert_eq!(play_impact_sound(&t, &w, o, 4).as_deref(), Some("crate/stone"));
}

/// `CCPlaceable::PlayImpactSound` (0x0074C110) over one material's Label and one placeable_types column, a row
/// each:
/// - 0x0074C1DF..0x0074C1EE: the trimmed label is lowercased into the column's hash, so the column is found
///   whatever the label's case;
/// - 0x0074C1CB: the label is cut of spaces and tabs (0x00ADEE0C) at its ends, its inside kept; nothing else is cut
///   (a newline is not in the set: the column is "\nWood"); a label of only spaces and tabs, or an empty one, is the
///   empty column (`ECString::Trim` 0x004C3310), which plays where placeable_types has a column of that name;
/// - 0x0074C1B7: a material with no Label cell plays nothing;
/// - 0x0074C230: no placeable_types cell at the appearance row under the label's column plays nothing: another
///   column, or the column on another row;
/// - 0x0074C23C: the cell is handed to `ForScript_PlaySound` as the table holds it, not trimmed; an empty one plays
///   nothing (0x005BC7F0 returns on a length of 0);
/// - 0x0074C1B0..0x0074C1CB: the label is used as it is, with none of the creature's (0x006A0220) "INVALID" or
///   empty to "Unknown": an "INVALID" label names the column "INVALID".
#[test]
fn play_impact_sound_0x0074c110_plays_the_cell_under_the_trimmed_label_in_any_case() {
    for (label, column, event, played) in [
        (Some("WOOD"), "wood", "crate/wood", true),
        (Some("wood"), "Wood", "crate/wood", true),
        (Some(" \tWood Plank\t "), "Wood Plank", "crate/wood", true),
        (Some("\nWood"), "Wood", "crate/wood", false),
        (Some(""), "", "crate/empty", true),
        (Some(" \t "), "", "crate/empty", true),
        (Some(" \t "), " \t ", "crate/blank", false),
        (None, "Wood", "crate/wood", false),
        (Some("Wood"), "Stone", "crate/stone", false),
        (Some("Wood"), "Wood", " crate/wood ", true),
        (Some("Wood"), "Wood", "", false),
        (Some(INVALID_LABEL), INVALID_LABEL, "crate/invalid", true),
        (Some(INVALID_LABEL), UNKNOWN_LABEL, "crate/unknown", false),
        (Some(""), UNKNOWN_LABEL, "crate/unknown", false),
    ] {
        let want = played.then_some(event);
        assert_eq!(
            placeable_impact(label, column, event).as_deref(),
            want,
            "{label:?} {column:?}"
        );
    }
    let t =
        Cells::default()
            .text("153", WOOD, "Label", "Wood")
            .text("placeable_types", CRATE + 1, "Wood", "barrel/wood");
    assert_eq!(impact_on_kind(&t, ObjectType::Placeable), None);
}

/// The slot +0xD8 `play_impact_sound` stands for: a placeable's is 0x0074C110's (placeable_types), a creature's
/// 0x006A0220's (sound_weapon_hits), whatever the other table holds; any other kind plays nothing.
#[test]
fn play_impact_sound_0x0074c110_is_the_placeables_alone() {
    let t = Cells::default()
        .text("153", WOOD, "Label", "Wood")
        .text("placeable_types", CRATE, "Wood", "crate/wood")
        .text("sound_weapon_hits", WOOD, "Wood", "hits/wood");
    assert_eq!(impact_on_kind(&t, ObjectType::Placeable).as_deref(), Some("crate/wood"));
    assert_ne!(impact_on_kind(&t, ObjectType::Creature).as_deref(), Some("crate/wood"));
    for kind in [ObjectType::Waypoint, ObjectType::Item, ObjectType::Projectile] {
        assert_eq!(impact_on_kind(&t, kind), None, "{kind:?}");
    }
}
