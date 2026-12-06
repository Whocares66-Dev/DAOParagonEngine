//! A stage (`.stg`): the places a cutscene's actors are put at and the cameras it cuts to, in the stage's own frame. A
//! cutscene names its stage (CutsceneStageResRef, [`crate::cutscene::Cutscene::stage`]); a conversation's line sets
//! it where the area's stage list puts that tag, or at the speaker; an actor's jump to a place takes a place by its
//! tag, and a jump to a camera a camera, each placed by the stage's frame.
//!
//! Sources: the game's files (1,874 copies of `.stg` in the install's readable archives, every one GFF `V4.0` of type
//! `STG ` `V1.0` with the same three templates and fields); DAOLib's reading (`src/dao/core/Stage.cpp`, `Stage.h` at
//! daa5266); and the exe's readers of a stage, which this follows where they differ: `Stage::GetPlaceCount` to
//! `Stage::GetCameraPose` (0x007D18A0 to 0x007D1EA0, DAODecomp `src/Conversation/Cutscene.cpp`), named at each field.
//!
//! # The file
//!
//! A GFF4 ([`crate::gff4`]); the exe reads a stage from any GFF `V4.0` of more than 28 bytes, whatever its type
//! (`CutscenePlayer::GetStageBounds` 0x007D2CA0 tests `"GFF V4.0"` alone). Its top struct (STAG) holds StagePlaceList
//! (11000) and StageCameraList (11001), lists of PLAC and CAMR structs. Both have a Tag (1, String), a Position (4,
//! Vector3) and an Orientation (5, Quaternion x, y, z, w). A place has its default camera's tag (11004, String); a camera
//! its field of view (11003, F32, degrees), the tags of the places it looks from (11006) and at (11007), a list of more
//! places it looks at (11008, String: tags, which `GetCameraPose` splits on a space) and how it looks (11009, U8: 1 or 3
//! raised to the places' heights, 2 pitched from the first to the second). Where a field is absent the exe takes "", 0,
//! or the identity's turn.
//!
//! A camera's places in shot (11002, a list of tags) are read by no reader of the exe and are not given here; DAOLib
//! reads them.

use crate::bytes::ReadError;
use crate::cutscene::{slot_float, slot_floats};
use crate::gff4;
use crate::plot::slot_byte;

const TAG: u32 = 1;
const POSITION: u32 = 4;
const ORIENTATION: u32 = 5;
const PLACES: u32 = 11000;
const CAMERAS: u32 = 11001;
const CAMERA_FOV: u32 = 11003;
const PLACE_DEFAULT_CAMERA: u32 = 11004;
const LOOKING_FROM: u32 = 11006;
const LOOKING_AT_PRIMARY: u32 = 11007;
const LOOKING_AT_SECONDARY: u32 = 11008;
const LOOKING_AT_TYPE: u32 = 11009;

/// The quaternion (x, y, z, w) that turns nothing: the orientation the exe takes where a place or camera has none.
const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// A stage's places and cameras, each in the file's order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    /// StagePlaceList (11000).
    pub places: Vec<Place>,
    /// StageCameraList (11001).
    pub cameras: Vec<Camera>,
}

/// A spot an actor is put at (`Stage::GetPlacePose` 0x007D1D40).
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Tag (1): `"duncan"`.
    pub tag: String,
    /// Position (4), in the stage's frame.
    pub position: [f32; 3],
    /// Orientation (5): a quaternion (x, y, z, w) in the stage's frame.
    pub orientation: [f32; 4],
    /// StagePlaceDefaultCamera (11004): the tag of the camera that frames it (`Stage::GetPlaceDefaultCamera`
    /// 0x007D1E10).
    pub default_camera: String,
}

/// A camera the stage cuts to (`Stage::GetCameraPose` 0x007D1EA0).
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    /// Tag (1): `"group"`, `"cam2_3_2"`.
    pub tag: String,
    /// Position (4), in the stage's frame.
    pub position: [f32; 3],
    /// Orientation (5): a quaternion (x, y, z, w) in the stage's frame; the camera looks along its local +Y.
    pub orientation: [f32; 4],
    /// StageCameraFOV (11003): degrees, as the file has it.
    pub fov: f32,
    /// StageCameraLookingFrom (11006): a place's tag.
    pub looking_from: String,
    /// StageCameraLookingAtPrimary (11007): a place's tag.
    pub looking_at_primary: String,
    /// StageCameraLookingAtSecondary (11008): places' tags, one string that `GetCameraPose` splits on a space.
    pub looking_at_secondary: String,
    /// StageCameraLookingAtType (11009): as written.
    pub looking_at_type: u8,
}

impl Stage {
    /// The stage of a `.stg` file's bytes. An error for bytes that are no GFF4, for a GFF4 the exe would refuse
    /// to read one from (another version than `V4.0`; its type is not asked), and for one with no top struct.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        let file = gff4::File::parse(bytes)?;
        if file.version() != gff4::Version::V40 {
            return Err(ReadError {
                at: 4,
                what: "not a stage: the exe reads one only from GFF V4.0",
            });
        }
        let root = file.root().ok_or(ReadError {
            at: 20,
            what: "a stage with no struct template",
        })?;
        Ok(Self::of(&file, &root))
    }

    /// The stage a STAG struct of `file` holds.
    pub fn of(file: &gff4::File<'_>, root: &gff4::Struct<'_>) -> Self {
        let bytes = file.bytes();
        Self {
            places: root
                .structs(PLACES)
                .iter()
                .map(|p| {
                    let (position, orientation) = pose(bytes, p);
                    Place {
                        tag: text(p, TAG),
                        position,
                        orientation,
                        default_camera: text(p, PLACE_DEFAULT_CAMERA),
                    }
                })
                .collect(),
            cameras: root
                .structs(CAMERAS)
                .iter()
                .map(|c| {
                    let (position, orientation) = pose(bytes, c);
                    Camera {
                        tag: text(c, TAG),
                        position,
                        orientation,
                        fov: slot_float(bytes, c, CAMERA_FOV).unwrap_or(0.0),
                        looking_from: text(c, LOOKING_FROM),
                        looking_at_primary: text(c, LOOKING_AT_PRIMARY),
                        looking_at_secondary: text(c, LOOKING_AT_SECONDARY),
                        looking_at_type: slot_byte(bytes, c, LOOKING_AT_TYPE).unwrap_or(0),
                    }
                })
                .collect(),
        }
    }

    /// The first place of a tag, exactly as written (`Stage::FindPlaceByTag` 0x007D19A0 compares with `wcscmp`).
    pub fn place(&self, tag: &str) -> Option<&Place> {
        self.places.iter().find(|p| p.tag == tag)
    }

    /// The first camera of a tag, exactly as written (`Stage::FindCameraByTag` 0x007D1BF0).
    pub fn camera(&self, tag: &str) -> Option<&Camera> {
        self.cameras.iter().find(|c| c.tag == tag)
    }
}

/// A place's or camera's Position and Orientation: the origin and the identity's turn where it has none.
fn pose(bytes: &[u8], s: &gff4::Struct<'_>) -> ([f32; 3], [f32; 4]) {
    (
        slot_floats(bytes, s, POSITION).unwrap_or_default(),
        slot_floats(bytes, s, ORIENTATION).unwrap_or(IDENTITY),
    )
}

/// A string field's text; empty where the struct has none, as the exe's readers take `""`.
fn text(s: &gff4::Struct<'_>, label: u32) -> String {
    s.string(label).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::Type;
    use crate::plot::tests::{At, Builder, STRING, STRUCT_REFS, U8};

    const F32: u16 = Type::F32 as u16;
    const VECTOR3: u16 = Type::Vector3 as u16;
    const QUATERNION: u16 = Type::Quaternion as u16;

    /// A place of the test stage.
    fn place(b: &mut Builder, template: u16, tag: &str, x: f32) -> At {
        let at = b.add(template);
        b.string(at, TAG, tag);
        b.floats(at, POSITION, &[x, 2.0, 3.0]);
        b.floats(at, ORIENTATION, &[0.0, 0.0, 0.6, 0.8]);
        b.string(at, PLACE_DEFAULT_CAMERA, "group");
        at
    }

    /// A stage of two places of one tag and a camera; the templates numbered in the order they are added.
    fn stage() -> Vec<u8> {
        let mut b = Builder::new(*b"STG ", *b"V1.0");
        let top = b.template(*b"STAG", &[(PLACES, 1, STRUCT_REFS), (CAMERAS, 2, STRUCT_REFS)]);
        let place_t = b.template(
            *b"PLAC",
            &[
                (TAG, STRING, 0),
                (POSITION, VECTOR3, 0),
                (ORIENTATION, QUATERNION, 0),
                (PLACE_DEFAULT_CAMERA, STRING, 0),
            ],
        );
        let camera_t = b.template(
            *b"CAMR",
            &[
                (TAG, STRING, 0),
                (POSITION, VECTOR3, 0),
                (ORIENTATION, QUATERNION, 0),
                (CAMERA_FOV, F32, 0),
                (LOOKING_FROM, STRING, 0),
                (LOOKING_AT_PRIMARY, STRING, 0),
                (LOOKING_AT_SECONDARY, STRING, 0),
                (LOOKING_AT_TYPE, U8, 0),
            ],
        );
        assert_eq!((top, place_t, camera_t), (0, 1, 2));
        let root = b.add(top);
        let first = place(&mut b, place_t, "duncan", 1.0);
        let second = place(&mut b, place_t, "duncan", 9.0);
        b.list(root, PLACES, &[first.offset, second.offset]);
        let camera = b.add(camera_t);
        b.string(camera, TAG, "group");
        b.floats(camera, POSITION, &[4.0, 5.0, 6.0]);
        b.floats(camera, ORIENTATION, &[0.0, 0.0, 0.0, 1.0]);
        b.floats(camera, CAMERA_FOV, &[45.0]);
        b.string(camera, LOOKING_FROM, "player");
        b.string(camera, LOOKING_AT_PRIMARY, "duncan");
        b.string(camera, LOOKING_AT_SECONDARY, "alistair morrigan");
        b.u8(camera, LOOKING_AT_TYPE, 2);
        b.list(root, CAMERAS, &[camera.offset]);
        b.bytes()
    }

    /// A stage shall give its places and cameras in the file's order, each with its tag, its pose in the stage's frame
    /// and its own fields.
    #[test]
    fn places_and_cameras_are_given_in_order_with_their_fields() {
        let s = Stage::parse(&stage()).expect("a stage");
        assert_eq!(s.places.iter().map(|p| p.position[0]).collect::<Vec<_>>(), [1.0, 9.0]);
        assert_eq!(
            s.places[0],
            Place {
                tag: "duncan".into(),
                position: [1.0, 2.0, 3.0],
                orientation: [0.0, 0.0, 0.6, 0.8],
                default_camera: "group".into(),
            }
        );
        assert_eq!(
            s.cameras,
            [Camera {
                tag: "group".into(),
                position: [4.0, 5.0, 6.0],
                orientation: IDENTITY,
                fov: 45.0,
                looking_from: "player".into(),
                looking_at_primary: "duncan".into(),
                looking_at_secondary: "alistair morrigan".into(),
                looking_at_type: 2,
            }]
        );
    }

    /// A place or camera shall be found by its tag exactly, the first of several (`FindPlaceByTag` 0x007D19A0); a tag
    /// no place or camera has shall find none.
    #[test]
    fn a_tag_finds_the_first_of_its_place_or_camera() {
        let s = Stage::parse(&stage()).expect("a stage");
        assert_eq!(s.place("duncan").map(|p| p.position[0]), Some(1.0));
        assert!(s.place("Duncan").is_none() && s.camera("duncan").is_none());
        assert_eq!(s.camera("group").map(|c| c.fov), Some(45.0));
    }

    /// A field a place or camera lacks shall be what the exe takes: an empty tag and default camera, the origin, the
    /// identity's turn, a field of view and look type of 0 (`GetPlacePose` 0x007D1D40, `GetCameraPose` 0x007D1EA0).
    #[test]
    fn a_field_a_place_or_camera_lacks_is_the_exes_default() {
        let mut b = Builder::new(*b"STG ", *b"V1.0");
        let top = b.template(*b"STAG", &[(PLACES, 1, STRUCT_REFS), (CAMERAS, 2, STRUCT_REFS)]);
        let place_t = b.template(*b"PLAC", &[]);
        let camera_t = b.template(*b"CAMR", &[]);
        let root = b.add(top);
        let (p, c) = (b.add(place_t), b.add(camera_t));
        b.list(root, PLACES, &[p.offset]);
        b.list(root, CAMERAS, &[c.offset]);
        let s = Stage::parse(&b.bytes()).expect("a stage");
        assert_eq!(
            s.places,
            [Place {
                tag: String::new(),
                position: [0.0; 3],
                orientation: IDENTITY,
                default_camera: String::new(),
            }]
        );
        let c = &s.cameras[0];
        assert_eq!(
            (c.orientation, c.fov, c.looking_at_type, c.looking_at_secondary.as_str()),
            (IDENTITY, 0.0, 0, "")
        );
    }

    /// A GFF of another version than `V4.0` shall be refused; a file cut short anywhere shall be refused or read
    /// without panicking.
    #[test]
    fn another_version_is_refused_and_a_file_cut_short_does_not_panic() {
        let good = stage();
        let mut other = good.clone();
        other[4..8].copy_from_slice(b"V4.1");
        assert!(Stage::parse(&other).is_err());
        for cut in 0..good.len() {
            let _ = Stage::parse(&good[..cut]);
        }
    }
}
