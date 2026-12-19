//! The creature's requirements: its properties as a script reads and writes them (`CreatureProperties` and the four
//! classes of `CreatureProperty`: a total read, a base, modifier or current written, an id routed to the creature's
//! own, heroic or the one party-wide set).

use super::*;
use crate::scripting::commands::names::GET_CREATURE_PROPERTY_TYPE;
use Kind::{Attribute as A, Depletable as D, Derived as V, Simple as S};
use Write::{Add, Set};

/// The property a table's case is about, in the rows [`world_with`] is given.
const SUBJECT: i32 = 51;
/// A heroic simple property, attribute and depletable, and two party-wide simple ones.
const HEROIC_SIMPLE: i32 = 1005;
const HEROIC_ATTRIBUTE: i32 = 1003;
const HEROIC_DEPLETABLE: i32 = 1006;
const PARTY_WIDE: i32 = 2003;
const PARTY_NARROW: i32 = 2001;
/// A derived property.
const DERIVED: i32 = 40;
/// A row's limits from 0 to 1000, the most a case needs.
const WIDE: (f32, f32) = (0.0, 1000.0);

/// A case of a total read: the subject's row, the six attributes' bases, its base and modifier, the total read.
struct Total {
    name: &'static str,
    kind: Kind,
    limits: (f32, f32),
    link: i32,
    attributes: f32,
    written: (f32, f32),
    total: f32,
}

fn total(
    name: &'static str,
    kind: Kind,
    limits: (f32, f32),
    link: i32,
    attributes: f32,
    written: (f32, f32),
    total: f32,
) -> Total {
    Total {
        name,
        kind,
        limits,
        link,
        attributes,
        written,
        total,
    }
}

/// When a script reads a property's TOTAL, the properties shall immediately answer its base, its modifier (none for a
/// simple one) and its engine link's share, the sum held between the row's limits. [`CreatureProperties::GetTotal`
/// 0x006435C0, `CreaturePropertyAttribute::GetTotal` 0x0079C760, `CreaturePropertySimple::GetTotal` 0x0079C6D0,
/// `CreaturePropertyDerived::GetTotal` 0x0079C970, `Math::Clamp` 0x0079C2D0]
#[test]
fn a_total_is_its_parts_held_between_the_rows_limits() {
    #[rustfmt::skip]
    let cases = [
        total("an attribute: its base and modifier", A, WIDE, 0, 0.0, (10.0, 5.0), 15.0),
        total("an attribute within its limits", A, (2.0, 9.0), 0, 0.0, (4.0, 3.0), 7.0),
        total("an attribute held at the max", A, (2.0, 9.0), 0, 0.0, (8.0, 5.0), 9.0),
        total("a negative modifier lowers it", A, (2.0, 9.0), 0, 0.0, (6.0, -3.0), 3.0),
        total("a negative modifier stops at the min", A, (2.0, 9.0), 0, 0.0, (1.0, -5.0), 2.0),
        total("limits the wrong way round: the max, from below", A, (10.0, 5.0), 0, 0.0, (3.0, -10.0), 5.0),
        total("limits the wrong way round: the max, from above", A, (10.0, 5.0), 0, 0.0, (20.0, 5.0), 5.0),
        total("an attribute adds its link's share", A, WIDE, 6, 14.0, (5.0, 3.0), 28.0),
        // Base, share (2.5), then modifier, each addition at 24 bits (0x00865D67).
        total("an attribute adds the share before its modifier", A, WIDE, 6, 10.5, (0.1, 0.1), 2.699_999_8),
        total("the share is clamped with the sum", A, (0.0, 8.0), 8, 14.0, (3.0, 2.0), 8.0),
        total("the share joins the sum within the limits", A, (-1000.0, 1000.0), 8, 14.0, (3.0, 2.0), 11.0),
        total("a simple property: its base, no modifier", S, WIDE, 0, 0.0, (5.0, 10.0), 5.0),
        total("a simple property adds its link's share", S, WIDE, 6, 14.0, (5.0, 10.0), 25.0),
        total("a simple property held at the max", S, (2.0, 9.0), 0, 0.0, (50.0, 0.0), 9.0),
        total("a simple property held at the min", S, (2.0, 9.0), 0, 0.0, (-50.0, 0.0), 2.0),
        total("a simple property, limits the wrong way round", S, (10.0, 5.0), 0, 0.0, (7.0, 0.0), 5.0),
        total("a NaN sum answers the min", S, (2.0, 9.0), 0, 0.0, (f32::NAN, 0.0), 2.0),
        total("a depletable: base, modifier and share", D, (1.0, 30.0), 6, 14.0, (5.0, 3.0), 28.0),
        total("a depletable held at the max", D, (1.0, 30.0), 6, 14.0, (5.0, 10.0), 30.0),
        total("a derived property: its share alone", V, (0.0, 100.0), 0, 0.0, (20.0, 3.0), 0.0),
    ];
    for case in cases {
        let (min, max) = case.limits;
        let (mut w, area) = world_with(&[(SUBJECT, Some(row(case.kind, min, max, case.link)))]);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        attributes(&mut w, c, case.attributes);
        set(&mut w, c, SUBJECT, BASE, case.written.0);
        set(&mut w, c, SUBJECT, MODIFIER, case.written.1);
        assert_eq!(get(&mut w, c, SUBJECT, TOTAL), case.total, "{}", case.name);
    }
}

/// A case of a base and modifier read: the subject's row, the six attributes, the base and modifier a script writes
/// (none: never written), the base and modifier read.
struct Stored {
    name: &'static str,
    kind: Kind,
    limits: (f32, f32),
    link: i32,
    attributes: f32,
    written: (Option<f32>, Option<f32>),
    read: (f32, f32),
}

fn stored(
    name: &'static str,
    kind: Kind,
    limits: (f32, f32),
    link: i32,
    attributes: f32,
    written: (Option<f32>, Option<f32>),
    read: (f32, f32),
) -> Stored {
    Stored {
        name,
        kind,
        limits,
        link,
        attributes,
        written,
        read,
    }
}

/// When a script reads a property's BASE or MODIFIER, the properties shall immediately answer the value stored, not
/// clamped and with no share; one never written answers its default. [`CreatureProperties::GetBase` 0x006436B0,
/// `GetModifier` 0x00643890, `CreaturePropertySimple::GetBase` 0x00795A10, `CreaturePropertyAttribute::GetModifier`
/// 0x00795A20, `ResetToDefaults` 0x00795C10]
#[test]
fn a_base_or_modifier_reads_as_stored() {
    let n = None;
    #[rustfmt::skip]
    let cases = [
        stored("an attribute past its max", A, WIDE, 0, 0.0, (Some(1500.0), Some(2000.0)), (1500.0, 2000.0)),
        stored("an attribute below its min", A, WIDE, 0, 0.0, (Some(-5.0), Some(-50.0)), (-5.0, -50.0)),
        stored("an attribute's base, no share in it", A, WIDE, 6, 14.0, (Some(5.0), Some(3.0)), (5.0, 3.0)),
        stored("a depletable's, no share or current in them", D, WIDE, 6, 14.0, (Some(20.0), Some(5.0)), (20.0, 5.0)),
        stored("a simple property: no modifier", S, (0.0, 99.0), 0, 0.0, (Some(150.0), Some(7.0)), (150.0, 0.0)),
        stored("a modifier never written is 0", A, WIDE, 0, 0.0, (Some(12.0), n), (12.0, 0.0)),
        stored("a depletable's modifier never written is 0", D, WIDE, 0, 0.0, (Some(12.0), n), (12.0, 0.0)),
        stored("a base never written: a Min above 0", A, (4.0, 10.0), 0, 0.0, (n, n), (4.0, 0.0)),
        stored("a base never written: a Min below 0", A, (-5.0, 10.0), 0, 0.0, (n, n), (0.0, 0.0)),
        stored("a base never written: a Max below the Min", A, (5.0, 3.0), 0, 0.0, (n, n), (3.0, 0.0)),
    ];
    for case in cases {
        let (min, max) = case.limits;
        let (mut w, area) = world_with(&[(SUBJECT, Some(row(case.kind, min, max, case.link)))]);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        attributes(&mut w, c, case.attributes);
        if let Some(base) = case.written.0 {
            set(&mut w, c, SUBJECT, BASE, base);
        }
        if let Some(modifier) = case.written.1 {
            set(&mut w, c, SUBJECT, MODIFIER, modifier);
        }
        let read = (get(&mut w, c, SUBJECT, BASE), get(&mut w, c, SUBJECT, MODIFIER));
        assert_eq!(read, case.read, "{}", case.name);
    }
}

/// A case of a current read: the subject's kind (base 50 of 50), the current a script writes and the one a save holds
/// (none: none), the current read.
struct Current {
    name: &'static str,
    kind: Kind,
    written: Option<f32>,
    loaded: Option<f32>,
    read: f32,
}

fn current(name: &'static str, kind: Kind, written: Option<f32>, loaded: Option<f32>, read: f32) -> Current {
    Current {
        name,
        kind,
        written,
        loaded,
        read,
    }
}

/// When a script reads a property's CURRENT, the properties shall immediately answer a depletable's stored current, not
/// clamped, and -1 for any other kind. [`CreatureProperties::GetCurrent` 0x006437A0, `Stub::GetFloat_0x5C` 0x0054F7B0,
/// `CreatureProperty::GetCurrent` 0x00795940]
#[test]
fn a_current_reads_as_stored_and_minus_1_for_a_property_without_one() {
    #[rustfmt::skip]
    let cases = [
        current("a depletable's current", D, Some(20.0), None, 20.0),
        current("a depletable's current loaded above its total", D, None, Some(80.0), 80.0),
        current("a depletable's current loaded below its min", D, None, Some(-5.0), -5.0),
        current("an attribute", A, None, None, -1.0),
        current("an attribute written a current", A, Some(7.0), None, -1.0),
        current("a simple property written a current", S, Some(7.0), None, -1.0),
        current("a derived property", V, None, None, -1.0),
    ];
    for case in cases {
        let (mut w, area) = world_with(&[(SUBJECT, Some(row(case.kind, 0.0, 50.0, 0)))]);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, c, SUBJECT, BASE, 50.0);
        if let Some(v) = case.written {
            set(&mut w, c, SUBJECT, CURRENT, v);
        }
        if let Some(v) = case.loaded {
            load_current(&mut w, c, SUBJECT, v);
        }
        assert_eq!(get(&mut w, c, SUBJECT, CURRENT), case.read, "{}", case.name);
    }
}

/// A case of an id without a property: the id, and the row taken out of properties.gda for it (none: none).
struct Missing {
    name: &'static str,
    id: i32,
    row_removed: Option<i32>,
}

fn missing(name: &'static str, id: i32, row_removed: Option<i32>) -> Missing {
    Missing { name, id, row_removed }
}

/// If a script names an id the creature holds no property for, then the properties shall immediately answer 0 for every
/// value kind, and keep no write to it. [`CreatureProperties::GetProperty` 0x00642E20, `GetTotal` 0x006435C0 (FLDZ at
/// 0x006436A1), `GetCurrent` 0x006437A0 (0x00643881), `SetBase` 0x0066C870, `SetModifier` 0x0071A620, `AddCurrent`
/// 0x0071A710]
#[test]
fn an_id_without_a_property_reads_0_and_keeps_no_write() {
    #[rustfmt::skip]
    let cases = [
        missing("an own id with no row", NO_ROW, None),
        missing("an own id past the rows", 500, None),
        missing("a heroic id past HeroicStats", HEROIC_SIMPLE + 40, None),
        missing("a party-wide id past HeroicPartyStats", PARTY_WIDE + 40, None),
        missing("a negative id: past every set, compared unsigned", -1, None),
        missing("mana or stamina where the table has no row", MANA, Some(MANA)),
    ];
    for case in cases {
        let heroic = (HEROIC_SIMPLE, Some(row(S, 0.0, 1000.0, 0)));
        let mut changed = vec![heroic, (PARTY_WIDE, Some(row(S, 0.0, 100.0, 0)))];
        changed.extend(case.row_removed.map(|r| (r, None)));
        let (mut w, area) = world_with(&changed);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        for kind in [TOTAL, BASE, CURRENT, MODIFIER] {
            set(&mut w, c, case.id, kind, 7.0);
        }
        for kind in [CURRENT, MODIFIER] {
            update(&mut w, c, case.id, kind, 7.0);
        }
        for kind in [TOTAL, BASE, CURRENT, MODIFIER] {
            assert_eq!(get(&mut w, c, case.id, kind), 0.0, "{}: kind {kind}", case.name);
        }
    }
}

/// A case of a routed id: the writes on the first creature, the kind read, and what the first and a second creature
/// read.
struct Routed {
    name: &'static str,
    id: i32,
    writes: &'static [Write],
    kind: i32,
    read: (f32, f32),
}

fn routed(name: &'static str, id: i32, writes: &'static [Write], kind: i32, read: (f32, f32)) -> Routed {
    Routed {
        name,
        id,
        writes,
        kind,
        read,
    }
}

/// When a script writes an id from 1000 to 1999, the properties shall immediately change the creature's own heroic
/// property at that id less 1000, another creature's left as it was. [`CreatureProperties::SetBase` 0x0066C870
/// (0x0066C8DE), `SetCurrent` 0x0066C960 (0x0066C9B6), `SetModifier` 0x0071A620 (0x0071A676), `AddCurrent` 0x0071A710
/// (0x0071A766), `AddModifier` 0x0071A800 (0x0071A856), `GetTotal` 0x006435C0 (0x00643624)]
#[test]
fn a_heroic_id_is_the_creatures_own() {
    #[rustfmt::skip]
    let cases = [
        routed("a base", HEROIC_SIMPLE, &[Set(BASE, 1500.0)], BASE, (1500.0, 0.0)),
        routed("a base's total, held at the max", HEROIC_SIMPLE, &[Set(BASE, 1500.0)], TOTAL, (1000.0, 0.0)),
        routed("a simple one keeps no modifier", HEROIC_SIMPLE, &[Set(MODIFIER, 5.0)], MODIFIER, (0.0, 0.0)),
        routed("a modifier", HEROIC_ATTRIBUTE, &[Set(MODIFIER, 5.0)], MODIFIER, (5.0, 0.0)),
        routed("an added modifier", HEROIC_ATTRIBUTE, &[Set(MODIFIER, 5.0), Add(MODIFIER, 2.0)], MODIFIER, (7.0, 0.0)),
        routed("an attribute's total", HEROIC_ATTRIBUTE, &[Set(BASE, 10.0), Set(MODIFIER, 3.0)], TOTAL, (13.0, 0.0)),
        routed("a current", HEROIC_DEPLETABLE, &[Set(BASE, 60.0), Set(CURRENT, 30.0)], CURRENT, (30.0, 0.0)),
        routed("an added current", HEROIC_DEPLETABLE, &[Set(BASE, 60.0), Add(CURRENT, 20.0)], CURRENT, (20.0, 0.0)),
    ];
    for case in cases {
        let (mut w, area) = world_with(&[
            (HEROIC_SIMPLE, Some(row(S, 0.0, 1000.0, 0))),
            (HEROIC_ATTRIBUTE, Some(row(A, 0.0, 1000.0, 0))),
            (HEROIC_DEPLETABLE, Some(row(D, 0.0, 100.0, 0))),
        ]);
        let a = template_creature(&mut w, area, 0, Vec3::ZERO);
        let b = template_creature(&mut w, area, 0, Vec3::ZERO);
        crate::gui::quickbar::ensure_party_data(&mut w, a);
        crate::gui::quickbar::ensure_party_data(&mut w, b);
        for &how in case.writes {
            write(&mut w, a, case.id, how);
        }
        let read = (get(&mut w, a, case.id, case.kind), get(&mut w, b, case.id, case.kind));
        assert_eq!(read, case.read, "{}", case.name);
    }

    // A non-party creature never holds or materializes heroic stats, and `delete_heroic` stays deleted.
    let (mut w, area) = world_with(&[
        (HEROIC_SIMPLE, Some(row(S, 5.0, 1000.0, 0))),
        (HEROIC_ATTRIBUTE, Some(row(A, 0.0, 1000.0, 0))),
        (HEROIC_DEPLETABLE, Some(row(D, 0.0, 100.0, 0))),
    ]);
    let npc = template_creature(&mut w, area, 0, Vec3::ZERO);
    for id in [HEROIC_SIMPLE, HEROIC_ATTRIBUTE, HEROIC_DEPLETABLE] {
        write(&mut w, npc, id, Set(BASE, 25.0));
        assert_eq!(get(&mut w, npc, id, BASE), 0.0, "npc heroic {id} base");
        assert_eq!(get(&mut w, npc, id, TOTAL), 0.0, "npc heroic {id} total");
    }
    let npc_attrs: Vec<i32> = crate::world::properties::creature_attributes(&w, npc)
        .unwrap()
        .map(|(id, _)| id)
        .collect();
    assert!(
        npc_attrs.iter().all(|&id| !(1000..2000).contains(&id)),
        "npc creature_attributes omits heroic ids: {npc_attrs:?}"
    );
    crate::gui::quickbar::ensure_party_data(&mut w, npc);
    write(&mut w, npc, HEROIC_ATTRIBUTE, Set(BASE, 12.0));
    assert_eq!(get(&mut w, npc, HEROIC_ATTRIBUTE, BASE), 12.0);
    w.properties_mut(npc).unwrap().delete_heroic();
    write(&mut w, npc, HEROIC_ATTRIBUTE, Set(BASE, 19.0));
    assert_eq!(get(&mut w, npc, HEROIC_ATTRIBUTE, BASE), 0.0);
    assert_eq!(get(&mut w, npc, HEROIC_ATTRIBUTE, TOTAL), 0.0);
}

/// When a script writes an id of 2000 or more, the properties shall immediately set the one party-wide base that every
/// creature reads; a modifier or current written there is kept nowhere. [`SetBase` 0x0066C870 (0x0066C91D),
/// `SetModifier` 0x0071A620 (0x0071A69A), `SetCurrent` 0x0066C960 (0x0066C9F5), `GetModifier` 0x00643890 (0x00643916),
/// `UpdateCreatureProperty` 0x006699C0, the constructors' zeros 0x0079C660]
#[test]
fn a_party_wide_id_is_one_set_for_every_creature() {
    // The second of each case's reads is another creature's, which is what this requirement asks.
    #[rustfmt::skip]
    let cases = [
        routed("a base, read by another creature", PARTY_WIDE, &[Set(BASE, 42.0)], BASE, (42.0, 42.0)),
        routed("a TOTAL writes the base", PARTY_WIDE, &[Set(TOTAL, 12.0)], BASE, (12.0, 12.0)),
        routed("the total within the limits", PARTY_NARROW, &[Set(BASE, 5.0)], TOTAL, (5.0, 5.0)),
        routed("the total held at the max", PARTY_NARROW, &[Set(BASE, 50.0)], TOTAL, (9.0, 9.0)),
        routed("the total held at the min", PARTY_NARROW, &[Set(BASE, -50.0)], TOTAL, (2.0, 2.0)),
        routed("a base never written: the constructor's 0", PARTY_NARROW, &[], BASE, (0.0, 0.0)),
        routed("a modifier: none kept", PARTY_WIDE, &[Set(BASE, 42.0), Set(MODIFIER, 5.0)], MODIFIER, (0.0, 0.0)),
        routed("a modifier leaves the base", PARTY_WIDE, &[Set(BASE, 42.0), Set(MODIFIER, 5.0)], BASE, (42.0, 42.0)),
        routed("a current: none kept", PARTY_WIDE, &[Set(CURRENT, 30.0)], CURRENT, (-1.0, -1.0)),
        routed("an addition changes nothing", PARTY_WIDE, &[Set(BASE, 42.0), Add(MODIFIER, 5.0)], TOTAL, (42.0, 42.0)),
    ];
    for case in cases {
        let (mut w, area) = world_with(&[
            (PARTY_WIDE, Some(row(S, 0.0, 100.0, 0))),
            (PARTY_NARROW, Some(row(S, 2.0, 9.0, 0))),
        ]);
        let a = template_creature(&mut w, area, 0, Vec3::ZERO);
        let b = template_creature(&mut w, area, 0, Vec3::ZERO);
        for &how in case.writes {
            write(&mut w, a, case.id, how);
        }
        let read = (get(&mut w, a, case.id, case.kind), get(&mut w, b, case.id, case.kind));
        assert_eq!(read, case.read, "{}", case.name);
    }
}

/// Modded Attribute and Depletable rows in HeroicPartyStats (ids >= 2000) support SetModifier, AddModifier,
/// SetCurrent, and AddCurrent on the shared party set (`0x0066C960`, `0x0071A620`, `0x0071A710`, `0x0071A800`).
#[test]
fn a_modded_party_wide_attribute_or_depletable_keeps_modifier_and_current() {
    const PARTY_ATTR: i32 = 2004;
    const PARTY_DEPL: i32 = 2005;
    let (mut w, area) = world_with(&[
        (PARTY_ATTR, Some(row(A, 0.0, 100.0, 0))),
        (PARTY_DEPL, Some(row(D, 0.0, 100.0, 0))),
    ]);
    let a = template_creature(&mut w, area, 0, Vec3::ZERO);
    let b = template_creature(&mut w, area, 0, Vec3::ZERO);
    write(&mut w, a, PARTY_ATTR, Set(BASE, 10.0));
    write(&mut w, a, PARTY_ATTR, Set(MODIFIER, 5.0));
    write(&mut w, a, PARTY_ATTR, Add(MODIFIER, 2.0));
    assert_eq!(
        (get(&mut w, a, PARTY_ATTR, MODIFIER), get(&mut w, b, PARTY_ATTR, TOTAL)),
        (7.0, 17.0)
    );
    write(&mut w, a, PARTY_DEPL, Set(BASE, 50.0));
    write(&mut w, a, PARTY_DEPL, Set(CURRENT, 30.0));
    write(&mut w, a, PARTY_DEPL, Add(CURRENT, -10.0));
    assert_eq!(
        (get(&mut w, a, PARTY_DEPL, CURRENT), get(&mut w, b, PARTY_DEPL, CURRENT)),
        (20.0, 20.0)
    );
}

/// Health before a depletable's case: its row's limits, CON (whose share links to it), its base, modifier and current
/// (none: never written) and whether the creature is immortal.
#[derive(Clone, Copy)]
struct Before {
    limits: (f32, f32),
    con: f32,
    base: Option<f32>,
    modifier: Option<f32>,
    current: Option<f32>,
    immortal: bool,
}

/// Health from 0 to 1000 at `base` with `current` stored, of a mortal creature with CON 0.
fn held(base: f32, current: f32) -> Before {
    Before {
        base: Some(base),
        current: Some(current),
        ..unwritten()
    }
}

/// Health from 0 to 1000 never written, of a mortal creature with CON 0.
fn unwritten() -> Before {
    Before {
        limits: WIDE,
        con: 0.0,
        base: None,
        modifier: None,
        current: None,
        immortal: false,
    }
}

impl Before {
    fn immortal(self) -> Self {
        Self { immortal: true, ..self }
    }
    fn min(self, min: f32) -> Self {
        Self {
            limits: (min, self.limits.1),
            ..self
        }
    }
    fn max(self, max: f32) -> Self {
        Self {
            limits: (self.limits.0, max),
            ..self
        }
    }
    fn base(self, base: f32) -> Self {
        Self {
            base: Some(base),
            ..self
        }
    }
    fn modifier(self, modifier: f32) -> Self {
        Self {
            modifier: Some(modifier),
            ..self
        }
    }
}

/// A case of a depletable's write: health before, the write, health's current after.
struct Held {
    name: &'static str,
    before: Before,
    write: Write,
    after: f32,
}

fn depletable(name: &'static str, before: Before, write: Write, after: f32) -> Held {
    Held {
        name,
        before,
        write,
        after,
    }
}

/// When a script writes a depletable's base, modifier or current, the properties shall immediately hold its current
/// between its minimum and its new total. [`SetBase` 0x0079C860, `SetModifier` 0x0079C890, `AddModifier` 0x0079C8B0,
/// `SetCurrent` 0x0079C8D0, `AddCurrent` 0x0079C4A0, `Math::Clamp` 0x0079C2D0, `Engine_SetImmortal` 0x006AD130]
#[test]
fn a_depletables_current_is_held_between_its_minimum_and_its_total() {
    let full = held(50.0, 50.0);
    let none = unwritten();
    let low = held(0.0, 3.0).min(-10.0);
    // CON 14 shares 20: base 20 and modifier 5 total 45.
    let linked = Before {
        con: 14.0,
        ..none.base(20.0).modifier(5.0)
    };
    #[rustfmt::skip]
    let cases = [
        depletable("a current within the range is stored", full, Set(CURRENT, 20.0), 20.0),
        depletable("a current past the total is held at it", full, Set(CURRENT, 80.0), 50.0),
        depletable("a current below 0 is held at 0", full, Set(CURRENT, -5.0), 0.0),
        depletable("an immortal's health is held at 1", full.immortal(), Set(CURRENT, -5.0), 1.0),
        depletable("a NaN current is held at the minimum", full, Set(CURRENT, f32::NAN), 0.0),
        depletable("a total below the minimum is the current", none.min(-10.0).base(-4.0), Set(CURRENT, 3.0), -4.0),
        depletable("an immortal's health of total 0 takes 0", none.base(0.0).immortal(), Set(CURRENT, 5.0), 0.0),
        depletable("the total counts the modifier and share", linked, Set(CURRENT, 100.0), 45.0),
        depletable("the total held at the max", linked.max(40.0), Set(CURRENT, 100.0), 40.0),
        depletable("a lowered base pulls it down", full, Set(BASE, 30.0), 30.0),
        depletable("a raised base leaves it", held(50.0, 20.0), Set(BASE, 90.0), 20.0),
        depletable("a base under the min takes the total", low, Set(BASE, -5.0), -5.0),
        depletable("a base raises an immortal's unwritten current to 1", none.immortal(), Set(BASE, 50.0), 1.0),
        depletable("a base leaves a mortal's unwritten current at 0", none, Set(BASE, 50.0), 0.0),
        depletable("a lowered modifier pulls it down", held(90.0, 90.0), Set(MODIFIER, -45.0), 45.0),
        depletable("a raised modifier leaves it", held(90.0, 45.0).modifier(-45.0), Set(MODIFIER, 0.0), 45.0),
        depletable("a modifier under the min takes the total", low, Set(MODIFIER, -4.0), -4.0),
        depletable("a modifier raises an immortal's unwritten current", none.immortal(), Set(MODIFIER, 5.0), 1.0),
        depletable("an added modifier lowering the total pulls it", full, Add(MODIFIER, -20.0), 30.0),
        depletable("an added modifier raising the total leaves it", held(50.0, 20.0), Add(MODIFIER, 10.0), 20.0),
        depletable("an added modifier under the min takes the total", low, Add(MODIFIER, -4.0), -4.0),
        depletable("an added modifier raises an immortal's unwritten one", none.immortal(), Add(MODIFIER, 5.0), 1.0),
        depletable("an addition to the current", held(50.0, 40.0), Add(CURRENT, -15.0), 25.0),
        depletable("an addition past the total is held at it", held(50.0, 40.0), Add(CURRENT, 25.0), 50.0),
        depletable("an addition below 0 is held at 0", held(50.0, 20.0), Add(CURRENT, -30.0), 0.0),
        depletable("an addition to a current loaded past the total", held(50.0, 80.0), Add(CURRENT, -10.0), 50.0),
        depletable("an addition to an immortal's health", held(50.0, 20.0).immortal(), Add(CURRENT, -100.0), 1.0),
    ];
    for case in cases {
        let b = case.before;
        let (min, max) = b.limits;
        let (mut w, area) = world_with(&[(HEALTH, Some(row(D, min, max, LINK_HEALTH)))]);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, c, CON, BASE, b.con);
        if b.immortal {
            call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        }
        if let Some(v) = b.base {
            set(&mut w, c, HEALTH, BASE, v);
        }
        if let Some(v) = b.modifier {
            set(&mut w, c, HEALTH, MODIFIER, v);
        }
        if let Some(v) = b.current {
            load_current(&mut w, c, HEALTH, v);
        }
        write(&mut w, c, HEALTH, case.write);
        assert_eq!(get(&mut w, c, HEALTH, CURRENT), case.after, "{}", case.name);
    }
}

/// A case of an attribute's change: CON's write (from CON 20, whose share is 50), health's total after it (base 90).
struct Linked {
    name: &'static str,
    write: Write,
    total: f32,
}

fn linked(name: &'static str, write: Write, total: f32) -> Linked {
    Linked { name, write, total }
}

/// When an attribute's change lowers a depletable's total through its engine link, the properties shall leave the
/// depletable's current as it was until the next write to the depletable. [`CCCreatureStats::SetModifier` 0x0071B280
/// (it only notifies), `Stub::GetFloat_0x5C` 0x0054F7B0, `CreaturePropertyDepletable::SetModifier` 0x0079C890]
#[test]
fn a_total_moved_by_an_attribute_leaves_the_current_until_the_next_write() {
    #[rustfmt::skip]
    let cases = [
        linked("CON's base lowered", Set(BASE, 10.0), 90.0),
        linked("CON's modifier taken off", Set(MODIFIER, -10.0), 90.0),
        linked("CON's base partly lowered", Set(BASE, 14.0), 110.0),
    ];
    for case in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, c, HEALTH, BASE, 90.0);
        set(&mut w, c, CON, BASE, 20.0);
        set(&mut w, c, HEALTH, CURRENT, 140.0);
        write(&mut w, c, CON, case.write);
        assert_eq!(get(&mut w, c, HEALTH, TOTAL), case.total, "{}", case.name);
        assert_eq!(get(&mut w, c, HEALTH, CURRENT), 140.0, "{}: as it was", case.name);
        set(&mut w, c, HEALTH, MODIFIER, 0.0);
        assert_eq!(
            get(&mut w, c, HEALTH, CURRENT),
            case.total,
            "{}: the next write holds it",
            case.name
        );
    }
}

/// A case of one field written: the subject's kind (0 to 99), its base and modifier before, the write, base and
/// modifier after.
struct Field {
    name: &'static str,
    kind: Kind,
    before: (f32, f32),
    write: Write,
    after: (f32, f32),
}

fn field(name: &'static str, kind: Kind, before: (f32, f32), write: Write, after: (f32, f32)) -> Field {
    Field {
        name,
        kind,
        before,
        write,
        after,
    }
}

/// When a script writes one field of a property, the properties shall immediately store that field as given, not
/// clamped, and keep the others: a set replaces, an addition adds, TOTAL writes the base.
/// [`CreaturePropertySimple::SetBase` 0x0079C6B0, `CreaturePropertyAttribute::SetModifier` 0x00795A40, `AddModifier`
/// 0x00795A30, `CreaturePropertyDepletable::SetBase` 0x0079C860, `SetModifier` 0x0079C890, `AddModifier` 0x0079C8B0,
/// `SetCreatureProperty` 0x00669890, `UpdateCreatureProperty` 0x006699C0]
#[test]
fn a_write_stores_its_field_and_keeps_the_others() {
    #[rustfmt::skip]
    let cases = [
        field("an attribute's modifier is replaced", A, (10.0, 4.0), Set(MODIFIER, -3.0), (10.0, -3.0)),
        field("an attribute's modifier past the max is stored", A, (10.0, 4.0), Set(MODIFIER, 2000.0), (10.0, 2000.0)),
        field("an attribute's added modifier is the sum", A, (10.0, 4.0), Add(MODIFIER, 6.0), (10.0, 10.0)),
        field("an added modifier where none was written", A, (10.0, 0.0), Add(MODIFIER, 6.0), (10.0, 6.0)),
        field("an added modifier past the max", A, (10.0, 995.0), Add(MODIFIER, 10.0), (10.0, 1005.0)),
        field("an added modifier below the min", A, (10.0, -5.0), Add(MODIFIER, -10.0), (10.0, -15.0)),
        field("a base write keeps the modifier", A, (10.0, 4.0), Set(BASE, 20.0), (20.0, 4.0)),
        field("TOTAL writes the base", A, (10.0, 4.0), Set(TOTAL, 12.0), (12.0, 4.0)),
        field("an addition to the base changes nothing", A, (10.0, 4.0), Add(BASE, 4.0), (10.0, 4.0)),
        field("a depletable's base write keeps its modifier", D, (10.0, 4.0), Set(BASE, 20.0), (20.0, 4.0)),
        field("a depletable's modifier write keeps its base", D, (10.0, 4.0), Set(MODIFIER, 7.0), (10.0, 7.0)),
        field("a depletable's added modifier keeps its base", D, (10.0, 4.0), Add(MODIFIER, 2.0), (10.0, 6.0)),
        field("a current write keeps the base and modifier", D, (10.0, 4.0), Set(CURRENT, 5.0), (10.0, 4.0)),
        field("a simple base past the max is stored", S, (0.0, 0.0), Set(BASE, 150.0), (150.0, 0.0)),
        field("a simple base below the min is stored", S, (0.0, 0.0), Set(BASE, -5.0), (-5.0, 0.0)),
        field("a simple property keeps no modifier", S, (3.0, 0.0), Set(MODIFIER, 7.0), (3.0, 0.0)),
        field("a simple property keeps no added modifier", S, (3.0, 0.0), Add(MODIFIER, 7.0), (3.0, 0.0)),
    ];
    for case in cases {
        let (mut w, area) = world_with(&[(SUBJECT, Some(row(case.kind, 0.0, 99.0, 0)))]);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, c, SUBJECT, BASE, case.before.0);
        set(&mut w, c, SUBJECT, MODIFIER, case.before.1);
        write(&mut w, c, SUBJECT, case.write);
        let after = (get(&mut w, c, SUBJECT, BASE), get(&mut w, c, SUBJECT, MODIFIER));
        assert_eq!(after, case.after, "{}", case.name);
    }
}

/// A case of a property's type: the id asked, the class answered.
struct Class {
    name: &'static str,
    id: i32,
    class: i32,
}

fn class(name: &'static str, id: i32, class: i32) -> Class {
    Class { name, id, class }
}

/// When a script asks a property's type, the properties shall immediately answer its class's number in the set the id
/// routes to (attribute 1, simple 2, depletable 3, derived 4; none 0), 0 for a property it has not, or no creature.
/// [`ForScript_GetCreaturePropertyType` 0x0066C770: 0x0066C7AD, 0x0066C7D3, 0x0066C806, 0x0066C823, 0x0066C862]
#[test]
fn a_propertys_type_is_its_class() {
    #[rustfmt::skip]
    let cases = [
        class("an attribute", STR, 1),
        class("a simple property", SIMPLE_LINKED, 2),
        class("a depletable", HEALTH, 3),
        class("a derived property", DERIVED, 4),
        class("an own id with no row", NO_ROW, 0),
        class("an own id past the rows", 500, 0),
        class("a heroic attribute", HEROIC_ATTRIBUTE, 1),
        class("a heroic depletable", HEROIC_DEPLETABLE, 3),
        class("a heroic id past HeroicStats: 0, before the party-wide set", HEROIC_SIMPLE + 40, 0),
        class("a party-wide property", PARTY_WIDE, 2),
        class("a party-wide id past HeroicPartyStats", PARTY_WIDE + 40, 0),
        class("a negative id", -1, 0),
    ];
    let (mut w, area) = world_with(&[
        (DERIVED, Some(row(V, 0.0, 100.0, 0))),
        (HEROIC_ATTRIBUTE, Some(row(A, 0.0, 100.0, 0))),
        (HEROIC_DEPLETABLE, Some(row(D, 0.0, 100.0, 0))),
        (PARTY_WIDE, Some(row(S, 0.0, 100.0, 0))),
    ]);
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    crate::gui::quickbar::ensure_party_data(&mut w, c);
    for case in cases {
        let answer = int(&mut w, c, GET_CREATURE_PROPERTY_TYPE, &[O(c), I(case.id)]);
        assert_eq!(answer, case.class, "{}", case.name);
    }
    let outsider = template_creature(&mut w, area, 0, Vec3::ZERO);
    assert_eq!(
        int(
            &mut w,
            outsider,
            GET_CREATURE_PROPERTY_TYPE,
            &[O(outsider), I(HEROIC_ATTRIBUTE)]
        ),
        0,
        "non-party creature has no heroic attribute"
    );
    assert_eq!(
        int(
            &mut w,
            outsider,
            GET_CREATURE_PROPERTY_TYPE,
            &[O(outsider), I(HEROIC_DEPLETABLE)]
        ),
        0,
        "non-party creature has no heroic depletable"
    );
    assert_eq!(
        int(
            &mut w,
            outsider,
            GET_CREATURE_PROPERTY_TYPE,
            &[O(outsider), I(PARTY_WIDE)]
        ),
        2,
        "non-party creature still reads party-wide type"
    );
    let p = placeable(&mut w, area, Vec3::ZERO);
    assert_eq!(
        int(&mut w, c, GET_CREATURE_PROPERTY_TYPE, &[O(p), I(HEALTH)]),
        0,
        "no creature: a placeable asked a depletable"
    );
}
