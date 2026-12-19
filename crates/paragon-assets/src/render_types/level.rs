use paragon_formats::level::layout as fmt_level;

use crate::{Error, Result, profile};

/// A frame buffer effect a level turns on, with its parameters' values.
#[derive(Clone, Debug)]
pub struct FrameEffect {
    /// "da_bloom", "da_hsvmatrix", "da_fade", "da_dof".
    pub name: String,
    pub parameters: Vec<(String, f32)>,
}

impl FrameEffect {
    pub fn parameter(&self, name: &str) -> Option<f32> {
        self.parameters
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| *v)
    }
}

/// A room's bounds as the layout lists them (EnvRoomLowerLeftPoint 3140, EnvRoomUpperRightPoint 3141), in the level's
/// space; each the origin where the layout gives none. The engine keeps them by the room's number
/// (`IAreaLayout::Load` 0x005D1290) and takes a room's centre from them (`CRoom::LoadRml` 0x005D3750).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LevelRoom {
    pub lower: [f32; 3],
    pub upper: [f32; 3],
}

/// The AtmoData floats `IAreaLayout::ReadAtmosphere` (0x005D00B0) reads whenever the layout has the struct, with no
/// test of the field: one the struct lacks is read as 0.
const ATMO_READ_ALWAYS: [&str; 6] = [
    "AtmoSunIntensity",
    "AtmoTurbidity",
    "AtmoEarthReflectance",
    "AtmoMieMultiplier",
    "AtmoRayleighMultiplier",
    "AtmoDistanceMultiplier",
];

/// CloudData's floats, read the same way whenever the layout has the struct.
const CLOUD_READ_ALWAYS: [&str; 5] = [
    "CloudDensity",
    "CloudSharpness",
    "CloudDepth",
    "CloudRangeMultiplier1",
    "CloudRangeMultiplier2",
];

/// CloudData's colour, read with the others: three floats, each 0 where the struct lacks the field.
const CLOUD_COLOUR: &str = "CloudColor";

/// What a field the engine reads without testing for it holds where its struct lacks it.
const READ_AS_ZERO: [f32; 3] = [0.0; 3];

/// A level's layout (`<level>.arl`): its sun, sky dome, frame buffer effects and atmosphere.
#[derive(Clone, Debug, Default)]
pub struct LevelLayout {
    pub sky_dome: String,
    /// The area's wind file (a .wnd, EnvAreaGlobalwindResRef); empty for none.
    pub wind: String,
    /// The way the sun's light travels, in the level's space; zero where there is no sun.
    pub sun_direction: [f32; 3],
    /// rgba, all 0 where the level has no sun.
    pub sun_colour: [f32; 4],
    /// The sun's colour on figures (EnvAreaSunlightColorChar), where the file gives one.
    pub sun_colour_char: Option<[f32; 4]>,
    pub effects: Vec<FrameEffect>,
    /// The atmosphere's and the clouds' values as the file has them, by field name: "AtmoFogColor",
    /// "AtmoFogIntensity", ... [`Self::atmosphere`] is how the engine reads one.
    pub atmosphere: Vec<(String, Vec<f32>)>,
    /// Whether the file has AtmoData (22500) and CloudData (22600): `IAreaLayout::ReadAtmosphere` (0x005D00B0) looks
    /// each up on its own, and what it leaves for a field the file lacks depends on whether the field's struct is
    /// there ([`Self::atmosphere`]).
    pub has_atmo_data: bool,
    pub has_cloud_data: bool,
    /// The level's SpeedTree files (`.spt`, as the layout names them); a room's trees count in
    /// this order.
    pub trees: Vec<String>,
    /// Their tint, rgba (EnvTreeColorLevelTint).
    pub tree_tint: [f32; 4],
    /// The level's rooms: each its number (the one a room's `sees`, a placeable's RoomIDs and a collision actor's
    /// room use) and its definition's name with no extension.
    pub rooms: Vec<(i32, String)>,
    /// Each room's bounds, in the order of [`Self::rooms`].
    pub room_bounds: Vec<LevelRoom>,
    /// The minimap's corners (EnvMinimapLowerLeftPoint 3138, then EnvMinimapUpperRightPoint 3139), in the level's
    /// space; each the origin where the file gives none.
    pub minimap_bounds: [[f32; 3]; 2],
    /// A chunked (terrain) area: EnvAreaChunkIsChunk (3122), the engine's ChunkManager +0x7C, which
    /// chooses GroundHeight's mask (lib-agent-2).
    pub chunked: bool,
    /// The cutoff system's: EnvAreaCutoffHeight (3129), which of the explore camera's heights the roofs fade
    /// above, and EnvAreaCutoffSystemEnabled (3134), where the file gives them.
    pub cutoff_height: Option<i32>,
    pub cutoff_enabled: Option<bool>,
    /// EnvAreaSunlightCanBeOccludedChar (3148), where the file gives it: whether a figure's share of the sun
    /// follows the light subset of the cell it stands on.
    pub sun_occluded_char: Option<bool>,
    /// LvlLightSubsetList (3800): each subset's entries as written, which the walk grid's
    /// [`Grid::light_subsets`](crate::Grid::light_subsets) index.
    pub light_subsets: Vec<Vec<u32>>,
}

impl LevelLayout {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core LevelLayout::parse");
        let layout = fmt_level::read(bytes).map_err(|e| Error(format!("not a level layout: {e}")))?;
        Ok(Self {
            sky_dome: layout.sky_dome,
            wind: layout.global_wind,
            sun_direction: layout.sun_direction,
            sun_colour: layout.sun_colour,
            sun_colour_char: layout.sun_colour_on_characters,
            effects: layout
                .effects
                .into_iter()
                .map(|effect| FrameEffect {
                    parameters: effect
                        .parameters
                        .into_iter()
                        .map(|parameter| {
                            let value = parameter.first();
                            (parameter.name, value)
                        })
                        .collect(),
                    name: effect.name,
                })
                .collect(),
            // The atmosphere's values, then the clouds' (CloudDensity, ...): one list, the names differ.
            atmosphere: layout
                .atmosphere
                .into_iter()
                .chain(layout.clouds)
                .map(|value| (value.name, value.floats))
                .collect(),
            has_atmo_data: layout.has_atmo_data,
            has_cloud_data: layout.has_cloud_data,
            trees: layout.trees,
            tree_tint: layout.tree_tint,
            room_bounds: layout
                .rooms
                .iter()
                .map(|room| LevelRoom {
                    lower: room.lower,
                    upper: room.upper,
                })
                .collect(),
            rooms: layout.rooms.into_iter().map(|room| (room.id, room.file)).collect(),
            minimap_bounds: [layout.minimap_lower, layout.minimap_upper],
            chunked: layout.chunks.is_some(),
            cutoff_height: layout.cutoff_height,
            cutoff_enabled: layout.cutoff_enabled,
            sun_occluded_char: layout.sun_occluded_on_characters,
            light_subsets: layout.light_subsets,
        })
    }

    /// An atmosphere or cloud value's floats by field name, as the area's load reads the field
    /// (`IAreaLayout::ReadAtmosphere` 0x005D00B0): the file's floats where it gives any. A field the file lacks is
    /// read as 0 where the load reads it without testing for it, which it does for six of AtmoData's floats
    /// ([`ATMO_READ_ALWAYS`]) and all of CloudData's values whenever the layout has their struct. It is none where the
    /// load reads nothing: the field's struct is absent, or the load tests for the field first. The engine's block
    /// then keeps what it held before the load, `AtmosphereSky::SetDefaults(0)`'s value (0x0055C910), or what the load
    /// puts in its stead (AtmoSunColor, AtmoAlpha and the water's fog), which is the caller's to give.
    pub fn atmosphere(&self, name: &str) -> Option<&[f32]> {
        let written = self
            .atmosphere
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_slice());
        match written {
            Some(floats) if !floats.is_empty() => written,
            _ => self.read_as_zero(name).or(written),
        }
    }

    /// Part of [`Self::atmosphere`]: the zeros a field holds that the load reads without testing for it, where the
    /// layout has the field's struct; none for any other field.
    fn read_as_zero(&self, name: &str) -> Option<&'static [f32]> {
        let named = |names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(name));
        if (self.has_atmo_data && named(&ATMO_READ_ALWAYS)) || (self.has_cloud_data && named(&CLOUD_READ_ALWAYS)) {
            Some(&READ_AS_ZERO[..1])
        } else if self.has_cloud_data && name.eq_ignore_ascii_case(CLOUD_COLOUR) {
            Some(&READ_AS_ZERO)
        } else {
            None
        }
    }

    pub fn effect(&self, name: &str) -> Option<&FrameEffect> {
        self.effects.iter().find(|e| e.name.eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::gff4::{self, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};

    /// While AtmoData is present, a float `IAreaLayout::ReadAtmosphere` (0x005D00B0) reads without testing for it
    /// shall be 0 where the struct lacks it, and the file's value where the struct has it; a field the load tests for
    /// first shall be none where the struct lacks it.
    #[test]
    fn a_present_atmosphere_reads_its_missing_untested_floats_as_zero() {
        let layout = LevelLayout {
            has_atmo_data: true,
            atmosphere: vec![("AtmoTurbidity".into(), vec![3.0])],
            ..LevelLayout::default()
        };
        assert_eq!(layout.atmosphere("AtmoTurbidity"), Some(&[3.0][..]));
        for name in ATMO_READ_ALWAYS.iter().filter(|name| **name != "AtmoTurbidity") {
            assert_eq!(layout.atmosphere(name), Some(&[0.0][..]), "{name}");
        }
        for tested in [
            "AtmoSunColor",
            "AtmoFogColor",
            "AtmoFogIntensity",
            "AtmoFogCap",
            "MoonScale",
        ] {
            assert_eq!(layout.atmosphere(tested), None, "{tested}");
        }
        // CloudData is looked up apart from AtmoData: absent, the load skips its values.
        assert_eq!(layout.atmosphere("CloudDensity"), None);
        assert_eq!(layout.atmosphere(CLOUD_COLOUR), None);
    }

    /// While CloudData is present, each of its five floats and its colour shall be 0 where the struct lacks it, as
    /// `IAreaLayout::ReadAtmosphere` (0x005D00B0) reads all six without testing for them.
    #[test]
    fn present_clouds_read_their_missing_values_as_zero() {
        let layout = LevelLayout {
            has_cloud_data: true,
            atmosphere: vec![("CloudDepth".into(), vec![-80.0])],
            ..LevelLayout::default()
        };
        assert_eq!(layout.atmosphere("CloudDepth"), Some(&[-80.0][..]));
        for name in CLOUD_READ_ALWAYS.iter().filter(|name| **name != "CloudDepth") {
            assert_eq!(layout.atmosphere(name), Some(&[0.0][..]), "{name}");
        }
        assert_eq!(layout.atmosphere(CLOUD_COLOUR), Some(&[0.0; 3][..]));
        // AtmoData is absent: the load skips its floats.
        assert_eq!(layout.atmosphere("AtmoSunIntensity"), None);
    }

    /// While a struct is absent, none of its fields shall be read: the engine's block keeps its defaults.
    #[test]
    fn an_absent_atmosphere_and_absent_clouds_read_nothing() {
        let layout = LevelLayout::default();
        for name in ATMO_READ_ALWAYS.iter().chain(&CLOUD_READ_ALWAYS).chain(&[CLOUD_COLOUR]) {
            assert_eq!(layout.atmosphere(name), None, "{name}");
        }
    }

    /// A parsed layout shall say which of AtmoData and CloudData its file has, and give each room's bounds in the
    /// rooms' order and the minimap's corners as the file has them.
    #[test]
    fn a_parsed_layout_keeps_its_struct_presence_room_bounds_and_minimap_corners() {
        const ROOMS: u32 = 3016;
        const ROOM_ID: u32 = 3031;
        const MINIMAP_LOWER: u32 = 3138;
        const MINIMAP_UPPER: u32 = 3139;
        const ROOM_LOWER: u32 = 3140;
        const ROOM_UPPER: u32 = 3141;
        const ATMO_DATA: u32 = 22500;
        const ATMO_TURBIDITY: u32 = 22521;

        let mut writer = Writer::new("ARL ", "V0.1");
        let room = writer.add_template(
            "ROOM",
            &[
                FieldSpec::scalar(ROOM_ID, Type::S32),
                FieldSpec::scalar(ROOM_LOWER, Type::Vector3),
                FieldSpec::scalar(ROOM_UPPER, Type::Vector3),
            ],
        );
        let atmo = writer.add_template("ATMO", &[FieldSpec::scalar(ATMO_TURBIDITY, Type::F32)]);
        let root = writer.root(
            "ARLT",
            &[
                FieldSpec::of_struct(ROOMS, room, gff4::LIST),
                FieldSpec::scalar(MINIMAP_LOWER, Type::Vector3),
                FieldSpec::scalar(MINIMAP_UPPER, Type::Vector3),
                FieldSpec::of_struct(ATMO_DATA, atmo, 0),
            ],
        );
        writer.vector3(root, MINIMAP_LOWER, [-12.5, -24.0, 0.0]);
        writer.vector3(root, MINIMAP_UPPER, [48.5, 96.0, 10.0]);
        let rooms = writer.structs(root, ROOMS, 2);
        writer.i32(rooms[0], ROOM_ID, 7);
        writer.vector3(rooms[0], ROOM_LOWER, [-1.0, -2.0, -3.0]);
        writer.vector3(rooms[0], ROOM_UPPER, [1.0, 2.0, 3.0]);
        writer.i32(rooms[1], ROOM_ID, 9);
        writer.vector3(rooms[1], ROOM_LOWER, [10.0, 20.0, 0.0]);
        writer.vector3(rooms[1], ROOM_UPPER, [30.0, 40.0, 5.0]);
        let atmosphere = writer.child(root, ATMO_DATA);
        writer.f32(atmosphere, ATMO_TURBIDITY, 3.0);

        let layout = LevelLayout::parse(&writer.save()).expect("a layout");
        assert!(layout.has_atmo_data);
        assert!(!layout.has_cloud_data);
        assert_eq!(layout.atmosphere("AtmoTurbidity"), Some(&[3.0][..]));
        assert_eq!(layout.atmosphere("AtmoSunIntensity"), Some(&[0.0][..]));
        assert_eq!(layout.rooms.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [7, 9]);
        assert_eq!(
            layout.room_bounds,
            [
                LevelRoom {
                    lower: [-1.0, -2.0, -3.0],
                    upper: [1.0, 2.0, 3.0],
                },
                LevelRoom {
                    lower: [10.0, 20.0, 0.0],
                    upper: [30.0, 40.0, 5.0],
                },
            ]
        );
        assert_eq!(layout.minimap_bounds, [[-12.5, -24.0, 0.0], [48.5, 96.0, 10.0]]);
    }
}
