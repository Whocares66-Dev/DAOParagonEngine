//! The creature's requirements: its gender as a script sets it (`SetCreatureGender` 0x0065A470): the byte stored
//! (`CAppearance::SetGender` 0x00747B50), the model rebuilt, and the talk tables the party's leader orders
//! (`CCCreature::SetGender` 0x006A68C0).

use super::*;
use crate::gui::portrait::GENDER_FEMALE;
use crate::rendering::model_lod_level::{LOD_CLASS_LEFT, LOD_CLASS_PARTY};
use crate::scripting::commands::names::{GET_CREATURE_GENDER, SET_CREATURE_GENDER, SET_PARTY_LEADER};

/// SetCreatureGender of `o` to `v`, run by the hero: what it left on the stack.
fn set_gender(w: &mut World, o: u32, v: i32) -> Vec<Value> {
    let hero = w.hero();
    call(w, hero, SET_CREATURE_GENDER, &[O(o), I(v)])
}

/// When a script sets a creature's gender to a value not its own, the creature shall immediately store the value's low
/// byte where it is 1 to 3 and 1 for any other, which GetCreatureGender answers, pushing nothing. [SetCreatureGender
/// 0x0065A470: 0x0065A50B, the return at 0x0065A573; CAppearance::SetGender 0x00747B50: 0x00747B56, 0x00747B59,
/// 0x00747B64]
#[test]
fn a_gender_is_stored_as_its_low_byte_held_to_1_to_3() {
    struct Case {
        name: &'static str,
        value: i32,
        stored: i32,
    }
    let case = |name, value, stored| Case { name, value, stored };
    let cases = [
        case("2 kept", 2, 2),
        case("3 kept", 3, 3),
        case("0 wraps under the subtract: 1", 0, 1),
        case("4 is 1", 4, 1),
        case("128 is 1", 128, 1),
        case("255 is 1", 255, 1),
        case("0x102's low byte 2", 0x102, 2),
        case("0x104's low byte 4 is 1", 0x104, 1),
        case("-1's low byte 255 is 1", -1, 1),
        case("-253's low byte 3", -253, 3),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        // A template's gender 1, so that every value asked differs from the one held and is stored.
        template_field(&mut w, it, "creature.identity.gender", 1);
        assert!(set_gender(&mut w, it, c.value).is_empty(), "{}: nothing pushed", c.name);
        assert_eq!(int(&mut w, it, GET_CREATURE_GENDER, &[O(it)]), c.stored, "{}", c.name);
    }
}

/// When a creature is made and no template or script has given its gender, the creature shall hold the appearance
/// constructor's 0, which GetCreatureGender answers, and a script's 1 shall then be a new gender that rebuilds its
/// model. [CAppearance::CAppearance 0x0074A440: 0x0074A46B, 0x0074A497; GETCREATUREGENDER 0x0065A400: the byte of
/// appearance +0x7B0 at +0x50; SetCreatureGender 0x0065A470: the raw compare 0x0065A50B]
#[test]
fn a_creature_given_no_gender_holds_the_constructors_0() {
    let (mut w, area) = world();
    let it = creature(&mut w, area, 0, Vec3::ZERO);
    assert_eq!(int(&mut w, it, GET_CREATURE_GENDER, &[O(it)]), 0);
    drawn_at_lod(&mut w, it, LOD_CLASS_PARTY);
    set_gender(&mut w, it, 1);
    assert_eq!(w.model_state(it).unwrap().lod_class, LOD_CLASS_LEFT);
    assert_eq!(int(&mut w, it, GET_CREATURE_GENDER, &[O(it)]), 1);
}

/// When a script sets a creature's gender, the creature shall immediately rebuild its model for the host only for a
/// value not the one held, letting its stuck projectiles go only where the stored gender changed. [SetCreatureGender
/// 0x0065A470: the raw compare 0x0065A50B, SetAppearance 0x006C1400 at 0x0065A562: 0x006C1472, 0x006C147D, the LOD
/// class filed 0x006C1551, the projectiles 0x006C15AA]
#[test]
fn a_new_gender_rebuilds_the_model() {
    struct Case {
        name: &'static str,
        held: i32,
        value: i32,
        rebuilt: bool,
        let_go: bool,
    }
    let case = |name, held, value, rebuilt, let_go| Case {
        name,
        held,
        value,
        rebuilt,
        let_go,
    };
    let cases = [
        case("the gender held: nothing", GENDER_FEMALE, GENDER_FEMALE, false, false),
        case("another gender: a changed model", 1, 2, true, true),
        case("9, held to 1 as held: an unchanged model", 1, 9, true, false),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        template_field(&mut w, it, "creature.identity.gender", c.held);
        drawn_at_lod(&mut w, it, LOD_CLASS_PARTY);
        set_gender(&mut w, it, c.value);
        let rebuilt = w.model_state(it).unwrap().lod_class == LOD_CLASS_LEFT;
        assert_eq!(rebuilt, c.rebuilt, "{}", c.name);
        assert_eq!(
            crate::game::items::equipment::stuck_removals_told(&w).contains(&it),
            c.let_go,
            "{}",
            c.name
        );
    }
}

/// When a script sets the party leader's gender to a new value, the creature shall immediately order the talk tables by
/// it, female for 2; a creature not the leader leaves them as they were. [CCCreature::SetGender 0x006A68C0 at
/// 0x0065A56E: the leader's test 0x006A68F2, 0x006A68F5; CMP 2 at 0x006A68FD; CTlkTable::SetGender 0x006A6904,
/// 0x006A691A]
#[test]
fn the_leaders_gender_orders_the_talk_tables() {
    /// Who a call is on: the hero, the leader at first, or another creature.
    #[derive(Clone, Copy)]
    enum Who {
        Hero,
        Other,
    }
    struct Case {
        name: &'static str,
        leader: Who,
        on: Who,
        value: i32,
        /// The talk tables after the call: female or not, or `None` as they were before it.
        female: Option<bool>,
    }
    let case = |name, leader, on, value, female| Case {
        name,
        leader,
        on,
        value,
        female,
    };
    let cases = [
        case("not the leader: untouched", Who::Hero, Who::Other, GENDER_FEMALE, None),
        case(
            "the leader made female",
            Who::Hero,
            Who::Hero,
            GENDER_FEMALE,
            Some(true),
        ),
        case("another leader made male", Who::Other, Who::Other, 3, Some(false)),
        case("the hero, no longer the leader", Who::Other, Who::Hero, 3, None),
    ];
    for c in cases {
        let (mut w, area) = world();
        let hero = w.hero();
        let other = creature(&mut w, area, 0, Vec3::ZERO);
        let id = |who| match who {
            Who::Hero => hero,
            Who::Other => other,
        };
        if let Who::Other = c.leader {
            template_field(&mut w, other, "creature.identity.gender", GENDER_FEMALE);
            joins_party(&mut w, other);
            call(&mut w, hero, SET_PARTY_LEADER, &[O(other)]);
        }
        let before = w.party_state().talk_female;
        w.forget_told::<crate::game::party::TalkGender>();
        set_gender(&mut w, id(c.on), c.value);
        assert_eq!(w.party_state().talk_female, c.female.or(before), "{}", c.name);
        assert_eq!(
            w.told::<crate::game::party::TalkGender>(),
            c.female
                .into_iter()
                .map(crate::game::party::TalkGender)
                .collect::<Vec<_>>(),
            "{}",
            c.name
        );
    }
}

/// When a script changes the gender of a creature whose appearance has been sized, the creature shall keep the height
/// the sizing stored from the old gender's column.
/// [SetCreatureGender 0x0065A470: `CopyFrom` 0x0074A610 ends with `SetHeight` of the source's, `SetGender` 0x00747B50
/// sizes nothing; `CAppearance::SizeFromAprBase` 0x00748A40 reads the gender at its call, 0x00748A7C;
/// `CCCreature::GetHeight` 0x006A1A30]
#[test]
fn a_new_gender_keeps_the_height_the_appearance_was_sized_with() {
    /// Fixture: an apr_base row of the elves' heights, a man's 1.60 and a woman's 1.55.
    const ROW: i32 = 1;
    const MAN: f32 = 1.6;
    const WOMAN: f32 = 1.55;
    let rows = crate::test_support::TableRows::default()
        .float(crate::tables::apr_base::ID, "Height", ROW, MAN)
        .float(crate::tables::apr_base::ID, "Height_F", ROW, WOMAN);
    let (mut w, area) = world();
    let sized = creature(&mut w, area, 0, Vec3::ZERO);
    template_field(&mut w, sized, "creature.identity.gender", 1);
    of_appearance(&mut w, sized, ROW);
    crate::world::creature::appearance::size_from_apr_base(&mut w, &rows, sized);
    set_gender(&mut w, sized, GENDER_FEMALE);
    assert_eq!(
        crate::world::objects::get_height(&w, &rows, sized, true),
        MAN,
        "the man's height kept"
    );
}

/// InitMembers (0x006B4070) creates a CAppearance with height 0 (0x0074A440). CopyFrom (0x0074A610)
/// restores the source height even after SizeFromAprBase. GetHeight(false) reads the stored height (0x006A1A30).
#[test]
fn a_new_gender_keeps_an_unsized_appearances_zero_height() {
    let rows = crate::test_support::TableRows::default().float(crate::tables::apr_base::ID, "Height_F", 0, 1.55);
    let (mut w, area) = world();
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    set_gender(&mut w, c, GENDER_FEMALE);
    assert_eq!(crate::world::objects::get_height(&w, &rows, c, false), 0.0);
}

/// If SetCreatureGender names an object that is no creature, or no object, then the creature shall never store a
/// gender, rebuild a model or order the talk tables. [SetCreatureGender 0x0065A470: the JZ at 0x0065A4E8, the cast
/// (slot 0x10) and the JZ at 0x0065A4FB]
#[test]
fn a_gender_of_no_creature_changes_nothing() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, Vec3::ZERO);
    for o in [p, OBJECT_INVALID] {
        assert!(set_gender(&mut w, o, GENDER_FEMALE).is_empty());
        let hero = w.hero();
        assert_eq!(int(&mut w, hero, GET_CREATURE_GENDER, &[O(o)]), -1);
    }
    assert!(crate::game::items::equipment::stuck_removals_told(&w).is_empty());
    assert_eq!(w.party_state().talk_female, None);
}
