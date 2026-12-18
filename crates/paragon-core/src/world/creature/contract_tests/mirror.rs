//! The creature's requirements: the interface's mirror of its properties (`CCreatureAttribute`, four floats a property,
//! refreshed by `CCCreatureStats::RefreshCreatureAttributes`).

use super::*;
use crate::world::properties::{CreatureAttribute, refresh_creature_attribute};

const DERIVED: i32 = 40;
const HEROIC_DEPLETABLE: i32 = 1006;
const PARTY_WIDE: i32 = 2003;

/// A case of the mirror: the property, the fields its element holds.
struct Mirrored {
    name: &'static str,
    id: i32,
    fields: CreatureAttribute,
}

fn mirrored(name: &'static str, id: i32, fields: CreatureAttribute) -> Mirrored {
    Mirrored { name, id, fields }
}

/// When the interface refreshes a creature's attributes, the properties shall immediately give each property's mirror
/// the fields its class and its set keep. [`RefreshCreatureAttributes` 0x0071E300: 0x0071E409, 0x0071E509, 0x0071E581,
/// 0x0071E6B9, 0x0071E891; `CCreatureAttribute` 0x006A96C0]
#[test]
fn the_interfaces_mirror_holds_the_fields_a_propertys_class_keeps() {
    let mirror = |base, current, total, modifier| CreatureAttribute {
        base,
        current,
        total,
        modifier,
    };
    #[rustfmt::skip]
    let cases = [
        mirrored("a depletable: current, total, modifier", HEALTH, mirror(0.0, 5.0, 23.0, 3.0)),
        mirrored("an attribute: base, total, modifier; no current", STR, mirror(20.0, 0.0, 23.0, 3.0)),
        mirrored("a simple property: its total", SIMPLE_LINKED, mirror(0.0, 0.0, 20.0, 0.0)),
        mirrored("a derived property: its total, its share alone", DERIVED, mirror(0.0, 0.0, 0.0, 0.0)),
        mirrored("an id with no property: a total of 0", NO_ROW, mirror(0.0, 0.0, 0.0, 0.0)),
        mirrored("a heroic depletable: base and total", HEROIC_DEPLETABLE, mirror(20.0, 0.0, 23.0, 0.0)),
        mirrored("a party-wide property: base and total", PARTY_WIDE, mirror(7.0, 0.0, 7.0, 0.0)),
    ];
    let (mut w, area) = world_with(&[
        (DERIVED, Some(row(Kind::Derived, 0.0, 100.0, 0))),
        (HEROIC_DEPLETABLE, Some(row(Kind::Depletable, 0.0, 100.0, 0))),
        (PARTY_WIDE, Some(row(Kind::Simple, 0.0, 100.0, 0))),
    ]);
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    let other = template_creature(&mut w, area, 0, Vec3::ZERO);
    // RefreshCreatureAttributes (0x0071E300) visits heroic and party-wide stats only with CreatureAbilities.
    for it in [c, other] {
        crate::gui::quickbar::ensure_party_data(&mut w, it);
    }
    for p in [STR, HEALTH, SIMPLE_LINKED, DERIVED, HEROIC_DEPLETABLE] {
        set(&mut w, c, p, BASE, 20.0);
        set(&mut w, c, p, MODIFIER, 3.0);
        set(&mut w, c, p, CURRENT, 5.0);
    }
    set(&mut w, c, PARTY_WIDE, BASE, 7.0);
    for case in cases {
        assert_eq!(refresh_creature_attribute(&w, c, case.id), case.fields, "{}", case.name);
    }
    assert_eq!(
        refresh_creature_attribute(&w, other, PARTY_WIDE),
        mirror(7.0, 0.0, 7.0, 0.0),
        "the party-wide set in another member's mirror"
    );
}

#[test]
fn the_party_mirror_keeps_both_bars_when_the_table_lacks_mana() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "member", "", OBJECT_INVALID, Vec3::ZERO);
    w.set_property_rows(Rows::from([(HEALTH, row(Kind::Depletable, 0.0, 100.0, 0))]));
    let bars = crate::world::properties::creature_attributes(&w, c)
        .unwrap()
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    assert!(bars.contains(&HEALTH) && bars.contains(&MANA));
}
