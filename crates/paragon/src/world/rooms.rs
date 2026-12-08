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
//!   sees (0x00686A70, [`walk`]), a step passing when no door is registered for the pair or any registered door does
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

use crate::render::material::{character::DaoCharacter, static_mesh::DaoStatic};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::scripting::{Draws, rules};
use crate::world::level::{Install, LevelName};
use bevy::asset::{UntypedAssetId, UntypedHandle};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use std::ops::{Deref, DerefMut};

// The room rules (the script object state keys of a placeable's RoomIDs, the states, the darkness fade, the walk of the
// room graph, the doors) are paragon-core's `world::rooms`.
use paragon_core::world::rooms::room_shown;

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
            .init_resource::<PlaceableAlphas>()
            .add_systems(
                Update,
                (update_rooms, placeable_ai_updates, tint_placeables, apply_rooms)
                    .chain()
                    .after(crate::scripting::world_pass::world_frame)
                    .before(crate::scripting::ShowActiveSet),
            );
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

/// The area's rooms each frame (`CCArea::Update` 0x0068AF30): the level's room lists taken when its ground changes, the
/// party's rooms worked out (core's `World::update_area_rooms`), each room's fade stepped and the objects of rooms
/// never seen hidden. Exclusive: the area's update is a rule over the rules' world, the level's rooms held out of the
/// world for it.
pub(crate) fn update_rooms(world: &mut World, objects: &mut QueryState<&'static Draws>) {
    if !rules::has_rules(world) || !world.contains_resource::<Time<crate::frame::Frame>>() {
        return;
    }
    world.try_resource_scope(|world, mut vis: Mut<RoomVisibility>| update_area_rooms(world, objects, &mut vis));
}

/// [`update_rooms`]'s body, the level's rooms held.
fn update_area_rooms(world: &mut World, objects: &mut QueryState<&'static Draws>, vis: &mut Mut<RoomVisibility>) {
    let area = world.get_resource::<crate::world::level::ShownArea>().and_then(|s| s.0);
    let (Some(area), true, true) = (
        area,
        crate::movement::ground::Ground::walk_of(world).is_some(),
        world.contains_resource::<Install>(),
    ) else {
        if vis.engaged || !vis.hidden.is_empty() {
            **vis = RoomVisibility::default();
        }
        return;
    };
    let ground = world.resource_ref::<crate::movement::ground::Ground>();
    if ground.is_changed() {
        let name = world
            .get_resource::<LevelName>()
            .map_or_default(|l| l.0.to_ascii_lowercase());
        let (sees, connects) = ground.room_lists();
        let lists = |m: &HashMap<i32, Vec<i32>>| m.iter().map(|(k, v)| (*k, v.clone())).collect();
        **vis = RoomVisibility(paragon_core::world::rooms::RoomVisibility::for_level(
            name,
            lists(sees),
            lists(connects),
        ));
        // The load steps' last step works the arrival's rooms out as its layout is shown (`RoomsSeen` at 0x006C947D).
        rules::rules_mut(world).mark_rooms_changed(area);
    }
    let ground = world.resource::<crate::movement::ground::Ground>();
    // A terrain area, or a level with no room list, shows everything.
    if ground.chunked() || vis.sees.is_empty() {
        vis.disengage();
        return;
    }
    let w = rules::rules(world);
    let members = paragon_core::game::party::membership::members(w); // CALL 0x005D57C0 at 0x0068AF78
    if members.is_empty() {
        // A level shown alone, with no party (a Paragon view the game has no state for): everything is shown.
        vis.disengage();
        return;
    }
    // A cut suspends the area (the module's head says how), once as it starts (`SuspendForCutscene`, +0x3FC cleared),
    // and the area's update then skips the rooms until the cut lets it go (`ResumeAfterCutscene` 0x0067CAD0, +0x3FC
    // set; +0x608 was set by the suspend, so the next update works them out again): core's `World::update_area_rooms`.
    let cut = world
        .get_resource::<crate::conversation::cutscene::Cutscenes>()
        .is_some_and(|c| c.playing.is_some()); // CALL 0x0067C980 at 0x007E3F76, 0x0067CAD0 at 0x007E1784
    let party = paragon_core::world::rooms::gather_member_rooms(&members, |m| ground.room_of(w, m)); // CALL 0x00635FD0 at 0x0068AF97
    let install = world.resource::<Install>().0.clone();
    let data = crate::scripting::install_data::InstallData::new(&install, None);
    if let Some(view) = rules::rules_mut(world).update_area_rooms(area, vis, &party, cut, &data) {
        debug!("rooms: party in {party:?}, in view {view:?}");
    }
    if vis.suspended {
        return; // the test of +0x3FC at 0x0068AF68
    }
    // Each room's fade steps by the frame clock (`EclipseGame` +0xB4's slot 8, CALL at 0x0068AFE5 in `CCArea::Update`
    // 0x0068AF30: the timer `FrameStep` 0x004025C0 advances), which the game's pause does not stop
    // (`SetWorldClocksStopped` 0x005D5540 stops the world timer, the animation manager and physics alone): a fade under
    // way runs on while paused, as the mode's update does.
    vis.advance_fades(world.resource::<Time<crate::frame::Frame>>().delta_secs());
    // The objects of a never-seen room are not drawn (`RoomVisibility::unseen`). A creature or a placeable is not among
    // them: each is drawn by its shown-in-room flag, which its update makes from its room's darkness or its rooms'
    // state (`paragon_core::world::creature::room_visibility::shown_in_its_room`).
    let ground = world.resource::<crate::movement::ground::Ground>();
    let w = rules::rules(world);
    let mut hidden = std::collections::HashSet::new();
    for drawn in objects.iter(world) {
        let Some(o) = world
            .get::<paragon_core::world::state::object::Object>(drawn.0)
            .filter(|o| {
                !matches!(
                    o.kind,
                    paragon_core::world::state::object::ObjectType::Creature
                        | paragon_core::world::state::object::ObjectType::Placeable
                )
            })
        else {
            continue;
        };
        let rooms = w
            .placeable(o.id)
            .map(|h| (h.rooms.room_1, h.rooms.room_2))
            .filter(|&(a, b)| a >= 0 && b >= 0 && a != b);
        if vis.unseen(rooms, || ground.room_of(w, o.id)) {
            hidden.insert(o.id);
        }
    }
    vis.hidden = hidden;
}

/// Tints handed from the core client rule to the renderer, reusing their storage each frame.
#[derive(Resource, Default)]
struct PlaceableAlphas(Vec<(Entity, f32)>);

/// What a placeable's darkness is given to: its meshes' materials.
#[derive(SystemParam)]
struct PlaceableTint<'w, 's> {
    commands: Commands<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    meshes: Query<'w, 's, (&'static mut PathMaterials, Has<crate::render::glow::GlowOwn>)>,
    statics: ResMut<'w, Assets<DaoStatic>>,
    characters: ResMut<'w, Assets<DaoCharacter>>,
}

/// The client pass's update of each placeable (`ClientAIMaster::Update` 0x0064A2D0, slot 0x160: `CCPlaceable::AIUpdate`
/// 0x0074D8C0, `paragon_core::world::objects::placeables::placeable_ai_update`), every unpaused frame, after the rooms'
/// states are worked out: the room it stands in is the one its place casts into (`Ground::room_of`). A darkness it
/// answers is its model's tint alpha (`Object::SetTintAlpha` 0x00546970: the alpha given, the colour the mesh's own;
/// `ObjectNodeMesh::SetTintColor` 0x0055A970). Exclusive: each placeable's update is a rule over the rules' world; the
/// alphas it answers are given to the meshes after.
fn placeable_ai_updates(world: &mut World, objects: &mut QueryState<(Entity, &'static Draws)>) {
    world.resource_mut::<PlaceableAlphas>().0.clear();
    if !rules::has_rules(world)
        || !world.contains_resource::<RoomVisibility>()
        || !world.contains_resource::<Assets<DaoStatic>>()
        || !world.contains_resource::<Assets<DaoCharacter>>()
    {
        return;
    }
    // `GameModeController::Update` (0x00641F90) runs the client pass only in a mode that runs the world, unpaused, and
    // not while a cut holds it (as the creatures' pass, creature/update_gate.rs).
    if !rules::rules(world).world_runs() {
        return;
    }
    let objects: Vec<(Entity, u32)> = objects
        .iter(world)
        .filter_map(|(entity, object)| Some((entity, object.id(world)?)))
        .collect();
    let mut alphas = std::mem::take(&mut world.resource_mut::<PlaceableAlphas>().0);
    world.resource_scope(|world, vis: Mut<RoomVisibility>| {
        for (entity, id) in objects {
            let w = rules::rules(world);
            if !w
                .get(id)
                .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Placeable)
            {
                continue;
            }
            // +0x610 clear: the placeable is a registered door of its area (`SetLocation` 0x00750C47).
            let door = w
                .place(id)
                .and_then(|o| w.area_rooms(o.area))
                .is_some_and(|rooms| rooms.is_door(id));
            let stands_in = crate::movement::ground::Ground::walk_of(world).and_then(|g| g.room_of(w, id));
            if let Some(alpha) = paragon_core::world::objects::placeables::placeable_ai_update(
                rules::rules_mut(world),
                &vis,
                id,
                door,
                stands_in,
            ) {
                alphas.push((entity, alpha));
            }
        }
    });
    world.resource_mut::<PlaceableAlphas>().0 = alphas;
}

/// Apply the client pass's tints with ordinary ECS access to the renderer.
fn tint_placeables(mut alphas: ResMut<PlaceableAlphas>, tint: Option<PlaceableTint>) {
    let Some(PlaceableTint {
        mut commands,
        children,
        mut meshes,
        mut statics,
        mut characters,
    }) = tint
    else {
        return;
    };
    for (entity, alpha) in alphas.0.drain(..) {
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
    // Show(darkness != 1) of each room (`CRoom::ApplyDarknessLevel` 0x005D2800 from `CRoom::UpdateDarkness`
    // 0x005D2DF0).
    for (node, mut visibility) in &mut nodes {
        let wanted = if room_shown(vis.dark_of(node.0)) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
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
        Self::Static(h)
    }
}

impl From<Handle<DaoCharacter>> for Clone_ {
    fn from(h: Handle<DaoCharacter>) -> Self {
        Self::Character(h)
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
