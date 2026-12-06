//! Cycling the explore mode's target with the keyboard: the three candidate rules (a creature, a hostile, a usable
//! object) and the sorted step through the candidates, as `GameModeExplore` does it for
//! `SelectNext/PreviousCreatureTargetMessage`, `...HostileTargetMessage` and `...UsableObjectMessage`
//! (handlers 0x0070EE10 .. 0x0070F580).
//!
//! Each handler builds an `AreaObjectsIterator` over the controlled creature's area (0x007C5430 collects its objects the
//! rule accepts), then `TargetIterator::StepSortedTarget` (0x007C52C0) sorts them by screen x (`World::ObjectScreenX`
//! 0x007C4EB0, through `AreaObjectsIterator::LessByScreenX` 0x007C4F50), finds the current target in the sort and moves
//! by one, clamped to the ends: no wrap. The host answers what only it knows (the projection, the primary action kind
//! 0x0070CAD0, the object's selectable flags) in [`Candidate`].

/// `GameModeExplore::s_targetRadius` (0x00C36000), initialised by 0x00AD1C60 from 0x00AE7534: 40.0 m. The farthest, from
/// the camera, an object is offered by the three rules.
pub const TARGET_RADIUS: f32 = 40.0;

/// What a rule asks of an object, answered by the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    /// The object's id.
    pub id: u32,
    /// `World::ObjectScreenX`: its position's screen x, the sort key.
    pub screen_x: i32,
    /// The object's type byte (`+0x14`) is 6, a creature.
    pub is_creature: bool,
    /// `GetPrimaryActionKind` (0x0070CAD0) is not 0: a click on it does something.
    pub has_primary_action: bool,
    /// The object's flag at `+0x23C`, shown in its room
    /// ([`crate::world::state::object::model_state::ModelState::shown_in_room`]).
    pub flag_23c: bool,
    /// The slot 0x6C of its `+0x70` holder answers true: `CCObject::IsActive` (0x00699FA0,
    /// [`crate::world::state::activity::Activity::is_active`]).
    pub selectable: bool,
    /// `World::DistanceToCamera` (0x007C4E20).
    pub distance_to_camera: f32,
    /// `IsObjectOnScreen`.
    pub on_screen: bool,
}

/// Which handler's rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetRule {
    /// `IsCreatureTargetCandidate` (0x0070BFA0).
    Creature,
    /// `IsHostileTargetCandidate` (0x0070EF20).
    Hostile,
    /// `IsUsableObjectCandidate` (0x0070EFA0).
    Usable,
}

impl Candidate {
    /// The rule's test: the shared tail (flag, selectable, within [`TARGET_RADIUS`], on screen) and its own head.
    pub fn accepts(&self, rule: TargetRule) -> bool {
        let head = match rule {
            TargetRule::Creature => self.is_creature,
            TargetRule::Hostile => self.has_primary_action,
            TargetRule::Usable => self.has_primary_action && !self.is_creature,
        };
        head && self.flag_23c && self.selectable && self.distance_to_camera <= TARGET_RADIUS && self.on_screen
    }
}

/// `AreaObjectsIterator` (0x007C5430): the objects of the controlled creature's area, which the rules may offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaObjectsIterator {
    /// The area of the controlled creature (`CClientExoApp::GetControlledCreatureArea` 0x005D6B30); none where nobody is
    /// controlled (0x007C5440) or the creature is in no area (0x007C544F).
    area: Option<u32>,
}

impl AreaObjectsIterator {
    /// The iterator over the controlled creature's area.
    pub fn new(world: &crate::world::World) -> Self {
        let area = crate::game::party::selection::get_controlled_creature_area(world); // GetControlledCreature called at 0x007C5439
        Self { area }
    }

    /// `AreaObjectsIterator::CollectCandidates` (0x007C5430): the ids of the objects of that area (its object-id vector,
    /// area+0x690); none where there is no area. An id that resolves to no object is skipped (0x007C54B3). The vector is
    /// the area's list by ascending world x ([`crate::world::World::objects_by_x`]), walked from its start
    /// (0x007C5470..0x007C54D0), and that is the order the candidates reach the sort by screen x in, which shows where
    /// two stand at one screen x. An object that carries the area's id and is in none of its lists (none is made so in
    /// play) comes after the listed ones, by id.
    pub fn collect_candidates(&self, world: &crate::world::World) -> Vec<u32> {
        let Some(area) = self.area else { return Vec::new() };
        let mut ids: Vec<u32> = world
            .objects_by_x(area)
            .into_iter()
            .filter(|&id| id != area && world.get(id).is_some())
            .collect();
        let unlisted: Vec<u32> = world
            .ids()
            .into_iter()
            .filter(|&id| world.place(id).is_some_and(|o| o.area == area && id != area) && !ids.contains(&id))
            .collect();
        ids.extend(unlisted);
        ids
    }
}

/// `TargetIterator::StepSortedTarget` over the candidates the rule accepts: the id `step` (+1 next, -1 previous) from
/// `current` in screen-x order, clamped to the first and last. A current target not among them counts as index -1 (the
/// exe's `VectorIndexOf` miss), so a next lands on the first and a previous on the first too. `None` is the exe's -1
/// (nothing to target). The sort is the exe's library one (`std::_Sort` 0x007C51D0 with `LessByScreenX`,
/// [`crate::msvc_sort::sort`]): candidates at one screen x keep the order they were collected in up to 32 of them (its
/// insertion sort), and above that fall as its partitions leave them.
pub fn step_sorted_target(candidates: &[Candidate], rule: TargetRule, current: Option<u32>, step: i32) -> Option<u32> {
    let mut sorted: Vec<&Candidate> = candidates.iter().filter(|c| c.accepts(rule)).collect();
    if sorted.is_empty() {
        return None;
    }
    crate::msvc_sort::sort(&mut sorted, |a, b| a.screen_x < b.screen_x);
    let at = current
        .and_then(|id| sorted.iter().position(|c| c.id == id))
        .map_or(-1, |i| i as i32);
    // The exe clamps the low end at 0 and the high end at the last index.
    let to = (at + step).max(0).min(sorted.len() as i32 - 1);
    Some(sorted[to as usize].id)
}

/// `GameModeExplore::GetTargetingStartObjectId` (0x0070C7D0): the object a targeting mode starts from. The pending
/// target (`+0xBC`) if its object is there (`GetObjectById`, 0x0070C7DE), its slot 0x19C answers true (`can_glow`, which
/// the host answers by the object's kind) and it is not dead (`CCObject::ForScript_IsDead` 0x00695300, [`crate::world::World::is_dead`]);
/// else the selected target (`g_selectedTarget`), as it stands, whether its object is there or not (0x0070C80D .. 0x0070C815);
/// else the controlled creature where its object is there (`GetControlledCreature` 0x00694990); else none (-1).
pub fn get_targeting_start_object_id(
    world: &crate::world::World,
    pending: Option<u32>,
    selected: Option<u32>,
    can_glow: impl FnOnce(u32, &crate::world::state::object::Object) -> bool,
) -> Option<u32> {
    let live_pending = pending.filter(|&id| world.get(id).is_some_and(|o| can_glow(id, o)) && !world.is_dead(id));
    let controlled =
        Some(crate::game::party::selection::controlled(world.party_state())).filter(|&id| world.get(id).is_some());
    live_pending.or(selected).or(controlled)
}

/// The text `SelectTarget` (0x0070D030) puts after an object's name in the line it sends the console
/// (`std::operator+(name, L" targeted")` at 0x0070D0D6, the string at 0x00B166D4).
pub const TARGETED: &str = " targeted";

/// `GameModeExplore::SelectTarget` (0x0070D030): `g_selectedTarget` (0x00C06794, `selected`) becomes `id`. The same id
/// changes nothing and answers `None` (`CMP ESI, [0x00C06794] / JZ 0x0070D159`). A change is stored whether or not its
/// object is there (0x0070D0BE) and answers `Some`, upon which the host sets the controlled creature's look-at slot 2
/// (`SetLookAtTarget(id, 2)`, 0x0070D147) and the hover object (`SetHoverObject(id)`, 0x0070D154) to the new id, none
/// included. Its line for the console (`PrintToConsoleMessage`, 0x0070D10C) is the object's name (`name`, of its +0xB8)
/// and [`TARGETED`], for an id whose object is there (`GetObjectById`, 0x0070D0B3); none for -1 or a gone object.
///
/// Not kept: the id stored in the mode's +0x6EC while input 0x46 or 0x3D is down (0x0070D05C .. 0x0070D095), which no
/// function of the mode reads; the console message's colour 9 and duration (the float at 0x00AE7308, 0x0070D0DB ..
/// 0x0070D0E5), which shape a console window there is none of here.
pub fn select_target(
    world: &crate::world::World,
    selected: &mut Option<u32>,
    id: Option<u32>,
    name: impl FnOnce(&crate::world::state::object::Object) -> String,
) -> Option<Option<String>> {
    if *selected == id {
        return None;
    }
    *selected = id;
    Some(
        id.and_then(|id| world.get(id))
            .map(|o| format!("{}{TARGETED}", name(o))),
    )
}

/// `GameModeExplore::HandleMessage_ActivateLinearTargetModeMessage` (0x0070D650): the analog handler's selection
/// ([`handle_message_activate_analog_target_mode_message`], the same calls at 0x0070D661 and 0x0070D669); the message is
/// always taken (`MOV AL, 1`, 0x0070D66E). Not kept: its zeroing of the pad stick's +0xB4 and +0xB8 first (0x0070D655),
/// which no analog targeting here reads.
pub fn handle_message_activate_linear_target_mode_message(
    world: &crate::world::World,
    pending: Option<u32>,
    selected: &mut Option<u32>,
    can_glow: impl FnOnce(u32, &crate::world::state::object::Object) -> bool,
    name: impl FnOnce(&crate::world::state::object::Object) -> String,
) -> Option<Option<String>> {
    handle_message_activate_analog_target_mode_message(world, pending, selected, can_glow, name)
}

/// `GameModeExplore::HandleMessage_ActivateAnalogTargetModeMessage` (0x0070D680): [`select_target`] of
/// [`get_targeting_start_object_id`] (0x0070D683, 0x0070D68B), its answer [`select_target`]'s; the message is always taken
/// (`MOV AL, 1`, 0x0070D690).
pub fn handle_message_activate_analog_target_mode_message(
    world: &crate::world::World,
    pending: Option<u32>,
    selected: &mut Option<u32>,
    can_glow: impl FnOnce(u32, &crate::world::state::object::Object) -> bool,
    name: impl FnOnce(&crate::world::state::object::Object) -> String,
) -> Option<Option<String>> {
    let start = get_targeting_start_object_id(world, pending, *selected, can_glow);
    select_target(world, selected, start, name)
}

/// `GameModeExplore::HandleMessage_SelectNextCreatureTargetMessage` (0x0070EE10): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsCreatureTargetCandidate` (0x0070BFA0, [`TargetRule::Creature`])
/// as its rule (0x0070EE45), stepped one on (`StepSortedTarget(1)`, 0x0070EE58: [`step_sorted_target`] over the
/// `candidates` the host collected of the controlled creature's area), and [`select_target`] of the id it gives, -1
/// included (0x0070EE60); its answer [`select_target`]'s. The message is always taken (`MOV AL, 1`, 0x0070EE76).
pub fn handle_message_select_next_creature_target_message(
    world: &crate::world::World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&crate::world::state::object::Object) -> String,
) -> Option<Option<String>> {
    let next = step_sorted_target(candidates, TargetRule::Creature, *selected, 1);
    select_target(world, selected, next, name)
}

/// `GameModeExplore::HandleMessage_SelectPreviousCreatureTargetMessage` (0x0070EE90): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsCreatureTargetCandidate` (0x0070BFA0, [`TargetRule::Creature`])
/// as its rule (0x0070EEC5), stepped one back (`StepSortedTarget(-1)`, 0x0070EED8: [`step_sorted_target`] over the
/// `candidates` the host collected of the controlled creature's area), and [`select_target`] of the id it gives, -1
/// included (0x0070EEE0); its answer [`select_target`]'s. The message is always taken (`MOV AL, 1`, 0x0070EEF6).
pub fn handle_message_select_previous_creature_target_message(
    world: &crate::world::World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&crate::world::state::object::Object) -> String,
) -> Option<Option<String>> {
    let previous = step_sorted_target(candidates, TargetRule::Creature, *selected, -1);
    select_target(world, selected, previous, name)
}

/// `GameModeExplore::HandleMessage_SelectNextHostileTargetMessage` (0x0070F400): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsHostileTargetCandidate` (0x0070EF20, [`TargetRule::Hostile`]: any
/// object with a primary action, whatever its type) as its rule (0x0070F435), stepped one on (`StepSortedTarget(1)`,
/// 0x0070F448: [`step_sorted_target`] over the `candidates` the host collected of the controlled creature's area), and
/// [`select_target`] of the id it gives, -1 included (0x0070F450); its answer [`select_target`]'s. The message is always
/// taken (`MOV AL, 1`, 0x0070F466).
pub fn handle_message_select_next_hostile_target_message(
    world: &crate::world::World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&crate::world::state::object::Object) -> String,
) -> Option<Option<String>> {
    let next = step_sorted_target(candidates, TargetRule::Hostile, *selected, 1);
    select_target(world, selected, next, name)
}

/// `GameModeExplore::HandleMessage_SelectPreviousHostileTargetMessage` (0x0070F480): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsHostileTargetCandidate` (0x0070EF20, [`TargetRule::Hostile`]: any
/// object with a primary action, whatever its type) as its rule (0x0070F4B5), stepped one back (`StepSortedTarget(-1)`,
/// 0x0070F4C8: [`step_sorted_target`] over the `candidates` the host collected of the controlled creature's area), and
/// [`select_target`] of the id it gives, -1 included (0x0070F4D0); its answer [`select_target`]'s. The message is always
/// taken (`MOV AL, 1`, 0x0070F4E6).
pub fn handle_message_select_previous_hostile_target_message(
    world: &crate::world::World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&crate::world::state::object::Object) -> String,
) -> Option<Option<String>> {
    let previous = step_sorted_target(candidates, TargetRule::Hostile, *selected, -1);
    select_target(world, selected, previous, name)
}

/// `GameModeExplore::HandleMessage_SelectNextUsableObjectMessage` (0x0070F500): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsUsableObjectCandidate` (0x0070EFA0, [`TargetRule::Usable`]: an
/// object with a primary action that is not a creature) as its rule (0x0070F535), stepped one on (`StepSortedTarget(1)`,
/// 0x0070F548: [`step_sorted_target`] over the `candidates` the host collected of the controlled creature's area), and
/// [`select_target`] of the id it gives, -1 included (0x0070F550); its answer [`select_target`]'s. The message is always
/// taken (`MOV AL, 1`, 0x0070F566).
pub fn handle_message_select_next_usable_object_message(
    world: &crate::world::World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&crate::world::state::object::Object) -> String,
) -> Option<Option<String>> {
    let next = step_sorted_target(candidates, TargetRule::Usable, *selected, 1);
    select_target(world, selected, next, name)
}

/// `GameModeExplore::HandleMessage_SelectPreviousUsableObjectMessage` (0x0070F580): an `AreaObjectsIterator` from
/// `g_selectedTarget` (0x00C06794, `selected`) with `IsUsableObjectCandidate` (0x0070EFA0, [`TargetRule::Usable`]: an
/// object with a primary action that is not a creature) as its rule (0x0070F5B5), stepped one back
/// (`StepSortedTarget(-1)`, 0x0070F5C8: [`step_sorted_target`] over the `candidates` the host collected of the controlled
/// creature's area), and [`select_target`] of the id it gives, -1 included (0x0070F5D0); its answer [`select_target`]'s.
/// The message is always taken (`MOV AL, 1`, 0x0070F5E6).
pub fn handle_message_select_previous_usable_object_message(
    world: &crate::world::World,
    candidates: &[Candidate],
    selected: &mut Option<u32>,
    name: impl FnOnce(&crate::world::state::object::Object) -> String,
) -> Option<Option<String>> {
    let previous = step_sorted_target(candidates, TargetRule::Usable, *selected, -1);
    select_target(world, selected, previous, name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    /// When the target is stepped, the targeting shall order the candidates by screen x with the game's library sort, so
    /// candidates at one screen x come in the order collected while there are 32 or fewer, and in that sort's own order
    /// when there are more. [`TargetIterator::StepSortedTarget` 0x007C52C0: `std::_Sort` 0x007C51D0 with
    /// `AreaObjectsIterator::LessByScreenX` 0x007C4F50]
    #[test]
    fn candidates_at_one_screen_x_are_ordered_as_the_games_sort_leaves_them() {
        let candidates = |n: u32| -> Vec<Candidate> {
            (0..n)
                .map(|id| Candidate {
                    id,
                    screen_x: (id % 3) as i32,
                    is_creature: true,
                    has_primary_action: true,
                    flag_23c: true,
                    selectable: true,
                    distance_to_camera: 1.0,
                    on_screen: true,
                })
                .collect()
        };
        let walk = |all: &[Candidate]| {
            let mut order = Vec::new();
            let mut at = None;
            while let Some(next) = step_sorted_target(all, TargetRule::Creature, at, 1) {
                if at == Some(next) {
                    break;
                }
                order.push(next);
                at = Some(next);
            }
            order
        };
        // 32: an insertion sort, the ties as collected.
        let few = candidates(32);
        let mut as_collected: Vec<u32> = (0..32).collect();
        as_collected.sort_by_key(|id| id % 3);
        assert_eq!(walk(&few), as_collected);
        // 100: the partitioning sort's order, which is not the collected one.
        let many = candidates(100);
        let mut by_the_game: Vec<&Candidate> = many.iter().collect();
        crate::msvc_sort::sort(&mut by_the_game, |a, b| a.screen_x < b.screen_x);
        let by_the_game: Vec<u32> = by_the_game.iter().map(|c| c.id).collect();
        assert_eq!(walk(&many), by_the_game);
    }

    /// 0x007C5430: only the controlled creature's area's objects are collected; none with nobody controlled or in no area.
    #[test]
    fn only_the_controlled_creatures_area_is_collected() {
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let (a, b) = (
            w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO),
            w.add(ObjectType::Area, "b", "b", 0, Vec3::ZERO),
        );
        let hero = w.hero();
        let here = w.add(ObjectType::Creature, "h", "h", a, Vec3::ZERO);
        let there = w.add(ObjectType::Creature, "t", "t", b, Vec3::ZERO);
        assert!(
            AreaObjectsIterator::new(&w).collect_candidates(&w).is_empty(),
            "the hero is in no area"
        );
        w.put_in_area(hero, a);
        let ids = AreaObjectsIterator::new(&w).collect_candidates(&w);
        assert!(ids.contains(&here) && ids.contains(&hero) && !ids.contains(&there));
    }

    /// When the area's objects are collected for the target cycle, they shall come in the area's own list order, by
    /// ascending world x and not by id, so that two candidates at one screen x are stepped in that order.
    /// [AreaObjectsIterator::CollectCandidates 0x007C5430 walks area +0x690; CCArea::AddToObjectLists 0x00682450]
    #[test]
    fn the_areas_objects_are_collected_in_its_list_order_by_world_x() {
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let a = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, a);
        // Made first, so the lower id, and standing at the greater x; each enters the area's lists.
        let east = w.add(ObjectType::Creature, "e", "e", 0, Vec3::new(9.0, 0.0, 0.0));
        let west = w.add(ObjectType::Creature, "w", "w", 0, Vec3::new(-9.0, 0.0, 0.0));
        w.put_in_area(east, a);
        w.put_in_area(west, a);
        let ids = AreaObjectsIterator::new(&w).collect_candidates(&w);
        let place = |id: u32| ids.iter().position(|&i| i == id).unwrap();
        assert!(east < west, "the ids run the other way");
        assert!(place(west) < place(east));
    }

    /// 0x007C5440: with nobody controlled nothing is collected, even with objects in areas.
    #[test]
    fn nothing_is_collected_with_nobody_controlled() {
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let a = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, a);
        w.add(ObjectType::Creature, "h", "h", a, Vec3::ZERO);
        assert!(!AreaObjectsIterator::new(&w).collect_candidates(&w).is_empty());
        // Nobody controlled, as before anyone is selected.
        w.party_state_mut().selection.put(&[]);
        assert!(AreaObjectsIterator::new(&w).collect_candidates(&w).is_empty());
    }

    /// 0x007C54BD: of the area's objects only those the rule accepts are candidates; a rejected one is never stepped to.
    #[test]
    fn only_the_objects_the_rule_accepts_are_stepped_to() {
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let a = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, a);
        let near = w.add(ObjectType::Creature, "n", "n", a, Vec3::ZERO);
        let ids = AreaObjectsIterator::new(&w).collect_candidates(&w);
        let cs: Vec<Candidate> = ids
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                let mut c = creature(id, i as i32);
                c.on_screen = id != near;
                c
            })
            .collect();
        for step in [1, -1] {
            let mut at = None;
            for _ in 0..cs.len() + 1 {
                at = step_sorted_target(&cs, TargetRule::Creature, at, step);
                assert_ne!(at, Some(near));
            }
        }
    }

    fn creature(id: u32, x: i32) -> Candidate {
        Candidate {
            id,
            screen_x: x,
            is_creature: true,
            has_primary_action: true,
            flag_23c: true,
            selectable: true,
            distance_to_camera: 10.0,
            on_screen: true,
        }
    }

    /// `AreaObjectsIterator::IsCandidate` (0x007C4C90): an object is offered exactly when the iterator's own rule (its
    /// +0x8 slot, called at 0x007C4C98) accepts it, its answer unchanged. A creature without an action, an object with
    /// an action, and a creature with one: each rule offers its own set and no other.
    #[test]
    fn is_candidate_0x007c4c90_offers_exactly_what_the_iterators_rule_accepts() {
        let bare_creature = Candidate {
            has_primary_action: false,
            ..creature(1, 100)
        };
        let usable = Candidate {
            is_creature: false,
            ..creature(2, 200)
        };
        let acting_creature = creature(3, 300);
        let cs = [bare_creature, usable, acting_creature];
        let offered = |rule: TargetRule| {
            let mut seen: Vec<u32> = Vec::new();
            let mut at = None;
            for _ in 0..cs.len() {
                at = step_sorted_target(&cs, rule, at, 1);
                if let Some(id) = at.filter(|id| !seen.contains(id)) {
                    seen.push(id);
                }
            }
            seen
        };
        assert_eq!(offered(TargetRule::Creature), vec![1, 3]);
        assert_eq!(offered(TargetRule::Hostile), vec![2, 3]);
        assert_eq!(offered(TargetRule::Usable), vec![2]);
        for rule in [TargetRule::Creature, TargetRule::Hostile, TargetRule::Usable] {
            for c in &cs {
                assert_eq!(offered(rule).contains(&c.id), c.accepts(rule), "{rule:?} {}", c.id);
            }
        }
    }

    /// The rule's shared tail is part of its answer: an object failing it is not offered by any rule.
    #[test]
    fn is_candidate_0x007c4c90_rejects_what_fails_the_rules_shared_tail() {
        let far = Candidate {
            distance_to_camera: TARGET_RADIUS + 1.0,
            ..creature(1, 100)
        };
        let hidden = Candidate {
            flag_23c: false,
            ..creature(2, 200)
        };
        let inactive = Candidate {
            selectable: false,
            ..creature(3, 300)
        };
        let off_screen = Candidate {
            on_screen: false,
            ..creature(4, 400)
        };
        let edge = Candidate {
            distance_to_camera: TARGET_RADIUS,
            ..creature(5, 500)
        };
        let cs = [far, hidden, inactive, off_screen, edge];
        for rule in [TargetRule::Creature, TargetRule::Hostile] {
            assert_eq!(step_sorted_target(&cs, rule, None, 1), Some(5));
            assert_eq!(step_sorted_target(&cs, rule, Some(5), -1), Some(5));
        }
        assert_eq!(step_sorted_target(&cs, TargetRule::Usable, None, 1), None);
    }

    /// Tab goes left to right across the screen and stops at the ends (0x007C52C0 clamps, it does not wrap).
    #[test]
    fn the_step_walks_screen_order_and_stops_at_the_ends() {
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let r = TargetRule::Creature;
        assert_eq!(step_sorted_target(&cs, r, Some(2), 1), Some(3));
        assert_eq!(step_sorted_target(&cs, r, Some(3), 1), Some(1));
        assert_eq!(step_sorted_target(&cs, r, Some(1), 1), Some(1));
        assert_eq!(step_sorted_target(&cs, r, Some(2), -1), Some(2));
        assert_eq!(step_sorted_target(&cs, r, None, 1), Some(2));
        assert_eq!(step_sorted_target(&[], r, None, 1), None);
    }

    /// A world with the hero controlled and alive, and a living creature `pending` beside it.
    fn targeting_world() -> (crate::world::World, u32, u32) {
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let hero = w.hero();
        w.party_state_mut().selection.put(&[hero]);
        w.set_dead_for_test(hero, false);
        let pending = w.add(ObjectType::Creature, "p", "p", 0, Vec3::ZERO);
        w.set_dead_for_test(pending, false);
        (w, hero, pending)
    }

    /// 0x0070C7DE .. 0x0070C808: a pending target that is there, glows and is alive is the start, ahead of the selected
    /// target and the controlled creature; its slot 0x19C is asked of it with its own id and object.
    #[test]
    fn get_targeting_start_object_id_0x0070c7d0_takes_a_live_glowing_pending_target_first() {
        let (w, _, pending) = targeting_world();
        let mut asked = None;
        let start = get_targeting_start_object_id(&w, Some(pending), Some(77), |id, o| {
            asked = Some((id, o.tag.clone()));
            true
        });
        assert_eq!(start, Some(pending));
        assert_eq!(asked, Some((pending, "p".to_string())));
    }

    /// 0x0070C7FB .. 0x0070C802 (`ForScript_IsDead` 0x00695300: health at or below 0): a dead pending target, glowing or
    /// not, is passed over for the selected target.
    #[test]
    fn get_targeting_start_object_id_0x0070c7d0_passes_over_a_dead_pending_target() {
        let (mut w, _, pending) = targeting_world();
        w.set_dead_for_test(pending, true);
        assert_eq!(
            get_targeting_start_object_id(&w, Some(pending), Some(77), |_, _| true),
            Some(77)
        );
    }

    /// 0x0070C7F3 .. 0x0070C7F7: a living pending target whose slot 0x19C answers false is passed over.
    #[test]
    fn get_targeting_start_object_id_0x0070c7d0_passes_over_a_pending_target_that_cannot_glow() {
        let (w, _, pending) = targeting_world();
        assert_eq!(
            get_targeting_start_object_id(&w, Some(pending), Some(77), |_, _| false),
            Some(77)
        );
    }

    /// 0x0070C7E5 .. 0x0070C7E7: no pending target (-1), or one whose object is gone, is passed over, and slot 0x19C is
    /// not asked of it.
    #[test]
    fn get_targeting_start_object_id_0x0070c7d0_passes_over_a_missing_or_gone_pending_target() {
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        let (w, _, _) = targeting_world();
        let mut asked = false;
        assert_eq!(
            get_targeting_start_object_id(&w, Some(GONE), Some(77), |_, _| {
                asked = true;
                true
            }),
            Some(77)
        );
        assert!(!asked, "a gone object's slot 0x19C is not called");
        assert_eq!(get_targeting_start_object_id(&w, None, Some(77), |_, _| true), Some(77));
    }

    /// 0x0070C80D .. 0x0070C815: the selected target is the start whenever it is not -1, its object there or not, alive
    /// or dead, and ahead of the controlled creature.
    #[test]
    fn get_targeting_start_object_id_0x0070c7d0_returns_the_selected_target_unchecked() {
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        let (mut w, hero, pending) = targeting_world();
        assert_eq!(
            get_targeting_start_object_id(&w, None, Some(GONE), |_, _| true),
            Some(GONE)
        );
        w.set_dead_for_test(pending, true);
        assert_eq!(
            get_targeting_start_object_id(&w, None, Some(pending), |_, _| false),
            Some(pending)
        );
        assert_ne!(
            get_targeting_start_object_id(&w, None, Some(pending), |_, _| true),
            Some(hero)
        );
    }

    /// 0x0070C817 .. 0x0070C829: with no pending or selected target, the controlled creature is the start, dead or alive
    /// and whatever its glow.
    #[test]
    fn get_targeting_start_object_id_0x0070c7d0_falls_back_to_the_controlled_creature() {
        let (mut w, hero, _) = targeting_world();
        assert_eq!(get_targeting_start_object_id(&w, None, None, |_, _| false), Some(hero));
        w.set_dead_for_test(hero, true);
        assert_eq!(get_targeting_start_object_id(&w, None, None, |_, _| false), Some(hero));
    }

    /// 0x0070C81E .. 0x0070C82E: with nobody controlled (or the controlled creature's object gone) and nothing pending or
    /// selected, the start is none (-1).
    #[test]
    fn get_targeting_start_object_id_0x0070c7d0_is_none_with_nobody_controlled() {
        let (mut w, _, pending) = targeting_world();
        w.party_state_mut().selection.put(&[]);
        assert_eq!(get_targeting_start_object_id(&w, None, None, |_, _| true), None);
        w.set_dead_for_test(pending, true);
        assert_eq!(
            get_targeting_start_object_id(&w, Some(pending), None, |_, _| true),
            None
        );
    }

    /// The function only reads: the world's selection and the controlled creature are as they were.
    #[test]
    fn get_targeting_start_object_id_0x0070c7d0_changes_nothing() {
        let (w, hero, pending) = targeting_world();
        let before = w.party_state().selection.ids().to_vec();
        get_targeting_start_object_id(&w, Some(pending), Some(77), |_, _| true);
        assert_eq!(w.party_state().selection.ids(), before);
        assert_eq!(crate::game::party::selection::controlled(w.party_state()), hero);
    }

    /// 0x0070D09B (`CMP ESI, [0x00C06794] / JZ 0x0070D159`): the id already selected changes nothing and calls nothing,
    /// for an object and for none (-1) alike.
    #[test]
    fn select_target_0x0070d030_of_the_same_id_does_nothing() {
        let (w, _, pending) = targeting_world();
        let mut selected = Some(pending);
        let mut named = false;
        let answer = select_target(&w, &mut selected, Some(pending), |_| {
            named = true;
            String::new()
        });
        assert_eq!(answer, None);
        assert!(!named, "no console line is made");
        assert_eq!(selected, Some(pending));
        let mut none = None;
        assert_eq!(select_target(&w, &mut none, None, |_| String::new()), None);
    }

    /// 0x0070D0BE: a new id is stored before its object is looked for, so an id whose object is gone is selected too.
    #[test]
    fn select_target_0x0070d030_stores_a_new_id_whether_or_not_its_object_is_there() {
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        let (w, _, pending) = targeting_world();
        let mut selected = Some(pending);
        assert!(select_target(&w, &mut selected, Some(GONE), |o| o.tag.clone()).is_some());
        assert_eq!(selected, Some(GONE));
    }

    /// 0x0070D0C6 .. 0x0070D10C: a new object that is there has the console sent its name (of the object itself) and
    /// [`TARGETED`].
    #[test]
    fn select_target_0x0070d030_sends_the_console_the_name_and_targeted() {
        let (w, _, pending) = targeting_world();
        let mut selected = None;
        let line = select_target(&w, &mut selected, Some(pending), |o| format!("<{}>", o.tag));
        assert_eq!(line, Some(Some(format!("<p>{TARGETED}"))));
        assert_eq!(TARGETED, " targeted");
        assert_eq!(selected, Some(pending));
    }

    /// 0x0070D0A7 .. 0x0070D0C4: a new selection of none (-1), or of an id whose object is gone, sends no console line, but
    /// is still a change (the look-at and the hover after it are written).
    #[test]
    fn select_target_0x0070d030_of_none_or_a_gone_object_sends_no_line() {
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        let (w, _, pending) = targeting_world();
        let mut selected = Some(pending);
        assert_eq!(select_target(&w, &mut selected, None, |o| o.tag.clone()), Some(None));
        assert_eq!(selected, None);
        assert_eq!(
            select_target(&w, &mut selected, Some(GONE), |o| o.tag.clone()),
            Some(None)
        );
        assert_eq!(selected, Some(GONE));
    }

    /// 0x0070D133 .. 0x0070D147: after any change the controlled creature's look-at slot 2 is given the new target, none
    /// included: the answer is `Some` for each change, so the host writes it, and `None` only where nothing changed.
    #[test]
    fn select_target_0x0070d030_each_change_is_answered_for_the_look_at() {
        let (w, hero, pending) = targeting_world();
        let mut selected = None;
        let mut changes = 0;
        for id in [Some(pending), Some(pending), Some(hero), None, None] {
            if select_target(&w, &mut selected, id, |o| o.tag.clone()).is_some() {
                changes += 1;
            }
        }
        assert_eq!(changes, 3, "pending, hero, none: the repeats are not calls");
    }

    /// 0x0070D14C .. 0x0070D154: after a change the hover object is the new g_selectedTarget, read back from the global
    /// (`MOV EAX, [0x00C06794]`): the value `selected` holds when the answer is given is the id asked for.
    #[test]
    fn select_target_0x0070d030_leaves_the_new_id_for_the_hover() {
        let (w, hero, _) = targeting_world();
        let mut selected = Some(hero);
        assert!(select_target(&w, &mut selected, None, |o| o.tag.clone()).is_some());
        assert_eq!(selected, None, "the hover is set to none");
        assert!(select_target(&w, &mut selected, Some(hero), |o| o.tag.clone()).is_some());
        assert_eq!(selected, Some(hero));
    }

    /// 0x0070D661 .. 0x0070D669: the message selects the targeting start: the live glowing pending target over the selected
    /// one; else the selected kept; else the controlled creature; else none.
    #[test]
    fn handle_message_activate_linear_target_mode_message_0x0070d650_selects_the_targeting_start() {
        let (mut w, hero, pending) = targeting_world();
        let other = w.add(
            crate::world::state::object::ObjectType::Creature,
            "o",
            "o",
            0,
            Vec3::ZERO,
        );
        let tag = |o: &crate::world::state::object::Object| o.tag.clone();
        let mut selected = Some(other);
        handle_message_activate_linear_target_mode_message(&w, Some(pending), &mut selected, |_, _| true, tag);
        assert_eq!(selected, Some(pending), "the pending target");
        let mut selected = Some(other);
        handle_message_activate_linear_target_mode_message(&w, Some(pending), &mut selected, |_, _| false, tag);
        assert_eq!(
            selected,
            Some(other),
            "the selected target, the pending one not glowing"
        );
        let mut selected = None;
        handle_message_activate_linear_target_mode_message(&w, None, &mut selected, |_, _| true, tag);
        assert_eq!(selected, Some(hero), "the controlled creature");
        w.party_state_mut().selection.put(&[]);
        let mut selected = None;
        handle_message_activate_linear_target_mode_message(&w, None, &mut selected, |_, _| true, tag);
        assert_eq!(selected, None, "none");
    }

    /// 0x0070D669 into 0x0070D09B: a start that is the selected target already changes nothing: no console line, no
    /// look-at or hover write.
    #[test]
    fn handle_message_activate_linear_target_mode_message_0x0070d650_of_the_selected_start_changes_nothing() {
        let (w, _, pending) = targeting_world();
        let mut selected = Some(pending);
        let answer =
            handle_message_activate_linear_target_mode_message(&w, None, &mut selected, |_, _| true, |o| o.tag.clone());
        assert_eq!(answer, None);
        assert_eq!(selected, Some(pending));
    }

    /// A start other than the selected target (a live glowing pending target) becomes `g_selectedTarget` and has the
    /// console sent its name and [`TARGETED`].
    #[test]
    fn handle_message_activate_linear_target_mode_message_0x0070d650_selects_a_new_start_with_its_line() {
        let (w, hero, pending) = targeting_world();
        let mut selected = Some(hero);
        let answer = handle_message_activate_linear_target_mode_message(
            &w,
            Some(pending),
            &mut selected,
            |_, _| true,
            |o| o.tag.clone(),
        );
        assert_eq!(answer, Some(Some(format!("p{TARGETED}"))));
        assert_eq!(selected, Some(pending));
    }

    /// 0x0070D66E (`MOV AL, 1`): the message is always taken: whatever the state, the start is selected, the selected
    /// target afterwards being the start the state gives.
    #[test]
    fn handle_message_activate_linear_target_mode_message_0x0070d650_always_takes_the_message() {
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        let (w, hero, pending) = targeting_world();
        for (pending_id, before) in [
            (None, None),
            (Some(GONE), Some(GONE)),
            (Some(pending), None),
            (None, Some(hero)),
        ] {
            let mut selected = before;
            let start = get_targeting_start_object_id(&w, pending_id, before, |_, _| true);
            handle_message_activate_linear_target_mode_message(
                &w,
                pending_id,
                &mut selected,
                |_, _| true,
                |o| o.tag.clone(),
            );
            assert_eq!(selected, start);
        }
    }

    /// 0x0070D683 .. 0x0070D68B: the analog message selects the targeting start: the live glowing pending target, else the
    /// selected one kept, else the controlled creature, else none.
    #[test]
    fn handle_message_activate_analog_target_mode_message_0x0070d680_selects_the_targeting_start() {
        let (mut w, hero, pending) = targeting_world();
        let other = w.add(
            crate::world::state::object::ObjectType::Creature,
            "o",
            "o",
            0,
            Vec3::ZERO,
        );
        let tag = |o: &crate::world::state::object::Object| o.tag.clone();
        let mut selected = Some(other);
        handle_message_activate_analog_target_mode_message(&w, Some(pending), &mut selected, |_, _| true, tag);
        assert_eq!(selected, Some(pending), "the pending target");
        let mut selected = Some(other);
        w.set_dead_for_test(pending, true);
        handle_message_activate_analog_target_mode_message(&w, Some(pending), &mut selected, |_, _| true, tag);
        assert_eq!(selected, Some(other), "the selected target, the pending one dead");
        let mut selected = None;
        handle_message_activate_analog_target_mode_message(&w, None, &mut selected, |_, _| true, tag);
        assert_eq!(selected, Some(hero), "the controlled creature");
        w.party_state_mut().selection.put(&[]);
        let mut selected = None;
        handle_message_activate_analog_target_mode_message(&w, None, &mut selected, |_, _| true, tag);
        assert_eq!(selected, None, "none");
    }

    /// 0x0070D68B into 0x0070D09B: a start that is the selected target already changes nothing.
    #[test]
    fn handle_message_activate_analog_target_mode_message_0x0070d680_of_the_selected_start_changes_nothing() {
        let (w, _, pending) = targeting_world();
        let mut selected = Some(pending);
        let answer =
            handle_message_activate_analog_target_mode_message(&w, None, &mut selected, |_, _| true, |o| o.tag.clone());
        assert_eq!(answer, None);
        assert_eq!(selected, Some(pending));
    }

    /// A new start becomes `g_selectedTarget` and has the console sent its name and [`TARGETED`].
    #[test]
    fn handle_message_activate_analog_target_mode_message_0x0070d680_selects_a_new_start_with_its_line() {
        let (w, hero, pending) = targeting_world();
        let mut selected = Some(hero);
        let answer = handle_message_activate_analog_target_mode_message(
            &w,
            Some(pending),
            &mut selected,
            |_, _| true,
            |o| o.tag.clone(),
        );
        assert_eq!(answer, Some(Some(format!("p{TARGETED}"))));
        assert_eq!(selected, Some(pending));
    }

    /// 0x0070D680 .. 0x0070D693 against 0x0070D650 .. 0x0070D671: the two handlers differ only in the linear one's
    /// zeroing of the stick's +0xB4/+0xB8, so from one state they select the same and answer the same.
    #[test]
    fn handle_message_activate_analog_target_mode_message_0x0070d680_selects_as_the_linear_handler_does() {
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        let (w, hero, pending) = targeting_world();
        for (pending_id, before, glows) in [
            (Some(pending), Some(hero), true),
            (Some(pending), Some(hero), false),
            (None, Some(GONE), true),
            (None, None, true),
        ] {
            let (mut analog, mut linear) = (before, before);
            let a = handle_message_activate_analog_target_mode_message(
                &w,
                pending_id,
                &mut analog,
                |_, _| glows,
                |o| o.tag.clone(),
            );
            let l = handle_message_activate_linear_target_mode_message(
                &w,
                pending_id,
                &mut linear,
                |_, _| glows,
                |o| o.tag.clone(),
            );
            assert_eq!((a, analog), (l, linear));
        }
    }

    /// 0x0070D690 (`MOV AL, 1`): the message is always taken: whatever the state, the start is selected.
    #[test]
    fn handle_message_activate_analog_target_mode_message_0x0070d680_always_takes_the_message() {
        /// Fixture: an id no object has.
        const GONE: u32 = 0x7FFF_0000;
        let (w, hero, pending) = targeting_world();
        for (pending_id, before) in [
            (None, None),
            (Some(GONE), Some(GONE)),
            (Some(pending), None),
            (None, Some(hero)),
        ] {
            let mut selected = before;
            let start = get_targeting_start_object_id(&w, pending_id, before, |_, _| true);
            handle_message_activate_analog_target_mode_message(
                &w,
                pending_id,
                &mut selected,
                |_, _| true,
                |o| o.tag.clone(),
            );
            assert_eq!(selected, start);
        }
    }

    /// 0x0070EE58 .. 0x0070EE60: from the selected creature, the next one to its right on screen is selected.
    #[test]
    fn handle_message_select_next_creature_target_message_0x0070ee10_selects_the_next_to_the_right() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = Some(2);
        let answer = handle_message_select_next_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3));
        assert!(answer.is_some(), "a change");
        handle_message_select_next_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(1));
    }

    /// 0x007C5392 .. 0x007C53A6 into 0x0070D09B: at the rightmost the step is clamped, not wrapped: the same id is selected,
    /// which changes nothing and sends no line.
    #[test]
    fn handle_message_select_next_creature_target_message_0x0070ee10_stops_at_the_right_end() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = Some(1);
        let mut named = false;
        let answer = handle_message_select_next_creature_target_message(&w, &cs, &mut selected, |_| {
            named = true;
            String::new()
        });
        assert_eq!(answer, None);
        assert!(!named);
        assert_eq!(selected, Some(1));
    }

    /// 0x007C535B .. 0x007C5383: no selected target (-1), or one not among the candidates, is index -1, so the leftmost is
    /// selected.
    #[test]
    fn handle_message_select_next_creature_target_message_0x0070ee10_starts_at_the_leftmost() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = None;
        handle_message_select_next_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
        let mut selected = Some(99);
        handle_message_select_next_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
    }

    /// 0x0070EE3B (`IsCreatureTargetCandidate` 0x0070BFA0): a non-creature, a hidden (+0x23C), unselectable, far or
    /// off-screen object between the current target and the next is passed over.
    #[test]
    fn handle_message_select_next_creature_target_message_0x0070ee10_offers_only_creature_candidates() {
        let (w, _, _) = targeting_world();
        let mut placeable = creature(10, 110);
        placeable.is_creature = false;
        let mut hidden = creature(11, 120);
        hidden.flag_23c = false;
        let mut unselectable = creature(12, 130);
        unselectable.selectable = false;
        let mut far = creature(13, 140);
        far.distance_to_camera = TARGET_RADIUS + 1.0;
        let mut off = creature(14, 150);
        off.on_screen = false;
        let mut edge = creature(15, 400);
        edge.distance_to_camera = TARGET_RADIUS;
        let cs = [
            creature(2, 100),
            placeable,
            hidden,
            unselectable,
            far,
            off,
            creature(3, 200),
            edge,
        ];
        let mut selected = Some(2);
        handle_message_select_next_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3));
        handle_message_select_next_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(15), "at the radius is within it");
    }

    /// 0x007C5352 .. 0x007C5402 into 0x0070EE60: with no candidates the selection becomes none (-1), a change with no line.
    #[test]
    fn handle_message_select_next_creature_target_message_0x0070ee10_with_no_candidates_selects_none() {
        let (w, _, pending) = targeting_world();
        let mut far = creature(pending, 100);
        far.distance_to_camera = TARGET_RADIUS + 1.0;
        let mut selected = Some(pending);
        let answer = handle_message_select_next_creature_target_message(&w, &[far], &mut selected, |o| o.tag.clone());
        assert_eq!(answer, Some(None));
        assert_eq!(selected, None);
        let answer = handle_message_select_next_creature_target_message(&w, &[], &mut selected, |o| o.tag.clone());
        assert_eq!(answer, None, "none to none changes nothing");
    }

    /// 0x0070D0D6 .. 0x0070D10C: a new target that is there sends the console its name and [`TARGETED`].
    #[test]
    fn handle_message_select_next_creature_target_message_0x0070ee10_sends_the_new_targets_line() {
        let (w, hero, pending) = targeting_world();
        let cs = [creature(hero, 100), creature(pending, 200)];
        let mut selected = Some(hero);
        let answer = handle_message_select_next_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(answer, Some(Some(format!("p{TARGETED}"))));
        assert_eq!(selected, Some(pending));
    }

    /// 0x0070EECA .. 0x0070EEE0: from the selected creature, the previous one, to its left on screen, is selected.
    #[test]
    fn handle_message_select_previous_creature_target_message_0x0070ee90_selects_the_previous_to_the_left() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = Some(1);
        let answer = handle_message_select_previous_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3));
        assert!(answer.is_some(), "a change");
        handle_message_select_previous_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
    }

    /// `StepSortedTarget(-1)` clamps at index 0: at the leftmost the same id is selected, not the rightmost; that changes
    /// nothing and sends no line (0x0070D09B).
    #[test]
    fn handle_message_select_previous_creature_target_message_0x0070ee90_stops_at_the_left_end() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = Some(2);
        let mut named = false;
        let answer = handle_message_select_previous_creature_target_message(&w, &cs, &mut selected, |_| {
            named = true;
            String::new()
        });
        assert_eq!(answer, None);
        assert!(!named);
        assert_eq!(selected, Some(2));
    }

    /// No selected target (-1), or one not among the candidates, is index -1; -1 - 1 clamps to 0, the leftmost.
    #[test]
    fn handle_message_select_previous_creature_target_message_0x0070ee90_starts_at_the_leftmost() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = None;
        handle_message_select_previous_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
        let mut selected = Some(99);
        handle_message_select_previous_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
    }

    /// 0x0070EEBB (`IsCreatureTargetCandidate` 0x0070BFA0): a non-creature, hidden (+0x23C), unselectable, far or
    /// off-screen object between the current target and the previous one is passed over; at the radius is within it.
    #[test]
    fn handle_message_select_previous_creature_target_message_0x0070ee90_offers_only_creature_candidates() {
        let (w, _, _) = targeting_world();
        let mut placeable = creature(10, 290);
        placeable.is_creature = false;
        let mut hidden = creature(11, 280);
        hidden.flag_23c = false;
        let mut unselectable = creature(12, 270);
        unselectable.selectable = false;
        let mut far = creature(13, 260);
        far.distance_to_camera = TARGET_RADIUS + 1.0;
        let mut off = creature(14, 250);
        off.on_screen = false;
        let mut edge = creature(15, 50);
        edge.distance_to_camera = TARGET_RADIUS;
        let cs = [
            creature(2, 300),
            placeable,
            hidden,
            unselectable,
            far,
            off,
            creature(3, 200),
            edge,
        ];
        let mut selected = Some(2);
        handle_message_select_previous_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3));
        handle_message_select_previous_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(15), "at the radius is within it");
    }

    /// 0x0070EEDD .. 0x0070EEE0: with no candidates `StepSortedTarget` gives -1 and `SelectTarget(-1)` clears the
    /// selection, a change with no line; none to none changes nothing.
    #[test]
    fn handle_message_select_previous_creature_target_message_0x0070ee90_with_no_candidates_selects_none() {
        let (w, _, pending) = targeting_world();
        let mut off = creature(pending, 100);
        off.on_screen = false;
        let mut selected = Some(pending);
        let answer =
            handle_message_select_previous_creature_target_message(&w, &[off], &mut selected, |o| o.tag.clone());
        assert_eq!(answer, Some(None));
        assert_eq!(selected, None);
        let answer = handle_message_select_previous_creature_target_message(&w, &[], &mut selected, |o| o.tag.clone());
        assert_eq!(answer, None, "none to none changes nothing");
    }

    /// 0x0070EEE0 into `SelectTarget` (0x0070D0D6 .. 0x0070D10C): a new target that is there sends the console its name
    /// and [`TARGETED`].
    #[test]
    fn handle_message_select_previous_creature_target_message_0x0070ee90_sends_the_new_targets_line() {
        let (w, hero, pending) = targeting_world();
        let cs = [creature(hero, 200), creature(pending, 100)];
        let mut selected = Some(hero);
        let answer = handle_message_select_previous_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(answer, Some(Some(format!("p{TARGETED}"))));
        assert_eq!(selected, Some(pending));
    }

    /// 0x0070EEF6 (`MOV AL, 1`): the message is always taken. Whatever the selection, the handler steps and selects:
    /// it ends on `StepSortedTarget(-1)`'s answer every time (the candidates in screen order are 2, 3, 1).
    #[test]
    fn handle_message_select_previous_creature_target_message_0x0070ee90_always_takes_the_message() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        for (before, after) in [(None, 2), (Some(1), 3), (Some(2), 2), (Some(3), 2), (Some(99), 2)] {
            let mut selected = before;
            handle_message_select_previous_creature_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
            assert_eq!(selected, Some(after), "from {before:?}");
        }
    }

    /// 0x0070F42B (`IsHostileTargetCandidate` 0x0070EF20): any object with a primary action is a candidate whatever its
    /// type; one with no primary action, hidden (+0x23C), inactive, far or off screen is passed over; at the radius is
    /// within it.
    #[test]
    fn handle_message_select_next_hostile_target_message_0x0070f400_offers_only_hostile_candidates() {
        let (w, _, _) = targeting_world();
        let mut idle = creature(10, 110);
        idle.has_primary_action = false;
        let mut hidden = creature(11, 120);
        hidden.flag_23c = false;
        let mut inactive = creature(12, 130);
        inactive.selectable = false;
        let mut far = creature(13, 140);
        far.distance_to_camera = TARGET_RADIUS + 1.0;
        let mut off = creature(14, 150);
        off.on_screen = false;
        let mut door = creature(3, 200);
        door.is_creature = false;
        let mut edge = creature(15, 400);
        edge.distance_to_camera = TARGET_RADIUS;
        let cs = [creature(2, 100), idle, hidden, inactive, far, off, door, edge];
        let mut selected = Some(2);
        handle_message_select_next_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3), "a non-creature with an action is offered");
        handle_message_select_next_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(15), "at the radius is within it");
    }

    /// 0x0070F43A .. 0x0070F450: from the selected target, the next one to its right on screen is selected.
    #[test]
    fn handle_message_select_next_hostile_target_message_0x0070f400_selects_the_next_to_the_right() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = Some(2);
        let answer = handle_message_select_next_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3));
        assert!(answer.is_some(), "a change");
        handle_message_select_next_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(1));
    }

    /// `StepSortedTarget(1)` clamps at the last index: at the rightmost the same id is selected, not the leftmost; that
    /// changes nothing and sends no line (0x0070D09B).
    #[test]
    fn handle_message_select_next_hostile_target_message_0x0070f400_stops_at_the_right_end() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = Some(1);
        let mut named = false;
        let answer = handle_message_select_next_hostile_target_message(&w, &cs, &mut selected, |_| {
            named = true;
            String::new()
        });
        assert_eq!(answer, None);
        assert!(!named);
        assert_eq!(selected, Some(1));
    }

    /// No selected target (-1), or one not among the candidates, is index -1; -1 + 1 is 0, the leftmost.
    #[test]
    fn handle_message_select_next_hostile_target_message_0x0070f400_starts_at_the_leftmost() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = None;
        handle_message_select_next_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
        let mut selected = Some(99);
        handle_message_select_next_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
    }

    /// 0x0070F44D .. 0x0070F450: with no candidates `StepSortedTarget` gives -1 and `SelectTarget(-1)` clears the
    /// selection, a change with no line; none to none changes nothing.
    #[test]
    fn handle_message_select_next_hostile_target_message_0x0070f400_with_no_candidates_selects_none() {
        let (w, _, pending) = targeting_world();
        let mut idle = creature(pending, 100);
        idle.has_primary_action = false;
        let mut selected = Some(pending);
        let answer = handle_message_select_next_hostile_target_message(&w, &[idle], &mut selected, |o| o.tag.clone());
        assert_eq!(answer, Some(None));
        assert_eq!(selected, None);
        let answer = handle_message_select_next_hostile_target_message(&w, &[], &mut selected, |o| o.tag.clone());
        assert_eq!(answer, None, "none to none changes nothing");
    }

    /// 0x0070F450 into `SelectTarget` (0x0070D0D6 .. 0x0070D10C): a new target that is there sends the console its name
    /// and [`TARGETED`].
    #[test]
    fn handle_message_select_next_hostile_target_message_0x0070f400_sends_the_new_targets_line() {
        let (w, hero, pending) = targeting_world();
        let cs = [creature(hero, 100), creature(pending, 200)];
        let mut selected = Some(hero);
        let answer = handle_message_select_next_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(answer, Some(Some(format!("p{TARGETED}"))));
        assert_eq!(selected, Some(pending));
    }

    /// 0x0070F466 (`MOV AL, 1`): the message is always taken. Whatever the selection, the handler steps and selects:
    /// it ends on `step_sorted_target(Hostile, .., 1)`'s answer every time.
    #[test]
    fn handle_message_select_next_hostile_target_message_0x0070f400_always_takes_the_message() {
        let (w, _, _) = targeting_world();
        let mut door = creature(4, 250);
        door.is_creature = false;
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200), door];
        for before in [None, Some(1), Some(2), Some(3), Some(4), Some(99)] {
            let mut selected = before;
            let expected = step_sorted_target(&cs, TargetRule::Hostile, before, 1);
            handle_message_select_next_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
            assert_eq!(selected, expected);
        }
    }

    /// 0x0070F4AB (`IsHostileTargetCandidate` 0x0070EF20): any object with a primary action is a candidate whatever its
    /// type; one with no primary action, hidden (+0x23C), inactive, far or off screen is passed over; at the radius is
    /// within it.
    #[test]
    fn handle_message_select_previous_hostile_target_message_0x0070f480_offers_only_hostile_candidates() {
        let (w, _, _) = targeting_world();
        let mut idle = creature(10, 290);
        idle.has_primary_action = false;
        let mut hidden = creature(11, 280);
        hidden.flag_23c = false;
        let mut inactive = creature(12, 270);
        inactive.selectable = false;
        let mut far = creature(13, 260);
        far.distance_to_camera = TARGET_RADIUS + 1.0;
        let mut off = creature(14, 250);
        off.on_screen = false;
        let mut door = creature(3, 200);
        door.is_creature = false;
        let mut edge = creature(15, 50);
        edge.distance_to_camera = TARGET_RADIUS;
        let cs = [creature(2, 300), idle, hidden, inactive, far, off, door, edge];
        let mut selected = Some(2);
        handle_message_select_previous_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3), "a non-creature with an action is offered");
        handle_message_select_previous_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(15), "at the radius is within it");
    }

    /// 0x0070F4BA .. 0x0070F4D0: from the selected target, the previous one, to its left on screen, is selected.
    #[test]
    fn handle_message_select_previous_hostile_target_message_0x0070f480_selects_the_previous_to_the_left() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = Some(1);
        let answer = handle_message_select_previous_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3));
        assert!(answer.is_some(), "a change");
        handle_message_select_previous_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
    }

    /// `StepSortedTarget(-1)` clamps at index 0: at the leftmost the same id is selected, not the rightmost; that changes
    /// nothing and sends no line (0x0070D09B).
    #[test]
    fn handle_message_select_previous_hostile_target_message_0x0070f480_stops_at_the_left_end() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = Some(2);
        let mut named = false;
        let answer = handle_message_select_previous_hostile_target_message(&w, &cs, &mut selected, |_| {
            named = true;
            String::new()
        });
        assert_eq!(answer, None);
        assert!(!named);
        assert_eq!(selected, Some(2));
    }

    /// No selected target (-1), or one not among the candidates, is index -1; -1 - 1 clamps to 0, the leftmost.
    #[test]
    fn handle_message_select_previous_hostile_target_message_0x0070f480_starts_at_the_leftmost() {
        let (w, _, _) = targeting_world();
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200)];
        let mut selected = None;
        handle_message_select_previous_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
        let mut selected = Some(99);
        handle_message_select_previous_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
    }

    /// 0x0070F4CD .. 0x0070F4D0: with no candidates `StepSortedTarget` gives -1 and `SelectTarget(-1)` clears the
    /// selection, a change with no line; none to none changes nothing.
    #[test]
    fn handle_message_select_previous_hostile_target_message_0x0070f480_with_no_candidates_selects_none() {
        let (w, _, pending) = targeting_world();
        let mut idle = creature(pending, 100);
        idle.has_primary_action = false;
        let mut selected = Some(pending);
        let answer =
            handle_message_select_previous_hostile_target_message(&w, &[idle], &mut selected, |o| o.tag.clone());
        assert_eq!(answer, Some(None));
        assert_eq!(selected, None);
        let answer = handle_message_select_previous_hostile_target_message(&w, &[], &mut selected, |o| o.tag.clone());
        assert_eq!(answer, None, "none to none changes nothing");
    }

    /// 0x0070F4D0 into `SelectTarget` (0x0070D0D6 .. 0x0070D10C): a new target that is there sends the console its name
    /// and [`TARGETED`].
    #[test]
    fn handle_message_select_previous_hostile_target_message_0x0070f480_sends_the_new_targets_line() {
        let (w, hero, pending) = targeting_world();
        let cs = [creature(hero, 200), creature(pending, 100)];
        let mut selected = Some(hero);
        let answer = handle_message_select_previous_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(answer, Some(Some(format!("p{TARGETED}"))));
        assert_eq!(selected, Some(pending));
    }

    /// 0x0070F4E6 (`MOV AL, 1`): the message is always taken. Whatever the selection, the handler steps and selects:
    /// it ends on `step_sorted_target(Hostile, .., -1)`'s answer every time.
    #[test]
    fn handle_message_select_previous_hostile_target_message_0x0070f480_always_takes_the_message() {
        let (w, _, _) = targeting_world();
        let mut door = creature(4, 250);
        door.is_creature = false;
        let cs = [creature(1, 300), creature(2, 100), creature(3, 200), door];
        for before in [None, Some(1), Some(2), Some(3), Some(4), Some(99)] {
            let mut selected = before;
            let expected = step_sorted_target(&cs, TargetRule::Hostile, before, -1);
            handle_message_select_previous_hostile_target_message(&w, &cs, &mut selected, |o| o.tag.clone());
            assert_eq!(selected, expected);
        }
    }

    /// A usable candidate (not a creature, with a primary action) at screen x `x`.
    fn usable_at(id: u32, x: i32) -> Candidate {
        Candidate {
            is_creature: false,
            ..creature(id, x)
        }
    }

    /// 0x0070F52B (`IsUsableObjectCandidate` 0x0070EFA0): a non-creature with a primary action is a candidate; a
    /// creature with an action (0x0070EFC2), one with no action, hidden (+0x23C), inactive, far or off screen is passed
    /// over; at the radius is within it.
    #[test]
    fn handle_message_select_next_usable_object_message_0x0070f500_offers_only_usable_candidates() {
        let (w, _, _) = targeting_world();
        let person = creature(9, 105);
        let mut idle = usable_at(10, 110);
        idle.has_primary_action = false;
        let mut hidden = usable_at(11, 120);
        hidden.flag_23c = false;
        let mut inactive = usable_at(12, 130);
        inactive.selectable = false;
        let mut far = usable_at(13, 140);
        far.distance_to_camera = TARGET_RADIUS + 1.0;
        let mut off = usable_at(14, 150);
        off.on_screen = false;
        let mut edge = usable_at(15, 400);
        edge.distance_to_camera = TARGET_RADIUS;
        let cs = [
            usable_at(2, 100),
            person,
            idle,
            hidden,
            inactive,
            far,
            off,
            usable_at(3, 200),
            edge,
        ];
        let mut selected = Some(2);
        handle_message_select_next_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3), "a creature with an action is not offered");
        handle_message_select_next_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(15), "at the radius is within it");
    }

    /// 0x0070F53A .. 0x0070F550: from the selected object, the next one to its right on screen is selected.
    #[test]
    fn handle_message_select_next_usable_object_message_0x0070f500_selects_the_next_to_the_right() {
        let (w, _, _) = targeting_world();
        let cs = [usable_at(1, 300), usable_at(2, 100), usable_at(3, 200)];
        let mut selected = Some(2);
        let answer = handle_message_select_next_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3));
        assert!(answer.is_some(), "a change");
        handle_message_select_next_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(1));
    }

    /// `StepSortedTarget(1)` clamps at the last index: at the rightmost the same id is selected, not the leftmost; that
    /// changes nothing and sends no line (0x0070D09B).
    #[test]
    fn handle_message_select_next_usable_object_message_0x0070f500_stops_at_the_right_end() {
        let (w, _, _) = targeting_world();
        let cs = [usable_at(1, 300), usable_at(2, 100), usable_at(3, 200)];
        let mut selected = Some(1);
        let mut named = false;
        let answer = handle_message_select_next_usable_object_message(&w, &cs, &mut selected, |_| {
            named = true;
            String::new()
        });
        assert_eq!(answer, None);
        assert!(!named);
        assert_eq!(selected, Some(1));
    }

    /// No selected target (-1), or one not among the candidates (a creature, say), is index -1; -1 + 1 is 0, the
    /// leftmost.
    #[test]
    fn handle_message_select_next_usable_object_message_0x0070f500_starts_at_the_leftmost() {
        let (w, _, _) = targeting_world();
        let cs = [
            usable_at(1, 300),
            usable_at(2, 100),
            usable_at(3, 200),
            creature(4, 250),
        ];
        let mut selected = None;
        handle_message_select_next_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
        let mut selected = Some(4);
        handle_message_select_next_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
    }

    /// 0x0070F54D .. 0x0070F550: with no candidates `StepSortedTarget` gives -1 and `SelectTarget(-1)` clears the
    /// selection, a change with no line; none to none changes nothing.
    #[test]
    fn handle_message_select_next_usable_object_message_0x0070f500_with_no_candidates_selects_none() {
        let (w, _, pending) = targeting_world();
        let mut selected = Some(pending);
        let answer =
            handle_message_select_next_usable_object_message(&w, &[creature(pending, 100)], &mut selected, |o| {
                o.tag.clone()
            });
        assert_eq!(answer, Some(None));
        assert_eq!(selected, None);
        let answer = handle_message_select_next_usable_object_message(&w, &[], &mut selected, |o| o.tag.clone());
        assert_eq!(answer, None, "none to none changes nothing");
    }

    /// 0x0070F550 into `SelectTarget` (0x0070D0D6 .. 0x0070D10C): a new target that is there sends the console its name
    /// and [`TARGETED`].
    #[test]
    fn handle_message_select_next_usable_object_message_0x0070f500_sends_the_new_targets_line() {
        let (w, hero, pending) = targeting_world();
        let cs = [usable_at(hero, 100), usable_at(pending, 200)];
        let mut selected = Some(hero);
        let answer = handle_message_select_next_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(answer, Some(Some(format!("p{TARGETED}"))));
        assert_eq!(selected, Some(pending));
    }

    /// 0x0070F566 (`MOV AL, 1`): the message is always taken. Whatever the selection, the handler steps and selects:
    /// it ends on the usable object one to the right every time, the leftmost from none, a creature or a gone id, the
    /// rightmost from itself.
    #[test]
    fn handle_message_select_next_usable_object_message_0x0070f500_always_takes_the_message() {
        let (w, _, _) = targeting_world();
        let cs = [
            usable_at(1, 300),
            usable_at(2, 100),
            usable_at(3, 200),
            creature(4, 250),
        ];
        let cases = [
            (None, 2),
            (Some(1), 1),
            (Some(2), 3),
            (Some(3), 1),
            (Some(4), 2),
            (Some(99), 2),
        ];
        for (before, after) in cases {
            let mut selected = before;
            handle_message_select_next_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
            assert_eq!(selected, Some(after), "from {before:?}");
        }
    }

    /// 0x0070F5AB (`IsUsableObjectCandidate` 0x0070EFA0): a non-creature with a primary action is a candidate; a
    /// creature with an action (0x0070EFC2), one with no action, hidden (+0x23C), inactive, far or off screen is passed
    /// over; at the radius is within it.
    #[test]
    fn handle_message_select_previous_usable_object_message_0x0070f580_offers_only_usable_candidates() {
        let (w, _, _) = targeting_world();
        let person = creature(9, 295);
        let mut idle = usable_at(10, 290);
        idle.has_primary_action = false;
        let mut hidden = usable_at(11, 280);
        hidden.flag_23c = false;
        let mut inactive = usable_at(12, 270);
        inactive.selectable = false;
        let mut far = usable_at(13, 260);
        far.distance_to_camera = TARGET_RADIUS + 1.0;
        let mut off = usable_at(14, 250);
        off.on_screen = false;
        let mut edge = usable_at(15, 50);
        edge.distance_to_camera = TARGET_RADIUS;
        let cs = [
            usable_at(2, 300),
            person,
            idle,
            hidden,
            inactive,
            far,
            off,
            usable_at(3, 200),
            edge,
        ];
        let mut selected = Some(2);
        handle_message_select_previous_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3), "a creature with an action is not offered");
        handle_message_select_previous_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(15), "at the radius is within it");
    }

    /// 0x0070F5BA .. 0x0070F5D0: from the selected object, the previous one, to its left on screen, is selected.
    #[test]
    fn handle_message_select_previous_usable_object_message_0x0070f580_selects_the_previous_to_the_left() {
        let (w, _, _) = targeting_world();
        let cs = [usable_at(1, 300), usable_at(2, 100), usable_at(3, 200)];
        let mut selected = Some(1);
        let answer = handle_message_select_previous_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(3));
        assert!(answer.is_some(), "a change");
        handle_message_select_previous_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
    }

    /// `StepSortedTarget(-1)` clamps at index 0: at the leftmost the same id is selected, not the rightmost; that changes
    /// nothing and sends no line (0x0070D09B).
    #[test]
    fn handle_message_select_previous_usable_object_message_0x0070f580_stops_at_the_left_end() {
        let (w, _, _) = targeting_world();
        let cs = [usable_at(1, 300), usable_at(2, 100), usable_at(3, 200)];
        let mut selected = Some(2);
        let mut named = false;
        let answer = handle_message_select_previous_usable_object_message(&w, &cs, &mut selected, |_| {
            named = true;
            String::new()
        });
        assert_eq!(answer, None);
        assert!(!named);
        assert_eq!(selected, Some(2));
    }

    /// No selected target (-1), or one not among the candidates (a creature, say), is index -1; -1 - 1 clamps to 0, the
    /// leftmost.
    #[test]
    fn handle_message_select_previous_usable_object_message_0x0070f580_starts_at_the_leftmost() {
        let (w, _, _) = targeting_world();
        let cs = [
            usable_at(1, 300),
            usable_at(2, 100),
            usable_at(3, 200),
            creature(4, 250),
        ];
        let mut selected = None;
        handle_message_select_previous_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
        let mut selected = Some(4);
        handle_message_select_previous_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(selected, Some(2));
    }

    /// 0x0070F5CD .. 0x0070F5D0: with no candidates `StepSortedTarget` gives -1 and `SelectTarget(-1)` clears the
    /// selection, a change with no line; none to none changes nothing.
    #[test]
    fn handle_message_select_previous_usable_object_message_0x0070f580_with_no_candidates_selects_none() {
        let (w, _, pending) = targeting_world();
        let mut selected = Some(pending);
        let answer =
            handle_message_select_previous_usable_object_message(&w, &[creature(pending, 100)], &mut selected, |o| {
                o.tag.clone()
            });
        assert_eq!(answer, Some(None));
        assert_eq!(selected, None);
        let answer = handle_message_select_previous_usable_object_message(&w, &[], &mut selected, |o| o.tag.clone());
        assert_eq!(answer, None, "none to none changes nothing");
    }

    /// 0x0070F5D0 into `SelectTarget` (0x0070D0D6 .. 0x0070D10C): a new target that is there sends the console its name
    /// and [`TARGETED`].
    #[test]
    fn handle_message_select_previous_usable_object_message_0x0070f580_sends_the_new_targets_line() {
        let (w, hero, pending) = targeting_world();
        let cs = [usable_at(hero, 200), usable_at(pending, 100)];
        let mut selected = Some(hero);
        let answer = handle_message_select_previous_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
        assert_eq!(answer, Some(Some(format!("p{TARGETED}"))));
        assert_eq!(selected, Some(pending));
    }

    /// 0x0070F5E6 (`MOV AL, 1`): the message is always taken. Whatever the selection, the handler steps and selects:
    /// it ends on `step_sorted_target(Usable, .., -1)`'s answer every time.
    #[test]
    fn handle_message_select_previous_usable_object_message_0x0070f580_always_takes_the_message() {
        let (w, _, _) = targeting_world();
        let cs = [
            usable_at(1, 300),
            usable_at(2, 100),
            usable_at(3, 200),
            creature(4, 250),
        ];
        for before in [None, Some(1), Some(2), Some(3), Some(4), Some(99)] {
            let mut selected = before;
            let expected = step_sorted_target(&cs, TargetRule::Usable, before, -1);
            handle_message_select_previous_usable_object_message(&w, &cs, &mut selected, |o| o.tag.clone());
            assert_eq!(selected, expected);
        }
    }

    /// Far, off-screen or unselectable objects are never offered; a usable object is not a creature.
    #[test]
    fn candidates_must_be_near_visible_and_of_the_rules_kind() {
        let mut far = creature(1, 0);
        far.distance_to_camera = TARGET_RADIUS + 0.1;
        let mut off = creature(2, 0);
        off.on_screen = false;
        let mut door = creature(3, 0);
        door.is_creature = false;
        assert!(!far.accepts(TargetRule::Creature));
        assert!(!off.accepts(TargetRule::Hostile));
        assert!(door.accepts(TargetRule::Usable) && !door.accepts(TargetRule::Creature));
        assert!(!creature(4, 0).accepts(TargetRule::Usable));
    }

    /// 0x0070BFB5: an object whose type byte is not 6 is never a creature target, whatever else it passes.
    #[test]
    fn creature_rule_rejects_a_non_creature() {
        let mut c = creature(1, 0);
        c.is_creature = false;
        assert!(!c.accepts(TargetRule::Creature));
    }

    /// 0x0070BFBB: the flag at +0x23C clear rejects the creature.
    #[test]
    fn creature_rule_rejects_flag_23c_clear() {
        let mut c = creature(1, 0);
        c.flag_23c = false;
        assert!(!c.accepts(TargetRule::Creature));
    }

    /// 0x0070BFCD: slot 0x6C answering false rejects the creature.
    #[test]
    fn creature_rule_rejects_an_unselectable_creature() {
        let mut c = creature(1, 0);
        c.selectable = false;
        assert!(!c.accepts(TargetRule::Creature));
    }

    /// 0x0070BFE5: rejected only when the radius is less than the distance; exactly at the radius is accepted.
    #[test]
    fn creature_rule_accepts_up_to_the_target_radius() {
        let mut c = creature(1, 0);
        c.distance_to_camera = TARGET_RADIUS;
        assert!(c.accepts(TargetRule::Creature));
        c.distance_to_camera = TARGET_RADIUS + 0.01;
        assert!(!c.accepts(TargetRule::Creature));
    }

    /// 0x0070BFF7: a creature off screen is rejected.
    #[test]
    fn creature_rule_rejects_off_screen() {
        let mut c = creature(1, 0);
        c.on_screen = false;
        assert!(!c.accepts(TargetRule::Creature));
    }

    /// 0x0070EF40: a primary action kind of 0 rejects, creature or not.
    #[test]
    fn hostile_rule_rejects_no_primary_action() {
        let mut c = creature(1, 0);
        c.has_primary_action = false;
        assert!(!c.accepts(TargetRule::Hostile));
        c.is_creature = false;
        assert!(!c.accepts(TargetRule::Hostile));
    }

    /// 0x0070EF20 tests no type byte: a non-creature with a primary action is accepted as a creature is.
    #[test]
    fn hostile_rule_does_not_ask_the_type() {
        let mut c = creature(1, 0);
        assert!(c.accepts(TargetRule::Hostile));
        c.is_creature = false;
        assert!(c.accepts(TargetRule::Hostile));
    }

    /// 0x0070EF49: the flag at +0x23C clear rejects.
    #[test]
    fn hostile_rule_rejects_flag_23c_clear() {
        let mut c = creature(1, 0);
        c.flag_23c = false;
        assert!(!c.accepts(TargetRule::Hostile));
    }

    /// 0x0070EF58: slot 0x6C answering false rejects.
    #[test]
    fn hostile_rule_rejects_unselectable() {
        let mut c = creature(1, 0);
        c.selectable = false;
        assert!(!c.accepts(TargetRule::Hostile));
    }

    /// 0x0070EF75: rejected only when the radius is less than the distance; exactly at it is accepted.
    #[test]
    fn hostile_rule_accepts_up_to_the_target_radius() {
        let mut c = creature(1, 0);
        c.distance_to_camera = TARGET_RADIUS;
        assert!(c.accepts(TargetRule::Hostile));
        c.distance_to_camera = TARGET_RADIUS + 0.01;
        assert!(!c.accepts(TargetRule::Hostile));
    }

    /// 0x0070EF88: off screen rejects.
    #[test]
    fn hostile_rule_rejects_off_screen() {
        let mut c = creature(1, 0);
        c.on_screen = false;
        assert!(!c.accepts(TargetRule::Hostile));
    }

    /// 0x0070EF8B: all five checks passing accepts.
    #[test]
    fn hostile_rule_accepts_when_every_check_passes() {
        assert!(creature(1, 0).accepts(TargetRule::Hostile));
    }

    /// 0x0070EF3E tests the kind against 0 alone, and no type byte follows: an item, whose kind `GetPrimaryActionKind`
    /// (0x0070CAD0) gives as 7, is a hostile candidate.
    #[test]
    fn hostile_rule_takes_an_item_by_its_kind() {
        use crate::gui::explore_actions::{KIND_ITEM, get_primary_action_kind};
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        let kind = get_primary_action_kind(&w, &NoData, item);
        assert_eq!(kind, KIND_ITEM);
        let mut c = creature(item, 0);
        c.is_creature = false;
        c.has_primary_action = kind != 0;
        assert!(c.accepts(TargetRule::Hostile));
    }

    /// 0x0070EF54 calls slot 0x6C of the +0x70 holder, `CCObject::IsActive` (0x00699FA0): an object not active, or active
    /// with its deactivation pending, is no candidate, whatever its kind.
    #[test]
    fn hostile_rule_asks_is_active_of_the_object() {
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let id = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let candidate = |w: &crate::world::World| Candidate {
            selectable: w.activity(id).unwrap().is_active(),
            ..creature(id, 0)
        };
        w.activity_mut(id).unwrap().active = true;
        w.activity_mut(id).unwrap().deactivating = false;
        assert!(candidate(&w).accepts(TargetRule::Hostile));
        w.activity_mut(id).unwrap().deactivating = true;
        assert!(!candidate(&w).accepts(TargetRule::Hostile));
        w.activity_mut(id).unwrap().deactivating = false;
        w.activity_mut(id).unwrap().active = false;
        assert!(!candidate(&w).accepts(TargetRule::Hostile));
    }

    /// A placeable-like candidate: not a creature, with a primary action, passing every other check.
    fn usable(id: u32) -> Candidate {
        Candidate {
            is_creature: false,
            ..creature(id, 0)
        }
    }

    /// 0x0070EFC0: a primary action kind of 0 rejects.
    #[test]
    fn usable_rule_rejects_no_primary_action() {
        let mut c = usable(1);
        c.has_primary_action = false;
        assert!(!c.accepts(TargetRule::Usable));
    }

    /// 0x0070EFC6: a creature is never a usable object, whatever else it passes.
    #[test]
    fn usable_rule_rejects_a_creature() {
        let mut c = usable(1);
        c.is_creature = true;
        assert!(!c.accepts(TargetRule::Usable));
    }

    /// 0x0070EFCF: the flag at +0x23C clear rejects.
    #[test]
    fn usable_rule_rejects_flag_23c_clear() {
        let mut c = usable(1);
        c.flag_23c = false;
        assert!(!c.accepts(TargetRule::Usable));
    }

    /// 0x0070EFDE: slot 0x6C answering false rejects.
    #[test]
    fn usable_rule_rejects_unselectable() {
        let mut c = usable(1);
        c.selectable = false;
        assert!(!c.accepts(TargetRule::Usable));
    }

    /// 0x0070EFFB: rejected only when the radius is less than the distance; exactly at it is accepted.
    #[test]
    fn usable_rule_accepts_up_to_the_target_radius() {
        let mut c = usable(1);
        c.distance_to_camera = TARGET_RADIUS;
        assert!(c.accepts(TargetRule::Usable));
        c.distance_to_camera = TARGET_RADIUS + 0.01;
        assert!(!c.accepts(TargetRule::Usable));
    }

    /// 0x0070F00E: off screen rejects.
    #[test]
    fn usable_rule_rejects_off_screen() {
        let mut c = usable(1);
        c.on_screen = false;
        assert!(!c.accepts(TargetRule::Usable));
    }

    /// 0x0070F011: a non-creature with a primary action passing every check is accepted.
    #[test]
    fn usable_rule_accepts_when_every_check_passes() {
        assert!(usable(1).accepts(TargetRule::Usable));
    }

    /// 0x007C4F50: the sort is by screen x, smallest first, whatever the candidates' order or ids.
    #[test]
    fn the_sort_is_by_screen_x_smallest_first() {
        let cs = [creature(1, 30), creature(2, 10), creature(3, 20)];
        let r = TargetRule::Creature;
        assert_eq!(step_sorted_target(&cs, r, None, 1), Some(2));
        assert_eq!(step_sorted_target(&cs, r, Some(2), 1), Some(3));
        assert_eq!(step_sorted_target(&cs, r, Some(3), 1), Some(1));
    }

    /// 0x007C4F6E SETL: the compare is signed, so a candidate left of the viewport (negative x) comes before x 0.
    #[test]
    fn a_negative_screen_x_sorts_first() {
        let cs = [creature(1, 0), creature(2, -50), creature(3, 5)];
        let r = TargetRule::Creature;
        assert_eq!(step_sorted_target(&cs, r, None, 1), Some(2));
        assert_eq!(step_sorted_target(&cs, r, Some(2), 1), Some(1));
    }

    /// Strict <: two at one x are a tie, neither sorted past a candidate further right nor before one further left.
    #[test]
    fn equal_screen_x_is_a_tie_between_its_neighbours() {
        let cs = [creature(1, 100), creature(2, 0), creature(3, 100), creature(4, 200)];
        let r = TargetRule::Creature;
        let after_left = step_sorted_target(&cs, r, Some(2), 1);
        assert!(after_left == Some(1) || after_left == Some(3));
        let before_right = step_sorted_target(&cs, r, Some(4), -1);
        assert!(before_right == Some(1) || before_right == Some(3));
        assert_eq!(step_sorted_target(&cs, r, None, 1), Some(2));
    }

    struct NoData;
    impl crate::gui::explore_actions::ActionHost for NoData {
        fn data(&self) -> Option<&dyn crate::world::game::Data> {
            None
        }
        fn has_conversation(&self, _: u32) -> bool {
            false
        }
    }

    /// The hostile rule's head is `GetPrimaryActionKind` (0x0070CAD0): a placeable offering no action (no state row, so
    /// Action0 and Action1 are 0) has kind 0, so it is no candidate even though it is active.
    #[test]
    fn a_placeable_with_no_action_has_no_primary_kind() {
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let kind = crate::gui::explore_actions::get_primary_action_kind(&w, &NoData, chest);
        assert_eq!(kind, 0);
        let mut c = creature(chest, 0);
        c.is_creature = false;
        c.has_primary_action = kind != 0;
        assert!(!c.accepts(TargetRule::Hostile));
    }

    /// 0x0070C003: all five checks passing accepts, whether or not the creature has a primary action (the creature rule
    /// does not ask).
    #[test]
    fn creature_rule_accepts_when_every_check_passes() {
        let mut c = creature(1, 0);
        assert!(c.accepts(TargetRule::Creature));
        c.has_primary_action = false;
        assert!(c.accepts(TargetRule::Creature));
    }
}
