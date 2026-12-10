use super::geometry::POINT_IN_POLYGON_HALF_TURN;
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
    assert_eq!(crate::game::party::selection::controlled(w.party_state()), c);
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

/// 0x0070D170-0x0070D17A: while `g_selectedTarget` (0x00C06794) is not -1 it returns at once with no
/// `SetHoverObject`: the hover stays what it was (the selected target as `SelectTarget` 0x0070D154 set it, another
/// object, or none after the mode's leave 0x007115A8 cleared it), whatever is under the cursor or the pointer over
/// the interface.
#[test]
fn update_hover_object_0x0070d170_returns_at_once_while_a_target_is_selected() {
    let (w, c, p) = hover_world();
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, Some(c), Some(c), Some(p), false),
        Some(c),
        "the selected target stays lit, not the placeable under the cursor"
    );
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, Some(c), Some(c), None, true),
        Some(c),
        "nothing under the cursor does not clear it"
    );
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, Some(c), None, Some(p), false),
        None,
        "a hover the leave cleared is not given back to the selected target"
    );
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, Some(c), Some(p), Some(c), false),
        Some(p),
        "the hover as it was, not the selected target"
    );
}

/// 0x0070D24A-0x0070D24C: no creature and no placeable by the cursor id (none, or one gone) gives
/// `SetHoverObject(-1)`, whatever the hover was.
#[test]
fn update_hover_object_0x0070d170_no_cursor_object_hovers_none() {
    let (w, c, _) = hover_world();
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, None, None, None, false),
        None
    );
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, None, Some(c), None, false),
        None
    );
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, None, Some(c), Some(9999), false),
        None
    );
}

/// 0x0070D238, 0x0070D288, 0x0070D29A: with no target selected the earlier hover has no say: the cursor object
/// replaces it, and a cursor object failing its tests clears it.
#[test]
fn update_hover_object_0x0070d170_the_earlier_hover_has_no_say_with_no_target_selected() {
    let (mut w, c, p) = hover_world();
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, None, Some(p), Some(c), false),
        Some(c)
    );
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, None, Some(c), Some(p), false),
        Some(p)
    );
    w.standing_mut(p).unwrap().interaction.interactive = false;
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, None, Some(c), Some(p), false),
        None
    );
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, None, Some(c), Some(c), true),
        None
    );
}

/// 0x0070D1CB-0x0070D241: a living creature, shown (+0x23C) and active (slot 0x6C), the pointer not over the
/// interface, is the hover. 0x0070D1D1, 0x0070D1E4: a creature not shown in its room (+0x23C) or not active gives
/// none. The creature path reads no +0x42C: a creature made not interactive is still the hover.
#[test]
fn update_hover_object_0x0070d170_a_shown_active_living_creature_is_the_hover() {
    let (mut w, c, _) = hover_world();
    assert_eq!(hovers(&w, c), Some(c));
    w.standing_mut(c).unwrap().interaction.interactive = false;
    assert_eq!(hovers(&w, c), Some(c), "its interactive byte is not asked");
    w.standing_mut(c).unwrap().interaction.interactive = true;
    w.model_state_mut(c).unwrap().shown_in_room = false;
    assert_eq!(hovers(&w, c), None, "not shown");
    w.model_state_mut(c).unwrap().shown_in_room = true;
    w.activity_mut(c).unwrap().active = false;
    assert_eq!(hovers(&w, c), None, "not active");
    w.activity_mut(c).unwrap().active = true;
    w.activity_mut(c).unwrap().deactivating = true;
    assert_eq!(hovers(&w, c), None, "a deactivation pending");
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

/// 0x0070D1C9, 0x0070D266: with the pointer over the interface (its slot 0x11C) neither a creature nor a placeable
/// is the hover.
#[test]
fn update_hover_object_0x0070d170_over_the_interface_hovers_none() {
    let (w, c, p) = hover_world();
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, None, None, Some(c), true),
        None
    );
    assert_eq!(
        update_hover_object(&w, &crate::game::NO_TABLES, None, None, Some(p), true),
        None
    );
}

/// 0x0070D268-0x0070D291: a placeable shown (+0x23C), active and interactive (+0x42C) is the hover; 0x0070D26E,
/// 0x0070D27D, 0x0070D286: one not shown, not active or not interactive gives none.
#[test]
fn update_hover_object_0x0070d170_a_shown_active_interactive_placeable_is_the_hover() {
    let (mut w, _, p) = hover_world();
    assert_eq!(hovers(&w, p), Some(p));
    w.model_state_mut(p).unwrap().shown_in_room = false;
    assert_eq!(hovers(&w, p), None, "not shown");
    w.model_state_mut(p).unwrap().shown_in_room = true;
    w.activity_mut(p).unwrap().active = false;
    assert_eq!(hovers(&w, p), None, "not active");
    w.activity_mut(p).unwrap().active = true;
    w.standing_mut(p).unwrap().interaction.interactive = false;
    assert_eq!(hovers(&w, p), None, "not interactive");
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

/// `CCTrigger::ContainsPoint` 0x00799130: with no vertices the loop is skipped (JLE at 0x00799146) and a count of 0
/// is even.
#[test]
fn contains_point_0x00799130_an_empty_outline_holds_nothing() {
    assert!(!contains_point(Vec2::new(0.0, 0.0), &[]));
    assert!(!contains_point(Vec2::new(1.0, 1.0), &[]));
}

/// 0x00799130: the edges above the point along +y are counted, and an odd count holds it.
#[test]
fn contains_point_0x00799130_a_square_holds_its_inside_only() {
    assert!(contains_point(Vec2::new(2.0, 2.0), &SQUARE));
    assert!(contains_point(Vec2::new(0.5, 3.5), &SQUARE));
    assert!(!contains_point(Vec2::new(5.0, 2.0), &SQUARE));
    assert!(!contains_point(Vec2::new(-1.0, 2.0), &SQUARE));
    assert!(!contains_point(Vec2::new(2.0, -1.0), &SQUARE));
    assert!(!contains_point(Vec2::new(2.0, 5.0), &SQUARE));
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

/// 0x00799130: an edge counts only for a point strictly below it (FCOMP / JP at 0x007991D3). On the square's top
/// edge no edge is above the point (out); on its bottom edge the top one still is (in).
#[test]
fn contains_point_0x00799130_a_point_on_an_edge_is_not_below_it() {
    assert!(!contains_point(Vec2::new(2.0, 4.0), &SQUARE));
    assert!(contains_point(Vec2::new(2.0, 0.0), &SQUARE));
}

/// 0x00799130: a vertical edge (equal x, JNP at 0x0079918E) adds no count of its own. Below the square's corners
/// only the vertex counts (0x007992DD to 0x0079930C) and the top edge's closed end come to three: held. The
/// vertical side above the point would make it four.
#[test]
fn contains_point_0x00799130_a_vertical_edge_counts_nothing() {
    assert!(contains_point(Vec2::new(4.0, -1.0), &SQUARE));
    assert!(contains_point(Vec2::new(0.0, -1.0), &SQUARE));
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
    assert!(!contains_point(Vec2::new(4.0, 2.0), &roof));
    assert!(contains_point(Vec2::new(2.0, 2.0), &roof));
    assert!(contains_point(Vec2::new(6.0, 2.0), &roof));
    let reversed = [
        Vec2::new(0.0, 4.0),
        Vec2::new(4.0, 5.0),
        Vec2::new(8.0, 4.0),
        Vec2::new(8.0, 0.0),
        Vec2::new(0.0, 0.0),
    ];
    assert!(!contains_point(Vec2::new(4.0, 2.0), &reversed));
    assert!(contains_point(Vec2::new(2.0, 2.0), &reversed));
    assert!(contains_point(Vec2::new(6.0, 2.0), &reversed));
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

/// 0x00799130: when the point's x is the next vertex's, one more is counted if p.y < next.y or p.y <= cur.y
/// (0x007992DD to 0x0079930C). On the square's left side the two corners add two and no edge counts. On its right
/// side the corner and the top edge's closed end add two. Both are out.
#[test]
fn contains_point_0x00799130_a_point_level_with_a_vertex_counts_it() {
    assert!(!contains_point(Vec2::new(0.0, 2.0), &SQUARE));
    assert!(!contains_point(Vec2::new(4.0, 2.0), &SQUARE));
    assert!(!contains_point(Vec2::new(0.0, 4.0), &SQUARE));
    assert!(!contains_point(Vec2::new(4.0, 4.0), &SQUARE));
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

/// `Geometry::PointInPolygon2D` 0x004EB100: under three vertices (CMP ECX, 3 at 0x004EB10F) no point is inside, not
/// even one that two vertices go round, nor a NaN point that would be inside a polygon of three.
#[test]
fn a_polygon_under_three_vertices_holds_nothing() {
    assert!(!point_in_polygon_2d(Vec2::new(2.0, 2.0), &[]));
    assert!(!point_in_polygon_2d(Vec2::new(0.0, 0.0), &SQUARE[..1]));
    assert!(!point_in_polygon_2d(Vec2::new(2.0, 0.0), &SQUARE[..2]));
    assert!(!point_in_polygon_2d(Vec2::new(2.0, 2.0), &SQUARE[..2]));
    assert!(!point_in_polygon_2d(Vec2::new(f32::NAN, 0.0), &SQUARE[..2]));
}

/// 0x004EB100: a point inside a convex polygon sees the angles go once round it (2 pi), which is at least pi:
/// inside, whichever way the vertices run (the angles are unsigned).
#[test]
fn a_point_inside_a_convex_polygon_is_inside() {
    assert!(point_in_polygon_2d(Vec2::new(2.0, 2.0), &SQUARE));
    assert!(point_in_polygon_2d(Vec2::new(0.5, 3.5), &SQUARE));
    let mut reversed = SQUARE;
    reversed.reverse();
    assert!(point_in_polygon_2d(Vec2::new(2.0, 2.0), &reversed));
    let triangle = [Vec2::new(0.0, 0.0), Vec2::new(6.0, 0.0), Vec2::new(0.0, 6.0)];
    assert!(point_in_polygon_2d(Vec2::new(1.0, 1.0), &triangle));
}

/// 0x004EB100: from a point far enough out the polygon spans under a quarter turn, the angles sum to twice that,
/// under pi: outside.
#[test]
fn a_point_far_outside_is_outside() {
    assert!(!point_in_polygon_2d(Vec2::new(50.0, 2.0), &SQUARE));
    assert!(!point_in_polygon_2d(Vec2::new(-30.0, -30.0), &SQUARE));
    assert!(!point_in_polygon_2d(Vec2::new(2.0, -100.0), &SQUARE));
}

/// 0x004EB100: the angles are unsigned (acos), not a winding, so a point close outside that sees the polygon span
/// over a quarter turn sums over pi going there and back: the exe takes it for inside.
#[test]
fn a_point_close_outside_is_taken_for_inside() {
    // From (5, 2) the square spans about 127 degrees.
    assert!(point_in_polygon_2d(Vec2::new(5.0, 2.0), &SQUARE));
    assert!(point_in_polygon_2d(Vec2::new(2.0, -1.0), &SQUARE));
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

/// 0x004EB100: a NaN sum (a point with a NaN or infinite coordinate, whose vectors normalise to NaN) compares
/// unordered with pi, and TEST AH, 0x5 / JNP at 0x004EB220 takes that for inside.
#[test]
fn a_nan_sum_is_inside() {
    assert!(point_in_polygon_2d(Vec2::new(f32::NAN, 2.0), &SQUARE));
    assert!(point_in_polygon_2d(Vec2::new(2.0, f32::NAN), &SQUARE));
    assert!(point_in_polygon_2d(Vec2::new(f32::INFINITY, 2.0), &SQUARE));
    assert!(point_in_polygon_2d(Vec2::new(2.0, f32::NEG_INFINITY), &SQUARE));
}

/// 0x004EB100: a sum of exactly pi's float is inside (only a sum below the double at 0x00AF14C8 is outside). The
/// point is on the first vertex: its vector is too short and normalises to (1, 0) (`Vector3::Normalized`), so the
/// angles are 0, pi/2's float and pi/2's float again, whose sum is exactly pi's float.
#[test]
fn a_sum_of_exactly_pi_is_inside() {
    assert_eq!(POINT_IN_POLYGON_HALF_TURN, f64::from(std::f32::consts::PI));
    assert_eq!(std::f32::consts::FRAC_PI_2 * 2.0, std::f32::consts::PI);
    assert!(point_in_polygon_2d(
        Vec2::new(0.0, 0.0),
        &[Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)]
    ));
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

/// The glow `UpdateGlow` gives `id`, able to glow and in view, with no mark but the mouse-over [`set_mouse_over`]
/// answers while `hovered` is the hover.
fn hover_glow(world: &World, hovered: u32, id: u32) -> GlowLevel {
    let marks = GlowMarks {
        mouse_over: set_mouse_over(world, hovered, id),
        ..GlowMarks::default()
    };
    update_glow(world.placeable(id), true, true, marks)
}

/// `CCCreature::SetMouseOver` (0x0069FFF0): +0x42F written (0x0069FFF8) and `UpdateGlow` run (0x0069FFFE), so a
/// creature able to glow with no other mark is lit at 1 while hovered and at 0 once the hover moves away. The bag
/// (+0x790, `GetPlaceableById` at 0x006A0010) with +0x600 set (0x006A0019) is handed the same value through its
/// slot 0x1B4 (0x006A002D): marked while its creature is hovered, unmarked once not.
#[test]
fn ccreature_set_mouse_over_0x0069fff0_lights_the_creature_and_its_body_bag_while_hovered() {
    let mut world = World::default();
    let (c, bag) = creature_with_bag(&mut world, 1);
    let other = world.add(ObjectType::Creature, "o", "o", 0, Vec3::ZERO);
    for id in [c, bag] {
        assert!(set_mouse_over(&world, c, id), "{id}");
        assert_eq!(hover_glow(&world, c, id), GlowLevel::Lit, "{id}");
        assert!(!set_mouse_over(&world, other, id), "{id}");
        assert_eq!(hover_glow(&world, other, id), GlowLevel::None, "{id}");
    }
}

/// Nothing between 0x006A0003 and 0x006A002D asks whether the creature is dead or what the bag holds: a live
/// creature's bag and a dead one's empty bag are both marked.
#[test]
fn ccreature_set_mouse_over_0x0069fff0_passes_it_alive_or_dead_whatever_the_bag_holds() {
    let mut world = World::default();
    let (c, bag) = creature_with_bag(&mut world, 1);
    world.set_dead_for_test(c, false);
    assert!(world.holdings(bag).unwrap().inventory.is_empty());
    assert!(set_mouse_over(&world, c, bag));
    world.set_dead_for_test(c, true);
    assert!(set_mouse_over(&world, c, bag));
}

/// `CMP dword ptr [EAX + 0x600], 0x0 / JZ 0x006A002F` (0x006A0019): a bag whose body-bag flag is clear is not
/// marked.
#[test]
fn ccreature_set_mouse_over_0x0069fff0_skips_a_bag_whose_flag_is_clear() {
    let mut world = World::default();
    let (c, bag) = creature_with_bag(&mut world, 0);
    assert!(!set_mouse_over(&world, c, bag));
    // Any non-zero flag passes the CMP with 0.
    crate::world::objects::placeables::set_is_body_bag(&mut world, bag, 7);
    assert!(set_mouse_over(&world, c, bag));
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
    if let Some(h) = world.placeable_mut(not_bag) {
        h.container.is_body_bag = 1;
    }
    world.creature_data_mut(lone).corpse.body_bag = Some(not_bag);
    assert!(!set_mouse_over(&world, lone, not_bag));
    // The bag destroyed: the recorded id names nothing.
    let _ = world.destroy(bag);
    assert!(!set_mouse_over(&world, c, bag));
}

/// The id comes from the hovered creature's own +0x790 (0x006A0003): another creature's bag, or another placeable
/// with the flag, is not marked.
#[test]
fn ccreature_set_mouse_over_0x0069fff0_marks_only_its_own_bag() {
    let mut world = World::default();
    let (c, bag) = creature_with_bag(&mut world, 1);
    let (_, other_bag) = creature_with_bag(&mut world, 1);
    let flagged = world.add(ObjectType::Placeable, "f", "f", 0, Vec3::ZERO);
    crate::world::objects::placeables::set_is_body_bag(&mut world, flagged, 1);
    assert!(set_mouse_over(&world, c, bag));
    assert!(!set_mouse_over(&world, c, other_bag));
    assert!(!set_mouse_over(&world, c, flagged));
}

/// `GameModeExplore::SetHoverObject` (0x0070C040): the old hover's slot 0x1B4 with 0 (0x0070C07D), the new hover's
/// with 1 (0x0070C08F), and the id given stored as the hover (attribute 0x00C36048, 0x0070C0A3) after both, so the
/// marks afterwards are the given hover's alone (and a creature's flagged bag's, 0x0069FFF0), whatever the hover
/// was before: the old object no longer marked, its glow fallen to 0, the new one lit at 1. The id the same as the
/// hover (`CMP EBX, EAX / JZ` at 0x0070C04F) calls and stores nothing, so what is marked stays as it was.
#[test]
fn game_mode_explore_set_hover_object_0x0070c040_marks_follow_the_stored_hover_alone() {
    let mut world = World::default();
    let (c, bag) = creature_with_bag(&mut world, 1);
    let p = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    let q = world.add(ObjectType::Placeable, "q", "q", 0, Vec3::ZERO);
    let all = [c, bag, p, q];
    let marked = |hover: u32| -> Vec<bool> { all.iter().map(|&id| set_mouse_over(&world, hover, id)).collect() };
    for hover in all {
        let expected: Vec<bool> = all.iter().map(|&id| id == hover || (hover == c && id == bag)).collect();
        assert_eq!(marked(hover), expected, "hover {hover}");
    }
    assert_eq!(hover_glow(&world, p, c), GlowLevel::None);
    assert_eq!(hover_glow(&world, c, c), GlowLevel::Lit);
}

/// `GetObjectById` (0x005D5BE0) answering null (`TEST ESI/EDI` at 0x0070C06F and 0x0070C083): a hover of -1
/// (`Leave`'s `SetHoverObject(-1)`) or of an object since destroyed marks no object.
#[test]
fn game_mode_explore_set_hover_object_0x0070c040_a_hover_with_no_object_marks_nothing() {
    let mut world = World::default();
    let (c, bag) = creature_with_bag(&mut world, 1);
    let p = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    let gone = world.add(ObjectType::Creature, "g", "g", 0, Vec3::ZERO);
    let _ = world.destroy(gone);
    for hover in [crate::scripting::value::OBJECT_INVALID, gone] {
        for id in [c, bag, p] {
            assert!(!set_mouse_over(&world, hover, id), "hover {hover}, object {id}");
        }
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
        }
    }
}

/// `TEST AL, AL / JZ 0x00696675` after slot 0x19C (0x006965ED): an object that cannot glow is at 0, trap and marks
/// whatever; `JZ 0x00696675` after slot 0x1A4 (0x00696603): a placeable out of view is at 0 even with the key held.
/// The mouse-over, set or not, passes neither: `UpdateGlow` asks 0x19C, 0x1A4 and the trap before +0x42F.
#[test]
fn ccobject_update_glow_0x006965e0_is_none_when_it_cannot_glow_or_is_out_of_view() {
    let mut world = World::default();
    let trapped = placeable(&mut world, true);
    let plain = placeable(&mut world, false);
    for id in [trapped, plain] {
        let o = world.placeable(id);
        for marks in [ALL_MARKS, GlowMarks::default()] {
            assert_eq!(update_glow(o, false, true, marks), GlowLevel::None, "{id}");
            assert_eq!(update_glow(o, true, false, marks), GlowLevel::None, "{id}");
        }
    }
}

/// 0x00696612 to 0x00696627: a placeable's detected trap (+0x5EC) gives 2, lit or not, the mouse-over neither way
/// changing it.
#[test]
fn ccobject_update_glow_0x006965e0_a_detected_trap_is_level_2_lit_or_not() {
    let mut world = World::default();
    let p = placeable(&mut world, true);
    let o = world.placeable(p);
    assert_eq!(update_glow(o, true, true, GlowMarks::default()), GlowLevel::Trapped);
    assert_eq!(update_glow(o, true, true, ALL_MARKS), GlowLevel::Trapped);
}

/// A creature's slot 0x24 is `Stub::ReturnZero` (0x004137B0, `TEST EAX, EAX / JZ` at 0x0069660E): a trap state on
/// it gives no 2, and the key lights it at 1, so a lit creature still gets its own colour from SetGlow and not the
/// placeable's trapped one.
#[test]
fn ccobject_update_glow_0x006965e0_a_creature_has_no_trap_level() {
    let mut world = World::default();
    let c = glowing(&mut world, ObjectType::Creature);
    let o = world.placeable(c);
    assert_eq!(update_glow(o, true, true, GlowMarks::default()), GlowLevel::None);
    assert_eq!(update_glow(o, true, true, KEY), GlowLevel::Lit);
    assert_eq!(
        set_glow(update_glow(o, true, true, KEY), false),
        Some(CREATURE_GLOW_FRIENDLY)
    );
}

/// 0x0070C94B: each creature of the list gets the flag in its +0x430: marked with 1 (the list handed), cleared with
/// 0 (the caller hands none). Only the listed creatures are written: the caller's clear of the old list and mark of
/// the rebuilt one (0x007125AB-0x007125C5) leaves exactly the new list marked, one that left the box cleared.
#[test]
fn set_drag_select_highlight_0x0070c900_marks_only_the_listed_creatures() {
    let (mut w, a) = glow_world();
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    assert!(set_drag_select_highlight(&w, &[a], a));
    assert!(!set_drag_select_highlight(&w, &[], a));
    assert!(!set_drag_select_highlight(&w, &[a], b));
    assert!(!set_drag_select_highlight(&w, &[b], a));
    assert!(set_drag_select_highlight(&w, &[b], b));
}

/// 0x0070C951: the creature marked is lit at level 1 by +0x430 alone (0x0069664D), where slots 0x19C and 0x1A4 let
/// it glow; where they do not, the mark lights nothing.
#[test]
fn set_drag_select_highlight_0x0070c900_a_marked_creature_glows_at_level_1() {
    let (w, c) = glow_world();
    let marks = GlowMarks {
        drag_select: set_drag_select_highlight(&w, &[c], c),
        ..GlowMarks::default()
    };
    let o = w.placeable(c);
    assert_eq!(update_glow(o, true, true, marks), GlowLevel::Lit);
    assert_eq!(update_glow(o, false, true, marks), GlowLevel::None);
}

/// 0x0070C947: an id that is no creature (`GetCreatureById` null: nothing there, or another kind) is skipped, and
/// the walk goes on to the rest of the list.
#[test]
fn set_drag_select_highlight_0x0070c900_skips_an_id_with_no_creature() {
    let (mut w, c) = glow_world();
    let p = placeable(&mut w, false);
    let list = [0x7fff_0000, p, c];
    assert!(!set_drag_select_highlight(&w, &list, 0x7fff_0000));
    assert!(!set_drag_select_highlight(&w, &list, p));
    assert!(set_drag_select_highlight(&w, &list, c));
}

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
    assert_eq!(command.kind, crate::game::commands::USE_OBJECT);
    assert_eq!(command.ints, vec![3]);
    assert_eq!(command.objects, vec![door]);
    // The player's order raises PLAYER_COMMAND_ADDED and the use goes on to ORDER_RECEIVED after its click
    // (0x007F6370).
    assert!(command.player_issued);
}

/// `Orders::UseObject` 0x007F6550 gives nothing to a missing object or a user that is no creature.
#[test]
fn a_use_order_needs_an_object_and_a_creature_user() {
    let mut world = World::default();
    let user = world.add(ObjectType::Creature, "u", "u", 0, Vec3::ZERO);
    let door = world.add(ObjectType::Placeable, "d", "d", 0, Vec3::new(1.0, 0.0, 0.0));
    use_order(
        &mut crate::scripting::delivery::functions(&mut world).game,
        u32::MAX,
        user,
        3,
    );
    use_order(
        &mut crate::scripting::delivery::functions(&mut world).game,
        door,
        door,
        3,
    );
    assert!(world.orders(user).unwrap().commands.is_empty());
    assert!(world.orders(door).unwrap().commands.is_empty());
}

/// `Orders::UseObject` 0x007F6550 (0x007F6578 `CMP EBP,-0x1`): only -1 is no object, which OBJECT_INVALID is; any
/// other id is queued.
#[test]
fn use_order_0x007f6550_skips_only_minus_one() {
    /// Fixture: an object id other than -1 (any is ordered, a high one as much as another).
    const ANY_OTHER: u32 = 0x7F00_0000;

    let mut world = World::default();
    let user = world.add(ObjectType::Creature, "u", "u", 0, Vec3::ZERO);
    let mut f = crate::scripting::delivery::functions(&mut world);
    f.game.tables = &crate::game::commands::queue::CommandsGda;
    use_order(&mut f.game, crate::scripting::value::OBJECT_INVALID, user, 0);
    assert!(f.game.world.orders(user).unwrap().commands.is_empty());
    use_order(&mut f.game, ANY_OTHER, user, 0);
    let commands = &world.orders(user).unwrap().commands;
    assert_eq!(commands.back().map(|c| c.objects.clone()), Some(vec![ANY_OTHER]));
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
        (GlowLevel::Lit, true, Some(CREATURE_GLOW_HOSTILE)),
        (GlowLevel::Lit, false, Some(CREATURE_GLOW_FRIENDLY)),
        (GlowLevel::Trapped, true, None),
        (GlowLevel::Trapped, false, None),
    ] {
        assert_eq!(set_glow(level, hostile), colour, "{level:?} {hostile}");
    }
    assert_eq!(CREATURE_GLOW_HOSTILE, [130.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0]);
    assert_eq!(CREATURE_GLOW_FRIENDLY, [120.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0]);
}

/// `CCPlaceable::SetGlow` (0x0074BD00): level 0 (0x0074BD4D) gives `Vector3::Zero` (0x004D4F10), black; level 1
/// (0x0074BD39) pushes 0x00C0CBCC: (70, 70, 170)/255, blue; level 2 (0x0074BD25) 0x00C0CBD8: (130, 40, 40)/255,
/// red. `UpdateGlow` (0x006965E0) hands a placeable only 0, 1 or 2; each gets a colour, none is left unset, and the
/// three differ.
#[test]
fn ccplaceable_set_glow_0x0074bd00_gives_the_colour_of_the_level() {
    let each = [GlowLevel::None, GlowLevel::Lit, GlowLevel::Trapped].map(placeable_set_glow);
    assert_eq!(each, [[0.0; 3], PLACEABLE_GLOW_LIT, PLACEABLE_GLOW_TRAPPED]);
    assert_eq!(PLACEABLE_GLOW_LIT, [70.0 / 255.0, 70.0 / 255.0, 170.0 / 255.0]);
    assert_eq!(PLACEABLE_GLOW_TRAPPED, [130.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0]);
    assert_ne!(each[0], each[1]);
    assert_ne!(each[1], each[2]);
    assert_ne!(each[0], each[2]);
}

/// A placeable with a detected trap (+0x5EC) gets level 2 from `UpdateGlow` whatever its marks, and so the trap's
/// red, not the lit blue, even with the key held. Out of view (slot 0x1A4 false) it gets level 0 and so black,
/// trapped or lit.
#[test]
fn ccplaceable_set_glow_0x0074bd00_a_detected_trap_glows_red_over_the_key_in_view_alone() {
    let mut world = World::default();
    let p = placeable(&mut world, true);
    let o = world.placeable(p);
    assert_eq!(
        placeable_set_glow(update_glow(o, true, true, KEY)),
        PLACEABLE_GLOW_TRAPPED
    );
    assert_eq!(
        placeable_set_glow(update_glow(o, true, true, GlowMarks::default())),
        PLACEABLE_GLOW_TRAPPED
    );
    assert_eq!(placeable_set_glow(update_glow(o, true, false, KEY)), [0.0; 3]);
}

/// `CCPlaceable::SetRoomSeenState` 0x0074BDE0 stores the state given (0x0074BDEE): the placeable is in view (slot
/// 0x1A4, `IsRoomInView` 0x0074CA70) exactly while the latest state is in view, whatever the states before it.
/// 0x0074BDF4: a change of the rooms' state works the glow out again: a placeable whose rooms leave view goes to
/// level 0 with every mark set and a detected trap; back in view it is lit by its marks (or 2 by its trap) again.
#[test]
fn ccplaceable_set_room_seen_state_0x0074bde0_the_latest_state_rules_in_view() {
    use crate::world::rooms::{RoomSeen::InView, RoomSeen::NeverSeen, RoomSeen::SeenBefore, is_room_in_view};
    let mut world = World::default();
    let plain = placeable(&mut world, false);
    let trapped = placeable(&mut world, true);
    let (plain, trapped) = (world.placeable(plain), world.placeable(trapped));
    for (state, lit) in [(NeverSeen, false), (InView, true), (SeenBefore, false), (InView, true)] {
        assert_eq!(is_room_in_view(state), lit, "state {state:?}");
        let level = |o| update_glow(o, true, is_room_in_view(state), ALL_MARKS);
        let (plain_level, trapped_level) = if lit {
            (GlowLevel::Lit, GlowLevel::Trapped)
        } else {
            (GlowLevel::None, GlowLevel::None)
        };
        assert_eq!(level(plain), plain_level, "state {state:?}");
        assert_eq!(level(trapped), trapped_level, "state {state:?}");
    }
}
