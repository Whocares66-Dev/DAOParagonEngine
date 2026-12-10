//! A placeable as a container: what it holds (`IsInventoryEmpty` 0x006A4500), an item arriving (`OnItemAdded`
//! 0x0074BE00), being emptied (`HandleEmptiedContainer` 0x0074E710), its interactive marker
//! (`ShouldShowInteractiveEffect` 0x0074E940 behind `SetObjectInteractive` 0x0069BA70), its open sound
//! (`PlayOpenContainerSound` 0x0074C2B0), a body bag (`SetIsBodyBag` 0x0074BD70) and a trap's projectile taken from
//! what it holds (`OnAnimEventProjectileLoad` 0x00751410).

use super::*;
use crate::scripting::commands::names::{
    CREATE_ITEM_ON_OBJECT, OPEN_INVENTORY, STORE_FOLLOWER_INVENTORY, STORE_PARTY_INVENTORY,
};
use crate::world::objects::placeables::placeable_on_anim_event_projectile_load;
use crate::world::objects::placeables::placeable_on_item_added;
use crate::world::objects::placeables::set_placeable_current_health;
use crate::world::objects::placeables::{
    is_inventory_empty, open_container_sound, placeable_should_show_interactive_effect, set_is_body_bag,
};

/// When a placeable's emptiness is asked, the placeable shall immediately answer empty exactly when it holds no item.
/// [CCPlaceable::IsInventoryEmpty 0x006A4500: 0x006A4512]
#[test]
fn a_placeable_is_empty_exactly_when_it_holds_no_item() {
    let (mut w, p) = made();
    assert!(is_inventory_empty(w.holdings(p).unwrap()));
    for n in 1..=3 {
        held_item(&mut w, p, 1);
        assert!(!is_inventory_empty(w.holdings(p).unwrap()), "{n} items");
    }
}

/// When an item is added to a placeable, the placeable shall immediately hold it and raise INVENTORY_ADDED for it, and
/// then set its interactive byte, a dead empty container's too. [CCPlaceable::OnItemAdded 0x0074BE00: 0x0074BE08,
/// 0x0074BE26; ItemPossessor::OnItemAdded 0x00763390]
#[test]
fn an_item_added_is_held_told_and_makes_the_placeable_interactive() {
    for before in [None, Some(0), Some(1)] {
        let (mut w, p) = made();
        if let Some(b) = before {
            standing_of(&mut w, p).interaction.interactive = b != 0;
        }
        let item = loose_item(&mut w, 1);
        assert!(
            crate::game::items::inventory::add_item(&mut no_rules(&mut w).game, item, p),
            "before {before:?}"
        );
        assert!(w.holdings(p).unwrap().inventory.contains(&item));
        let mut added = 0;
        while let Some((to, q)) = w.next_due_to() {
            added += usize::from(
                q.event.kind == crate::game::items::EVENT_INVENTORY_ADDED
                    && to == p
                    && q.event.data.objects().contains(&item),
            );
        }
        assert_eq!((added, interactive(&w, p)), (1, true), "before {before:?}");
    }
    // A container emptied and killed goes quiet, and answers to a use again once something is put in it; with items,
    // death leaves it usable.
    let (mut w, p) = made();
    set_placeable_current_health(&mut no_rules(&mut w).game, p, 0);
    assert_eq!(interactive_byte(&w, p), 0);
    placeable_on_item_added(&mut no_rules(&mut w).game, p);
    assert_eq!(interactive_byte(&w, p), 1);
    held_item(&mut w, p, 1);
    set_placeable_current_health(&mut no_rules(&mut w).game, p, -3);
    assert_eq!((Some(interactive_byte(&w, p)), w.health_of(p)), (Some(1), -3));
}

/// When a placeable as made is emptied, the placeable shall immediately clear its interactive byte, stay in the world
/// and tell no creature. [HandleEmptiedContainer 0x0074E710; CCPlaceable::InitFields 0x0074EA90: 0x0074EC94,
/// 0x0074ECFC, 0x0074EED0]
#[test]
fn a_placeable_as_made_emptied_stops_being_interactive_and_stays() {
    let (mut w, p) = made();
    let area = w.place(p).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    crate::game::items::loot::emptied(&mut no_rules(&mut w).game, p);
    assert_eq!(interactive_byte(&w, p), 0, "it cannot be added to");
    assert!(w.get(p).is_some(), "not destroyed when empty");
    assert_eq!(interactive_byte(&w, c), 1, "no body-bag creature");
}

/// Whenever a placeable is asked whether it shows the interactive marker, the placeable shall answer yes exactly when
/// it is interactive, holds an item and its Action0 is 3 or 0xB. [ShouldShowInteractive- Effect 0x0074E940: 0x0074E946,
/// 0x0074E960, 0x0074E96C, 0x0074E975, 0x0074E97A, 0x0074E980]
#[test]
fn the_interactive_marker_shows_for_an_interactive_holder_offering_unlock_or_0xb() {
    struct Case {
        name: &'static str,
        offers: [i32; 2],
        state: i32,
        interactive: i32,
        items: usize,
        shows: bool,
    }
    const fn row(
        name: &'static str,
        offers: [i32; 2],
        state: i32,
        interactive: i32,
        items: usize,
        shows: bool,
    ) -> Case {
        Case {
            name,
            offers,
            state,
            interactive,
            items,
            shows,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("Unlock with an item", [3, 0], 0, 1, 1, true),
        row("Unlock with three items", [3, 0], 0, 1, 3, true),
        row("0xB with an item", [0xB, 0], 0, 1, 1, true),
        row("Unlock, not interactive", [3, 0], 0, 0, 2, false),
        row("0xB, not interactive", [0xB, 0], 0, 0, 2, false),
        row("Unlock with no item", [3, 0], 0, 1, 0, false),
        row("action 0 with no item", [0, 0], 0, 1, 0, false),
        row("Open", [1, 0], 0, 1, 1, false),
        row("Close", [2, 0], 0, 1, 1, false),
        row("Destroy", [4, 0], 0, 1, 1, false),
        row("action 12", [12, 0], 0, 1, 1, false),
        row("Action1's Unlock is not asked", [1, 3], 0, 1, 1, false),
        row("Action1's 0xB is not asked", [1, 0xB], 0, 1, 1, false),
        row("Action1 hides no primary 0xB", [0xB, 3], 0, 1, 1, true),
        row("the current state's row: state 2 offers Unlock", [1, 0], 2, 1, 1, true),
        row("state 10 offers 0xB", [1, 0], 10, 1, 1, true),
    ];
    for case in cases {
        let (mut w, p) = made_of(case.offers[0] * 100 + case.offers[1]);
        standing_of(&mut w, p).interaction.interactive = case.interactive != 0;
        w.holdings_mut(p)
            .unwrap()
            .inventory
            .extend((0..case.items).map(|i| 1000 + i as u32));
        words(&mut w, p).load(case.state);
        assert_eq!(
            placeable_should_show_interactive_effect(&w, &Offers, p),
            case.shows,
            "{}",
            case.name
        );
    }
    let (mut w, p) = made_of(300);
    held_item(&mut w, p, 1);
    assert!(
        !placeable_should_show_interactive_effect(&w, &crate::game::NO_TABLES, p),
        "no rules: GetAction answers 0"
    );
    let area = w.place(p).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.model_state_mut(c).unwrap().appearance = 300;
    w.holdings_mut(c).unwrap().inventory.push(1);
    assert!(
        !placeable_should_show_interactive_effect(&w, &Offers, c),
        "not a placeable"
    );
}

/// Which script command made the chest interactive.
#[derive(Clone, Copy, Debug)]
enum Given {
    StoreParty,
    StoreFollower,
    CreateItem,
}

/// When a script command gives a placeable items, the placeable shall immediately carry the interactive marker exactly
/// when it answers that it shows one. [CCObject::SetObjectInteractive 0x0069BA70: AddInteractiveEffect 0x0069B900,
/// RemoveInnateType2Effects 0x0069B830; StorePartyInventory 0x00638D10, CALL 0x00638E85; CreateItemOnObject CALL
/// 0x00673896; items' open item N5]
#[test]
fn a_chest_given_items_carries_the_marker_exactly_when_it_shows_one() {
    use Given::{CreateItem, StoreFollower, StoreParty};
    let cases = [StoreParty, StoreFollower, CreateItem];
    for given in cases {
        for (appearance, stale) in [(100, false), (100, true), (300, false), (300, true)] {
            let mut w = World::default();
            let hero = w.hero();
            let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
            w.model_state_mut(chest).unwrap().appearance = appearance;
            if stale {
                stale_marker(&mut w, chest);
            }
            let create = |w: &mut World, to: u32| {
                let args = [
                    Value::Resource(Arc::from("sword")),
                    Value::Object(to),
                    Value::Int(1),
                    Value::String(Arc::from("")),
                    Value::Int(0),
                    Value::Int(1),
                ];
                call_with(w, Some(&Chest), hero, CREATE_ITEM_ON_OBJECT, &args);
            };
            match given {
                StoreParty => {
                    create(&mut w, hero);
                    call_with(
                        &mut w,
                        Some(&Chest),
                        hero,
                        STORE_PARTY_INVENTORY,
                        &[Value::Object(chest)],
                    );
                }
                StoreFollower => {
                    let area = area_of(&mut w);
                    let follower = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
                    create(&mut w, follower);
                    call_with(
                        &mut w,
                        Some(&Chest),
                        hero,
                        STORE_FOLLOWER_INVENTORY,
                        &[Value::Object(follower), Value::Object(chest)],
                    );
                }
                CreateItem => create(&mut w, chest),
            }
            let shows = placeable_should_show_interactive_effect(&w, &Chest, chest);
            if !matches!(given, StoreFollower) {
                assert_eq!(
                    shows,
                    appearance == 300,
                    "{given:?}, appearance {appearance}: given items"
                );
            }
            assert_eq!(
                markers(&w, chest),
                usize::from(shows),
                "{given:?}, appearance {appearance}, a marker before: {stale}"
            );
        }
    }
}

/// When a placeable's container panel opens, the placeable shall immediately ask for the sound placeable_types'
/// OpenContainerSound names at its appearance, none for an empty or missing cell or no rules. [PlayOpenContainerSound
/// 0x0074C2B0: 0x0074C2DF, 0x0074C2F7, 0x0074C303, 0x0074C314; ForScript_PlaySound 0x005BC819; GUIInventory::OnShow
/// 0x007314EE]
#[test]
fn an_opened_container_plays_its_types_open_sound() {
    const SOUNDS: crate::test_support::Tables = crate::test_support::Tables {
        strings: &[
            (93, "OpenContainerSound", 7, "chest_open"),
            (93, "OpenContainerSound", 8, ""),
        ],
        ..crate::test_support::Tables::NONE
    };
    #[rustfmt::skip]
    let cases = [("the type's sound", true, 7, Some("chest_open")), ("an empty cell", true, 8, None), ("a row the table lacks", true, 9, None), ("no rules", false, 7, None)];
    for (case, rules, appearance, sound) in cases {
        let data: Option<&dyn Data> = if rules { Some(&SOUNDS) } else { None };
        assert_eq!(
            open_container_sound(data.unwrap_or(&crate::game::NO_TABLES), appearance).as_deref(),
            sound,
            "{case}"
        );
    }
    // As OpenInventory opens the panel on a placeable.
    let mut w = World::default();
    let hero = w.hero();
    let area = w.module();
    let chest = made_in(&mut w, area);
    w.model_state_mut(chest).unwrap().appearance = 7;
    call_with(
        &mut w,
        Some(&SOUNDS),
        OBJECT_INVALID,
        OPEN_INVENTORY,
        &[Value::Object(chest), Value::Object(hero), Value::Int(1)],
    );
    assert_eq!(
        (
            w.interface().open_container,
            w.interface().open_container_sound.as_deref()
        ),
        (Some(chest), Some("chest_open"))
    );
}

/// When SetIsBodyBag(flag) is called, the placeable shall immediately keep the flag as given and be hidden at once for
/// a flag set and shown at once for 0, with no fade. [CCPlaceable::SetIsBodyBag 0x0074BD70: 0x0074BD7E, 0x0074BD87,
/// 0x0074BD8C, 0x0074BD99, 0x0074BDA2, 0x0074BDA7; SetVisibilityImmediate 0x00695C20, 0x00695C53]
#[test]
fn a_body_bags_flag_hides_it_at_once_and_its_clearing_shows_it() {
    use crate::world::objects::scene::{drawn, scene_alpha};
    let mut w = World::default();
    w.enter_mode(crate::gui::GameMode::Explore);
    let area = w.module();
    let bag = made_in(&mut w, area);
    w.model_state_mut(bag).unwrap().appearance = 1;
    w.activity_mut(bag).unwrap().active = true;
    assert!(drawn(&w, bag));
    #[rustfmt::skip]
    let steps = [(1, false, 0.0), (0, true, 1.0), (7, false, 0.0), (0, true, 1.0)];
    for (flag, shown, alpha) in steps {
        set_is_body_bag(&mut w, bag, flag);
        assert_eq!(w.placeable(bag).map(|h| h.container.is_body_bag), Some(flag));
        assert_eq!(
            (
                drawn(&w, bag),
                w.model_state(bag).unwrap().scene.shown(),
                scene_alpha(&w, bag)
            ),
            (shown, shown, alpha),
            "flag {flag}"
        );
    }
}

/// When a body bag's personal space is asked, the placeable shall immediately answer apr_base's PerSpace at its
/// creature's appearance, 0.0 for a missing cell or no rules. [GetBodyBagPersonalSpace 0x0074CC30: 0x0074CC4D]
#[test]
fn a_body_bags_personal_space_is_its_creatures_or_0() {
    use crate::world::doors::get_body_bag_personal_space;
    assert_eq!(
        [
            get_body_bag_personal_space(&Looping, 7),
            get_body_bag_personal_space(&Looping, 8),
            get_body_bag_personal_space(&crate::game::NO_TABLES, 7)
        ],
        [0.5, 0.0, 0.0]
    );
}

/// When a placeable's use circle is asked, the placeable shall immediately answer its creature's PerSpace + 0.5 + the
/// slack + the user's space for a body bag, else 4 of the user's spaces. [MeleeRingSpot 0x0074F240:
/// 0x0074F2F9..0x0074F324; GetBodyBagPersonalSpace 0x0074CC30]
#[test]
fn a_placeables_use_circle_is_a_body_bags_creatures_size_or_four_spaces() {
    use crate::world::doors::{body_bag_radius, no_patch_radius, use_circle_radius};
    let (mut w, p) = made();
    assert_eq!(
        use_circle_radius(&crate::game::NO_TABLES, w.placeable(p), 0.5),
        no_patch_radius(0.5)
    );
    words(&mut w, p).container.lootable_object = Some(7_u32);
    assert_eq!(
        use_circle_radius(&crate::game::NO_TABLES, w.placeable(p), 0.5),
        body_bag_radius(0.0, 0.5)
    );
    assert!(
        body_bag_radius(1.0, 0.35) > body_bag_radius(0.3, 0.35),
        "a large corpse is not walked into"
    );
    assert!(
        body_bag_radius(0.3, 0.35) > no_patch_radius(0.35),
        "a small one's circle still reaches past the slack"
    );
}

/// bitm_base's `Projectile` by base item.
fn bitm(rows: &[(i32, i32)]) -> crate::test_support::TableRows {
    rows.iter()
        .fold(crate::test_support::TableRows::default(), |t, &(base, projectile)| {
            t.int(crate::game::items::BITM_BASE, "Projectile", base, projectile)
        })
}

/// When a placeable's animation loads a projectile, the placeable shall immediately make one, held and queued last, of
/// the first item it holds with a bitm_base Projectile. [OnAnimEventProjectileLoad 0x00751410: 0x00751454,
/// 0x0075146F..0x007514D2, 0x007514EB, 0x00751515, 0x00751536, 0x00751540, 0x00751549, 0x0075156C, 0x00751586]
#[test]
fn a_projectile_load_makes_one_of_the_first_item_with_a_projectile() {
    use crate::game::effects::projectiles::Phase;
    let load = |w: &mut World, data: &crate::test_support::TableRows, p: u32| {
        placeable_on_anim_event_projectile_load(&mut functions(w, data, None).game, p)
    };
    // No item, or none with a projectile (5 has 0, 6 no row): nothing made, nothing queued.
    let (mut w, p) = made();
    let data = bitm(&[(5, 0), (7, 3), (8, 4), (9, 11)]);
    for base in [None, Some(5), Some(6)] {
        if let Some(b) = base {
            held_item(&mut w, p, b);
        }
        let before = w.ids().len();
        assert_eq!(load(&mut w, &data, p), None, "{base:?}");
        assert_eq!(w.ids().len(), before);
        assert!(w.loaded_shots(p).unwrap().queue.is_empty());
    }
    // 5 passed over, 7 the one, 8 never read.
    held_item(&mut w, p, 7);
    let item = held_item(&mut w, p, 8);
    w.script_state_mut(item)
        .unwrap()
        .locals
        .ints
        .insert("ITEM_CRUST".into(), 42);
    let before = w.loaded_shots(p).unwrap().clone();
    let first = load(&mut w, &data, p).unwrap();
    let shot = w.projectile(first).cloned().unwrap();
    let area = w.place(p).unwrap().area;
    assert_eq!(
        (seen(&w, first).kind, w.place(first).unwrap().area),
        (ObjectType::Projectile, area)
    );
    assert_eq!((shot.kind, shot.base_item, shot.owner, shot.crust), (3, 7, p, 0));
    assert_eq!(
        (shot.phase, shot.target, shot.event_target),
        (Phase::Held, OBJECT_INVALID, OBJECT_INVALID)
    );
    let second = load(&mut w, &data, p).unwrap();
    let loaded = w.loaded_shots(p).unwrap();
    assert_eq!(loaded.queue, [first, second], "each at the back");
    assert_eq!(loaded.look_loaded, before.look_loaded, "the look-at untouched");
    assert_eq!(loaded.look_parts, before.look_parts);
    // The crust is the chosen item's ITEM_CRUST.
    let (mut w, p) = made();
    let item = held_item(&mut w, p, 9);
    w.script_state_mut(item)
        .unwrap()
        .locals
        .ints
        .insert("ITEM_CRUST".into(), 42);
    let id = load(&mut w, &data, p).unwrap();
    assert_eq!(w.projectile(id).map(|s| (s.kind, s.crust)), Some((11, 42)));
}

/// After a placeable loads a projectile, the projectile manager shall never fly, land or unqueue it through its
/// updates. [OnAnimEventProjectileLoad 0x00751410; CProjectile 0x007E857A, 0x007E84C4, 0x007E8568;
/// CProjectile::Update 0x007E9630]
#[test]
fn a_loaded_projectile_is_held_through_the_projectiles_updates() {
    use crate::game::effects::projectiles::{Phase, fly_projectiles};
    let (mut w, p) = made();
    held_item(&mut w, p, 9);
    let id = placeable_on_anim_event_projectile_load(&mut functions(&mut w, &bitm(&[(9, 11)]), None).game, p).unwrap();
    let at = w.place(id).unwrap().position;
    for _ in 0..3 {
        w.clock_mut().now += 0.5;
        fly_projectiles(&mut w, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
    }
    assert!(w.next_due().is_none());
    assert_eq!(w.projectile(id).map(|s| s.phase), Some(Phase::Held));
    assert_eq!(
        (w.place(id).unwrap().position, &w.loaded_shots(p).unwrap().queue),
        (at, &vec![id])
    );
}
