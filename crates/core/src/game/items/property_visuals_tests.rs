//! An item's property visuals, as a player sees them on a worn weapon or armour: the glow an `itemprps` row's `VFX` puts on
//! the item. The rules are `CCItem`'s (`ApplyPropertyVfx` 0x00758FD0, `ApplyLastOnHitPropertyVfx` 0x00759880,
//! `RemovePropertyEffects` 0x00757CF0, `RemoveCreatedEffects` 0x00757B90, `IsCurrentVfxProperty` 0x00752D60) and the ghost's
//! hand-item visual (`ApplyGhostVfxToItem` 0x006A6690); their code is in effects/property_vfx.rs and effects/hand_items.rs.
//!
//! An item shows at most one on-hit property's visual: the strongest, an equal power replacing the shown one; a base item
//! that suppresses property visuals, an item nobody wears and a party member in stealth show none. A passive property's
//! visual is always shown. Taking a property off takes its effect off the wearer and its visual off the item, the picture
//! stopped at once.

use crate::game::effects::property_vfx::NO_PROPERTY_VFX;
use crate::game::effects::{DURATION_EQUIPPED, TYPE_VISUAL_EFFECT};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// Property 10 is an on-hit property with a visual, 11 another (power compared), 12 a passive one with a visual, 13 an
/// on-hit one with none; base item 1 suppresses property visuals.
const TABLES: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (107, "IPType", 10, 2),
        (107, "IPType", 11, 2),
        (107, "IPType", 13, 2),
        (107, "IPType", 12, 1),
        (107, "VFX", 10, 5000),
        (107, "VFX", 11, 5001),
        (107, "VFX", 12, 5002),
        (6, "SuppressPropertyVFX", 1, 1),
    ],
    ..crate::test_support::Tables::NONE
};
/// A base item that suppresses property visuals, and one that does not.
const SUPPRESSING: i32 = 1;
const WEAPON: i32 = 2;
/// An id kept at an index before a case, to see whether the case writes it.
const KEPT: i32 = 77;

/// The hero's worn weapon of a base item with the given properties (ids with powers).
fn worn(w: &mut World, base: i32, props: &[(i32, i32)]) -> (u32, u32) {
    let creature = w.hero();
    let area = w.get(creature).unwrap().area;
    let id = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let mut data = crate::game::items::ItemData::of(&Default::default());
    data.base_item = base;
    data.owner = creature;
    data.props.properties = props.iter().map(|p| p.0).collect();
    data.props.powers = props.iter().map(|p| p.1).collect();
    data.props.property_effects = vec![-1; props.len()];
    w.get_mut(id).unwrap().item = Some(data);
    w.get_mut(creature).unwrap().equipped.insert(0, id);
    (creature, id)
}

/// A rune (an item nobody wears) with the given properties and runes of its own.
fn rune(w: &mut World, props: &[(i32, i32)], runes: &[u32]) -> u32 {
    let hero = w.hero();
    let area = w.get(hero).unwrap().area;
    let id = w.add(ObjectType::Item, "r", "r", area, Vec3::ZERO);
    let mut data = crate::game::items::ItemData::of(&Default::default());
    data.props.properties = props.iter().map(|p| p.0).collect();
    data.props.powers = props.iter().map(|p| p.1).collect();
    data.runes = runes.to_vec();
    w.get_mut(id).unwrap().item = Some(data);
    id
}

fn set_runes(w: &mut World, item: u32, runes: &[u32]) {
    w.get_mut(item).unwrap().item.as_mut().unwrap().runes = runes.to_vec();
}

/// The abilities (the properties) of the holder's valid effects.
fn shown(w: &World, holder: u32) -> Vec<i32> {
    let listed = &w.get(holder).unwrap().effects;
    listed.iter().filter(|e| !e.invalid).map(|e| e.ability).collect()
}

/// The ids of the holder's valid effects.
fn ids(w: &World, holder: u32) -> Vec<i32> {
    let listed = &w.get(holder).unwrap().effects;
    listed.iter().filter(|e| !e.invalid).map(|e| e.id).collect()
}

/// The property shown and its power (+0x6D8, +0x6DC).
fn current(f: &Functions<'_>, item: u32) -> (i32, i32) {
    let v = &f.item(item).unwrap().property_vfx;
    (v.current, v.power)
}

fn with_tables<'a>(w: &'a mut World, data: &'a crate::test_support::Tables) -> Functions<'a> {
    let mut f = Functions::new(w);
    f.data = Some(data);
    f
}

/// Who wears the item in a case of [`which_on_hit_property_is_shown`].
#[derive(Clone, Copy)]
enum Wearer {
    /// The hero, in plain sight.
    Seen,
    /// Nobody (+0x4A8 -1, the JZ at 0x00759006).
    Nobody,
    /// The hero with its stealth (+0x7F0) and its party byte (+0xC95) as given (0x00759020..0x00759032).
    Stealth { stealth: bool, party_byte: bool },
}

/// What a case expects at an index of the property list.
#[derive(Clone, Copy, Debug, PartialEq)]
enum AtIndex {
    /// The id of the visual shown.
    Shown,
    /// -1: given no visual, or its visual taken off.
    Unset,
    /// The id kept there before, untouched.
    Kept,
}

/// Which on-hit property's visual an item shows as its properties are applied in turn (`ApplyPropertyVfx` 0x00758FD0):
/// one at a time, the strongest; each case a named sequence, with what the item then shows, each index's kept id and the
/// property and power held as shown.
#[test]
fn which_on_hit_property_is_shown() {
    use AtIndex::{Kept, Shown, Unset};
    type Case = (
        &'static str,
        i32,
        Wearer,
        &'static [(i32, i32)],
        &'static [i32],
        &'static [AtIndex],
        (i32, i32),
    );
    let none = (NO_PROPERTY_VFX, 0);
    let cases: [Case; 10] = [
        (
            "a stronger power replaces the shown one",
            WEAPON,
            Wearer::Seen,
            &[(10, 3), (11, 4)],
            &[11],
            &[Unset, Shown],
            (11, 4),
        ),
        (
            "an equal power replaces it too",
            WEAPON,
            Wearer::Seen,
            &[(10, 3), (11, 3)],
            &[11],
            &[Unset, Shown],
            (11, 3),
        ),
        (
            "a weaker power is given no visual (JC at 0x00759079)",
            WEAPON,
            Wearer::Seen,
            &[(10, 3), (11, 2)],
            &[10],
            &[Shown, Unset],
            (10, 3),
        ),
        (
            "a property with no VFX row changes nothing (0x007590DA)",
            WEAPON,
            Wearer::Seen,
            &[(10, 3), (13, 5)],
            &[10],
            &[Shown, Kept],
            (10, 3),
        ),
        (
            "the property already shown changes nothing (0x0075903C)",
            WEAPON,
            Wearer::Seen,
            &[(10, 3), (10, 9)],
            &[10],
            &[Shown, Kept],
            (10, 3),
        ),
        (
            "a suppressing base item shows none (0x0075907F)",
            SUPPRESSING,
            Wearer::Seen,
            &[(10, 3)],
            &[],
            &[Unset],
            none,
        ),
        (
            "an item nobody wears shows none",
            WEAPON,
            Wearer::Nobody,
            &[(10, 3)],
            &[],
            &[Kept],
            none,
        ),
        (
            "a party member in stealth shows none",
            WEAPON,
            Wearer::Stealth {
                stealth: true,
                party_byte: true,
            },
            &[(10, 3)],
            &[],
            &[Kept],
            none,
        ),
        (
            "stealth alone does not hide it",
            WEAPON,
            Wearer::Stealth {
                stealth: true,
                party_byte: false,
            },
            &[(10, 3)],
            &[10],
            &[Shown],
            (10, 3),
        ),
        (
            "the party byte alone does not hide it",
            WEAPON,
            Wearer::Stealth {
                stealth: false,
                party_byte: true,
            },
            &[(10, 3)],
            &[10],
            &[Shown],
            (10, 3),
        ),
    ];
    for (case, base, wearer, props, want_shown, want_ids, want_current) in cases {
        let mut w = World::default();
        let (hero, item) = worn(&mut w, base, props);
        match wearer {
            Wearer::Seen => {}
            Wearer::Nobody => w.get_mut(hero).unwrap().equipped.clear(),
            Wearer::Stealth { stealth, party_byte } => {
                w.get_mut(hero).unwrap().state.insert("stealth", i32::from(stealth));
                w.get_mut(hero).unwrap().creature.timers.party_byte = party_byte;
            }
        }
        let data = TABLES;
        let mut f = with_tables(&mut w, &data);
        for index in 0..props.len() {
            f.set_property_vfx_id(item, index, KEPT);
        }
        for (index, &(property, power)) in props.iter().enumerate() {
            f.apply_property_vfx(item, item, index, property, power);
        }
        assert_eq!(shown(f.world, item), want_shown, "{case}");
        let visual = ids(f.world, item).first().copied();
        for (index, want) in want_ids.iter().enumerate() {
            let at = f.property_vfx_id(item, index);
            let got = if Some(at) == visual {
                Shown
            } else if at == -1 {
                Unset
            } else {
                assert_eq!(at, KEPT, "{case}: index {index}");
                Kept
            };
            assert_eq!(got, *want, "{case}: index {index}");
        }
        assert_eq!(current(&f, item), want_current, "{case}");
    }
}

/// The visual put on is a visual effect of duration type 4 with the VFX row as int 0, the property as its ability and the
/// outer item as creator, on the outer item and not on the wearer; the old one taken off first (0x00759110..0x00759143).
#[test]
fn an_on_hit_visual_is_a_visual_effect_on_the_item() {
    let mut w = World::default();
    let (hero, item) = worn(&mut w, WEAPON, &[(10, 3), (11, 4)]);
    let data = TABLES;
    let mut f = with_tables(&mut w, &data);
    f.apply_property_vfx(item, item, 0, 10, 3);
    f.apply_property_vfx(item, item, 1, 11, 4);
    let listed = &f.world.get(item).unwrap().effects;
    let effects: Vec<_> = listed.iter().filter(|e| !e.invalid).collect();
    assert_eq!(effects.len(), 1, "the old visual is taken off");
    let e = effects[0];
    assert_eq!(e.kind, TYPE_VISUAL_EFFECT);
    assert_eq!(e.duration_type, DURATION_EQUIPPED);
    assert_eq!(e.script.ints, vec![5001]);
    assert_eq!(e.ability, 11);
    assert_eq!(e.creator, item);
    assert!(f.world.get(hero).unwrap().effects.is_empty());
}

/// A rune's on-hit property is shown on the outer item, and the visual's id kept at the index of the rune's own list
/// (0x0075916C, ECX this); the outer item holds the property and power as shown (0x00759154, 0x0075915A).
#[test]
fn a_runes_on_hit_visual_is_shown_on_the_item_and_kept_in_the_runes_list() {
    let mut w = World::default();
    let (_, outer) = worn(&mut w, WEAPON, &[]);
    let rune = rune(&mut w, &[(12, 1), (10, 3)], &[]);
    let tables = TABLES;
    let mut f = with_tables(&mut w, &tables);
    f.apply_property_vfx(rune, outer, 1, 10, 3);
    let id = ids(f.world, outer);
    assert_eq!(id.len(), 1);
    assert_eq!(f.property_vfx_id(rune, 1), id[0]);
    assert_eq!(f.property_vfx_id(outer, 1), -1);
    assert!(f.world.get(rune).unwrap().effects.is_empty());
    assert_eq!(current(&f, outer), (10, 3));
}

/// `IsCurrentVfxProperty` (0x00752D60) answers for the property held as shown (+0x6D8, CMP and SETZ at 0x00752D66) alone:
/// none before anything is shown (NO_PROPERTY_VFX from `InitDefaults` 0x00752E90), the shown one while it is, and none once
/// its visual is taken off (0x00757E76).
#[test]
fn the_current_visual_property_is_the_one_shown() {
    let mut w = World::default();
    let (hero, item) = worn(&mut w, WEAPON, &[(10, 3), (11, 2)]);
    let data = TABLES;
    let mut f = with_tables(&mut w, &data);
    assert!(!f.is_current_vfx_property(item, 10));
    assert!(f.is_current_vfx_property(item, NO_PROPERTY_VFX));
    f.apply_property_vfx(item, item, 0, 10, 3);
    assert!(f.is_current_vfx_property(item, 10));
    assert!(!f.is_current_vfx_property(item, 11));
    f.remove_property_effects(item, hero, 0);
    assert!(!f.is_current_vfx_property(item, 10));
    assert!(f.is_current_vfx_property(item, NO_PROPERTY_VFX));
}

/// A worn item with an on-hit (10) and a passive (12) property, whose kept effects on the hero are 900 (an equipped one) and
/// 901, and an effect 902 on the hero that no property keeps.
fn kept(w: &mut World) -> (u32, u32) {
    let (hero, item) = worn(w, WEAPON, &[(10, 3), (12, 1)]);
    let effect = |id, duration_type| crate::game::effects::EffectData {
        id,
        kind: TYPE_VISUAL_EFFECT,
        duration_type,
        ..Default::default()
    };
    w.get_mut(hero).unwrap().effects = vec![
        effect(900, DURATION_EQUIPPED),
        effect(901, DURATION_EQUIPPED),
        effect(902, 0),
    ]
    .into();
    w.get_mut(item).unwrap().item.as_mut().unwrap().props.property_effects = vec![900, 901];
    (hero, item)
}

/// The item's two property visuals shown, their pictures made (engine int 2 the row, as `ApplyVisualEffect` 0x007A00A0
/// writes): the on-hit one's id and the passive one's.
fn shown_both(f: &mut Functions<'_>, item: u32) -> (i32, i32) {
    f.apply_property_vfx(item, item, 0, 10, 3);
    f.apply_passive_property_vfx(item, item, 1, 12);
    let (on_hit, passive) = (f.property_vfx_id(item, 0), f.property_vfx_id(item, 1));
    for e in f.world.get_mut(item).unwrap().effects.iter_mut() {
        e.engine.ints = vec![0, 0, 5000];
        e.visual = crate::game::effects::Visual::Made;
    }
    f.world.visuals.forget_stops();
    (on_hit, passive)
}

/// Taking a property off (`RemovePropertyEffects` 0x00757CF0) takes the effect it keeps off the wearer by its id, protected
/// or not (`IdIs` 0x00757D6E, PUSH 1 at 0x00757D77), and forgets the id (0x00757DAE): the wearer's other effects, another
/// property's and one no property keeps, stay.
#[test]
fn taking_a_property_off_takes_its_effect_off_the_wearer() {
    let mut w = World::default();
    let (hero, item) = kept(&mut w);
    let mut f = Functions::new(&mut w);
    f.remove_property_effects(item, hero, 0);
    assert_eq!(ids(f.world, hero), [901, 902]);
    assert_eq!(f.item(item).unwrap().props.property_effects, [-1, 901]);
}

/// Taking a property off takes its visual off the item by its id, protected or not (PUSH 1 at 0x00757DFA), with the keep
/// byte on (0x00757E04..0x00757E0D): the picture stops at once, no cessation played; the byte is off again after, so a
/// visual taken off later plays its cessation. The other property's visual and id stay (0x00757E3B), and the shown
/// property is let go only when it is this one (0x00757E6E..0x00757E80, JNZ at 0x00757E74).
#[test]
fn taking_a_property_off_takes_its_visual_off_the_item_at_once() {
    let mut w = World::default();
    let (hero, item) = kept(&mut w);
    let data = TABLES;
    let mut f = with_tables(&mut w, &data);
    let (on_hit, _) = shown_both(&mut f, item);
    assert_eq!(f.world.get(item).unwrap().effects[1].duration_type, DURATION_EQUIPPED);
    f.remove_property_effects(item, hero, 1);
    assert_eq!(
        ids(f.world, item),
        [on_hit],
        "the passive visual goes, protected as it is"
    );
    assert_eq!(
        current(&f, item),
        (10, 3),
        "another property's removal keeps the shown one"
    );
    f.world.visuals.forget_stops();
    f.remove_property_effects(item, hero, 0);
    assert!(ids(f.world, item).is_empty());
    assert_eq!(f.world.visuals.stops(), [(item, on_hit, true)], "stopped at once");
    assert_eq!((f.property_vfx_id(item, 0), f.property_vfx_id(item, 1)), (-1, -1));
    assert_eq!(current(&f, item), (NO_PROPERTY_VFX, 0));

    // The keep byte is off after: the passive visual, shown again and taken off as an effect, plays its cessation.
    let mut w = World::default();
    let (hero, item) = kept(&mut w);
    let mut f = with_tables(&mut w, &data);
    let (_, passive_again) = shown_both(&mut f, item);
    f.remove_property_effects(item, hero, 0);
    assert_eq!(ids(f.world, item), [passive_again], "the other visual stays");
    assert_eq!(f.property_vfx_id(item, 1), passive_again);
    f.world.visuals.forget_stops();
    f.remove_effect(item, passive_again);
    assert_eq!(f.world.visuals.stops(), [(item, passive_again, false)]);
}

/// Taking the item off takes every visual it made on itself (`RemoveCreatedEffects` 0x00757B90, `RemovePropertyVfx`
/// 0x007579F0): nothing is shown, the shown property let go, the ids forgotten.
#[test]
fn taking_the_item_off_takes_its_visuals_off() {
    let mut w = World::default();
    let (_, item) = worn(&mut w, WEAPON, &[(12, 1), (10, 3)]);
    let data = TABLES;
    let mut f = with_tables(&mut w, &data);
    f.apply_passive_property_vfx(item, item, 0, 12);
    f.apply_property_vfx(item, item, 1, 10, 3);
    assert_eq!(shown(f.world, item), vec![12, 10]);
    f.remove_created_item_vfx(item, item);
    assert!(shown(f.world, item).is_empty());
    assert!(!f.is_current_vfx_property(item, 10));
    assert_eq!(f.property_vfx_id(item, 0), -1);
}

/// The visual an item shows when it is put on (`ApplyLastOnHitPropertyVfx` 0x00759880): the list walked from its end
/// (0x007598C2) for the last on-hit property (IPType 2 alone, 0x00759935), applied at its index with its own power
/// (0x00759965); only that one is tried, a property with no visual ending the walk all the same. An on-hit property of the
/// item's own keeps the runes from being searched (JNZ at 0x00759997).
#[test]
fn an_item_put_on_shows_its_last_on_hit_property() {
    type Case = (&'static str, &'static [(i32, i32)], &'static [i32], (i32, i32));
    let cases: [Case; 4] = [
        (
            "the last on-hit property, with its power",
            &[(10, 3), (11, 2)],
            &[11],
            (11, 2),
        ),
        ("only the last is tried", &[(10, 3), (13, 1)], &[], (NO_PROPERTY_VFX, 0)),
        (
            "passives and unknown rows passed over",
            &[(10, 3), (12, 1), (99, 1)],
            &[10],
            (10, 3),
        ),
        ("an own on-hit property leaves the runes", &[(10, 3)], &[10], (10, 3)),
    ];
    for (case, props, want_shown, want_current) in cases {
        let mut w = World::default();
        let (_, item) = worn(&mut w, WEAPON, props);
        let r = rune(&mut w, &[(11, 5)], &[]);
        set_runes(&mut w, item, &[r]);
        let data = TABLES;
        let mut f = with_tables(&mut w, &data);
        assert!(f.apply_last_on_hit_property_vfx(item, item), "{case}");
        assert_eq!(shown(f.world, item), want_shown, "{case}");
        assert_eq!(current(&f, item), want_current, "{case}");
        assert_eq!(f.property_vfx_id(r, 0), -1, "{case}: the rune untouched");
    }
}

/// Failing its own list, the runes are searched in order, each recursed into with the same outer item, a missing rune
/// skipped (JZ at 0x007599F8), the first that shows one ending the search (0x007599C3..0x00759A11); with none in the list
/// or the runes the call answers false and what was shown stays (0x00759A1F).
#[test]
fn an_item_put_on_shows_its_runes_on_hit_property_when_it_has_none() {
    let mut w = World::default();
    let (_, item) = worn(&mut w, WEAPON, &[(12, 1)]);
    let inner = rune(&mut w, &[(11, 4)], &[]);
    let first = rune(&mut w, &[(12, 1)], &[inner]);
    let second = rune(&mut w, &[(10, 9)], &[]);
    set_runes(&mut w, item, &[9999, first, second]);
    let data = TABLES;
    let mut f = with_tables(&mut w, &data);
    assert!(f.apply_last_on_hit_property_vfx(item, item));
    assert_eq!(shown(f.world, item), vec![11], "the visual is on the outer item");
    let id = ids(f.world, item);
    assert_eq!(f.property_vfx_id(inner, 0), id[0], "kept in the inner rune's list");
    assert_eq!(f.property_vfx_id(second, 0), -1, "a later rune untouched");
    assert_eq!(current(&f, item), (11, 4));
    assert!(f.world.get(inner).unwrap().effects.is_empty());

    let mut w = World::default();
    let (_, item) = worn(&mut w, WEAPON, &[(12, 1)]);
    let r = rune(&mut w, &[(12, 1)], &[]);
    set_runes(&mut w, item, &[r]);
    let mut f = with_tables(&mut w, &data);
    assert!(!f.apply_last_on_hit_property_vfx(item, item));
    assert!(shown(f.world, item).is_empty());
    f.apply_property_vfx(item, item, 0, 10, 3);
    let before = ids(f.world, item);
    assert!(!f.apply_last_on_hit_property_vfx(item, item));
    assert_eq!(ids(f.world, item), before);
    assert_eq!(current(&f, item), (10, 3));
}

/// A party member in stealth shows no on-hit visual, until the stealth is cleared and the last on-hit property is put back
/// (`ClearHandItemStealth` 0x006BC340); a suppressing base item shows none at all.
#[test]
fn stealth_hides_the_on_hit_visual_until_it_ends() {
    let mut w = World::default();
    let (_, plain) = worn(&mut w, SUPPRESSING, &[(10, 3)]);
    let data = TABLES;
    let mut f = with_tables(&mut w, &data);
    assert!(f.apply_last_on_hit_property_vfx(plain, plain));
    assert!(shown(f.world, plain).is_empty());

    let mut w = World::default();
    let (hero, item) = worn(&mut w, WEAPON, &[(13, 1), (10, 3)]);
    w.get_mut(hero).unwrap().state.insert("stealth", 1);
    crate::game::creature_update::refresh_party_byte(&mut w, hero);
    let mut f = with_tables(&mut w, &data);
    assert!(f.apply_last_on_hit_property_vfx(item, item));
    assert!(
        shown(f.world, item).is_empty(),
        "the hero is in the party and in stealth"
    );
    f.world.get_mut(hero).unwrap().state.insert("stealth", 0);
    f.apply_last_on_hit_property_vfx(item, item);
    assert_eq!(shown(f.world, item), vec![10]);
}

/// The ghost's visual row (`SetInteger(0, 0xBBF)` at 0x006A66E8) and ability (+0x44 = 0x249F4 at 0x006A6704).
const GHOST_VFX_ROW: i32 = 0xBBF;
const GHOST_ABILITY: i32 = 0x249F4;

/// A ghost's hand item wears the ghost visual (`ApplyGhostVfxToItem` 0x006A6690): a visual effect (0x006A66CD) of duration
/// type 4 (0x006A66F1), the ghost row as int 0 and the ghost's ability, the item its own creator (0x006A670B..0x006A6712),
/// added to the item beside what it holds with nothing removed (0x006A671E), the wearer untouched.
#[test]
fn a_ghosts_hand_item_wears_the_ghost_visual() {
    let mut w = World::default();
    let creature = w.hero();
    let area = w.get(creature).unwrap().area;
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    w.get_mut(creature).unwrap().equipped.insert(0, item);
    let mut f = Functions::new(&mut w);
    f.apply_ghost_vfx_to_item(item);
    f.world.visuals.forget_shown();
    f.apply_ghost_vfx_to_item(item);
    let effects = &f.world.get(item).unwrap().effects;
    assert_eq!(effects.len(), 2, "beside what the item holds");
    for e in effects.iter() {
        assert_eq!(e.kind, TYPE_VISUAL_EFFECT);
        assert_eq!(e.duration_type, DURATION_EQUIPPED);
        assert_eq!(e.script.ints.first().copied(), Some(GHOST_VFX_ROW));
        assert_eq!(e.ability, GHOST_ABILITY);
        assert_eq!(e.creator, item);
    }
    assert_eq!(f.world.visuals.shown(), [(item, effects[1].id, GHOST_VFX_ROW)]);
    assert!(f.world.get(creature).unwrap().effects.is_empty());
}
