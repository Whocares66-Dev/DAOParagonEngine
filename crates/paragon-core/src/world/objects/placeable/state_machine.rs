//! Placeable state-table rows (`PlaceableStateTable`) and model animation asks (`Look`).

/// What a state change asks of the placeable's model (`ForScript_SetPlaceableState` 0x0074F9D0, the play calls at
/// 0x0074FA3E and 0x0074FA9E): the transition \[from\]\[to\] then the idle \[to\]\[to\], or the idle alone at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// A script's change: the transition from the state left, then the new state's idle (`SetNextAnimation`).
    Transition { from: i32, to: i32 },
    /// An at-once change: the state's idle, no transition.
    Idle { state: i32 },
}

/// One row of a placeable's state table (the table's row, 0x14 bytes): its two actions, each with the state its success
/// leads to and the state with the variation, and whether the state blocks sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateRow {
    actions: [RowAction; 2],
    blocks_sight: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RowAction {
    action: u16,
    result: u16,
    variation_result: u16,
}

/// The "no result" of a row (0xFFFF, `PlaceableStateTable::GetActionResult` 0x00A3BB16): a table's -1 read as its 16
/// bits.
const NO_RESULT: u16 = 0xFFFF;

impl StateRow {
    /// The row from its cells as the host reads them ([`crate::world::game::Data::placeable_state`]: Action0, Success0,
    /// Success0a, Action1, Success1, Success1a, BlockVis), each action word kept as the table's 16 bits.
    pub fn from_cells([a0, s0, s0a, a1, s1, s1a, block_vis]: [i32; 7]) -> Self {
        let action = |action: i32, result: i32, variation_result: i32| RowAction {
            action: action as u16,
            result: result as u16,
            variation_result: variation_result as u16,
        };
        Self {
            actions: [action(a0, s0, s0a), action(a1, s1, s1a)],
            blocks_sight: block_vis != 0,
        }
    }

    /// The action of index 0 or 1 (`PlaceableStateTable::GetAction` 0x00A3BAE0).
    pub fn action(&self, index: usize) -> i32 {
        i32::from(self.actions[index].action)
    }

    /// Whether the state offers any action: one that offers none leaves the placeable not interactive (0x0074FB8A).
    pub fn offers_an_action(&self) -> bool {
        self.actions.iter().any(|a| a.action != 0)
    }

    /// Whether the state blocks sight (BlockVis): a door between rooms cuts their sight in it (`DoorBlocks`
    /// 0x0074BCC0).
    pub fn blocks_sight(&self) -> bool {
        self.blocks_sight
    }

    /// The state the success of `action` leads to (`PlaceableStateTable::GetActionResult` 0x00A3BB10): the first of the
    /// two actions equal to it (an action of 0, negative or past 16 bits matches none), its result or its variation's;
    /// none for no match or a result of 0xFFFF.
    pub fn result_of(&self, action: i32, variation: bool) -> Option<i32> {
        let entry = self
            .actions
            .iter()
            .find(|a| action != 0 && u32::from(a.action) == action as u32)?;
        let result = if variation {
            entry.variation_result
        } else {
            entry.result
        };
        (result != NO_RESULT).then_some(i32::from(result))
    }
}
