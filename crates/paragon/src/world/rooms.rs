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

use crate::movement::ground::Ground;
use crate::render::material::{character::DaoCharacter, static_mesh::DaoStatic};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::world::level::{Install, LevelName, ShownArea};
use bevy::asset::{UntypedAssetId, UntypedHandle};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use std::ops::{Deref, DerefMut};

// The room rules (the script object state keys of a placeable's RoomIDs, the states, the darkness fade, the walk of the
// room graph, the doors) are paragon-core's `world::rooms`.
use paragon_core::game::party::PartyData;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::GameMode;
use paragon_core::world::WorldState;
use paragon_core::world::objects::door::door_blocks_sight;
use paragon_core::world::objects::placeable::Placeable;
use paragon_core::world::resources::AreaObjects;
use paragon_core::world::rooms::{Door, collect_doors, gather_member_rooms, room_shown, update_room_visibility};
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::{ObjectId, Objects};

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

/// The shown area's party rooms, when the layout runs room visibility.
#[derive(Resource, Default)]
pub(crate) struct RoomParty(Option<(u32, Vec<i32>)>);

/// Takes the level's room graph when the ground changes and resolves the party's rooms using Ground's cached rays.
fn prepare_rooms(
    mut commands: Commands,
    mut access: ParamSet<(&World, (ResMut<RoomVisibility>, ResMut<RoomParty>))>,
    ground: Option<Res<Ground>>,
    area: Option<Res<ShownArea>>,
    install: Option<Res<Install>>,
    name: Option<Res<LevelName>>,
    party: Option<Res<PartyData>>,
    state: Option<Res<WorldState>>,
    time: Option<Res<Time<crate::frame::Frame>>>,
) {
    {
        let (mut vis, mut input) = access.p1();
        input.0 = None;
        if state.is_none() || time.is_none() {
            return;
        }
        let (Some(area), Some(ground), Some(_)) = (
            area.as_ref().and_then(|s| s.0),
            ground.as_ref().filter(|g| g.walk().is_some()),
            install,
        ) else {
            if vis.engaged || !vis.hidden.is_empty() {
                *vis = RoomVisibility::default();
            }
            return;
        };
        if ground.is_changed() {
            let name = name.map_or_default(|l| l.0.to_ascii_lowercase());
            let (sees, connects) = ground.room_lists();
            let lists = |m: &HashMap<i32, Vec<i32>>| m.iter().map(|(k, v)| (*k, v.clone())).collect();
            *vis = RoomVisibility(paragon_core::world::rooms::RoomVisibility::for_level(
                name,
                lists(sees),
                lists(connects),
            ));
            // This core entry point marks the area's private dirty flag before the visibility pass.
            commands.queue(move |world: &mut World| {
                world.resource_mut::<WorldState>().set_changed();
                paragon_core::world::World::from_ecs_mut(world).mark_rooms_changed(area);
            });
        }
        if ground.chunked() || vis.sees.is_empty() || party.as_ref().is_none_or(|p| p.membership.active().is_empty()) {
            vis.disengage();
            return;
        }
    }
    let (Some(area), Some(ground), Some(party)) = (area.and_then(|s| s.0), ground, party) else {
        return;
    };
    let rules = paragon_core::world::World::from_ecs(access.p0());
    let rooms = gather_member_rooms(party.membership.active(), |id| ground.room_of(rules, id));
    let (_, mut input) = access.p1();
    input.0 = Some((area, rooms));
}

/// The rule inputs for a registered door. An existing object without the parts of a door does not block sight.
#[derive(bevy::ecs::query::QueryData)]
pub(crate) struct DoorParts {
    object: &'static Object,
    placeable: Option<&'static Placeable>,
    activity: Option<&'static Activity>,
    model: Option<&'static ModelState>,
}

/// Works out the area's visibility and steps its fades on the frame clock, including while the world is paused.
pub(crate) fn update_rooms(
    party: Res<RoomParty>,
    mut vis: ResMut<RoomVisibility>,
    areas: Option<ResMut<AreaObjects>>,
    table: Option<Res<Objects>>,
    install: Option<Res<Install>>,
    mode: Option<Res<GameModeController>>,
    cutscenes: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    time: Option<Res<Time<crate::frame::Frame>>>,
    parts: Query<DoorParts>,
    mut doors: Local<Vec<Door>>,
) {
    let (Some((area, party)), Some(mut areas), Some(table), Some(install), Some(mode), Some(time)) =
        (&party.0, areas, table, install, mode, time)
    else {
        return;
    };
    let area = *area;
    if table
        .entity(area)
        .and_then(|entity| parts.get(entity).ok())
        .is_some_and(|p| p.object.kind == ObjectType::Area)
    {
        let data = InstallData::new(&install.0, None);
        collect_doors(areas.rooms(area), &mut doors, |id| {
            let parts = parts.get(table.entity(id)?).ok()?;
            Some(door_blocks_sight(
                parts.placeable,
                parts.activity,
                parts.model,
                Some(&data),
            ))
        });
        let cut = cutscenes.is_some_and(|c| c.playing.is_some());
        let loading = mode.mode() == GameMode::Loading;
        if let Some(view) = update_room_visibility(areas.rooms_mut(area), &mut vis, party, &doors, cut, loading) {
            debug!("rooms: party in {party:?}, in view {view:?}");
        }
    }
    if !vis.suspended {
        vis.advance_fades(time.delta_secs());
    }
}

/// Hides other drawings in never-seen rooms. Creatures and placeables use their own shown-in-room flags.
fn hide_unseen_objects(
    mut access: ParamSet<(&World, ResMut<RoomVisibility>)>,
    party: Res<RoomParty>,
    ground: Option<Res<Ground>>,
    drawings: Query<&Draws>,
    objects: Query<&Object>,
) {
    let (Some(_), Some(ground)) = (&party.0, ground) else {
        return;
    };
    let world = access.p0();
    let vis = world.resource::<RoomVisibility>();
    if vis.suspended {
        return;
    }
    let rules = paragon_core::world::World::from_ecs(world);
    let hidden = drawings
        .iter()
        .filter_map(|drawn| {
            let object = objects.get(drawn.0).ok()?;
            if matches!(object.kind, ObjectType::Creature | ObjectType::Placeable) {
                return None;
            }
            let rooms = rules
                .placeable(object.id)
                .map(|p| (p.rooms.room_1, p.rooms.room_2))
                .filter(|&(a, b)| a >= 0 && b >= 0 && a != b);
            vis.unseen(rooms, || ground.room_of(rules, object.id))
                .then_some(object.id)
        })
        .collect();
    access.p1().hidden = hidden;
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

/// Finds drawn placeables' rooms on the world clock and schedules the core client update before tinting.
fn placeable_ai_updates(
    world: &World,
    mut commands: Commands,
    drawings: Query<(Entity, &Draws)>,
    ids: Query<&ObjectId>,
) {
    if !world.contains_resource::<WorldState>()
        || !world.contains_resource::<RoomVisibility>()
        || !world.contains_resource::<Assets<DaoStatic>>()
        || !world.contains_resource::<Assets<DaoCharacter>>()
    {
        return;
    }
    let rules = paragon_core::world::World::from_ecs(world);
    if !rules.world_runs() {
        return;
    }
    let ground = Ground::walk_of(world);
    let updates: Vec<_> = drawings
        .iter()
        .filter_map(|(entity, drawn)| {
            let id = drawn.id_in(&ids)?;
            rules.get(id).filter(|o| o.kind == ObjectType::Placeable)?;
            let door = rules
                .place(id)
                .and_then(|place| rules.area_rooms(place.area))
                .is_some_and(|rooms| rooms.is_door(id));
            let room = ground.and_then(|g| g.room_of(rules, id));
            Some((entity, id, door, room))
        })
        .collect();
    if updates.is_empty() {
        return;
    }

    // Core's placeable update also keeps its private room darkness and room-state flags.
    commands.queue(move |world: &mut World| {
        world.resource_mut::<WorldState>().set_changed();
        let mut alphas = std::mem::take(&mut world.resource_mut::<PlaceableAlphas>().0);
        world.resource_scope(|world, vis: Mut<RoomVisibility>| {
            let rules = paragon_core::world::World::from_ecs_mut(world);
            for (entity, id, door, room) in updates {
                if let Some(alpha) =
                    paragon_core::world::objects::placeables::placeable_ai_update(rules, &vis, id, door, room)
                {
                    alphas.push((entity, alpha));
                }
            }
        });
        world.resource_mut::<PlaceableAlphas>().0 = alphas;
    });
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
        alphas.0.clear();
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
