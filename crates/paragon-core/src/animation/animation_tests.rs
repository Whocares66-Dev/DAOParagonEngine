//! Contracts of what a creature's animation reads of its killer and its state rows, through core's public API (the
//! exe's address in each name): `AnimationStepLength` 0x006957A0, `GetDeathblowAttackAnimationId` 0x006A9140 and
//! `SkipToStateLoop` 0x00696060.

use crate::animation::{
    StepRows, animation_step_length, event_time_ms, get_deathblow_attack_animation_id, get_killer_death_animation,
};
use crate::game::combat::combat_data::WeaponSet;
use crate::game::effects::EffectData;
use crate::game::effects::death::killer_rows;
use crate::math::Vec3;
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// anim_base's columns the play reads, by row: Type, Replacement, TransitionTo.
fn anim_base(rows: Vec<(i32, i32, i32, i32)>) -> crate::test_support::TableRows {
    rows.into_iter().fold(
        crate::test_support::TableRows::default(),
        |t, (row, kind, replacement, to)| {
            t.int(crate::test_support::ANY, "Type", row, kind)
                .int(crate::test_support::ANY, "Replacement", row, replacement)
                .int(crate::test_support::ANY, "TransitionTo", row, to)
        },
    )
}

/// The clips' lengths in the step-length test, in ms.
fn length_of(r: i32) -> i32 {
    match r {
        10 => 1000,
        0x152 => 700,
        0x16D => 900,
        11 => 300,
        _ => 0,
    }
}

/// A creature with a death effect made by `killer`, and the weapon-set record each of the two holds.
fn victim_and_killer(w: &mut World, area: u32, victim_record: i32, killer_record: i32) -> (u32, u32) {
    let victim = creature(w, area, 0, Vec3::ZERO);
    let killer = creature(w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    w.creature_data_mut(victim)
        .combat
        .set_weapon_set(WeaponSet::of_id(victim_record));
    w.creature_data_mut(killer)
        .combat
        .set_weapon_set(WeaponSet::of_id(killer_record));
    *w.effects_mut(victim).unwrap() = vec![EffectData {
        kind: 7,
        creator: killer,
        ..EffectData::default()
    }]
    .into();
    (victim, killer)
}

/// 0x006957EC and 0x006957FA (`AnimationStepLength`): a row whose clip has event 0x1F is its own length and the
/// length of the deathblow attack row of its creature's weapon set (0x150 one weapon, 0x151 two-handed, 0x152
/// dual); event 0x20 its own and the death row of its killer's (0x16C, 0x16D, 0x16E); neither, the sum along
/// TransitionTo. 0x006957AC is the base missing (the host's: no step), 0x006957C5 a looping row's own length,
/// 0x006957DE no node: the sum, 0x00695826 and 0x0069582B the sum's end.
#[test]
fn animation_step_length_adds_the_deathblow_rows_of_the_event_branch() {
    let (mut w, area) = world();
    let (victim, _) = victim_and_killer(&mut w, area, 3, 2);
    let rows = killer_rows(&w, victim);
    // 0x0069584F, 0x00695888: the victim's own record 3 (dual) gives 0x152, its killer's 2 (two-handed) 0x16D.
    assert_eq!(rows, Some((0x152, 0x16D)));
    let event_1f = |r: i32, id: i32| (r == 10 && id == 0x1f).then_some(400);
    let event_20 = |r: i32, id: i32| (r == 10 && id == 0x20).then_some(400);
    let no_event = |_: i32, _: i32| None;
    let with_event = |event: &'static dyn Fn(i32, i32) -> Option<i32>| StepRows {
        length_ms: &length_of,
        has_node: &|r| r == 10,
        loops: &|r| r == 12,
        transition_to: &|r| if r == 10 { 11 } else { 12 },
        event_ms: event,
        killer: rows,
    };
    let (event_1f, event_20, no_event): (&'static _, &'static _, &'static _) = (
        Box::leak(Box::new(event_1f)),
        Box::leak(Box::new(event_20)),
        Box::leak(Box::new(no_event)),
    );
    assert_eq!(animation_step_length(&with_event(event_1f), 10), 1700);
    assert_eq!(animation_step_length(&with_event(event_20), 10), 1900);
    // No such event: the row's length and what TransitionTo runs on into up to the loop.
    assert_eq!(animation_step_length(&with_event(no_event), 10), 1300);
    // A looping row is its own length whatever its events say.
    let looping = StepRows {
        loops: &|r| r == 10,
        ..with_event(event_1f)
    };
    assert_eq!(animation_step_length(&looping, 10), 1000);
    // No node for the row: the sum, the events not asked.
    let no_node = StepRows {
        has_node: &|_| false,
        ..with_event(event_1f)
    };
    assert_eq!(animation_step_length(&no_node, 10), 1300);
    // No creature to ask (0x0069584F, 0x00695888 taken): the row's own length.
    let none = StepRows {
        killer: None,
        ..with_event(event_1f)
    };
    assert_eq!(animation_step_length(&none, 10), 1000);
}

/// 0x006957EC: an object that is no creature has no killer rows, and a creature killed by none adds the row 0.
#[test]
fn animation_step_length_killer_rows_follow_the_death_effect() {
    let (mut w, area) = world();
    let (victim, killer) = victim_and_killer(&mut w, area, 0, 1);
    assert_eq!(killer_rows(&w, victim), Some((0x150, 0x16C)));
    w.creature_data_mut(killer).combat.set_weapon_set(WeaponSet::of_id(-1));
    assert_eq!(killer_rows(&w, victim), Some((0x150, 0)));
    // 0x006BF931: no invalid-word filter, so an invalid death effect's creator still gives the row.
    w.creature_data_mut(killer).combat.set_weapon_set(WeaponSet::of_id(1));
    for e in w.effects_mut(victim).unwrap().iter_mut() {
        e.invalid = true;
    }
    assert_eq!(killer_rows(&w, victim), Some((0x150, 0x16C)));
    w.effects_mut(victim).unwrap().clear();
    assert_eq!(killer_rows(&w, victim), Some((0x150, 0)));
    let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
    assert_eq!(killer_rows(&w, door), None);
    // GetEventTimeMs 0x00A38780: the first event of the id, in whole milliseconds.
    assert_eq!(event_time_ms([(5, 0.1), (31, 1.2349), (31, 2.0)], 31), Some(1234));
    assert_eq!(event_time_ms([(5, 0.1)], 31), None);
}

/// `CCCreature::GetDeathblowAttackAnimationId` (0x006A9140): one weapon, with a shield (id 1) or without (id 0), is
/// the deathblow attack row 0x150 (0x006A916B and 0x006A9173 to 0x006A9193), two-handed (id 2) 0x151 (0x006A917D),
/// dual (id 3) 0x152 (0x006A918C); any other record, none (-1) too, 0 (0x006A915A).
/// `CCCreature::GetKillerDeathAnimation` (0x006BF8A0) gives a killer with those records 0x16C (0x006BF98C to
/// 0x006BF99A and 0x006BF9BA), 0x16D (0x006BF99C to 0x006BF9A4) and 0x16E (0x006BF9AB to 0x006BF9B3), and with any
/// other or none 0, not 0x1C past it (0x006BF8D2 and 0x006BF9B1).
#[test]
fn get_deathblow_attack_animation_id_0x006a9140_and_get_killer_death_animation_0x006bf8a0() {
    for (id, attack, death) in [
        (0, 0x150, 0x16C),
        (1, 0x150, 0x16C),
        (2, 0x151, 0x16D),
        (3, 0x152, 0x16E),
        (-1, 0, 0),
        (4, 0, 0),
    ] {
        assert_eq!(get_deathblow_attack_animation_id(WeaponSet::of_id(id)), attack, "{id}");
        assert_eq!(get_killer_death_animation(WeaponSet::of_id(id)), death, "{id}");
    }
}

/// `AnimationStepLength` (0x006957EC) reads the creature's own record for its deathblow row and its killer's for
/// the death row: a creature made with no record adds the row 0 as its own deathblow row, and a killer with no
/// record gives 0 too.
#[test]
fn killer_rows_read_the_creatures_own_record_and_its_killers() {
    let (mut w, area) = world();
    let (victim, killer) = victim_and_killer(&mut w, area, 2, 3);
    assert_eq!(killer_rows(&w, victim), Some((0x151, 0x16E)));
    assert_eq!(killer_rows(&w, killer).map(|r| r.0), Some(0x152));
    w.creature_data_mut(victim).combat.set_weapon_set(WeaponSet::None);
    assert_eq!(killer_rows(&w, victim), Some((0, 0x16E)));
    w.creature_data_mut(killer).combat.set_weapon_set(WeaponSet::None);
    assert_eq!(killer_rows(&w, victim), Some((0, 0)));
}

/// 0x006BF900 to 0x006BF965: the killer is the creator of the first death effect (type 7) the creature holds. An
/// effect of another type ahead of it is passed over (the TypeIs(7) matcher), and the record is the first collected
/// one's creator (`*local_78`, 0x006BF963), so a later death effect's creator gives nothing.
#[test]
fn get_killer_death_animation_reads_the_first_death_effects_creator() {
    let (mut w, area) = world();
    let (victim, killer) = victim_and_killer(&mut w, area, 0, 3);
    let other = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
    w.creature_data_mut(other).combat.set_weapon_set(WeaponSet::of_id(2));
    let effects = w.effects_mut(victim).unwrap();
    effects.insert(
        0,
        EffectData {
            kind: 8,
            creator: other,
            ..EffectData::default()
        },
    );
    effects.push(EffectData {
        kind: 7,
        creator: other,
        ..EffectData::default()
    });
    // The killer's record 3, not the victim's 0 (0x16C) nor the other creature's 2 (0x16D).
    assert_eq!(killer_rows(&w, victim).map(|r| r.1), Some(0x16E));
    assert_eq!(killer_rows(&w, killer).map(|r| r.0), Some(0x152));
}

/// 0x006BF94D, 0x006BF958: no death effect gives 0; 0x006BF976: a first death effect whose creator is no creature
/// (`GetCreatureById` 0x005D58C0 answers none) gives 0, and the later death effect from a creature is not tried.
#[test]
fn get_killer_death_animation_without_a_creature_killer_is_0() {
    let (mut w, area) = world();
    let (victim, killer) = victim_and_killer(&mut w, area, 0, 2);
    let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
    let effects = w.effects_mut(victim).unwrap();
    effects.insert(
        0,
        EffectData {
            kind: 7,
            creator: door,
            ..EffectData::default()
        },
    );
    assert_eq!(killer_rows(&w, victim), Some((0x150, 0)));
    // Only effects of other types: none is a death effect.
    *w.effects_mut(victim).unwrap() = vec![EffectData {
        kind: 8,
        creator: killer,
        ..EffectData::default()
    }]
    .into();
    assert_eq!(killer_rows(&w, victim), Some((0x150, 0)));
}

/// `CCCreature::SkipToStateLoop` (0x00696060): a row with no State is -1 (`GetAnimState`), so two such rows share a
/// non-zero state (0x00696080, 0x00696084) and a one-shot effect row goes on along TransitionTo to its loop.
#[test]
fn skip_to_state_loop_0x00696060_takes_a_missing_state_as_minus_one() {
    use crate::animation::rows::get_anim_state;
    use crate::animation::{StateRows, skip_to_state_loop};
    let data = anim_base(vec![(10, 0, 0, 12), (12, 0, 0, 12), (20, 0, 0, 12)]);
    assert_eq!(get_anim_state(&data, 10), -1);
    let rows = StateRows {
        state: &|r| get_anim_state(&data, r),
        loops: &|r| r == 12,
        transition_to: &|r| data.m2da_int(0, "TransitionTo", r, "").unwrap_or(0),
    };
    assert_eq!(skip_to_state_loop(&rows, 20, 10), 12);
}

/// AnimationStepLength 0x006957A0 tests the integer returned by GetEventTimeMs 0x00A38780 against -1.
#[test]
fn geometry_proof_minus_one_ms_does_not_select_a_deathblow() {
    let rows = StepRows {
        length_ms: &length_of,
        has_node: &|_| true,
        loops: &|r| r == 12,
        transition_to: &|r| r + 1,
        event_ms: &|_, id| event_time_ms([(0x1f, -0.0015)], id as u32),
        killer: Some((0x152, 0x16d)),
    };
    assert_eq!(animation_step_length(&rows, 10), 1000 + 300);
}
