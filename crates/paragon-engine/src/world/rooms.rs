//! Room visibility (issue #108): the game draws a room the party has never seen black with nothing in it, a room
//! seen before dimmed, and a room in view normally. lib-agent-2's reading of the exe (%TEMP%
//! lib-agent-2-rooms-test.md, -rooms-show.md, -rooms-dark.md; DAOLib dev/COMBAT.md for the door test):
//!
//! - **When it runs** (the area update, 0x0068AF30): `RoomsSeen` (0x006886F0) when the ordered list of the rooms the
//!   party's members stand in changes, or when the area's flag +0x608 is set: at every area load, when a door is
//!   registered, by SetPlaceableState on a placeable with RoomIDs. Core's area keeps the flag, the list and the rooms
//!   ever seen, and sets the flag at those writes (`paragon_core::world::rooms::AreaRooms`); [`update_rooms`] hands it
//!   the party's rooms each frame (`World::update_area_rooms`).
//! - **Which rooms are in view**: the party's rooms, and each room N in a party room P's `sees` (the .rml's
//!   EnvRoomVisibilityList) that passes the test 0x00687EC0 ([`room_test`]): N with an empty `connects` (3099) passes
//!   when P sees it, doors ignored; otherwise a depth-first walk over `connects` from P must reach N through rooms P
//!   sees (0x00686A70, `walk`), a step passing when no door is registered for the pair or any registered door does
//!   not block sight (0x0074BCC0: the door active and its state's BlockVis, the sixth cell of the state controller's
//!   row, not 0). No distance, camera or room flag.
//! - **The rooms ever seen** (area +0x460, a save's SavegameAreaRoomsViewed 16018, core's `World::rooms_ever_seen`)
//!   take each room in view, none leave them; the area keeps them while another is shown, and a save writes and
//!   restores them. A room is in view (1), seen before (2: in the list, not in view) or never seen (0).
//! - **The look** (SetSeen 0x005D2210, Show 0x005D2360): a room's darkness d fades to 1.0 never seen, 0.7 seen before,
//!   0.0 in view, over 0.7 s, at once while loading (game mode 9). It is the room's scene objects' mml_vTintColor
//!   (0, 0, 0, d): the Ch1 and Static shaders give lit x (1 - d) (their tint maths, dao_static.wesl and
//!   dao_character.wesl, already ported). A room fully dark (1.0, a never-seen room once its fade ends) is not drawn at
//!   all (`CRoom::UpdateDarkness` 0x005D2DF0: Show(darkness != 1), `paragon_core::world::rooms::room_shown`).
//! - **Creatures** are drawn, and their effects emit, by their shown-in-room flag (+0x23C): the creature's update makes
//!   it on while its room's darkness is below 0.7 (`RefreshIsInParty` 0x006BD4D0,
//!   `paragon_core::world::creature::room_visibility::refresh_shown_in_room`), and `CCObject::ApplyShownInRoomFlag`
//!   (0x0069A7A0) gives it, through `GetShownInRoom` (vtable +0x138), to the creature's model, its wielded weapons and
//!   its effects (`paragon_core::world::creature::room_visibility::shown_in_its_room`, drawn by scripting/commands.rs
//!   `show_active`; `paragon_core::world::creature::room_visibility::holder_emits`, render/vfx/emitter.rs). So a
//!   creature in a room seen before is not drawn, as one in a room never seen is not. Their scripts and AI run on.
//! - **Placeables** are drawn, and their effects emit, by the same flag, which their update makes from their rooms'
//!   state (`CCPlaceable::AIUpdate` 0x0074D8C0, `paragon_core::world::objects::placeables::placeable_ai_update`, run
//!   here each unpaused frame): on in a room in view or seen before, off in one never seen.
//! - **Other objects** in a never-seen room are not drawn (the observed result; their own flag is not ported).
//! - **A cut suspends the area** (CCArea::SuspendForCutscene 0x0067C980, from the cut player's step to state 2,
//!   0x007E3F76, a script's cut and a line's alike: Start 0x007CD0D0 from 0x00692B63 and 0x0068E5A0): every room in
//!   view at once (slots 0x58(1, 1), 0x7C(1), 0x5C(0)), the area's update, which runs RoomsSeen, stopped (+0x3FC
//!   cleared) and +0x608 set, so the teardown's resume (0x0067CAD0, from 0x007E1784) works the rooms out again, fading
//!   as ever. The seen list is not touched: RoomsSeen alone adds to it. Inferred: SetSeen's second argument is its "at
//!   once".
//! - **Outdoors** (EnvAreaChunkIsChunk): every cell is in view, nothing is hidden or dimmed (what Eluvian shows;
//!   the cause is not found, lib-agent-2's note section 4).
//!
//! Not ported: the darkness of families without a tint constant here (water, sky, clouds, lava, terrain, trees),
//! the SpeedTree trees of a room, and the room effects' own particles (candles) in a dimmed room.

mod materials;
mod placeables;
mod visibility;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use std::collections::VecDeque;
use std::ops::{Deref, DerefMut};

pub(crate) use materials::RoomLook;
use materials::apply_rooms;
pub(crate) use placeables::AiUpdateNow;
use placeables::{PlaceableAlphas, placeable_ai_updates, tint_placeables};
pub(crate) use visibility::update_rooms;
use visibility::{hide_unseen_objects, prepare_rooms};

/// The entity of a room (its `.rml`), by its number.
#[derive(Component, Clone, Copy)]
pub struct RoomNode(pub i32);

/// A mesh of a room, pointing to its [`RoomNode`] entity so Bevy maintains [`RoomMembers`].
#[derive(Component, Clone, Copy)]
#[relationship(relationship_target = RoomMembers)]
pub struct RoomMember(pub Entity);

/// The meshes belonging to a [`RoomNode`] ([`RoomMember`]'s target).
#[derive(Component, Default)]
#[relationship_target(relationship = RoomMember)]
pub struct RoomMembers(Vec<Entity>);

pub(crate) fn register(app: &mut App) {
    app.add_message::<placeables::AiUpdateNow>()
        .init_resource::<RoomVisibility>()
        .init_resource::<RoomLook>()
        .init_resource::<PlaceableAlphas>()
        .init_resource::<RoomParty>()
        .add_systems(
            Update,
            (
                prepare_rooms,
                update_rooms,
                hide_unseen_objects,
                placeable_ai_updates,
                tint_placeables,
                apply_rooms,
            )
                .chain()
                .in_set(crate::frame::WorldLiveSet)
                .after(crate::frame::WorldPassSet)
                .after(crate::conversation::cutscene::CutsceneBindSet)
                .before(crate::frame::ModeUpdateSet),
        );
}

/// The level's room graph.
pub struct Graph<'a> {
    pub sees: &'a HashMap<i32, Vec<i32>>,
    pub connects: &'a HashMap<i32, Vec<i32>>,
}

impl paragon_core::world::rooms::RoomGraph for Graph<'_> {
    fn sees(&self, room: i32) -> Option<&[i32]> {
        self.sees.get(&room).map(Vec::as_slice)
    }

    fn connects(&self, room: i32) -> Option<&[i32]> {
        self.connects.get(&room).map(Vec::as_slice)
    }
}

/// The test of two rooms (0x00687EC0): see `paragon_core::world::rooms::room_test`.
pub fn room_test(graph: &Graph, blocked: &dyn Fn(i32, i32) -> bool, origin: i32, target: i32) -> bool {
    paragon_core::world::rooms::room_test(graph, blocked, origin, target)
}

/// What is known of the area's rooms: core's [`paragon_core::world::rooms::RoomVisibility`], the area's update's state,
/// as the app's resource.
#[derive(Resource, Default)]
pub struct RoomVisibility(pub paragon_core::world::rooms::RoomVisibility);

impl Deref for RoomVisibility {
    type Target = paragon_core::world::rooms::RoomVisibility;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for RoomVisibility {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// The shown area's party rooms, when the layout runs room visibility.
#[derive(Resource, Default)]
pub(crate) struct RoomParty {
    area: Option<u32>,
    rooms: Vec<i32>,
}

/// Resets all per-area room visibility, look, party, and placeable tint state on level teardown.
pub(crate) fn reset_area_rooms(world: &mut World) {
    if let Some(mut look) = world.get_resource_mut::<RoomLook>() {
        look.clear();
    }
    if let Some(mut vis) = world.get_resource_mut::<RoomVisibility>() {
        *vis = RoomVisibility::default();
    }
    if let Some(mut party) = world.get_resource_mut::<RoomParty>() {
        *party = RoomParty::default();
    }
    if let Some(mut alphas) = world.get_resource_mut::<PlaceableAlphas>() {
        *alphas = PlaceableAlphas::default();
    }
}

/// The rule inputs for a registered door. An existing object without the parts of a door does not block sight.
#[derive(bevy::ecs::query::QueryData)]
pub(crate) struct DoorParts {
    object: &'static Object,
    placeable: Option<&'static Placeable>,
    activity: Option<&'static Activity>,
    model: Option<&'static ModelState>,
}

/// Visits a drawing's descendants in Bevy's breadth-first order using the caller's scratch queue.
pub(super) fn for_each_descendant(
    children: &Query<&Children>,
    pending: &mut VecDeque<Entity>,
    root: Entity,
    mut visit: impl FnMut(Entity),
) {
    pending.clear();
    if let Ok(children) = children.get(root) {
        pending.extend(children.iter());
    }
    while let Some(part) = pending.pop_front() {
        if let Ok(children) = children.get(part) {
            pending.extend(children.iter());
        }
        visit(part);
    }
}
