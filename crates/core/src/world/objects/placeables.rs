//! A placeable's state controller: its row for a state, the state set, and a dead placeable removed by its type.

use super::{PLACEABLE_STATE, PLACEABLE_STATE_BEFORE};
use crate::vm::functions::Functions;
use crate::world::ObjectType;

impl Functions<'_> {
    /// An object's state by key, or its default.
    /// A placeable's state controller row for a state (its current one by default): none where
    /// the data tables or its appearance's controller are not at hand.
    pub(super) fn placeable_row(&self, o: u32, state: Option<i32>) -> Option<[i32; 7]> {
        let p = self.world.get(o)?;
        let state = state.unwrap_or_else(|| p.state.get(PLACEABLE_STATE).copied().unwrap_or(0));
        self.data?.placeable_state(p.appearance, state)
    }

    /// SetPlaceableState (0x0074F9D0, lib-agent-2's reading): the state stored, the one it left kept
    /// for the host (which plays the controller's transition [old][new], then the idle [new][new],
    /// and swaps the walk-grid patch); a state that offers no action makes the placeable not
    /// interactive (SetObjectInteractive(0), 0x0069BA70: still drawn, no longer usable), as a dead
    /// door is. A dead placeable (health below 1) whose type is removed when dead goes (#296):
    /// [`remove_when_dead_due`].
    pub(crate) fn set_placeable_state(&mut self, o: u32, state: i32) {
        let row = self.placeable_row(o, Some(state));
        let removed = remove_when_dead_due(self.world, self.data, o);
        let Some(p) = self.world.get_mut(o) else { return };
        let old = p.state.insert(PLACEABLE_STATE, state).unwrap_or(0);
        p.state.insert(PLACEABLE_STATE_BEFORE, old);
        if row.is_some_and(|r| r[0] == 0 && r[3] == 0) {
            p.state.insert("interactive", 0);
        }
        if let Some(at) = removed
            && p.destroy_at.is_none()
        {
            p.destroy_at = Some(at);
        }
    }

    pub(super) fn state_of(&self, o: u32, key: &str, default: i32) -> i32 {
        self.world
            .get(o)
            .and_then(|o| o.state.get(key))
            .copied()
            .unwrap_or(default)
    }
}

/// `placeable_types.RemoveWhenDead` (hash 0x1DEAA1EA, read by `CCPlaceable` 0x0074D1B0, ID 17872) for a placeable's
/// appearance: such a type is destroyed once it is dead.
pub(crate) fn removed_when_dead(data: Option<&dyn crate::world::game::Data>, appearance: i32) -> bool {
    data.and_then(|d| d.m2da_int(93, "RemoveWhenDead", appearance, ""))
        .unwrap_or(0)
        != 0
}

/// When a placeable whose state is being set goes, if it does (#296; DAOLib dev/PLACEABLES.md, "A dead placeable is
/// removed only by its type"): `SetPlaceableState` (`CCPlaceable::ForScript_SetPlaceableState` 0x0074F9D0) on a
/// placeable with health (+0x66C) below 1 and a type removed when dead (0x0074D1B0) destroys it (slot +0x198,
/// `CCObject::ForScript_DestroyObject` 0x00696A60): at once with its instant flag (0x0074FAB2), else through slot 52
/// (0x0074D200, ID 17873), which fades it (0x00695C00(0)) and destroys it 3000 ms on. The script command passes no flag,
/// so 3 s. INFERRED (#169): slot 52 is taken as running at the state's set; when the engine calls it (the transition's
/// end) is not read.
pub(crate) fn remove_when_dead_due(
    world: &crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    o: u32,
) -> Option<f64> {
    let p = world.get(o).filter(|p| p.kind == ObjectType::Placeable)?;
    (crate::world::properties::health_of(world, o) < 1 && removed_when_dead(data, p.appearance))
        .then_some(world.now + 3.0)
}
