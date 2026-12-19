//! An area's creature pools: opened by a script in the loading mode, filled at the load with parked creatures, lent out
//! by CreateObject, reset when taken and freed when deactivated, and restored from a save.

use super::*;
use crate::gui::GameMode;
use crate::scripting::value::OBJECT_INVALID;
// CreatePoolCreatures (0x00687570) supplies this position to the template factory.
const PARKING: Vec3 = Vec3::new(65505.0, 65505.0, 0.0);

/// CreateObject of a creature from the template "hurlock" at [`spot`] in `area`, every template loading: what it made.
fn hurlock(w: &mut World, area: u32) -> u32 {
    create(
        w,
        Some(&crate::test_support::EveryTemplate),
        Made::of(CREATURE_BIT, "hurlock"),
        spot(area),
    )
}

/// CreateMeleeRings (0x006AC2A0) builds the rings at model creation. The first attack
/// can query them before any claim has tried to initialise them.
#[test]
fn script_created_creatures_have_melee_rings_before_the_first_attack() {
    let (mut w, area) = creating_world();
    // Inspect the actual model state. Asking for a claim can build rings for test fixtures.
    let direct = hurlock(&mut w, area);
    assert!(w.creature_data(direct).melee_rings.built());

    in_mode(&mut w, GameMode::Loading);
    assert!(create_pool(&mut w, area, "hurlock", 1));
    make_pool_creatures(&mut w, area, false);
    let parked = pool_slots(&w, area, "hurlock").expect("pool")[0];
    assert!(w.creature_data(parked).melee_rings.built());
    in_mode(&mut w, GameMode::Explore);
    assert_eq!(hurlock(&mut w, area), parked);
    assert!(w.creature_data(parked).melee_rings.built());
}

/// A row of CreatePool: the mode, the template and size asked, and whether a pool of that many empty slots is opened.
struct Opened {
    name: &'static str,
    loading: bool,
    template: &'static str,
    size: i32,
    opened: bool,
}

/// When a script asks CreatePool, the area shall immediately open that many empty slots under the template's lower-case
/// name, only in the loading mode, for a size of 1 to 50 taken unsigned. [`CCArea::CreatePool` 0x00687410: `CMP EAX,9`
/// 0x00687453, `JZ` 0x00687462, `CMP EBP,0x32`/`JA` 0x00687468, the slots 0x006874E3..0x00687514, `MOV AL,1`
/// 0x00687538]
#[test]
fn create_pool_opens_its_empty_slots_in_the_loading_mode_for_1_to_50() {
    #[rustfmt::skip]
    let rows = [
        Opened { name: "outside the loading mode", loading: false, template: "wolf.utc", size: 3, opened: false },
        Opened { name: "a size of 0", loading: true, template: "wolf.utc", size: 0, opened: false },
        Opened { name: "a size of 51", loading: true, template: "wolf.utc", size: 51, opened: false },
        Opened { name: "a size of -1, unsigned", loading: true, template: "wolf.utc", size: -1, opened: false },
        Opened { name: "a size of 50", loading: true, template: "wolf.utc", size: 50, opened: true },
        Opened { name: "a size of 1", loading: true, template: "bear.utc", size: 1, opened: true },
        Opened { name: "a name in upper case", loading: true, template: "Hurlock.UTC", size: 4, opened: true },
    ];
    for row in rows {
        let (mut w, area) = world();
        in_mode(
            &mut w,
            if row.loading {
                GameMode::Loading
            } else {
                GameMode::Explore
            },
        );
        assert_eq!(
            create_pool(&mut w, area, row.template, row.size),
            row.opened,
            "{}",
            row.name
        );
        let want = row.opened.then(|| empty_slots(row.size as usize));
        assert_eq!(pool_slots(&w, area, &row.template.to_lowercase()), want, "{}", row.name);
    }
}

/// If a script asks CreatePool for a template the area pools already, by its lower-case name with its extension, then
/// the area shall immediately refuse it, another area's pools and names apart. [`CCArea::CreatePool` 0x00687410: the
/// key's `count` 0x0068749B over `ResRef::ToString` 0x00A29EE0, `this`+0x1D0 at 0x00687492]
#[test]
fn create_pool_refuses_a_template_the_area_pools_already() {
    let (mut w, here) = world();
    in_mode(&mut w, GameMode::Loading);
    let there = area(&mut w, "there");
    assert!(create_pool(&mut w, here, "wolf.utc", 2));
    assert!(create_pool(&mut w, here, "bear.utc", 1));
    let member = object(&mut w, here, ObjectType::Creature, "c", Vec3::ZERO);
    with_pool_ref(&mut w, member, "wolf.utc", None);
    rejoins_pool(&mut w, here, member);
    assert!(!create_pool(&mut w, here, "Wolf.UTC", 5));
    assert!(!create_pool(&mut w, here, "wolf.utc", 1));
    let mut kept = empty_slots(2);
    kept.push(member);
    assert_eq!(
        pool_slots(&w, here, "wolf.utc"),
        Some(kept),
        "the pool kept, its member after its slots"
    );
    assert!(
        create_pool(&mut w, here, "wolf", 1),
        "without the extension, another pool"
    );
    assert!(create_pool(&mut w, there, "wolf.utc", 2), "another area's map");
    assert_eq!(pool_slots(&w, there, "wolf.utc"), Some(empty_slots(2)));
    assert_eq!(pool_slots(&w, here, "bear.utc"), Some(empty_slots(1)));
    assert_eq!(pool_slots(&w, there, "bear.utc"), None);
}

/// A row of a pool creature made at the load: the template the script opened the pool with, and the tags of its slots.
struct Filled {
    name: &'static str,
    opened_as: &'static str,
    size: i32,
    tags: &'static [&'static str],
}

/// When an area's pool creatures are made at the load, the area shall immediately fill each empty slot with a creature
/// of the pool's template, tagged by stem and slot, parked, inactive, available. [`CCArea::CreatePoolCreatures`
/// 0x00687570: 0x0068769F, 0x006876BB, 0x0068770A, `Left(len - 4)` 0x004C30F0, `SetTag` 0x00696590, 0x00B07ECC at
/// 0x006875B0, `Ensure` 0x0069FCC0, `SetActive(0)` 0x00687792]
#[test]
fn the_loads_pool_creatures_are_parked_inactive_and_available_in_each_empty_slot() {
    #[rustfmt::skip]
    let rows = [
        Filled { name: "one slot", opened_as: "wolf.utc", size: 1, tags: &["pool_wolf0"] },
        Filled { name: "three slots, opened in another case", opened_as: "Wolf.UTC", size: 3, tags: &["pool_wolf0", "pool_wolf1", "pool_wolf2"] },
    ];
    for row in rows {
        let (mut w, area) = world();
        in_mode(&mut w, GameMode::Loading);
        assert!(create_pool(&mut w, area, row.opened_as, row.size), "{}", row.name);
        make_pool_creatures(&mut w, area, true);
        let slots = pool_slots(&w, area, "wolf.utc").expect("the pool");
        let tags: Vec<String> = slots.iter().map(|&id| tag_of(&w, id)).collect();
        assert_eq!(tags, row.tags, "{}", row.name);
        for &id in &slots {
            assert_eq!(
                game_object(&w, id).map(|(_, kind)| (kind, resref_of(&w, id))),
                Some((ObjectType::Creature, "wolf.utc".to_owned())),
                "{}",
                row.name
            );
            let at = position_of(&w, id);
            assert_eq!(
                (at.x, at.y, is_active(&w, id)),
                (PARKING.x, PARKING.y, false),
                "{}: parked",
                row.name
            );
            assert_eq!(pool_ref(&w, id), Some(("wolf.utc".to_owned(), true)), "{}", row.name);
        }
        assert!(slots.windows(2).all(|p| p[0] < p[1]), "{}: slot 0 made first", row.name);
        let made = object_count(&w);
        make_pool_creatures(&mut w, area, true);
        assert_eq!(
            (object_count(&w), pool_slots(&w, area, "wolf.utc")),
            (made, Some(slots)),
            "{}: again, nothing",
            row.name
        );
    }
    let (mut w, area) = world();
    in_mode(&mut w, GameMode::Loading);
    assert!(create_pool(&mut w, area, "wolf.utc", 1));
    make_pool_creatures(&mut w, area, false);
    let id = pool_slots(&w, area, "wolf.utc").expect("the pool")[0];
    assert_eq!(
        position_of(&w, id),
        PARKING,
        "made at the parking place, no ground under it"
    );
}

/// When an area's pool creatures are made at the load, the area shall immediately pass over a filled slot, leave empty
/// a template's that does not load, and make none for another area's pools. [`CCArea::CreatePoolCreatures` 0x00687570:
/// `JNZ` 0x006876A2, `JZ` 0x006876C4, `this`+0x1D0 at 0x006875D7, the count at +0x1DC `JZ` 0x006875D1]
#[test]
fn the_load_fills_only_this_areas_empty_slots_of_templates_that_load() {
    let (mut w, area) = world();
    in_mode(&mut w, GameMode::Loading);
    let other = super::area(&mut w, "other");
    let made = object_count(&w);
    make_pool_creatures(&mut w, area, true);
    assert_eq!(object_count(&w), made, "no pools: nothing made");
    assert!(create_pool(&mut w, area, "wolf.utc", 1));
    assert!(create_pool(&mut w, area, "bear.utc", 2));
    assert!(create_pool(&mut w, other, "wolf.utc", 1));
    let old = object(&mut w, area, ObjectType::Creature, "old_wolf", Vec3::ZERO);
    with_pool_ref(&mut w, old, "wolf.utc", None);
    rejoins_pool(&mut w, area, old);
    make_pool_creatures(&mut w, area, true);
    let wolves = pool_slots(&w, area, "wolf.utc").expect("the pool");
    assert_eq!(wolves[1], old, "a filled slot passed over");
    assert_eq!(tag_of(&w, old), "old_wolf");
    assert!(exists(&w, wolves[0]));
    assert_eq!(
        pool_slots(&w, area, "bear.utc"),
        Some(empty_slots(2)),
        "bear.utc does not load"
    );
    assert_eq!(
        pool_slots(&w, other, "wolf.utc"),
        Some(empty_slots(1)),
        "another area's pool"
    );
}

/// A row of the pools' walk: the templates opened, in the order opened, and the order their creatures are made.
struct Walked {
    name: &'static str,
    opened: &'static [&'static str],
    made: &'static [&'static str],
}

/// When an area's pool creatures are made at the load, the area shall make them in the pool map's order: one bucket in
/// key order below five keys, past its growth by bucket (CRC-32 low bit), then key. [`CCArea:: CreatePoolCreatures`
/// 0x00687570 over `stdext::hash_map` 0x00849EA0, 0x004C6E40, the growth `FUN_004C6A50` 0x004C6A5B; `Crc32Wide`
/// 0x004CA9A0]
#[test]
fn the_pool_creatures_are_made_in_the_pool_maps_order() {
    #[rustfmt::skip]
    let rows = [
        Walked { name: "three pools, one bucket", opened: &["charlie", "alpha", "bravo"], made: &["alpha", "bravo", "charlie"] },
        Walked { name: "five pools, grown", opened: &["delta", "alpha", "echo", "bravo", "charlie"], made: &["charlie", "echo", "alpha", "bravo", "delta"] },
    ];
    for row in rows {
        let (mut w, area) = world();
        in_mode(&mut w, GameMode::Loading);
        for name in row.opened {
            assert!(create_pool(&mut w, area, name, 1), "{}", row.name);
        }
        make_pool_creatures(&mut w, area, false);
        let mut by_id: Vec<(u32, &str)> = row
            .opened
            .iter()
            .map(|&n| (pool_slots(&w, area, n).expect("the pool")[0], n))
            .collect();
        by_id.sort_unstable();
        let order: Vec<&str> = by_id.into_iter().map(|(_, n)| n).collect();
        assert_eq!(order, row.made, "{}", row.name);
    }
}

/// When CreateObject asks for a template the controlled creature's area pools, the area shall immediately lend the
/// pool's first available member, made unavailable, and make nothing. [`CCArea::CreateObject` 0x00687830: 0x0068789F,
/// `GetAvailable` 0x0069E310, `SetAvailable` 0x0069E300, 0x006878DE.. 0x006878E7; `CResRef::SetFromWString` 0x00A2A220]
#[test]
fn create_object_hands_over_the_first_available_member_of_the_pool() {
    let (mut w, area, [first, second]) = pooled();
    let made = object_count(&w);
    assert_eq!(hurlock(&mut w, area), first);
    assert_eq!(
        (is_active(&w, first), position_of(&w, first), available(&w, first)),
        (true, spot(area).position, false)
    );
    assert_eq!(
        create(
            &mut w,
            Some(&crate::test_support::EveryTemplate),
            Made::of(CREATURE_BIT, "HURLOCK"),
            spot(area)
        ),
        second,
        "the name in any case"
    );
    assert_eq!(hurlock(&mut w, area), OBJECT_INVALID, "exhausted");
    assert_eq!(object_count(&w), made, "nothing made");
    let (mut w, area, [first, _]) = pooled();
    let inactive = Made {
        active: false,
        ..Made::of(CREATURE_BIT, "hurlock")
    };
    assert_eq!(
        create(&mut w, Some(&crate::test_support::EveryTemplate), inactive, spot(area)),
        first
    );
    assert!(!is_active(&w, first), "bSpawnActive 0 leaves it inactive");
    let (mut w, area, [first, _]) = pooled();
    assert_eq!(
        create(
            &mut w,
            Some(&crate::test_support::EveryTemplate),
            Made::of(PLACEABLE_BIT, "hurlock"),
            spot(area)
        ),
        first,
        "a placeable asked"
    );
    let (mut w, area, [first, second]) = pooled();
    destroyed(&mut w, first);
    assert_eq!(hurlock(&mut w, area), second, "a gone slot passed over");
    let (mut w, area, [first, second]) = pooled();
    pool_available(&mut w, first, false);
    assert_eq!(hurlock(&mut w, area), second, "an unavailable one passed over");
}

/// When CreateObject asks for a template by a name with its extension, the area shall immediately make a new object and
/// lend no member of the pool of the name without it. [`CCArea::CreateObject` 0x00687830: 0x00687886, 0x00687896,
/// `ResRef::ToString` 0x00A29EE0]
#[test]
fn a_pool_is_found_by_its_name_with_the_extension_kept() {
    let (mut w, area, [first, second]) = pooled();
    let made = create(
        &mut w,
        Some(&crate::test_support::EveryTemplate),
        Made::of(CREATURE_BIT, "hurlock.utc"),
        spot(area),
    );
    assert!(![OBJECT_INVALID, first, second].contains(&made));
    assert!(available(&w, first) && available(&w, second));
}

/// When CreateObject takes a pooled creature, the object shall immediately keep a non-zero bNoPermDeath on it and none
/// for zero, and a creature made new keeps none. [`CREATEOBJECT` 0x00669550: +0xBD8 kept at 0x0066977A]
#[test]
fn a_pooled_creature_alone_keeps_a_non_zero_no_perm_death() {
    let (mut w, area, [first, second]) = pooled();
    let keeping = Made {
        no_perm_death: 1,
        ..Made::of(CREATURE_BIT, "hurlock")
    };
    assert_eq!(
        create(&mut w, Some(&crate::test_support::EveryTemplate), keeping, spot(area)),
        first
    );
    assert_eq!(state_of(&w, first, "creature.profile.no_permanent_death"), Some(1));
    assert_eq!(hurlock(&mut w, area), second);
    assert_eq!(state_of(&w, second, "creature.profile.no_permanent_death"), Some(0));
    let new = create(
        &mut w,
        Some(&crate::test_support::EveryTemplate),
        Made {
            no_perm_death: 1,
            ..Made::of(CREATURE_BIT, "wolf")
        },
        spot(area),
    );
    assert_ne!(new, OBJECT_INVALID);
    assert_eq!(state_of(&w, new, "creature.profile.no_permanent_death"), Some(0));
}

/// When a pooled creature is deactivated, the area shall immediately make it available again, unless its head is gone,
/// so CreateObject lends it next. [`CCCreature::SetActive` 0x006B5D90 -> `SetAvailable` 0x0069E300; the appearance's
/// +0x5D]
#[test]
fn a_deactivated_pooled_creature_is_lent_again_unless_beheaded() {
    let (mut w, area, [first, second]) = pooled();
    for _ in 0..2 {
        hurlock(&mut w, area);
    }
    assert!(
        is_active(&w, second) && !available(&w, second),
        "active is not available"
    );
    decapitated(&mut w, second);
    deactivated(&mut w, first);
    deactivated(&mut w, second);
    assert_eq!((available(&w, first), available(&w, second)), (true, false));
    assert_eq!(hurlock(&mut w, area), first);
}

/// When a pooled corpse's decay ends, the area shall immediately deactivate it and so free it for the pool, never
/// destroy it. [`CCCreature::UpdateCorpseDecay` 0x006BC670 ends with slot 0x140(0); `DecayCorpse` 0x006B98E0 skips a
/// pool reference]
#[test]
fn a_pooled_corpse_is_freed_at_the_end_of_its_decay_and_never_destroyed() {
    let (mut w, area, [first, _]) = pooled();
    assert_eq!(hurlock(&mut w, area), first);
    decayed(&mut w, first);
    assert!(exists(&w, first), "not destroyed");
    assert_eq!((is_active(&w, first), available(&w, first)), (false, true));
    assert_eq!(hurlock(&mut w, area), first);
}

/// A row of a pooled creature's reset: whether it was taken, and the team, health and idle plays it ends with.
struct Reset {
    name: &'static str,
    pooled: bool,
    taken: bool,
    team: i32,
    health: f32,
    plays: usize,
}

/// When CreateObject's reset runs on a creature taken from its pool, the area shall immediately set its health and
/// property 8 to their totals, its team to its original, and ask the idle row once. [`CCCreature:: ResetPooledCreature`
/// 0x006AB900: 0x006AB911, 0x006AB91E, 0x006AB962..0x006AB98A, 0x006AB9AD..0x006AB9D5, 0x006AB9FB, 0x006ABA05,
/// 0x006ABA30]
#[test]
fn a_taken_pooled_creature_is_reset_to_its_totals_and_original_team() {
    #[rustfmt::skip]
    let rows = [
        Reset { name: "taken", pooled: true, taken: true, team: 2, health: 50.0, plays: 1 },
        Reset { name: "still available", pooled: true, taken: false, team: 7, health: 5.0, plays: 0 },
        Reset { name: "no pool reference", pooled: false, taken: true, team: 7, health: 5.0, plays: 0 },
    ];
    for row in rows {
        let (mut w, area, [id, _]) = pooled();
        let c = if row.pooled {
            id
        } else {
            object(&mut w, area, ObjectType::Creature, "c", Vec3::ZERO)
        };
        teams(&mut w, c, 7, 2);
        with_property(&mut w, c, crate::game::combat::HEALTH, 50.0, 5.0);
        with_property(&mut w, c, 8, 12.0, 3.0);
        if row.taken {
            reset_taken(&mut w, c);
        } else {
            reset_untaken(&mut w, c);
        }
        assert_eq!(team_now(&w, c), row.team, "{}", row.name);
        assert_eq!(
            current_of(&w, c, crate::game::combat::HEALTH),
            Some(row.health),
            "{}",
            row.name
        );
        let eight = if row.plays == 1 { 12.0 } else { 3.0 };
        assert_eq!(current_of(&w, c, 8), Some(eight), "{}", row.name);
        assert_eq!(
            idle_plays(&w).iter().filter(|&&p| p == c).count(),
            row.plays,
            "{}",
            row.name
        );
    }
    let (mut w, _, [id, _]) = pooled();
    health_row_only(&mut w);
    teams(&mut w, id, 7, 2);
    with_property(&mut w, id, crate::game::combat::HEALTH, 50.0, 5.0);
    reset_taken(&mut w, id);
    assert_eq!(current_of(&w, id, 8), None, "nothing stored for a property it lacks");
    assert_eq!(
        (team_now(&w, id), current_of(&w, id, crate::game::combat::HEALTH)),
        (2, Some(50.0))
    );
    assert_eq!(idle_plays(&w), [id]);
}

/// A row of a reset's team: where the taken creature is, and its team and the area's team-2 list after.
struct ResetTeam {
    name: &'static str,
    in_area: Option<bool>,
    team: i32,
}

/// When a taken pooled creature is reset in an area, the area shall immediately move it to the end of its original
/// team's list, and keep its team where its area id names no area or none. [`CCCreature::ResetPooledCreature`
/// 0x006AB900: 0x006AB9EA (`GetArea` 0x00695CD0), `RemoveObjectFromTeam` and `AddObjectToTeam` 0x006AB9F6..0x006ABA0B]
#[test]
fn a_reset_puts_the_creature_at_the_end_of_its_original_team_in_an_area() {
    #[rustfmt::skip]
    let rows = [
        ResetTeam { name: "in its area", in_area: Some(true), team: 2 },
        ResetTeam { name: "its area id naming the hero", in_area: Some(false), team: 7 },
        ResetTeam { name: "in no area", in_area: None, team: 7 },
    ];
    for row in rows {
        let (mut w, area, [id, _]) = pooled();
        match row.in_area {
            Some(true) => team_changed(&mut w, id, 7),
            Some(false) => {
                let hero = w.hero();
                enter(&mut w, id, hero);
            }
            None => enter(&mut w, id, OBJECT_INVALID),
        }
        teams(&mut w, id, 7, 2);
        reset_taken(&mut w, id);
        assert_eq!(team_now(&w, id), row.team, "{}", row.name);
        assert_eq!(idle_plays(&w), [id], "{}", row.name);
        if row.in_area == Some(true) {
            assert_eq!(team_list(&w, area, 2), [id], "{}", row.name);
            assert!(team_list(&w, area, 7).is_empty(), "{}", row.name);
        }
    }
    let (mut w, area, [id, _]) = pooled();
    let other = object(&mut w, area, ObjectType::Creature, "other", Vec3::ZERO);
    // Both teams 2, as a template's or an instance's read leaves them.
    for o in [id, other] {
        team_changed(&mut w, o, 2);
        teams(&mut w, o, 2, 2);
    }
    assert_eq!(hurlock(&mut w, area), id);
    assert_eq!(team_now(&w, id), 2, "the original the read gave");
    assert_eq!(team_list(&w, area, 2), [other, id], "the end of the list");
    assert_eq!(idle_plays(&w), [id, id], "CreateObject and its handler each reset it");
}

/// When CreateObject takes a pooled corpse, the area shall immediately give it back its health and the team it began
/// with, alive. [`CCCreature::ResetPooledCreature` 0x006AB900, the health handler's revival]
#[test]
fn a_taken_corpse_is_alive_again_with_its_original_team() {
    let (mut w, area, [first, _]) = pooled();
    teams(&mut w, first, 7, 2);
    health_total(&mut w, first, 30.0);
    dead(&mut w, first);
    assert_eq!(hurlock(&mut w, area), first);
    assert!(!is_dead(&w, first));
    assert_eq!(team_now(&w, first), 2);
}

/// A host whose templates all load and whose ground is at [`RAISED`] everywhere.
struct RaisedGround;

/// The height of [`RaisedGround`]'s ground.
const RAISED: f32 = 2.0;

impl crate::world::game::Data for RaisedGround {
    fn object_template(&self, _: &str) -> Option<crate::world::game::ObjectTemplate> {
        Some(crate::world::game::ObjectTemplate::default())
    }
    fn ground_height(&self, _: &World, _: Vec3) -> Option<f32> {
        Some(RAISED)
    }
}

/// When CreateObject takes a pooled creature, it shall put it by `SetPosition`: a member a script's team call made
/// active where it is parked has a physics controller and is snapped to the ground under the place asked; an inactive
/// one has none and is put at the place as given, its z the location's. [`CCArea::CreateObject` 0x00687830:
/// `CCObject::SetPosition(location, 0)` 0x00695540 -> `CCCreature::OnPositionChanged` 0x006B5EF0, the controller's
/// test at 0x006B5F06, `SnapToGround(0)` 0x006B1790]
#[test]
fn a_taken_pooled_creature_is_put_by_set_position() {
    for (case, active_where_parked, z) in [
        ("active where it is parked", true, RAISED),
        ("inactive", false, spot(0).position.z),
    ] {
        let (mut w, area, [first, _]) = pooled();
        if active_where_parked {
            w.set_active(first, true);
        }
        // Asked inactive, so the activation's own snap (`CreatePhysicsController` 0x006B1ED0) is not what places it.
        let asked = Made {
            active: false,
            ..Made::of(CREATURE_BIT, "hurlock")
        };
        assert_eq!(create(&mut w, Some(&RaisedGround), asked, spot(area)), first, "{case}");
        let at = w.place(first).unwrap().position;
        let wanted = spot(area).position;
        assert_eq!((at.x, at.y, at.z), (wanted.x, wanted.y, z), "{case}");
    }
}

/// A host whose templates all load and whose idle row's clip holds a gob track where `.0` says.
struct IdleClip(bool);

impl crate::world::game::Data for IdleClip {
    fn object_template(&self, _: &str) -> Option<crate::world::game::ObjectTemplate> {
        Some(crate::world::game::ObjectTemplate::default())
    }
    fn row_root_clip(&self, _: &World, _: u32, row: i32) -> Option<crate::ai::movement::root_motion::Clip> {
        struct Sway;
        impl crate::ai::movement::root_motion::GobClip for Sway {
            fn length(&self) -> f32 {
                1.0
            }
            fn translation_at(&self, seconds: f32) -> Option<Vec3> {
                Some(Vec3::new(seconds, 0.0, 0.0))
            }
            fn rotation_at(&self, _: f32) -> Option<crate::math::Quat> {
                Some(crate::math::Quat::IDENTITY)
            }
        }
        (self.0 && row == crate::game::performing::PAUSE_ROW)
            .then(|| crate::ai::movement::root_motion::Clip(std::sync::Arc::new(Sway)))
    }
}

/// When CreateObject takes a pooled creature, the idle row its reset plays shall begin the creature's root motion anew
/// where the creature is put: a clip it held before (a knockback's, begun at the parking place while a script's team
/// call had it active there, out of the scene and so never stepped to its end) is let go where the idle row's clip has
/// no gob track, and the idle row's clip is held where it has one, named by its row, so nothing carries the creature
/// back to the parking place once it is shown; and the creature lets go of its pair. [`CCCreature::
/// ResetPooledCreature` 0x006AB900 `Play(1, 1.0, -1.0, 1)` at 0x006ABA30, run by `CCArea::CreateObject` 0x00687830
/// before its SetPosition and by `CREATEOBJECT` 0x00669550 after its SetActive; `CCCreature::Play` 0x006AA7E0:
/// `CCObject::Play` 0x0069B3D0 -> `PlayOnAnimBase` 0x006958F0 with its root motion byte set -> `PlayCurrentAnimation`
/// 0x00A5F9C0 -> `RootMotion::Start` 0x00A65BD0 (the clip kept only with a gob track, `AnimClip::HasGobAnim`
/// 0x00A38F20), then `RootMotion::Init` 0x00A65C80; `SetRate(0)` 0x006AA83B and `StopPartnerRate` 0x006AA842]
#[test]
fn a_taken_pooled_creatures_root_motion_begins_anew_where_it_is_put() {
    let pause = crate::game::performing::PAUSE_ROW;
    for (case, idle_holds_a_track) in [
        ("an idle row with no gob track", false),
        ("an idle row holding one", true),
    ] {
        let (mut w, area, [first, second]) = pooled();
        // Active where it is parked, as `UT_TeamAppears` leaves a pool's member of the team it names: still
        // available, holding the clip a knockback began there, bound to the creature that knocked it.
        w.set_active(first, true);
        assert!(
            available(&w, first),
            "{case}: fixture: an activation leaves it available"
        );
        w.creature_data_mut(first).root_motion = crate::ai::movement::root_motion::holding_a_clip();
        w.sync_align_mut(first).unwrap().partner = Some(second);
        let r = w.sync_align_mut(first).unwrap().record_mut();
        (r.creature, r.rate) = (Some(second), 3.0);
        let r = w.sync_align_mut(second).unwrap().record_mut();
        (r.creature, r.rate) = (Some(first), 3.0);
        assert!(
            w.sync_rate_runs(first) && w.sync_rate_runs(second),
            "{case}: fixture: paired"
        );
        let made = create(
            &mut w,
            Some(&IdleClip(idle_holds_a_track)),
            Made::of(CREATURE_BIT, "hurlock"),
            spot(area),
        );
        assert_eq!(made, first, "{case}: the first available");
        let at = w.place(first).unwrap().position;
        assert_eq!(at, spot(area).position, "{case}: put where CreateObject asked");
        let record = &w.creature(first).unwrap().root_motion;
        assert_eq!(
            record.is_root_motion_clip_held(),
            idle_holds_a_track,
            "{case}: the clip held"
        );
        assert_eq!(
            record.clip_row(),
            idle_holds_a_track.then_some(pause),
            "{case}: named by its row"
        );
        assert_eq!(
            record.origin(),
            at,
            "{case}: from where it was put, not the parking place"
        );
        assert!(
            !w.sync_rate_runs(first) && !w.sync_rate_runs(second),
            "{case}: the pair let go"
        );
    }
    // A creature the pool does not hold, and one still available, are played nothing: their records stay.
    let (mut w, _, [id, _]) = pooled();
    w.creature_data_mut(id).root_motion = crate::ai::movement::root_motion::holding_a_clip();
    reset_untaken(&mut w, id);
    assert!(w.creature(id).unwrap().root_motion.is_root_motion_clip_held());
}

/// When an area's load restores its saved pool members, the area shall immediately append each to its pool once, in the
/// load's order, with its saved available byte, or available where none was. [`CCArea::AddPooledObject` 0x00687360:
/// `FindOrAppend` 0x0076B540, `count` 0x005066E0; `CreaturePool::CreaturePool` 0x0069F870; field 0x405F]
#[test]
fn a_saves_pool_members_rejoin_in_load_order_with_their_availability() {
    let (mut w, area) = creating_world();
    let ids = [1.0, 2.0, 3.0].map(|x| object(&mut w, area, ObjectType::Creature, "pool_ghoul", Vec3::new(x, 1.0, 0.0)));
    for (id, saved) in ids.into_iter().zip([Some(false), None, Some(true)]) {
        with_pool_ref(&mut w, id, "ghoul", saved);
        rejoins_pool(&mut w, area, id);
        rejoins_pool(&mut w, area, id);
    }
    assert_eq!(
        pool_slots(&w, area, "Ghoul"),
        Some(ids.to_vec()),
        "appended once, in order"
    );
    assert_eq!(
        create(
            &mut w,
            Some(&crate::test_support::EveryTemplate),
            Made::of(CREATURE_BIT, "ghoul"),
            spot(area)
        ),
        ids[1]
    );
    in_mode(&mut w, GameMode::Loading);
    assert!(!create_pool(&mut w, area, "ghoul", 5), "the area's pool exists");
    let there = super::area(&mut w, "there");
    let elsewhere = object(&mut w, there, ObjectType::Creature, "d", Vec3::ZERO);
    with_pool_ref(&mut w, elsewhere, "ghoul", None);
    rejoins_pool(&mut w, there, elsewhere);
    assert_eq!(
        pool_slots(&w, there, "ghoul"),
        Some(vec![elsewhere]),
        "only that area's pool of the name"
    );
    assert_eq!(pool_slots(&w, area, "ghoul"), Some(ids.to_vec()));
    let unnamed = object(&mut w, area, ObjectType::Creature, "e", Vec3::ZERO);
    with_pool_ref(&mut w, unnamed, "", None);
    rejoins_pool(&mut w, area, unnamed);
    assert_eq!(pool_slots(&w, area, ""), None, "an empty name joins none");
    let plain = object(&mut w, area, ObjectType::Creature, "hurlock", Vec3::ZERO);
    rejoins_pool(&mut w, area, plain);
    assert_eq!(pool_slots(&w, area, "hurlock"), None, "no pool reference joins none");
}

/// When a pooled creature's reference is ensured again under another name, the area shall immediately keep the
/// reference it has, its name and its available byte. [`CreaturePoolRef::Ensure` 0x0069FCC0: `JNZ` 0x0069FCE7]
#[test]
fn a_pool_reference_once_made_keeps_its_name_and_availability() {
    let (mut w, area) = creating_world();
    let c = object(&mut w, area, ObjectType::Creature, "ghoul", Vec3::ZERO);
    assert_eq!(
        (pool_ref(&w, c), available(&w, c)),
        (None, false),
        "no reference: not available"
    );
    pool_available(&mut w, c, true);
    assert_eq!(pool_ref(&w, c), None, "setting it makes none");
    with_pool_ref(&mut w, c, "arl101cr_Undead.utc", None);
    assert_eq!(
        pool_ref(&w, c),
        Some(("arl101cr_Undead.utc".to_owned(), true)),
        "named as given, available"
    );
    with_pool_ref(&mut w, c, "x", Some(false));
    with_pool_ref(&mut w, c, "wolf", None);
    assert_eq!(pool_ref(&w, c), Some(("arl101cr_Undead.utc".to_owned(), false)));
}

/// When a script asks GetResRef of a pooled creature, the object shall immediately answer its pool's resource as
/// CreatePool had it, extension and all, and a creature of no pool its template's name. [`GetResRef` 0x006594E0 reading
/// +0x1CC; `CCCreature::LoadTemplate` 0x006A27B0]
#[test]
fn a_pooled_creatures_resref_is_its_pools_resource() {
    let (mut w, area) = creating_world();
    let plain = hurlock(&mut w, area);
    in_mode(&mut w, GameMode::Loading);
    assert!(create_pool(&mut w, area, "Hurlock.UTC", 1));
    make_pool_creatures(&mut w, area, false);
    let member = pool_slots(&w, area, "hurlock.utc").expect("pool")[0];
    assert_eq!(get_resref(&mut w, plain, plain), text("hurlock"));
    assert_eq!(get_resref(&mut w, plain, member), text("hurlock.utc"));
}

/// ResetPooledCreature 0x006AB900 plays pause (0x006AA7E0). Starting a stationary pause
/// (RootMotion::Start 0x00A65BD0) must release the previous incarnation's gob.
#[test]
fn clip_sites_pool_reset_releases_the_old_gob() {
    let (mut w, _, [id, _]) = pooled();
    w.made_part(id, crate::animation::playing::PlayingRows::default)
        .unwrap()
        .play(148, None);
    w.creature_data_mut(id).root_motion = crate::ai::movement::root_motion::holding_a_clip().of_row(148);
    reset_taken(&mut w, id);
    assert_eq!(idle_plays(&w), [id]);
    assert!(!w.creature_data(id).root_motion.is_root_motion_clip_held());
}
