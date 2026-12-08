use super::*;
use crate::math::Vec3;

/// `CCCreature::OnPositionChanged` (0x006B5EF0) marks only for the controlled creature, and only its own area's
/// map: an area's map is marked at the controlled creature's place while it stands there, and at no place while it
/// stands in another area.
#[test]
fn only_the_controlled_creature_marks_and_only_its_own_areas_map() {
    use crate::world::state::object::ObjectType;
    let mut w = crate::world::World::default();
    let (here, there) = (
        w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO),
        w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO),
    );
    let hero = w.hero();
    w.put_in_area(hero, here);
    w.place_mut(hero).unwrap().position = Vec3::new(10.0, 20.0, 0.0);
    w.party_state_mut().selection.put(&[hero]);
    w.add(ObjectType::Creature, "other", "other", here, Vec3::new(50.0, 50.0, 0.0));
    assert_eq!(marking_place(&w, here), Some((10.0, 20.0)), "the controlled creature's");
    assert_eq!(marking_place(&w, there), None, "not another area's map");
}
/// A world with one waypoint at `at` and a 60 by 30 m grid whose cell (5, 2), corner (30, 12), is explored.
fn noted(at: Vec3) -> (crate::world::World, u32, Grid) {
    let mut w = crate::world::World::default();
    let area = w.add(
        crate::world::state::object::ObjectType::Area,
        "a",
        "a",
        w.module(),
        Vec3::ZERO,
    );
    let note = w.add(crate::world::state::object::ObjectType::Waypoint, "n", "n", area, at);
    let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert!(g.mark_position(30.0, 12.0));
    (w, note, g)
}

/// 0x007C9C1A: `SETZ` on `NoExploredCellNear`, so an object near an explored cell's corner is visible and, with
/// none near, the flag written is false, not left as it was.
#[test]
fn an_object_is_visible_exactly_when_an_explored_cell_is_near() {
    // 34 m right of the corner, within SEEN; 34.5 m, past it.
    let (w, note, g) = noted(Vec3::new(64.0, 12.0, 0.0));
    assert_eq!(g.update_map_note_visible(&w, note), Some(true));
    let (w, note, g) = noted(Vec3::new(64.5, 12.0, 0.0));
    assert_eq!(g.update_map_note_visible(&w, note), Some(false));
    // A grid with nothing explored has no cell near anything.
    let (w, note, _) = noted(Vec3::new(30.0, 12.0, 0.0));
    let empty = Grid::new(0.0, 0.0, 60.0, 30.0);
    assert_eq!(empty.update_map_note_visible(&w, note), Some(false));
}
/// 0x007C9C0A: the place tested is the object's own (+0x120), as it is now.
#[test]
fn an_object_is_tested_where_it_stands() {
    let (mut w, note, g) = noted(Vec3::new(30.0, 12.0, 0.0));
    assert_eq!(g.update_map_note_visible(&w, note), Some(true));
    w.place_mut(note).unwrap().position = Vec3::new(30.0, 50.0, 0.0);
    assert_eq!(g.update_map_note_visible(&w, note), Some(false));
    w.place_mut(note).unwrap().position = Vec3::new(31.0, 13.0, 0.0);
    assert_eq!(g.update_map_note_visible(&w, note), Some(true));
}

/// 0x007C9A50 reads only x and y of the place 0x007C9C0A passes: the height plays no part.
#[test]
fn an_objects_height_does_not_hide_it() {
    let (w, note, g) = noted(Vec3::new(30.0, 12.0, 500.0));
    assert_eq!(g.update_map_note_visible(&w, note), Some(true));
}

/// 0x007C9C08: an id naming no object sets nothing.
#[test]
fn an_id_naming_no_object_gives_nothing() {
    let (w, _, g) = noted(Vec3::new(30.0, 12.0, 0.0));
    assert_eq!(
        g.update_map_note_visible(&w, crate::scripting::value::OBJECT_INVALID),
        None
    );
}

/// The world of [`noted`] with a second object, far (40 m above the explored corner, past SEEN): (world, near, far,
/// grid).
fn near_and_far() -> (crate::world::World, u32, u32, Grid) {
    let (mut w, near, g) = noted(Vec3::new(31.0, 13.0, 0.0));
    let area = w.place(near).unwrap().area;
    let far = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "f",
        "f",
        area,
        Vec3::new(30.0, 52.0, 0.0),
    );
    (w, near, far, g)
}

/// 0x007C9E57-0x007C9E94 and 0x007C9EC0-0x007C9ED5: each map note and each plot giver takes `UpdateMapNoteVisible`,
/// near visible and far fogged, whatever the PlotAssist option.
#[test]
fn map_notes_and_plot_givers_take_the_explored_test() {
    let (w, near, far, g) = near_and_far();
    for (case, v) in [
        ("notes", g.update_map_note_visibility(&w, &[near, far], &[], &[], 0)),
        (
            "givers",
            g.update_map_note_visibility(&w, &[], &[near, far], &[], PLOT_ASSIST_DESTINATIONS_SHOWN + 1),
        ),
    ] {
        assert_eq!(v.get(&near), Some(&true), "{case}");
        assert_eq!(v.get(&far), Some(&false), "{case}");
    }
}
/// 0x007C9EE8 `SETG` on 1, then 0x007C9F2C: at the option 1 or below a plot destination takes the test.
#[test]
fn plot_destinations_take_the_test_at_plot_assist_one_or_below() {
    let (w, near, far, g) = near_and_far();
    for level in [0, PLOT_ASSIST_DESTINATIONS_SHOWN] {
        let v = g.update_map_note_visibility(&w, &[], &[], &[near, far], level);
        assert_eq!(v.get(&near), Some(&true));
        assert_eq!(v.get(&far), Some(&false), "PlotAssist {level}");
    }
}

/// 0x007C9F21: above 1, every plot destination is set visible without the test, a far one too.
#[test]
fn plot_destinations_are_visible_above_plot_assist_one() {
    let (w, near, far, g) = near_and_far();
    let v = g.update_map_note_visibility(&w, &[], &[], &[near, far], PLOT_ASSIST_DESTINATIONS_SHOWN + 1);
    assert_eq!(v.get(&near), Some(&true));
    assert_eq!(v.get(&far), Some(&true));
    // Nothing explored at all: still visible.
    let empty = Grid::new(0.0, 0.0, 60.0, 30.0);
    let v = empty.update_map_note_visibility(&w, &[], &[], &[far], PLOT_ASSIST_DESTINATIONS_SHOWN + 1);
    assert_eq!(v.get(&far), Some(&true));
}

/// The flag is the object's (+0x25C), laid notes, givers, destinations in turn: the last list's verdict stands.
#[test]
fn an_object_on_several_lists_keeps_the_last_verdict() {
    let (w, _, far, g) = near_and_far();
    // A fogged note and giver that is a destination with PlotAssist above 1 ends visible.
    let v = g.update_map_note_visibility(&w, &[far], &[far], &[far], PLOT_ASSIST_DESTINATIONS_SHOWN + 1);
    assert_eq!(v.get(&far), Some(&true));
    // At PlotAssist 1 the destination's own test agrees with the others: fogged.
    let v = g.update_map_note_visibility(&w, &[far], &[far], &[far], PLOT_ASSIST_DESTINATIONS_SHOWN);
    assert_eq!(v.get(&far), Some(&false));
}

/// 0x007C9F1D and 0x007C9C08: an id naming no object gets no flag, on any list, at any PlotAssist.
#[test]
fn ids_naming_no_object_get_no_flag() {
    let (w, near, _, g) = near_and_far();
    let none = crate::scripting::value::OBJECT_INVALID;
    for level in [0, PLOT_ASSIST_DESTINATIONS_SHOWN + 1] {
        let v = g.update_map_note_visibility(&w, &[none], &[none], &[none, near], level);
        assert_eq!(v.get(&none), None);
        assert_eq!(v.len(), 1);
    }
}
