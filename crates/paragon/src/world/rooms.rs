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
//!   dao_character.wesl, already ported). A never-seen room is not drawn at all (Show(false)).
//! - **Creatures and placeables** in a never-seen room are not drawn (the observed result; how the exe does it is not
//!   read). Their scripts and AI run on.
//! - **A cut suspends the area** (CCArea::SuspendForCutscene 0x0067C980, from the cut player's step to state 2,
//!   0x007E3F76, a script's cut and a line's alike: Start 0x007CD0D0 from 0x00692B63 and 0x0068E5A0): every room in view
//!   at once (slots 0x58(1, 1), 0x7C(1), 0x5C(0)), the area's update, which runs RoomsSeen, stopped (+0x3FC cleared) and
//!   +0x608 set, so the teardown's resume (0x0067CAD0, from 0x007E1784) works the rooms out again, fading as ever. The
//!   seen list is not touched: RoomsSeen alone adds to it. Inferred: SetSeen's second argument is its "at once".
//! - **Outdoors** (EnvAreaChunkIsChunk): every cell is in view, nothing is hidden or dimmed (what Eluvian shows;
//!   the cause is not found, lib-agent-2's note section 4).
//!
//! Not ported: the darkness of families without a tint constant here (water, sky, clouds, lava, terrain, trees),
//! the SpeedTree trees of a room, the emitters of a creature's attached effects (stopped at d >= 0.7), and the
//! room effects' own particles (candles) in a dimmed room.

use crate::render::material::{DaoCharacter, DaoStatic};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::{Install, LevelName};
use bevy::asset::{UntypedAssetId, UntypedHandle};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use std::sync::Mutex;

/// The script object state keys of a placeable's RoomIDs (-1 for none).
pub const ROOM_1: &str = "room_id_1";
pub const ROOM_2: &str = "room_id_2";

pub const NEVER_SEEN: u8 = 0;
pub const IN_VIEW: u8 = 1;
pub const SEEN_BEFORE: u8 = 2;

/// A room's darkness once seen before (0xB58750) and the time it takes to fade (0xAFFFAC).
const DARK_SEEN_BEFORE: f32 = 0.7;
const FADE_SECONDS: f32 = 0.7;

/// A room's darkness fade, `Math::SineFade` (CRoom +0x328): from +0, to +4, `Advance` (0x005CC4D0) adds the time to
/// the elapsed (+0x14) up to the length (+8) and sets the level (+0xC) to `SineEase` (0x005CBC90) of t = elapsed over
/// length: from + (to - from) * (sin(pi t - pi/2) + 1) * 0.5, that is (1 - cos(pi t)) / 2 along the way.
#[derive(Clone, Copy)]
struct SineFade {
    from: f32,
    to: f32,
    elapsed: f32,
    /// The level now (+0xC).
    level: f32,
}

impl SineFade {
    /// A fade that has arrived at `level`.
    fn settled(level: f32) -> Self {
        Self {
            from: level,
            to: level,
            elapsed: FADE_SECONDS,
            level,
        }
    }

    /// The level at `t` of the way (0x005CBC90; the constants pi, pi/2, 1.0, 0.5 at 0x00AF14C8, 0x00AFFE90,
    /// 0x00ADE218, 0x00AE70F8).
    fn ease(from: f32, to: f32, t: f32) -> f32 {
        let s = (t * std::f32::consts::PI - std::f32::consts::FRAC_PI_2).sin();
        (s + 1.0) * 0.5 * (to - from) + from
    }

    /// A new target: the fade starts again from the level it has reached (INFERRED: the setter is unread).
    fn retarget(&mut self, to: f32) {
        if self.to != to {
            *self = Self {
                from: self.level,
                to,
                elapsed: 0.0,
                level: self.level,
            };
        }
    }

    /// Advance by `dt` seconds (0x005CC4D0): nothing once the elapsed has reached the length.
    fn advance(&mut self, dt: f32) {
        if self.elapsed < FADE_SECONDS {
            self.elapsed = (self.elapsed + dt).min(FADE_SECONDS);
            self.level = Self::ease(self.from, self.to, self.elapsed / FADE_SECONDS);
        }
    }
}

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
                (update_rooms, apply_rooms)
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

impl Graph<'_> {
    /// CRoom slot 21 (0x005D22E0): the room itself or one in its `sees`.
    fn can_see(&self, origin: i32, id: i32) -> bool {
        origin == id || self.sees.get(&origin).is_some_and(|s| s.contains(&id))
    }
}

/// The test of two rooms (0x00687EC0): `blocked(a, b)` says every door registered between them blocks sight.
pub fn room_test(graph: &Graph, blocked: &dyn Fn(i32, i32) -> bool, origin: i32, target: i32) -> bool {
    if graph.sees.contains_key(&target)
        && graph.connects.get(&target).is_none_or(Vec::is_empty)
        && graph.can_see(origin, target)
    {
        return true;
    }
    let mut visited = Vec::new();
    walk(graph, blocked, &mut visited, origin, origin, target)
}

/// The walk (0x00686A70): depth first over `connects`, every room passed through one the origin sees.
fn walk(
    graph: &Graph,
    blocked: &dyn Fn(i32, i32) -> bool,
    visited: &mut Vec<i32>,
    room: i32,
    origin: i32,
    target: i32,
) -> bool {
    visited.push(room);
    if room != origin && !graph.can_see(origin, room) {
        return false;
    }
    for &next in graph.connects.get(&room).into_iter().flatten() {
        if visited.contains(&next) || blocked(room, next) {
            continue;
        }
        if next == target {
            return true;
        }
        if graph.sees.contains_key(&next) && walk(graph, blocked, visited, next, origin, target) {
            return true;
        }
    }
    false
}

/// RoomsSeen's first half (0x006886F0): the rooms in view of the party's rooms, in the order they are met.
pub fn rooms_in_view(graph: &Graph, blocked: &dyn Fn(i32, i32) -> bool, party: &[i32]) -> Vec<i32> {
    let mut view: Vec<i32> = Vec::new();
    for &p in party {
        if !graph.sees.contains_key(&p) {
            continue;
        }
        if !view.contains(&p) {
            view.push(p);
        }
        for &n in &graph.sees[&p] {
            if room_test(graph, blocked, p, n) && !view.contains(&n) {
                view.push(n);
            }
        }
    }
    view
}

/// What is known of the area's rooms.
#[derive(Resource, Default)]
pub struct RoomVisibility {
    /// Rooms are hidden and dimmed in this area (a room level with a party).
    pub engaged: bool,
    level: String,
    sees: HashMap<i32, Vec<i32>>,
    connects: HashMap<i32, Vec<i32>>,
    /// Area +0x460.
    seen_list: Vec<i32>,
    /// Each room's state: [`NEVER_SEEN`], [`IN_VIEW`], [`SEEN_BEFORE`].
    state: HashMap<i32, u8>,
    /// Each room's darkness now.
    dark: HashMap<i32, SineFade>,
    last_party: Vec<i32>,
    /// Area +0x608.
    dirty: bool,
    /// The first run is instant (game mode Loading).
    first: bool,
    doors_signature: u64,
    /// The objects not drawn: those in a never-seen room.
    pub hidden: HashSet<u32>,
}

impl RoomVisibility {
    /// A room's state, none where the area has no rooms hidden.
    pub fn state_of(&self, room: i32) -> Option<u8> {
        self.engaged.then(|| self.state.get(&room).copied()).flatten()
    }

    /// A room's darkness now.
    pub fn dark_of(&self, room: i32) -> f32 {
        if self.engaged {
            self.dark.get(&room).map_or(0.0, |f| f.level)
        } else {
            0.0
        }
    }

    fn target(&self, room: i32) -> f32 {
        match self.state.get(&room) {
            Some(&NEVER_SEEN) => 1.0,
            Some(&SEEN_BEFORE) => DARK_SEEN_BEFORE,
            _ => 0.0,
        }
    }
}

/// A door of the area: the pair of rooms it stands between, and whether it blocks sight now.
pub(crate) struct Door {
    pub(crate) pair: (i32, i32),
    pub(crate) blocks: bool,
}

/// The door a placeable is, if registered (0x0068C190): two different RoomIDs, neither -1, one of whose states has
/// BlockVis (DAOLib dev/COMBAT.md); it blocks while active and its state has BlockVis (0x0074BCC0). `kinds` keeps each
/// (appearance, state)'s BlockVis.
pub(crate) fn door_of(
    o: &paragon_script::Object,
    install: &daolib_sys::Index,
    kinds: &mut HashMap<(i32, i32), Option<bool>>,
) -> Option<Door> {
    let (Some(&a), Some(&b)) = (o.state.get(ROOM_1), o.state.get(ROOM_2)) else {
        return None;
    };
    if a < 0 || b < 0 || a == b || o.appearance <= 0 {
        return None;
    }
    let state = o.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
    let mut blocks_in = |state: i32| {
        *kinds
            .entry((o.appearance, state))
            .or_insert_with(|| crate::scripting::install_data::placeable_blocks(install, o.appearance, state))
    };
    let registered = (0..8).any(|s| blocks_in(s) == Some(true));
    registered.then(|| Door {
        pair: (a.min(b), a.max(b)),
        blocks: o.active && blocks_in(state) == Some(true),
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

/// Whether the doors registered between rooms `a` and `b` all block (0x00686A70's step: taken when no door is
/// registered for the pair, or when any registered door does not block).
pub(crate) fn pair_blocked(doors: &[Door], a: i32, b: i32) -> bool {
    let pair = (a.min(b), a.max(b));
    let mut between = doors.iter().filter(|d| d.pair == pair).peekable();
    between.peek().is_some() && between.all(|d| d.blocks)
}

/// SuspendForCutscene's rooms (0x0067C980): each in view with no darkness, nothing hidden, +0x608 set.
fn suspend(vis: &mut RoomVisibility) {
    let rooms: Vec<i32> = vis.sees.keys().copied().collect();
    for room in rooms {
        vis.state.insert(room, IN_VIEW);
        vis.dark.insert(room, SineFade::settled(0.0));
    }
    vis.dirty = true;
    vis.first = false;
    vis.engaged = true;
    vis.hidden.clear();
}

#[allow(clippy::too_many_arguments)]
fn update_rooms(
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
        *vis = RoomVisibility {
            engaged: false,
            level: name,
            sees: sees.clone(),
            connects: connects.clone(),
            seen_list: pending,
            dirty: true,
            first: true,
            ..default()
        };
        kinds.clear();
    }
    // A terrain area, or a level with no room list, shows everything.
    if ground.chunked() || vis.sees.is_empty() {
        vis.engaged = false;
        vis.hidden.clear();
        return;
    }
    // A cut suspends the area (the module's head says how): nothing here runs until it is let go.
    if cutscenes.is_some_and(|c| c.playing.is_some()) {
        suspend(&mut vis);
        return;
    }
    // The party's rooms in its order, each once; a dead member contributes nothing.
    let party: Vec<i32> = paragon_script::members_in_order(&script.0)
        .into_iter()
        .filter(|&m| script.0.get(m).is_some_and(|o| o.active) && !script.0.creature_dead(m))
        .filter_map(|m| ground.room_of(&script.0, m))
        .fold(Vec::new(), |mut v, r| {
            if !v.contains(&r) {
                v.push(r);
            }
            v
        });
    if party.is_empty() {
        // No party in a room (a level shown alone, or a load not finished): everything is shown.
        vis.engaged = false;
        vis.hidden.clear();
        return;
    }
    // The flag +0x608: a door registered or its state set.
    let doors = doors_of(&script, &install, &objects, &mut kinds);
    let signature = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut keyed: Vec<_> = doors.iter().map(|d| (d.pair, d.blocks)).collect();
        keyed.sort_unstable();
        keyed.hash(&mut h);
        h.finish()
    };
    if signature != vis.doors_signature {
        vis.doors_signature = signature;
        vis.dirty = true;
    }
    if party != vis.last_party || vis.dirty {
        vis.dirty = false;
        vis.last_party.clone_from(&party);
        let blocked = |a: i32, b: i32| pair_blocked(&doors, a, b);
        let view = {
            let graph = Graph {
                sees: &vis.sees,
                connects: &vis.connects,
            };
            rooms_in_view(&graph, &blocked, &party)
        };
        debug!("rooms: party in {party:?}, in view {view:?}");
        for r in &view {
            if !vis.seen_list.contains(r) {
                vis.seen_list.push(*r);
            }
        }
        let rooms: Vec<i32> = vis.sees.keys().copied().collect();
        for room in rooms {
            let state = if view.contains(&room) {
                IN_VIEW
            } else if vis.seen_list.contains(&room) {
                SEEN_BEFORE
            } else {
                NEVER_SEEN
            };
            vis.state.insert(room, state);
        }
        if let Ok(mut c) = CURRENT.lock() {
            *c = Some(vis.seen_list.clone());
        }
    }
    // The fade: at once on the first run (loading, length 0), else a SineFade over 0.7 s toward the room's target.
    let dt = time.delta_secs();
    let first = vis.first;
    let rooms: Vec<i32> = vis.state.keys().copied().collect();
    for room in rooms {
        let target = vis.target(room);
        let fade = vis
            .dark
            .entry(room)
            .or_insert_with(|| SineFade::settled(if first { target } else { 1.0 }));
        if first {
            *fade = SineFade::settled(target);
        } else {
            fade.retarget(target);
            fade.advance(dt);
        }
    }
    vis.first = false;
    vis.engaged = true;
    // The objects of a never-seen room are not drawn. A placeable with two RoomIDs (a door between rooms) stands in both:
    // it is hidden only while neither has been seen, not by the one room its place casts into (inferred, #169: Castle
    // Cousland's main hall door, cast into the unseen hall, was neither drawn nor clickable from the corridor).
    let mut hidden = HashSet::new();
    let never = |room: i32| vis.state.get(&room) == Some(&NEVER_SEEN);
    // Once, not per object: each is a walk over every object of the world (#333).
    let members = paragon_script::party_members(&script.0);
    for object in &objects {
        let rooms = script
            .0
            .get(object.0)
            .and_then(|o| Some((*o.state.get(ROOM_1)?, *o.state.get(ROOM_2)?)))
            .filter(|&(a, b)| a >= 0 && b >= 0 && a != b);
        let unseen = match rooms {
            Some((a, b)) => never(a) && never(b),
            None => ground.room_of(&script.0, object.0).is_some_and(never),
        };
        if unseen && !members.contains(&object.0) {
            hidden.insert(object.0);
        }
    }
    vis.hidden = hidden;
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

#[allow(clippy::too_many_arguments)]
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
    // Show(false) of a never-seen room.
    for (node, mut visibility) in &mut nodes {
        let wanted = if vis.state_of(node.0) == Some(NEVER_SEEN) {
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
        let enhanced = materials.enhanced.clone();
        materials.enhanced = standard_copy(&mut look, &mut standards, room, &enhanced);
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

#[cfg(test)]
mod tests {
    #[test]
    fn the_sine_fade_eases_from_one_end_to_the_other() {
        assert_eq!(SineFade::ease(1.0, 0.0, 0.0), 1.0);
        assert!((SineFade::ease(1.0, 0.0, 0.5) - 0.5).abs() < 1e-6);
        assert!(SineFade::ease(1.0, 0.0, 1.0).abs() < 1e-6);
        // Slower at the ends than a straight line.
        assert!(SineFade::ease(0.0, 1.0, 0.1) < 0.1);
    }

    #[test]
    fn a_cut_shows_every_room_at_once_and_leaves_the_seen_list_for_the_resume() {
        let mut vis = super::RoomVisibility::default();
        vis.sees.insert(1, vec![]);
        vis.sees.insert(2, vec![]);
        vis.seen_list = vec![1];
        vis.state.insert(1, super::SEEN_BEFORE);
        vis.state.insert(2, super::NEVER_SEEN);
        vis.dark.insert(1, super::SineFade::settled(0.7));
        vis.dark.insert(2, super::SineFade::settled(1.0));
        vis.hidden.insert(9);
        super::suspend(&mut vis);
        for room in [1, 2] {
            assert_eq!(vis.state_of(room), Some(super::IN_VIEW));
            assert_eq!(vis.dark_of(room), 0.0);
        }
        assert!(vis.hidden.is_empty());
        assert_eq!(vis.seen_list, vec![1]);
        assert!(vis.dirty);
    }

    use super::*;

    fn graph(sees: &[(i32, &[i32])], connects: &[(i32, &[i32])]) -> (HashMap<i32, Vec<i32>>, HashMap<i32, Vec<i32>>) {
        (
            sees.iter().map(|(r, s)| (*r, s.to_vec())).collect(),
            connects.iter().map(|(r, s)| (*r, s.to_vec())).collect(),
        )
    }

    #[test]
    fn a_neighbour_without_connections_is_seen_through_any_door() {
        let (sees, connects) = graph(&[(1, &[2]), (2, &[])], &[]);
        let g = Graph {
            sees: &sees,
            connects: &connects,
        };
        assert_eq!(rooms_in_view(&g, &|_, _| true, &[1]), vec![1, 2]);
    }

    #[test]
    fn a_walk_over_connections_stops_at_a_door_that_blocks() {
        // 1 sees 2 and 3; 2 connects to 3 and 1: 3 is behind 2.
        let (sees, connects) = graph(
            &[(1, &[2, 3]), (2, &[1, 3]), (3, &[1, 2])],
            &[(1, &[2]), (2, &[1, 3]), (3, &[2])],
        );
        let g = Graph {
            sees: &sees,
            connects: &connects,
        };
        let shut = |a: i32, b: i32| (a.min(b), a.max(b)) == (2, 3);
        assert_eq!(rooms_in_view(&g, &shut, &[1]), vec![1, 2]);
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[1]), vec![1, 2, 3]);
    }

    #[test]
    fn a_room_passed_through_must_be_seen_by_the_origin() {
        // 3 is reached only through 2, which 1 does not see.
        let (sees, connects) = graph(&[(1, &[3]), (2, &[]), (3, &[])], &[(1, &[2]), (2, &[3]), (3, &[2])]);
        let g = Graph {
            sees: &sees,
            connects: &connects,
        };
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[1]), vec![1]);
    }

    /// The perception's room walk (#213): a hostile in a room behind a closed registered door is not reached; the same
    /// door open, or a second door of the pair open, lets the walk through (0x00686A70's step).
    #[test]
    fn a_closed_registered_door_stops_the_hostiles_room_walk() {
        // The tower basement's 1291 and 1278: each sees the other, connected through a door of the pair (1278, 1291).
        let (sees, connects) = graph(&[(1291, &[1278]), (1278, &[1291])], &[(1291, &[1278]), (1278, &[1291])]);
        let g = Graph {
            sees: &sees,
            connects: &connects,
        };
        let closed = [Door {
            pair: (1278, 1291),
            blocks: true,
        }];
        assert!(!room_test(&g, &|a, b| pair_blocked(&closed, a, b), 1291, 1278));
        let open = [Door {
            pair: (1278, 1291),
            blocks: false,
        }];
        assert!(room_test(&g, &|a, b| pair_blocked(&open, a, b), 1291, 1278));
        let one_open = [
            Door {
                pair: (1278, 1291),
                blocks: true,
            },
            Door {
                pair: (1278, 1291),
                blocks: false,
            },
        ];
        assert!(room_test(&g, &|a, b| pair_blocked(&one_open, a, b), 1291, 1278));
        // No door registered for the pair: the step is taken.
        assert!(room_test(&g, &|a, b| pair_blocked(&[], a, b), 1291, 1278));
    }
}
