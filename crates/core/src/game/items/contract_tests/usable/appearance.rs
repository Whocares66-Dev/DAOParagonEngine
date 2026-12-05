//! What a change of a creature's appearance does: `SetAppearance` (LOD class, stuck projectiles, visuals stopped) and the
//! model's rebuild `BuildModel` (sound set, effects applied again), and what a worn item's material does to the appearance.

use super::*;
use crate::animation::character::slot_of_inventory_slot;
use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::{EffectData, TYPE_VISUAL_EFFECT, Visual};
use crate::gui::GameMode;
use crate::rendering::model_lod_level::{LOD_CLASS_LEFT, LOD_CLASS_PARTY};
use crate::world::creature::set_sound_set::{set_sound_set, sound_set};

/// The row of apr_base whose Default_Sound_Set the tests name, and the sound set it names.
const OTHER_ROW: i32 = 7;
const OTHER_SOUND_SET: &str = "ss_other";
/// A row apr_base names no Default_Sound_Set for.
const ROW_WITHOUT_SOUND_SET: i32 = 9;
/// The sound sets the tests give a creature: the creature's own default, and a script's.
const OWN_SOUND_SET: &str = "ss_own";
const SCRIPTED_SOUND_SET: &str = "ss_scripted";
/// The row a visual effect's picture is made from (engine int 2, `ApplyVisualEffect` 0x007A00A0).
const VISUAL_ROW: i32 = 77;
/// The id of the visual effect [`shown_visual`] puts on a creature.
const VISUAL_EFFECT_ID: i32 = 1;

/// The LOD class a change files the creature under: filed (class 1) or left as it was; whether the projectiles stuck in the
/// creature go.
struct Appearance {
    case: &'static str,
    change: Change,
    filed: bool,
    unstuck: bool,
}

const fn appearance(case: &'static str, change: Change, filed: bool, unstuck: bool) -> Appearance {
    Appearance {
        case,
        change,
        filed,
        unstuck,
    }
}

const FILED: bool = true;
const NOT_FILED: bool = false;
const GO: bool = true;
const STAY: bool = false;

const APPEARANCES: [Appearance; 6] = [
    appearance("a new row", Change::AppearanceRow(6), FILED, GO),
    appearance("the row it has", Change::AppearanceRow(HUMANOID), NOT_FILED, STAY),
    appearance("a new gender", Change::Gender(NEW_GENDER), FILED, GO),
    appearance("a new race", Change::Race(NEW_RACE), FILED, STAY),
    appearance("a worn item's material", Change::WornMaterial, FILED, STAY),
    appearance("a worn item's heraldry", Change::WornHeraldry, NOT_FILED, STAY),
];

/// When a script changes a creature's appearance row, gender, race or a worn item's material, the creature shall
/// immediately file itself under LOD class 1; the same row and a heraldry do not. [`CCCreature::SetAppearance` 0x006C1400
/// at 0x006C1551, 0x006C1492; `SetAppearanceType` 0x00674C80; `SetCreatureRacialType` at 0x0065A67E;
/// `SetItemMaterialType` 0x00756629]
#[test]
fn a_change_of_appearance_files_the_creature_under_lod_class_1() {
    for Appearance {
        case, change, filed, ..
    } in APPEARANCES
    {
        let mut g = Bench::new();
        let (c, sword) = built(&mut g);
        g.w.model_state_mut(c).unwrap().lod_class = LOD_CLASS_PARTY;
        make_change(&mut g, c, sword, change);
        let class = g.w.model_state(c).unwrap().lod_class;
        assert_eq!(class, if filed { LOD_CLASS_LEFT } else { LOD_CLASS_PARTY }, "{case}");
    }
}

/// When a script changes a creature's appearance row or gender, the creature shall immediately let go the projectiles
/// stuck in it. [`CCCreature::SetAppearance` 0x006C1400 at 0x006C1470, 0x006C147F, 0x006C1575, 0x006C15AA]
#[test]
fn a_change_of_row_or_gender_lets_the_stuck_projectiles_go() {
    for Appearance {
        case, change, unstuck, ..
    } in APPEARANCES
    {
        let mut g = Bench::new();
        let (c, sword) = built(&mut g);
        make_change(&mut g, c, sword, change);
        assert_eq!(
            crate::game::items::equipment::stuck_removals_told(&g.w).contains(&c),
            unstuck,
            "{case}"
        );
    }
}

/// An equip or an unequip of the sword (main hand) or the boots (slot 6), and whether it files the creature.
#[derive(Clone, Copy)]
enum Do {
    UnequipSword,
    EquipSword,
    EquipBoots,
    UnequipBoots,
}

/// The step and whether the creature is filed under LOD class 1 by it.
struct Step {
    case: &'static str,
    step: Do,
    filed: bool,
}

const fn step(case: &'static str, step: Do, filed: bool) -> Step {
    Step { case, step, filed }
}

/// In this order: each step is made to the same creature.
const STEPS: [Step; 4] = [
    step("a weapon off", Do::UnequipSword, NOT_FILED),
    step("a weapon on", Do::EquipSword, NOT_FILED),
    step("boots on", Do::EquipBoots, FILED),
    step("boots off", Do::UnequipBoots, FILED),
];

/// When an item is equipped or unequipped in a slot other than 0, 1 and 2, the creature shall immediately file itself
/// under LOD class 1, letting go no projectile and stopping no visual. [`CCCreature::OnItemEquipped` 0x006C16E0 at
/// 0x006C1817..0x006C1829; `OnItemUnequipped` 0x006C19F0 at 0x006C1A9A..0x006C1AAC; `SetAppearance` 0x006C1400 at
/// 0x006C1551, 0x006C1575]
#[test]
fn an_equip_outside_the_weapon_slots_files_lod_class_1_and_a_weapon_does_not() {
    let mut g = Bench::new();
    let (c, sword) = built(&mut g);
    let boots = g.create("boots", c, 1);
    shown_visual(&mut g.w, c, VISUAL_ROW);
    g.w.visuals.forget_stops();
    for Step { case, step, filed } in STEPS {
        g.w.model_state_mut(c).unwrap().lod_class = LOD_CLASS_PARTY;
        let done = match step {
            Do::UnequipSword => g.call(c, UNEQUIP_ITEM, &[O(c), O(sword)]),
            Do::EquipSword => g.call(c, EQUIP_ITEM, &[O(c), O(sword), I(MAIN), I(-1)]),
            Do::EquipBoots => g.call(c, EQUIP_ITEM, &[O(c), O(boots), I(BOOTS), I(-1)]),
            Do::UnequipBoots => g.call(c, UNEQUIP_ITEM, &[O(c), O(boots)]),
        };
        assert_eq!(done, [I(1)], "{case}");
        let class = g.w.model_state(c).unwrap().lod_class;
        assert_eq!(class, if filed { LOD_CLASS_LEFT } else { LOD_CLASS_PARTY }, "{case}");
    }
    assert!(!crate::game::items::equipment::stuck_removals_told(&g.w).contains(&c));
    assert!(!g.w.visuals.stops().iter().any(|stop| stop.0 == c));
}

/// A visual effect on `c` whose picture is made (its row in engine int 2, `ApplyVisualEffect` 0x007A00A0): what
/// `StopAllEffectVisuals` (0x007A0750) stops and an apply makes again.
fn shown_visual(w: &mut World, c: u32, row: i32) {
    w.effects_mut(c).unwrap().push(EffectData {
        id: VISUAL_EFFECT_ID,
        kind: TYPE_VISUAL_EFFECT,
        creator: c,
        engine: DataArrays::from(Lists {
            ints: vec![0, 0, row],
            ..Default::default()
        }),
        visual: Visual::Made,
        script: DataArrays::from(Lists {
            ints: vec![row],
            ..Lists::default()
        }),
        ..Default::default()
    });
}

/// The game mode the creature's rebuild is made in.
#[derive(Clone, Copy)]
enum Mode {
    Playing,
    Loading,
}

impl Mode {
    fn enter(self, g: &mut Bench) {
        if let Mode::Loading = self {
            g.w.game_mode_controller.set_mode_for_test(GameMode::Loading);
        }
    }
}

/// The mode, and whether the creature's effect visuals are made again by the rebuild.
struct Visuals {
    case: &'static str,
    mode: Mode,
    made: bool,
}

const fn visuals(case: &'static str, mode: Mode, made: bool) -> Visuals {
    Visuals { case, mode, made }
}

const MADE_AGAIN: bool = true;
const STAYS_STOPPED: bool = false;

const VISUALS: [Visuals; 2] = [
    visuals("playing", Mode::Playing, MADE_AGAIN),
    visuals("loading", Mode::Loading, STAYS_STOPPED),
];

/// When a script changes a creature's appearance row, the creature shall immediately stop the visuals of its effects, the
/// effects kept listed and valid. [`CCCreature::SetAppearance` 0x006C1400 at 0x006C15B9; `RemoveVisualEffects` 0x006A9460
/// over `StopAllEffectVisuals` 0x007A0750]
#[test]
fn a_change_of_appearance_stops_the_creatures_effect_visuals() {
    for Visuals { case, mode, .. } in VISUALS {
        let mut g = Bench::new();
        let (c, _) = built(&mut g);
        shown_visual(&mut g.w, c, VISUAL_ROW);
        g.w.visuals.forget_shown();
        g.w.visuals.forget_stops();
        mode.enter(&mut g);
        g.call(c, SET_APPEARANCE_TYPE, &[O(c), I(6), I(0)]);
        assert_eq!(g.w.visuals.stops(), [(c, VISUAL_EFFECT_ID, false)], "{case}");
        let effect = &g.w.effects(c).unwrap()[0];
        assert!(!effect.invalid, "{case}: still valid");
    }
}

/// After a creature's appearance is changed, the creature shall apply its effects again at the rebuild, making their
/// visuals, except in the loading mode. [`CCCreature::BuildModel` 0x006BDC70 at 0x006BE09F..0x006BE0F0, called at
/// 0x006C16B8]
#[test]
fn the_rebuild_after_a_change_makes_the_visuals_again_except_while_loading() {
    for Visuals { case, mode, made } in VISUALS {
        let mut g = Bench::new();
        let (c, _) = built(&mut g);
        shown_visual(&mut g.w, c, VISUAL_ROW);
        g.w.visuals.forget_shown();
        g.w.visuals.forget_stops();
        mode.enter(&mut g);
        g.call(c, SET_APPEARANCE_TYPE, &[O(c), I(6), I(0)]);
        assert_eq!(g.w.effects(c).unwrap()[0].visual.is_made(), made, "{case}");
        assert_eq!(
            g.w.visuals.shown().contains(&(c, VISUAL_EFFECT_ID, VISUAL_ROW)),
            made,
            "{case}"
        );
    }
}

/// After a changed rebuild of a creature that is not a humanoid, the creature shall apply its items' effects again,
/// except in the loading mode. [`CCCreature::BuildModel` 0x006BDC70 at 0x006BE09F..0x006BE0F0]
#[test]
fn a_changed_rebuild_applies_the_items_effects_again_except_while_loading() {
    for Visuals { case, mode, made } in VISUALS {
        let mut g = Bench::new();
        let (c, sword) = built(&mut g);
        g.w.model_state_mut(c).unwrap().appearance = DRAGON;
        g.with(|f| {
            crate::game::effects::hand_items::apply_ghost_vfx_to_item(&mut f.game, sword);
            crate::game::effects::suspend::remove_all_effects_keep(&mut f.game, sword);
        });
        g.w.visuals.forget_shown();
        mode.enter(&mut g);
        g.with(|f| crate::game::items::equipment::build_model(&mut f.game, c, true));
        let shown: Vec<u32> = g.w.visuals.shown().iter().map(|shown| shown.0).collect();
        assert_eq!(shown, if made { vec![sword] } else { vec![] }, "{case}");
    }
}

/// The creature's own sound set and whether its row makes it take another, with the Default_Sound_Set of [`OTHER_ROW`].
struct Sound {
    case: &'static str,
    change: Change,
    sound_set: &'static str,
}

const fn sound(case: &'static str, change: Change, sound_set: &'static str) -> Sound {
    Sound {
        case,
        change,
        sound_set,
    }
}

const SOUNDS: [Sound; 5] = [
    sound("a changed rebuild", Change::RebuildChanged, OWN_SOUND_SET),
    sound("an unchanged rebuild", Change::RebuildUnchanged, SCRIPTED_SOUND_SET),
    sound("a new gender", Change::Gender(NEW_GENDER), OWN_SOUND_SET),
    sound("a new race", Change::Race(NEW_RACE), SCRIPTED_SOUND_SET),
    sound("a worn item's heraldry", Change::WornHeraldry, SCRIPTED_SOUND_SET),
];

/// When a changed appearance is built at the row the creature was made with, the creature shall immediately take its
/// default sound set again; an unchanged rebuild keeps the script's. [`CCCreature::BuildModel` 0x006BDC70 at 0x006BE008,
/// 0x006BE01C..0x006BE02C; `SetAppearance` 0x006C1400 at 0x006C147F]
#[test]
fn a_changed_appearance_takes_the_default_sound_set_again_and_an_unchanged_one_does_not() {
    for Sound {
        case,
        change,
        sound_set: want,
    } in SOUNDS
    {
        let mut g = Bench::new();
        let (c, sword) = built(&mut g);
        set_sound_set(&mut g.w, c, SCRIPTED_SOUND_SET, false);
        crate::test_support::creature_data_mut(g.w.get_mut(c).unwrap()).original_appearance = Some(HUMANOID);
        make_change(&mut g, c, sword, change);
        assert_eq!(sound_set(&g.w, c), want, "{case}");
    }
}

/// A row the appearance is changed to, and the sound set the creature has.
struct Row {
    case: &'static str,
    row: i32,
    sound_set: &'static str,
}

const fn row(case: &'static str, row: i32, sound_set: &'static str) -> Row {
    Row { case, row, sound_set }
}

const ROWS: [Row; 2] = [
    row("a row with a sound set", OTHER_ROW, OTHER_SOUND_SET),
    row("a row with none", ROW_WITHOUT_SOUND_SET, OWN_SOUND_SET),
];

/// When a changed appearance is built at another row, the creature shall immediately take that row's Default_Sound_Set,
/// where apr_base has one. [`CCCreature::BuildModel` 0x006BDC70 at 0x006BE033..0x006BE078]
#[test]
fn a_changed_appearance_at_another_row_takes_that_rows_default_sound_set() {
    for Row {
        case,
        row,
        sound_set: want,
    } in ROWS
    {
        let mut g = Bench::new();
        g.data.strings.insert(
            (crate::TABLE_APPEARANCE, "default_sound_set".into(), OTHER_ROW),
            OTHER_SOUND_SET.into(),
        );
        let (c, sword) = built(&mut g);
        crate::test_support::creature_data_mut(g.w.get_mut(c).unwrap()).original_appearance = Some(HUMANOID);
        g.w.model_state_mut(c).unwrap().appearance = row;
        make_change(&mut g, c, sword, Change::RebuildChanged);
        assert_eq!(sound_set(&g.w, c), want, "{case}");
        let default = Some(
            crate::test_support::creature_data(g.w.get(c).unwrap())
                .voice
                .default_sound_set
                .clone(),
        );
        assert_eq!(
            default.as_deref(),
            Some(OWN_SOUND_SET),
            "{case}: the default is not touched"
        );
    }
}

/// When a worn hand item's heraldry is set on a humanoid, the creature shall immediately remove its hand items' effects
/// and apply them again. [`SetItemHeraldry` 0x0065D7D0 over `SetAppearance` 0x006C1400 and `BuildModel` 0x006BDC70 at
/// 0x006BDD57, 0x006BDD7E]
#[test]
fn a_heraldry_change_applies_the_hand_items_effects_again() {
    let mut g = Bench::new();
    g.data.strings.insert(
        (crate::TABLE_APPEARANCE, "combatmodeltree".into(), OTHER_HUMANOID),
        "combat_humanoid.anb".into(),
    );
    let (c, sword) = built(&mut g);
    // The row 0's model kind has its hand items left alone: the wearer has another humanoid row.
    g.w.model_state_mut(c).unwrap().appearance = OTHER_HUMANOID;
    g.with(|f| crate::game::effects::hand_items::apply_ghost_vfx_to_item(&mut f.game, sword));
    g.w.visuals.forget_shown();
    make_change(&mut g, c, sword, Change::WornHeraldry);
    let shown: Vec<u32> = g.w.visuals.shown().iter().map(|shown| shown.0).collect();
    assert_eq!(shown, [sword]);
}

/// When a worn item in an appearance slot gets a new material, the creature shall immediately recheck whether its weapons
/// are drawn, forced. [`SetItemMaterialType` 0x00756540 at 0x00756634]
#[test]
fn a_new_material_rechecks_the_weapons_drawn_for_an_appearance_slot() {
    let mut g = Bench::new();
    let (c, sword) = built(&mut g);
    crate::test_support::creature_data_mut(g.w.get_mut(c).unwrap())
        .combat
        .set_keeps_weapons_drawn(true);
    assert!(
        !crate::test_support::creature_data(g.w.get(c).unwrap())
            .combat
            .main_hand_drawn()
    );
    g.call(c, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(MATERIAL)]);
    assert!(
        crate::test_support::creature_data(g.w.get(c).unwrap())
            .combat
            .main_hand_drawn()
    );
}

/// When a worn item gets a new material, the creature shall immediately hold it in the appearance slot the item's slot
/// maps to. [`SetItemMaterialType` 0x00756540 at 0x0075660A; `CAppearance::SetSlotMaterialType` 0x00747DD0;
/// `SlotOfInventorySlot` 0x007480D0]
#[test]
fn a_new_material_is_held_in_the_appearance_slot_of_the_items_slot() {
    let mut g = Bench::new();
    let (c, sword) = built(&mut g);
    g.call(c, SET_ITEM_MATERIAL_TYPE, &[O(sword), I(MATERIAL)]);
    let looks = &crate::test_support::creature_data(g.w.get(c).unwrap()).slot_looks;
    assert_eq!(looks.get_slot_material_type(slot_of_inventory_slot(MAIN)), MATERIAL);
}

/// The inventory slot whose appearance slot is none (`SlotOfInventorySlot` 0x007480D0 answers no slot for 3).
const NO_APPEARANCE_SLOT: i32 = 3;
/// A material of the tables the item given is made of.
const OTHER_MATERIAL: i32 = 5;

/// When an item in a slot that maps to no appearance slot gets a new material, the creature shall leave its appearance as
/// it is and recheck no weapons drawn. [`SetItemMaterialType` 0x00756540 at 0x0075660A;
/// `CAppearance::SlotOfInventorySlot` 0x007480D0]
#[test]
fn a_new_material_of_an_item_with_no_appearance_slot_leaves_the_appearance() {
    let mut g = Bench::new();
    let (c, _) = built(&mut g);
    let worn = g.loose("sword");
    g.data(worn).owner = c;
    g.w.holdings_mut(c).unwrap().equipped.insert(NO_APPEARANCE_SLOT, worn);
    crate::test_support::creature_data_mut(g.w.get_mut(c).unwrap())
        .combat
        .set_keeps_weapons_drawn(true);
    let looks = crate::test_support::creature_data(g.w.get(c).unwrap()).slot_looks;
    g.call(c, SET_ITEM_MATERIAL_TYPE, &[O(worn), I(OTHER_MATERIAL)]);
    assert_eq!(g.data(worn).material, OTHER_MATERIAL);
    assert_eq!(
        crate::test_support::creature_data(g.w.get(c).unwrap()).slot_looks,
        looks
    );
    assert!(
        !crate::test_support::creature_data(g.w.get(c).unwrap())
            .combat
            .main_hand_drawn()
    );
}
