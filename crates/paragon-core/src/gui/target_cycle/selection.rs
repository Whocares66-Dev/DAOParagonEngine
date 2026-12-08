use crate::world::World;
use crate::world::state::object::Object;

/// `GameModeExplore::GetTargetingStartObjectId` (0x0070C7D0): the object a targeting mode starts from. The pending
/// target (`+0xBC`) if its object is there (`GetObjectById`, 0x0070C7DE), its slot 0x19C answers true (`can_glow`,
/// which the host answers by the object's kind) and it is not dead (`CCObject::ForScript_IsDead` 0x00695300,
/// [`crate::world::World::is_dead`]); else the selected target (`g_selectedTarget`), as it stands, whether its object
/// is there or not (0x0070C80D .. 0x0070C815); else the controlled creature where its object is there
/// (`GetControlledCreature` 0x00694990); else none (-1).
pub fn get_targeting_start_object_id(
    world: &World,
    pending: Option<u32>,
    selected: Option<u32>,
    can_glow: impl FnOnce(u32, &Object) -> bool,
) -> Option<u32> {
    let live_pending = pending.filter(|&id| world.get(id).is_some_and(|o| can_glow(id, o)) && !world.is_dead(id));
    live_pending.or(selected).or_else(|| {
        let controlled = crate::game::party::selection::controlled(world.party_state());
        world.get(controlled).map(|_| controlled)
    })
}

/// The text `SelectTarget` (0x0070D030) puts after an object's name in the line it sends the console
/// (`std::operator+(name, L" targeted")` at 0x0070D0D6, the string at 0x00B166D4).
pub(super) const TARGETED: &str = " targeted";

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
    world: &World,
    selected: &mut Option<u32>,
    id: Option<u32>,
    name: impl FnOnce(&Object) -> String,
) -> Option<Option<String>> {
    if *selected == id {
        return None;
    }
    *selected = id;
    Some(id.and_then(|id| world.get(id)).map(|o| {
        let mut line = name(o);
        line.push_str(TARGETED);
        line
    }))
}
