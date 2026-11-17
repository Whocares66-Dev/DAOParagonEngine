//! Room visibility (issue #108): the game draws a room the party has never seen black with nothing in it, a room
//! seen before dimmed, and a room in view normally. lib-agent-2's reading of the exe (%TEMP%
//! lib-agent-2-rooms-test.md, -rooms-show.md, -rooms-dark.md; DAOLib dev/COMBAT.md for the door test):
//!
//! - **When it runs** (the area update, 0x0068AF30): `RoomsSeen` (0x006886F0) when the ordered list of the rooms the
//!   party's members stand in changes, or when the area's flag +0x608 is set: at every area load, when a door is
//!   registered, by SetPlaceableState on a door with RoomIDs. Here: [`update_rooms`] compares the list and a
//!   signature of the doors' states (the flag's writers).
//! - **Which rooms are in view**: the party's rooms, and each room N in a party room P's `sees` (the .rml's
//!   EnvRoomVisibilityList) that passes the test 0x00687EC0 ([`room_test`]): N with an empty `connects` (3099) passes
//!   when P sees it, doors ignored; otherwise a depth-first walk over `connects` from P must reach N through rooms P
//!   sees (0x00686A70, [`walk`]), a step passing when no door is registered for the pair or any registered door does
//!   not block sight (0x0074BCC0: the door active and its state's BlockVis, the sixth cell of the state controller's
//!   row, not 0). No distance, camera or room flag.
//! - **The seen list** (area +0x460, a save's SavegameAreaRoomsViewed 16018) takes each room in view, none leave it.
//!   A room is in view (1), seen before (2: in the list, not in view) or never seen (0).
//! - **The look** (SetSeen 0x005D2210, Show 0x005D2360): a room's darkness d fades to 1.0 never seen, 0.7 seen before,
//!   0.0 in view, over 0.7 s, at once while loading (game mode 9). It is the room's scene objects' mml_vTintColor
//!   (0, 0, 0, d): the Ch1 and Static shaders give lit x (1 - d) (their tint maths, dao_static.wesl and
//!   dao_character.wesl, already ported). A room fully dark (1.0, a never-seen room once its fade ends) is not drawn at all
//!   (`CRoom::UpdateDarkness` 0x005D2DF0: Show(darkness != 1), `paragon_core::world::rooms::room_shown`).
//! - **Creatures** are drawn, and their effects emit, by their shown-in-room flag (+0x23C): the creature's update makes it
//!   on while its room's darkness is below 0.7 (`RefreshIsInParty` 0x006BD4D0, `paragon_core::world::creature::room_visibility::refresh_shown_in_room`), and
//!   `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) gives it, through `GetShownInRoom` (vtable +0x138), to the creature's
//!   model, its wielded weapons and its effects (`paragon_core::world::creature::room_visibility::shown_in_its_room`, drawn by scripting/commands.rs
//!   `show_active`; `paragon_core::world::creature::room_visibility::holder_emits`, render/vfx/emitter.rs). So a creature in a room seen before is not
//!   drawn, as one in a room never seen is not. Their scripts and AI run on.
//! - **Placeables** are drawn, and their effects emit, by the same flag, which their update makes from their rooms' state
//!   (`CCPlaceable::AIUpdate` 0x0074D8C0, `paragon_core::world::objects::placeables::placeable_ai_update`, run here each unpaused frame): on in a room
//!   in view or seen before, off in one never seen.
//! - **Other objects** in a never-seen room are not drawn (the observed result; their own flag is not ported).
//! - **A cut suspends the area** (CCArea::SuspendForCutscene 0x0067C980, from the cut player's step to state 2,
//!   0x007E3F76, a script's cut and a line's alike: Start 0x007CD0D0 from 0x00692B63 and 0x0068E5A0): every room in view
//!   at once (slots 0x58(1, 1), 0x7C(1), 0x5C(0)), the area's update, which runs RoomsSeen, stopped (+0x3FC cleared) and
//!   +0x608 set, so the teardown's resume (0x0067CAD0, from 0x007E1784) works the rooms out again, fading as ever. The
//!   seen list is not touched: RoomsSeen alone adds to it. Inferred: SetSeen's second argument is its "at once".
//! - **Outdoors** (EnvAreaChunkIsChunk): every cell is in view, nothing is hidden or dimmed (what Eluvian shows;
//!   the cause is not found, lib-agent-2's note section 4).
//!
//! Not ported: the darkness of families without a tint constant here (water, sky, clouds, lava, terrain, trees),
//! the SpeedTree trees of a room, and the room effects' own particles (candles) in a dimmed room.

use crate::render::material::{character::DaoCharacter, static_mesh::DaoStatic};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::{Install, LevelName};
use bevy::asset::{UntypedAssetId, UntypedHandle};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use std::ops::{Deref, DerefMut};
use std::sync::Mutex;

// The room rules (the script object state keys of a placeable's RoomIDs, the states, the darkness fade, the walk of the room
// graph, the doors) are paragon-core's `world::rooms`.
use paragon_core::world::rooms::room_shown;
use paragon_core::world::rooms::{ROOM_1, ROOM_2};

/// The entity of a room (its `.rml`), by its number.
#[derive(Component, Clone, Copy)]
pub struct RoomNode(pub i32);

/// A mesh of a room, which takes its darkness.
#[derive(Component, Clone, Copy)]
pub struct RoomMember(pub i32);

/// A member whose materials are its room's own copies.
#[derive(Component)]
struct RoomCloned;

pub struct RoomsPlugin;

impl Plugin for RoomsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RoomVisibility>()
            .init_resource::<RoomLook>()
            .add_systems(
                Update,
                (update_rooms, placeable_ai_updates, apply_rooms)
                    .chain()
                    .before(crate::scripting::commands::show_active),
            );
    }
}

/// The seen list a saved area gave, for the area about to be read: (the layout's name, the rooms).
static PENDING: Mutex<Option<(String, Vec<i32>)>> = Mutex::new(None);
/// The seen list of the area shown, for the saves.
static CURRENT: Mutex<Option<Vec<i32>>> = Mutex::new(None);

/// A saved area's rooms seen (SavegameAreaRoomsViewed), for the area of that layout when it is read.
pub fn set_pending(layout: &str, rooms: &[u32]) {
    if let Ok(mut p) = PENDING.lock() {
        *p = Some((
            layout.to_ascii_lowercase(),
            rooms.iter().filter_map(|r| i32::try_from(*r).ok()).collect(),
        ));
    }
}

/// The rooms seen of the area shown, where it keeps them; else `before`.
pub fn viewed_now(before: Vec<u32>) -> Vec<u32> {
    match CURRENT.lock().ok().and_then(|c| c.clone()) {
        Some(list) => list.into_iter().filter_map(|r| u32::try_from(r).ok()).collect(),
        None => before,
    }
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

/// What is known of the area's rooms: core's [`paragon_core::world::rooms::RoomVisibility`], the area's update's state, as
/// the app's resource.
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

use paragon_core::world::rooms::Door;

/// The door a placeable is, if registered (0x0068C190; `paragon_core::world::rooms::door_of`). `kinds` keeps each
/// (appearance, state)'s BlockVis.
pub(crate) fn door_of(
    o: &paragon_core::world::state::object::Object,
    install: &daolib_sys::Index,
    kinds: &mut HashMap<(i32, i32), Option<bool>>,
) -> Option<Door> {
    paragon_core::world::rooms::door_of(o, |appearance, state| {
        *kinds
            .entry((appearance, state))
            .or_insert_with(|| crate::scripting::install_data::placeable_blocks(install, appearance, state))
    })
}

/// The doors registered of the spawned objects.
fn doors_of(
    script: &ScriptWorld,
    install: &Install,
    objects: &Query<&ScriptObject>,
    kinds: &mut HashMap<(i32, i32), Option<bool>>,
) -> Vec<Door> {
    objects
        .iter()
        .filter_map(|object| script.0.get(object.0))
        .filter_map(|o| door_of(o, &install.0, kinds))
        .collect()
}

pub(crate) fn update_rooms(
    time: Res<Time>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    level: Option<Res<LevelName>>,
    script: Res<ScriptWorld>,
    install: Option<Res<Install>>,
    objects: Query<&ScriptObject>,
    cutscenes: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    mut vis: ResMut<RoomVisibility>,
    mut kinds: Local<HashMap<(i32, i32), Option<bool>>>,
) {
    let (Some(ground), Some(install)) = (ground, install) else {
        if vis.engaged || !vis.hidden.is_empty() {
            *vis = RoomVisibility::default();
            if let Ok(mut c) = CURRENT.lock() {
                *c = None;
            }
        }
        return;
    };
    if ground.is_changed() {
        let name = level.map(|l| l.0.to_ascii_lowercase()).unwrap_or_default();
        let (sees, connects) = ground.room_lists();
        let pending = PENDING
            .lock()
            .ok()
            .and_then(|mut p| p.take_if(|(layout, _)| *layout == name).map(|(_, rooms)| rooms))
            .unwrap_or_default();
        let lists = |m: &HashMap<i32, Vec<i32>>| m.iter().map(|(k, v)| (*k, v.clone())).collect();
        *vis = RoomVisibility(paragon_core::world::rooms::RoomVisibility::for_level(
            name,
            lists(sees),
            lists(connects),
            pending,
        ));
        kinds.clear();
    }
    // A terrain area, or a level with no room list, shows everything.
    if ground.chunked() || vis.sees.is_empty() {
        vis.disengage();
        return;
    }
    // A cut suspends the area (the module's head says how), once as it starts (`SuspendForCutscene`, +0x3FC cleared), and the
    // area's update then skips the rooms until the cut lets it go (`ResumeAfterCutscene`, +0x3FC set; +0x608 was set by the
    // suspend, so the next update works them out again).
    let cut = cutscenes.is_some_and(|c| c.playing.is_some());
    let suspended = vis.suspended_for_cut(cut); // CALL 0x0067C980 at 0x007E3F76, 0x0067CAD0 at 0x007E1784
    if suspended {
        return; // the test of +0x3FC at 0x0068AF68
    }
    let members = paragon_core::game::party::membership::members_in_order(&script.0); // CALL 0x005D57C0 at 0x0068AF78
    if members.is_empty() {
        // A level shown alone, with no party (a Paragon view the game has no state for): everything is shown.
        vis.disengage();
        return;
    }
    let party = paragon_core::world::rooms::gather_member_rooms(&members, |m| ground.room_of(&script.0, m)); // CALL 0x00635FD0 at 0x0068AF97
    // The flag +0x608: a door registered or its state set.
    let doors = doors_of(&script, &install, &objects, &mut kinds);
    vis.note_doors(&doors);
    if let Some(view) = vis.rooms_seen(&party, &doors) {
        debug!("rooms: party in {party:?}, in view {view:?}");
        if let Ok(mut c) = CURRENT.lock() {
            *c = Some(vis.seen_list.clone());
        }
    }
    vis.advance_fades(time.delta_secs());
    // The objects of a never-seen room are not drawn (`RoomVisibility::unseen`). A creature or a placeable is not among them:
    // each is drawn by its shown-in-room flag, which its update makes from its room's darkness or its rooms' state
    // (`paragon_core::world::creature::room_visibility::shown_in_its_room`).
    let mut hidden = std::collections::HashSet::new();
    for object in &objects {
        let Some(o) = script.0.get(object.0).filter(|o| {
            !matches!(
                o.kind,
                paragon_core::world::state::object::ObjectType::Creature
                    | paragon_core::world::state::object::ObjectType::Placeable
            )
        }) else {
            continue;
        };
        let rooms = o
            .state
            .get(ROOM_1)
            .zip(o.state.get(ROOM_2))
            .map(|(&a, &b)| (a, b))
            .filter(|&(a, b)| a >= 0 && b >= 0 && a != b);
        if vis.unseen(rooms, || ground.room_of(&script.0, object.0)) {
            hidden.insert(object.0);
        }
    }
    vis.hidden = hidden;
}

/// The client pass's update of each placeable (`ClientAIMaster::Update` 0x0064A2D0, slot 0x160: `CCPlaceable::AIUpdate`
/// 0x0074D8C0, `paragon_core::world::objects::placeables::placeable_ai_update`), every unpaused frame, after the rooms' states are worked out: the room
/// it stands in is the one its place casts into (`Ground::room_of`). A darkness it answers is its model's tint alpha
/// (`Object::SetTintAlpha` 0x00546970: the alpha given, the colour the mesh's own; `ObjectNodeMesh::SetTintColor` 0x0055A970).
fn placeable_ai_updates(
    mut commands: Commands,
    ground: Option<Res<crate::movement::ground::Ground>>,
    install: Option<Res<Install>>,
    mut kinds: Local<HashMap<(i32, i32), Option<bool>>>,
    mut script: ResMut<ScriptWorld>,
    objects: Query<(Entity, &ScriptObject)>,
    vis: Res<RoomVisibility>,
    children: Query<&Children>,
    mut meshes: Query<(&mut PathMaterials, Has<crate::render::glow::GlowOwn>)>,
    mut statics: ResMut<Assets<DaoStatic>>,
    mut characters: ResMut<Assets<DaoCharacter>>,
) {
    // `GameModeController::Update` (0x00641F90) runs the client pass only in a mode that runs the world, unpaused, and not
    // while a cut holds it (as the creatures' pass, creature/update_gate.rs).
    let w = &script.0;
    if !w.game_mode_controller.runs_world() || w.paused() || w.world_held() {
        return;
    }
    for (entity, object) in &objects {
        if !script
            .0
            .get(object.0)
            .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Placeable)
        {
            continue;
        }
        // +0x610 clear: the placeable is a registered door (`SetLocation` 0x00750C47), which the install's state table says.
        let door = install
            .as_deref()
            .zip(script.0.get(object.0))
            .is_some_and(|(install, o)| door_of(o, &install.0, &mut kinds).is_some());
        let stands_in = ground.as_deref().and_then(|g| g.room_of(&script.0, object.0));
        let Some(alpha) = paragon_core::world::objects::placeables::placeable_ai_update(
            &mut script.0,
            &vis,
            object.0,
            door,
            stands_in,
        ) else {
            continue;
        };
        crate::render::glow::tint_meshes(
            &mut commands,
            entity,
            &children,
            &mut meshes,
            &mut statics,
            &mut characters,
            |tint| {
                let mut t = paragon_core::rendering::scene_object::ObjectTint {
                    rgb: tint.truncate().to_array(),
                    alpha: tint.w,
                };
                let mut applied = t.set_tint_alpha(alpha);
                paragon_core::physics::object_node::set_tint_color(&mut applied);
                Some(Vec4::from_array(applied))
            },
        );
    }
}

/// The clones of a room's materials that carry its darkness.
enum Clone_ {
    Static(Handle<DaoStatic>),
    Character(Handle<DaoCharacter>),
    Standard(Handle<StandardMaterial>, LinearRgba, LinearRgba),
}

/// A room's own copies of the materials its meshes use (a material is shared by rooms, a darkness is a room's), and
/// the darkness last given them.
#[derive(Resource, Default)]
struct RoomLook {
    copies: HashMap<(i32, UntypedAssetId), UntypedHandle>,
    by_room: HashMap<i32, Vec<Clone_>>,
    applied: HashMap<i32, f32>,
    level: String,
}

fn apply_rooms(
    mut commands: Commands,
    vis: Res<RoomVisibility>,
    mut look: ResMut<RoomLook>,
    mut nodes: Query<(&RoomNode, &mut Visibility)>,
    mut members: Query<(Entity, &RoomMember, &mut PathMaterials), Without<RoomCloned>>,
    mut statics: ResMut<Assets<DaoStatic>>,
    mut characters: ResMut<Assets<DaoCharacter>>,
    mut standards: ResMut<Assets<StandardMaterial>>,
) {
    if look.level != vis.level {
        *look = RoomLook {
            level: vis.level.clone(),
            ..default()
        };
    }
    // Show(darkness != 1) of each room (`CRoom::ApplyDarknessLevel` 0x005D2800 from `CRoom::UpdateDarkness` 0x005D2DF0).
    for (node, mut visibility) in &mut nodes {
        let wanted = if !room_shown(vis.dark_of(node.0)) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
    // A room's meshes get its own copies of their materials once it is dim.
    let mut touched: HashSet<i32> = HashSet::new();
    for (entity, member, mut materials) in &mut members {
        if vis.dark_of(member.0) <= 0.0 {
            continue;
        }
        let room = member.0;
        match materials.vanilla.clone() {
            Vanilla::Static(h) => {
                materials.vanilla = Vanilla::Static(copy_of(&mut look, &mut statics, room, &h));
            }
            Vanilla::Character(h) => {
                materials.vanilla = Vanilla::Character(copy_of(&mut look, &mut characters, room, &h));
            }
            Vanilla::Standard(h) => {
                materials.vanilla = Vanilla::Standard(standard_copy(&mut look, &mut standards, room, &h));
            }
            _ => {}
        }
        commands.entity(entity).insert(RoomCloned);
        touched.insert(room);
    }
    // Each room's darkness, to its copies.
    let rooms: Vec<i32> = look.by_room.keys().copied().collect();
    for room in rooms {
        let d = vis.dark_of(room);
        if look.applied.get(&room) == Some(&d) && !touched.contains(&room) {
            continue;
        }
        look.applied.insert(room, d);
        for clone in &look.by_room[&room] {
            match clone {
                Clone_::Static(h) => {
                    if let Some(mut m) = statics.get_mut(h) {
                        m.params.tint = Vec4::new(0.0, 0.0, 0.0, d);
                    }
                }
                Clone_::Character(h) => {
                    if let Some(mut m) = characters.get_mut(h) {
                        m.params.tint = Vec4::new(0.0, 0.0, 0.0, d);
                    }
                }
                Clone_::Standard(h, base, emissive) => {
                    if let Some(mut m) = standards.get_mut(h) {
                        let k = 1.0 - d;
                        m.base_color =
                            Color::LinearRgba(LinearRgba::new(base.red * k, base.green * k, base.blue * k, base.alpha));
                        m.emissive =
                            LinearRgba::new(emissive.red * k, emissive.green * k, emissive.blue * k, emissive.alpha);
                    }
                }
            }
        }
    }
}

/// A room's own copy of a material (made once), the original where it is not loaded.
fn copy_of<A: Asset + Clone>(look: &mut RoomLook, assets: &mut Assets<A>, room: i32, from: &Handle<A>) -> Handle<A>
where
    Handle<A>: Into<Clone_>,
{
    let key = (room, from.id().untyped());
    if let Some(found) = look.copies.get(&key) {
        return found.clone().typed();
    }
    let Some(original) = assets.get(from.id()).cloned() else {
        return from.clone();
    };
    let handle = assets.add(original);
    look.copies.insert(key, handle.clone().untyped());
    look.by_room.entry(room).or_default().push(handle.clone().into());
    handle
}

impl From<Handle<DaoStatic>> for Clone_ {
    fn from(h: Handle<DaoStatic>) -> Self {
        Clone_::Static(h)
    }
}

impl From<Handle<DaoCharacter>> for Clone_ {
    fn from(h: Handle<DaoCharacter>) -> Self {
        Clone_::Character(h)
    }
}

fn standard_copy(
    look: &mut RoomLook,
    standards: &mut Assets<StandardMaterial>,
    room: i32,
    from: &Handle<StandardMaterial>,
) -> Handle<StandardMaterial> {
    let id = from.id();
    let key = (room, id.untyped());
    if let Some(found) = look.copies.get(&key) {
        return found.clone().typed();
    }
    let Some(original) = standards.get(id).cloned() else {
        return from.clone();
    };
    let base = original.base_color.to_linear();
    let emissive = original.emissive;
    let handle = standards.add(original);
    look.copies.insert(key, handle.clone().untyped());
    look.by_room
        .entry(room)
        .or_default()
        .push(Clone_::Standard(handle.clone(), base, emissive));
    handle
}
