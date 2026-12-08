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
    /// The atmosphere's values by field name: "AtmoFogColor", "AtmoFogIntensity", ...
    pub atmosphere: Vec<(String, Vec<f32>)>,
    /// The level's SpeedTree files (`.spt`, as the layout names them); a room's trees count in
    /// this order.
    pub trees: Vec<String>,
    /// Their tint, rgba (EnvTreeColorLevelTint).
    pub tree_tint: [f32; 4],
    /// The level's rooms: each its number (the one a room's `sees`, a placeable's RoomIDs and a collision actor's
    /// room use) and its definition's name with no extension.
    pub rooms: Vec<(i32, String)>,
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
            trees: layout.trees,
            tree_tint: layout.tree_tint,
            rooms: layout.rooms.into_iter().map(|room| (room.id, room.file)).collect(),
            chunked: layout.chunks.is_some(),
            cutoff_height: layout.cutoff_height,
            cutoff_enabled: layout.cutoff_enabled,
            sun_occluded_char: layout.sun_occluded_on_characters,
            light_subsets: layout.light_subsets,
        })
    }

    /// An atmosphere value's floats, by field name.
    pub fn atmosphere(&self, name: &str) -> Option<&[f32]> {
        self.atmosphere
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_slice())
    }

    pub fn effect(&self, name: &str) -> Option<&FrameEffect> {
        self.effects.iter().find(|e| e.name.eq_ignore_ascii_case(name))
    }
}
