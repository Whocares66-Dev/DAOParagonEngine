//! A placeable on its area's walk grid: a closed door bars the way and an open one does not, a chest blocks its cells, a
//! detected trap is walked round. Each change is written inside the call that causes it, so the next path search, free
//! test or use spot in the same script or command step reads it; the placeable keeps no record of what it stamped.
//!
//! What happens, in order (`CCPlaceable::ApplyWalkPatch` 0x0074DBA0 at each of its callers' points):
//! 1. Put into an area while active, the state's patch is stamped (`CCPlaceable::SetLocation` 0x00750B10,
//!    [`World::add_object`]); taken out or destroyed, it is lifted (`CCPlaceable::RemoveFromArea` 0x00750A60,
//!    [`World::remove_object`], `~CCPlaceable` 0x00751160).
//! 2. Its model entering the scene gives a placeable that is not a door its collision mask, and stamps its patch the
//!    first time (`AddToScene` 0x0074F7A0, [`crate::scripting::commands::Functions::on_model_ready`]).
//! 3. A state change lifts the old state's patch and, in an area, stamps the new one's
//!    (`ForScript_SetPlaceableState` 0x0074F9D0); an activation stamps, a deactivation lifts (`SetActive` 0x0074F200).
//! 4. Its health set below 1, a type removed when dead lifts its patch (`SetCurrentHealth` 0x0074E8E0).
//! 5. A trap detected counts its patch's cells, undetected or sprung takes the count off
//!    (`ForScript_SetTrapDetected` 0x0074FBD0, `RaiseTrapTriggeredEvent` 0x0074F900).
//! 6. A grid read again is stamped by the objects already in its area ([`World::restore_walk_patches`]).
//!
//! What a stamp writes is the grid's ([`crate::ai::pathfinding::patch_stamp`]); which patch a type has, whether it is a
//! door and whether it is removed when dead are the install's ([`PlaceableTypes`]).

use crate::ai::pathfinding::placeable_patch::WalkPatch;
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::doors::{facing_direction, patch_index};
use crate::world::state::object::{Object, ObjectType};
use std::sync::Arc;

/// What the install says of a placeable type for the walk grid, read with the grid by the host.
pub trait PlaceableTypes: Send + Sync {
    /// The type's patches, one a state (`CCPlaceable::LoadWalkPatches` 0x007500E0: `<ModelName>_<appearance>.pwk`); none
    /// for a type with none.
    fn walk_patches(&self, appearance: i32) -> Option<Arc<Vec<WalkPatch>>>;
    /// `CCPlaceable::IsRemovedWhenDead` (0x0074D1B0): `placeable_types.RemoveWhenDead` set.
    fn removed_when_dead(&self, appearance: i32) -> bool;
    /// A door: `placeable_types.BaseType` 1, the byte +0x638 `ApplyWalkPatch` tests.
    fn is_door(&self, appearance: i32) -> bool;
}

/// Which way `ApplyWalkPatch` writes the patch: its second argument, `StampPatch`'s mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchWrite {
    /// 0: the patch's kinds written on the grid's open cells.
    Stamp,
    /// 1: the shut and wall kinds under the patch made open again.
    Lift,
}

impl PatchWrite {
    /// A stamp for an activation, a lift for a deactivation (`SetActive` 0x0074F200).
    fn for_activity(active: bool) -> Self {
        if active { Self::Stamp } else { Self::Lift }
    }
}

/// Whether a collision mask lets a placeable that is not a door stamp: bit 0 (Items) clear. +0x6D8 is -1 from creation
/// (none here), so nothing is stamped until its model enters the scene; a model whose physics object carries Items (a
/// corpse, a bone pile, a coin bag) never stamps.
fn mask_lets_stamp(mask: Option<u32>) -> bool {
    mask.is_some_and(|m| m & 1 == 0)
}

/// Whether a placeable is dead for its walk patch: health (+0x66C) below 1. The constructor's health is 0 (`InitFields`
/// 0x0074EEC4) until the template's or the instance's replaces it.
fn dead(o: &Object) -> bool {
    o.state.get("health").copied().unwrap_or(0) < 1
}

impl World {
    /// `CCPlaceable::ApplyWalkPatch(state, lift)` (0x0074DBA0): the patch of `state` written on the grid of the placeable's
    /// area at its place (+0x120) and facing (+0x130), the patch's kinds on the open cells or the shut ones opened
    /// (`Pathfinding::World::StampPatch` 0x00A46CC0). Nothing for a state past the type's patches or one with none, for a
    /// placeable that is not a door whose collision mask has bit 0 set (so none before its model is in the scene), for a
    /// dead placeable of a type removed when dead, or in an area with no grid.
    pub(crate) fn apply_walk_patch(&mut self, placeable: u32, state: i32, write: PatchWrite) {
        let Some(types) = self.walk_grids.types() else { return };
        let Some(o) = self.get(placeable) else { return };
        let Some(p) = o.placeable.as_ref() else { return };
        if !types.is_door(o.appearance) && !mask_lets_stamp(p.collision_mask()) {
            return;
        }
        if dead(o) && types.removed_when_dead(o.appearance) {
            return;
        }
        let Some(patch) = state_patch(types.as_ref(), o.appearance, state) else {
            return;
        };
        let (at, facing, area) = (o.position.xy(), facing_direction(o.facing()), o.area);
        let Some(grid) = self.walk_grids.get_mut(area) else {
            return;
        };
        match write {
            PatchWrite::Stamp => grid.stamp(placeable, &patch, at, facing),
            PatchWrite::Lift => grid.unstamp(placeable, &patch, at, facing),
        }
        self.walk_grids.changed();
    }

    /// The patch of the state the placeable is in now, applied: what its entry, its activation and its removal write.
    pub(crate) fn apply_current_walk_patch(&mut self, placeable: u32, write: PatchWrite) {
        let Some(state) = self
            .get(placeable)
            .and_then(|o| o.placeable.as_ref())
            .map(|p| p.state())
        else {
            return;
        };
        self.apply_walk_patch(placeable, state, write);
    }

    /// `CCPlaceable::SetActive` (0x0074F200) after `CCObject::SetActive`: the current state's patch stamped as it activates,
    /// lifted as it deactivates.
    pub(crate) fn placeable_set_active(&mut self, placeable: u32, active: bool) {
        self.apply_current_walk_patch(placeable, PatchWrite::for_activity(active));
    }

    /// `CCPlaceable::SetLocation` (0x00750B10) after `CCObject::SetLocation`: an active placeable stamps its state's patch
    /// on the grid of the area it is now in.
    pub(crate) fn placeable_entered(&mut self, placeable: u32) {
        if self.get(placeable).is_some_and(|o| o.is_active()) {
            self.apply_current_walk_patch(placeable, PatchWrite::Stamp);
        }
    }

    /// The trap's patch counted on the grid, or the count taken off (`StampTrapPatch` 0x0074E5E0, `UnstampTrapPatch`
    /// 0x0074E640 over `StampPlaceablePatch` 0x00A46E60): the patch of the state it is in now, at its place and facing now,
    /// every cell of the patch's rectangle one more or one less, whatever kind the cell is. Neither the collision mask nor
    /// the health is asked: a trap on a model that never stamps its kinds is counted all the same.
    pub(crate) fn count_trap_patch(&mut self, placeable: u32, write: PatchWrite) {
        let Some(types) = self.walk_grids.types() else { return };
        let Some(o) = self.get(placeable) else { return };
        let Some(p) = o.placeable.as_ref() else { return };
        let Some(patch) = state_patch(types.as_ref(), o.appearance, p.state()) else {
            return;
        };
        let (at, facing, area) = (o.position.xy(), facing_direction(o.facing()), o.area);
        let Some(grid) = self.walk_grids.get_mut(area) else {
            return;
        };
        match write {
            PatchWrite::Stamp => grid.count_patch(&patch, at, facing),
            PatchWrite::Lift => grid.uncount_patch(&patch, at, facing),
        }
        self.walk_grids.changed();
    }

    /// `CCPlaceable::ForScript_SetTrapDetected(detected, force)` (0x0074FBD0): nothing for the flag the trap has unless
    /// forced; else the flag (+0x5EC) stored, then any value but 0 counts the trap's patch and 0 takes the count off. The
    /// glow is drawn from the flag. A flag changed from one value other than 0 to another counts again.
    pub(crate) fn for_script_set_trap_detected(&mut self, placeable: u32, detected: i32, force: bool) {
        let Some(p) = self.get_mut(placeable).and_then(|o| o.placeable.as_mut()) else {
            return;
        };
        if !p.set_trap_detected(detected) && !force {
            return;
        }
        let write = if detected != 0 {
            PatchWrite::Stamp
        } else {
            PatchWrite::Lift
        };
        self.count_trap_patch(placeable, write);
    }

    /// A grid read again for `area`, stamped by the placeables already in it, down the area's list of static objects: each
    /// active one's state patch, as its entry stamped it (0x00750B10), then its trap's flag applied with force
    /// (`CCPlaceable::RestoreState` 0x007500D0, which `CCArea::RestoreStateOnObjects` 0x0067C0D0 runs on every object of the
    /// area as a load ends): a detected trap counted, an undetected one's count taken off.
    pub(crate) fn restore_walk_patches(&mut self, area: u32) {
        let placeables: Vec<u32> = self.area_lists(area).map_or_else(Vec::new, |a| {
            a.statics()
                .iter()
                .copied()
                .filter(|&id| self.get(id).is_some_and(|o| o.kind == ObjectType::Placeable))
                .collect()
        });
        for id in placeables {
            self.placeable_entered(id);
            let detected = self
                .get(id)
                .and_then(|o| o.placeable.as_ref())
                .map_or(0, |p| p.trap_detected());
            self.for_script_set_trap_detected(id, detected, true);
        }
    }
}

impl Functions<'_> {
    /// `CCPlaceable::AddToScene` (0x0074F7A0), its walk grid's part: where the collision mask is still the constructor's
    /// -1 and the model has a physics object, the mask becomes the object's groups mask and the current state's patch is
    /// stamped (0x0074F867), with no test of activity. A placeable whose type has no model keeps -1.
    pub(crate) fn add_to_scene_walk_patch(&mut self, o: u32) {
        let Some(appearance) = self
            .game
            .world
            .get(o)
            .filter(|p| p.placeable.is_some())
            .map(|p| p.appearance)
        else {
            return;
        };
        let Some(mask) = self.game.tables.and_then(|d| d.placeable_groups_mask(appearance)) else {
            return;
        };
        let first = self
            .game
            .world
            .get_mut(o)
            .and_then(|p| p.placeable.as_mut())
            .is_some_and(|p| p.take_collision_mask(mask));
        if first {
            self.game.world.apply_current_walk_patch(o, PatchWrite::Stamp);
        }
    }

    /// `CCPlaceable::SetCurrentHealth` (0x0074E8E0), its walk grid's part: a health below 1 for a type removed when dead
    /// lifts the current state's patch (0x0074E91D), before the health is stored, so a placeable already dead has none to
    /// lift and one alive loses it.
    pub(crate) fn lift_walk_patch_at_death(&mut self, o: u32, health: i32) {
        let Some(appearance) = self
            .game
            .world
            .get(o)
            .filter(|p| p.placeable.is_some())
            .map(|p| p.appearance)
        else {
            return;
        };
        if health < 1 && crate::world::objects::placeable::removed_when_dead(self.game.tables, appearance) {
            self.game.world.apply_current_walk_patch(o, PatchWrite::Lift);
        }
    }
}

/// The patch of `state` among a type's patches: none past them, or for a type with none.
fn state_patch(types: &dyn PlaceableTypes, appearance: i32, state: i32) -> Option<WalkPatch> {
    let patches = types.walk_patches(appearance)?;
    patches.get(patch_index(state)?).cloned()
}

#[cfg(test)]
pub(crate) mod test_types {
    use super::*;

    /// One placeable type for the tests: its patches, a door or not, removed when dead or not.
    #[derive(Default)]
    pub(crate) struct OneType {
        pub patches: Vec<WalkPatch>,
        pub door: bool,
        pub removed_when_dead: bool,
    }

    impl PlaceableTypes for OneType {
        fn walk_patches(&self, _: i32) -> Option<Arc<Vec<WalkPatch>>> {
            (!self.patches.is_empty()).then(|| Arc::new(self.patches.clone()))
        }
        fn removed_when_dead(&self, _: i32) -> bool {
            self.removed_when_dead
        }
        fn is_door(&self, _: i32) -> bool {
            self.door
        }
    }

    /// An area of the module whose walk grid is `grid`, its placeables of `types`.
    pub(crate) fn area_with_grid(
        world: &mut World,
        grid: crate::ai::pathfinding::grid::WalkGrid,
        types: OneType,
    ) -> u32 {
        let module = world.module();
        let area = world.add(ObjectType::Area, "area", "area", module, crate::math::Vec3::ZERO);
        world.set_walk_grid(area, grid, Arc::new(types));
        area
    }
}

#[cfg(test)]
mod tests {
    use super::test_types::{OneType, area_with_grid};
    use super::*;
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::math::{Vec2, Vec3};
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::area_objects::Entry;

    /// The kinds the patches write: a shut door's and an open one's; the level's own open kind under them before any
    /// stamp.
    const SHUT: u8 = 7;
    const OPEN: u8 = 1;
    const LEVEL: u8 = 0;
    /// The states of the tests' type: shut (its patch kind 7) and open (kind 1).
    const SHUT_STATE: i32 = 0;
    const OPEN_STATE: i32 = 1;
    /// A state past the type's two patches.
    const PATCHLESS_STATE: i32 = 2;
    /// Where the placeables stand: over cell (4, 4) of a ten by ten grid of half-metre cells, their patch one cell.
    const AT: Vec3 = Vec3::new(2.0, 2.0, 0.0);
    /// A model's groups mask with Items clear (a tripwire's: Placeables and Nonwalkable) and one with it set (a corpse's).
    const STAMPING_MASK: u32 = 0x8100_0004;
    const ITEMS_MASK: u32 = 0x8100_0005;

    fn patch(kind: u8) -> WalkPatch {
        WalkPatch {
            columns: 1,
            rows: 1,
            cell: 0.5,
            base: Vec2::ZERO,
            padding: 0.25,
            cells: vec![kind],
        }
    }

    /// The tests' placeable type: a shut and an open patch.
    fn shut_and_open(door: bool, removed_when_dead: bool) -> OneType {
        OneType {
            patches: vec![patch(SHUT), patch(OPEN)],
            door,
            removed_when_dead,
        }
    }

    /// A world whose area has an open grid and the tests' placeable type.
    fn area(door: bool, removed_when_dead: bool) -> (World, u32) {
        let mut world = World::default();
        let types = shut_and_open(door, removed_when_dead);
        let area = area_with_grid(&mut world, WalkGrid::test_grid(vec![0u8; 100], 10), types);
        (world, area)
    }

    /// A living placeable of the type in `state`, made in no area.
    fn placeable(world: &mut World, state: i32) -> u32 {
        let id = world.add(ObjectType::Placeable, "p", "p", OBJECT_INVALID, AT);
        let o = world.get_mut(id).unwrap();
        o.appearance = 1;
        o.state.insert("health", 5);
        o.placeable.as_mut().unwrap().load(state);
        id
    }

    /// The cell under the placeables, on the area's grid.
    fn cell(world: &World, area: u32) -> (i32, i32) {
        world
            .walk_grid(area)
            .unwrap()
            .point_cell(AT.xy() + Vec2::new(0.25, 0.25))
    }

    /// The kind of the cell under the placeables.
    fn kind(world: &World, area: u32) -> u8 {
        let (r, c) = cell(world, area);
        world.walk_grid(area).unwrap().kind(r, c)
    }

    /// The placeable counter of the cell under the placeables.
    fn count(world: &World, area: u32) -> u8 {
        let (r, c) = cell(world, area);
        world.walk_grid(area).unwrap().placeable_count(r, c)
    }

    /// The install's answers the calls with tables read: the model's groups mask, and the type removed when dead.
    struct Install {
        mask: Option<u32>,
        removed_when_dead: bool,
    }

    impl crate::world::game::Data for Install {
        fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
            (column == "RemoveWhenDead").then_some(i32::from(self.removed_when_dead))
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn placeable_groups_mask(&self, _: i32) -> Option<u32> {
            self.mask
        }
    }

    /// `CCPlaceable::SetLocation` (0x00750B10): put into an area while active, the state's patch is on the grid when the
    /// call returns, and lifted as it leaves (0x00750A60); an inactive one puts none.
    #[test]
    fn a_door_put_in_its_area_while_active_bars_its_cell_at_once() {
        let (mut world, area) = area(true, false);
        let shut = placeable(&mut world, SHUT_STATE);
        world.add_object(shut, area, Entry::Arrival);
        assert_eq!(kind(&world, area), SHUT);
        world.remove_object(shut);
        assert_eq!(kind(&world, area), OPEN, "lifted as it leaves");
        let asleep = placeable(&mut world, SHUT_STATE);
        world.get_mut(asleep).unwrap().active = false;
        world.add_object(asleep, area, Entry::Arrival);
        assert_eq!(kind(&world, area), OPEN, "an inactive placeable stamps nothing");
    }

    /// `CCPlaceable::RemoveFromArea` (0x00750A60) and `~CCPlaceable` (0x00751160): taken out or destroyed, the current
    /// state's patch is lifted from the grid of the area it was in, whatever state it was put down in.
    #[test]
    fn a_door_destroyed_or_taken_away_leaves_its_cells_open() {
        let (mut world, area) = area(true, false);
        let door = placeable(&mut world, SHUT_STATE);
        world.add_object(door, area, Entry::Arrival);
        assert_eq!(kind(&world, area), SHUT);
        world.destroy(door);
        assert_eq!(kind(&world, area), OPEN, "destroyed: lifted");
        let door = placeable(&mut world, OPEN_STATE);
        world.add_object(door, area, Entry::Arrival);
        world
            .get_mut(door)
            .unwrap()
            .placeable
            .as_mut()
            .unwrap()
            .load(SHUT_STATE);
        world.apply_current_walk_patch(door, PatchWrite::Stamp);
        assert_eq!(kind(&world, area), SHUT);
        world.remove_object(door);
        assert_eq!(kind(&world, area), OPEN, "the state it has now lifted");
    }

    /// `CCPlaceable::SetActive` (0x0074F200): after the object's own activity, a deactivation lifts the current state's
    /// patch and an activation stamps it.
    #[test]
    fn a_door_deactivated_opens_its_cells_and_activated_bars_them_again() {
        let (mut world, area) = area(true, false);
        let door = placeable(&mut world, SHUT_STATE);
        world.add_object(door, area, Entry::Arrival);
        world.set_active(door, false);
        assert_eq!(kind(&world, area), OPEN);
        world.set_active(door, true);
        assert_eq!(kind(&world, area), SHUT);
    }

    /// `ApplyWalkPatch` (0x0074DBA0, the test at 0x0074DBB3): a placeable that is not a door stamps nothing while its mask is
    /// the constructor's -1 (no model in the scene yet), nor with Items (bit 0) in the mask its model gave; a door stamps
    /// whatever its mask.
    #[test]
    fn only_a_door_or_a_model_without_items_shapes_stamps() {
        /// (case, a door, the mask taken, stamps)
        const CASES: &[(&str, bool, Option<u32>, bool)] = &[
            ("no model in the scene yet", false, None, false),
            ("a model with Items shapes", false, Some(ITEMS_MASK), false),
            ("a model with no Items shape", false, Some(STAMPING_MASK), true),
            ("a model with no shapes", false, Some(0), true),
            ("a door with no model in the scene", true, None, true),
            ("a door with Items shapes", true, Some(ITEMS_MASK), true),
        ];
        for &(case, door, mask, stamps) in CASES {
            let (mut world, area) = area(door, false);
            let p = placeable(&mut world, SHUT_STATE);
            if let Some(mask) = mask {
                world
                    .get_mut(p)
                    .unwrap()
                    .placeable
                    .as_mut()
                    .unwrap()
                    .take_collision_mask(mask);
            }
            world.add_object(p, area, Entry::Arrival);
            assert_eq!(kind(&world, area) == SHUT, stamps, "{case}");
        }
    }

    /// `AddToScene` (0x0074F7A0) through `OnModelReady` (0x00751FB0): the first entry of the model takes its groups mask and
    /// stamps the current state's patch; a later entry keeps the first mask; a placeable whose type has no model takes
    /// none and never stamps.
    #[test]
    fn a_models_entry_to_the_scene_stamps_a_placeable_that_is_no_door() {
        let (mut world, area) = area(false, false);
        let p = placeable(&mut world, SHUT_STATE);
        world.add_object(p, area, Entry::Arrival);
        assert_eq!(kind(&world, area), LEVEL, "no model in the scene: nothing");
        let modelled = Install {
            mask: Some(STAMPING_MASK),
            removed_when_dead: false,
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&modelled);
        f.on_model_ready(p, false);
        assert_eq!(kind(&world, area), SHUT);
        let other = Install {
            mask: Some(ITEMS_MASK),
            removed_when_dead: false,
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&other);
        f.on_model_ready(p, false);
        assert_eq!(
            world.get(p).unwrap().placeable.as_ref().unwrap().collision_mask(),
            Some(STAMPING_MASK),
            "the first mask kept"
        );
        let (mut world, area) = self::area(false, false);
        let bare = placeable(&mut world, SHUT_STATE);
        world.add_object(bare, area, Entry::Arrival);
        let no_model = Install {
            mask: None,
            removed_when_dead: false,
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&no_model);
        f.on_model_ready(bare, false);
        assert_eq!(kind(&world, area), LEVEL, "no model: never stamped");
        assert_eq!(
            world.get(bare).unwrap().placeable.as_ref().unwrap().collision_mask(),
            None
        );
    }

    /// `ApplyWalkPatch` (0x0074DBC3) and `SetCurrentHealth` (0x0074E8E0): a placeable of a type removed when dead loses its
    /// patch as its health is set below 1, and stamps none while dead; one of a type that stays keeps it.
    #[test]
    fn a_door_of_a_type_removed_when_dead_opens_as_it_dies() {
        for removed_when_dead in [true, false] {
            let (mut world, area) = area(true, removed_when_dead);
            let door = placeable(&mut world, SHUT_STATE);
            world.add_object(door, area, Entry::Arrival);
            let install = Install {
                mask: None,
                removed_when_dead,
            };
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&install);
            f.set_placeable_current_health(door, 0);
            assert_eq!(
                kind(&world, area) == SHUT,
                !removed_when_dead,
                "removed when dead: {removed_when_dead}"
            );
            world.set_active(door, false);
            world.set_active(door, true);
            assert_eq!(kind(&world, area) == SHUT, !removed_when_dead, "dead, activated again");
        }
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0): a change of the flag counts the trap's current patch where it stands (any
    /// value but 0) or takes the count off (0); the same flag again does nothing unless forced; another value other than 0
    /// counts again; a state with no patch keeps the flag and counts nothing.
    #[test]
    fn a_trap_detected_counts_its_cells_and_undetected_takes_the_count_off() {
        let (mut world, area) = area(false, false);
        let trap = placeable(&mut world, SHUT_STATE);
        world.add_object(trap, area, Entry::Arrival);
        world.for_script_set_trap_detected(trap, 1, false);
        assert_eq!(count(&world, area), 1, "counted, though its kinds never stamp");
        world.for_script_set_trap_detected(trap, 1, false);
        assert_eq!(count(&world, area), 1, "unchanged: nothing");
        world.for_script_set_trap_detected(trap, 3, false);
        assert_eq!(count(&world, area), 2, "another value counts again");
        world.for_script_set_trap_detected(trap, 3, true);
        assert_eq!(count(&world, area), 3, "forced");
        world.for_script_set_trap_detected(trap, 0, false);
        assert_eq!(count(&world, area), 2, "undetected: one off");
        world
            .get_mut(trap)
            .unwrap()
            .placeable
            .as_mut()
            .unwrap()
            .load(PATCHLESS_STATE);
        world.for_script_set_trap_detected(trap, 1, false);
        assert_eq!(count(&world, area), 2, "a state with no patch counts nothing");
        assert_eq!(world.get(trap).unwrap().placeable.as_ref().unwrap().trap_detected(), 1);
    }

    /// `AddAreaGrid` (0x00A48E30) of a grid read again, with `RestoreState` (0x007500D0): the active placeables already in
    /// the area stamp their patches and a detected trap is counted; an inactive one stamps nothing.
    #[test]
    fn a_grid_read_again_is_stamped_by_the_areas_placeables() {
        let (mut world, area) = area(true, false);
        let door = placeable(&mut world, SHUT_STATE);
        world.add_object(door, area, Entry::Arrival);
        world.for_script_set_trap_detected(door, 1, false);
        let read_again = |world: &mut World| {
            world.set_walk_grid(
                area,
                WalkGrid::test_grid(vec![0u8; 100], 10),
                Arc::new(shut_and_open(true, false)),
            );
        };
        read_again(&mut world);
        assert_eq!((kind(&world, area), count(&world, area)), (SHUT, 1));
        world.set_active(door, false);
        read_again(&mut world);
        assert_eq!(kind(&world, area), LEVEL, "inactive: the level's own kind");
    }
}
