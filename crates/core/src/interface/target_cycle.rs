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
    /// The object's flag at `+0x23C`.
    pub flag_23c: bool,
    /// Its vtable slot 0x6C answers true (selectable now).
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
    pub fn new(world: &crate::World) -> Self {
        let area = world
            .get(crate::party::controlled(world)) // GetControlledCreature called at 0x007C5439
            .map(|c| c.area)
            .filter(|&a| world.get(a).is_some_and(|o| o.kind == crate::world::ObjectType::Area));
        Self { area }
    }

    /// `AreaObjectsIterator::CollectCandidates` (0x007C5430): the ids of the objects of that area (its object-id vector,
    /// area+0x690); none where there is no area. An id that resolves to no object is skipped (0x007C54B3). The vector's
    /// order is the order the objects joined the area; here ids ascending, which the sort by screen x shows only for
    /// objects at one x, as a tie.
    pub fn collect_candidates(&self, world: &crate::World) -> Vec<u32> {
        let Some(area) = self.area else { return Vec::new() };
        world
            .ids()
            .into_iter()
            .filter(|&id| world.get(id).is_some_and(|o| o.area == area && id != area))
            .collect()
    }
}

/// `TargetIterator::StepSortedTarget` over the candidates the rule accepts: the id `step` (+1 next, -1 previous) from
/// `current` in screen-x order, clamped to the first and last. A current target not among them counts as index -1 (the
/// exe's `VectorIndexOf` miss), so a next lands on the first and a previous on the first too. `None` is the exe's -1
/// (nothing to target).
pub fn step_sorted_target(candidates: &[Candidate], rule: TargetRule, current: Option<u32>, step: i32) -> Option<u32> {
    let mut sorted: Vec<&Candidate> = candidates.iter().filter(|c| c.accepts(rule)).collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by_key(|c| c.screen_x);
    let at = current
        .and_then(|id| sorted.iter().position(|c| c.id == id))
        .map_or(-1, |i| i as i32);
    // The exe clamps the low end at 0 and the high end at the last index.
    let to = (at + step).max(0).min(sorted.len() as i32 - 1);
    Some(sorted[to as usize].id)
}

/// `GameModeExplore::GetTargetingStartObjectId` (0x0070C7D0): the object a targeting mode starts from. The pending
/// target (`+0xBC`) if it is still there, selectable (slot 0x19C) and alive; else the selected target; else, with none,
/// the controlled creature; else none.
pub fn get_targeting_start_object_id(
    pending_alive_selectable: Option<u32>,
    selected: Option<u32>,
    controlled: Option<u32>,
) -> Option<u32> {
    pending_alive_selectable.or(selected).or(controlled)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x007C5430: only the controlled creature's area's objects are collected; none with nobody controlled or in no area.
    #[test]
    fn only_the_controlled_creatures_area_is_collected() {
        use crate::world::ObjectType;
        let mut w = crate::World::default();
        let (a, b) = (
            w.add(ObjectType::Area, "a", "a", 0, [0.0; 3]),
            w.add(ObjectType::Area, "b", "b", 0, [0.0; 3]),
        );
        let hero = w.hero();
        let here = w.add(ObjectType::Creature, "h", "h", a, [0.0; 3]);
        let there = w.add(ObjectType::Creature, "t", "t", b, [0.0; 3]);
        assert!(
            AreaObjectsIterator::new(&w).collect_candidates(&w).is_empty(),
            "the hero is in no area"
        );
        w.get_mut(hero).unwrap().area = a;
        let ids = AreaObjectsIterator::new(&w).collect_candidates(&w);
        assert!(ids.contains(&here) && ids.contains(&hero) && !ids.contains(&there));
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
}
