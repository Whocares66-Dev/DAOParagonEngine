//! Shared fixtures for the ground scene tests.

use super::placeables::bound_actor;
use super::queries::SAFE_FLAG_MASK;
use super::walking::{LIFT, RAY2_LIFT, WALK_MASK, WALKABLE};
use super::*;
use crate::scripting::install_data::InstallData;
use crate::vector::ToCore;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{Collision, Index, TreeActor};
use paragon_core::ai::movement::controller;
use paragon_core::ai::pathfinding::placement::WALK_SEGMENT_LIFT;
use paragon_core::game::traps::{PlaceableShape, TRIGGER_MARGIN};
use paragon_core::input::pick::{NONWALKABLE, SELECTION};
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::World;
use paragon_core::world::objects::placeables::Shapes;
use paragon_core::world::placement::{Controller, RAY_LIFT};
use paragon_core::world::rooms::{LAYOUT_CHUNK, RoomMask};
use paragon_core::world::state::object::ObjectType;
use std::collections::HashSet;
use std::sync::Arc;

mod placeables;
mod queries;
mod rooms;
mod scene;
mod walking;

fn scene(sees: &[(i32, &[i32])]) -> Ground {
    scene_of(true, sees)
}

/// A scene whose layout lists the rooms of `sees` in its order, each with its visibility list read.
fn scene_of(chunked: bool, sees: &[(i32, &[i32])]) -> Ground {
    let list: Vec<i32> = sees.iter().map(|(r, _)| *r).collect();
    layout(chunked, &list, sees)
}

/// A scene as the area's load leaves it: `list` the layout's room list in order, `read` the visibility list of each
/// room whose `.rml` was read.
fn layout(chunked: bool, list: &[i32], read: &[(i32, &[i32])]) -> Ground {
    let sees = read.iter().map(|(r, s)| (*r, s.to_vec())).collect();
    Ground::of(Collision::new(), false, chunked, list, (sees, HashMap::default()), None)
}

/// An empty scene whose static physics is loaded or not (the exe's +0x18B, `IsStaticPhysicsLoaded` 0x0082D7E0).
fn tree_scene(static_physics: bool) -> Ground {
    let mut ground = scene_of(false, &[]);
    Arc::get_mut(&mut ground.0)
        .expect("the scene's only holder")
        .static_physics = static_physics;
    ground
}

/// A tree at `at`, unturned and unscaled, of one collision object of `kind` at `position` with `dimensions`.
fn tree(kind: i32, position: [f32; 3], dimensions: [f32; 3], at: [f32; 3]) -> TreeActor {
    let object = paragon_assets::TreeObject {
        kind,
        position,
        dimensions,
        angles: [0.0; 3],
    };
    TreeActor {
        objects: Arc::new(vec![object]),
        at,
        yaw: 0.0,
        scale: 1.0,
    }
}

/// One tree at x = 10 with a sphere of radius 1 for its collision object, which a sight ray along x meets.
fn one_tree() -> Vec<TreeActor> {
    vec![tree(0, [0.0; 3], [1.0, 0.0, 0.0], [10.0, 0.0, 0.0])]
}

/// Adds a placeable of `phy` and `mmh` at `at`, unturned and in the scene, as `owner`; answers its prop.
fn add(g: &Ground, owner: u32, phy: &[u8], mmh: &[u8], at: [f32; 3], blocks_sight: bool) -> u32 {
    g.add_placeable(owner, phy, mmh, at, [0.0, 0.0, 0.0, 1.0], true, blocks_sight)
        .expect("a prop")
}

/// Fixture: a post's half height; a post is 2 cm square and twice this tall.
const POST_HALF: f32 = 1.0;

/// Adds a thin post whose foot stands at `at`: a tree's box (the tree mask 0x01001020 shares 0x20 with the walk
/// line's 0x24; Nonwalkable, never ground).
fn add_post(g: &Ground, at: [f32; 3]) {
    let post = tree(2, [0.0, 0.0, POST_HALF], [0.01, 0.01, POST_HALF], at);
    assert_eq!(g.add_trees(&[post]), 1);
}

const TREE_RAY: ([f32; 3], [f32; 3]) = ([0.0, 0.0, 0.0], [20.0, 0.0, 0.0]);

/// An area and, in it, creature a at the origin and creature b `apart` along x.
fn two_apart(apart: f32) -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO.core());
    let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO.core());
    let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(apart, 0.0, 0.0).core());
    (w, a, b)
}

fn two() -> (World, u32, u32) {
    two_apart(5.0)
}

/// Fixture: the ray's height before the lift.
const RAY_HEIGHT: f32 = 1.2;

/// Fixture: how far the ray runs.
const REACHED: f32 = 20.0;

/// Fixture: where the test's box stands.
const BOX_AT: f32 = 10.0;

/// Fixture: how far beside the box a clear ray runs.
const ASIDE: f32 = 30.0;

/// Fixture: the prop's object id.
const PROP: u32 = 7;

/// Fixture: how far to either side of the box a lift test's segment runs along x.
const ACROSS: f32 = 5.0;

/// Fixture: the creature controllers' group, the hit flag 0x10 that 0x0067D0C4 tests.
const CREATURE_GROUP: u32 = 0x10;

/// The tag of the estate's kitchen door (#580), `genip_door_fer_lrg` (appearance 7, `PLC_LrgFerDrB_01_0`), and the
/// estate it stands in (layout den401d).
const KITCHEN_DOOR: &str = "genip_door_fer_lrg2";

const ESTATE: &str = "den211ar_arl_eamon_estate_1";

/// StateCnt_Door's rows: 0 Closed_Unlocked (BlockVis 1), 2 Open (BlockVis 0).
const DOOR_SHUT: i32 = 0;

const DOOR_OPEN: i32 = 2;

/// The kitchen walk: from the hall along the stuck hero's line (#580, y -7.941) to well inside the kitchen, and how
/// near its end the walker is to have arrived.
const LINE_Y: f32 = -7.941;

const FROM_X: f32 = 3.1;

const TO_X: f32 = 0.5;

const ARRIVED: f32 = 0.1;

/// The kitchen door's leaf plane, the door's x.
const LEAF_X: f32 = 2.006;

/// A run's frame, a thirtieth of a second, the step it takes at 6 m/s, and frames enough for the walk twice.
const RUN_FRAME: f32 = 1.0 / 30.0;

const RUN_STEP: f32 = 0.2;

const RUN_FRAMES: usize = 60;

/// The hero's controller: 1.8 m tall, the party's 0.35 m radius.
const HERO_HEIGHT: f32 = 1.8;

const HERO_RADIUS: f32 = 0.35;

/// The estate and its kitchen door as the area places it, with the door's appearance.
fn kitchen_door(install: &Index) -> (crate::world::area::Area, crate::world::area::Placed, i32) {
    let area = crate::world::area::Area::read(install, ESTATE).expect("the estate");
    let door = area
        .placeables
        .iter()
        .find(|p| p.tag == KITCHEN_DOOR)
        .expect("the kitchen door")
        .clone();
    let appearance = crate::world::area::placeable_appearance(install, &door.template).expect("its appearance");
    (area, door, appearance)
}

/// The kitchen door made in `w`, in `area`, active, at its place and facing, with no BaseType byte given; and its
/// facing.
fn add_kitchen_door(w: &mut World, door: &crate::world::area::Placed, appearance: i32, area: u32) -> (u32, f32) {
    let id = w.add(ObjectType::Placeable, &door.tag, &door.template, area, door.at.core());
    w.model_state_mut(id).unwrap().appearance = appearance;
    w.activity_mut(id).unwrap().active = true;
    let facing = door.turn.to_euler(EulerRot::XYZ).2.to_degrees();
    w.place_mut(id).unwrap().set_facing(facing);
    assert_eq!(w.placeable(id).unwrap().base_type, None, "no byte given");
    (id, facing)
}

/// The hero's capsule run along the kitchen line from the hall over `ground`: the x it ends at.
fn kitchen_walk(ground: &Ground, floor_above: f32) -> f32 {
    let floor = ground.height([FROM_X, LINE_Y, floor_above]);
    let mut feet = [FROM_X, LINE_Y, floor];
    let mut slide = controller::Slide(0.0);
    for _ in 0..RUN_FRAMES {
        let here = Vec2::new(feet[0], feet[1]);
        let step = here + (Vec2::new(TO_X, LINE_Y) - here).clamp_length_max(RUN_STEP);
        let capsule = Controller::new(HERO_HEIGHT, HERO_RADIUS);
        feet = ground
            .controller_step(feet, step.to_array(), capsule, &[], &mut slide, RUN_FRAME)
            .feet
            .to_array();
    }
    feet[0]
}

/// Puts each creature in a room, as [`Ground::room_of`] would have cast it at its place.
fn put(g: &Ground, w: &World, rooms: &[(u32, i32)]) {
    let mut kept = g.0.rooms.lock().unwrap();
    for &(id, room) in rooms {
        kept.insert(id, (w.place(id).unwrap().position, Some(room)));
    }
}

/// An indoor scene as `LoadInteriorRooms` 0x005C8F90 leaves it: `rooms` the layout's list in order, `read` the
/// visibility list of each room whose `.rml` was read.
fn interior(rooms: &[i32], read: &[(i32, &[i32])]) -> Ground {
    layout(false, rooms, read)
}

/// From `at` to `to` as a walker gets there: by the ray at `to` (`None`), or by its controller (`Some`), stepped
/// 0.1 m a frame from where its feet are, as walk.rs steps it, at most as many frames as the way needs and five
/// more.
fn walk_to(ground: &Ground, at: [f32; 3], to: [f32; 2], capsule: Option<Controller>) -> [f32; 3] {
    let Some(capsule) = capsule else {
        return [to[0], to[1], ground.walk_height(at, to)];
    };
    let mut feet = at;
    let mut slide = controller::Slide::default();
    let frames = ((to[0] - at[0]).hypot(to[1] - at[1]) / 0.1).ceil() as u32 + 5;
    for _ in 0..frames {
        let way = [to[0] - feet[0], to[1] - feet[1]];
        let left = way[0].hypot(way[1]);
        if left < 1e-4 {
            break;
        }
        let pace = left.min(0.1);
        let next = [feet[0] + way[0] / left * pace, feet[1] + way[1] / left * pace];
        feet = ground
            .controller_step(feet, next, capsule, &[], &mut slide, 1.0 / 30.0)
            .feet
            .to_array();
    }
    feet
}

/// An empty scene but for one post ([`add_post`]) standing at `at` on z 0.
fn post(at: [f32; 2]) -> Ground {
    let g = scene(&[]);
    add_post(&g, [at[0], at[1], 0.0]);
    g
}

/// The foot of the Circle tower's first stair (lak303d), on its floor.
const TOWER_FLOOR: [f32; 2] = [4.017, 3.053];

/// The Circle tower's first floor, its own scene (a room once cast is kept by the scene, so a test that casts reads
/// its own); none where the game is not installed.
fn tower() -> Option<(Arc<Index>, Ground)> {
    let install = crate::test_support::install()?;
    let ground = Ground::read(&install, "lak303d");
    Some((install, ground))
}

/// An area and, in it, a creature and a waypoint at `at`.
fn creature_and_waypoint(at: [f32; 3]) -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO.core());
    let creature = w.add(ObjectType::Creature, "c", "c", area, CoreVec3::from_array(at));
    w.model_state_mut(creature).unwrap().appearance = 1;
    let waypoint = w.add(ObjectType::Waypoint, "w", "w", area, CoreVec3::from_array(at));
    (w, creature, waypoint)
}

/// A creature's `GetHeight(0)` as the install gives it (`CCCreature::GetHeight` 0x006A1A30), once its appearance is
/// sized as its template's read sizes it (`CAppearance::SizeFromAprBase` 0x00748A40).
fn creature_height(install: &Index, w: &mut World, id: u32) -> f32 {
    let data = InstallData::new(install, None);
    paragon_core::world::creature::appearance::size_from_apr_base(w, &data, id);
    paragon_core::world::objects::get_height(w, &data, id, true)
}

/// A z at the tower's floor spot where the room a point there finds differs from the one a point `h` above it
/// finds: under the floor, where only the raised point is over it.
fn where_a_raise_of(g: &Ground, h: f32) -> f32 {
    let [x, y] = TOWER_FLOOR;
    let floor = g.height([x, y, 1.0]);
    (0..140)
        .map(|i| floor + 1.0 - i as f32 * 0.05)
        .find(|&z| g.room_at([x, y, z]) != g.room_at([x, y, z + h]))
        .expect("a z under the floor where the raise changes the room")
}

/// A GFF4 field's flag: a list (DAOLib dao/core/Gff4.h `kList`).
const GFF_LIST: u32 = 0x8000;

/// A GFF4 field's flag: a struct (Gff4.h `kStruct`).
const GFF_STRUCT: u32 = 0x4000;

/// GFF4 types (Gff4.h `Type`): U8, U32, Vector3.
const GFF_U8: u32 = 0;

const GFF_U32: u32 = 4;

const GFF_VECTOR3: u32 = 10;

/// The `.phy` fields DAOLib's `ShapesOf` reads (dao/core/Collision.cpp): a node's children, a shape's type,
/// position, Placeables flag and type struct, a box's half-extents.
const PHY_CHILDREN: u32 = 6999;

const PHY_SHAPE_TYPE: u32 = 6058;

const PHY_SHAPE_POSITION: u32 = 6061;

const PHY_MASK_PLACEABLES: u32 = 6067;

const PHY_TYPE_STRUCT: u32 = 6998;

const PHY_BOX_DIM: u32 = 6071;

/// A `.phy` shape's type: a sphere, a box (DAOLib `Kind::Sphere`, `Kind::Box`).
const PHY_SPHERE: u32 = 1;

pub(super) const PHY_BOX: u32 = 2;

/// Fixture: each test box's half-extent.
const HALF_EXTENT: f32 = 0.5;

/// Fixture: the creature's controller.
const CAPSULE: Controller = Controller {
    radius: 0.3,
    height: 1.0,
    above: 0.8,
};

/// Fixture: the placeable's object id.
const OWNER: u32 = 7;

/// A `.phy` as the game lays one out: the top node's children are actors (`cobj`), each holding one box of the
/// Placeables group at its position, half-extent `HALF_EXTENT` on every axis.
fn phy_of_actors(boxes: &[[f32; 3]]) -> Vec<u8> {
    phy_of_shapes(&boxes.iter().map(|&at| (PHY_BOX, at, true)).collect::<Vec<_>>())
}

/// [`phy_of_actors`] with each shape's type and Placeables flag (MMHShapeCollisionMaskPlaceables) given: a shape
/// without the flag has no mask at all, and one of another type keeps the box's struct, which its type passes over.
fn phy_of_shapes(shapes: &[(u32, [f32; 3], bool)]) -> Vec<u8> {
    phy_with_box_dimensions(shapes, PHY_MASK_PLACEABLES, [HALF_EXTENT; 3])
}

pub(super) fn phy_with_box_dimensions(
    shapes: &[(u32, [f32; 3], bool)],
    mask_field: u32,
    dimensions: [f32; 3],
) -> Vec<u8> {
    type Field = (u32, u32, u32);
    let templates: [(&[u8; 4], u32, &[Field]); 4] = [
        (b"ROOT", 4, &[(PHY_CHILDREN, 1 | ((GFF_LIST | GFF_STRUCT) << 16), 0)]),
        (b"cobj", 4, &[(PHY_CHILDREN, 2 | ((GFF_LIST | GFF_STRUCT) << 16), 0)]),
        (
            b"shap",
            32,
            &[
                (PHY_SHAPE_TYPE, GFF_U32, 0),
                (PHY_SHAPE_POSITION, GFF_VECTOR3, 4),
                (mask_field, GFF_U8, 16),
                (PHY_TYPE_STRUCT, 3 | (GFF_STRUCT << 16), 20),
            ],
        ),
        (b"boxs", 12, &[(PHY_BOX_DIM, GFF_VECTOR3, 0)]),
    ];
    let mut data = Vec::new();
    let u32s = |d: &mut Vec<u8>, v: u32| d.extend_from_slice(&v.to_le_bytes());
    u32s(&mut data, 4);
    u32s(&mut data, shapes.len() as u32);
    let shapes_at = 8 + 4 * shapes.len();
    for i in 0..shapes.len() {
        u32s(&mut data, (shapes_at + i * 36) as u32);
    }
    for (kind, at, placeables) in shapes {
        u32s(&mut data, 1);
        u32s(&mut data, *kind);
        for v in at {
            data.extend_from_slice(&v.to_le_bytes());
        }
        data.extend_from_slice(&[u8::from(*placeables), 0, 0, 0]);
        for half in dimensions {
            data.extend_from_slice(&half.to_le_bytes());
        }
    }
    let mut b = b"GFF V4.0PC  PHY V0.1".to_vec();
    b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    let mut fields_at = 28 + 16 * templates.len();
    let mut fields = Vec::new();
    for (label, size, list) in templates {
        b.extend_from_slice(label);
        b.extend_from_slice(&(list.len() as u32).to_le_bytes());
        b.extend_from_slice(&(fields_at as u32).to_le_bytes());
        b.extend_from_slice(&size.to_le_bytes());
        for (id, kind, offset) in list {
            for v in [id, kind, offset] {
                fields.extend_from_slice(&v.to_le_bytes());
            }
        }
        fields_at += 12 * list.len();
    }
    b.extend_from_slice(&fields);
    let data_at = b.len() as u32;
    b[24..28].copy_from_slice(&data_at.to_le_bytes());
    b.extend_from_slice(&data);
    b
}

/// Query helper for box trigger-twin overlaps via [`Ground::placeable_contacts_into`].
fn twin_overlaps(g: &Ground, feet: [f32; 3], wanted: impl FnMut(u32) -> bool) -> HashSet<(u32, u32)> {
    let mut at_end = Vec::new();
    let mut swept = Vec::new();
    g.placeable_contacts_into(CAPSULE, feet, feet, |_| false, wanted, &mut at_end, &mut swept);
    at_end
        .into_iter()
        .filter_map(|c| match c.shape {
            PlaceableShape::Twin(idx) => Some((c.owner, idx)),
            PlaceableShape::Own(_) => None,
        })
        .collect()
}

/// Query helper for own-shape overlaps via [`Ground::placeable_contacts_into`].
fn own_overlaps(g: &Ground, feet: [f32; 3], wanted: impl FnMut(u32) -> bool) -> HashSet<(u32, u32)> {
    let mut at_end = Vec::new();
    let mut swept = Vec::new();
    g.placeable_contacts_into(CAPSULE, feet, feet, wanted, |_| false, &mut at_end, &mut swept);
    at_end
        .into_iter()
        .filter_map(|c| match c.shape {
            PlaceableShape::Own(idx) => Some((c.owner, idx)),
            PlaceableShape::Twin(_) => None,
        })
        .collect()
}

/// The trigger boxes of a placeable of `boxes` (one actor each, at the origin) a creature at `feet` overlaps.
fn triggers_met(boxes: &[[f32; 3]], feet: [f32; 3]) -> HashSet<(u32, u32)> {
    let g = scene(&[]);
    add(&g, OWNER, &phy_of_actors(boxes), &[], [0.0; 3], false);
    twin_overlaps(&g, feet, |_| true)
}

/// The group a `.phy` shape's Placeables flag puts it in: bit 2 (`shr edx, 2; test dl, 1` at 0x005D1F13).
const PLACEABLES_GROUP: u32 = 0x4;

/// A scene holding, for each `(owner, at)`, a placeable of one box of half-extent `HALF_EXTENT` centred at `at`.
fn boxes_at(placed: &[(u32, [f32; 3])]) -> Ground {
    let g = scene(&[]);
    for &(owner, at) in placed {
        add(&g, owner, &phy_of_actors(&[[0.0; 3]]), &[], at, true);
    }
    g
}

/// Fixture: a segment along x, from the origin to 20 m out.
const SEGMENT: ([f32; 3], [f32; 3]) = ([0.0; 3], [20.0, 0.0, 0.0]);

/// A scene, chunked or not, holding for each `(top, groups)` a box of half-extent `HALF_EXTENT` under the origin's
/// column whose top face is at `top`, its shape in `groups`.
fn floors(chunked: bool, boxes: &[(f32, u32)]) -> Ground {
    let g = scene_of(chunked, &[]);
    for (i, &(top, groups)) in boxes.iter().enumerate() {
        let prop = add(
            &g,
            OWNER + i as u32,
            &phy_of_actors(&[[0.0; 3]]),
            &[],
            [0.0, 0.0, top - HALF_EXTENT],
            true,
        );
        g.0.collision.write().unwrap().set_prop_mask(prop, Some(groups));
    }
    g
}

/// GroundHeight's z at the origin's column from `z`, none where it finds no ground.
fn ground_z(g: &Ground, z: f32) -> Option<f32> {
    g.ground_height([0.0, 0.0, z]).map(|h| h.point[2])
}

fn near(a: Option<f32>, b: f32) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-3)
}

/// Fixture: a box's centre height for the ground trace tests.
const BOX_HIGH: f32 = 5.0;

/// Fixture: a lower box's centre height.
const BOX_LOW: f32 = 1.0;

/// Fixture: how many boxes the cap's test lines up, more than the cast keeps.
const MANY_BOXES: u32 = 40;

/// Fixture: the first of their owners' ids.
const FIRST_OWNER: u32 = 100;

/// Fixture: the spacing of the boxes along the ray.
const SPACING: f32 = 2.0;

/// Fixture: a distance past any camera's far plane.
const BEYOND_FAR: f32 = 5000.0;

/// Fixture: the sound query's mask (`SoundOcclusionCache::Query` pushes 0x1024 at 0x00A2C847).
const SOUND_QUERY_MASK: u32 = 0x1024;

/// Fixture: how far along x a walk test's line runs to either side of the origin.
const WALK_REACH: f32 = 5.0;

/// The walk line along x from -`WALK_REACH` to `WALK_REACH` at z 0, with no side lines and no clearance, in a scene
/// of one box centred at `at`.
fn walks_past(at: [f32; 3]) -> bool {
    let g = boxes_at(&[(OWNER, at)]);
    g.walk_line(
        Vec3::new(-WALK_REACH, 0.0, 0.0),
        Vec3::new(WALK_REACH, 0.0, 0.0),
        0.0,
        WALK_SEGMENT_LIFT,
        0.0,
    )
}

/// The centre walk line (no side lines) along x from (-`WALK_REACH`, 0, 0) to (`WALK_REACH`, 0, 0) with
/// `clearance`, in a scene of the placeable boxes centred at `floors` (ground: walkable) and thin posts at x = 0, y
/// = 0 whose feet stand at each z of `posts` (trees: Nonwalkable, never ground, but met by the walk's mask 0x24).
fn walks_over(floors: &[[f32; 3]], posts: &[f32], clearance: f32) -> bool {
    let g = boxes_at(&floors.iter().map(|&at| (OWNER, at)).collect::<Vec<_>>());
    for &z in posts {
        add_post(&g, [0.0, 0.0, z]);
    }
    g.walk_line(
        Vec3::new(-WALK_REACH, 0.0, 0.0),
        Vec3::new(WALK_REACH, 0.0, 0.0),
        0.0,
        WALK_SEGMENT_LIFT,
        clearance,
    )
}

impl Ground {
    /// A walkable box with its top face through the origin.
    pub(crate) fn test_slope(angle: f32) -> Self {
        let ground = Self::empty_static();
        let turn = Quat::from_rotation_y(angle);
        let centre = turn * (Vec3::NEG_Z * HALF_EXTENT);
        let phy = phy_with_box_dimensions(
            &[(PHY_BOX, [0.0; 3], true)],
            PHY_MASK_PLACEABLES,
            [10.0, 10.0, HALF_EXTENT],
        );
        let prop = ground
            .add_placeable(OWNER, &phy, &[], centre.to_array(), turn.to_array(), true, false)
            .unwrap();
        ground.0.collision.write().unwrap().set_prop_mask(prop, Some(WALKABLE));
        ground
    }
}
