//! A light as a model's node, and what it is worth to a body: its score.
//!
//! A light is a node of a model (`GraphicsStructures::ObjectNodeLight`, constructor 0x0053CAF0), of one of three kinds:
//! a point light (a torch, a figure's fill, an effect's glow), an ambient light (a room's flat colour) or a probe (a
//! place whose baked irradiance and reflection cube light what is near it). Each kind has its own `Score` (the node's
//! slot 33), which the choice of a group ranks the lights of a list by, for one body at a time:
//! 1. the room test: a light of one room lights only bodies of its room, or of the rooms its room's list names;
//! 2. the kind's score: a point light by how far inside its reach the body is, a probe by its nearness, an ambient
//!    light by its brightness.
//!
//! A light's values over time (a clip's colour, a cutscene's radius, a flicker) are written into the node by others;
//! the score reads the node as it stands. A light's flicker and its slot's fade never change its score.

use crate::scene_object::ObjectBounds;
use paragon_math::math::Vec3;
use std::collections::HashMap;

/// Whom a light is for: `MMHNodeLightAffectDomain` (the node's +0x18C), which decides the list it joins
/// (`LightManagerDefault::AddLights` 0x00464E30).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Domain {
    /// Domain 1: the figures, the renderables of class `character`.
    Figures,
    /// Any other domain (0 or 2 in the data): the level, its props, and everything not a figure.
    Level,
}

impl Domain {
    /// The domain a node's `MMHNodeLightAffectDomain` names: 1 is the figures', any other the level's.
    pub fn of(affect_domain: u32) -> Self {
        if affect_domain == 1 { Self::Figures } else { Self::Level }
    }
}

/// What kind of light a node is, with the values its kind has (`ILight::GetKind`, the interface's slot 0x10: 1, 2, 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightKind {
    /// Kind 1, `ObjectNodePointLight` (0x1C0 bytes).
    Point(PointLight),
    /// Kind 2, `ObjectNodeAmbientLight`: a colour that every body of its list may take whole.
    Ambient { colour: [f32; 4] },
    /// Kind 3, `ObjectNodeLightProbe`: a place; its irradiance and cube are the host's to bind.
    Probe,
}

/// A point light's values (`ObjectNodePointLight`, read at 0x0053D280 and in `LightState::Fill` 0x0046B260).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLight {
    /// Its colour (+0x1A0), the rgb a clip's channel 24 writes and a cutscene's colour action sets.
    pub colour: [f32; 4],
    /// Its radius (+0x1B0), the reach before a body's own size: a clip's channel 25 and a cutscene's radius action
    /// write it.
    pub radius: f32,
    /// Its intensity (+0x1B4): 1 from the constructor (0x0053CCFB), set by a cutscene's intensity action.
    pub intensity: f32,
    /// Its flicker multiplier (+0x1BC): 1 from the constructor, then what its wave writes (see [`super::flicker`]).
    pub flicker: f32,
    /// Whether its blueprint is static (`ObjectNodePointLight::IsStatic`): a static light competes for the static
    /// places, any other for the dynamic ones (`AddLights` 0x00464E30).
    pub is_static: bool,
    /// Its blueprint's version (+0x197): the second key of the order, and which score it has (see [`point_score`]).
    pub version: u8,
}

impl PointLight {
    /// A point light of the blueprint's colour, radius, staticness and version, its intensity and flicker at the
    /// constructor's 1 (`ObjectNodePointLight` 0x0053CCA0; `ObjectNodePointLightBlueprint::Instantiate` 0x0055FAC0
    /// copies the blueprint's values).
    pub fn new(colour: [f32; 4], radius: f32, is_static: bool, version: u8) -> Self {
        Self {
            colour,
            radius,
            intensity: 1.0,
            flicker: 1.0,
            is_static,
            version,
        }
    }
}

/// A light of the scene: a node of a model that has entered it.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneLight {
    pub kind: LightKind,
    /// Its place in the level's space.
    pub place: Vec3,
    pub domain: Domain,
    /// The room its model was placed in (+0x188, the room's id at +0x168); none for a light with no room.
    pub room: Option<i32>,
    /// Its id (MMHID, +0x190; -1 from the constructor), which a light subset lists.
    pub id: i32,
    /// Whether it may be occluded (+0x195): such a light lights only a body whose light subset lists its id.
    pub occludable: bool,
    /// The owner's tint its colour is multiplied by, for a light that takes it (+0x196 set: an effect's light, whose
    /// tint is the owner's +0x2D4, `ObjectNodeLight::Color` 0x0053CD90); [`NO_TINT`] for any other.
    pub tint: [f32; 4],
    /// The priority mark (+0x194, `ObjectNodeLight::MarkPriority` 0x0053CC30): a cutscene actor's model's lights, first
    /// of any order for the rest of their life.
    pub priority: bool,
    /// Whether its model is shown (the owner's slot 0xA4, bit 1, read at 0x00463F1F): a hidden model's dynamic light
    /// scores nothing.
    pub shown: bool,
}

/// The id a node has until its blueprint gives one (the constructor's -1, 0x0053CAF0).
pub const NO_ID: i32 = -1;
/// The tint of a light that takes none: its colour as stored.
pub const NO_TINT: [f32; 4] = [1.0; 4];

impl SceneLight {
    /// A light of that kind at that place, for that domain and room, with no id, not occludable, untinted, unmarked and
    /// shown: what a layout's node is.
    pub fn new(kind: LightKind, place: Vec3, domain: Domain, room: Option<i32>) -> Self {
        Self {
            kind,
            place,
            domain,
            room,
            id: NO_ID,
            occludable: false,
            tint: NO_TINT,
            priority: false,
            shown: true,
        }
    }

    /// `ObjectNodeLight::Color` (0x0053CD90): the light's colour times its owner's tint (an effect's light; 1 for any
    /// other). An ambient light's is its colour; a probe has none.
    pub fn colour(&self) -> [f32; 4] {
        let colour = match self.kind {
            LightKind::Point(point) => point.colour,
            LightKind::Ambient { colour } => colour,
            LightKind::Probe => [0.0; 4],
        };
        std::array::from_fn(|i| colour[i] * self.tint[i])
    }

    /// The point light's values, for a point light.
    pub fn point(&self) -> Option<&PointLight> {
        match &self.kind {
            LightKind::Point(point) => Some(point),
            _ => None,
        }
    }

    /// The point light's values to write, for a point light.
    pub fn point_mut(&mut self) -> Option<&mut PointLight> {
        match &mut self.kind {
            LightKind::Point(point) => Some(point),
            _ => None,
        }
    }

    /// The light's score for `body` (the kind's `Score`, the node's slot 33): 0 is none. See the module's head.
    pub fn score(&self, body: &Body, rooms: &RoomLights) -> f32 {
        match &self.kind {
            // `ObjectNodeAmbientLight::Score` 0x0053D040: no room test.
            LightKind::Ambient { colour } => brightness([
                colour[0] * self.tint[0],
                colour[1] * self.tint[1],
                colour[2] * self.tint[2],
                colour[3] * self.tint[3],
            ]),
            _ if !rooms.passes(self.room, body.room)
                && !body.second_room.is_some_and(|room| rooms.passes(self.room, Some(room))) =>
            {
                0.0
            }
            LightKind::Point(point) => point_score_tinted(point, self.tint, self.place, body),
            LightKind::Probe => probe_score(self.place, body.centre),
        }
    }
}

/// A body a light is chosen for: a drawn thing's bounding sphere and its room (`BoundsOf` 0x00462520 and the
/// renderable's slot 0x6C), in the level's space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub centre: Vec3,
    pub radius: f32,
    /// None for a body in no room (-1), which every light passes.
    pub room: Option<i32>,
    /// A placeable spanning two rooms (owner flag 0x100000, ChooseForLevel 0x0046437E).
    /// Score tries the second room only if the first failed (0x0053D32D). An absent
    /// second room must never turn a failed first check into an unrestricted one.
    pub second_room: Option<i32>,
}

impl Body {
    /// `BoundsOf` (0x00462520) for a state of the whole model (`useOwnerBounds`, which `ObjectBlueprint::Instantiate`
    /// 0x00568590 sets on the one state of an object with flag 0x100): the owner's world bounding sphere (its slot 47,
    /// `GetWorldBoundingSphere` 0x00545540), or where it makes none, the owner's place (slot 13, `GetPlace`
    /// 0x0054F8C0, over its w) and a radius of 0.
    pub fn of_object(object: &mut ObjectBounds, room: Option<i32>) -> Self {
        let (centre, radius) = object.world_bounding_sphere().unwrap_or((object.place, 0.0));
        Self {
            centre,
            radius,
            room,
            second_room: None,
        }
    }
}

/// Direct lookup limit for non-negative room ids; larger or negative ids use the sorted sparse list.
const DENSE_ROOM_LIMIT: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RoomReach {
    #[default]
    OwnOnly,
    Every,
    Listed {
        start: u32,
        len: u32,
    },
}

/// The rooms' light lists: each room's `EnvRoomLightVisList` (field 3164, `CRoom` +0xC0, read at 0x005D3C73), the other
/// rooms its lights reach. A room with no list reaches none but its own; a list of the one entry -1 reaches every room.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomLights {
    dense: Vec<RoomReach>,
    sparse: Vec<(i32, RoomReach)>,
    targets: Vec<i32>,
}

/// The one entry of a room's list that reaches every room (`CMP dword ptr [...], -1` in 0x0053D210).
const EVERY_ROOM: i32 = -1;

impl RoomLights {
    pub fn new(lists: HashMap<i32, Vec<i32>>) -> Self {
        if lists.is_empty() {
            return Self::default();
        }
        let mut entries: Vec<(i32, Vec<i32>)> = lists.into_iter().collect();
        entries.sort_unstable_by_key(|&(room, _)| room);
        let mut dense_len = 0usize;
        let mut sparse_count = 0usize;
        let mut total_targets = 0usize;
        for (room, list) in &entries {
            if list.is_empty() {
                continue;
            }
            if list.as_slice() != [EVERY_ROOM] {
                total_targets += list.len();
            }
            match usize::try_from(*room) {
                Ok(idx) if idx < DENSE_ROOM_LIMIT => dense_len = dense_len.max(idx + 1),
                _ => sparse_count += 1,
            }
        }
        let mut dense = vec![RoomReach::OwnOnly; dense_len];
        let mut sparse = Vec::with_capacity(sparse_count);
        let mut targets = Vec::with_capacity(total_targets);
        for (room, mut list) in entries {
            let reach = if list.as_slice() == [EVERY_ROOM] {
                RoomReach::Every
            } else if list.is_empty() {
                continue;
            } else {
                list.sort_unstable();
                list.dedup();
                let start = u32::try_from(targets.len()).expect("room visibility table fits u32");
                let len = u32::try_from(list.len()).expect("room visibility list fits u32");
                targets.extend_from_slice(&list);
                RoomReach::Listed { start, len }
            };
            match usize::try_from(room) {
                Ok(idx) if idx < DENSE_ROOM_LIMIT => dense[idx] = reach,
                _ => sparse.push((room, reach)),
            }
        }
        Self { dense, sparse, targets }
    }

    /// The room test (0x0053D210): whether a light of `light_room` may light a body of `body_room`. It passes for a
    /// body in no room, a light of no room, the light's own room, and a room its room's list names (every room for the
    /// list of the one entry -1).
    pub fn passes(&self, light_room: Option<i32>, body_room: Option<i32>) -> bool {
        let (Some(body), Some(light)) = (body_room, light_room) else {
            return true;
        };
        if body == light {
            return true;
        }
        let reach = match usize::try_from(light) {
            Ok(idx) if idx < self.dense.len() => self.dense[idx],
            _ => match self.sparse.binary_search_by_key(&light, |&(room, _)| room) {
                Ok(idx) => self.sparse[idx].1,
                Err(_) => RoomReach::OwnOnly,
            },
        };
        match reach {
            RoomReach::OwnOnly => false,
            RoomReach::Every => true,
            RoomReach::Listed { start, len } => {
                let start = start as usize;
                self.targets[start..start + len as usize].binary_search(&body).is_ok()
            }
        }
    }
}

/// The distance a probe's score takes in place of 0 (the float at 0x00AF7D38, loaded at 0x0053D496).
const PROBE_LEAST_DISTANCE: f32 = 1e-5;

/// `ObjectNodePointLight::Score` (0x0053D280): nothing past the light's reach, its radius plus the body's; within it,
/// by the light's version:
/// - 0: |intensity| x (reach - distance), so a stronger light and a nearer one win;
/// - 1: the share of the reach left, (reach - distance) / reach, times |intensity| and the colour's brightness
///   (`RefreshBrightness` 0x0053CE60, the mean of |r|, |g| and |b|, which `LightList::RefreshBrightness` 0x00462790
///   runs over the level's lists each frame, and `SetColor` 0x0053CE10 on any; read here from the colour as it stands,
///   the same: a figure list's is never refreshed by the frame, but the only lights whose colour changes once they
///   joined are an effect's, whose nodes are version 0 and score without it, [`super::effect`]). The reciprocal of the
///   reach is the exact one (the exe's `Math::ReciprocalNR` 0x004CB490 is an estimate with a Newton step), and so is
///   the distance (the exe's `Math::FastSqrtNoRefine` is the squared distance times the processor's `rsqrtss` estimate,
///   about 12 bits, whose low bits differ by processor make, so no one value is the exe's: lights within that of a tie
///   may rank either way);
/// - any other version scores nothing (the node's stored score, 0 from the constructor, is left as it is).
///
/// A body exactly at the reach's edge is within it. [`SceneLight::score`] checks room membership first.
pub fn point_score(light: &PointLight, colour: [f32; 4], place: Vec3, body: &Body) -> f32 {
    let reach = light.radius + body.radius;
    let squared = place.distance_squared(body.centre);
    if squared > reach * reach {
        return 0.0;
    }
    let distance = squared.sqrt();
    let intensity = light.intensity.abs();
    match light.version {
        0 => intensity * (reach - distance),
        1 => (reach - distance) / reach * intensity * brightness(colour),
        _ => 0.0,
    }
}

/// Same as [`point_score`], deferring the tint multiply until a version-1 light is actually within reach.
fn point_score_tinted(light: &PointLight, tint: [f32; 4], place: Vec3, body: &Body) -> f32 {
    let reach = light.radius + body.radius;
    let squared = place.distance_squared(body.centre);
    if squared > reach * reach {
        return 0.0;
    }
    let distance = squared.sqrt();
    let intensity = light.intensity.abs();
    match light.version {
        0 => intensity * (reach - distance),
        1 => {
            let colour = [
                light.colour[0] * tint[0],
                light.colour[1] * tint[1],
                light.colour[2] * tint[2],
                light.colour[3] * tint[3],
            ];
            (reach - distance) / reach * intensity * brightness(colour)
        }
        _ => 0.0,
    }
}

/// `ObjectNodeLightProbe::Score` (0x0053D3E0): one over the distance to the body's centre (a distance of 0 taken as
/// 1e-5), so the nearest probe wins. The root and the quotient are exact (the exe's are `Math::FastSqrt` 0x0052CFF0 and
/// an `rcpss` estimate with one Newton step, the processor's estimates, as [`point_score`] says).
pub fn probe_score(place: Vec3, centre: Vec3) -> f32 {
    let distance = place.distance(centre);
    1.0 / if distance == 0.0 {
        PROBE_LEAST_DISTANCE
    } else {
        distance
    }
}

/// A colour's brightness: the mean of |r|, |g| and |b| (`ObjectNodeAmbientLight::Score` 0x0053D040, `RefreshBrightness`
/// 0x0053CE60); alpha does not count.
pub fn brightness(colour: [f32; 4]) -> f32 {
    (colour[0].abs() + colour[1].abs() + colour[2].abs()) / 3.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `BoundsOf` (0x00462520): a figure's body shall be its object's world bounding sphere, in the room given; an
    /// object whose box makes no sphere shall be a body at its place with no radius.
    #[test]
    fn bounds_of_0x00462520_is_the_objects_sphere_or_its_place() {
        let mut figure = ObjectBounds {
            place: Vec3::new(3.0, 4.0, 0.0),
            ..ObjectBounds::instantiate([[-0.5, -0.5, 0.0, 1.0], [0.5, 0.5, 2.0, 1.0]], [])
        };
        let body = Body::of_object(&mut figure, Some(7));
        assert_eq!(body.centre, Vec3::new(3.0, 4.0, 1.0));
        assert!((body.radius - 6.0f32.sqrt() * 0.5).abs() < 1e-6, "{}", body.radius);
        assert_eq!(body.room, Some(7));
        let mut boxless = ObjectBounds {
            place: Vec3::new(3.0, 4.0, 0.0),
            ..ObjectBounds::default()
        };
        assert_eq!(
            Body::of_object(&mut boxless, None),
            Body {
                centre: Vec3::new(3.0, 4.0, 0.0),
                radius: 0.0,
                room: None,
                second_room: None,
            }
        );
    }

    #[test]
    fn room_lights_handles_dense_sparse_every_and_duplicate_entries() {
        let rooms = RoomLights::new(HashMap::from([
            (1, vec![4, 2, 4]),
            (5, vec![-1]),
            (6, vec![-1, 2]),
            (7, vec![]),
            (-3, vec![9, 1]),
            (900, vec![-1]),
            (901, vec![12, 3]),
        ]));
        assert!(rooms.passes(Some(1), Some(2)));
        assert!(rooms.passes(Some(1), Some(4)));
        assert!(!rooms.passes(Some(1), Some(3)));
        assert!(rooms.passes(Some(5), Some(999)));
        assert!(rooms.passes(Some(6), Some(2)));
        assert!(!rooms.passes(Some(6), Some(999)), "[-1, 2] is not EVERY_ROOM");
        assert!(!rooms.passes(Some(7), Some(1)));
        assert!(rooms.passes(Some(-3), Some(9)));
        assert!(!rooms.passes(Some(-3), Some(2)));
        assert!(rooms.passes(Some(900), Some(42)));
        assert!(rooms.passes(Some(901), Some(3)));
        assert!(!rooms.passes(Some(901), Some(4)));
    }
}
