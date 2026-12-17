use super::AreaRooms;
use crate::world::objects::placeable::Placeable;

/// A door of the area: the pair of rooms it stands between, and whether it blocks sight now.
pub struct Door {
    pub pair: (i32, i32),
    pub blocks: bool,
}

/// The pair of rooms a placeable is registered as a door between, if it is one (`CCPlaceable::SetLocation`
/// 0x00750B10 into `CCArea::RegisterDoorBetweenRooms`, 0x0068C190): RoomIDs (+0x6A8, +0x6AC; -1 where unset) that
/// are not both -1 and not equal (0x00750C19: one of them may be -1), and a state of the controller with BlockVis
/// (DAOLib dev/COMBAT.md), found by the walk over all the table's states (0x00750BE5 `index < [table + 0x20]`), the
/// lower room first. `blocks_in(appearance, state)` is that state's BlockVis, none past the table's last state or for an
/// appearance with no table; appearance 0 is a row like another (`CCPlaceable::ReadFields` 0x00750370 acquires the
/// controller of the row the word names, whatever it is).
/// Whether the door blocks is asked live ([`crate::world::objects::door::door_blocks`]).
pub fn door_of(
    placeable: Option<&Placeable>,
    model: &crate::world::state::object::model_state::ModelState,
    mut blocks_in: impl FnMut(i32, i32) -> Option<bool>,
) -> Option<(i32, i32)> {
    let a = placeable.map_or(-1, |h| h.rooms.room_1);
    let b = placeable.map_or(-1, |h| h.rooms.room_2);
    if (a == -1 && b == -1) || a == b {
        return None;
    }
    let mut registered = false;
    for s in 0.. {
        match blocks_in(model.appearance, s) {
            Some(true) => {
                registered = true;
                break;
            }
            Some(false) => {}
            None => break,
        }
    }
    registered.then_some((a.min(b), a.max(b)))
}

/// Whether the doors registered between rooms `a` and `b` all block (0x00686A70's step: taken when no door is
/// registered for the pair, or when any registered door does not block). The doors between the pair are
/// `CCArea::GetDoorsBetweenRooms` (0x00685100, called at 0x00686B48): keyed on the lower room then the higher, so
/// either order asks the same, and an id that names no placeable now is left out, here by `doors` holding the
/// placeables there are.
pub fn pair_blocked(doors: &[Door], a: i32, b: i32) -> bool {
    let pair = (a.min(b), a.max(b));
    let mut between = doors.iter().filter(|d| d.pair == pair).peekable();
    between.peek().is_some() && between.all(|d| d.blocks)
}

/// Replaces the output with the area's live doors, reusing its storage. The callback returns
/// the blocking state for an existing door object, or `None` for a missing object.
pub fn collect_doors(rooms: Option<&AreaRooms>, out: &mut Vec<Door>, mut blocks: impl FnMut(u32) -> Option<bool>) {
    out.clear();
    if let Some(rooms) = rooms {
        out.reserve(rooms.door_count());
        out.extend(
            rooms
                .registered_doors()
                .filter_map(|(pair, id)| blocks(id).map(|blocks| Door { pair, blocks })),
        );
    }
}
