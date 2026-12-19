use paragon_formats::anb;
use paragon_formats::level::{lights as fmt_lights, room as fmt_room};

use crate::{Error, Result, profile};

/// A lightmapped part of a placed model.
#[derive(Clone, Debug)]
pub struct LightmapPart {
    pub part: String,
    pub atlas: String,
    /// u and v offset, u and v scale into the atlas.
    pub offset_scale: [f32; 4],
}

/// A model placed in a room.
#[derive(Clone, Debug)]
pub struct Placed {
    pub file: String,
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub scale: f32,
    pub parts: Vec<LightmapPart>,
    /// EnvModelInstanceID (3320, core's level::Placed::instanceId): the name part of its own lightmap where it has no
    /// atlas (DAOLib dev/MATERIALS.md, "The texture variant"); empty where the file gives none.
    pub instance_id: String,
    /// The values its emitters take by name (core's level::Placed::userParams, DAOLib #212), as
    /// "fire" = (1, 1, 1, 1), in the file's order; a name not given is (0, 0, 0, 1).
    pub user_params: Vec<(String, [f32; 4])>,
    /// EnvModelCutAwayOverride (core's level::Placed::cutAwayOverride, DAOLib #241): 0 none, 1 none of its meshes cut
    /// away, 2 all of them and its effects faded by the area's cutoff (DAOLib dev/CAMERA.md, "Object flag 8").
    pub cut_away_override: u8,
    /// EnvModelDefaultAnimation (3504, core's level::Placed::defaultAnimation, DAOLib #262): the node of its blend tree
    /// it plays from the start, a windmill's wheel turning (`fhec_windmillwhl_0.wind`); empty for none.
    pub default_animation: String,
    /// EnvModelBlendTreeName (3505, core's level::Placed::blendTree): that tree, `<this>.anb`, the room's own
    /// ([`RoomAnimTree`]); empty for none.
    pub blend_tree: String,
    /// Bounding sphere centre (`0xcf9` / 3321) in the level's space (`EC::CExteriorChunk::LoadTileLevel` 0x005CF030).
    pub bounds_center: Option<[f32; 3]>,
    /// Bounding sphere radius (`0xcfa` / 3322); 0 where absent.
    pub bounds_radius: f32,
}

/// A node of a room's animation tree ([`RoomAnimTree::find`]): its clip, Speed and NoLoop.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomAnimNode {
    /// The clip's file, `fhec_windmillwhl_0.wind.ani`.
    pub clip: String,
    pub speed: f32,
    pub no_loop: bool,
}

/// A room's animation tree (`<room>.anb`, XML).
pub struct RoomAnimTree(anb::RoomTree);

impl RoomAnimTree {
    /// A room's animation tree (`<room>.anb` in the level's rim, XML; core's anb::RoomTreeOf, DAOLib #262).
    pub fn parse(xml: &[u8]) -> Result<Self> {
        anb::read_room(xml)
            .map(Self)
            .map_err(|e| Error(format!("not a room animation tree: {e}")))
    }

    /// The node of a name, in any case (core's RoomTree::Find); none for a name no node with a clip has.
    pub fn find(&self, node: &str) -> Option<RoomAnimNode> {
        // The shim took the name as a C string: one with a NUL found nothing.
        if node.contains('\0') {
            return None;
        }
        self.0.find(node).map(|n| RoomAnimNode {
            clip: n.file.clone(),
            speed: n.speed,
            no_loop: n.no_loop,
        })
    }
}

/// A SpeedTree tree or grass placed in a room (core's level::PlacedTree, DAOLib #182), in the
/// room's space.
#[derive(Clone, Copy, Debug)]
pub struct PlacedTree {
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub scale: f32,
    /// Its model: an index into the level layout's trees ([`LevelLayout::trees`]).
    pub tree: i32,
    /// Red, green, blue, alpha.
    pub tint: [f32; 4],
    /// The engine's step of how far it is drawn, 0 to 3.
    pub draw_distance: i32,
}

pub use fmt_room::EnvFog;

/// A room's definition (`.rml`): its place, what it sees and opens onto, its fog and dynamic shadow, and its placed
/// models and trees.
pub struct Room(fmt_room::Room);

impl Room {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Room::parse");
        fmt_room::read(bytes)
            .map(Self)
            .map_err(|e| Error(format!("not a room definition: {e}")))
    }

    /// The room's place and turn (x, y, z, w) in the level.
    pub fn transform(&self) -> ([f32; 3], [f32; 4]) {
        (self.0.at, self.0.turn)
    }

    /// The room's fog: EnvFogColor (3165), EnvFogMinDistance (3169), EnvFogMaxDistance (3166) and EnvFogMaxIntensity
    /// (3167), which `CRoom::LoadRml` (0x005D3750) takes only where EnvFogEnabled (3168) is not 0; none for a room with
    /// its fog off. 3165 is the fog's colour and no place: a room's file holds no centre of its bounds, which the
    /// exe takes from the level layout's room (EnvRoomLowerLeftPoint and EnvRoomUpperRightPoint, halved).
    pub fn fog(&self) -> Option<EnvFog> {
        self.0.fog
    }

    /// EnvRoomDynShadowEnabled (3055): whether the room takes the dynamic shadow, a signed byte above 0; on for a room
    /// whose file gives none (`CRoom::LoadRml` 0x005D3750 reads it with a default of 1).
    pub fn dynamic_shadow_enabled(&self) -> bool {
        self.0.dynamic_shadow_enabled
    }

    /// The way the room's dynamic shadow falls, x, y, z, w: DynamicShadowVectorGame (3107) where the file has the
    /// field, (0, 0, -1, 1) for one unset; else EnvRoomDynShadowDirection (3054) with a w of 0, (0, 0, -1, 0) for a room
    /// with neither (`CRoom::LoadRml` 0x005D3750).
    pub fn dynamic_shadow_direction(&self) -> [f32; 4] {
        self.0.dynamic_shadow_direction
    }

    /// The numbers of the rooms seen from this one.
    pub fn sees(&self) -> Vec<u32> {
        self.0.sees.clone()
    }

    /// The numbers of the rooms it opens onto (EnvRoomConnectivityList, 3099); empty in most levels.
    pub fn connects(&self) -> Vec<u32> {
        self.0.connects.clone()
    }

    /// EnvRoomLightVisList (3164, core's level::Room::lightVis, DAOLib #243): the rooms its lights reach besides its
    /// own; a single -1 reaches all. Empty where the file has none.
    pub fn light_vis(&self) -> Vec<i32> {
        self.0.light_vis.clone()
    }

    pub fn models(&self) -> Vec<Placed> {
        self.0
            .models
            .iter()
            .map(|placed| Placed {
                file: placed.file.clone(),
                at: placed.at,
                turn: placed.turn,
                scale: placed.scale,
                parts: placed
                    .parts
                    .iter()
                    .map(|p| LightmapPart {
                        part: p.part.clone(),
                        atlas: p.atlas.clone(),
                        offset_scale: p.offset_scale,
                    })
                    .collect(),
                instance_id: placed.instance_id.clone(),
                user_params: placed.user_params.iter().map(|p| (p.name.clone(), p.value)).collect(),
                cut_away_override: placed.cut_away_override,
                default_animation: placed.default_animation.clone(),
                blend_tree: placed.blend_tree.clone(),
                bounds_center: placed.bounds_center,
                bounds_radius: placed.bounds_radius,
            })
            .collect()
    }

    /// The room's SpeedTree trees and grass.
    pub fn trees(&self) -> Vec<PlacedTree> {
        self.0
            .trees
            .iter()
            .map(|t| PlacedTree {
                at: t.at,
                turn: t.turn,
                scale: t.scale,
                tree: t.tree,
                tint: t.tint,
                draw_distance: i32::from(t.draw_distance),
            })
            .collect()
    }
}

/// A point light of a room's layout, in the layout's space.
#[derive(Clone, Debug)]
pub struct Lamp {
    pub name: String,
    pub at: [f32; 3],
    pub colour: [f32; 3],
    pub radius: f32,
    /// Flicker as the engine's RandomWaveController takes it; a variation of 0 is steady.
    pub variation: f32,
    pub period: f32,
    pub period_delta: f32,
    pub is_static: bool,
    /// What it lights: 2 the level (an _ll layout's lamps), 1 figures alone (an _lc layout's).
    pub affect_domain: u8,
    pub can_be_occluded: bool,
    /// The blueprint's Version: 0 for most; 38 of the 9024 lamps of the install's room layouts are not (Version 1
    /// scores by its brightness, render-32 item 3).
    pub version: u8,
}

/// A light probe of a room's layout.
#[derive(Clone, Debug)]
pub struct Probe {
    pub at: [f32; 3],
    /// Its reflection cube's file.
    pub cube: String,
    /// Red, green and blue 4x4 irradiance matrices; all 0 where never baked.
    pub irradiance: [f32; 48],
}

/// A room's layout (`<level>_<room>_ll.mmh`): its lamps, ambient light and probes.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub lamps: Vec<Lamp>,
    pub ambient: Option<[f32; 3]>,
    pub probes: Vec<Probe>,
}

impl Layout {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Layout::parse");
        let lights = fmt_lights::read(bytes).map_err(|e| Error(format!("not a GFF4 file: room layout: {e}")))?;
        Ok(Self {
            lamps: lights
                .lamps
                .into_iter()
                .map(|lamp| Lamp {
                    name: lamp.name,
                    at: lamp.at,
                    colour: lamp.colour,
                    radius: lamp.radius,
                    variation: lamp.variation,
                    period: lamp.period,
                    period_delta: lamp.period_delta,
                    is_static: lamp.is_static,
                    affect_domain: lamp.affect_domain,
                    can_be_occluded: lamp.can_be_occluded,
                    version: lamp.version,
                })
                .collect(),
            ambient: lights.ambient.map(|a| a.colour),
            probes: lights
                .probes
                .into_iter()
                .map(|probe| Probe {
                    at: probe.at,
                    cube: probe.cube,
                    irradiance: probe.irradiance,
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, StructAt, Writer};

    const MODELS: u32 = 3050;
    const DYN_SHADOW_ENABLED: u32 = 3055;
    const MODEL_FILE: u32 = 3063;
    const DYN_SHADOW_VECTOR_GAME: u32 = 3107;
    const FOG_COLOR: u32 = 3165;
    const FOG_MAX_DISTANCE: u32 = 3166;
    const FOG_MAX_INTENSITY: u32 = 3167;
    const FOG_ENABLED: u32 = 3168;
    const FOG_MIN_DISTANCE: u32 = 3169;

    /// A room's file with no models, its top struct having these fields besides the model list, filled by `fill`.
    fn room_with(fields: &[FieldSpec], fill: impl FnOnce(&mut Writer, StructAt)) -> Room {
        let mut w = Writer::new("RML ", "V4.0");
        let model = w.add_template("MODL", &[FieldSpec::scalar(MODEL_FILE, Type::String)]);
        let mut top = vec![FieldSpec::of_struct(MODELS, model, LIST)];
        top.extend_from_slice(fields);
        let root = w.root("ROOM", &top);
        fill(&mut w, root);
        Room::parse(&w.save()).expect("a room")
    }

    /// `CRoom::LoadRml` (0x005D3750) shall take a room's fog from EnvFogColor (3165), EnvFogMinDistance (3169),
    /// EnvFogMaxDistance (3166) and EnvFogMaxIntensity (3167) where EnvFogEnabled (3168) is not 0, its dynamic shadow
    /// off for an EnvRoomDynShadowEnabled (3055) of 0, and the shadow's way from DynamicShadowVectorGame (3107).
    #[test]
    fn load_rml_0x005d3750_gives_a_room_its_fog_and_its_dynamic_shadow() {
        let room = room_with(
            &[
                FieldSpec::scalar(DYN_SHADOW_ENABLED, Type::S8),
                FieldSpec::scalar(DYN_SHADOW_VECTOR_GAME, Type::Vector4),
                FieldSpec::scalar(FOG_COLOR, Type::Vector3),
                FieldSpec::scalar(FOG_MAX_DISTANCE, Type::F32),
                FieldSpec::scalar(FOG_MAX_INTENSITY, Type::F32),
                FieldSpec::scalar(FOG_ENABLED, Type::U8),
                FieldSpec::scalar(FOG_MIN_DISTANCE, Type::F32),
            ],
            |w, root| {
                w.u8(root, DYN_SHADOW_ENABLED, 0);
                w.vector4(root, DYN_SHADOW_VECTOR_GAME, [0.5, -0.5, -0.7, 1.0]);
                w.vector3(root, FOG_COLOR, [0.25, 0.05, 0.58]);
                w.f32(root, FOG_MAX_DISTANCE, 45.0);
                w.f32(root, FOG_MAX_INTENSITY, 0.85);
                w.u8(root, FOG_ENABLED, 1);
                w.f32(root, FOG_MIN_DISTANCE, 5.0);
            },
        );
        assert_eq!(
            room.fog(),
            Some(EnvFog {
                color: [0.25, 0.05, 0.58],
                min_distance: 5.0,
                max_distance: 45.0,
                max_intensity: 0.85,
            })
        );
        assert!(!room.dynamic_shadow_enabled());
        assert_eq!(room.dynamic_shadow_direction(), [0.5, -0.5, -0.7, 1.0]);
    }

    /// A room whose EnvFogEnabled (3168) is 0 shall have no fog whatever its EnvFogColor (3165), and a room with no
    /// dynamic shadow fields shall take the shadow, falling straight down with a w of 0 (`CRoom::LoadRml` 0x005D3750:
    /// the enabled byte's default of 1, EnvRoomDynShadowDirection's default of -z).
    #[test]
    fn load_rml_0x005d3750_leaves_a_room_with_its_fog_off_no_fog_and_the_default_shadow() {
        let room = room_with(
            &[
                FieldSpec::scalar(FOG_COLOR, Type::Vector3),
                FieldSpec::scalar(FOG_ENABLED, Type::U8),
            ],
            |w, root| {
                w.vector3(root, FOG_COLOR, [0.25, 0.05, 0.58]);
                w.u8(root, FOG_ENABLED, 0);
            },
        );
        assert_eq!(room.fog(), None);
        assert!(room.dynamic_shadow_enabled());
        assert_eq!(room.dynamic_shadow_direction(), [0.0, 0.0, -1.0, 0.0]);
    }
}
