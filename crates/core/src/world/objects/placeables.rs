//! A placeable's state controller: its row for a state, the state set, and a dead placeable removed by its type.

use super::{PLACEABLE_STATE, PLACEABLE_STATE_BEFORE};
use crate::vm::functions::Functions;
use crate::world::ObjectType;

impl Functions<'_> {
    /// An object's state by key, or its default.
    /// A placeable's state controller row for a state (its current one by default): none where
    /// the data tables or its appearance's controller are not at hand.
    pub(super) fn placeable_row(&self, o: u32, state: Option<i32>) -> Option<[i32; 7]> {
        row_of(self.world, self.data, o, state)
    }

    /// SetPlaceableState (0x0074F9D0, lib-agent-2's reading): the state stored, the one it left kept
    /// for the host (which plays the controller's transition [old][new], then the idle [new][new],
    /// and swaps the walk-grid patch); a state that offers no action makes the placeable not
    /// interactive (SetObjectInteractive(0), 0x0069BA70: still drawn, no longer usable), as a dead
    /// door is. A dead placeable whose type is removed when dead goes (#296) when its animation ends:
    /// [`placeable_animation_done`].
    pub(crate) fn set_placeable_state(&mut self, o: u32, state: i32) {
        let row = self.placeable_row(o, Some(state));
        let Some(p) = self.world.get_mut(o) else { return };
        let old = p.state.insert(PLACEABLE_STATE, state).unwrap_or(0);
        p.state.insert(PLACEABLE_STATE_BEFORE, old);
        if row.is_some_and(|r| r[0] == 0 && r[3] == 0) {
            p.state.insert("interactive", 0);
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

fn row_of(
    world: &crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    o: u32,
    state: Option<i32>,
) -> Option<[i32; 7]> {
    let p = world.get(o)?;
    let state = state.unwrap_or_else(|| p.state.get(PLACEABLE_STATE).copied().unwrap_or(0));
    data?.placeable_state(p.appearance, state)
}

/// `CCPlaceable::GetAction` (vtable +0x100, 0x0074C720, ID 17858): the action its current state offers, `index` 0 the row's
/// Action0 and 1 its Action1 (`PlaceableStateTable::GetAction` 0x00A3BAE0), 0 with no state controller. The exe also answers
/// 0 for an Action1 of 4 while a byte at +0x2C4 is set (what sets it is not read: INFERRED, never set here), which
/// concerns only index 1.
pub(crate) fn placeable_action(
    world: &crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    o: u32,
    index: usize,
) -> i32 {
    row_of(world, data, o, None).map_or(0, |r| r[index * 3])
}

/// `placeable_types.RemoveWhenDead` (hash 0x1DEAA1EA, read by `CCPlaceable` 0x0074D1B0, ID 17872) for a placeable's
/// appearance: such a type is destroyed once it is dead.
pub(crate) fn removed_when_dead(data: Option<&dyn crate::world::game::Data>, appearance: i32) -> bool {
    data.and_then(|d| d.m2da_int(93, "RemoveWhenDead", appearance, ""))
        .unwrap_or(0)
        != 0
}

/// When a dead placeable of a type removed when dead goes (#296; DAOLib dev/PLACEABLES.md, "A dead placeable is removed only by
/// its type"): `CCPlaceable::OnAnimEventAnimationDone` (vtable slot 51, 0x0074D200, ID 17873), the handler of the end of
/// the placeable's animation, clears its transition byte (+0x6CC) and, with its health (+0x66C) at or below 0 and a type
/// that is removed when dead (0x0074D1B0), fades it (`SetVisibilityTarget(0)`, the host's) and destroys it 3000 ms on
/// (slot +0x198, `CCObject::ForScript_DestroyObject` 0x00696A60). So the 3 s run from the end of the state's transition
/// animation (a door's closing, a chest's opening), not from `SetPlaceableState` (0x0074F9D0), whose only own destroy is its
/// instant flag's (0x0074FAB2), which no script command passes. The host calls this where the placeable's animation
/// ends; the destroy then comes due as any other (`destroy_at`).
pub fn placeable_animation_done(world: &mut crate::world::World, data: Option<&dyn crate::world::game::Data>, o: u32) {
    let Some(p) = world.get(o).filter(|p| p.kind == ObjectType::Placeable) else {
        return;
    };
    if p.destroy_at.is_none()
        && crate::world::properties::health_of(world, o) <= 0
        && removed_when_dead(data, p.appearance)
    {
        let at = world.now + 3.0;
        if let Some(p) = world.get_mut(o) {
            p.destroy_at = Some(at);
        }
    }
}
