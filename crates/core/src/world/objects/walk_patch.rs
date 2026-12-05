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
    o.placeable.as_ref().map(|h| h.durability.health).unwrap_or(0) < 1
}

impl World {
    /// `CCPlaceable::ApplyWalkPatch(state, lift)` (0x0074DBA0): the patch of `state` written on the grid of the placeable's
    /// area at its place (+0x120) and facing (+0x130), the patch's kinds on the open cells or the shut ones opened
    /// (`Pathfinding::World::StampPatch` 0x00A46CC0). Nothing for a state past the type's patches or one with none, for a
    /// placeable that is not a door whose collision mask has bit 0 set (so none before its model is in the scene), for a
    /// dead placeable of a type removed when dead, or in an area with no grid. A placeable still waiting to enter its area
    /// ([`World::is_waiting`]: a save's load writes its health before that) is in an area with no grid as `StampPatch`
    /// finds it: the grid is found by the object's area id (`AreaGridMap::Find` at its head), which is not yet set.
    pub(crate) fn apply_walk_patch(&mut self, placeable: u32, state: i32, write: PatchWrite) {
        let Some(types) = self.walk_grids.types() else { return };
        if self.is_waiting(placeable) {
            return;
        }
        let (Some(o), Some(place), Some(model)) =
            (self.get(placeable), self.place(placeable), self.model_state(placeable))
        else {
            return;
        };
        let Some(p) = o.placeable.as_ref() else { return };
        if !types.is_door(model.appearance) && !mask_lets_stamp(p.collision_mask()) {
            return;
        }
        if dead(o) && types.removed_when_dead(model.appearance) {
            return;
        }
        let Some(patch) = state_patch(types.as_ref(), model.appearance, state) else {
            return;
        };
        let (at, facing, area) = (place.position.xy(), facing_direction(place.facing()), place.area);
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
        if self.activity(placeable).is_some_and(|o| o.is_active()) {
            self.apply_current_walk_patch(placeable, PatchWrite::Stamp);
        }
    }

    /// The trap's patch counted on the grid, or the count taken off (`StampTrapPatch` 0x0074E5E0, `UnstampTrapPatch`
    /// 0x0074E640 over `StampPlaceablePatch` 0x00A46E60): the patch of the state it is in now, at its place and facing now,
    /// every cell of the patch's rectangle one more or one less, whatever kind the cell is. Neither the collision mask nor
    /// the health is asked: a trap on a model that never stamps its kinds is counted all the same.
    pub(crate) fn count_trap_patch(&mut self, placeable: u32, write: PatchWrite) {
        let Some(types) = self.walk_grids.types() else { return };
        let (Some(o), Some(place), Some(model)) =
            (self.get(placeable), self.place(placeable), self.model_state(placeable))
        else {
            return;
        };
        let Some(p) = o.placeable.as_ref() else { return };
        let Some(patch) = state_patch(types.as_ref(), model.appearance, p.state()) else {
            return;
        };
        let (at, facing, area) = (place.position.xy(), facing_direction(place.facing()), place.area);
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
            .and(self.game.world.model_state(o))
            .map(|m| m.appearance)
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
            .and(self.game.world.model_state(o))
            .map(|m| m.appearance)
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
