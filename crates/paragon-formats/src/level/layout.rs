//! A level's layout (`<level>.arl`, in `packages\core\env` or an add-in's `core\env`): its rooms, its sun, sky dome,
//! atmosphere, clouds and frame buffer effects, its trees and winds, a terrain level's chunks, the cutoff system, the
//! minimap's bounds and the light subsets. The walk grid it holds too (EnvAreaPathfindExport) is
//! [`crate::walk_grid`]'s.
//!
//! Sources: the game's files; DAOLib's reading (`level::LevelLayoutOf`, `src/dao/core/Level.cpp` at daa5266, read
//! 2026-10-17 over all 213 layouts the game takes, DAOLib #154), whose fields, types and defaults this follows; and the
//! exe's `IAreaLayout::Load` (0x005D1290) for the one file it refuses and `IAreaLayout::ReadAtmosphere` (0x005D00B0) for
//! a layout with no atmosphere or no clouds.
//!
//! # The file
//!
//! A GFF4 `"ARL"` whose top struct holds:
//!
//! | Label | Name | Type | What |
//! |---|---|---|---|
//! | 3011 | EnvAreaID | S32 | |
//! | 3012 | EnvAreaName | String | `"Circle Tower (Mage Origin) - Level 1"` |
//! | 3016 | EnvAreaRoomList | list | the rooms: EnvRoomID (3031, S32), EnvRoomFile (3033, String), the bounds' corners (3140, 3141) |
//! | 3024 | EnvAreaCenter | floats | |
//! | 3025 | EnvAreaSkyDome | String | a model: `sb_day`; empty for none |
//! | 3026 | EnvAreaFBEffectList | list | each a file (5520) and a name (5521), and its parameters (5522): a name (5523) and a generic value (5524) |
//! | 3027 | EnvAreaGlobalwindResRef | String | a `.wnd`; empty for none |
//! | 3028 | EnvAreaLocalwindList | list | each a Position (4), a `.wnd` (22001) and a radius (22002, F32) |
//! | 3122 to 3126 | EnvAreaChunkIsChunk (S8), rows, columns (S32), width, height (F32) | | a terrain level's chunks |
//! | 3127 | EnvAreaLayoutName | String | `"lak303d"` |
//! | 3128 | EnvAreaStartPoint | String | |
//! | 3129 | EnvAreaCutoffHeight | S32 | which of the explore camera's heights the roofs fade above |
//! | 3134 | EnvAreaCutoffSystemEnabled | S8 | 15 layouts lack it |
//! | 3138, 3139 | the minimap's corners | floats | |
//! | 3142 | EnvAreaForceCharacterLighting | S8 | |
//! | 3148 | EnvAreaSunlightCanBeOccludedChar | U8 | |
//! | 3149 | EnvAreaSunlightColorChar | floats | the sun's colour on figures |
//! | 3150 | EnvAreaSunlightDirection | floats | the way the sun's light travels |
//! | 3152 | EnvAreaSunlightColor | floats | all 0 where the level has no sun |
//! | 3355 | EnvTreeList | list | each a SpeedTree file (3353, String) |
//! | 3377 | EnvTreeColorLevelTint | floats | |
//! | 3800 | LvlLightSubsetList | list | each its entries (3801, a list of U32 or S32), which the walk grid's cells index |
//! | 22500 | AtmoData, the atmosphere | struct | the sun's scattering, fog and moon: every field floats ([`SKY_NAMES`] names them) |
//! | 22600 | CloudData, the clouds | struct | the same |
//!
//! Every layout of the install has the rooms, the sun, the atmosphere and the clouds; the atmosphere's later fields
//! (fog on water, the moon) are missing from 7, the chunks from all but the 80 terrain levels. The engine loads a
//! layout without either struct (`ReadAtmosphere` looks each up and leaves the block's defaults where it finds none),
//! so [`LevelLayout::has_atmo_data`] and [`LevelLayout::has_cloud_data`] say which the file has. Exterior (chunked)
//! layouts may also carry `EnvFog*` (`3165..=3169`), read into [`LevelLayout::fog`] when `EnvFogEnabled` is non-zero
//! (`IAreaLayout::Load` 0x005D1290). An effect's parameter value is a generic field, a float in
//! every file: the census of the parity pass (#561) found no `Vector4` value, which `LoadFBEffectFromGFF` (0x00457DF0)
//! would also take.
//!
//! # Reading
//!
//! A number is read as the type the table gives it and is its default (0, false) where the field is missing or of
//! another type, but where it is an `Option`: there none. A place or a colour is read as [`crate::level`] says.

use crate::bytes::ReadError;
use crate::gff4;
use crate::level::{POSITION, Point, four, point};

pub use super::room::EnvFog;

const AREA_ID: u32 = 3011;
const AREA_NAME: u32 = 3012;
const ROOMS: u32 = 3016;
const CENTER: u32 = 3024;
const SKY_DOME: u32 = 3025;
const EFFECTS: u32 = 3026;
const GLOBAL_WIND: u32 = 3027;
const LOCAL_WINDS: u32 = 3028;
const ROOM_ID: u32 = 3031;
const ROOM_FILE: u32 = 3033;
const IS_CHUNKED: u32 = 3122;
const CHUNK_ROWS: u32 = 3123;
const CHUNK_COLUMNS: u32 = 3124;
const CHUNK_WIDTH: u32 = 3125;
const CHUNK_HEIGHT: u32 = 3126;
const LAYOUT_NAME: u32 = 3127;
const START_POINT: u32 = 3128;
const CUTOFF_HEIGHT: u32 = 3129;
const CUTOFF_ENABLED: u32 = 3134;
const MINIMAP_LOWER: u32 = 3138;
const MINIMAP_UPPER: u32 = 3139;
const ROOM_LOWER: u32 = 3140;
const ROOM_UPPER: u32 = 3141;
const FORCE_CHARACTER_LIGHTING: u32 = 3142;
const SUN_OCCLUDED_ON_CHARACTERS: u32 = 3148;
const SUN_COLOUR_ON_CHARACTERS: u32 = 3149;
const SUN_DIRECTION: u32 = 3150;
const SUN_COLOUR: u32 = 3152;
const TREE_FILE: u32 = 3353;
const TREES: u32 = 3355;
const TREE_TINT: u32 = 3377;
const LIGHT_SUBSETS: u32 = 3800;
const LIGHT_SUBSET_ENTRIES: u32 = 3801;
const EFFECT_FILE: u32 = 5520;
const EFFECT_NAME: u32 = 5521;
const EFFECT_PARAMETERS: u32 = 5522;
const EFFECT_PARAMETER_NAME: u32 = 5523;
const EFFECT_PARAMETER_VALUE: u32 = 5524;
const WIND_FILE: u32 = 22001;
const WIND_RADIUS: u32 = 22002;
const ATMOSPHERE: u32 = 22500;
const CLOUDS: u32 = 22600;

/// The tint the level's trees take where the layout gives none: none at all.
const NO_TINT: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// The atmosphere's and the clouds' fields by name, as xoreos names them (DAOLib's dev/gff4_fields.csv); a field not
/// named here is called by its number.
pub const SKY_NAMES: [(u32, &str); 25] = [
    (22519, "AtmoSunColor"),
    (22520, "AtmoSunIntensity"),
    (22521, "AtmoTurbidity"),
    (22522, "AtmoEarthReflectance"),
    (22523, "AtmoMieMultiplier"),
    (22524, "AtmoRayleighMultiplier"),
    (22526, "AtmoDistanceMultiplier"),
    (22528, "AtmoAlpha"),
    (22529, "AtmoFogColor"),
    (22530, "AtmoFogIntensity"),
    (22531, "AtmoFogCap"),
    (22532, "AtmoFogZenith"),
    (22533, "AtmoFogWaterIntensity"),
    (22534, "AtmoFogWaterCap"),
    (22535, "AtmoFogTacticalMultiplier"),
    (22620, "CloudDensity"),
    (22621, "CloudSharpness"),
    (22622, "CloudDepth"),
    (22623, "CloudRangeMultiplier1"),
    (22624, "CloudRangeMultiplier2"),
    (22625, "CloudColor"),
    (22700, "MoonScale"),
    (22701, "MoonAlpha"),
    (22702, "MoonCloudAlpha"),
    (22703, "MoonRotation"),
];

/// A room of the level, as the layout lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelRoom {
    /// EnvRoomID: its number, as the rooms' lists, the placeables' RoomIDs and the static actors name it (the number
    /// its file's name ends in, `lak302d_1325`; a terrain chunk's column << 16 | row). 0 where none.
    pub id: i32,
    /// EnvRoomFile: its definition's name with no extension, `lak303d_3672`.
    pub file: String,
    /// Its bounds' corners in the level's space.
    pub lower: Point,
    pub upper: Point,
}

/// A frame buffer effect the level turns on (`da_bloom` in 208 layouts, `da_hsvmatrix` 201, `da_fade` 13, `da_dof` 1),
/// with the values it gives the effect's parameters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameEffect {
    pub file: String,
    pub name: String,
    pub parameters: Vec<EffectParameter>,
}

/// A parameter's value a level gives a frame buffer effect.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectParameter {
    /// `"Brightness"`.
    pub name: String,
    /// The value's floats: one in every file of the install; empty where the value is no floats.
    pub value: Vec<f32>,
}

impl EffectParameter {
    /// The value's first float, 0 where it has none: the float the layouts give.
    pub fn first(&self) -> f32 {
        self.value.first().copied().unwrap_or(0.0)
    }
}

/// A value of the atmosphere or the clouds: its field's name ([`SKY_NAMES`], or its number) and its floats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NamedFloats {
    pub name: String,
    pub floats: Vec<f32>,
}

/// A wind that blows within a radius of a place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalWind {
    pub at: Point,
    /// A `.wnd`.
    pub file: String,
    pub radius: f32,
}

/// A terrain level's chunks: a grid of rows by columns, each width by height metres.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Chunks {
    pub rows: i32,
    pub columns: i32,
    pub width: f32,
    pub height: f32,
}

/// A level's layout, its walk grid apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelLayout {
    /// EnvAreaID.
    pub id: i32,
    /// EnvAreaName.
    pub name: String,
    /// EnvAreaLayoutName.
    pub layout_name: String,
    pub rooms: Vec<LevelRoom>,
    pub center: Point,
    /// EnvAreaSkyDome, a model; empty for none.
    pub sky_dome: String,
    /// The effects that name a file or an effect, in the file's order; the layouts' empty entries (216 of them beside
    /// the used ones) left out.
    pub effects: Vec<FrameEffect>,
    /// The way the sun's light travels, in the level's space; zero where there is no sun.
    pub sun_direction: Point,
    /// Red, green, blue, alpha; all 0 where the level has no sun.
    pub sun_colour: [f32; 4],
    /// EnvAreaSunlightColorChar, where the layout gives four floats of it.
    pub sun_colour_on_characters: Option<[f32; 4]>,
    /// EnvAreaSunlightCanBeOccludedChar, where the layout gives it: whether a figure's share of the sun follows the
    /// light subset of the cell it stands on.
    pub sun_occluded_on_characters: Option<bool>,
    pub force_character_lighting: bool,
    /// Whether the layout has AtmoData (22500): `IAreaLayout::ReadAtmosphere` (0x005D00B0) reads the atmosphere's
    /// fields only where it has, and leaves the block at `AtmosphereSky::SetDefaults(0)` (0x0055C910) where it has not.
    pub has_atmo_data: bool,
    /// The atmosphere's values in the file's order; none where the layout has no AtmoData.
    pub atmosphere: Vec<NamedFloats>,
    /// Whether the layout has CloudData (22600), which `IAreaLayout::ReadAtmosphere` (0x005D00B0) looks up apart from
    /// AtmoData.
    pub has_cloud_data: bool,
    /// The clouds' values in the file's order; none where the layout has no CloudData.
    pub clouds: Vec<NamedFloats>,
    /// The level's SpeedTree files (`.spt`); a room's placed tree names one by its index here.
    pub trees: Vec<String>,
    /// EnvTreeColorLevelTint, red, green, blue, alpha; [`NO_TINT`] where the layout gives none.
    pub tree_tint: [f32; 4],
    /// EnvAreaGlobalwindResRef, a `.wnd`; empty for none.
    pub global_wind: String,
    pub local_winds: Vec<LocalWind>,
    /// A terrain level's chunks: present where EnvAreaChunkIsChunk is not 0.
    pub chunks: Option<Chunks>,
    /// Exterior layout fog (`EnvFog*` 3165..=3169), read when [`Self::chunks`] is `Some` and `EnvFogEnabled` (3168) is
    /// non-zero (`IAreaLayout::Load` 0x005D1290).
    pub fog: Option<EnvFog>,
    pub start_point: String,
    /// EnvAreaCutoffHeight, where the layout gives it.
    pub cutoff_height: Option<i32>,
    /// EnvAreaCutoffSystemEnabled, where the layout gives it.
    pub cutoff_enabled: Option<bool>,
    pub minimap_lower: Point,
    pub minimap_upper: Point,
    /// LvlLightSubsetList: each subset's entries as written.
    pub light_subsets: Vec<Vec<u32>>,
}

/// A level's layout. An error for bytes that are no GFF4, for a file whose top struct lacks the room list (no layout),
/// and for a chunked layout whose rows, columns, width or height is 0, which the engine refuses to load
/// (`IAreaLayout::Load` 0x005D1290 fails it, to 0x005D1A57). A layout with no atmosphere or no clouds is read, as the
/// engine reads it (`IAreaLayout::ReadAtmosphere` 0x005D00B0).
pub fn read(bytes: &[u8]) -> Result<LevelLayout, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let not_a_layout = ReadError {
        at: file.data_offset(),
        what: "a GFF4 that is no level layout (no room list)",
    };
    let root = file.root().ok_or_else(|| not_a_layout.clone())?;
    if !root.has(ROOMS) {
        return Err(not_a_layout);
    }
    let chunks = (root.i8(IS_CHUNKED).unwrap_or(0) != 0).then(|| Chunks {
        rows: root.i32(CHUNK_ROWS).unwrap_or(0),
        columns: root.i32(CHUNK_COLUMNS).unwrap_or(0),
        width: root.f32(CHUNK_WIDTH).unwrap_or(0.0),
        height: root.f32(CHUNK_HEIGHT).unwrap_or(0.0),
    });
    if let Some(c) = chunks
        && (c.rows == 0 || c.columns == 0 || c.width == 0.0 || c.height == 0.0)
    {
        return Err(ReadError {
            at: root.offset(),
            what: "a chunked level layout with no chunks, which the engine refuses",
        });
    }
    let fog = chunks.as_ref().and_then(|_| super::room::read_env_fog(&root));
    let text = |label| root.string(label).unwrap_or_default();
    Ok(LevelLayout {
        id: root.i32(AREA_ID).unwrap_or(0),
        name: text(AREA_NAME),
        layout_name: text(LAYOUT_NAME),
        rooms: root
            .structs(ROOMS)
            .iter()
            .map(|room| LevelRoom {
                id: room.i32(ROOM_ID).unwrap_or(0),
                file: room.string(ROOM_FILE).unwrap_or_default(),
                lower: point(room, ROOM_LOWER),
                upper: point(room, ROOM_UPPER),
            })
            .collect(),
        center: point(&root, CENTER),
        sky_dome: text(SKY_DOME),
        effects: root
            .structs(EFFECTS)
            .iter()
            .map(effect)
            .filter(|e| !e.name.is_empty() || !e.file.is_empty())
            .collect(),
        sun_direction: point(&root, SUN_DIRECTION),
        sun_colour: four(&root, SUN_COLOUR).unwrap_or_default(),
        sun_colour_on_characters: four(&root, SUN_COLOUR_ON_CHARACTERS),
        sun_occluded_on_characters: root.u8(SUN_OCCLUDED_ON_CHARACTERS).map(|b| b != 0),
        force_character_lighting: root.i8(FORCE_CHARACTER_LIGHTING).unwrap_or(0) != 0,
        has_atmo_data: root.has(ATMOSPHERE),
        atmosphere: root.child(ATMOSPHERE).map_or_default(|s| by_name(&s)),
        has_cloud_data: root.has(CLOUDS),
        clouds: root.child(CLOUDS).map_or_default(|s| by_name(&s)),
        trees: root
            .structs(TREES)
            .iter()
            .map(|tree| tree.string(TREE_FILE).unwrap_or_default())
            .collect(),
        tree_tint: four(&root, TREE_TINT).unwrap_or(NO_TINT),
        global_wind: text(GLOBAL_WIND),
        local_winds: root
            .structs(LOCAL_WINDS)
            .iter()
            .map(|wind| LocalWind {
                at: point(wind, POSITION),
                file: wind.string(WIND_FILE).unwrap_or_default(),
                radius: wind.f32(WIND_RADIUS).unwrap_or(0.0),
            })
            .collect(),
        chunks,
        fog,
        start_point: text(START_POINT),
        cutoff_height: root.i32(CUTOFF_HEIGHT),
        cutoff_enabled: root.i8(CUTOFF_ENABLED).map(|b| b != 0),
        minimap_lower: point(&root, MINIMAP_LOWER),
        minimap_upper: point(&root, MINIMAP_UPPER),
        light_subsets: root
            .structs(LIGHT_SUBSETS)
            .iter()
            .map(|subset| subset.numbers(LIGHT_SUBSET_ENTRIES))
            .collect(),
    })
}

fn effect(s: &gff4::Struct<'_>) -> FrameEffect {
    FrameEffect {
        file: s.string(EFFECT_FILE).unwrap_or_default(),
        name: s.string(EFFECT_NAME).unwrap_or_default(),
        parameters: s
            .structs(EFFECT_PARAMETERS)
            .iter()
            .map(|p| EffectParameter {
                name: p.string(EFFECT_PARAMETER_NAME).unwrap_or_default(),
                value: p.floats(EFFECT_PARAMETER_VALUE).map_or_default(|f| f.to_vec()),
            })
            .collect(),
    }
}

/// A struct's fields, each by its name, in the file's order: the atmosphere's and the clouds'.
fn by_name(s: &gff4::Struct<'_>) -> Vec<NamedFloats> {
    s.fields()
        .iter()
        .map(|field| NamedFloats {
            name: SKY_NAMES
                .iter()
                .find(|(label, _)| *label == field.label)
                .map_or_else(|| field.label.to_string(), |(_, name)| (*name).to_owned()),
            floats: s.floats(field.label).map_or_default(|f| f.to_vec()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::test_file::{
        COLOR, F32, Gff4, QUATERNION, S8, S32, STRING, STRUCT_REF, STRUCT_REFS, U8, U32, VECTOR3, VECTOR4,
    };
    use crate::gff4::{GENERIC, LIST};

    /// The templates' indices of a test layout.
    struct Shapes {
        top: u16,
        room: u16,
        effect: u16,
        parameter: u16,
        tree: u16,
        wind: u16,
        subset: u16,
        sky: u16,
    }

    /// A layout's templates, the top struct's with or without the chunk fields.
    fn shapes(b: &mut Gff4) -> Shapes {
        // Templates refer to one another by index: the top is 0, then the rest in this order.
        let (room, effect, parameter, tree, wind, subset, sky) = (1, 2, 3, 4, 5, 6, 7);
        let top = b.template(
            *b"ARL ",
            &[
                (AREA_ID, S32, 0),
                (AREA_NAME, STRING, 0),
                (ROOMS, room, STRUCT_REFS),
                (SKY_DOME, STRING, 0),
                (EFFECTS, effect, STRUCT_REFS),
                (GLOBAL_WIND, STRING, 0),
                (LOCAL_WINDS, wind, STRUCT_REFS),
                (IS_CHUNKED, S8, 0),
                (CHUNK_ROWS, S32, 0),
                (CHUNK_COLUMNS, S32, 0),
                (CHUNK_WIDTH, F32, 0),
                (CHUNK_HEIGHT, F32, 0),
                (CUTOFF_HEIGHT, S32, 0),
                (SUN_OCCLUDED_ON_CHARACTERS, U8, 0),
                (SUN_DIRECTION, VECTOR3, 0),
                (SUN_COLOUR, COLOR, 0),
                (TREES, tree, STRUCT_REFS),
                (LIGHT_SUBSETS, subset, STRUCT_REFS),
                (ATMOSPHERE, sky, STRUCT_REF),
            ],
        );
        b.template(
            *b"ROOM",
            &[(ROOM_ID, S32, 0), (ROOM_FILE, STRING, 0), (ROOM_LOWER, VECTOR3, 0)],
        );
        b.template(
            *b"FBEF",
            &[
                (EFFECT_FILE, STRING, 0),
                (EFFECT_NAME, STRING, 0),
                (EFFECT_PARAMETERS, parameter, STRUCT_REFS),
            ],
        );
        b.template(
            *b"FBPR",
            &[(EFFECT_PARAMETER_NAME, STRING, 0), (EFFECT_PARAMETER_VALUE, GENERIC, 0)],
        );
        b.template(*b"TREE", &[(TREE_FILE, STRING, 0)]);
        b.template(
            *b"WIND",
            &[(POSITION, VECTOR4, 0), (WIND_FILE, STRING, 0), (WIND_RADIUS, F32, 0)],
        );
        b.template(*b"LSUB", &[(LIGHT_SUBSET_ENTRIES, U32, LIST)]);
        b.template(*b"ATMO", &[(22520, F32, 0), (22999, QUATERNION, 0)]);
        Shapes {
            top,
            room,
            effect,
            parameter,
            tree,
            wind,
            subset,
            sky,
        }
    }

    /// A layout of one room, one effect with one parameter and one empty effect, a tree, a local wind, a light subset
    /// and an atmosphere of two fields, the sun given, the chunk switch `chunked`.
    fn layout(chunked: bool) -> Vec<u8> {
        let mut b = Gff4::new(*b"ARL ", *b"V1.0");
        let k = shapes(&mut b);
        let top = b.add_unset(k.top);
        b.i32(top, AREA_ID, 54);
        b.string(top, AREA_NAME, "Circle Tower");
        b.string(top, SKY_DOME, "sb_day");
        b.string(top, GLOBAL_WIND, "oth000d_193.wnd");
        b.u8(top, IS_CHUNKED, u8::from(chunked));
        b.i32(top, CUTOFF_HEIGHT, 2);
        b.u8(top, SUN_OCCLUDED_ON_CHARACTERS, 1);
        b.floats(top, SUN_DIRECTION, &[0.0, 0.6, -0.8]);
        b.floats(top, SUN_COLOUR, &[1.0, 0.9, 0.8, 1.0]);
        let room = b.add_unset(k.room);
        b.i32(room, ROOM_ID, 1325);
        b.string(room, ROOM_FILE, "lak302d_1325");
        b.floats(room, ROOM_LOWER, &[-1.0, -2.0, -3.0]);
        b.structs(top, ROOMS, &[room]);
        let bloom = b.add_unset(k.effect);
        b.string(bloom, EFFECT_NAME, "da_bloom");
        let brightness = b.add_unset(k.parameter);
        b.string(brightness, EFFECT_PARAMETER_NAME, "Brightness");
        // A generic value held in place: its type's word, then the float.
        b.put(
            brightness,
            EFFECT_PARAMETER_VALUE,
            &[u32::from(F32).to_le_bytes(), 1.5f32.to_le_bytes()].concat(),
        );
        b.structs(bloom, EFFECT_PARAMETERS, &[brightness]);
        let empty = b.add_unset(k.effect);
        b.structs(top, EFFECTS, &[bloom, empty]);
        let tree = b.add_unset(k.tree);
        b.string(tree, TREE_FILE, "tree_oak.spt");
        b.structs(top, TREES, &[tree]);
        let wind = b.add_unset(k.wind);
        b.floats(wind, POSITION, &[4.0, 5.0, 6.0, 0.0]);
        b.f32(wind, WIND_RADIUS, 12.5);
        b.structs(top, LOCAL_WINDS, &[wind]);
        let subset = b.add_unset(k.subset);
        b.list(
            subset,
            LIGHT_SUBSET_ENTRIES,
            2,
            &[7u32.to_le_bytes(), u32::MAX.to_le_bytes()].concat(),
        );
        b.structs(top, LIGHT_SUBSETS, &[subset]);
        let sky = b.add_unset(k.sky);
        b.f32(sky, 22520, 0.25);
        b.floats(sky, 22999, &[1.0, 2.0, 3.0, 4.0]);
        b.child(top, ATMOSPHERE, sky);
        b.bytes()
    }

    /// A layout's own fields shall read as written, and a field it lacks as its default: no layout name, no tint
    /// given (none), no cutoff switch (none).
    #[test]
    fn a_layout_reads_its_fields() {
        let l = read(&layout(false)).expect("a layout");
        assert_eq!(l.id, 54);
        assert_eq!(l.name, "Circle Tower");
        assert_eq!(l.layout_name, "");
        assert_eq!(l.sky_dome, "sb_day");
        assert_eq!(l.global_wind, "oth000d_193.wnd");
        assert_eq!(l.cutoff_height, Some(2));
        assert_eq!(l.cutoff_enabled, None);
        assert_eq!(l.sun_occluded_on_characters, Some(true));
        assert_eq!(l.sun_direction, [0.0, 0.6, -0.8]);
        assert_eq!(l.sun_colour, [1.0, 0.9, 0.8, 1.0]);
        assert_eq!(l.sun_colour_on_characters, None);
        assert_eq!(l.tree_tint, [1.0; 4]);
        assert_eq!(l.chunks, None);
    }

    /// The rooms, trees, winds and light subsets shall read in the file's order, each field as written; a room's
    /// upper corner the file lacks is the origin.
    #[test]
    fn a_layout_reads_its_lists() {
        let l = read(&layout(false)).expect("a layout");
        assert_eq!(
            l.rooms,
            [LevelRoom {
                id: 1325,
                file: "lak302d_1325".into(),
                lower: [-1.0, -2.0, -3.0],
                upper: [0.0; 3],
            }]
        );
        assert_eq!(l.trees, ["tree_oak.spt"]);
        assert_eq!(
            l.local_winds,
            [LocalWind {
                at: [4.0, 5.0, 6.0],
                file: String::new(),
                radius: 12.5,
            }]
        );
        assert_eq!(l.light_subsets, [vec![7, u32::MAX]]);
    }

    /// An effect shall give each parameter's generic value's floats; an effect that names no file and no effect is
    /// left out.
    #[test]
    fn a_layouts_effects_leave_out_the_empty_ones() {
        let l = read(&layout(false)).expect("a layout");
        assert_eq!(l.effects.len(), 1);
        assert_eq!(l.effects[0].name, "da_bloom");
        assert_eq!(l.effects[0].parameters[0].name, "Brightness");
        assert_eq!(l.effects[0].parameters[0].value, [1.5]);
        assert_eq!(l.effects[0].parameters[0].first(), 1.5);
    }

    /// The atmosphere's fields shall be named as xoreos names them, an unknown one by its number, each with its floats;
    /// a layout without clouds has none, and says so.
    #[test]
    fn the_atmosphere_is_read_by_name() {
        let l = read(&layout(false)).expect("a layout");
        assert!(l.has_atmo_data);
        assert!(!l.has_cloud_data);
        assert_eq!(
            l.atmosphere,
            [
                NamedFloats {
                    name: "AtmoSunIntensity".into(),
                    floats: vec![0.25],
                },
                NamedFloats {
                    name: "22999".into(),
                    floats: vec![1.0, 2.0, 3.0, 4.0],
                },
            ]
        );
        assert!(l.clouds.is_empty());
    }

    /// A chunked layout whose rows are 0 shall be refused, as the engine refuses to load it.
    #[test]
    fn a_chunked_layout_without_chunks_is_refused() {
        assert!(read(&layout(true)).is_err());
    }

    /// A GFF4 with no room list shall be refused, and so shall bytes cut short.
    #[test]
    fn what_is_no_layout_is_refused() {
        let mut b = Gff4::new(*b"ARL ", *b"V1.0");
        let top = b.template(*b"ARL ", &[(AREA_ID, S32, 0)]);
        b.add_unset(top);
        assert!(read(&b.bytes()).is_err());
        let whole = layout(false);
        assert!(read(&whole[..20]).is_err());
    }

    /// `IAreaLayout::ReadAtmosphere` (0x005D00B0) looks AtmoData and CloudData up each on its own: a layout with
    /// neither shall read, marking both absent with no value of either; a layout with CloudData alone shall mark the
    /// clouds present and the atmosphere absent.
    #[test]
    fn a_layout_says_which_of_the_atmosphere_and_the_clouds_it_has() {
        let mut b = Gff4::new(*b"ARL ", *b"V1.0");
        let top = b.template(*b"ARL ", &[(ROOMS, 1, STRUCT_REFS)]);
        b.template(*b"ROOM", &[(ROOM_ID, S32, 0)]);
        let root = b.add_unset(top);
        b.structs(root, ROOMS, &[]);
        let bare = read(&b.bytes()).expect("a layout with no atmosphere");
        assert!(!bare.has_atmo_data && !bare.has_cloud_data);
        assert!(bare.atmosphere.is_empty() && bare.clouds.is_empty());

        let mut b = Gff4::new(*b"ARL ", *b"V1.0");
        let top = b.template(*b"ARL ", &[(ROOMS, 1, STRUCT_REFS), (CLOUDS, 2, STRUCT_REF)]);
        b.template(*b"ROOM", &[(ROOM_ID, S32, 0)]);
        let sky = b.template(*b"CLOU", &[(22621, F32, 0)]);
        let root = b.add_unset(top);
        b.structs(root, ROOMS, &[]);
        let clouds = b.add_unset(sky);
        b.f32(clouds, 22621, 0.4);
        b.child(root, CLOUDS, clouds);
        let clouded = read(&b.bytes()).expect("a layout with clouds alone");
        assert!(!clouded.has_atmo_data && clouded.has_cloud_data);
        assert_eq!(
            clouded.clouds,
            [NamedFloats {
                name: "CloudSharpness".into(),
                floats: vec![0.4],
            }]
        );
    }

    #[test]
    fn moon_cloud_alpha_is_named_and_exterior_env_fog_is_parsed() {
        let mut b = Gff4::new(*b"ARL ", *b"V1.0");
        let (room, sky) = (1, 2);
        let top = b.template(
            *b"ARL ",
            &[
                (ROOMS, room, STRUCT_REFS),
                (IS_CHUNKED, S8, 0),
                (CHUNK_ROWS, S32, 0),
                (CHUNK_COLUMNS, S32, 0),
                (CHUNK_WIDTH, F32, 0),
                (CHUNK_HEIGHT, F32, 0),
                (3165, VECTOR3, 0),
                (3166, F32, 0),
                (3167, F32, 0),
                (3168, U8, 0),
                (3169, F32, 0),
                (ATMOSPHERE, sky, STRUCT_REF),
            ],
        );
        let _room = b.template(*b"ROOM", &[(ROOM_ID, S32, 0)]);
        let sky_t = b.template(*b"ATMO", &[(22702, F32, 0)]);

        let root = b.add_unset(top);
        b.structs(root, ROOMS, &[]);
        b.u8(root, IS_CHUNKED, 1);
        b.i32(root, CHUNK_ROWS, 2);
        b.i32(root, CHUNK_COLUMNS, 2);
        b.f32(root, CHUNK_WIDTH, 32.0);
        b.f32(root, CHUNK_HEIGHT, 32.0);
        b.floats(root, 3165, &[0.1, 0.2, 0.3]);
        b.f32(root, 3166, 80.0);
        b.f32(root, 3167, 0.6);
        b.u8(root, 3168, 1);
        b.f32(root, 3169, 10.0);
        let atmo = b.add_unset(sky_t);
        b.f32(atmo, 22702, 0.75);
        b.child(root, ATMOSPHERE, atmo);

        let parsed = read(&b.bytes()).expect("exterior layout");
        assert_eq!(
            parsed.atmosphere,
            [NamedFloats {
                name: "MoonCloudAlpha".into(),
                floats: vec![0.75],
            }]
        );
        assert_eq!(
            parsed.fog,
            Some(EnvFog {
                color: [0.1, 0.2, 0.3],
                min_distance: 10.0,
                max_distance: 80.0,
                max_intensity: 0.6,
            })
        );
    }
}
