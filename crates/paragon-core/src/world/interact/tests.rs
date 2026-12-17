use super::*;
use crate::game::commands::CommandData;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// A living creature shown in its room, active and interactive, in combat mode: not controlled, not hostile, not in
/// the party, its combat word 0, so `CCCreature::CanGlow` (0x006AD200) answers false for it until one of them
/// changes.
fn glow_world() -> (World, u32) {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    w.set_dead_for_test(c, false);
    w.model_state_mut(c).unwrap().shown_in_room = true;
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Combat);
    (w, c)
}

/// A body bag's state controller: every state offers Action0 (`CCPlaceable::GetAction` 0x0074C720 non-zero).
fn bag_tables() -> crate::test_support::Placeables {
    use crate::test_support::ANY;
    crate::test_support::Placeables::default().state(ANY, ANY, [3, 0, 0, 0, 0, 0, 0])
}

/// Gives `c` a body bag holding one item; the bag.
fn give_bag_with_an_item(w: &mut World, c: u32) -> u32 {
    let bag = w.add(ObjectType::Placeable, "bag", "bag", w.module(), Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    w.holdings_mut(bag).unwrap().inventory.push(item);
    w.creature_data_mut(c).corpse.body_bag = Some(bag);
    bag
}

/// Makes `c` controlled, the reason `CCCreature::CanGlow` asks first.
fn control(w: &mut World, c: u32) {
    crate::game::party::selection::set_selection(w, c, false);
}

/// Sets `c`'s cached IsHostile byte (+0x4E8).
fn make_hostile(w: &mut World, c: u32) {
    w.creature_data_mut(c).hostility.is_hostile = true;
}

/// Puts `c` in the party (+0x4F8).
fn join_party(w: &mut World, c: u32) {
    crate::game::party::membership::set_follower_state(w, c, crate::game::party::membership::ACTIVE);
}

/// Every reason a living creature glows at once: controlled, hostile (+0x4E8), in the party (+0x4F8), the combat
/// word set, outside combat mode.
fn every_reason(w: &mut World, c: u32) {
    control(w, c);
    join_party(w, c);
    make_hostile(w, c);
    w.creature_data_mut(c)
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::InCombat);
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Explore);
}

/// 0x006AD203-0x006AD20D: `CCObject::CanGlow` (0x00695640) false answers false at once, whatever else holds: not
/// shown in its room (+0x23C), not active, or not interactive (+0x42C).
#[test]
fn creature_can_glow_0x006ad200_needs_the_object_can_glow() {
    let (mut w, c) = glow_world();
    every_reason(&mut w, c);
    assert!(creature_can_glow(&w, &crate::game::NO_TABLES, c));
    w.model_state_mut(c).unwrap().shown_in_room = false;
    assert!(
        !creature_can_glow(&w, &crate::game::NO_TABLES, c),
        "not shown in its room"
    );
    w.model_state_mut(c).unwrap().shown_in_room = true;
    w.activity_mut(c).unwrap().active = false;
    assert!(!creature_can_glow(&w, &crate::game::NO_TABLES, c), "not active");
    w.activity_mut(c).unwrap().active = true;
    w.standing_mut(c).unwrap().interaction.interactive = false;
    assert!(!creature_can_glow(&w, &crate::game::NO_TABLES, c), "not interactive");
}

/// 0x006AD21A-0x006AD222: a dead creature (slot 0x1D0 answering 1) answers `HasLootableBodyBag` (0x006AB100) alone:
/// controlled, hostile, in the party, its combat word set and outside combat, it does not glow with no bag to loot,
/// and glows with one.
#[test]
fn creature_can_glow_0x006ad200_a_corpse_glows_by_its_lootable_body_bag_alone() {
    let (mut w, c) = glow_world();
    every_reason(&mut w, c);
    w.set_dead_for_test(c, true);
    assert!(!creature_can_glow(&w, &bag_tables(), c), "no bag");
    let bag = give_bag_with_an_item(&mut w, c);
    assert!(creature_can_glow(&w, &bag_tables(), c), "a bag holding an item");
    // The state tables give the bag's action: with none, the bag offers no use and the corpse does not glow.
    assert!(
        !creature_can_glow(&w, &crate::game::NO_TABLES, c),
        "no state controller"
    );
    w.holdings_mut(bag).unwrap().inventory.clear();
    assert!(!creature_can_glow(&w, &bag_tables(), c), "an empty bag");
}

/// In combat mode with its combat word 0, any one reason glows a living creature with nothing else: it is the
/// controlled creature (`IsControlled` 0x006A7D30, 0x006AD227-0x006AD233), its cached IsHostile byte (+0x4E8) is
/// set (0x006AD235-0x006AD24A), or it is in the party (+0x4F8, `CCParty::IsInParty`, 0x006AD24C-0x006AD25B).
#[test]
fn creature_can_glow_0x006ad200_controlled_hostile_or_in_the_party_glows_in_combat() {
    let reasons: [(&str, fn(&mut World, u32)); 3] = [
        ("controlled", control),
        ("hostile", make_hostile),
        ("in the party", join_party),
    ];
    for (reason, give) in reasons {
        let (mut w, c) = glow_world();
        assert!(!creature_can_glow(&w, &crate::game::NO_TABLES, c), "{reason}");
        give(&mut w, c);
        assert!(creature_can_glow(&w, &crate::game::NO_TABLES, c), "{reason}");
    }
}

/// 0x006AD273-0x006AD281: any game mode but combat (`GetGameMode` 0x005D5E70 not 1) glows a living creature that
/// passes `CCObject::CanGlow`, its -1 with no mode too.
#[test]
fn creature_can_glow_0x006ad200_any_mode_but_combat_glows() {
    let (mut w, c) = glow_world();
    assert!(!creature_can_glow(&w, &crate::game::NO_TABLES, c));
    for mode in [
        crate::gui::GameMode::Invalid,
        crate::gui::GameMode::Explore,
        crate::gui::GameMode::Dead,
        crate::gui::GameMode::Gui,
        crate::gui::GameMode::Dialog,
        crate::gui::GameMode::Cutscene,
    ] {
        w.game_mode_controller_mut().set_mode_for_test(mode);
        assert!(creature_can_glow(&w, &crate::game::NO_TABLES, c), "{mode:?}");
    }
}

/// 0x006AD283-0x006AD294: in combat mode, a creature neither controlled, hostile nor in the party glows exactly
/// when its combat word (`[[+0xC60]]`) is not 0: any value, not only 1.
#[test]
fn creature_can_glow_0x006ad200_in_combat_the_combat_word_decides() {
    let (mut w, c) = glow_world();
    assert!(!creature_can_glow(&w, &crate::game::NO_TABLES, c));
    for (word, glows) in [(0, false), (1, true), (2, true), (-1, true)] {
        w.creature_data_mut(c)
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::from_script(word));
        assert_eq!(creature_can_glow(&w, &crate::game::NO_TABLES, c), glows, "{word}");
    }
}

/// A world for `UpdateHoverObject` (0x0070D170): a living creature and a placeable, each shown in its room
/// (+0x23C), active and interactive (+0x42C), outside combat.
fn hover_world() -> (World, u32, u32) {
    let (mut w, c) = glow_world();
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Explore);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    for id in [c, p] {
        w.activity_mut(id).unwrap().active = true;
        w.model_state_mut(id).unwrap().shown_in_room = true;
        w.standing_mut(id).unwrap().interaction.interactive = true;
    }
    (w, c, p)
}

/// The hover with no target selected, no data, and the pointer off the interface, for `cursor` under the cursor.
fn hovers(w: &World, cursor: u32) -> Option<u32> {
    update_hover_object(w, &crate::game::NO_TABLES, None, None, Some(cursor), false)
}

/// UpdateHoverObject (0x0070D170) leaves the old hover untouched while a target is selected,
/// even after Leave cleared the hover. Otherwise the cursor and GUI decide the new hover.
#[test]
fn a_selected_target_freezes_hover_otherwise_the_cursor_replaces_it() {
    let (mut w, c, p) = hover_world();
    // Selected, previous hover, cursor, over GUI, resulting hover.
    for (selected, previous, cursor, gui, expected) in [
        (Some(c), Some(c), Some(p), false, Some(c)),
        (Some(c), Some(c), None, true, Some(c)),
        (Some(c), None, Some(p), false, None),
        (Some(c), Some(p), Some(c), false, Some(p)),
        (None, None, None, false, None),
        (None, Some(c), None, false, None),
        (None, Some(c), Some(9999), false, None),
        (None, Some(p), Some(c), false, Some(c)),
        (None, Some(c), Some(p), false, Some(p)),
        (None, Some(c), Some(c), true, None),
        (None, None, Some(c), true, None),
        (None, None, Some(p), true, None),
    ] {
        assert_eq!(
            update_hover_object(&w, &crate::game::NO_TABLES, selected, previous, cursor, gui),
            expected,
            "selected {selected:?}, previous {previous:?}, cursor {cursor:?}, GUI {gui}"
        );
    }
    w.standing_mut(p).unwrap().interaction.interactive = false;
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, None, Some(c), Some(p), false),
        None
    );
}

/// UpdateHoverObject (0x0070D170) requires both kinds to be visible and active
/// (IsActive, 0x00699FA0). Only a placeable needs its interactive flag set.
#[test]
fn hover_requires_interactivity_only_for_placeables() {
    let (mut w, c, p) = hover_world();
    // Shown, active, deactivating, interactive, expected creature and placeable hovers.
    for (shown, active, pending, interactive, creature, placeable) in [
        (true, true, false, true, Some(c), Some(p)),
        (true, true, false, false, Some(c), None),
        (false, true, false, true, None, None),
        (true, false, false, true, None, None),
        (true, true, true, true, None, None),
    ] {
        for (id, expected) in [(c, creature), (p, placeable)] {
            w.model_state_mut(id).unwrap().shown_in_room = shown;
            w.activity_mut(id).unwrap().active = active;
            w.activity_mut(id).unwrap().deactivating = pending;
            w.standing_mut(id).unwrap().interaction.interactive = interactive;
            assert_eq!(
                hovers(&w, id),
                expected,
                "id {id}, shown={shown}, active={active}, pending={pending}, interactive={interactive}"
            );
        }
    }
}

/// 0x0070D1EA-0x0070D22F: a dead creature (slot 0x1D0) is the hover, its own id, with a lootable body bag
/// (`HasLootableBodyBag` 0x006AB100); without one the hover is none (0x0070D203).
#[test]
fn update_hover_object_0x0070d170_a_corpse_is_the_hover_by_its_lootable_body_bag() {
    let (mut w, c, _) = hover_world();
    w.set_dead_for_test(c, true);
    let bags = bag_tables();
    let corpse_hovers = |w: &World, data: Option<&dyn Data>| {
        update_hover_object(w, data.unwrap_or(&crate::game::NO_TABLES), None, None, Some(c), false)
    };
    assert_eq!(corpse_hovers(&w, Some(&bags)), None, "no bag");
    let bag = give_bag_with_an_item(&mut w, c);
    assert_eq!(corpse_hovers(&w, Some(&bags)), Some(c), "the corpse, not its bag");
    assert_eq!(corpse_hovers(&w, None), None, "no state controller: no action");
    w.holdings_mut(bag).unwrap().inventory.clear();
    assert_eq!(corpse_hovers(&w, Some(&bags)), None, "an empty bag");
}

/// 0x0070D24C: an object neither a creature nor a placeable (an item, a trigger) gives none.
#[test]
fn update_hover_object_0x0070d170_any_other_kind_hovers_none() {
    let (mut w, _, _) = hover_world();
    for kind in [ObjectType::Item, ObjectType::Trigger] {
        let id = w.add(kind, "x", "x", w.module(), Vec3::ZERO);
        w.activity_mut(id).unwrap().active = true;
        w.model_state_mut(id).unwrap().shown_in_room = true;
        assert_eq!(hovers(&w, id), None, "{kind:?}");
    }
}

/// CCTrigger::ContainsPoint (0x00799130) counts crossings strictly above the point, skips
/// vertical edges and adds a separate count for vertices sharing x (0x007992DD).
#[test]
fn trigger_crossings_at_the_sides_and_corners() {
    for (x, y, inside) in [
        (2.0, 2.0, true),
        (0.5, 3.5, true),
        (5.0, 2.0, false),
        (-1.0, 2.0, false),
        (2.0, -1.0, false),
        (2.0, 5.0, false),
        (2.0, 4.0, false),
        (2.0, 0.0, true),
        // Under either vertical side the two vertices and a closed end add to three.
        (4.0, -1.0, true),
        (0.0, -1.0, true),
        (0.0, 2.0, false),
        (4.0, 2.0, false),
        (0.0, 4.0, false),
        (4.0, 4.0, false),
    ] {
        assert_eq!(contains_point(Vec2::new(x, y), &SQUARE), inside, "({x}, {y})");
    }
    for point in [Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)] {
        assert!(!contains_point(point, &[]), "empty outline at {point:?}");
    }
}

/// 0x00799130 is even-odd: under a notch two edges lie above the point (out), under an arm one does (in).
#[test]
fn contains_point_0x00799130_a_concave_outline_leaves_its_notch_out() {
    let notch = [
        Vec2::new(0.0, 0.0),
        Vec2::new(6.0, 0.0),
        Vec2::new(6.0, 6.0),
        Vec2::new(4.0, 6.0),
        Vec2::new(4.0, 2.0),
        Vec2::new(2.0, 2.0),
        Vec2::new(2.0, 6.0),
        Vec2::new(0.0, 6.0),
    ];
    assert!(contains_point(Vec2::new(1.0, 5.0), &notch));
    assert!(contains_point(Vec2::new(5.0, 5.0), &notch));
    assert!(contains_point(Vec2::new(3.0, 1.0), &notch));
    assert!(!contains_point(Vec2::new(3.0, 5.0), &notch));
}

/// 0x00799130: a flat edge's x range is closed at its start and open at its end, whichever way it runs (+x at
/// 0x00799292 and 0x0079929E, -x at 0x007992C6 and 0x007992D2). Under a roof's apex only one of the two roof edges
/// counts; the apex's vertex count adds the second, so the point is out, the roof running either way round.
#[test]
fn contains_point_0x00799130_a_flat_edge_is_half_open_in_x() {
    let roof = [
        Vec2::new(0.0, 0.0),
        Vec2::new(8.0, 0.0),
        Vec2::new(8.0, 4.0),
        Vec2::new(4.0, 5.0),
        Vec2::new(0.0, 4.0),
    ];
    let mut reversed = roof;
    reversed.reverse();
    for outline in [&roof, &reversed] {
        for (x, inside) in [(4.0, false), (2.0, true), (6.0, true)] {
            assert_eq!(contains_point(Vec2::new(x, 2.0), outline), inside, "{outline:?}, x={x}");
        }
    }
}

/// 0x00799130: a steep edge (|dy| > |dx|) is bounded by its y at the point's x instead of x: running up it counts
/// for cur.y <= y < next.y (0x0079922F, 0x0079929E), running down for next.y < y <= cur.y (0x0079925D, 0x0079926A).
/// Under a steep roof's apex only the falling edge counts, plus the apex's vertex count: out. Beside it, one edge:
/// in.
#[test]
fn contains_point_0x00799130_a_steep_edge_is_half_open_in_y() {
    let spire = [
        Vec2::new(0.0, 0.0),
        Vec2::new(2.0, 0.0),
        Vec2::new(2.0, 4.0),
        Vec2::new(1.0, 8.0),
        Vec2::new(0.0, 4.0),
    ];
    assert!(!contains_point(Vec2::new(1.0, 2.0), &spire));
    assert!(contains_point(Vec2::new(0.5, 2.0), &spire));
    assert!(contains_point(Vec2::new(1.5, 2.0), &spire));
    assert!(!contains_point(Vec2::new(1.0, 9.0), &spire));
}

/// 0x00799130: the last vertex runs back to the first (index 0 at count - 1, 0x0079916D to 0x00799174). In this
/// triangle only the closing edge lies above the point. A point inside is held whichever way the vertices run.
#[test]
fn contains_point_0x00799130_the_outline_closes_on_its_first_vertex() {
    let triangle = [Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(2.0, 4.0)];
    assert!(contains_point(Vec2::new(1.0, 1.0), &triangle));
    let reversed = [Vec2::new(2.0, 4.0), Vec2::new(4.0, 0.0), Vec2::new(0.0, 0.0)];
    assert!(contains_point(Vec2::new(1.0, 1.0), &reversed));
    let clockwise = [SQUARE[3], SQUARE[2], SQUARE[1], SQUARE[0]];
    assert!(contains_point(Vec2::new(2.0, 2.0), &clockwise));
    assert!(!contains_point(Vec2::new(5.0, 2.0), &clockwise));
}

const SQUARE: [Vec2; 4] = [
    Vec2::new(0.0, 0.0),
    Vec2::new(4.0, 0.0),
    Vec2::new(4.0, 4.0),
    Vec2::new(0.0, 4.0),
];

/// Geometry::PointInPolygon2D (0x004EB100) rejects fewer than three vertices before
/// computing angles, even when a coordinate would give an unordered sum.
#[test]
fn a_polygon_under_three_vertices_holds_nothing() {
    for (n, x, y) in [
        (0, 2.0, 2.0),
        (1, 0.0, 0.0),
        (2, 2.0, 0.0),
        (2, 2.0, 2.0),
        (2, f32::NAN, 0.0),
    ] {
        assert!(
            !point_in_polygon_2d(Vec2::new(x, y), &SQUARE[..n]),
            "{n} vertices, ({x}, {y})"
        );
    }
}

/// Geometry::PointInPolygon2D (0x004EB100) sums unsigned angles. Even an exterior
/// point is inside when the polygon spans at least a quarter turn from it.
#[test]
fn the_polygon_angle_test_includes_nearby_exterior_points_and_unordered_sums() {
    for (x, y, inside) in [
        (2.0, 2.0, true),
        (0.5, 3.5, true),
        (50.0, 2.0, false),
        (-30.0, -30.0, false),
        (2.0, -100.0, false),
        (5.0, 2.0, true),
        (2.0, -1.0, true),
        // Unordered comparisons at 0x004EB220 are inside.
        (f32::NAN, 2.0, true),
        (2.0, f32::NAN, true),
        (f32::INFINITY, 2.0, true),
        (2.0, f32::NEG_INFINITY, true),
    ] {
        assert_eq!(point_in_polygon_2d(Vec2::new(x, y), &SQUARE), inside, "({x}, {y})");
    }
    let mut reversed = SQUARE;
    reversed.reverse();
    assert!(point_in_polygon_2d(Vec2::new(2.0, 2.0), &reversed));
    let triangle = [Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(0.0, 6.0)];
    assert!(point_in_polygon_2d(Vec2::new(1.0, 1.0), &triangle));
    // At the first vertex the three angles sum to exactly pi (zero, pi/2, pi/2).
    let right = [Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)];
    assert!(point_in_polygon_2d(Vec2::new(0.0, 0.0), &right));
}

/// 0x004EB100: the closing edge, last vertex to first ((i+1) mod n at 0x004EB19D), is summed. From the origin this
/// triangle runs 0, 45 and about 101 degrees: the two open edges sum to about 101 degrees, under pi, and only the
/// closing edge's 101 degrees bring it over.
#[test]
fn the_closing_edge_from_the_last_vertex_to_the_first_counts() {
    let triangle = [Vec2::new(1.0, 0.0), Vec2::new(1.0, 1.0), Vec2::new(-0.2, 1.0)];
    assert!(point_in_polygon_2d(Vec2::new(0.0, 0.0), &triangle));
    // Where the vertices start does not matter: the same edges are summed.
    let rotated = [Vec2::new(1.0, 1.0), Vec2::new(-0.2, 1.0), Vec2::new(1.0, 0.0)];
    assert!(point_in_polygon_2d(Vec2::new(0.0, 0.0), &rotated));
}

/// An object of `kind` shown in its room and active, its interactive byte as every object is made (never written),
/// as `CCObject::CanGlow` (0x00695640) asks it.
fn glowing(world: &mut World, kind: ObjectType) -> u32 {
    let id = world.add(kind, "o", "o", 0, Vec3::ZERO);
    let a = world.activity_mut(id).unwrap();
    a.active = true;
    a.deactivating = false;
    world.model_state_mut(id).unwrap().shown_in_room = true;
    id
}

/// `CCObject::CanGlow` (0x00695640), and `CCPlaceable::CanGlow` (0x0074BCF0), which calls it and answers its byte
/// as a bool: shown in its room, active and interactive, an object glows (0x00695643, 0x00695655, 0x0069565B all
/// hold, so `MOV AL, 1` at 0x00695664), an interactive byte never written reading as set. Any test failing answers
/// false: not shown (`CMP [ESI+0x23C], 0 / JZ 0x00695668` at 0x00695643); not active, switched off or its
/// deactivation pending (slot 0x6C, `IsActive` 0x00699FA0: +0x2C5 set and +0x421 clear; `TEST AL, AL / JZ` at
/// 0x00695657); not interactive (`CMP [ESI+0x42C], 0 / JZ` at 0x0069565B).
#[test]
fn ccobject_can_glow_0x00695640_needs_shown_active_and_interactive() {
    let fails: [(&str, fn(&mut World, u32)); 3] = [
        ("switched off", |w, id| w.activity_mut(id).unwrap().active = false),
        ("deactivating", |w, id| w.activity_mut(id).unwrap().deactivating = true),
        ("not interactive", |w, id| {
            w.standing_mut(id).unwrap().interaction.interactive = false;
        }),
    ];
    for kind in [ObjectType::Creature, ObjectType::Placeable] {
        let mut world = World::default();
        let id = glowing(&mut world, kind);
        assert!(can_glow(&world, id, true), "{kind:?}");
        assert!(!can_glow(&world, id, false), "{kind:?}: not shown");
        for (case, fail) in fails {
            let id = glowing(&mut world, kind);
            fail(&mut world, id);
            assert!(!can_glow(&world, id, true), "{kind:?}: {case}");
        }
    }
}

/// Every mark set, for the tests that check the level-0 exits come first.
const ALL_MARKS: GlowMarks = GlowMarks {
    key: true,
    mouse_over: true,
    drag_select: true,
    aimed_area: true,
};

/// The key alone.
const KEY: GlowMarks = GlowMarks {
    key: true,
    mouse_over: false,
    drag_select: false,
    aimed_area: false,
};

/// A creature with a body bag recorded (+0x790), the bag's body-bag flag (+0x600) as given.
fn creature_with_bag(world: &mut World, flag: i32) -> (u32, u32) {
    let c = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    let bag = world.add(ObjectType::Placeable, "bag", "bag", 0, Vec3::ZERO);
    world.creature_data_mut(c).corpse.body_bag = Some(bag);
    crate::world::objects::placeables::set_is_body_bag(world, bag, flag);
    (c, bag)
}

/// CCCreature::SetMouseOver (0x0069FFF0) forwards the mark to a flagged bag,
/// including an empty one, regardless of whether the creature has died.
#[test]
fn a_creature_forwards_hover_to_a_flagged_bag_even_when_empty() {
    for (dead, flag, marked) in [(false, 1, true), (true, 1, true), (false, 0, false), (false, 7, true)] {
        let mut world = World::default();
        let (c, bag) = creature_with_bag(&mut world, flag);
        world.set_dead_for_test(c, dead);
        assert_eq!(set_mouse_over(&world, c, bag), marked, "dead {dead}, flag {flag}");
    }
}

/// `GetPlaceableById` (0x005D5B40) answering null (`TEST EAX, EAX / JZ` at 0x006A0015): no bag recorded, a recorded
/// bag since destroyed, or an id naming an object that is not a placeable is handed nothing.
#[test]
fn ccreature_set_mouse_over_0x0069fff0_skips_a_bag_that_is_no_placeable() {
    let mut world = World::default();
    let (c, bag) = creature_with_bag(&mut world, 1);
    let lone = world.add(ObjectType::Creature, "l", "l", 0, Vec3::ZERO);
    let stray = world.add(ObjectType::Placeable, "s", "s", 0, Vec3::ZERO);
    crate::world::objects::placeables::set_is_body_bag(&mut world, stray, 1);
    assert!(!set_mouse_over(&world, lone, stray));
    // A creature recorded as the bag: not a placeable.
    let not_bag = world.add(ObjectType::Creature, "n", "n", 0, Vec3::ZERO);
    world.creature_data_mut(lone).corpse.body_bag = Some(not_bag);
    assert!(!set_mouse_over(&world, lone, not_bag));
    // The bag destroyed: the recorded id names nothing.
    let _ = world.destroy(bag);
    assert!(!set_mouse_over(&world, c, bag));
}

/// SetHoverObject (0x0070C040) clears the previous object's mark and sets the new one's.
/// Only hovering the creature also marks its own flagged body bag (0x0069FFF0).
#[test]
fn only_the_hovered_object_and_its_own_bag_are_marked() {
    let mut world = World::default();
    let (c, bag) = creature_with_bag(&mut world, 1);
    let (other, other_bag) = creature_with_bag(&mut world, 1);
    let p = placeable(&mut world, false);
    let q = placeable(&mut world, false);
    let flagged = placeable(&mut world, false);
    crate::world::objects::placeables::set_is_body_bag(&mut world, flagged, 1);
    let gone = world.add(ObjectType::Creature, "g", "g", 0, Vec3::ZERO);
    world.destroy(gone);
    let cases: [(u32, &[u32]); 7] = [
        (c, &[c, bag]),
        (other, &[other, other_bag]),
        (bag, &[bag]),
        (p, &[p]),
        (q, &[q]),
        (crate::scripting::value::OBJECT_INVALID, &[]),
        (gone, &[]),
    ];
    for (hover, expected) in cases {
        let marked: Vec<_> = [c, bag, other, other_bag, p, q, flagged]
            .into_iter()
            .filter(|&id| set_mouse_over(&world, hover, id))
            .collect();
        assert_eq!(marked, expected, "hover {hover}");
    }
}

fn placeable(world: &mut World, trapped: bool) -> u32 {
    let id = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    if trapped {
        world.placeable_mut(id).unwrap().load_trap_detected(1);
    }
    id
}

/// `CCObject::UpdateGlow` (0x006965E0) with an object able to glow and in view, no trap: each mark alone gives 1,
/// and no mark 0 (PUSH 0 at 0x0069666F); a placeable and a creature alike, so every mark hands a creature's SetGlow
/// (0x006A1B80) the same level 1 and only its hostility picks the colour. `CCObject::SetMouseOver` (0x0069A110)
/// sets or clears +0x42F and runs `UpdateGlow`: with 1 the object is lit at 1, with 0 it goes back to 0, and what
/// the key, the drag box or an aimed area lights stays lit (`UpdateGlow` reads every mark).
/// `SetDragSelectHighlight`'s creature (0x0070C951) is lit at 1 by +0x430 alone; with its flag 0 only another mark
/// lights it.
#[test]
fn ccobject_update_glow_0x006965e0_each_mark_alone_lights_it_at_1() {
    let none = GlowMarks::default();
    let each = [
        // The `HighlightObjects` key's byte 0x00C3525C (0x0069662B, PUSH 1 at 0x0069663C).
        KEY,
        // The mouse-over byte +0x42F (0x00696644).
        GlowMarks {
            mouse_over: true,
            ..none
        },
        // The drag box's byte +0x430 (0x0069664D).
        GlowMarks {
            drag_select: true,
            ..none
        },
        // The aimed area's byte +0x42E (0x00696656, PUSH 1 at 0x00696669).
        GlowMarks {
            aimed_area: true,
            ..none
        },
    ];
    let mut world = World::default();
    for id in [placeable(&mut world, false), glowing(&mut world, ObjectType::Creature)] {
        let o = world.placeable(id);
        assert_eq!(update_glow(o, true, true, none), GlowLevel::None, "{id}");
        for marks in each {
            assert_eq!(update_glow(o, true, true, marks), GlowLevel::Lit, "{id}: {marks:?}");
            assert_eq!(update_glow(o, false, true, marks), GlowLevel::None, "{id}: {marks:?}");
        }
    }
}

/// CCObject::UpdateGlow (0x006965E0) checks eligibility and room visibility before
/// checking for a detected trap. A visible trap wins over every highlight mark.
#[test]
fn a_detected_trap_takes_precedence_only_if_the_placeable_can_glow_in_view() {
    let mut world = World::default();
    let trapped = placeable(&mut world, true);
    let plain = placeable(&mut world, false);
    for (id, visible) in [(trapped, GlowLevel::Trapped), (plain, GlowLevel::Lit)] {
        let o = world.placeable(id);
        for marks in [ALL_MARKS, KEY, GlowMarks::default()] {
            assert_eq!(update_glow(o, false, true, marks), GlowLevel::None, "{id}");
            assert_eq!(update_glow(o, true, false, marks), GlowLevel::None, "{id}");
        }
        for marks in [ALL_MARKS, KEY] {
            assert_eq!(update_glow(o, true, true, marks), visible, "{id}");
        }
    }
    assert_eq!(
        update_glow(world.placeable(trapped), true, true, GlowMarks::default()),
        GlowLevel::Trapped
    );
}

/// SetDragSelectHighlight (0x0070C900) walks the rebuilt list, skipping unknown ids
/// and non-creatures. Clearing the list clears the highlight.
#[test]
fn drag_selection_marks_only_listed_creatures() {
    let (mut w, a) = glow_world();
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    let p = placeable(&mut w, false);
    let missing = 0x7fff_0000;
    let cases: [(&[u32], &[u32]); 4] = [(&[a], &[a]), (&[], &[]), (&[b], &[b]), (&[missing, p, a], &[a])];
    for (list, expected) in cases {
        let marked: Vec<_> = [a, b, p, missing]
            .into_iter()
            .filter(|&id| set_drag_select_highlight(&w, list, id))
            .collect();
        assert_eq!(marked, expected, "list {list:?}");
    }
}

/// Orders::UseObject (0x007F6550) queues player command 31. Its add behaviour in commands.gda clears earlier orders.
#[test]
fn a_use_order_clears_the_users_commands_and_gives_a_use_object_with_the_action() {
    let mut world = World::default();
    let user = world.add(ObjectType::Creature, "u", "u", 0, Vec3::ZERO);
    let door = world.add(ObjectType::Placeable, "d", "d", 0, Vec3::new(1.0, 0.0, 0.0));
    world.add_command(
        user,
        CommandData {
            kind: crate::game::commands::USE_OBJECT,
            ..CommandData::default()
        },
    );
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = &crate::game::commands::queue::CommandsGda;
    use_order(&mut f.game, door, user, 3);
    let commands = &world.orders(user).unwrap().commands;
    assert_eq!(commands.len(), 1);
    let command = commands.back().unwrap();
    assert_eq!(command.kind, 31);
    assert_eq!(command.ints, vec![3]);
    assert_eq!(command.objects, vec![door]);
    assert!(command.player_issued);
}

/// Orders::UseObject (0x007F6550) requires a creature user but checks the target
/// against -1 alone. A non-existent id other than -1 is still queued.
#[test]
fn a_use_order_checks_the_user_and_the_invalid_target_sentinel() {
    let mut world = World::default();
    let user = world.add(ObjectType::Creature, "u", "u", 0, Vec3::ZERO);
    let door = placeable(&mut world, false);
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = &crate::game::commands::queue::CommandsGda;
    for (actor, target, action, queued) in [
        (user, u32::MAX, 3, false),
        (door, door, 3, false),
        (user, crate::scripting::value::OBJECT_INVALID, 0, false),
        (user, 0x7F00_0000, 0, true),
    ] {
        use_order(&mut f.game, target, actor, action);
        let commands = &f.game.world.orders(actor).unwrap().commands;
        assert_eq!(commands.len(), usize::from(queued), "user {actor}, target {target}");
        if queued {
            assert_eq!(commands.back().unwrap().objects, [target]);
        }
    }
}

/// `CCCreature::SetGlow` (0x006A1B80) by level and hostility: level 0 (0x006A1BD3) gives `Vector3::Zero`
/// (0x004D4F10), black, hostile or not; level 1 with the +0x4E8 byte set (`JZ` at 0x006A1BB9 not taken) pushes
/// 0x00C0220C: (130, 40, 40)/255, red; with it clear (0x006A1BC7) 0x00C02218: (120, 100, 50)/255, gold; any other
/// level returns at 0x006A1BA1 and sets no colour.
#[test]
fn cccreature_set_glow_0x006a1b80_gives_the_colour_of_the_level() {
    for (level, hostile, colour) in [
        (GlowLevel::None, false, Some([0.0; 3])),
        (GlowLevel::None, true, Some([0.0; 3])),
        (GlowLevel::Lit, true, Some([130.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0])),
        (
            GlowLevel::Lit,
            false,
            Some([120.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0]),
        ),
        (GlowLevel::Trapped, true, None),
        (GlowLevel::Trapped, false, None),
    ] {
        assert_eq!(set_glow(level, hostile), colour, "{level:?} {hostile}");
    }
}

/// `CCPlaceable::SetGlow` (0x0074BD00): level 0 (0x0074BD4D) gives `Vector3::Zero` (0x004D4F10), black; level 1
/// (0x0074BD39) pushes 0x00C0CBCC: (70, 70, 170)/255, blue; level 2 (0x0074BD25) 0x00C0CBD8: (130, 40, 40)/255,
/// red. `UpdateGlow` (0x006965E0) hands a placeable only 0, 1 or 2; each gets a colour, none is left unset, and the
/// three differ.
#[test]
fn ccplaceable_set_glow_0x0074bd00_gives_the_colour_of_the_level() {
    for (level, colour) in [
        (GlowLevel::None, [0.0; 3]),
        (GlowLevel::Lit, [70.0 / 255.0, 70.0 / 255.0, 170.0 / 255.0]),
        (GlowLevel::Trapped, [130.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0]),
    ] {
        assert_eq!(placeable_set_glow(level), colour, "{level:?}");
    }
}
