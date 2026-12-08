use crate::world::World;
use crate::world::state::object_table::Objects;

/// `GameModeExplore::s_targetRadius` (0x00C36000), initialised by 0x00AD1C60 from 0x00AE7534: 40.0 m. The farthest,
/// from the camera, an object is offered by the three rules.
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
    /// The area of the controlled creature (`CClientExoApp::GetControlledCreatureArea` 0x005D6B30); none where nobody
    /// is controlled (0x007C5440) or the creature is in no area (0x007C544F).
    area: Option<u32>,
}

impl AreaObjectsIterator {
    /// The iterator over the controlled creature's area.
    pub fn new(world: &World) -> Self {
        let area = crate::game::party::selection::get_controlled_creature_area(world); // GetControlledCreature called at 0x007C5439
        Self { area }
    }

    /// `AreaObjectsIterator::CollectCandidates` (0x007C5430): the ids of the objects of that area (its object-id
    /// vector, area+0x690); none where there is no area. An id that resolves to no object is skipped (0x007C54B3). The
    /// vector is the area's list by ascending world x ([`crate::world::World::objects_by_x`]), walked from its start
    /// (0x007C5470..0x007C54D0), and that is the order the candidates reach the sort by screen x in, which shows where
    /// two stand at one screen x. An object that carries the area's id and is in none of its lists (none is made so in
    /// play) comes after the listed ones, by id.
    pub fn collect_candidates(&self, world: &World) -> Vec<u32> {
        let Some(area) = self.area else { return Vec::new() };
        let mut ids = world.objects_by_x(area);
        ids.retain(|&id| id != area && world.get(id).is_some());
        let listed = ids.len();
        for (id, _) in world.ecs().resource::<Objects>().iter() {
            if id != area && world.place(id).is_some_and(|o| o.area == area) && !ids[..listed].contains(&id) {
                ids.push(id);
            }
        }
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
