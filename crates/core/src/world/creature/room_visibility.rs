//! `CCCreature::SetShownInRoom` and the cutscene's suspend and resume.

use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;

/// `CCCreature::GetShownInRoom` (0x006A0E70, vtable +0x138; the safe-location discs ask it; `GETISVISIBLE` does not, it
/// reads the byte +0x23C itself): the object's room flag (`CCObject::GetShownInRoom`, +0x23C,
/// [`refresh_shown_in_room`]) and, besides, either it is in the party (+0x4F8) or its stealth word (+0x7F0) is 0: a
/// stealthed creature outside the party is not shown even in a room in view.
pub fn shown_in_room(world: &crate::world::World, creature: u32) -> bool {
    world.model_state(creature).is_some_and(|m| m.shown_in_room)
        && world.get(creature).is_some_and(|_| {
            crate::game::party::membership::in_party(world, creature)
                || world.creature(creature).is_none_or(|c| c.concealment.stealth_mode == 0)
        })
}

/// Whether an object's room lets its model be drawn:
/// - A creature by its shown-in-room flag as `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) reads it, through the
///   creature's `GetShownInRoom` (vtable +0x138, CALL at 0x0069A7CF, [`shown_in_room`]: the room's darkness below 0.7,
///   and a stealthed creature outside the party not shown). The function sets (slot +0x9C, 0x0069A8B5) or clears (slot
///   +0xA0, 0x0069A8E5) flag 1 on every graphics object the creature lists (`CCCreature::AppendModelObjects`
///   0x006B7330, vtable +0x1BC, CALL at 0x0069A7F5: its model and its two wielded weapons) and on each of its effects'
///   ([`holder_emits`]). With the flag cleared the object's nodes leave the visibility query (DAOLib dev/COLLISION.md,
///   "Show"), so the creature is not drawn in a room seen before or never seen. Its scripts and AI run on.
/// - A placeable by its flag (+0x23C) as its update makes it from its rooms' state (`CCPlaceable::AIUpdate` 0x0074D8C0,
///   [`crate::world::objects::placeables::placeable_ai_update`]) and `CCPlaceable::SetShownInRoom` (0x0074BDC0) applies
///   it: drawn in a room in view or seen before.
/// - Any other object by its room (`rooms.hidden`, the app's world/rooms.rs): not drawn in a room the party has never
///   seen.
pub fn shown_in_its_room(
    world: &crate::world::World,
    rooms: &crate::world::rooms::RoomVisibility,
    object: u32,
) -> bool {
    match world.get(object).map(|o| o.kind) {
        Some(ObjectType::Creature) => shown_in_room(world, object),
        Some(ObjectType::Placeable) => world.model_state(object).is_some_and(|o| o.shown_in_room),
        _ => !rooms.hidden.contains(&object),
    }
}

/// The emit bit of the effects on `holder`, tested before the spawn count (0x005530DC; DAOLib EFFECTS.md, "The emit
/// bit"): what `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) puts on each effect of the object
/// (`VfxManager::CollectEffectsOfObject` 0x0079E4C0, CALL at 0x0069A81C), set (slot +0x9C) or cleared (slot +0xA0) by
/// its `GetShownInRoom` (vtable +0x138, CALL at 0x0069A7CF). For a creature that is [`shown_in_room`]: the client
/// update makes it from the room's darkness (`RefreshIsInParty` 0x006BD4D0, below 0.7), so a creature's effects stop
/// their births in a room seen before or never seen, and a stealthed creature's outside the party; a cut sets it on its
/// own (`SuspendForCutscene` 0x0067C980: off for the party, on for the rest, then on for each object the cut binds;
/// `ResumeAfterCutscene` 0x0067CAD0 on for all). What is alive goes on ageing. A placeable's is its flag (+0x23C) as
/// its update makes it from its rooms' state (`CCPlaceable::AIUpdate` 0x0074D8C0 through slot +0x134, 0x0074BDC0,
/// [`crate::world::objects::placeables::placeable_ai_update`]): its effects emit in a room in view or seen before. Not
/// ported: any other object's flag, which the world does not keep, so the effects of one emit always.
pub fn holder_emits(world: &crate::world::World, holder: Option<u32>) -> bool {
    match holder.and_then(|h| world.get(h).map(|o| (h, o))) {
        Some((h, o)) if o.kind == ObjectType::Creature => shown_in_room(world, h),
        Some((h, o)) if o.kind == ObjectType::Placeable => world.model_state(h).is_some_and(|m| m.shown_in_room),
        _ => true,
    }
}

/// `CCCreature::SetShownInRoom` (0x006A0EA0, vtable +0x134): the flag (+0x23C) is written when it changes
/// (`CCObject::SetShownInRoom` 0x0069B640, which applies it to the effect visuals' emit bit, `ApplyShownInRoomFlag`
/// 0x0069A7A0), and a creature turned on stores the throttle's wake-up value (+0xD00, 0x00AE2E00 = -1.0, at 0x006A0EC0:
/// [`crate::game::creature_throttle::store`], which the host's gate takes in). Answers whether it was turned on.
///
/// The same slot of a placeable is `CCPlaceable::SetShownInRoom` (0x0074BDC0): the byte is written (0x0074BDC4) and
/// applied (`ApplyShownInRoomFlag`, CALL at 0x0074BDCA) with no test of the old value, which ends as the guarded write
/// does, the apply only setting or clearing flags; it stores no wake-up value, so nothing but a creature answers turned
/// on (the other kinds' slot is `CCObject::SetShownInRoom` itself, which stores none either). The apply of a
/// placeable's byte is read where it is drawn and emits ([`shown_in_its_room`], [`holder_emits`]). Its update makes
/// that byte again every frame from the placeable's rooms (`CCPlaceable::AIUpdate` 0x0074D8C0, its calls of this slot
/// at 0x0074D9F7 and 0x0074DA10, [`crate::world::objects::placeables::placeable_ai_update`]), over what a cut wrote.
pub fn set_shown_in_room(world: &mut crate::world::World, creature: u32, shown: bool) -> bool {
    let is_creature = world.get(creature).is_some_and(|o| o.kind == ObjectType::Creature);
    let changed = world
        .model_state_mut(creature)
        .is_some_and(|model| set_model_shown_in_room(model, shown));
    let turned_on = changed && shown && is_creature;
    if turned_on {
        crate::game::creature_throttle::store(world, creature, true); // 0x006A0EC0
    }
    turned_on
}

pub(crate) fn set_model_shown_in_room(model: &mut ModelState, shown: bool) -> bool {
    std::mem::replace(&mut model.shown_in_room, shown) != shown
}

/// The client update's own call of it (`CCCreature::RefreshIsInParty` 0x006BD4D0, 0x006BD591-0x006BD5D0, after the
/// corpse decay): a creature whose +0x23D is set has the flag made again, on when it has a room (+0x41C,
/// `CCObject::SetRoom` 0x00695D10) whose darkness (`CRoom::GetDarknessLevel` 0x005D33E0, the room's vtable +0x6C) is
/// below 0.7 (0x00B58750, [`world::rooms::DARK_SEEN_BEFORE`](crate::world::rooms::DARK_SEEN_BEFORE)): a room in view,
/// or one fading in. A room seen before is dimmed to exactly 0.7 and so is not, and one never seen is at 1.0: what
/// stands in them is not shown. `darkness` is the room's now, none for a creature with no room. Answers whether it was
/// turned on (see [`set_shown_in_room`]).
pub fn refresh_shown_in_room(world: &mut crate::world::World, creature: u32, darkness: Option<f32>) -> bool {
    if !world.model_state(creature).is_some_and(|o| o.shown_automatic) {
        return false;
    }
    set_shown_in_room(
        world,
        creature,
        darkness.is_some_and(|d| d < crate::world::rooms::DARK_SEEN_BEFORE),
    )
}

/// `CCArea::SuspendForCutscene` (0x0067C980, `CutscenePlayer::Update` 0x007E3F76 with 1, once the cut's actors are
/// bound), the part over the area's object list (+0x694, [`crate::world::World`]'s objects of `area`): a party member's
/// flag is turned off (slot 0x134, [`set_shown_in_room`]) and its +0x23D cleared, so the creature update stops making
/// it from its room; every other object takes `emit` (the cut player passes 1). The rooms, the area's update and +0x608
/// are the host's (world/rooms.rs). A creature turned on stores its throttle's wake-up value ([`set_shown_in_room`]).
pub fn suspend_for_cutscene(world: &mut crate::world::World, area: u32, emit: bool) {
    let ecs = world.ecs_mut();
    let mut query = ecs.query::<(&ObjectId, &Object, &Place)>();
    let mut ids: Vec<_> = query
        .iter(ecs)
        .filter(|(_, object, place)| object.kind.is_object() && place.area == area)
        .map(|(id, _, _)| id.0)
        .collect();
    ids.sort_unstable();
    for id in ids {
        let party = crate::game::party::membership::in_party(world, id);
        set_shown_in_room(world, id, if party { false } else { emit });
        if party && let Some(m) = world.model_state_mut(id) {
            m.shown_automatic = false;
        }
    }
}

/// `CCArea::ResumeAfterCutscene` (0x0067CAD0, `CutscenePlayer` teardown 0x007E1784), the part over the area's object
/// list: every object is shown and takes its automatic showing back (+0x23D set), so the creature update makes the flag
/// from its room again. A creature turned on stores its throttle's wake-up value, as in [`suspend_for_cutscene`].
pub fn resume_after_cutscene(world: &mut crate::world::World, area: u32) {
    let ecs = world.ecs_mut();
    let mut query = ecs.query::<(&ObjectId, &Object, &Place)>();
    let mut ids: Vec<_> = query
        .iter(ecs)
        .filter(|(_, object, place)| object.kind.is_object() && place.area == area)
        .map(|(id, _, _)| id.0)
        .collect();
    ids.sort_unstable();
    for id in ids {
        set_shown_in_room(world, id, true);
        if let Some(m) = world.model_state_mut(id) {
            m.shown_automatic = true;
        }
    }
}
