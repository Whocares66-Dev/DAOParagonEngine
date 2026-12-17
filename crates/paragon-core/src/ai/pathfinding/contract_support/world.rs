//! World, creature, party, and in-the-way fixtures.

use super::{Blocked, Data, Functions, ObjectType, SafeProbe, Vec3, Verdict, World};

/// A creature at `at` in an area of its own, active.
pub(crate) fn in_area(w: &mut World, at: Vec3) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.activity_mut(c).unwrap().active = true;
    c
}

/// Another creature at `at` in `c`'s area, active.
pub(crate) fn beside(w: &mut World, c: u32, at: Vec3) -> u32 {
    let area = w.place(c).unwrap().area;
    let o = w.add(ObjectType::Creature, "o", "o", area, at);
    w.activity_mut(o).unwrap().active = true;
    o
}

/// `c` made a member of the active party, its party byte (+0xC95) as its update makes it.
pub(crate) fn join_party(w: &mut World, c: u32) {
    crate::game::party::membership::set_follower_state(w, c, crate::game::party::membership::ACTIVE);
    crate::game::creature_update::refresh_party_byte(w, c);
}

/// `c` made the controlled creature: a member, and the selection's first.
pub(crate) fn control(w: &mut World, c: u32) {
    join_party(w, c);
    crate::game::party::selection::set_selection(w, c, false);
}

/// A rule called on the game over `w` and `tables` (none: the world alone), as a script's call or the host's turn
/// gives it: the script functions' record, its `game` the game.
pub(crate) fn on_game<'w, R>(
    w: &'w mut World,
    tables: Option<&'w dyn Data>,
    call: impl FnOnce(&mut Functions<'w>) -> R,
) -> R {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = tables.unwrap_or(&crate::game::NO_TABLES);
    call(&mut f)
}

/// A creature at `at` in the module's area (a default world's hero's), active.
pub(crate) fn creature(w: &mut World, at: Vec3) -> u32 {
    let o = w.add(ObjectType::Creature, "c", "c", w.module(), at);
    w.activity_mut(o).unwrap().active = true;
    o
}

/// A [`creature`] made a member of the active party.
pub(crate) fn member(w: &mut World, at: Vec3) -> u32 {
    let o = creature(w, at);
    join_party(w, o);
    o
}

/// `c` given the ghost flag (SetCreatureIsGhost, +0xC90).
pub(crate) fn make_ghost(w: &mut World, c: u32) {
    w.creature_data_mut(c).controller.ghost = 1;
}

/// The world's creature trees as the frame's rebuild makes them (`CCArea::RebuildCreatureTree` 0x00686C10), every room
/// seen.
pub(crate) fn rebuild_trees(w: &mut World) {
    crate::world::area::creature_tree::rebuild_creature_trees(w, &|_, _, _| true, &|_, _| {
        crate::world::rooms::RoomMask::ALL
    });
}

/// The kinds of the commands queued on `c`, front first.
pub(crate) fn queued_kinds(w: &World, c: u32) -> Vec<i32> {
    w.orders(c)
        .map_or_else(Vec::new, |o| o.commands.iter().map(|c| c.kind).collect())
}

/// The tables a push is judged by: apr_base's PerSpace and BumpLevel by appearance row, and a safe-spot search that
/// notes the spot and reach it was asked and answers `found` (`None`: the spot asked).
pub(crate) struct PushTables {
    pub(crate) per_space: fn(i32) -> f32,
    pub(crate) bump: fn(i32) -> i32,
    pub(crate) found: Option<Option<Vec3>>,
    pub(crate) asked: std::cell::Cell<Option<(Vec3, f32)>>,
}

impl PushTables {
    /// Every PerSpace 0.35, BumpLevel 120 for appearance 2 and 100 for the rest, the spot asked found.
    pub(crate) fn even() -> Self {
        Self {
            per_space: |_| 0.35,
            bump: |row| if row == 2 { 120 } else { 100 },
            found: None,
            asked: std::cell::Cell::new(None),
        }
    }

    /// PerSpace 0.5 for appearance 2 and 0.2 for the rest, every BumpLevel 100, the search answering `found`.
    pub(crate) fn sized(found: Option<Vec3>) -> Self {
        Self {
            per_space: |row| if row == 2 { 0.5 } else { 0.2 },
            bump: |_| 100,
            found: Some(found),
            asked: std::cell::Cell::new(None),
        }
    }
}

impl Data for PushTables {
    fn m2da_int(&self, _: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (column == "BumpLevel").then(|| (self.bump)(row))
    }
    fn m2da_float(&self, _: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        (column == "PerSpace").then(|| (self.per_space)(row))
    }
    fn get_safe_location(
        &self,
        _: Option<&crate::ai::pathfinding::grid::WalkGrid>,
        at: Vec3,
        ask: crate::ai::pathfinding::placement::SafeLocationAsk,
        _: &SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        self.asked.set(Some((at, ask.max_radius)));
        Some(crate::test_support::found_or_nothing(self.found.unwrap_or(Some(at))))
    }
}

/// One run of the move update's in-the-way step for `walker`, standing where it is, its next waypoint `delta` away,
/// every creature in combat when `fighting` and none otherwise, every room seen: the verdict.
pub(crate) fn way_step(
    f: &mut Functions<'_>,
    walker: u32,
    delta: Vec3,
    fighting: bool,
    blocked: &mut Blocked,
) -> Verdict {
    let at = f.game.world.place(walker).map_or(Vec3::ZERO, |o| o.position);
    crate::ai::in_way::step(
        &mut f.game,
        walker,
        at,
        delta,
        false,
        fighting,
        Some(blocked),
        &|_, _| fighting,
        &|_, _, _| true,
    )
}

/// `HandleCreaturesInTheWay`'s judgement (0x007A3810) out of combat of `list` in the way of `walker` at `at` toward
/// `probe`, `follow` its move's flag 12.
pub(crate) fn judged(f: &mut Functions<'_>, walker: u32, at: Vec3, probe: Vec3, list: &[u32], follow: bool) -> Verdict {
    crate::ai::in_way::judge(&mut f.game, walker, at, probe, list, follow, &|_, _| false)
}

/// `c` hidden, its fade-out run to its end.
pub(crate) fn hide(w: &mut World, c: u32) {
    crate::world::objects::scene::set_visible(&mut crate::scripting::delivery::functions(w).game, c, false, 0.0, 0.0);
    crate::world::objects::scene::tick_scene(w, 1.0, 1.0);
    crate::world::objects::scene::tick_scene(w, 1.0, 1.0);
}

/// The hero put into an area of its own, active (a creature with a controller).
pub(crate) fn hero_in_an_area(w: &mut World) -> u32 {
    let hero = w.hero();
    let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
    w.put_in_area(hero, area);
    w.activity_mut(hero).unwrap().active = true;
    hero
}

/// Where `c` stands.
pub(crate) fn position_of(w: &World, c: u32) -> Vec3 {
    w.place(c).unwrap().position
}

/// An active creature at `at` in `area`, put by the client update in a room in view (the shown-in-room flag,
/// 0x006BD591).
pub(crate) fn in_room(w: &mut World, area: u32, at: Vec3) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.activity_mut(c).unwrap().active = true;
    crate::world::creature::room_visibility::set_shown_in_room(w, c, true);
    c
}
