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
const TARGETED: &str = " targeted";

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
    use crate::world::World;
    use crate::world::state::object::{Object, ObjectType};

    /// Fixture: an id no object has.
    const GONE: u32 = 0x7FFF_0000;

    /// The console line's name: the object's tag.
    fn tag(o: &Object) -> String {
        o.tag.clone()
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

    /// A usable candidate (not a creature, with a primary action) at screen x `x`.
    fn usable_at(id: u32, x: i32) -> Candidate {
        Candidate {
            is_creature: false,
            ..creature(id, x)
        }
    }

    /// A candidate passing every check of `rule`.
    fn passing(rule: TargetRule, id: u32, x: i32) -> Candidate {
        match rule {
            TargetRule::Usable => usable_at(id, x),
            TargetRule::Creature | TargetRule::Hostile => creature(id, x),
        }
    }

    /// `x` as the handler of `step` sees it: the previous handlers' layouts are the next handlers' mirrored.
    fn at_x(step: i32, x: i32) -> i32 {
        if step > 0 { x } else { 400 - x }
    }

    /// The six `SelectNext/Previous...Message` handlers.
    #[derive(Clone, Copy, Debug)]
    enum Cycle {
        NextCreature,
        PreviousCreature,
        NextHostile,
        PreviousHostile,
        NextUsable,
        PreviousUsable,
    }

    impl Cycle {
        const ALL: [Cycle; 6] = [
            Cycle::NextCreature,
            Cycle::PreviousCreature,
            Cycle::NextHostile,
            Cycle::PreviousHostile,
            Cycle::NextUsable,
            Cycle::PreviousUsable,
        ];

        fn rule(self) -> TargetRule {
            match self {
                Cycle::NextCreature | Cycle::PreviousCreature => TargetRule::Creature,
                Cycle::NextHostile | Cycle::PreviousHostile => TargetRule::Hostile,
                Cycle::NextUsable | Cycle::PreviousUsable => TargetRule::Usable,
            }
        }

        fn step(self) -> i32 {
            match self {
                Cycle::NextCreature | Cycle::NextHostile | Cycle::NextUsable => 1,
                Cycle::PreviousCreature | Cycle::PreviousHostile | Cycle::PreviousUsable => -1,
            }
        }

        /// The handler's address and, in it, the candidate rule's use, the step into `SelectTarget`, and the
        /// `MOV AL, 1` that always takes the message.
        fn at(self) -> &'static str {
            match self {
                Cycle::NextCreature => {
                    "0x0070EE10: rule 0x0070EE3B, step 0x0070EE58 .. 0x0070EE60 (none: 0x007C5352 .. 0x007C5402), taken 0x0070EE76"
                }
                Cycle::PreviousCreature => {
                    "0x0070EE90: rule 0x0070EEBB, step 0x0070EECA .. 0x0070EEE0 (none: 0x0070EEDD), taken 0x0070EEF6"
                }
                Cycle::NextHostile => {
                    "0x0070F400: rule 0x0070F42B, step 0x0070F43A .. 0x0070F450 (none: 0x0070F44D), taken 0x0070F466"
                }
                Cycle::PreviousHostile => {
                    "0x0070F480: rule 0x0070F4AB, step 0x0070F4BA .. 0x0070F4D0 (none: 0x0070F4CD), taken 0x0070F4E6"
                }
                Cycle::NextUsable => {
                    "0x0070F500: rule 0x0070F52B, step 0x0070F53A .. 0x0070F550 (none: 0x0070F54D), taken 0x0070F566"
                }
                Cycle::PreviousUsable => {
                    "0x0070F580: rule 0x0070F5AB, step 0x0070F5BA .. 0x0070F5D0 (none: 0x0070F5CD), taken 0x0070F5E6"
                }
            }
        }

        fn run(
            self,
            w: &World,
            candidates: &[Candidate],
            selected: &mut Option<u32>,
            name: impl FnOnce(&Object) -> String,
        ) -> Option<Option<String>> {
            match self {
                Cycle::NextCreature => {
                    handle_message_select_next_creature_target_message(w, candidates, selected, name)
                }
                Cycle::PreviousCreature => {
                    handle_message_select_previous_creature_target_message(w, candidates, selected, name)
                }
                Cycle::NextHostile => handle_message_select_next_hostile_target_message(w, candidates, selected, name),
                Cycle::PreviousHostile => {
                    handle_message_select_previous_hostile_target_message(w, candidates, selected, name)
                }
                Cycle::NextUsable => handle_message_select_next_usable_object_message(w, candidates, selected, name),
                Cycle::PreviousUsable => {
                    handle_message_select_previous_usable_object_message(w, candidates, selected, name)
                }
            }
        }
    }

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
        let mut w = World::default();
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
        let mut w = World::default();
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
        let mut w = World::default();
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
        let mut w = World::default();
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

    /// `AreaObjectsIterator::IsCandidate` (0x007C4C90): an object is offered exactly when the iterator's own rule (its
    /// +0x8 slot, called at 0x007C4C98) accepts it, its answer unchanged. A creature without an action, an object with
    /// an action, and a creature with one: each rule offers its own set and no other.
    #[test]
    fn is_candidate_0x007c4c90_offers_exactly_what_the_iterators_rule_accepts() {
        let bare_creature = Candidate {
            has_primary_action: false,
            ..creature(1, 100)
        };
        let usable = usable_at(2, 200);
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

    /// 0x007C4F50: the sort is by screen x, smallest first, whatever the candidates' order or ids. 0x007C4F6E SETL: the
    /// compare is signed, so a candidate left of the viewport (negative x) comes before x 0.
    #[test]
    fn the_sort_is_by_screen_x_smallest_first_and_signed() {
        for (case, xs, order) in [
            ("smallest first", [30, 10, 20], [2, 3, 1]),
            ("a negative x first", [0, -50, 5], [2, 1, 3]),
        ] {
            let cs = [creature(1, xs[0]), creature(2, xs[1]), creature(3, xs[2])];
            let mut at = None;
            for id in order {
                at = step_sorted_target(&cs, TargetRule::Creature, at, 1);
                assert_eq!(at, Some(id), "{case}");
            }
        }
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

    /// A world with the hero controlled and alive, and a living creature `pending` beside it.
    fn targeting_world() -> (World, u32, u32) {
        let mut w = World::default();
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
    /// not, is passed over for the selected target. 0x0070C7F3 .. 0x0070C7F7: a living pending target whose slot 0x19C
    /// answers false is passed over.
    #[test]
    fn get_targeting_start_object_id_0x0070c7d0_passes_over_a_dead_or_unglowing_pending_target() {
        for (case, dead, glows) in [
            ("dead", true, true),
            ("dead and not glowing", true, false),
            ("not glowing", false, false),
        ] {
            let (mut w, _, pending) = targeting_world();
            w.set_dead_for_test(pending, dead);
            assert_eq!(
                get_targeting_start_object_id(&w, Some(pending), Some(77), |_, _| glows),
                Some(77),
                "{case}"
            );
        }
    }

    /// 0x0070C7E5 .. 0x0070C7E7: no pending target (-1), or one whose object is gone, is passed over, and slot 0x19C is
    /// not asked of it.
    #[test]
    fn get_targeting_start_object_id_0x0070c7d0_passes_over_a_missing_or_gone_pending_target() {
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
    /// 0x0070D0C6 .. 0x0070D10C: a new object that is there has the console sent its name (of the object itself) and
    /// [`TARGETED`]; 0x0070D0A7 .. 0x0070D0C4: a new selection of none (-1), or of an id whose object is gone, sends no
    /// console line but is still a change (the look-at and the hover after it are written). 0x0070D14C .. 0x0070D154:
    /// after a change the hover object is the new g_selectedTarget, read back from the global (`MOV EAX, [0x00C06794]`):
    /// the value `selected` holds when the answer is given is the id asked for.
    #[test]
    fn select_target_0x0070d030_stores_the_new_id_and_sends_the_line_only_for_an_object_that_is_there() {
        let (w, _, pending) = targeting_world();
        assert_eq!(TARGETED, " targeted");
        for (case, from, to, line) in [
            (
                "an object that is there",
                None,
                Some(pending),
                Some(format!("<p>{TARGETED}")),
            ),
            ("an id whose object is gone", Some(pending), Some(GONE), None),
            ("none", Some(pending), None, None),
        ] {
            let mut selected = from;
            let answer = select_target(&w, &mut selected, to, |o| format!("<{}>", o.tag));
            assert_eq!(answer, Some(line), "{case}");
            assert_eq!(selected, to, "{case}");
        }
    }

    /// 0x0070D133 .. 0x0070D147: after any change the controlled creature's look-at slot 2 is given the new target, none
    /// included: the answer is `Some` for each change, so the host writes it, and `None` only where nothing changed.
    #[test]
    fn select_target_0x0070d030_each_change_is_answered_for_the_look_at() {
        let (w, hero, pending) = targeting_world();
        let mut selected = None;
        let mut changes = 0;
        for id in [Some(pending), Some(pending), Some(hero), None, None] {
            if select_target(&w, &mut selected, id, tag).is_some() {
                changes += 1;
            }
        }
        assert_eq!(changes, 3, "pending, hero, none: the repeats are not calls");
    }

    /// Calls the linear (0x0070D650) or the analog (0x0070D680) activate handler, the pending target glowing or not.
    fn activate(
        analog: bool,
        w: &World,
        pending: Option<u32>,
        selected: &mut Option<u32>,
        glows: bool,
    ) -> Option<Option<String>> {
        let can_glow = move |_: u32, _: &Object| glows;
        if analog {
            handle_message_activate_analog_target_mode_message(w, pending, selected, can_glow, tag)
        } else {
            handle_message_activate_linear_target_mode_message(w, pending, selected, can_glow, tag)
        }
    }

    /// 0x0070D661 .. 0x0070D669 (linear) and 0x0070D683 .. 0x0070D68B (analog): the message selects the targeting start:
    /// the live glowing pending target over the selected one; else the selected kept; else the controlled creature;
    /// else none. The two handlers differ only in the linear one's zeroing of the stick's +0xB4/+0xB8 (0x0070D650 ..
    /// 0x0070D671 against 0x0070D680 .. 0x0070D693), so from one state they select the same.
    #[test]
    fn the_activate_target_mode_messages_select_the_targeting_start() {
        for analog in [false, true] {
            let (mut w, hero, pending) = targeting_world();
            let other = w.add(ObjectType::Creature, "o", "o", 0, Vec3::ZERO);
            for (case, pending_id, before, glows, after) in [
                ("the pending target", Some(pending), Some(other), true, Some(pending)),
                (
                    "the selected target, the pending one not glowing",
                    Some(pending),
                    Some(other),
                    false,
                    Some(other),
                ),
                ("the controlled creature", None, None, true, Some(hero)),
            ] {
                let mut selected = before;
                activate(analog, &w, pending_id, &mut selected, glows);
                assert_eq!(selected, after, "analog {analog}: {case}");
            }
            w.set_dead_for_test(pending, true);
            let mut selected = Some(other);
            activate(analog, &w, Some(pending), &mut selected, true);
            assert_eq!(
                selected,
                Some(other),
                "analog {analog}: the selected target, the pending one dead"
            );
            w.party_state_mut().selection.put(&[]);
            let mut selected = None;
            activate(analog, &w, None, &mut selected, true);
            assert_eq!(selected, None, "analog {analog}: none");
        }
    }

    /// 0x0070D669 into 0x0070D09B (and 0x0070D68B): a start that is the selected target already changes nothing: no
    /// console line, no look-at or hover write. A new start (a live glowing pending target) becomes `g_selectedTarget`
    /// and has the console sent its name and [`TARGETED`].
    #[test]
    fn the_activate_target_mode_messages_send_a_line_for_a_new_start_only() {
        for analog in [false, true] {
            let (w, hero, pending) = targeting_world();
            let mut selected = Some(pending);
            assert_eq!(activate(analog, &w, None, &mut selected, true), None, "analog {analog}");
            assert_eq!(selected, Some(pending), "analog {analog}");
            let mut selected = Some(hero);
            let answer = activate(analog, &w, Some(pending), &mut selected, true);
            assert_eq!(answer, Some(Some(format!("p{TARGETED}"))), "analog {analog}");
            assert_eq!(selected, Some(pending), "analog {analog}");
        }
    }

    /// 0x0070D66E and 0x0070D690 (`MOV AL, 1`): the message is always taken: whatever the state, the start is selected,
    /// the selected target afterwards being the start the state gives, and both handlers answer alike.
    #[test]
    fn the_activate_target_mode_messages_always_take_the_message() {
        let (w, hero, pending) = targeting_world();
        for glows in [true, false] {
            for (pending_id, before) in [
                (None, None),
                (Some(GONE), Some(GONE)),
                (Some(pending), None),
                (None, Some(hero)),
                (Some(pending), Some(hero)),
            ] {
                let start = get_targeting_start_object_id(&w, pending_id, before, |_, _| glows);
                let (mut analog, mut linear) = (before, before);
                let a = activate(true, &w, pending_id, &mut analog, glows);
                let l = activate(false, &w, pending_id, &mut linear, glows);
                assert_eq!(analog, start, "{pending_id:?} {before:?} {glows}");
                assert_eq!((a, analog), (l, linear), "{pending_id:?} {before:?} {glows}");
            }
        }
    }

    /// Each of the six handlers steps from the selected target to the next (or previous) on screen, clamped at the end
    /// and not wrapped, and the message is always taken (`MOV AL, 1`). 0x007C5392 .. 0x007C53A6 into 0x0070D09B: at the
    /// end the same id is selected, which changes nothing and sends no line. 0x007C535B .. 0x007C5383: no selected
    /// target (-1), or one not among the candidates, is index -1, so the leftmost is selected. Whatever the selection
    /// the handler ends on `step_sorted_target`'s answer, a creature offered by none of the usable rule's candidates
    /// included.
    #[test]
    fn the_select_target_messages_step_clamp_and_are_always_taken() {
        for h in Cycle::ALL {
            let (w, _, _) = targeting_world();
            let rule = h.rule();
            let cs = [passing(rule, 1, 300), passing(rule, 2, 100), passing(rule, 3, 200)];
            // The screen order is 2, 3, 1.
            let cases: [(Option<u32>, u32); 5] = if h.step() > 0 {
                [(None, 2), (Some(1), 1), (Some(2), 3), (Some(3), 1), (Some(99), 2)]
            } else {
                [(None, 2), (Some(1), 3), (Some(2), 2), (Some(3), 2), (Some(99), 2)]
            };
            for (before, after) in cases {
                let mut selected = before;
                let mut named = false;
                let answer = h.run(&w, &cs, &mut selected, |o| {
                    named = true;
                    o.tag.clone()
                });
                assert_eq!(selected, Some(after), "{h:?} from {before:?}: {}", h.at());
                assert_eq!(
                    answer.is_none(),
                    before == Some(after),
                    "{h:?} from {before:?}: {}",
                    h.at()
                );
                assert!(
                    answer.is_some() || !named,
                    "{h:?} from {before:?}: no line for no change"
                );
            }
            let with_creature = [
                passing(rule, 1, 300),
                passing(rule, 2, 100),
                passing(rule, 3, 200),
                creature(4, 250),
            ];
            for before in [None, Some(1), Some(2), Some(3), Some(4), Some(99)] {
                let mut selected = before;
                let expected = step_sorted_target(&with_creature, rule, before, h.step());
                h.run(&w, &with_creature, &mut selected, tag);
                assert_eq!(selected, expected, "{h:?} from {before:?}: {}", h.at());
            }
            // The next usable object's handler (0x0070F566): one to the right every time, the leftmost from none, a
            // creature or a gone id, the rightmost from itself.
            if rule == TargetRule::Usable && h.step() > 0 {
                for (before, after) in [
                    (None, 2),
                    (Some(1), 1),
                    (Some(2), 3),
                    (Some(3), 1),
                    (Some(4), 2),
                    (Some(99), 2),
                ] {
                    let mut selected = before;
                    h.run(&w, &with_creature, &mut selected, tag);
                    assert_eq!(selected, Some(after), "{h:?} from {before:?}: {}", h.at());
                }
            }
        }
    }

    /// Each handler's rule (0x0070BFA0 `IsCreatureTargetCandidate`, 0x0070EF20 `IsHostileTargetCandidate`, 0x0070EFA0
    /// `IsUsableObjectCandidate`) is the candidate test: an object failing the rule's own head, hidden (+0x23C),
    /// unselectable, far or off screen between the current target and the next is passed over, and at the radius is
    /// within it. The hostile rule offers a non-creature with an action whatever its type; the usable rule passes over
    /// a creature with one (0x0070EFC2).
    #[test]
    fn the_select_target_messages_offer_only_the_rules_candidates() {
        for h in Cycle::ALL {
            let (w, _, _) = targeting_world();
            let (rule, step) = (h.rule(), h.step());
            let c = |id: u32, x: i32| passing(rule, id, at_x(step, x));
            let mut head = c(10, 110);
            match rule {
                TargetRule::Creature => head.is_creature = false,
                TargetRule::Hostile | TargetRule::Usable => head.has_primary_action = false,
            }
            let mut hidden = c(11, 120);
            hidden.flag_23c = false;
            let mut unselectable = c(12, 130);
            unselectable.selectable = false;
            let mut far = c(13, 140);
            far.distance_to_camera = TARGET_RADIUS + 1.0;
            let mut off = c(14, 150);
            off.on_screen = false;
            let mut edge = c(15, 400);
            edge.distance_to_camera = TARGET_RADIUS;
            let offered = match rule {
                TargetRule::Hostile => Candidate {
                    is_creature: false,
                    ..c(3, 200)
                },
                TargetRule::Creature | TargetRule::Usable => c(3, 200),
            };
            let mut cs = vec![c(2, 100), head, hidden, unselectable, far, off, offered, edge];
            if rule == TargetRule::Usable {
                cs.push(creature(9, at_x(step, 105)));
            }
            let mut selected = Some(2);
            h.run(&w, &cs, &mut selected, tag);
            assert_eq!(selected, Some(3), "{h:?}: {}", h.at());
            h.run(&w, &cs, &mut selected, tag);
            assert_eq!(selected, Some(15), "{h:?}: at the radius is within it: {}", h.at());
        }
    }

    /// With no candidates `StepSortedTarget` gives -1 and `SelectTarget(-1)` clears the selection, a change with no
    /// line; none to none changes nothing.
    #[test]
    fn the_select_target_messages_with_no_candidates_select_none() {
        for h in Cycle::ALL {
            let (w, _, pending) = targeting_world();
            let mut rejected = passing(h.rule(), pending, 100);
            match h.rule() {
                TargetRule::Creature => rejected.distance_to_camera = TARGET_RADIUS + 1.0,
                TargetRule::Hostile => rejected.has_primary_action = false,
                TargetRule::Usable => rejected.is_creature = true,
            }
            let mut selected = Some(pending);
            let answer = h.run(&w, &[rejected], &mut selected, tag);
            assert_eq!(answer, Some(None), "{h:?}: {}", h.at());
            assert_eq!(selected, None, "{h:?}: {}", h.at());
            let answer = h.run(&w, &[], &mut selected, tag);
            assert_eq!(answer, None, "{h:?}: none to none changes nothing");
        }
    }

    /// 0x0070D0D6 .. 0x0070D10C: a new target that is there sends the console its name and [`TARGETED`].
    #[test]
    fn the_select_target_messages_send_the_new_targets_line() {
        for h in Cycle::ALL {
            let (w, hero, pending) = targeting_world();
            let (rule, step) = (h.rule(), h.step());
            let cs = [
                passing(rule, hero, at_x(step, 100)),
                passing(rule, pending, at_x(step, 200)),
            ];
            let mut selected = Some(hero);
            let answer = h.run(&w, &cs, &mut selected, tag);
            assert_eq!(answer, Some(Some(format!("p{TARGETED}"))), "{h:?}: {}", h.at());
            assert_eq!(selected, Some(pending), "{h:?}: {}", h.at());
        }
    }

    /// One row of the candidate rules' table: the rule, its exe address, the case, how the case differs from a
    /// candidate passing every check of the rule, and whether the rule accepts it.
    type RuleRow = (TargetRule, &'static str, &'static str, fn(&mut Candidate), bool);

    fn row(
        rule: TargetRule,
        addr: &'static str,
        case: &'static str,
        edit: fn(&mut Candidate),
        accepted: bool,
    ) -> RuleRow {
        (rule, addr, case, edit, accepted)
    }

    /// Each rule's five checks (the head, the flag at +0x23C, slot 0x6C `IsActive`, the radius, on screen): failing one
    /// rejects, all passing accepts. The radius rejects only when it is less than the distance: exactly at it is accepted.
    /// The creature rule's head is the type byte 6 (0x0070BFB5) and does not ask the primary action; the hostile rule's
    /// is the primary action kind not 0 (0x0070EF40) and tests no type byte; the usable rule's is a primary action and
    /// not a creature (0x0070EFC0, 0x0070EFC6).
    #[test]
    fn the_candidate_rules_accept_exactly_what_passes_their_checks() {
        use TargetRule::{Creature, Hostile, Usable};
        let rows = [
            row(
                Creature,
                "0x0070BFB5",
                "not a creature",
                |c| c.is_creature = false,
                false,
            ),
            row(Creature, "0x0070BFBB", "flag 23c clear", |c| c.flag_23c = false, false),
            row(Creature, "0x0070BFCD", "unselectable", |c| c.selectable = false, false),
            row(
                Creature,
                "0x0070BFE5",
                "at the radius",
                |c| c.distance_to_camera = TARGET_RADIUS,
                true,
            ),
            row(
                Creature,
                "0x0070BFE5",
                "past the radius",
                |c| c.distance_to_camera = TARGET_RADIUS + 0.01,
                false,
            ),
            row(Creature, "0x0070BFF7", "off screen", |c| c.on_screen = false, false),
            row(Creature, "0x0070C003", "every check passes", |_| {}, true),
            row(
                Creature,
                "0x0070C003",
                "no primary action (not asked)",
                |c| c.has_primary_action = false,
                true,
            ),
            row(
                Hostile,
                "0x0070EF40",
                "no primary action, a creature",
                |c| c.has_primary_action = false,
                false,
            ),
            row(
                Hostile,
                "0x0070EF40",
                "no primary action, not a creature",
                |c| {
                    c.has_primary_action = false;
                    c.is_creature = false;
                },
                false,
            ),
            row(
                Hostile,
                "0x0070EF20",
                "the type is not asked",
                |c| c.is_creature = false,
                true,
            ),
            row(Hostile, "0x0070EF49", "flag 23c clear", |c| c.flag_23c = false, false),
            row(Hostile, "0x0070EF58", "unselectable", |c| c.selectable = false, false),
            row(
                Hostile,
                "0x0070EF75",
                "at the radius",
                |c| c.distance_to_camera = TARGET_RADIUS,
                true,
            ),
            row(
                Hostile,
                "0x0070EF75",
                "past the radius",
                |c| c.distance_to_camera = TARGET_RADIUS + 0.01,
                false,
            ),
            row(Hostile, "0x0070EF88", "off screen", |c| c.on_screen = false, false),
            row(Hostile, "0x0070EF8B", "every check passes", |_| {}, true),
            row(
                Usable,
                "0x0070EFC0",
                "no primary action",
                |c| c.has_primary_action = false,
                false,
            ),
            row(Usable, "0x0070EFC6", "a creature", |c| c.is_creature = true, false),
            row(Usable, "0x0070EFCF", "flag 23c clear", |c| c.flag_23c = false, false),
            row(Usable, "0x0070EFDE", "unselectable", |c| c.selectable = false, false),
            row(
                Usable,
                "0x0070EFFB",
                "at the radius",
                |c| c.distance_to_camera = TARGET_RADIUS,
                true,
            ),
            row(
                Usable,
                "0x0070EFFB",
                "past the radius",
                |c| c.distance_to_camera = TARGET_RADIUS + 0.01,
                false,
            ),
            row(Usable, "0x0070F00E", "off screen", |c| c.on_screen = false, false),
            row(Usable, "0x0070F011", "every check passes", |_| {}, true),
        ];
        for (rule, addr, case, edit, accepted) in rows {
            let mut c = passing(rule, 1, 0);
            edit(&mut c);
            assert_eq!(c.accepts(rule), accepted, "{rule:?} {addr}: {case}");
        }
    }

    /// 0x0070EF3E tests the kind against 0 alone, and no type byte follows: an item, whose kind `GetPrimaryActionKind`
    /// (0x0070CAD0) gives as 7, is a hostile candidate.
    #[test]
    fn hostile_rule_takes_an_item_by_its_kind() {
        use crate::gui::explore_actions::{KIND_ITEM, get_primary_action_kind};
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        let kind = get_primary_action_kind(&w, &NoData, item);
        assert_eq!(kind, KIND_ITEM);
        let mut c = usable_at(item, 0);
        c.has_primary_action = kind != 0;
        assert!(c.accepts(TargetRule::Hostile));
    }

    /// 0x0070EF54 calls slot 0x6C of the +0x70 holder, `CCObject::IsActive` (0x00699FA0): an object not active, or active
    /// with its deactivation pending, is no candidate, whatever its kind.
    #[test]
    fn hostile_rule_asks_is_active_of_the_object() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let id = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let candidate = |w: &World| Candidate {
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
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let kind = crate::gui::explore_actions::get_primary_action_kind(&w, &NoData, chest);
        assert_eq!(kind, 0);
        let mut c = usable_at(chest, 0);
        c.has_primary_action = kind != 0;
        assert!(!c.accepts(TargetRule::Hostile));
    }
}
