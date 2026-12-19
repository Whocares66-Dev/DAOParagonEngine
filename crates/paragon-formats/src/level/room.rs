//! A room's definition (`<level>_<room>.rml`, in the level's `.rim`): its place and turn, the rooms seen from it and
//! those it opens onto, the rooms whose lights reach it, the models placed in it with their lightmaps, and its
//! SpeedTree trees and grass.
//!
//! Sources: the game's files (6,738 of the install's `.rml` read by DAOLib, DAOLib #182 and #186); DAOLib's reading
//! (`level::RoomOf`, `src/dao/core/Level.cpp` at daa5266), whose fields, types and defaults this follows; and the exe's
//! readers it cites: the level loader's of a placed model (0x0053A510) and the room reader's of a tree (0x00A28D50).
//!
//! # The file
//!
//! A GFF4 whose top struct holds:
//!
//! | Label | Name | Type | What |
//! |---|---|---|---|
//! | 4, 5 | Position, Orientation | floats | the room's place and turn in the level |
//! | 3047 | EnvRoomVisibilityList | list of S32 | the numbers of the rooms seen from it |
//! | 3050 | EnvRoomModelList | list | the models placed in it |
//! | 3099 | EnvRoomConnectivityList | list of S32 | the rooms it opens onto: in 987 rooms, none to itself |
//! | 3164 | EnvRoomLightVisList | list of S32 | the rooms whose lights its figures take; a single -1 for all |
//! | 3354 | EnvTreeInstanceList | list | its trees and grass |
//!
//! A room's own number is not in the file: the layout's room list gives it ([`crate::level::layout::LevelRoom`]), the
//! number its name ends in. A placed model's fields: Position (4), Orientation (5), EnvModelScale (3059, F32),
//! EnvModelFile (3063, String, the model's name with no extension), EnvModelCutAwayOverride (3109, U8),
//! EnvModelInstanceID (3320, String), EnvModelLightmapList (3326: each a part (3235, String), its atlas (3323, String)
//! and its offset and scale (3324, four floats)), EnvModelDefaultAnimation (3504, String), EnvModelBlendTreeName (3505,
//! String) and EnvModelUserParamList (3506: each a name (3507, String) and four floats (3508)). A tree's: Position,
//! Orientation, EnvTreeScale (3356, F32), EnvTreeModel (3357, S32, an index into the layout's trees), EnvTreeColorTint
//! (3375, four floats) and EnvTreeDrawDistance (3379, S8; 20 files lack it).

use crate::bytes::ReadError;
use crate::gff4;
use crate::level::{ORIENTATION, POSITION, Point, Quaternion, exactly, four, point, quaternion};

const SEES: u32 = 3047;
const MODELS: u32 = 3050;
const DYN_SHADOW_DIRECTION: u32 = 3054;
const DYN_SHADOW_ENABLED: u32 = 3055;
const MODEL_SCALE: u32 = 3059;
const MODEL_FILE: u32 = 3063;
const CONNECTS: u32 = 3099;
const DYN_SHADOW_VECTOR_GAME: u32 = 3107;
const MODEL_CUT_AWAY_OVERRIDE: u32 = 3109;
const LIGHT_VIS: u32 = 3164;
const FOG_COLOR: u32 = 3165;
const FOG_MAX_DISTANCE: u32 = 3166;
const FOG_MAX_INTENSITY: u32 = 3167;
const FOG_ENABLED: u32 = 3168;
const FOG_MIN_DISTANCE: u32 = 3169;
const LIGHTMAP_PART: u32 = 3235;
const MODEL_INSTANCE_ID: u32 = 3320;
const MODEL_BOUNDS_CENTER: u32 = 3321;
const MODEL_BOUNDS_RADIUS: u32 = 3322;
const LIGHTMAP_ATLAS: u32 = 3323;
const LIGHTMAP_OFFSET_SCALE: u32 = 3324;
const MODEL_LIGHTMAPS: u32 = 3326;
const TREES: u32 = 3354;
const TREE_SCALE: u32 = 3356;
const TREE_MODEL: u32 = 3357;
const TREE_TINT: u32 = 3375;
const TREE_DRAW_DISTANCE: u32 = 3379;
const MODEL_DEFAULT_ANIMATION: u32 = 3504;
const MODEL_BLEND_TREE: u32 = 3505;
const MODEL_USER_PARAMS: u32 = 3506;
const USER_PARAM_NAME: u32 = 3507;
const USER_PARAM_VALUE: u32 = 3508;

/// The scale of a placed model or tree whose file gives none: its own size.
const NO_SCALE: f32 = 1.0;
/// The tint a placed tree takes where the file gives none (`IRoomLayout::ReadTreeInstances` 0x00A28D50).
const NO_TINT: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
/// A lightmap's offset and scale where the file gives none: the whole atlas, u and v offset 0, scale 1.
const WHOLE_ATLAS: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
/// The value an emitter's user parameter takes where the placed model gives none of its name, or gives one that is
/// not four floats.
pub const UNSET_USER_PARAM: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Fog parameters read from `EnvFog*` (`3165..=3169`) when `EnvFogEnabled` (`3168`) is non-zero (`CRoom::LoadRml`
/// 0x005D3750, `IAreaLayout::Load` 0x005D1290).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EnvFog {
    /// `EnvFogColor` (3165): RGB colour; `[0, 0, 0]` where absent.
    pub color: Point,
    /// `EnvFogMinDistance` (3169): near fog distance; `0.0` where absent.
    pub min_distance: f32,
    /// `EnvFogMaxDistance` (3166): far fog distance; `0.0` where absent.
    pub max_distance: f32,
    /// `EnvFogMaxIntensity` (3167): maximum fog intensity; `0.0` where absent.
    pub max_intensity: f32,
}

pub(crate) fn read_env_fog(root: &gff4::Struct<'_>) -> Option<EnvFog> {
    (root.read_byte(FOG_ENABLED).unwrap_or(0) != 0).then(|| EnvFog {
        color: point(root, FOG_COLOR),
        min_distance: root.f32(FOG_MIN_DISTANCE).unwrap_or(0.0),
        max_distance: root.f32(FOG_MAX_DISTANCE).unwrap_or(0.0),
        max_intensity: root.f32(FOG_MAX_INTENSITY).unwrap_or(0.0),
    })
}

/// A lightmapped part of a placed model.
#[derive(Clone, Debug, PartialEq)]
pub struct LightmapPart {
    /// What the model's mesh node calls the part (its MMHID).
    pub part: String,
    /// The atlas's file, `lak303d_Room369900.dds`.
    pub atlas: String,
    /// u and v offset, u and v scale into the atlas; [`WHOLE_ATLAS`] where the file gives no four floats.
    pub offset_scale: [f32; 4],
}

/// A value a placed model gives its emitters by name (DAOLib #212): an emitter whose user parameter has the name takes
/// it (the level loader hands them to the model, 0x0053A510).
#[derive(Clone, Debug, PartialEq)]
pub struct UserParam {
    /// `"fire"`.
    pub name: String,
    /// [`UNSET_USER_PARAM`] where the file gives no four floats.
    pub value: [f32; 4],
}

/// A model placed in a room.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The model's name with no extension.
    pub file: String,
    pub at: Point,
    pub turn: Quaternion,
    /// [`NO_SCALE`] where the file gives none.
    pub scale: f32,
    pub parts: Vec<LightmapPart>,
    /// In the file's order.
    pub user_params: Vec<UserParam>,
    /// EnvModelCutAwayOverride: 0 for none (and where the file lacks it); 1 none of its meshes cut away, 2 all of them
    /// (DAOLib #241, dev/CAMERA.md).
    pub cut_away_override: u8,
    /// EnvModelDefaultAnimation: the node of its blend tree it plays from the start (`fhec_windmillwhl_0.wind`, DAOLib
    /// #262); empty for none.
    pub default_animation: String,
    /// EnvModelBlendTreeName: that tree, `<this>.anb`, the room's own; empty for none.
    pub blend_tree: String,
    /// EnvModelInstanceID: its own lightmap's name part, `lm` + this + a mesh node's MMHID + `.dds` (DAOLib
    /// dev/MATERIALS.md, "The texture variant"); empty for none, as most are.
    pub instance_id: String,
    /// Its bounding sphere's centre in the level's space (`0xcf9` / 3321, `EC::CExteriorChunk::LoadTileLevel`
    /// 0x005CF030), where the record gives three floats. Where it gives none the engine takes the centre of the room's
    /// bounds, `(lower + upper) * 0.5` of the layout's [`crate::level::layout::LevelRoom`] (`CRoom::LoadRml`
    /// 0x005D3750, `EC::CExteriorChunk::ReadRmlHeader` 0x005CD970): a room's own file holds no centre (its 3165 is
    /// EnvFogColor).
    pub bounds_center: Option<Point>,
    /// Its bounding sphere's radius (`0xcfa` / 3322); 0 where the record lacks it (0x005CF030 substitutes 40 m for a
    /// named model).
    pub bounds_radius: f32,
}

/// A SpeedTree tree or grass placed in a room, in the room's space (DAOLib #182: the room reader 0x00A28D50 keeps each
/// as a 0x50-byte record; an instance, 0x005CBF21, is placed at the room's place plus the room's turn of the tree's,
/// turned about z alone, scaled uniformly and tinted).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedTree {
    pub at: Point,
    pub turn: Quaternion,
    /// [`NO_SCALE`] where the file gives none.
    pub scale: f32,
    /// Its model: an index into the layout's trees ([`crate::level::layout::LevelLayout::trees`]); 0 where none.
    pub tree: i32,
    /// Red, green, blue, alpha; [`NO_TINT`] (`[1.0; 4]`) where the file gives no four floats
    /// (`IRoomLayout::ReadTreeInstances` 0x00A28D50).
    pub tint: [f32; 4],
    /// The engine's step of how far it is drawn, 0 to 3 (indexing the factors at 0x00BF73E0); 0 where the file lacks
    /// it.
    pub draw_distance: i8,
}

/// A room's definition.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub at: Point,
    pub turn: Quaternion,
    /// Room fog parameters (`EnvFog*` 3165..=3169), present when `EnvFogEnabled` (3168) is non-zero (`CRoom::LoadRml`
    /// 0x005D3750).
    pub fog: Option<EnvFog>,
    /// `EnvRoomDynShadowEnabled` (3055): signed byte `> 0`, defaulting to `true` (`1`) where absent (`CRoom::LoadRml`
    /// 0x005D3750, `ReadRmlHeader` 0x005CD970).
    pub dynamic_shadow_enabled: bool,
    /// Dynamic shadow direction: `DynamicShadowVectorGame` (3107, fallback `[0, 0, -1, 1]`) when present in the
    /// template, else `EnvRoomDynShadowDirection` (3054, fallback `[0, 0, -1]`) with `w = 0.0`.
    pub dynamic_shadow_direction: [f32; 4],
    /// EnvRoomVisibilityList: the numbers of the rooms seen from it.
    pub sees: Vec<u32>,
    /// EnvRoomConnectivityList: the numbers of the rooms it opens onto; empty in most levels. The engine walks it room
    /// to room for perception (CRoom +0xD0; DAOLib dev/COMBAT.md, "Perception through doors").
    pub connects: Vec<u32>,
    /// EnvRoomLightVisList (DAOLib #243): the rooms whose lights its figures may take besides its own, a single -1 for
    /// every room; empty where the file lacks it.
    pub light_vis: Vec<i32>,
    pub models: Vec<Placed>,
    pub trees: Vec<PlacedTree>,
}

/// A room's definition. An error for bytes that are no GFF4 and for a file whose top struct has no model list (no
/// room's definition).
pub fn read(bytes: &[u8]) -> Result<Room, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let root = file.root().filter(|r| r.has(MODELS)).ok_or_else(|| ReadError {
        at: file.data_offset(),
        what: "a GFF4 that is no room's definition (no model list)",
    })?;
    let dynamic_shadow_enabled = root.read_byte(DYN_SHADOW_ENABLED).is_none_or(|b| (b as i8) > 0);
    let dynamic_shadow_direction = if root.has(DYN_SHADOW_VECTOR_GAME) {
        four(&root, DYN_SHADOW_VECTOR_GAME).unwrap_or([0.0, 0.0, -1.0, 1.0])
    } else {
        let dir = match root.floats(DYN_SHADOW_DIRECTION).as_deref() {
            Some([x, y, z, ..]) => [*x, *y, *z],
            _ => [0.0, 0.0, -1.0],
        };
        [dir[0], dir[1], dir[2], 0.0]
    };
    Ok(Room {
        at: point(&root, POSITION),
        turn: quaternion(&root, ORIENTATION),
        fog: read_env_fog(&root),
        dynamic_shadow_enabled,
        dynamic_shadow_direction,
        sees: root.numbers(SEES),
        connects: root.numbers(CONNECTS),
        light_vis: root.numbers(LIGHT_VIS).into_iter().map(|n| n as i32).collect(),
        models: root.structs(MODELS).iter().map(placed).collect(),
        trees: root
            .structs(TREES)
            .iter()
            .map(|t| PlacedTree {
                at: point(t, POSITION),
                turn: quaternion(t, ORIENTATION),
                scale: t.f32(TREE_SCALE).unwrap_or(NO_SCALE),
                tree: t.i32(TREE_MODEL).unwrap_or(0),
                tint: four(t, TREE_TINT).unwrap_or(NO_TINT),
                draw_distance: t.i8(TREE_DRAW_DISTANCE).unwrap_or(0),
            })
            .collect(),
    })
}

fn placed(m: &gff4::Struct<'_>) -> Placed {
    let text = |label| m.string(label).unwrap_or_default();
    Placed {
        file: text(MODEL_FILE),
        at: point(m, POSITION),
        turn: quaternion(m, ORIENTATION),
        scale: m.f32(MODEL_SCALE).unwrap_or(NO_SCALE),
        parts: m
            .structs(MODEL_LIGHTMAPS)
            .iter()
            .map(|p| LightmapPart {
                part: p.string(LIGHTMAP_PART).unwrap_or_default(),
                atlas: p.string(LIGHTMAP_ATLAS).unwrap_or_default(),
                offset_scale: exactly(p, LIGHTMAP_OFFSET_SCALE).unwrap_or(WHOLE_ATLAS),
            })
            .collect(),
        user_params: m
            .structs(MODEL_USER_PARAMS)
            .iter()
            .map(|p| UserParam {
                name: p.string(USER_PARAM_NAME).unwrap_or_default(),
                value: exactly(p, USER_PARAM_VALUE).unwrap_or(UNSET_USER_PARAM),
            })
            .collect(),
        cut_away_override: m.u8(MODEL_CUT_AWAY_OVERRIDE).unwrap_or(0),
        default_animation: text(MODEL_DEFAULT_ANIMATION),
        blend_tree: text(MODEL_BLEND_TREE),
        instance_id: text(MODEL_INSTANCE_ID),
        bounds_center: exactly(m, MODEL_BOUNDS_CENTER),
        bounds_radius: m.f32(MODEL_BOUNDS_RADIUS).unwrap_or(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::test_file::{
        F32, GENERIC_REFS, Gff4, QUATERNION, S8, S32, STRING, STRUCT_REFS, U8, VECTOR3, VECTOR4,
    };
    use crate::gff4::{GENERIC, LIST};

    /// A room of one model (two lightmapped parts, one without its offset and scale; one user parameter) and one tree,
    /// seeing two rooms and taking every room's lights.
    fn room() -> Vec<u8> {
        let mut b = Gff4::new(*b"RML ", *b"V1.0");
        // Templates by index: the top 0, a model 1, a lightmap 2, a user parameter 3, a tree 4, a bare lightmap 5.
        let top = b.template(
            *b"ROOM",
            &[
                (POSITION, VECTOR3, 0),
                (ORIENTATION, QUATERNION, 0),
                (SEES, S32, LIST),
                (MODELS, 1, STRUCT_REFS),
                (LIGHT_VIS, S32, LIST),
                (TREES, 4, STRUCT_REFS),
            ],
        );
        let model = b.template(
            *b"MODL",
            &[
                (POSITION, VECTOR3, 0),
                (MODEL_FILE, STRING, 0),
                (MODEL_CUT_AWAY_OVERRIDE, U8, 0),
                (MODEL_LIGHTMAPS, GENERIC, GENERIC_REFS),
                (MODEL_USER_PARAMS, 3, STRUCT_REFS),
                (MODEL_BLEND_TREE, STRING, 0),
            ],
        );
        let lightmap = b.template(
            *b"LMAP",
            &[
                (LIGHTMAP_PART, STRING, 0),
                (LIGHTMAP_ATLAS, STRING, 0),
                (LIGHTMAP_OFFSET_SCALE, VECTOR4, 0),
            ],
        );
        let param = b.template(
            *b"UPRM",
            &[(USER_PARAM_NAME, STRING, 0), (USER_PARAM_VALUE, VECTOR3, 0)],
        );
        let tree = b.template(
            *b"TREE",
            &[
                (POSITION, VECTOR3, 0),
                (TREE_SCALE, F32, 0),
                (TREE_MODEL, S32, 0),
                (TREE_DRAW_DISTANCE, S8, 0),
            ],
        );
        // A lightmap without its offset and scale: of a template of its own, in the generic list.
        let bare = b.template(*b"LMP2", &[(LIGHTMAP_PART, STRING, 0), (LIGHTMAP_ATLAS, STRING, 0)]);
        let top = b.add_unset(top);
        b.floats(top, POSITION, &[10.0, 20.0, 0.0]);
        b.floats(top, ORIENTATION, &[0.0, 0.0, 1.0, 0.0]);
        let words = |w: &[i32]| -> Vec<u8> { w.iter().flat_map(|n| n.to_le_bytes()).collect() };
        b.list(top, SEES, 2, &words(&[1103, 1325]));
        b.list(top, LIGHT_VIS, 1, &words(&[-1]));
        let m = b.add_unset(model);
        b.floats(m, POSITION, &[1.0, 2.0, 3.0]);
        b.string(m, MODEL_FILE, "lak303d_pillar");
        b.u8(m, MODEL_CUT_AWAY_OVERRIDE, 2);
        b.string(m, MODEL_BLEND_TREE, "lak303d_0");
        let lit = b.add_unset(lightmap);
        b.string(lit, LIGHTMAP_PART, "p1");
        b.string(lit, LIGHTMAP_ATLAS, "lak303d_Room1.dds");
        b.floats(lit, LIGHTMAP_OFFSET_SCALE, &[0.5, 0.25, 0.5, 0.5]);
        let unplaced = b.add_unset(bare);
        b.string(unplaced, LIGHTMAP_PART, "p2");
        b.generic_structs(m, MODEL_LIGHTMAPS, &[lit, unplaced]);
        let p = b.add_unset(param);
        b.string(p, USER_PARAM_NAME, "fire");
        b.floats(p, USER_PARAM_VALUE, &[1.0, 1.0, 1.0]);
        b.structs(m, MODEL_USER_PARAMS, &[p]);
        b.structs(top, MODELS, &[m]);
        let t = b.add_unset(tree);
        b.floats(t, POSITION, &[5.0, 6.0, 7.0]);
        b.f32(t, TREE_SCALE, 0.3);
        b.i32(t, TREE_MODEL, 4);
        b.u8(t, TREE_DRAW_DISTANCE, 3);
        b.structs(top, TREES, &[t]);
        b.bytes()
    }

    /// The room's place, turn and lists shall read as written; a list it lacks (its connections) is empty.
    #[test]
    fn a_room_reads_its_place_and_its_rooms() {
        let r = read(&room()).expect("a room");
        assert_eq!(r.at, [10.0, 20.0, 0.0]);
        assert_eq!(r.turn, [0.0, 0.0, 1.0, 0.0]);
        assert_eq!(r.sees, [1103, 1325]);
        assert!(r.connects.is_empty());
        assert_eq!(r.light_vis, [-1]);
    }

    /// A placed model shall read as written, a field it lacks as its default: no turn, its own size, no instance id;
    /// a lightmap with no offset and scale covers the whole atlas, and a user parameter that is not four floats is
    /// unset.
    #[test]
    fn a_placed_model_reads_with_its_defaults() {
        let r = read(&room()).expect("a room");
        let m = &r.models[0];
        assert_eq!(m.file, "lak303d_pillar");
        assert_eq!(m.at, [1.0, 2.0, 3.0]);
        assert_eq!(m.turn, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(m.scale, 1.0);
        assert_eq!(m.cut_away_override, 2);
        assert_eq!(m.blend_tree, "lak303d_0");
        assert_eq!(m.instance_id, "");
        assert_eq!(m.bounds_center, None);
        assert_eq!(m.bounds_radius, 0.0);
        assert_eq!(m.parts[0].offset_scale, [0.5, 0.25, 0.5, 0.5]);
        assert_eq!(m.parts[1].atlas, "");
        assert_eq!(m.parts[1].offset_scale, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(m.user_params[0].name, "fire");
        assert_eq!(m.user_params[0].value, [0.0, 0.0, 0.0, 1.0]);
    }

    /// A placed tree shall read as written, a turn and a tint it lacks as identity and white (`[1.0; 4]`).
    #[test]
    fn a_placed_tree_reads_with_its_defaults() {
        let r = read(&room()).expect("a room");
        assert_eq!(
            r.trees,
            [PlacedTree {
                at: [5.0, 6.0, 7.0],
                turn: [0.0, 0.0, 0.0, 1.0],
                scale: 0.3,
                tree: 4,
                tint: [1.0; 4],
                draw_distance: 3,
            }]
        );
    }

    /// A room's fog (`EnvFog*` 3165..=3169) and dynamic shadow fields shall read as written, and as `CRoom::LoadRml`
    /// (0x005D3750) defaults them where the file lacks them: no fog, shadows on, straight down.
    #[test]
    fn a_room_reads_its_fog_and_dynamic_shadows() {
        let mut b = Gff4::new(*b"RML ", *b"V1.0");
        let top = b.template(
            *b"ROOM",
            &[
                (MODELS, 1, STRUCT_REFS),
                (DYN_SHADOW_DIRECTION, VECTOR3, 0),
                (DYN_SHADOW_ENABLED, S8, 0),
                (DYN_SHADOW_VECTOR_GAME, VECTOR4, 0),
                (FOG_COLOR, VECTOR3, 0),
                (FOG_MAX_DISTANCE, F32, 0),
                (FOG_MAX_INTENSITY, F32, 0),
                (FOG_ENABLED, U8, 0),
                (FOG_MIN_DISTANCE, F32, 0),
            ],
        );
        let _model = b.template(*b"MODL", &[(MODEL_FILE, STRING, 0)]);
        let t = b.add_unset(top);
        b.structs(t, MODELS, &[]);
        b.floats(t, DYN_SHADOW_DIRECTION, &[0.1, 0.2, -0.3]);
        b.u8(t, DYN_SHADOW_ENABLED, 0);
        b.floats(t, DYN_SHADOW_VECTOR_GAME, &[0.5, -0.5, -0.7, 1.0]);
        b.floats(t, FOG_COLOR, &[0.25, 0.05, 0.58]);
        b.f32(t, FOG_MIN_DISTANCE, 5.0);
        b.f32(t, FOG_MAX_DISTANCE, 45.0);
        b.f32(t, FOG_MAX_INTENSITY, 0.85);
        b.u8(t, FOG_ENABLED, 1);

        let r = read(&b.bytes()).expect("room with fog");
        assert!(!r.dynamic_shadow_enabled);
        assert_eq!(r.dynamic_shadow_direction, [0.5, -0.5, -0.7, 1.0]);
        assert_eq!(
            r.fog,
            Some(EnvFog {
                color: [0.25, 0.05, 0.58],
                min_distance: 5.0,
                max_distance: 45.0,
                max_intensity: 0.85,
            })
        );

        // When fog is disabled, EnvFog is None; when shadow fields are absent, defaults match CRoom::LoadRml.
        let r_plain = read(&room()).expect("plain room");
        assert_eq!(r_plain.fog, None);
        assert!(r_plain.dynamic_shadow_enabled);
        assert_eq!(r_plain.dynamic_shadow_direction, [0.0, 0.0, -1.0, 0.0]);
    }

    /// A GFF4 whose top struct has no model list shall be refused, and so shall bytes cut short.
    #[test]
    fn what_is_no_room_is_refused() {
        let mut b = Gff4::new(*b"RML ", *b"V1.0");
        let top = b.template(*b"ROOM", &[(POSITION, VECTOR3, 0)]);
        b.add_unset(top);
        assert!(read(&b.bytes()).is_err());
        assert!(read(&room()[..30]).is_err());
    }
}
