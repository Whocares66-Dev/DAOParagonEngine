//! Tests of a creature's appearance, gender, race and gore, and the model kinds that refuse a row.

use super::*;

/// Fixture: The health a script's resurrection sets in `appearance_gender_race_gore_and_death_effect`.
const HEALED: f32 = 25.0;

/// GetCreatureGoreLevel (0x0065D5D0) reads the gore option through the bool attribute getter 0x00838210 (`MOV AL,
/// [ECX+0xC]`): with the option off a creature's gore answers 0.0, with it on its own gore, and the read changes
/// neither the option nor the creature's gore.
#[test]
fn the_gore_option_off_answers_no_gore_and_the_read_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    call(&mut w, c, SET_CREATURE_GORE_LEVEL, &[O(c), F(0.5)]);
    assert!(w.interface().show_gore, "on by default, as the game's");
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(c)]), [F(0.5)]);
    w.interface_mut().show_gore = false;
    for _ in 0..2 {
        assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(c)]), [F(0.0)]);
    }
    assert!(!w.interface().show_gore);
    assert_eq!(w.model_state(c).unwrap().gore, 0.5, "the creature keeps its gore");
    w.interface_mut().show_gore = true;
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(c)]), [F(0.5)]);
}

/// GetCreatureGoreLevel (0x0065D5D0): a top cell that is no object fails the command (StackPopObject fails, -639 at
/// 0x0065D5E7) before anything is pushed.
#[test]
fn getcreaturegorelevel_0x0065d5d0_fails_without_an_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(run(&mut w, c, None, GET_CREATURE_GORE_LEVEL, &[I(3)], 1).is_err());
}

/// GetCreatureGoreLevel (0x0065D5D0): anything GetCreatureById does not answer (no object, a placeable) gets the 0.0
/// stored at 0x0065D5F9, pushed as a float, gore option on or not.
#[test]
fn getcreaturegorelevel_0x0065d5d0_answers_0_for_anything_but_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.model_state_mut(p).unwrap().gore = 0.5;
    assert!(w.interface().show_gore);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(p)]), [F(0.0)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(OBJECT_INVALID)]), [F(0.0)]);
}

/// GetCreatureGoreLevel (0x0065D5D0): with ShowGore on, a creature answers its appearance's gore (+0x180, FLD at
/// 0x0074853F) as SetCreatureGoreLevel stored it, one value per creature.
#[test]
fn getcreaturegorelevel_0x0065d5d0_answers_each_creatures_own_gore() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let d = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
    call(&mut w, c, SET_CREATURE_GORE_LEVEL, &[O(c), F(0.25)]);
    call(&mut w, c, SET_CREATURE_GORE_LEVEL, &[O(d), F(0.75)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(c)]), [F(0.25)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(d)]), [F(0.75)]);
}

/// GetAppearanceType of a placeable is its row, -1 for a waypoint or nothing; gender and race are -1 but for a creature
/// (one given no gender holds the constructor's 0), the race set on a creature alone; a creature's gore is held within
/// 0 and 1; HasDeathEffect answers a valid death effect held, not death by health alone, and a revive takes it away.
#[test]
fn appearance_gender_race_gore_and_death_effect() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
    w.model_state_mut(p).unwrap().appearance = 3;
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(p)]), [I(3)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(wp)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_APPEARANCE_TYPE, &[O(OBJECT_INVALID)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GENDER, &[O(c)]), [I(0)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GENDER, &[O(p)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(OBJECT_INVALID)]), [I(-1)]);
    call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(p), I(2)]);
    call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(2)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(p)]), [I(-1)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(2)]);
    call(&mut w, c, SET_CREATURE_GORE_LEVEL, &[O(c), F(2.5)]);
    assert_eq!(call(&mut w, c, GET_CREATURE_GORE_LEVEL, &[O(c)]), [F(1.0)]);
    w.set_dead_for_test(c, true);
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(0)]), [I(0)]);
    let death = crate::game::effects::EffectData {
        duration_type: 6,
        ..Default::default()
    };
    w.effects_mut(c).unwrap().push(death.clone());
    w.effects_mut(p).unwrap().push(death);
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(0)]), [I(1)]);
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(p), I(0)]), [I(0)]);
    // A first int above 0 also needs the top effect's flag 3 (`HasTopDeathEffect(requireFlag3)` 0x0079F4A0,
    // 0x00668B89).
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(1)]), [I(0)]);
    w.effects_mut(c).unwrap()[0]
        .engine
        .set(crate::game::effects::death::DEATH_RAISED_MARK, 1);
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(1)]), [I(1)]);
    w.effects_mut(c).unwrap()[0].invalid = true;
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(1)]), [I(0)]);
    // Revived (health from 0 to above 0, as the scripts' resurrection sets it): the death effect
    // goes (0x006BC4B0's revive branch, the holder's slot 0x54), so it is no longer dying.
    w.effects_mut(c).unwrap()[0].invalid = false;
    w.set_dead_for_test(c, true);
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(1)]), [I(1)]);
    // SetCreatureProperty (0x00669890) notifies the health change; SetMaxHealth's own SetCurrent (0x0079C8D0) does not,
    // so it is not the revive.
    call(
        &mut w,
        c,
        SET_CREATURE_PROPERTY,
        &[O(c), I(HEALTH), F(HEALED), I(CURRENT.number())],
    );
    assert!(!w.creature_dead(c));
    assert_eq!(call(&mut w, c, HAS_DEATH_EFFECT, &[O(c), I(1)]), [I(0)]);
    assert!(w.effects(c).unwrap().iter().all(|e| e.invalid));
}

/// Fixture: apr_base rows by their ModelType for SetAppearanceType's kind test: a humanoid (mask 15 as a first model,
/// kind 8), another humanoid, a bear (mask 1, kind 1) and a row of a kind no humanoid model takes (16).
const APR_HUMANOID: i32 = 3;

const APR_OTHER_HUMANOID: i32 = 4;

const APR_BEAR: i32 = 50;

const APR_UNFIT: i32 = 60;

/// The animation base's kind mask (+0x10) by the first row against `GetModelKind` (0x007490D0) of the new one; a first
/// row of no kind (0) has no base and no test (`AnimBase::Create` 0x00A61770).
struct ModelKinds;

impl crate::world::game::Data for ModelKinds {
    fn model_takes_appearance(&self, first: i32, new: i32) -> Option<bool> {
        let mask = |row| match row {
            0 => 0,
            APR_BEAR => 1,
            _ => 15,
        };
        let kind = |row| match row {
            APR_BEAR => 1,
            APR_UNFIT => 16,
            _ => 8,
        };
        (mask(first) != 0).then(|| kind(new) & mask(first) != 0)
    }
}

/// SetAppearanceType(object, row, bSetAsOriginal) with the kinds above; what it left on the stack.
fn set_appearance_type(w: &mut World, object: u32, row: i32, as_original: i32) -> Vec<Value> {
    let cells = [O(object), I(row), I(as_original)];
    run(w, object, Some(&ModelKinds), SET_APPEARANCE_TYPE, &cells, 3).unwrap()
}

/// A creature first made with `row`.
fn creature_of_row(w: &mut World, row: i32) -> u32 {
    let c = creature(w);
    w.model_state_mut(c).unwrap().appearance = row;
    c
}

fn row_of(w: &World, c: u32) -> i32 {
    w.model_state(c).unwrap().appearance
}

/// 0x00674D05 to 0x00674D0F: only -1 or a row above 0 goes on; 0 and -2 change neither the row nor, with
/// bSetAsOriginal, the original.
#[test]
fn set_appearance_type_0x00674c80_ignores_a_row_of_zero_or_below_but_minus_one() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 0);
    for row in [0, -2] {
        set_appearance_type(&mut w, c, row, 1);
        assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID, "{row}");
    }
    set_appearance_type(&mut w, c, -1, 0);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
}

/// GetCreatureById (0x005D58C0 at 0x00674D20): anything not a creature is left as it is, nothing pushed, the script
/// going on.
#[test]
fn set_appearance_type_0x00674c80_skips_an_object_not_a_creature() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.place(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.model_state_mut(p).unwrap().appearance = 3;
    assert!(set_appearance_type(&mut w, p, 5, 1).is_empty());
    assert_eq!(row_of(&w, p), 3);
    assert!(set_appearance_type(&mut w, OBJECT_INVALID, 5, 0).is_empty());
    assert!(set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 0).is_empty());
}

/// SetOriginalType (0x00747B40 at 0x00674D4E): a row with bSetAsOriginal is the original a later -1 goes back to.
#[test]
fn set_appearance_type_0x00674c80_a_row_set_as_original_is_where_minus_one_returns() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 1);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
    set_appearance_type(&mut w, c, APR_BEAR, 0);
    set_appearance_type(&mut w, c, -1, 0);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
}

/// SetOriginalType (0x00674D4E) comes before the row's compare (0x00674D57): the row the creature has, set as original,
/// changes nothing else but becomes the original.
#[test]
fn set_appearance_type_0x00674c80_the_same_row_set_as_original_is_kept_as_original() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 0);
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 1);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
    set_appearance_type(&mut w, c, APR_BEAR, 0);
    set_appearance_type(&mut w, c, -1, 0);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
}

/// SetOriginalType (0x00674D4E) comes before the model's kind test (0x00674E02): a row the model refuses is not taken,
/// but with bSetAsOriginal it is the original all the same.
#[test]
fn set_appearance_type_0x00674c80_a_refused_row_set_as_original_is_still_the_original() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_UNFIT, 1);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
    assert_eq!(w.creature_data(c).original_appearance, Some(APR_UNFIT));
}

/// 0x00674D57: the row the creature has already returns before SetAppearance (0x006C1400), whose LOD class 1 is not
/// given.
#[test]
fn set_appearance_type_0x00674c80_the_row_it_has_changes_nothing() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    w.model_state_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    set_appearance_type(&mut w, c, APR_HUMANOID, 0);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
    assert_eq!(
        w.model_state(c).unwrap().lod_class,
        crate::rendering::model_lod_level::LOD_CLASS_PARTY
    );
}

/// The compare (MOVZX/CMP word at 0x00674D57) and SizeFromAprBase (0x00748A40) take the low 16 bits: 65536 + r is row
/// r, and 65536 + the row it has is the same row.
#[test]
fn set_appearance_type_0x00674c80_takes_the_low_16_bits_of_the_row() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, 65536 + APR_OTHER_HUMANOID, 0);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
    w.model_state_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    set_appearance_type(&mut w, c, 65536 + APR_OTHER_HUMANOID, 0);
    assert_eq!(
        w.model_state(c).unwrap().lod_class,
        crate::rendering::model_lod_level::LOD_CLASS_PARTY
    );
}

/// -1 (0x00674D9A): the copy takes the original row (+0x5A), the row the creature was made with where none was set.
#[test]
fn set_appearance_type_0x00674c80_minus_one_goes_back_to_the_original() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_BEAR, 0);
    assert_eq!(row_of(&w, c), APR_BEAR);
    set_appearance_type(&mut w, c, -1, 0);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
}

/// 0x00674DF6 to 0x00674E04: a row whose kind does not overlap the first model's mask is refused, the row kept.
#[test]
fn set_appearance_type_0x00674c80_a_row_the_first_model_cannot_take_is_refused() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    w.model_state_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    set_appearance_type(&mut w, c, APR_UNFIT, 0);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
    assert_eq!(
        w.model_state(c).unwrap().lod_class,
        crate::rendering::model_lod_level::LOD_CLASS_PARTY,
        "no SetAppearance"
    );
}

/// The mask is the first model's (+0x10, the constructors alone write it): a humanoid that became a bear can take a
/// humanoid's row again, which a bear's mask would refuse.
#[test]
fn set_appearance_type_0x00674c80_tests_against_the_first_models_kinds() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    set_appearance_type(&mut w, c, APR_BEAR, 0);
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 0);
    assert_eq!(row_of(&w, c), APR_OTHER_HUMANOID);
}

/// 0x00674DEB: a creature whose first row has no kind has no animation base, so no test: any row is taken.
#[test]
fn set_appearance_type_0x00674c80_a_creature_with_no_base_takes_any_row() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, 0);
    set_appearance_type(&mut w, c, APR_UNFIT, 0);
    assert_eq!(row_of(&w, c), APR_UNFIT);
}

/// A row taken goes through SetAppearance (0x006C1400 at 0x00674E1B), which files the creature under LOD class 1; -1
/// with the original already the row is no 0xFFFF row (0x00674D57), so it reaches SetAppearance too, unchanged.
#[test]
fn set_appearance_type_0x00674c80_a_taken_row_and_minus_one_call_set_appearance() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_HUMANOID);
    w.model_state_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    set_appearance_type(&mut w, c, APR_OTHER_HUMANOID, 0);
    assert_eq!(
        w.model_state(c).unwrap().lod_class,
        crate::rendering::model_lod_level::LOD_CLASS_LEFT
    );
    set_appearance_type(&mut w, c, -1, 0);
    w.model_state_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
    set_appearance_type(&mut w, c, -1, 0);
    assert_eq!(row_of(&w, c), APR_HUMANOID);
    assert_eq!(
        w.model_state(c).unwrap().lod_class,
        crate::rendering::model_lod_level::LOD_CLASS_LEFT
    );
}

/// `CCCreature::Load` (0x006ABDC0) reads the template (`ReadFields` 0x006C06F0, `CreateAnimBase` at 0x006C0738) before
/// laying a save's record over it: a creature saved in a shape (the bear's row, its own humanoid row as the original)
/// keeps the humanoid base its template made, so `SetAppearanceType(-1)` gives its own row back; a base made from the
/// saved shape's row would refuse it (0x00674DF6), the shape kept for good.
#[test]
fn a_creature_loaded_in_a_shape_takes_its_own_row_back_from_its_templates_base() {
    let loaded = |template_base: bool| {
        let mut w = World::default();
        let c = creature_of_row(&mut w, APR_HUMANOID);
        if template_base {
            crate::world::creature::appearance::create_anim_base(&mut w, c, APR_HUMANOID);
        }
        // The save's record over the template: its shape's row, its own row the original.
        w.model_state_mut(c).unwrap().appearance = APR_BEAR;
        w.creature_mut(c).unwrap().original_appearance = Some(APR_OTHER_HUMANOID);
        set_appearance_type(&mut w, c, -1, 0);
        row_of(&w, c)
    };
    assert_eq!(
        loaded(true),
        APR_OTHER_HUMANOID,
        "the template's base takes the original back"
    );
    assert_eq!(loaded(false), APR_BEAR, "a base first met in the shape refuses it");
}

/// Each load makes a new base (`CreateAnimBase` 0x006C0738): what an earlier one left is replaced by the template's.
#[test]
fn create_anim_base_replaces_an_earlier_base() {
    let mut w = World::default();
    let c = creature_of_row(&mut w, APR_BEAR);
    set_appearance_type(&mut w, c, APR_BEAR, 0);
    crate::world::creature::appearance::create_anim_base(&mut w, c, APR_HUMANOID);
    assert_eq!(w.creature_data(c).first_appearance, Some(APR_HUMANOID));
}
