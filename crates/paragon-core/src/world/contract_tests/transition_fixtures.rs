//! Area transitions, arrival, and party placement.

use super::area_list_fixtures::lists;
use super::area_object_fixtures::enter;
use super::{area, bare_world, call, object, text};
use crate::math::Vec3;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The script's DoAreaTransition(area, waypoint) (command 745), run by the hero: its answer.
pub(super) fn do_area_transition(w: &mut World, area_tag: &str, waypoint: &str) -> Value {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::DO_AREA_TRANSITION,
        &[text(area_tag), text(waypoint)],
    )[0]
    .clone()
}

/// The transition the loading mode was asked for, as (area tag, waypoint tag).
pub(super) fn transition_asked(w: &World) -> Option<(String, String)> {
    w.transition_asked()
}

/// A campaign of two lists, "l" holding a, b and c in that order and "m" holding d, the party in a, which alone is
/// built: (world, a).
pub(super) fn campaign() -> (World, u32) {
    let mut w = bare_world();
    lists(
        &mut w,
        &[("a", "l", None), ("b", "l", None), ("c", "l", None), ("d", "m", None)],
    );
    let a = area(&mut w, "a");
    crate::world::area::enter_area(&mut w, a);
    (w, a)
}

/// The loading mode's arrival read for `target` (`GameModeLoading::UpdateAreaTransition` 0x006C7380 over
/// `ReadArrivalPoint` 0x006C7080): the area the party is in, or one the module has no row for (`row` false), answers
/// false; any other sets the light loading or the swap by its list. Whether the load failed, and its kind after.
pub(super) fn arrival_read(w: &mut World, target: &str, row: bool) -> (bool, i32) {
    use crate::world::transition::{arrival_load_kind, is_current_area, same_list};
    let same = same_list(w.current_list(), w.list_of(target).as_deref());
    let here = w
        .place(w.hero())
        .and_then(|h| w.get(h.area))
        .is_some_and(|a| is_current_area(Some(&a.tag), target));
    w.begin_loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
    let failed = w.update_area_transition(target, |w| {
        if !row || here {
            return false;
        }
        w.set_load_kind(arrival_load_kind(same) as i32);
        true
    });
    (failed.is_some(), w.interface().loading_kind)
}

/// Whether the load is under way, whether it shows the world map as its screen, and its error.
pub(super) fn load_state(w: &World) -> (bool, bool, i32) {
    let i = w.interface();
    (i.loading.active, i.loading_world_map_asked, i.loading_error)
}

/// The loading mode entered with a load of `kind`.
pub(super) fn loading_kind(w: &mut World, kind: i32) {
    w.begin_loading(kind);
}

/// The load's kind.
pub(super) fn load_kind(w: &World) -> i32 {
    w.interface().loading_kind
}

/// The waypoint the arrival names, found as `ReadArrivalPoint` finds it (`GetWaypointIdByTag` 0x005FF890): its place
/// and its turn.
pub(super) fn arrival_waypoint(w: &World, tag: &str) -> Option<(Vec3, crate::math::Quat)> {
    crate::world::transition::find_waypoint(w, tag)
}

/// `id`'s placed turn (a waypoint's quaternion), as its template gives it.
pub(super) fn turned(w: &mut World, id: u32, turn: crate::math::Quat) {
    w.place_mut(id).expect("the object").rotation = turn;
}

/// A transition's arrival point at `at`, its right +x, its ahead +y, facing `facing` degrees.
pub(super) fn arrival_at(at: Vec3, facing: f32) -> crate::world::transition::Arrival {
    crate::world::transition::Arrival {
        at,
        right: Vec3::new(1.0, 0.0, 0.0),
        ahead: Vec3::new(0.0, 1.0, 0.0),
        facing,
    }
}

/// The arrival point the party's tests use: (10, 20, 0), facing 0.
pub(super) fn arrival() -> crate::world::transition::Arrival {
    arrival_at(Vec3::new(10.0, 20.0, 0.0), 0.0)
}

/// `c`'s follower state set as a script's SetFollowerState sets it (1 active, 3 in the pool and out of the party).
pub(super) fn follower_state(w: &mut World, c: u32, state: i32) {
    crate::game::party::membership::set_follower_state(w, c, state);
}

/// `c` made a follower outside the party (`CCParty` +0x260), in no pool.
pub(super) fn non_party_follower(w: &mut World, c: u32) {
    crate::game::party::membership::add_non_party_follower(&mut crate::scripting::delivery::functions(w).game, c);
}

/// `c` made the controlled creature.
pub(super) fn controlled(w: &mut World, c: u32) {
    crate::game::party::selection::set_selection(w, c, false);
}

/// The party's members.
pub(super) fn party_members(w: &World) -> Vec<u32> {
    crate::game::party::membership::members(w)
}

/// A party crossing from "old" to "new": the hero and an active ally, the ally still in "old" at (5, 5, 0), the hero
/// already put into "new" by the transition: (world, hero, ally, new).
pub(super) fn party_crossing() -> (World, u32, u32, u32) {
    let mut w = bare_world();
    let hero = w.hero();
    let old = area(&mut w, "old");
    let new = area(&mut w, "new");
    enter(&mut w, hero, old);
    let ally = object(&mut w, old, ObjectType::Creature, "ally", Vec3::new(5.0, 5.0, 0.0));
    follower_state(&mut w, ally, 1);
    enter(&mut w, hero, new);
    (w, hero, ally, new)
}

/// `GameModeLoading::PlaceParty` (0x006C73C0) at `arrival`, `safe` standing for `CCArea::GetSafeLocation` (asked with
/// the member and its spot): the creatures the pause row was played on, and the members asked of `safe` with their
/// spots.
pub(super) fn place_party(
    w: &mut World,
    arrival: crate::world::transition::Arrival,
    mut safe: impl FnMut(u32, Vec3) -> Option<Vec3>,
) -> (Vec<u32>, Vec<(u32, Vec3)>) {
    let mut asked = Vec::new();
    let played = crate::world::transition::place_party(w, &crate::game::NoTables, arrival, |_, member, spot| {
        asked.push((member, spot));
        safe(member, spot)
    });
    (played, asked)
}

/// `c` as a save's load leaves it: its first-entry flag set (`CCCreature::LoadFromStruct` 0x006BE980, +0xC54).
pub(super) fn restored(w: &mut World, c: u32) {
    w.mark_spawned(c);
}

/// The creatures a SPAWN is queued to, in the queue's order, the queue emptied.
pub(super) fn spawns_queued(w: &mut World) -> Vec<u32> {
    std::iter::from_fn(|| w.next_given_to())
        .filter(|(_, q)| q.event.kind == crate::scripting::events::SPAWN)
        .map(|(to, _)| to)
        .collect()
}

/// The spot of `member`'s arrival slot behind `leader` about [`arrival`] (the arrival table, the sides not swapped).
pub(super) fn slot_spot(w: &World, member: u32, leader: u32) -> Vec3 {
    use crate::game::party::follow::{SLOTS, slot_of, slot_offset};
    let a = arrival();
    let (x, y) = slot_offset(slot_of(w, member, leader).unwrap_or(SLOTS), true, false);
    a.at + a.right * x + a.ahead * y
}

/// `id`'s facing in the game's degrees.
pub(super) fn facing_degrees(w: &World, id: u32) -> f32 {
    w.place(id).expect("the object").facing()
}

/// `id` turned to `facing` degrees.
pub(super) fn faces(w: &mut World, id: u32, facing: f32) {
    w.place_mut(id).expect("the object").set_facing(facing);
}

/// Whether `id` is active.
pub(super) fn is_active(w: &World, id: u32) -> bool {
    w.activity(id).expect("the object").is_active()
}

/// `c`'s state flag `key` (immortal, plot) set to 1 and its local int `name` to `value`, as its template leaves them.
pub(super) fn flagged(w: &mut World, c: u32, keys: &[&'static str], name: &str, value: i32) {
    assert!(w.get(c).is_some(), "the creature");
    for &key in keys {
        w.set_object_field(c, key, crate::world::state::record::Value::Int(1));
    }
    w.script_state_mut(c)
        .expect("the creature")
        .locals
        .ints
        .insert(name.into(), value);
}

/// `c`'s state flag `key` and local int `name`.
pub(super) fn flag_and_local(w: &World, c: u32, key: &str, name: &str) -> (Option<i32>, Option<i32>) {
    let local = w.script_state(c).expect("the creature").locals.ints.get(name).copied();
    (w.object_field(c, key).and_then(|v| v.word()), local)
}

/// Whether the host was told to move `id`'s drawn body to its new place.
pub(super) fn placed_told(w: &World, id: u32) -> bool {
    w.is_placed(id)
}

/// What the host was told of creatures stopped hard (`MovementController::HardStop` 0x00A63AF0) and paths cleared
/// (`MovementPath::Clear` 0x00A62F30), let go.
pub(super) fn forget_stops(w: &mut World) {
    w.forget_told::<crate::world::state::movement_controller::HardStopped>();
    w.forget_told::<crate::world::state::movement_controller::PathCleared>();
}

/// Whether `id` was stopped hard, and whether its path was cleared.
pub(super) fn stopped_and_cleared(w: &World, id: u32) -> (bool, bool) {
    (
        w.told_iter::<crate::world::state::movement_controller::HardStopped>()
            .any(|s| s.creature == id),
        w.told_iter::<crate::world::state::movement_controller::PathCleared>()
            .any(|c| c.creature == id),
    )
}

/// The hero put at `at` facing `facing` by a transition (`put_hero`), the host having filed the hero as placed before.
pub(super) fn hero_put(w: &mut World, at: Vec3, facing: f32) {
    let hero = w.hero();
    w.mark_placed(hero);
    crate::world::transition::put_hero(w, at, facing);
}

/// Whether the loading mode runs the LOD update (its gate +0x14B).
pub(super) fn lod_updates(w: &World) -> bool {
    w.should_update_lod(false)
}

/// The light loading's step after `PlaceParty`: the LOD gate set (0x006C8650).
pub(super) fn lod_gate_set(w: &mut World) {
    w.set_loading_lod();
}

/// The light loading's last step (0x006C868D): the load's kind made the area load steps'; whether there was a load.
pub(super) fn to_area_load_steps(w: &mut World) -> bool {
    w.begin_area_load_steps()
}
