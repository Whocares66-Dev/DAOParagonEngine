//! The events a landed blow raises (`CCCreature::RaiseAttackImpact` 0x006A6080): ATTACK_IMPACT and the on-hit events of the
//! weapon and of the struck creature's chest item, and how an item gets its on-hit property.

use super::*;
use crate::game::combat::attack::attack_record::{Hand, Swing};
use crate::game::combat::attack::{ATTACK_IMPACT, RESULT_MISS};
use crate::game::items::{ItemData, NO_ON_HIT_PROPERTY, SLOT_BITE, SLOT_RANGEDAMMO};
use crate::scripting::event_types::item_onhit::KIND as EVENT_ITEM_ONHIT;
use crate::scripting::events::EventData;

/// The on-hit property of the tests' items (itemprps row 4001, "+Fire damage") and the powers the sword, the robe and the
/// dagger have of it.
const ON_HIT_PROPERTY: i32 = 4001;
const SWORD_POWER: i32 = 3;
const ROBE_POWER: i32 = 1;
const DAGGER_POWER: i32 = 2;
/// The damage effect a blow's record names.
const DAMAGE_EFFECT: i32 = 7;
/// A hit's result, and a hand's record with none.
const HIT: i32 = 1;
const NO_RESULT: i32 = 0;
/// A shot's result for which no on-hit event is raised (`CProjectile::RaiseAttackImpact` 0x007E8942).
const SHOT_NO_ON_HIT: i32 = 5;
/// Whether a swing is the off hand's.
const MAIN_SWING: bool = false;
const LEFT_SWING: bool = true;

/// An attacker with a sword in its main hand and a struck creature in a robe on its chest, both with the on-hit property,
/// the setup's events drained: the attacker, the struck creature, the sword and the robe.
fn blow_scene(g: &mut Bench) -> (u32, u32, u32, u32) {
    let (c, d) = (g.stranger(), g.stranger());
    let sword = given_on_hit(g, c, "sword", SWORD_POWER);
    assert!(g.equip_item(c, sword, MAIN, -1));
    let robe = g.create("wise_robe", d, 1);
    assert!(g.equip_item(d, robe, CHEST, -1));
    g.w.take_due_events_for_test();
    (c, d, sword, robe)
}

/// An item of `resref` made in `holder`'s pack with the on-hit property at `power`.
fn given_on_hit(g: &mut Bench, holder: u32, resref: &str, power: i32) -> u32 {
    let item = g.create(resref, holder, 1);
    g.call(holder, ADD_ITEM_PROPERTY, &[O(item), I(ON_HIT_PROPERTY), I(power)]);
    item
}

/// One hand's blow of `result` at `target`, the main hand's swing, or the off hand's where `left`.
fn one_blow(result: i32, target: u32, left: bool) -> Swing {
    let hand = Hand {
        result,
        target,
        effect: DAMAGE_EFFECT,
    };
    Swing {
        hands: [hand, Hand::default()],
        left,
    }
}

/// The blow struck as `RaiseAttackImpact` raises it (ATTACK_IMPACT, then the on-hit events of a swing or a shot), and what
/// it queued: the object each event is for and the event.
fn struck(g: &mut Bench, c: u32, d: u32, blow: &Swing, ranged: bool) -> Vec<(u32, EventData)> {
    g.with(|f| {
        crate::game::combat::attack::swing::attack_impact(f.game.world, c, d, blow);
        crate::game::items::item_props::landed_blow(f.game.world, f.game.tables(), c, d, blow, ranged);
        f.game.world.take_due_for_test()
    })
}

/// What a blow raises.
#[derive(Clone, Copy)]
enum Raised {
    Nothing,
    ImpactOnly,
}

/// A hand's result and what it raises.
struct Landed {
    case: &'static str,
    result: i32,
    raised: Raised,
}

const fn landed(case: &'static str, result: i32, raised: Raised) -> Landed {
    Landed { case, result, raised }
}

const RESULTS: [Landed; 2] = [
    landed("no result", NO_RESULT, Raised::Nothing),
    landed("a miss", RESULT_MISS, Raised::ImpactOnly),
];

/// When a hand's blow has no result, the creature shall raise no event; for a miss it shall raise ATTACK_IMPACT and no
/// on-hit event. [`CCCreature::RaiseAttackImpact` 0x006A6080 at 0x006A60C3, 0x006A6171]
#[test]
fn a_blow_without_a_result_raises_nothing_and_a_miss_only_the_impact() {
    for Landed { case, result, raised } in RESULTS {
        let mut g = usable_game();
        let (c, d, _, _) = blow_scene(&mut g);
        let kinds: Vec<i32> = struck(&mut g, c, d, &one_blow(result, d, MAIN_SWING), false)
            .iter()
            .map(|(_, e)| e.kind)
            .collect();
        let want: &[i32] = match raised {
            Raised::Nothing => &[],
            Raised::ImpactOnly => &[ATTACK_IMPACT],
        };
        assert_eq!(kinds, want, "{case}");
    }
}

/// When a hand's blow lands, the creature shall queue ATTACK_IMPACT to the attacker at once: creator the attacker, target
/// the struck creature, ints the result and the damage effect. [`CCCreature::RaiseAttackImpact` 0x006A6080 at
/// 0x006A6101..0x006A615F]
#[test]
fn a_landed_blow_queues_attack_impact_to_the_attacker() {
    let mut g = usable_game();
    let (c, d, _, _) = blow_scene(&mut g);
    g.w.clock_mut().now = 2.0;
    let events = struck(&mut g, c, d, &one_blow(HIT, d, MAIN_SWING), false);
    let impacts: Vec<&(u32, EventData)> = events.iter().filter(|(_, e)| e.kind == ATTACK_IMPACT).collect();
    let [(to, e)] = impacts[..] else {
        panic!("{events:?}");
    };
    assert_eq!(*to, c);
    assert_eq!((e.creator, e.target), (c, d));
    assert_eq!(e.data.objects(), [c, d]);
    assert_eq!(e.data.ints(), [HIT, DAMAGE_EFFECT]);
}

/// When a hand's blow lands, the creature shall queue ATTACK_IMPACT, then the weapon's on-hit events, then the struck
/// creature's chest item's. [`CCCreature::RaiseAttackImpact` 0x006A6080 at 0x006A615F, 0x006A61D4, 0x006A620C]
#[test]
fn a_landed_blow_queues_the_impact_then_the_weapon_then_the_chest() {
    let mut g = usable_game();
    let (c, d, sword, robe) = blow_scene(&mut g);
    let order: Vec<u32> = struck(&mut g, c, d, &one_blow(HIT, d, MAIN_SWING), false)
        .into_iter()
        .map(|(to, _)| to)
        .collect();
    assert_eq!(order, [c, sword, robe]);
}

/// Which item is the blow's weapon.
#[derive(Clone, Copy)]
enum Weapon {
    Sword,
    Bite,
    Dagger,
    Nobody,
}

/// What the attacker holds besides its sword, which swing, and the weapon whose on-hit events are raised.
struct Side {
    case: &'static str,
    bite: bool,
    dagger: bool,
    left: bool,
    weapon: Weapon,
}

const fn side(case: &'static str, bite: bool, dagger: bool, left: bool, weapon: Weapon) -> Side {
    Side {
        case,
        bite,
        dagger,
        left,
        weapon,
    }
}

const HAS_BITE: bool = true;
const NO_BITE: bool = false;
const HAS_DAGGER: bool = true;
const NO_DAGGER: bool = false;

const SIDES: [Side; 5] = [
    side("the main hand's", NO_BITE, NO_DAGGER, MAIN_SWING, Weapon::Sword),
    side("left, empty hand", NO_BITE, NO_DAGGER, LEFT_SWING, Weapon::Nobody),
    side("left, a dagger", NO_BITE, HAS_DAGGER, LEFT_SWING, Weapon::Dagger),
    side("a bite first", HAS_BITE, NO_DAGGER, MAIN_SWING, Weapon::Bite),
    side("a bite first, left", HAS_BITE, NO_DAGGER, LEFT_SWING, Weapon::Bite),
];

/// When a hand's blow lands, the creature shall raise the on-hit events of the bite slot's item, else of the main hand's
/// item, or the off hand's for a left swing. [`CCCreature::RaiseAttackImpact` 0x006A6080 at 0x006A6188, 0x006A6196,
/// 0x006A61A1..0x006A61BE, 0x006A61C7]
#[test]
fn the_weapon_is_the_bite_slots_item_else_the_hand_of_the_swings_side() {
    for Side {
        case,
        bite,
        dagger,
        left,
        weapon,
    } in SIDES
    {
        let mut g = usable_game();
        let (c, d, sword, robe) = blow_scene(&mut g);
        let bite_item = given_on_hit(&mut g, c, "sword", DAGGER_POWER);
        if bite {
            g.w.holdings_mut(c).unwrap().equipped.insert(SLOT_BITE, bite_item);
        }
        let dagger_item = given_on_hit(&mut g, c, "sword", DAGGER_POWER);
        if dagger {
            assert!(g.equip_item(c, dagger_item, OFF_HAND, -1));
        }
        g.w.take_due_events_for_test();
        let events = struck(&mut g, c, d, &one_blow(HIT, d, left), false);
        let weapons: Vec<u32> = events
            .iter()
            .filter(|(to, e)| e.kind == EVENT_ITEM_ONHIT && *to != robe)
            .map(|(to, _)| *to)
            .collect();
        let want = match weapon {
            Weapon::Sword => vec![sword],
            Weapon::Bite => vec![bite_item],
            Weapon::Dagger => vec![dagger_item],
            Weapon::Nobody => vec![],
        };
        assert_eq!(weapons, want, "{case}");
    }
}

/// Whether the struck creature wears its robe.
const WEARS: bool = true;
const BARE: bool = false;

/// When a hand's blow lands on a creature wearing a chest item, the creature shall raise that item's on-hit events with
/// the struck creature as their creator and target. [`CCCreature::RaiseAttackImpact` 0x006A6080 at 0x006A61F7,
/// 0x006A620C]
#[test]
fn the_struck_creatures_chest_raises_its_own_on_hit_events() {
    for (case, worn) in [("a robe", WEARS), ("no chest item", BARE)] {
        let mut g = usable_game();
        let (c, d, _, robe) = blow_scene(&mut g);
        if !worn {
            g.w.holdings_mut(d).unwrap().equipped.remove(&CHEST);
        }
        let events = struck(&mut g, c, d, &one_blow(HIT, d, MAIN_SWING), false);
        let chest: Vec<&(u32, EventData)> = events.iter().filter(|(to, _)| *to == robe).collect();
        if !worn {
            assert!(chest.is_empty(), "{case}");
            continue;
        }
        let [(_, e)] = chest[..] else {
            panic!("{case}: {events:?}");
        };
        assert_eq!((e.kind, e.creator, e.target), (EVENT_ITEM_ONHIT, d, d), "{case}");
        assert_eq!(e.data.objects(), [d, robe], "{case}");
        assert_eq!(e.data.ints(), [ON_HIT_PROPERTY, ROBE_POWER], "{case}");
    }
}

/// A shot's result, whether the shooter has ammunition, and whether the ammunition's on-hit events are raised.
struct Shot {
    case: &'static str,
    result: i32,
    ammunition: bool,
    raised: bool,
}

const fn shot(case: &'static str, result: i32, ammunition: bool, raised: bool) -> Shot {
    Shot {
        case,
        result,
        ammunition,
        raised,
    }
}

const HAS_AMMUNITION: bool = true;
const NO_AMMUNITION: bool = false;
const RAISES: bool = true;
const RAISES_NONE: bool = false;

const SHOTS: [Shot; 5] = [
    shot("no result", NO_RESULT, HAS_AMMUNITION, RAISES_NONE),
    shot("a miss", RESULT_MISS, HAS_AMMUNITION, RAISES_NONE),
    shot("a result of 5", SHOT_NO_ON_HIT, HAS_AMMUNITION, RAISES_NONE),
    shot("a hit", HIT, HAS_AMMUNITION, RAISES),
    shot("a hit, no ammunition", HIT, NO_AMMUNITION, RAISES_NONE),
];

/// When a shot lands, the creature shall raise the on-hit events of the ammunition in its ranged slot, none for a result
/// of 0, 3 or 5. [`CProjectile::RaiseAttackImpact` 0x007E8942; `CCCreature::OnAnimEventProjectileLoad`
/// 0x006B7259..0x006B7280]
#[test]
fn a_landed_shot_raises_the_ammunitions_on_hit_events_only() {
    for Shot {
        case,
        result,
        ammunition,
        raised,
    } in SHOTS
    {
        let mut g = usable_game();
        let (c, d, _, _) = blow_scene(&mut g);
        let ammo = given_on_hit(&mut g, c, "sword", SWORD_POWER);
        if ammunition {
            g.w.holdings_mut(c).unwrap().equipped.insert(SLOT_RANGEDAMMO, ammo);
        }
        g.w.take_due_events_for_test();
        let events: Vec<(u32, i32, u32, u32, Vec<u32>, Vec<i32>)> =
            struck(&mut g, c, d, &one_blow(result, d, MAIN_SWING), true)
                .into_iter()
                .filter(|(_, e)| e.kind == EVENT_ITEM_ONHIT)
                .map(|(to, e)| {
                    (
                        to,
                        e.kind,
                        e.creator,
                        e.target,
                        e.data.objects().to_vec(),
                        e.data.ints().to_vec(),
                    )
                })
                .collect();
        let want = if raised {
            vec![(
                ammo,
                EVENT_ITEM_ONHIT,
                c,
                d,
                vec![c, ammo],
                vec![ON_HIT_PROPERTY, SWORD_POWER],
            )]
        } else {
            vec![]
        };
        assert_eq!(events, want, "{case}");
    }
}

/// When an item's on-hit events are queued, the item shall immediately post its own before its runes'.
/// [`CCItem::QueueOnHitEvents` 0x00758180 at 0x007581D0, 0x0075824B]
#[test]
fn an_items_own_on_hit_events_are_posted_before_its_runes() {
    let mut g = usable_game();
    let (c, d) = (g.stranger(), g.stranger());
    let sword = given_on_hit(&mut g, c, "sword", ROBE_POWER);
    let rune = given_on_hit(&mut g, c, "sword", DAGGER_POWER);
    g.data(sword).runes = vec![rune];
    g.w.take_due_events_for_test();
    g.with(|f| crate::game::items::item_props::item_on_hit(f.game.world, f.game.tables(), c, d, sword));
    let order: Vec<u32> = g.w.take_due_for_test().into_iter().map(|(to, _)| to).collect();
    assert_eq!(order, [sword, rune]);
}

/// A template's list of properties as (id, power), the on-hit id and power it names, and the properties and powers the item has.
struct Added {
    case: &'static str,
    on_hit: (i32, i32),
    properties: &'static [i32],
    powers: &'static [i32],
}

const fn added(case: &'static str, on_hit: (i32, i32), properties: &'static [i32], powers: &'static [i32]) -> Added {
    Added {
        case,
        on_hit,
        properties,
        powers,
    }
}

/// An on-hit property no list of the rows names.
const ON_HIT_ID: i32 = 9;

const ADDEDS: [Added; 5] = [
    added("an id and a power", (ON_HIT_ID, 3), &[1, 5, 9], &[2, 0, 3]),
    added("no id", (NO_ON_HIT_PROPERTY, 3), &[1, 5], &[2, 0]),
    added("a power of 0", (ON_HIT_ID, 0), &[1, 5], &[2, 0]),
    added("a power of -1", (ON_HIT_ID, -1), &[1, 5], &[2, 0]),
    added("neither", (NO_ON_HIT_PROPERTY, 0), &[1, 5], &[2, 0]),
];

/// When an item is made from a template, the item shall add the template's on-hit property after its list's where it has
/// an id and a power above 0. [`CCItem::CreateFromTemplate` 0x00757EB0 at 0x007577D3, 0x00757657, 0x0075766D]
#[test]
fn a_template_load_adds_the_on_hit_property_last_where_it_has_an_id_and_a_power() {
    for Added {
        case,
        on_hit,
        properties,
        powers,
    } in ADDEDS
    {
        let template = ItemTemplate {
            base_item: DEMANDING_BASE,
            stack: 1,
            ability: -1,
            properties: vec![(1, 2), (5, 0)],
            on_hit,
            ..Default::default()
        };
        let item = ItemData::of(&template);
        assert_eq!(item.props.properties, properties, "{case}");
        assert_eq!(item.props.powers, powers, "{case}");
        assert_eq!(item.props.property_effects, vec![-1; properties.len()], "{case}");
    }
}

/// An on-hit id and power, and the properties and powers the item has of a list holding (1, 2) and (-1, 4).
struct Given {
    case: &'static str,
    on_hit: (i32, i32),
    properties: &'static [i32],
    powers: &'static [i32],
}

const fn given(case: &'static str, on_hit: (i32, i32), properties: &'static [i32], powers: &'static [i32]) -> Given {
    Given {
        case,
        on_hit,
        properties,
        powers,
    }
}

const GIVENS: [Given; 2] = [
    given("an id the list gave", (1, 8), &[1], &[2]),
    given("an id of -1", (-1, 8), &[1, -1], &[2, 8]),
];

/// When an item is made from a template, the item shall refuse an on-hit property whose id its list gave and shall not
/// test the on-hit id for -1. [`CCItem::CreateFromTemplate` 0x00757EB0 at 0x007577D3; `CCItem::AddProperty` 0x00756800]
#[test]
fn a_template_load_refuses_an_on_hit_property_the_list_gave_and_does_not_test_it_for_minus_one() {
    for Given {
        case,
        on_hit,
        properties,
        powers,
    } in GIVENS
    {
        let template = ItemTemplate {
            base_item: DEMANDING_BASE,
            stack: 1,
            ability: -1,
            properties: vec![(1, 2), (-1, 4)],
            on_hit,
            ..Default::default()
        };
        let item = ItemData::of(&template);
        assert_eq!(item.props.properties, properties, "{case}");
        assert_eq!(item.props.powers, powers, "{case}");
    }
}
