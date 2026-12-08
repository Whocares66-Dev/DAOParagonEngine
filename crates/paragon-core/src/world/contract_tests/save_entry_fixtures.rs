//! Post-campaign saves and their entry point.

use super::area_list_fixtures::{entered, lists};
use super::{area, bare_world, object, world};
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A save's kind: the post-campaign save's, which writes the epilogue's entry (`SaveKind::PostCampaign`).
pub(super) const POST_CAMPAIGN: i32 = crate::save::ask::SaveKind::PostCampaign as i32;

/// The post-campaign table (post_game_save, row 1) with its list cell and its area cell, each where given.
pub(super) fn post_campaign_names(list: Option<&str>, area: Option<&str>) -> crate::test_support::TableRows {
    use crate::tables::post_game_save;
    use crate::world::transition::POST_CAMPAIGN_ENTRY_ROW;
    let mut cells = crate::test_support::TableRows::default();
    for (column, value) in [("AreaList", list), ("Area", area)] {
        if let Some(v) = value {
            cells = cells.text(post_game_save::ID, column, POST_CAMPAIGN_ENTRY_ROW, v);
        }
    }
    cells
}

/// The post-campaign table with the place `position` and the turn `orientation`, the position's cells at the indices
/// `missing` left out.
pub(super) fn post_campaign_place(
    position: [f32; 3],
    orientation: [f32; 3],
    missing: &[usize],
) -> crate::test_support::TableRows {
    use crate::tables::post_game_save;
    use crate::world::transition::POST_CAMPAIGN_ENTRY_ROW;
    let mut cells = crate::test_support::TableRows::default();
    for (k, (column, value)) in ["PositionX", "PositionY", "PositionZ"]
        .into_iter()
        .zip(position)
        .enumerate()
    {
        if !missing.contains(&k) {
            cells = cells.float(post_game_save::ID, column, POST_CAMPAIGN_ENTRY_ROW, value);
        }
    }
    for (column, value) in ["OrientationX", "OrientationY", "OrientationZ"]
        .into_iter()
        .zip(orientation)
    {
        cells = cells.float(post_game_save::ID, column, POST_CAMPAIGN_ENTRY_ROW, value);
    }
    cells
}

/// The list "l" of areas a and b, the party entered into a; a hero creature in a at (1, 2, 0), a follower in b at
/// (5, 6, 0); the follower controlled where `follower_controlled`: (world, hero, follower).
pub(super) fn entry_world(follower_controlled: bool) -> (World, u32, u32) {
    let mut w = bare_world();
    let a = area(&mut w, "a");
    let b = area(&mut w, "b");
    lists(&mut w, &[("a", "l", None), ("b", "l", None)]);
    entered(&mut w, a);
    let hero = object(&mut w, a, ObjectType::Creature, "hero", Vec3::new(1.0, 2.0, 0.0));
    let follower = object(&mut w, b, ObjectType::Creature, "follower", Vec3::new(5.0, 6.0, 0.0));
    selection_put(&mut w, &[if follower_controlled { follower } else { hero }]);
    (w, hero, follower)
}

/// The selection put to `ids` behind the party's back (as a load's read puts it), whatever they are.
pub(super) fn selection_put(w: &mut World, ids: &[u32]) {
    w.party_state_mut().selection.put(ids);
}

/// The module's save entry (`CCModule::WriteToSave` 0x005FEC20) for a save of `kind` over `cells`: (list, area,
/// creature), none for the module's own entry.
pub(super) fn save_entry(
    w: &World,
    kind: i32,
    cells: Option<&crate::test_support::TableRows>,
) -> Option<(String, String, u32)> {
    let held = cells.map(entry_table);
    let tables: &dyn crate::world::game::Data = held.as_ref().map_or(&crate::game::NoTables, |t| t);
    crate::world::transition::module_write_to_save_entry(w, kind, tables).map(|e| (e.area_list, e.area, e.creature))
}

/// The install's post-campaign entry table (post_game_save) holding `cells`: its one row, as the shipped table has it,
/// so the save's readers find the table.
fn entry_table(cells: &crate::test_support::TableRows) -> crate::test_support::TableRows {
    use crate::world::transition::POST_CAMPAIGN_ENTRY_ROW;
    let mut table = cells.clone();
    table
        .ids
        .push((crate::tables::post_game_save::ID, vec![POST_CAMPAIGN_ENTRY_ROW]));
    table
}

/// A world in the loading mode (the save worker's) whose hero stands active and alive in its area at `at`, facing +x,
/// listed in a script trigger over (-1..1, -1..1): (world, trigger).
pub(super) fn hero_on_plate(at: Vec3) -> (World, u32) {
    use crate::math::Vec2;
    let (mut w, area) = world();
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Loading);
    let hero = w.hero();
    let trigger = object(&mut w, area, ObjectType::Trigger, "t", Vec3::ZERO);
    w.script_state_mut(trigger).expect("the trigger").script = "plate".into();
    let square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| Vec2::new(x, y));
    w.set_trigger_outlines(vec![(trigger, square.to_vec())]);
    crate::test_support::set_health(&mut w, hero, 10.0);
    w.activity_mut(hero).expect("the hero").active = true;
    let h = w.place_mut(hero).expect("the hero");
    h.position = at;
    h.orientation = Vec3::new(1.0, 0.0, 0.0);
    w.get_mut(hero).expect("the hero");
    w.creature_data_mut(hero).regions.push(trigger);
    (w, trigger)
}

/// `GameModeLoading::Worker` (0x006C6520) state 5 for a save of `kind` over `cells`: the hero record's place and turn,
/// none where they are the hero's own.
pub(super) fn hero_record(
    w: &mut World,
    kind: i32,
    cells: Option<&crate::test_support::TableRows>,
) -> Option<([f32; 3], [f32; 4])> {
    let held = cells.map(entry_table);
    let tables: &dyn crate::world::game::Data = held.as_ref().map_or(&crate::game::NoTables, |t| t);
    crate::world::transition::game_mode_loading_worker_hero_place(w, tables, kind)
}

/// The quaternion an object facing along `facing` is saved with.
pub(super) fn saved_turn(facing: Vec3) -> [f32; 4] {
    let mut w = bare_world();
    let hero = w.hero();
    w.place_mut(hero).expect("the hero").orientation = facing;
    w.place(hero)
        .expect("the hero")
        .saved_rotation(w.get(hero).expect("the hero"), w.placeable(hero))
        .to_array()
}

/// `id`'s orientation vector.
pub(super) fn orientation_vector(w: &World, id: u32) -> Vec3 {
    w.place(id).expect("the object").orientation
}
