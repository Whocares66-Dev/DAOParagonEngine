//! Pure-Rust SpeedTree RT 4.1 `.spt` binary token parser (`CSpeedTreeRT::LoadTree`).
//!
//! Parses every block present in Dragon Age: Origins `.spt` files into plain structs,
//! preserving all parameters required for procedural branch, frond, leaf, billboard,
//! LOD, wind, map-bank, and collision generation.

use super::spline::BezierSpline;

/// Little-endian cursor over `.spt` bytes matching `CTreeFileAccess`.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn eof(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn peek_i32(&self) -> Result<i32, String> {
        let slice = self
            .bytes
            .get(self.at..self.at + 4)
            .ok_or_else(|| format!("unexpected EOF peeking i32 at {}", self.at))?;
        Ok(i32::from_le_bytes(slice.try_into().unwrap()))
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        let b = *self
            .bytes
            .get(self.at)
            .ok_or_else(|| format!("unexpected EOF reading u8 at {}", self.at))?;
        self.at += 1;
        Ok(b)
    }

    fn read_bool(&mut self) -> Result<bool, String> {
        Ok(self.read_u8()? != 0)
    }

    fn read_i32(&mut self) -> Result<i32, String> {
        let slice = self
            .bytes
            .get(self.at..self.at + 4)
            .ok_or_else(|| format!("unexpected EOF reading i32 at {}", self.at))?;
        self.at += 4;
        Ok(i32::from_le_bytes(slice.try_into().unwrap()))
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        Ok(self.read_i32()? as u32)
    }

    fn read_f32(&mut self) -> Result<f32, String> {
        let slice = self
            .bytes
            .get(self.at..self.at + 4)
            .ok_or_else(|| format!("unexpected EOF reading f32 at {}", self.at))?;
        self.at += 4;
        Ok(f32::from_le_bytes(slice.try_into().unwrap()))
    }

    fn read_vec3(&mut self) -> Result<[f32; 3], String> {
        Ok([self.read_f32()?, self.read_f32()?, self.read_f32()?])
    }

    fn read_string(&mut self) -> Result<String, String> {
        let len = self.read_u32()? as usize;
        let end = self
            .at
            .checked_add(len)
            .filter(|&e| e <= self.bytes.len())
            .ok_or_else(|| format!("string length {len} past EOF at {}", self.at))?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        // SpeedTree strings may include a trailing NUL or not; strip trailing NULs.
        let trimmed = slice.strip_suffix(&[0]).unwrap_or(slice);
        Ok(String::from_utf8_lossy(trimmed).into_owned())
    }

    fn read_spline(&mut self) -> Result<BezierSpline, String> {
        let text = self.read_string()?;
        Ok(BezierSpline::parse(&text))
    }
}

/// Strips directory prefixes (`/` or `\`) matching `FUN_1000d820(str, "/\\")`.
fn strip_path(s: &str) -> String {
    match s.rfind(['/', '\\']) {
        Some(idx) => s[idx + 1..].to_owned(),
        None => s.to_owned(),
    }
}

/// Per-layer UV mapping controls (`CBranchInfo::m_asTexCoordControls[7]`, token 50000).
#[derive(Clone, Debug)]
pub struct BranchTexCoordControl {
    pub s_tile: f32,            // +0x00 (0xc354)
    pub t_tile: f32,            // +0x04 (0xc355)
    pub s_tile_absolute: bool,  // +0x08 (0xc356)
    pub t_tile_absolute: bool,  // +0x09 (0xc357)
    pub random_t_offset: bool,  // +0x0a (0xc359)
    pub twist: f32,             // +0x0c (0xc358)
    pub s_offset: f32,          // +0x10 (0xc361)
    pub t_offset: f32,          // +0x14 (0xc35a)
    pub clamp_s: bool,          // +0x18 (0xc35b)
    pub clamp_t: bool,          // +0x19 (0xc35c)
    pub clamp_s_left: f32,      // +0x1c (0xc35d)
    pub clamp_s_right: f32,     // +0x20 (0xc35e)
    pub clamp_t_bottom: f32,    // +0x24 (0xc35f)
    pub clamp_t_top: f32,       // +0x28 (0xc360)
    pub synch_to_diffuse: bool, // +0x2c (0xc362)
}

impl Default for BranchTexCoordControl {
    fn default() -> Self {
        Self {
            s_tile: 1.0,
            t_tile: 1.0,
            s_tile_absolute: false,
            t_tile_absolute: false,
            random_t_offset: false,
            twist: 0.0,
            s_offset: 0.0,
            t_offset: 0.0,
            clamp_s: false,
            clamp_t: false,
            clamp_s_left: 0.0,
            clamp_s_right: 1.0,
            clamp_t_bottom: 0.0,
            clamp_t_top: 1.0,
            synch_to_diffuse: true,
        }
    }
}

/// Branch level parameters (`SIdvBranchInfo`, `0x13820` bytes, `FUN_1000b8e0` / `FUN_1000bd40`).
#[derive(Clone, Debug)]
pub struct BranchLevelInfo {
    pub cross_section_segments: i32,  // +0x00 (0x1778)
    pub segments: i32,                // +0x04 (0x1779)
    pub first_branch: f32,            // +0x08 (0x177a)
    pub last_branch: f32,             // +0x0c (0x177b)
    pub frequency: f32,               // +0x10 (0x177c)
    pub st_tile_s: f32,               // +0x14 (0x177d, also layer 0 s_tile)
    pub st_tile_t: f32,               // +0x18 (0x177e, also layer 0 t_tile)
    pub st_tile_s_abs: bool,          // +0x1c (0x177f)
    pub st_tile_t_abs: bool,          // +0x1d (0x1780)
    pub random_t_offset_legacy: bool, // +0x1e (0x3a9a)
    pub twist_legacy: f32,            // +0x20 (0x3a9b)
    pub tex_controls: [BranchTexCoordControl; 7],
    // Flare parameters (token 16000)
    pub flare_balance: f32,        // +0x164 (0x3e82)
    pub num_flares: i32,           // +0x168 (0x3e83)
    pub radial_influence: f32,     // +0x16c (0x3e84)
    pub radial_influence_var: f32, // +0x170 (0x3e85)
    pub radial_exponent: f32,      // +0x174 (0x3e86)
    pub radial_distance: f32,      // +0x178 (0x3e87)
    pub radial_distance_var: f32,  // +0x17c (0x3e88)
    pub length_distance: f32,      // +0x180 (0x3e89)
    pub length_distance_var: f32,  // +0x184 (0x3e8a)
    pub length_exponent: f32,      // +0x188 (0x3e8b)
    pub flare_seed: f32,           // +0x18c (0x3e8c)
    // Light seam reduction (token 23000)
    pub light_seam_start_angle: f32, // +0x190 (0x59da)
    pub light_seam_bias: f32,        // +0x194 (0x59db)
    // Supplemental branch info (token 26000)
    pub rough_girth: f32,                 // +0x198 (0x6594)
    pub rough_vertical_freq: f32,         // +0x19c (0x659f)
    pub rough_horizontal_freq: f32,       // +0x1a0 (0x65a0)
    pub rough_random: f32,                // +0x1a4 (0x65a1)
    pub fork_bias: f32,                   // +0x1a8 (0x6595)
    pub fork_angle: f32,                  // +0x1ac (0x6596)
    pub fork_limit: f32,                  // +0x1b0 (0x6597)
    pub cross_section_resolution: i32,    // +0x1b4 (0x6598)
    pub fork_enabled: bool,               // +0x1b8 (0x6599)
    pub cross_section_profile_scale: f32, // +0x1bc (0x659a)
    pub prune_depth: f32,                 // +0x1c0 (0x659b)
    pub prune_percent: i32,               // +0x1c4 (0x659c)
    pub gnarl: f32,                       // +0x1c8 (0x65a5)
    pub gnarl_unison: bool,               // +0x1cc (0x65a7)
    // 15 Bezier splines (0x1d0 .. 0x13820, stride 0x14b0):
    pub disturbance: BezierSpline,           // +0x1d0  (6000)
    pub gravity: BezierSpline,               // +0x1680 (6001)
    pub flexibility: BezierSpline,           // +0x2b30 (6002)
    pub flexibility_scale: BezierSpline,     // +0x3fe0 (6003)
    pub length: BezierSpline,                // +0x5490 (6004)
    pub radius: BezierSpline,                // +0x6940 (6005)
    pub radius_scale: BezierSpline,          // +0x7df0 (6006)
    pub start_angle: BezierSpline,           // +0x92a0 (6007)
    pub angle_profile: BezierSpline,         // +0xa750 (6017 / 0x1781)
    pub segment_packing: BezierSpline,       // +0xbc00 (0x659d)
    pub cross_section_packing: BezierSpline, // +0xd0b0 (0x659e)
    pub roughness_profile: BezierSpline,     // +0xe560 (0x65a2)
    pub frequency_profile: BezierSpline,     // +0xfa10 (0x65a3)
    pub light_seam_profile: BezierSpline,    // +0x10ec0 (0x65a4)
    pub gnarl_profile: BezierSpline,         // +0x12370 (0x65a6)
}

impl Default for BranchLevelInfo {
    fn default() -> Self {
        let mut tex_controls = std::array::from_fn(|_| BranchTexCoordControl::default());
        tex_controls[0].s_tile_absolute = true;
        tex_controls[0].synch_to_diffuse = false;
        Self {
            cross_section_segments: 6,
            segments: 3,
            first_branch: 0.3,
            last_branch: 1.0,
            frequency: 0.3,
            st_tile_s: 1.0,
            st_tile_t: 1.0,
            st_tile_s_abs: true,
            st_tile_t_abs: false,
            random_t_offset_legacy: false,
            twist_legacy: 0.0,
            tex_controls,
            // Matches FUN_1000b8e0 exact defaults for offsets +0x164..+0x1cc:
            flare_balance: 1.0,               // +0x164 (0x3e82): segment packing exponent
            num_flares: 0,                    // +0x168 (0x3e83): num flares
            radial_influence: 1.0,            // +0x16c (0x3e84): flare balance
            radial_influence_var: 30.0,       // +0x170 (0x3e85): radial influence (deg)
            radial_exponent: 10.0,            // +0x174 (0x3e86): radial influence var (deg)
            radial_distance: 1.0,             // +0x178 (0x3e87): radial exponent
            radial_distance_var: 0.5,         // +0x17c (0x3e88): radial distance
            length_distance: 0.25,            // +0x180 (0x3e89): radial distance var
            length_distance_var: 0.3,         // +0x184 (0x3e8a): length distance
            length_exponent: 0.1,             // +0x188 (0x3e8b): length distance var
            flare_seed: 1.0,                  // +0x18c (0x3e8c): length exponent
            light_seam_start_angle: 1.0,      // +0x190 (0x59da)
            light_seam_bias: 1.0,             // +0x194 (0x59db)
            rough_girth: 0.0,                 // +0x198 (0x6594)
            rough_vertical_freq: 30.0,        // +0x19c (0x659f)
            rough_horizontal_freq: 5.0,       // +0x1a0 (0x65a0)
            rough_random: 0.0,                // +0x1a4 (0x65a1)
            fork_bias: 1.0,                   // +0x1a8 (0x6595): min length percent
            fork_angle: 1.0,                  // +0x1ac (0x6596): min cross-section percent
            fork_limit: 0.0,                  // +0x1b0 (0x6597): prune depth
            cross_section_resolution: 0,      // +0x1b4 (0x6598): prune percent
            fork_enabled: false,              // +0x1b8 (0x6599): fork enabled
            cross_section_profile_scale: 1.0, // +0x1bc (0x659a): fork bias
            prune_depth: 0.0,                 // +0x1c0 (0x659b): fork angle limit
            prune_percent: 1,                 // +0x1c4 (0x659c): fork limit count
            gnarl: 0.0,                       // +0x1c8 (0x65a5)
            gnarl_unison: false,              // +0x1cc (0x65a7)
            disturbance: BezierSpline::default(),
            gravity: BezierSpline::default(),
            flexibility: BezierSpline::default(),
            flexibility_scale: BezierSpline::default(),
            length: BezierSpline::default(),
            radius: BezierSpline::default(),
            radius_scale: BezierSpline::default(),
            start_angle: BezierSpline::default(),
            angle_profile: BezierSpline::default(),
            segment_packing: BezierSpline::default(),
            cross_section_packing: BezierSpline::default(),
            roughness_profile: BezierSpline::default(),
            frequency_profile: BezierSpline::default(),
            light_seam_profile: BezierSpline::default(),
            gnarl_profile: BezierSpline::default(),
        }
    }
}

/// Root support parameters (`SIdvRootSupportInfo`, token 40000).
#[derive(Clone, Debug, Default)]
pub struct RootSupportInfo {
    pub branch: BranchLevelInfo,
    pub level: i32,     // +0x13820 (0x9c42)
    pub first: f32,     // +0x13824 (0x9c43)
    pub last: f32,      // +0x13828 (0x9c44)
    pub frequency: f32, // +0x1382c (0x9c45)
}

/// One leaf texture descriptor (`SIdvLeafTexture`, 100 bytes, parsed inside `0x3ec`/`0x3f1`).
#[derive(Clone, Debug)]
pub struct LeafTextureInfo {
    pub blossom: bool,       // +0x00 (4000)
    pub color: [f32; 3],     // +0x04 (0xfa1)
    pub color_variance: f32, // +0x10 (0xfa2)
    pub filename: String,    // +0x14 (0xfa3)
    pub origin: [f32; 3],    // +0x30 (0xfa4)
    pub size: [f32; 3],      // +0x3c (0xfa5)
    pub size_used: [f32; 3], // +0x48 (0xfa6)
    // Supplemental leaf mesh binding (token 72000)
    pub use_meshes: bool, // +0x54 (0x11941)
    pub mesh_index: i32,  // +0x58 (0x11943)
    pub hang: f32,        // +0x5c (0x11945)
    pub rotate: f32,      // +0x60 (0x11946)
}

impl Default for LeafTextureInfo {
    fn default() -> Self {
        Self {
            blossom: false,
            color: [1.0, 1.0, 1.0],
            color_variance: 0.0,
            filename: String::new(),
            origin: [0.5, 0.5, 0.0],
            size: [1.0, 1.0, 0.0],
            size_used: [1.0, 1.0, 0.0],
            use_meshes: false,
            mesh_index: -1,
            hang: 0.0,
            rotate: 0.0,
        }
    }
}

/// General leaf parameters (`SIdvLeafInfo`, `FUN_1001f180` / `FUN_1001f840`).
#[derive(Clone, Debug)]
pub struct LeafInfo {
    pub dimming_enabled: bool, // +0x00 (0xbc1)
    pub dimming_scalar: f32,   // +0x04 (0xbc2)
    pub collision_type: i32,   // +0x08 (0xbc0: 0=none, 1=branch, 2=tree)
    pub textures: Vec<LeafTextureInfo>,
    pub spacing_tolerance: f32,  // +0x1c (0xbbf)
    pub placement_distance: f32, // +0x20 (token 24000 / 0x5dc2)
    pub placement_level: i32,    // +0x24 (token 24000 / 0x5dc3)
    pub blossom_distance: f32,   // +0x28 (3000)
    pub blossom_weight: f32,     // +0x2c (0xbba)
    pub blossom_level: i32,      // +0x30 (0xbb9; also sets smooth_level)
    pub num_rocking_groups: i32, // +0x34 (default 3, runtime-only)
    pub num_leaf_lods: i32,      // +0x38 / tree_engine + 0xbc (token 9000 / 0x2333)
    pub smooth_normals: bool,    // +0x4c / tree_engine + 0xd0 (token 28000 / 0x6d62)
    pub smooth_weight: f32,      // +0x50 / tree_engine + 0xd4 (token 28000 / 0x6d63)
    pub smooth_level: i32,       // +0x54 / tree_engine + 0xd8 (0xbb9 & token 28000 / 0x6d64)
}

impl Default for LeafInfo {
    fn default() -> Self {
        Self {
            dimming_enabled: true,
            dimming_scalar: 1.0,
            collision_type: 2,
            textures: Vec::new(),
            spacing_tolerance: 0.5,
            placement_distance: 0.0,
            placement_level: 0,
            blossom_distance: 0.75,
            blossom_weight: 0.8,
            blossom_level: 1,
            num_rocking_groups: 3,
            num_leaf_lods: 4,
            smooth_normals: false,
            smooth_weight: 30.0,
            smooth_level: 1,
        }
    }
}

/// Precomputed billboard leaf stored inside token 7000 (`CBillboardLeaf`, `FUN_10002250`).
#[derive(Clone, Debug)]
pub struct PrecomputedLeaf {
    pub angle_index: u8,    // +0x00 (0x1b5f)
    pub dimming_u8: u8,     // +0x01 (0x1b60)
    pub color: u32,         // +0x04 (0x1b5e)
    pub normal: [f32; 3],   // +0x14 (0x1b62)
    pub position: [f32; 3], // +0xa4 (0x1b67)
    pub card_index: u8,     // +0xb0 (0x1b63)
    pub wind_weight: f32,   // +0xb4 (0x1b64, byte / 255.0)
    pub wind_matrix: i32,   // +0xbc (0x1b65)
}

impl Default for PrecomputedLeaf {
    fn default() -> Self {
        Self {
            angle_index: 0,
            dimming_u8: 255,
            color: 0xFFFF_FFFF,
            normal: [0.0, 0.0, 1.0],
            position: [0.0, 0.0, 0.0],
            card_index: 0,
            wind_weight: 0.0,
            wind_matrix: 0,
        }
    }
}

/// One vertex of a 3D leaf mesh (`SMeshVertex`, token 71000 / `0x1155d`).
#[derive(Clone, Copy, Debug, Default)]
pub struct LeafMeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub binormal: [f32; 3],
    pub tangent: [f32; 3],
    pub uv: [f32; 2],
}

/// One 3D leaf mesh definition (`SMeshInfo`, token 71000 / `0x1155a`).
#[derive(Clone, Debug, Default)]
pub struct LeafMeshInfo {
    pub name: String,
    pub vertices: Vec<LeafMeshVertex>,
    pub indices: Vec<u32>,
}

/// One frond texture definition (`SIdvFrondTexture`, parsed inside token 13000 / `0x32d0`).
#[derive(Clone, Debug)]
pub struct FrondTextureInfo {
    pub filename: String,
    pub aspect_ratio: f32,
    pub size_scale: f32,
    pub min_angle_offset: f32,
    pub max_angle_offset: f32,
}

impl Default for FrondTextureInfo {
    fn default() -> Self {
        Self {
            filename: String::new(),
            aspect_ratio: 0.5,
            size_scale: 1.0,
            min_angle_offset: 0.0,
            max_angle_offset: 0.0,
        }
    }
}

/// Frond engine parameters (`CFrondEngine`, tokens 13000 + 25000).
#[derive(Clone, Debug)]
pub struct FrondInfo {
    pub frond_type: i32,       // +0x28 (0x32cb): 0=blade, 1=extrusion
    pub num_blades: i32,       // +0x2c (0x32cc)
    pub profile: BezierSpline, // +0x30 (0x32cd)
    pub profile_segments: i32, // +0x34 (0x32ce)
    pub level: i32,            // +0x38 (0x32ca)
    pub enabled: bool,         // +0x3c (0x32cf)
    pub textures: Vec<FrondTextureInfo>,
    pub num_lod_levels: i32,       // +0x50 (0x32d1)
    pub max_surface_area_pct: f32, // +0x54 (0x32d2)
    pub min_surface_area_pct: f32, // +0x58 (0x32d3)
    pub reduction_frees: f32,      // +0x5c (0x32d4)
    pub min_length_segments: f32,  // +0x60 (0x32d5)
    pub min_cross_segments: i32,   // +0x64 (0x36b7)
    pub num_blossom_levels: i32,   // +0x68 (0x36b8)
    // Supplemental (token 25000)
    pub distance_percent: f32,  // +0x6c (0x61ab) - actually i32!
    pub distance_f32: f32,      // +0x70 (0x61aa)
    pub start_segment: i32,     // +0x74 (0x61ac)
    pub skip_factor: i32,       // +0x78 (0x61ad)
    pub num_lods_override: i32, // +0x7c (0x61ae)
    pub use_guide_lods: bool,   // +0x80 (0x61af)
    pub enabled_by_supplemental_lod: bool,
}

impl Default for FrondInfo {
    fn default() -> Self {
        Self {
            frond_type: 1,
            num_blades: 2,
            profile: BezierSpline::parse(
                "BezierSpline 0.0 1.0 0.0 { 3 0 0.00138887 0.337009 0.941501 0.132767 0.493215 0.998903 1 0.00102074 0.23702 1 -6.24607e-008 0.307222 -0.951638 0.126974 }",
            ),
            profile_segments: 4,
            level: 1,
            enabled: false,
            textures: Vec::new(),
            num_lod_levels: 4,
            max_surface_area_pct: 1.0,
            min_surface_area_pct: 0.0,
            reduction_frees: 0.0,
            min_length_segments: 0.05,
            min_cross_segments: 2,
            num_blossom_levels: 1,
            distance_percent: 0.0,
            distance_f32: 0.0,
            start_segment: 0,
            skip_factor: 0,
            num_lods_override: 1,
            use_guide_lods: false,
            enabled_by_supplemental_lod: false,
        }
    }
}

/// 7-layer map collection (0=diffuse, 1=detail, 2=normal, 3=height, 4=specular, 5=user1, 6=user2).
pub type MapCollection = [String; 7];

/// Texture map bank (`CMapBank`, token 60000 or recovered deprecated maps).
#[derive(Clone, Debug, Default)]
pub struct MapBank {
    pub branch_maps: MapCollection,
    pub leaf_maps: Vec<MapCollection>,
    pub frond_maps: Vec<MapCollection>,
    pub composite_maps: MapCollection,
    pub billboard_maps: MapCollection,
    pub self_shadow_map: String,
}

/// Texture atlas coordinates (`STexCoordInfo`, tokens 10000 & 20000).
#[derive(Clone, Debug)]
pub struct TexCoordInfo {
    pub leaf_tex_coords: Vec<[f32; 8]>,
    pub billboard_tex_coords: Vec<[f32; 8]>,
    pub frond_tex_coords: Vec<[f32; 8]>,
    pub composite_filename: String,
    pub horiz_billboard_coords: [f32; 8],
    pub has_horiz_billboard: bool,
    pub has_360_billboard: bool,
}

impl Default for TexCoordInfo {
    fn default() -> Self {
        Self {
            leaf_tex_coords: Vec::new(),
            billboard_tex_coords: Vec::new(),
            frond_tex_coords: Vec::new(),
            composite_filename: String::new(),
            horiz_billboard_coords: [1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0],
            has_horiz_billboard: false,
            has_360_billboard: false,
        }
    }
}

/// Collision object (`SCollisionObjectInfo`, tokens 12000 + 73000).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CollisionObject {
    /// 0 = sphere, 1 = capsule, 2 = box.
    pub kind: u32,
    pub position: [f32; 3],
    pub dimensions: [f32; 3],
    /// Euler angles in degrees (yaw, pitch, roll).
    pub angles: [f32; 3],
}

/// Standard shader lighting scalars (`SLightShaderParams`, token 30000).
#[derive(Clone, Copy, Debug)]
pub struct LightShaderParams {
    pub global_light_scalar: f32,      // +0xb0 (0x7535) -> params[0]
    pub branch_light_scalar: f32,      // +0xa4 (0x7532) -> params[1]
    pub frond_light_scalar: f32,       // +0xa8 (0x7533) -> params[2]
    pub leaf_light_scalar: f32,        // +0xac (0x7534) -> params[3]
    pub ambient_scalar: f32,           // +0xb4 (0x7536) -> params[4]
    pub billboard_bright_scalar: f32,  // +0xb8 (0x7537) -> params[5]
    pub billboard_dark_scalar: f32,    // +0xbc (0x7539) -> params[6]
    pub billboard_ambient_scalar: f32, // +0xc0 (0x7538) -> params[7]
}

impl Default for LightShaderParams {
    fn default() -> Self {
        Self {
            global_light_scalar: 1.0,
            branch_light_scalar: 1.0,
            frond_light_scalar: 1.0,
            leaf_light_scalar: 1.0,
            ambient_scalar: 0.5,
            billboard_bright_scalar: 1.0,
            billboard_dark_scalar: 1.0,
            billboard_ambient_scalar: 0.5,
        }
    }
}

impl LightShaderParams {
    /// Returns the two billboard lighting scalars written to `.ptree` (`f0 * f5` and `f4 * f0`).
    pub fn billboard_light_scalars(&self) -> [f32; 2] {
        [
            self.global_light_scalar * self.billboard_bright_scalar,
            self.ambient_scalar * self.global_light_scalar,
        ]
    }
}

/// Wind parameters from `.spt` (`0x3f3` + token 11000 + tokens 21000/21001).
#[derive(Clone, Debug)]
pub struct TreeWindInfo {
    pub strength: f32,             // +0x18 (0x138d)
    pub branch_exponent: [f32; 3], // +0x00 (0x138c)
    pub leaf_exponent: [f32; 3],   // +0x0c (0x138a)
    pub wind_level: i32,           // tree_engine + 0xf8 (token 11000 / 0x2afa)
    pub leaf_rock_scalar: f32,     // wind_engine + 0x3c (token 21000)
    pub leaf_rustle_scalar: f32,   // wind_engine + 0x40 (token 21001)
}

impl Default for TreeWindInfo {
    fn default() -> Self {
        Self {
            strength: 0.0,
            branch_exponent: [0.5, 0.5, 0.0],
            leaf_exponent: [0.0; 3],
            wind_level: 1,
            leaf_rock_scalar: 1.0,
            leaf_rustle_scalar: 1.0,
        }
    }
}

/// SpeedTree LOD parameters (tokens 9000, 16014, 75000).
#[derive(Clone, Debug)]
pub struct LodInfo {
    pub leaf_lod_method: i32,            // +0x20 (0x232a)
    pub leaf_lod_transition_radius: f32, // +0x24 (0x232b)
    pub leaf_lod_curve_exponent: f32,    // +0x28 (0x232c)
    pub leaf_size_increase_factor: f32,  // +0x2c (0x2331)
    pub leaf_transition_factor: f32,     // +0x30 (0x3e8e)
    pub alpha_test_noise_base: f32,      // +0x4c (default 84.0)
    pub num_branch_lods: i32,            // tree_engine + 0x70 (0x232f)
    pub branch_max_volume_pct: f32,      // tree_engine + 0xe4 (0x2330)
    pub branch_min_volume_pct: f32,      // tree_engine + 0xe8 (0x2334)
    pub leaf_reduction_factor: f32,      // tree_engine + 0xec (0x2332)
    pub branch_fudge_factor: f32,        // tree_engine + 0xf0 (0x2335)
    pub branch_large_pct: f32,           // tree_engine + 0xf4 (0x2336)
    // Supplemental LOD info (token 75000)
    pub supp_lod_a: f32,           // +0xe4 (0x124fa)
    pub supp_lod_b: f32,           // +0xe8 (0x124fb)
    pub supp_frond_override: bool, // +0xec (0x124fc)
    pub billboard_transition: f32, // +0xf0 (0x124fd / 75005)
}

impl Default for LodInfo {
    fn default() -> Self {
        Self {
            leaf_lod_method: 1,
            leaf_lod_transition_radius: 0.07,
            leaf_lod_curve_exponent: 0.7,
            leaf_size_increase_factor: 0.5,
            leaf_transition_factor: 0.0,
            alpha_test_noise_base: 84.0,
            num_branch_lods: 6,
            branch_max_volume_pct: 0.5,
            branch_min_volume_pct: 1.0,
            leaf_reduction_factor: 0.3,
            branch_fudge_factor: 0.0,
            branch_large_pct: 0.05,
            supp_lod_a: 0.0,
            supp_lod_b: 0.0,
            supp_frond_override: false,
            billboard_transition: 0.0,
        }
    }
}

/// Output of `CSpeedTreeRT::GetLodValues(lod)` (`0x10025000`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LodValues {
    pub branch: i32,
    pub branch_alpha: f32,
    pub frond: i32,
    pub frond_alpha: f32,
    pub leaves: [i32; 2],
    pub leaf_alphas: [f32; 2],
    pub billboard_fade: f32,
}

impl LodInfo {
    /// Evaluates `CSpeedTreeRT::GetLodValues(lod)` (`0x10025000`) with `m_bDropToBillboard = true`.
    pub fn evaluate(&self, lod: f32, num_branch_lods: i32, num_frond_lods: i32, num_leaf_lods: i32) -> LodValues {
        let mut out = LodValues {
            branch: -1,
            branch_alpha: -1.0,
            frond: -1,
            frond_alpha: -1.0,
            leaves: [-1, -1],
            leaf_alphas: [-1.0, -1.0],
            billboard_fade: 0.0,
        };

        let trans_factor = self.leaf_transition_factor;
        let one_minus_tf = 1.0 - trans_factor;
        let trans_span = self.leaf_lod_transition_radius + self.leaf_lod_transition_radius;
        let fade_width = trans_span * one_minus_tf;
        let alpha_base = self.alpha_test_noise_base;
        let curve_exp = self.leaf_lod_curve_exponent;
        let inv = 1.0 - lod;

        // Branches, fronds, and billboard fade.
        if lod <= 0.0 {
            out.branch = -1;
            out.frond = -1;
            out.billboard_fade = 1.0;
        } else if lod >= 1.0 {
            out.branch = 0;
            out.frond = 0;
            out.branch_alpha = alpha_base;
            out.frond_alpha = alpha_base;
            out.billboard_fade = 0.0;
        } else {
            out.branch = (num_branch_lods as f32 * inv) as i32;
            out.frond = (num_frond_lods as f32 * inv) as i32;
            if lod < fade_width {
                let ratio = lod / fade_width;
                let alpha = alpha_base + (255.0 - alpha_base) * (1.0 - ratio).powf(curve_exp);
                out.branch_alpha = alpha;
                out.frond_alpha = alpha;
                out.billboard_fade = (((1.0 - f64::from(ratio)) * 1.5) as f32).min(1.0);
            } else {
                out.branch_alpha = alpha_base;
                out.frond_alpha = alpha_base;
                out.billboard_fade = 0.0;
            }
        }

        // Leaves.
        if lod <= 0.0 {
            out.leaves = [-1, -1];
            out.leaf_alphas[0] = 255.0;
            return out;
        }
        if lod >= 1.0 {
            out.leaves = [0, -1];
            out.leaf_alphas[0] = alpha_base;
            return out;
        }

        if self.leaf_lod_method == 3 {
            out.leaves[0] = 0;
            out.leaf_alphas[0] = alpha_base;
            return out;
        }
        if self.leaf_lod_method != 1 {
            out.leaves = [(num_leaf_lods as f32 * inv) as i32, -1];
            out.leaf_alphas[0] = alpha_base;
            return out;
        }

        let step_span = if num_leaf_lods > 1 {
            (1.0 - num_leaf_lods as f32 * trans_span) / (num_leaf_lods - 1) as f32
        } else {
            1.0
        };
        let period = step_span + trans_span;

        out.leaves[1] = -1;
        out.leaf_alphas[1] = 255.0;

        if lod < fade_width {
            let alpha = alpha_base + (255.0 - alpha_base) * (1.0 - lod / fade_width).powf(curve_exp);
            out.leaf_alphas[0] = alpha;
            out.leaves[0] = if alpha == 255.0 { -1 } else { num_leaf_lods - 1 };
            return out;
        }

        let shifted = lod - trans_span;
        let idx = (shifted / period) as i32;
        let level = (num_leaf_lods - idx - 1).max(0);
        let frac = shifted - period * idx as f32;
        out.leaves[0] = level;
        if frac < step_span {
            out.leaf_alphas[0] = alpha_base;
            return out;
        }

        let u = (frac - step_span) / trans_span;
        out.leaf_alphas[1] = if u <= trans_factor {
            alpha_base
        } else {
            alpha_base + (255.0 - alpha_base) * ((u - trans_factor) / one_minus_tf).powf(curve_exp)
        };
        out.leaves[1] = level;
        out.leaves[0] = level - 1;
        out.leaf_alphas[0] = if u >= one_minus_tf {
            alpha_base
        } else {
            alpha_base + (255.0 - alpha_base) * (1.0 - u / one_minus_tf).powf(curve_exp)
        };
        out
    }
}

/// Floor/ground clipping parameters (token 27000).
#[derive(Clone, Copy, Debug)]
pub struct FloorInfo {
    pub enabled: bool,
    pub value: f32,
    pub level: i32,
    pub exponent: f32,
    pub bias: f32,
}

impl Default for FloorInfo {
    fn default() -> Self {
        Self {
            enabled: false,
            value: 0.0,
            level: 1,
            exponent: 1.0,
            bias: 1.0,
        }
    }
}

/// Complete parsed representation of a SpeedTree RT 4.1 `.spt` file.
#[derive(Clone, Debug)]
pub struct SptFile {
    pub bark_filename: String,
    pub near_lod_distance: f32,
    pub far_lod_distance: f32,
    pub seed: i32,
    pub tree_size: f32,
    pub tree_size_variance: f32,
    pub branch_level_for_weight: i32, // token 0x3e8d
    pub branch_levels: Vec<BranchLevelInfo>,
    pub roots: RootSupportInfo,
    pub leaves: LeafInfo,
    pub precomputed_leaves: Option<Vec<Vec<PrecomputedLeaf>>>,
    pub leaf_meshes: Vec<LeafMeshInfo>,
    pub fronds: FrondInfo,
    pub wind: TreeWindInfo,
    pub lod: LodInfo,
    pub tex_coords: Option<TexCoordInfo>,
    pub map_bank: MapBank,
    pub collision: Vec<CollisionObject>,
    pub light_params: LightShaderParams,
    pub floor: FloorInfo,
    pub branch_wind_enabled: bool, // token 22000
    pub cluster_flag: i32,         // token 29000
    pub global_scale_supp: f32,    // token 74000
    pub shadow_map_filename: String,
    pub user_data: String,
}

impl SptFile {
    /// Parses a `.spt` file from bytes (`CSpeedTreeRT::LoadTree`, `0x1002dfd0`) with
    /// `SetTextureFlip(true)` matching Dragon Age: Origins.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader::new(bytes);
        let mut spt = Self {
            bark_filename: String::new(),
            near_lod_distance: 0.0,
            far_lod_distance: 0.0,
            seed: 1,
            tree_size: 1.0,
            tree_size_variance: 0.0,
            branch_level_for_weight: 0,
            branch_levels: Vec::new(),
            roots: RootSupportInfo::default(),
            leaves: LeafInfo::default(),
            precomputed_leaves: None,
            leaf_meshes: Vec::new(),
            fronds: FrondInfo::default(),
            wind: TreeWindInfo::default(),
            lod: LodInfo::default(),
            tex_coords: None,
            map_bank: MapBank::default(),
            collision: Vec::new(),
            light_params: LightShaderParams::default(),
            floor: FloorInfo::default(),
            branch_wind_enabled: false,
            cluster_flag: 0,
            global_scale_supp: 0.0,
            shadow_map_filename: String::new(),
            user_data: String::new(),
        };

        // 1. Main header & tree block (FUN_100390c0).
        let begin = r.read_i32()?;
        if begin != 1000 {
            return Err(format!("expected begin_file token 1000, got {begin}"));
        }
        let header = r.read_string()?;
        if header != "__IdvSpt_02_" {
            return Err(format!("invalid SPT header {header:?}"));
        }

        loop {
            let tok = r.read_i32()?;
            match tok {
                0x3e9 => break, // 1001: end of main file block
                0x3ea => spt.parse_general_tree_info(&mut r)?,
                0x3ec => spt.parse_general_leaf_info(&mut r)?,
                0x3f3 => spt.parse_general_wind_info(&mut r)?,
                other => return Err(format!("unexpected main block token {other} at {}", r.at - 4)),
            }
        }

        // Optional precomputed leaf LOD block (token 7000) immediately after 0x3e9.
        if !r.eof() && r.peek_i32()? == 7000 {
            let _ = r.read_i32()?;
            spt.parse_precomputed_leaf_lods(&mut r)?;
        }

        // 2. Top-level extension blocks loop in CSpeedTreeRT::LoadTree (0x1002dfd0).
        let mut has_map_bank = false;
        let mut has_tex_controls = false;
        while !r.eof() {
            let tok = r.read_i32()?;
            match tok {
                8000 => parse_lighting_info(&mut r)?,
                9000 => spt.parse_lod_info(&mut r)?,
                10000 => spt.parse_tex_coord_info(&mut r)?,
                11000 => spt.parse_wind_info(&mut r)?,
                12000 => spt.parse_collision_objects(&mut r)?,
                13000 => spt.parse_frond_info(&mut r)?,
                15000 => spt.parse_legacy_tex_controls(&mut r)?,
                16000 => spt.parse_flare_info(&mut r)?,
                16013 => spt.branch_level_for_weight = r.read_i32()?,
                16014 => spt.lod.leaf_transition_factor = r.read_f32()?,
                18000 => spt.parse_shadow_projection_info(&mut r)?,
                19000 => spt.parse_user_data(&mut r)?,
                20000 => spt.parse_supplemental_tex_coord_info(&mut r)?,
                21000 => spt.wind.leaf_rock_scalar = r.read_f32()?,
                21001 => spt.wind.leaf_rustle_scalar = r.read_f32()?,
                22000 => spt.branch_wind_enabled = r.read_bool()?,
                23000 => spt.parse_light_seam_reduction(&mut r)?,
                24000 => spt.parse_supplemental_leaf_placement(&mut r)?,
                25000 => spt.parse_supplemental_frond_info(&mut r)?,
                26000 => spt.parse_supplemental_branch_info(&mut r)?,
                27000 => spt.parse_floor_info(&mut r)?,
                28000 => spt.parse_leaf_normal_smoothing(&mut r)?,
                29000 => spt.parse_cluster_info(&mut r)?,
                30000 => spt.parse_standard_shader_info(&mut r)?,
                40000 => spt.parse_root_support_info(&mut r)?,
                50000 => {
                    spt.parse_tex_coord_controls(&mut r)?;
                    has_tex_controls = true;
                }
                60000 => {
                    spt.parse_map_bank(&mut r)?;
                    has_map_bank = true;
                }
                71000 => spt.parse_mesh_info(&mut r)?,
                72000 => spt.parse_leaf_mesh_info(&mut r)?,
                73000 => spt.parse_supplemental_collision_info(&mut r)?,
                74000 => spt.parse_supplemental_global_info(&mut r)?,
                75000 => spt.parse_supplemental_lod_info(&mut r)?,
                _ => break, // CSpeedTreeRT::LoadTree stops loop on unknown trailing token.
            }
        }

        // Post-parse fixups matching CSpeedTreeRT::LoadTree (L39984-L40002).
        fill_default_supplemental_splines(&mut spt.roots.branch);
        for level in &mut spt.branch_levels {
            fill_default_supplemental_splines(level);
        }
        if spt.lod.leaf_lod_method == 2 {
            spt.lod.leaf_lod_method = 1;
            spt.lod.leaf_transition_factor = 0.5;
        }
        if !has_map_bank {
            spt.recover_deprecated_maps();
        }
        if !has_tex_controls {
            for level in &mut spt.branch_levels {
                let diffuse = level.tex_controls[0].clone();
                for ctrl in &mut level.tex_controls[1..7] {
                    if ctrl.synch_to_diffuse {
                        *ctrl = diffuse.clone();
                    }
                }
            }
        }

        Ok(spt)
    }

    /// Returns the 6 texture map names written by `spt_bake.cpp` (branch diff/norm,
    /// composite diff/norm, billboard diff/norm).
    pub fn baked_map_names(&self) -> [&str; 6] {
        [
            &self.map_bank.branch_maps[0],
            &self.map_bank.branch_maps[2],
            &self.map_bank.composite_maps[0],
            &self.map_bank.composite_maps[2],
            &self.map_bank.billboard_maps[0],
            &self.map_bank.billboard_maps[2],
        ]
    }

    /// Returns the 360-degree billboard image UVs (excluding the horizontal billboard slot if present).
    pub fn billboard_360_uvs(&self) -> &[[f32; 8]] {
        let Some(tc) = &self.tex_coords else {
            return &[];
        };
        let count = tc
            .billboard_tex_coords
            .len()
            .saturating_sub(usize::from(tc.has_horiz_billboard));
        &tc.billboard_tex_coords[..count]
    }

    fn parse_general_tree_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x3eb => return Ok(()),
                2000 => self.bark_filename = r.read_string()?,
                0x3f6 => self.parse_branch_levels(r)?,
                0x7d1 => self.near_lod_distance = r.read_f32()?,
                0x7d2 => {
                    let _ = r.read_bool()?;
                }
                0x7d3 => self.far_lod_distance = r.read_f32()?,
                0x7d4 => {
                    let _ = r.read_i32()?;
                }
                0x7d5 => {
                    let s = r.read_i32()?;
                    if s != 1 {
                        self.seed = s;
                    }
                }
                0x7d6 => self.tree_size = r.read_f32()?,
                0x7d7 => self.tree_size_variance = r.read_f32()?,
                other => return Err(format!("malformed general tree info token {other}")),
            }
        }
    }

    fn parse_branch_levels(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        self.branch_levels.clear();
        let count = r.read_i32()?;
        for _ in 0..count {
            let mut info = BranchLevelInfo::default();
            parse_branch_level_body(r, &mut info)?;
            self.branch_levels.push(info);
        }
        let end = r.read_i32()?;
        if end != 0x3f7 {
            return Err(format!("expected branch data end 0x3f7, got {end}"));
        }
        Ok(())
    }

    fn parse_general_leaf_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x3ed => return Ok(()),
                3000 => self.leaves.blossom_distance = r.read_f32()?,
                0x3f1 => {
                    let _list_tok = r.read_i32()?;
                    let count = r.read_i32()?;
                    self.leaves.textures.clear();
                    for _ in 0..count {
                        let mut tex = LeafTextureInfo::default();
                        let _item_start = r.read_i32()?;
                        loop {
                            let ft = r.read_i32()?;
                            match ft {
                                0x3f0 => break,
                                4000 => tex.blossom = r.read_bool()?,
                                0xfa1 => tex.color = r.read_vec3()?,
                                0xfa2 => tex.color_variance = r.read_f32()?,
                                0xfa3 => tex.filename = strip_path(&r.read_string()?),
                                0xfa4 => tex.origin = r.read_vec3()?,
                                0xfa5 => tex.size = r.read_vec3()?,
                                0xfa6 => tex.size_used = r.read_vec3()?,
                                0xfa7 => {
                                    let _ = r.read_f32()?;
                                }
                                other => return Err(format!("malformed single leaf info token {other}")),
                            }
                        }
                        self.leaves.textures.push(tex);
                    }
                    let _list_end = r.read_i32()?;
                }
                0xbb9 => {
                    let v = r.read_i32()?;
                    self.leaves.blossom_level = v;
                    self.leaves.smooth_level = v;
                }
                0xbba => self.leaves.blossom_weight = r.read_f32()?,
                0xbbb | 0xbbe => {
                    let _ = r.read_u8()?;
                }
                0xbbc | 0xbbd => {
                    let _ = r.read_f32()?;
                }
                0xbbf => self.leaves.spacing_tolerance = r.read_f32()?,
                0xbc0 => self.leaves.collision_type = r.read_i32()?,
                0xbc1 => self.leaves.dimming_enabled = r.read_bool()?,
                0xbc2 => self.leaves.dimming_scalar = r.read_f32()?,
                other => return Err(format!("malformed general leaf info token {other}")),
            }
        }
    }

    fn parse_general_wind_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x3f4 => return Ok(()),
                5000 | 0x1389 | 0x138b => {
                    let _ = r.read_vec3()?;
                }
                0x138a => self.wind.leaf_exponent = r.read_vec3()?,
                0x138c => self.wind.branch_exponent = r.read_vec3()?,
                0x138d => self.wind.strength = r.read_f32()?,
                0x138e => {
                    let _ = r.read_u8()?;
                }
                other => return Err(format!("malformed general wind info token {other}")),
            }
        }
    }

    fn parse_precomputed_leaf_lods(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        let num_lods = r.read_i32()?;
        self.leaves.num_leaf_lods = num_lods;
        let mut lods = Vec::with_capacity(num_lods.max(0) as usize);
        loop {
            let tok = r.read_i32()?;
            if tok == 0x1b59 {
                break;
            }
            if tok != 0x1b5a {
                return Err(format!("malformed leaf lod token {tok}"));
            }
            let mut level = Vec::new();
            loop {
                let lt = r.read_i32()?;
                if lt == 0x1b5b {
                    break;
                }
                if lt != 0x1b5c {
                    return Err(format!("malformed leaf entry token {lt}"));
                }
                let mut leaf = PrecomputedLeaf::default();
                loop {
                    let ft = r.read_i32()?;
                    match ft {
                        0x1b5d => break,
                        0x1b5e => leaf.color = r.read_u32()?,
                        0x1b5f => leaf.angle_index = r.read_u8()?,
                        0x1b60 => leaf.dimming_u8 = r.read_u8()?,
                        0x1b62 => leaf.normal = r.read_vec3()?,
                        0x1b63 => leaf.card_index = r.read_u8()?,
                        0x1b64 => leaf.wind_weight = f32::from(r.read_u8()?) / 255.0,
                        0x1b65 => leaf.wind_matrix = r.read_i32()?,
                        0x1b67 => leaf.position = r.read_vec3()?,
                        0x1b68 => {
                            let _ = r.read_f32()?;
                        }
                        other => return Err(format!("malformed billboard leaf token {other}")),
                    }
                }
                level.push(leaf);
            }
            lods.push(level);
        }
        self.precomputed_leaves = Some(lods);
        Ok(())
    }

    fn parse_lod_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x2329 => return Ok(()),
                0x232a => self.lod.leaf_lod_method = r.read_i32()?,
                0x232b => self.lod.leaf_lod_transition_radius = r.read_f32()?,
                0x232c => self.lod.leaf_lod_curve_exponent = r.read_f32()?,
                0x232d => self.parse_engine_lod_data(r)?,
                0x2331 => self.lod.leaf_size_increase_factor = r.read_f32()?,
                other => return Err(format!("malformed lod info token {other}")),
            }
        }
    }

    fn parse_engine_lod_data(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x232e => return Ok(()),
                0x232f => self.lod.num_branch_lods = r.read_i32()?,
                0x2330 => self.lod.branch_max_volume_pct = r.read_f32()?,
                0x2332 => self.lod.leaf_reduction_factor = r.read_f32()?,
                0x2333 => self.leaves.num_leaf_lods = r.read_i32()?,
                0x2334 => self.lod.branch_min_volume_pct = r.read_f32()?,
                0x2335 => self.lod.branch_fudge_factor = r.read_f32()?,
                0x2336 => self.lod.branch_large_pct = r.read_f32()?,
                other => return Err(format!("malformed engine lod data token {other}")),
            }
        }
    }

    fn parse_wind_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x2af9 => return Ok(()),
                0x2afa => self.wind.wind_level = r.read_i32()?,
                other => return Err(format!("malformed wind info token {other}")),
            }
        }
    }

    fn parse_tex_coord_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        let mut tc = TexCoordInfo::default();
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x2711 => break,
                0x2712 => {
                    let count = r.read_i32()?.max(0) as usize;
                    tc.leaf_tex_coords.reserve(count);
                    for _ in 0..count {
                        let mut coords = [0.0f32; 8];
                        for c in &mut coords {
                            *c = r.read_f32()?;
                        }
                        tc.leaf_tex_coords.push(coords);
                    }
                }
                0x2713 => {
                    let count = r.read_i32()?.max(0) as usize;
                    tc.billboard_tex_coords.reserve(count);
                    for _ in 0..count {
                        let mut coords = [0.0f32; 8];
                        for (j, c) in coords.iter_mut().enumerate() {
                            let v = r.read_f32()?;
                            // SetTextureFlip(true) negates V coordinates (odd indices).
                            *c = if j % 2 == 1 { -v } else { v };
                        }
                        tc.billboard_tex_coords.push(coords);
                    }
                }
                0x2714 => {
                    let count = r.read_i32()?.max(0) as usize;
                    tc.frond_tex_coords.reserve(count);
                    for _ in 0..count {
                        let mut coords = [0.0f32; 8];
                        for c in &mut coords {
                            *c = r.read_f32()?;
                        }
                        tc.frond_tex_coords.push(coords);
                    }
                }
                0x2715 => tc.composite_filename = strip_path(&r.read_string()?),
                0x2716 => tc.has_horiz_billboard = r.read_bool()?,
                0x2717 => tc.has_360_billboard = r.read_bool()?,
                other => return Err(format!("malformed texture coord info token {other}")),
            }
        }
        self.tex_coords = Some(tc);
        Ok(())
    }

    fn parse_supplemental_tex_coord_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        let Some(tc) = &mut self.tex_coords else {
            return Ok(());
        };
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x4e21 => return Ok(()),
                0x4e22 => tc.composite_filename = strip_path(&r.read_string()?),
                0x4e23 => tc.has_horiz_billboard = r.read_bool()?,
                0x4e24 => tc.has_360_billboard = r.read_bool()?,
                0x4e25 => {
                    for c in &mut tc.horiz_billboard_coords {
                        *c = r.read_f32()?;
                    }
                }
                other => return Err(format!("malformed supplemental tex coord token {other}")),
            }
        }
    }

    fn parse_collision_objects(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        self.collision.clear();
        loop {
            let tok = r.read_i32()?;
            let kind = match tok {
                0x2ee1 => return Ok(()),
                0x2ee2 => 0,
                0x2ee3 => 1,
                0x2ee4 => 2,
                other => return Err(format!("malformed collision object token {other}")),
            };
            let position = r.read_vec3()?;
            let dimensions = match kind {
                0 => [r.read_f32()?, 0.0, 0.0],
                1 => [r.read_f32()?, r.read_f32()?, 0.0],
                2 => [r.read_f32()?, r.read_f32()?, r.read_f32()?],
                _ => unreachable!(),
            };
            self.collision.push(CollisionObject {
                kind,
                position,
                dimensions,
                angles: [0.0; 3],
            });
        }
    }

    fn parse_supplemental_collision_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        if self.collision.is_empty() {
            return Ok(());
        }
        let mut idx = 0usize;
        loop {
            let tok = r.read_i32()?;
            if tok == 0x11d29 {
                return Ok(());
            }
            if tok != 0x11d2a || idx >= self.collision.len() {
                return Err(format!("malformed supplemental collision token {tok} at idx {idx}"));
            }
            loop {
                let ft = r.read_i32()?;
                match ft {
                    0x11d2b => break,
                    0x11d2c => self.collision[idx].angles[0] = r.read_f32()?,
                    0x11d2d => self.collision[idx].angles[1] = r.read_f32()?,
                    0x11d2e => self.collision[idx].angles[2] = r.read_f32()?,
                    _ => {}
                }
            }
            idx += 1;
        }
    }

    fn parse_frond_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x32c9 => return Ok(()),
                0x32ca => self.fronds.level = r.read_i32()?,
                0x32cb => self.fronds.frond_type = r.read_i32()?,
                0x32cc => self.fronds.num_blades = r.read_i32()?,
                0x32cd => self.fronds.profile = r.read_spline()?,
                0x32ce => self.fronds.profile_segments = r.read_i32()?,
                0x32cf => self.fronds.enabled = r.read_bool()?,
                0x32d0 => {
                    self.fronds.textures.clear();
                    let count = r.read_i32()?;
                    for _ in 0..count {
                        let mut ft = FrondTextureInfo::default();
                        let _start = r.read_i32()?;
                        loop {
                            let t = r.read_i32()?;
                            match t {
                                0x36b1 => break,
                                0x36b2 => ft.filename = strip_path(&r.read_string()?),
                                0x36b3 => ft.aspect_ratio = r.read_f32()?,
                                0x36b4 => ft.size_scale = r.read_f32()?,
                                0x36b5 => ft.min_angle_offset = r.read_f32()?,
                                0x36b6 => ft.max_angle_offset = r.read_f32()?,
                                other => return Err(format!("malformed frond texture token {other}")),
                            }
                        }
                        self.fronds.textures.push(ft);
                    }
                }
                0x32d1 => self.fronds.num_lod_levels = r.read_i32()?,
                0x32d2 => self.fronds.max_surface_area_pct = r.read_f32()?,
                0x32d3 => self.fronds.min_surface_area_pct = r.read_f32()?,
                0x32d4 => self.fronds.reduction_frees = r.read_f32()?,
                0x32d5 => self.fronds.min_length_segments = r.read_f32()?,
                0x36b7 => self.fronds.min_cross_segments = r.read_i32()?,
                0x36b8 => self.fronds.num_blossom_levels = r.read_i32()?,
                other => return Err(format!("malformed frond info token {other}")),
            }
        }
    }

    fn parse_supplemental_frond_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x61a9 => return Ok(()),
                0x61aa => self.fronds.distance_f32 = r.read_f32()?,
                0x61ab => self.fronds.distance_percent = r.read_i32()? as f32,
                0x61ac => self.fronds.start_segment = r.read_i32()?,
                0x61ad => self.fronds.skip_factor = r.read_i32()?,
                0x61ae => self.fronds.num_lods_override = r.read_i32()?,
                0x61af => self.fronds.use_guide_lods = r.read_bool()?,
                other => return Err(format!("malformed supplemental frond token {other}")),
            }
        }
    }

    fn parse_legacy_tex_controls(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        for level in &mut self.branch_levels {
            let t0 = r.read_i32()?;
            if t0 != 0x3a9a {
                return Err(format!("malformed legacy tex control token {t0}"));
            }
            level.random_t_offset_legacy = r.read_bool()?;
            level.tex_controls[0].random_t_offset = level.random_t_offset_legacy;
            let t1 = r.read_i32()?;
            if t1 != 0x3a9b {
                return Err(format!("malformed legacy tex control token {t1}"));
            }
            level.twist_legacy = r.read_f32()?;
            level.tex_controls[0].twist = level.twist_legacy;
        }
        let end = r.read_i32()?;
        if end != 0x3a99 {
            return Err(format!("expected legacy tex controls end 0x3a99, got {end}"));
        }
        Ok(())
    }

    fn parse_flare_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        for level in &mut self.branch_levels {
            let expect = |r: &mut Reader<'_>, want: i32| -> Result<(), String> {
                let got = r.read_i32()?;
                if got == want {
                    Ok(())
                } else {
                    Err(format!("malformed flare info: expected {want:#x}, got {got:#x}"))
                }
            };
            expect(r, 0x3e82)?;
            level.flare_balance = r.read_f32()?;
            expect(r, 0x3e83)?;
            level.num_flares = r.read_i32()?;
            expect(r, 0x3e84)?;
            level.radial_influence = r.read_f32()?;
            expect(r, 0x3e85)?;
            level.radial_influence_var = r.read_f32()?;
            expect(r, 0x3e86)?;
            level.radial_exponent = r.read_f32()?;
            expect(r, 0x3e87)?;
            level.radial_distance = r.read_f32()?;
            expect(r, 0x3e88)?;
            level.radial_distance_var = r.read_f32()?;
            expect(r, 0x3e89)?;
            level.length_distance = r.read_f32()?;
            expect(r, 0x3e8a)?;
            level.length_distance_var = r.read_f32()?;
            expect(r, 0x3e8b)?;
            level.length_exponent = r.read_f32()?;
            expect(r, 0x3e8c)?;
            level.flare_seed = r.read_f32()?;
        }
        let end = r.read_i32()?;
        if end != 0x3e81 {
            return Err(format!("expected flare info end 0x3e81, got {end:#x}"));
        }
        Ok(())
    }

    fn parse_shadow_projection_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x4651 => return Ok(()),
                0x4652..=0x4654 => {
                    let _ = r.read_vec3()?;
                }
                0x4655 => self.shadow_map_filename = strip_path(&r.read_string()?),
                other => return Err(format!("malformed shadow projection token {other}")),
            }
        }
    }

    fn parse_user_data(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x4a39 => return Ok(()),
                0x4a3a => self.user_data = r.read_string()?,
                _ => {}
            }
        }
    }

    fn parse_light_seam_reduction(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        for level in &mut self.branch_levels {
            let t0 = r.read_i32()?;
            if t0 != 0x59da {
                return Err(format!("malformed light seam token {t0:#x}"));
            }
            level.light_seam_start_angle = r.read_f32()?;
            let t1 = r.read_i32()?;
            if t1 != 0x59db {
                return Err(format!("malformed light seam token {t1:#x}"));
            }
            level.light_seam_bias = r.read_f32()?;
        }
        let end = r.read_i32()?;
        if end != 0x59d9 {
            return Err(format!("expected light seam end 0x59d9, got {end:#x}"));
        }
        Ok(())
    }

    fn parse_supplemental_leaf_placement(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        if r.read_i32()? != 0x5dc2 {
            return Err("malformed supplemental leaf placement (expected 0x5dc2)".into());
        }
        self.leaves.placement_distance = r.read_f32()?;
        if r.read_i32()? != 0x5dc3 {
            return Err("malformed supplemental leaf placement (expected 0x5dc3)".into());
        }
        self.leaves.placement_level = r.read_i32()?;
        if r.read_i32()? != 0x5dc1 {
            return Err("malformed supplemental leaf placement (expected 0x5dc1)".into());
        }
        Ok(())
    }

    fn parse_supplemental_branch_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        for level in &mut self.branch_levels {
            if r.read_i32()? != 0x6592 {
                return Err("malformed supplemental branch info (expected 0x6592)".into());
            }
            loop {
                let tok = r.read_i32()?;
                match tok {
                    0x6593 => break,
                    0x6594 => level.rough_girth = r.read_f32()?,
                    0x6595 => level.fork_bias = r.read_f32()?,
                    0x6596 => level.fork_angle = r.read_f32()?,
                    0x6597 => level.fork_limit = r.read_f32()?,
                    0x6598 => level.cross_section_resolution = r.read_i32()?,
                    0x6599 => level.fork_enabled = r.read_bool()?,
                    0x659a => level.cross_section_profile_scale = r.read_f32()?,
                    0x659b => level.prune_depth = r.read_f32()?,
                    0x659c => level.prune_percent = r.read_i32()?,
                    0x659d => level.segment_packing = r.read_spline()?,
                    0x659e => level.cross_section_packing = r.read_spline()?,
                    0x659f => level.rough_vertical_freq = r.read_f32()?,
                    0x65a0 => level.rough_horizontal_freq = r.read_f32()?,
                    0x65a1 => level.rough_random = r.read_f32()?,
                    0x65a2 => level.roughness_profile = r.read_spline()?,
                    0x65a3 => level.frequency_profile = r.read_spline()?,
                    0x65a4 => level.light_seam_profile = r.read_spline()?,
                    0x65a5 => level.gnarl = r.read_f32()?,
                    0x65a6 => level.gnarl_profile = r.read_spline()?,
                    0x65a7 => level.gnarl_unison = r.read_bool()?,
                    other => return Err(format!("malformed supplemental branch token {other:#x}")),
                }
            }
        }
        if r.read_i32()? != 0x6591 {
            return Err("malformed supplemental branch info (expected 0x6591)".into());
        }
        Ok(())
    }

    fn parse_floor_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x6979 => return Ok(()),
                0x697a => self.floor.enabled = r.read_bool()?,
                0x697b => self.floor.value = r.read_f32()?,
                0x697c => self.floor.level = r.read_i32()?,
                0x697d => self.floor.exponent = r.read_f32()?,
                0x697e => self.floor.bias = r.read_f32()?,
                other => return Err(format!("malformed floor info token {other:#x}")),
            }
        }
    }

    fn parse_leaf_normal_smoothing(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x6d61 => return Ok(()),
                0x6d62 => self.leaves.smooth_normals = r.read_bool()?,
                0x6d63 => self.leaves.smooth_weight = r.read_f32()?,
                0x6d64 => self.leaves.smooth_level = r.read_i32()?,
                other => return Err(format!("malformed leaf normal smoothing token {other:#x}")),
            }
        }
    }

    fn parse_cluster_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x7149 => return Ok(()),
                0x714a => self.cluster_flag = r.read_i32()?,
                other => return Err(format!("malformed cluster info token {other:#x}")),
            }
        }
    }

    fn parse_standard_shader_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x7531 => return Ok(()),
                0x7532 => self.light_params.branch_light_scalar = r.read_f32()?,
                0x7533 => self.light_params.frond_light_scalar = r.read_f32()?,
                0x7534 => self.light_params.leaf_light_scalar = r.read_f32()?,
                0x7535 => self.light_params.global_light_scalar = r.read_f32()?,
                0x7536 => self.light_params.ambient_scalar = r.read_f32()?,
                0x7537 => self.light_params.billboard_bright_scalar = r.read_f32()?,
                0x7538 => self.light_params.billboard_ambient_scalar = r.read_f32()?,
                0x7539 => self.light_params.billboard_dark_scalar = r.read_f32()?,
                other => return Err(format!("malformed standard shader token {other:#x}")),
            }
        }
    }

    fn parse_root_support_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x9c41 => return Ok(()),
                0x9c42 => self.roots.level = r.read_i32()?,
                0x9c43 => self.roots.first = r.read_f32()?,
                0x9c44 => self.roots.last = r.read_f32()?,
                0x9c45 => self.roots.frequency = r.read_f32()?,
                0x9c46 => parse_branch_level_body(r, &mut self.roots.branch)?,
                0x9c47 => parse_root_supplemental_branch(r, &mut self.roots.branch)?,
                other => return Err(format!("malformed root support token {other:#x}")),
            }
        }
    }

    fn parse_tex_coord_controls(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        let total = self.branch_levels.len() + 1; // branch levels + roots
        for idx in 0..total {
            let level = if idx < self.branch_levels.len() {
                &mut self.branch_levels[idx]
            } else {
                &mut self.roots.branch
            };
            for ctrl in &mut level.tex_controls[..7] {
                let start = r.read_i32()?;
                if start != 0xc352 {
                    return Err(format!("malformed tex coord controls: expected 0xc352, got {start:#x}"));
                }
                loop {
                    let tok = r.read_i32()?;
                    match tok {
                        0xc353 => break,
                        0xc354 => ctrl.s_tile = r.read_f32()?,
                        0xc355 => ctrl.t_tile = r.read_f32()?,
                        0xc356 => ctrl.s_tile_absolute = r.read_bool()?,
                        0xc357 => ctrl.t_tile_absolute = r.read_bool()?,
                        0xc358 => ctrl.twist = r.read_f32()?,
                        0xc359 => ctrl.random_t_offset = r.read_bool()?,
                        0xc35a => ctrl.t_offset = r.read_f32()?,
                        0xc35b => ctrl.clamp_s = r.read_bool()?,
                        0xc35c => ctrl.clamp_t = r.read_bool()?,
                        0xc35d => ctrl.clamp_s_left = r.read_f32()?,
                        0xc35e => ctrl.clamp_s_right = r.read_f32()?,
                        0xc35f => ctrl.clamp_t_bottom = r.read_f32()?,
                        0xc360 => ctrl.clamp_t_top = r.read_f32()?,
                        0xc361 => ctrl.s_offset = r.read_f32()?,
                        0xc362 => ctrl.synch_to_diffuse = r.read_bool()?,
                        other => return Err(format!("malformed tex coord control token {other:#x}")),
                    }
                }
            }
        }
        let end = r.read_i32()?;
        if end != 0xc351 {
            return Err(format!("expected tex coord controls end 0xc351, got {end:#x}"));
        }
        Ok(())
    }

    fn parse_map_bank(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0xea61 => return Ok(()),
                0xea62 => self.map_bank.branch_maps = parse_map_collection(r)?,
                0xea63 => {
                    if r.read_i32()? != 0xea67 {
                        return Err("malformed map bank: expected num leaf maps 0xea67".into());
                    }
                    let n = r.read_i32()?;
                    for _ in 0..n {
                        self.map_bank.leaf_maps.push(parse_map_collection(r)?);
                    }
                }
                0xea64 => {
                    if r.read_i32()? != 0xea68 {
                        return Err("malformed map bank: expected num frond maps 0xea68".into());
                    }
                    let n = r.read_i32()?;
                    for _ in 0..n {
                        self.map_bank.frond_maps.push(parse_map_collection(r)?);
                    }
                }
                0xea65 => self.map_bank.composite_maps = parse_map_collection(r)?,
                0xea66 => self.map_bank.self_shadow_map = r.read_string()?,
                0xea69 => self.map_bank.billboard_maps = parse_map_collection(r)?,
                other => return Err(format!("malformed map bank token {other:#x}")),
            }
        }
    }

    fn parse_mesh_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x11567 => return Ok(()),
                0x11559 => {
                    let count = r.read_i32()?.max(0) as usize;
                    self.leaf_meshes.reserve(count);
                }
                0x1155a => {
                    let mut mesh = LeafMeshInfo::default();
                    loop {
                        let mt = r.read_i32()?;
                        match mt {
                            0x11566 => break,
                            0x1155b => mesh.name = r.read_string()?,
                            0x1155c => {
                                let vcount = r.read_i32()?.max(0) as usize;
                                mesh.vertices.reserve(vcount);
                            }
                            0x1155d => {
                                let mut v = LeafMeshVertex::default();
                                loop {
                                    let vt = r.read_i32()?;
                                    match vt {
                                        0x11563 => break,
                                        0x1155e => v.position = r.read_vec3()?,
                                        0x1155f => v.normal = r.read_vec3()?,
                                        0x11560 => v.binormal = r.read_vec3()?,
                                        0x11561 => v.tangent = r.read_vec3()?,
                                        0x11562 => v.uv = [r.read_f32()?, r.read_f32()?],
                                        other => return Err(format!("malformed mesh vertex token {other:#x}")),
                                    }
                                }
                                mesh.vertices.push(v);
                            }
                            0x11564 => {
                                let icount = r.read_i32()?.max(0) as usize;
                                mesh.indices.reserve(icount);
                            }
                            0x11565 => mesh.indices.push(r.read_u32()?),
                            other => return Err(format!("malformed mesh info token {other:#x}")),
                        }
                    }
                    self.leaf_meshes.push(mesh);
                }
                other => return Err(format!("malformed mesh block token {other:#x}")),
            }
        }
    }

    fn parse_leaf_mesh_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        let mut idx = 0usize;
        loop {
            let tok = r.read_i32()?;
            if tok == 0x11944 {
                return Ok(());
            }
            if tok == 7000 {
                loop {
                    let lt = r.read_i32()?;
                    match lt {
                        0x1b59 => break,
                        0x11941 => {
                            let b = r.read_bool()?;
                            if let Some(t) = self.leaves.textures.get_mut(idx) {
                                t.use_meshes = b;
                            }
                        }
                        0x11942 => {
                            let _ = r.read_i32()?;
                        }
                        0x11943 => {
                            let mi = r.read_i32()?;
                            if let Some(t) = self.leaves.textures.get_mut(idx) {
                                t.mesh_index = mi;
                            }
                        }
                        0x11945 => {
                            let h = r.read_f32()?;
                            if let Some(t) = self.leaves.textures.get_mut(idx) {
                                t.hang = h;
                            }
                        }
                        0x11946 => {
                            let rot = r.read_f32()?;
                            if let Some(t) = self.leaves.textures.get_mut(idx) {
                                t.rotate = rot;
                            }
                        }
                        other => return Err(format!("malformed leaf mesh info token {other:#x}")),
                    }
                }
            }
            idx += 1;
        }
    }

    fn parse_supplemental_global_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x12111 => return Ok(()),
                0x12112 => self.global_scale_supp = r.read_f32()?,
                other => return Err(format!("malformed supplemental global info token {other:#x}")),
            }
        }
    }

    fn parse_supplemental_lod_info(&mut self, r: &mut Reader<'_>) -> Result<(), String> {
        loop {
            let tok = r.read_i32()?;
            match tok {
                0x124f9 => break,
                0x124fa => self.lod.supp_lod_a = r.read_f32()?,
                0x124fb => self.lod.supp_lod_b = r.read_f32()?,
                0x124fc => self.lod.supp_frond_override = r.read_bool()?,
                0x124fd => self.lod.billboard_transition = r.read_f32()?,
                _ => {}
            }
        }
        if self.lod.supp_frond_override {
            self.fronds.enabled_by_supplemental_lod = true;
        }
        Ok(())
    }

    fn recover_deprecated_maps(&mut self) {
        self.map_bank.branch_maps[0] = self.bark_filename.clone();
        self.map_bank.leaf_maps = self
            .leaves
            .textures
            .iter()
            .map(|t| {
                let mut mc: MapCollection = Default::default();
                mc[0] = t.filename.clone();
                mc
            })
            .collect();
        self.map_bank.frond_maps = self
            .fronds
            .textures
            .iter()
            .map(|t| {
                let mut mc: MapCollection = Default::default();
                mc[0] = t.filename.clone();
                mc
            })
            .collect();
        if let Some(tc) = &self.tex_coords {
            self.map_bank.composite_maps[0] = tc.composite_filename.clone();
        }
        if !self.shadow_map_filename.is_empty() {
            self.map_bank.self_shadow_map = self.shadow_map_filename.clone();
        }
    }
}

fn parse_lighting_info(r: &mut Reader<'_>) -> Result<(), String> {
    loop {
        let tok = r.read_i32()?;
        match tok {
            0x1f41 => return Ok(()),
            0x1f42 | 0x1f44 | 0x1f47 | 0x1f48 => {
                let _ = r.read_i32()?;
            }
            0x1f43 | 0x1f45 | 0x1f49 => {
                for _ in 0..13 {
                    let _ = r.read_f32()?;
                }
            }
            0x1f46 => {
                let _ = r.read_f32()?;
            }
            other => return Err(format!("malformed lighting info token {other:#x}")),
        }
    }
}

fn parse_map_collection(r: &mut Reader<'_>) -> Result<MapCollection, String> {
    if r.read_i32()? != 70000 {
        return Err("malformed map collection (expected 70000)".into());
    }
    let mut maps: MapCollection = Default::default();
    loop {
        let tok = r.read_i32()?;
        match tok {
            0x11171 => return Ok(maps),
            0x11172 => maps[0] = r.read_string()?,
            0x11173 => maps[1] = r.read_string()?,
            0x11174 => maps[2] = r.read_string()?,
            0x11175 => maps[3] = r.read_string()?,
            0x11176 => maps[4] = r.read_string()?,
            0x11177 => maps[5] = r.read_string()?,
            0x11178 => maps[6] = r.read_string()?,
            other => return Err(format!("malformed map collection token {other:#x}")),
        }
    }
}

fn parse_branch_level_body(r: &mut Reader<'_>, info: &mut BranchLevelInfo) -> Result<(), String> {
    if r.read_i32()? != 0x3f8 {
        return Err("malformed branch level (expected 0x3f8)".into());
    }
    loop {
        let tok = r.read_i32()?;
        match tok {
            0x3f9 => return Ok(()),
            6000 => info.disturbance = r.read_spline()?,
            0x1771 => info.gravity = r.read_spline()?,
            0x1772 => info.flexibility = r.read_spline()?,
            0x1773 => info.flexibility_scale = r.read_spline()?,
            0x1774 => info.length = r.read_spline()?,
            0x1775 => info.radius = r.read_spline()?,
            0x1776 => info.radius_scale = r.read_spline()?,
            0x1777 => info.start_angle = r.read_spline()?,
            0x1778 => info.cross_section_segments = r.read_i32()?,
            0x1779 => info.segments = r.read_i32()?,
            0x177a => info.first_branch = r.read_f32()?,
            0x177b => info.last_branch = r.read_f32()?,
            0x177c => info.frequency = r.read_f32()?,
            0x177d => {
                let v = r.read_f32()?;
                info.st_tile_s = v;
                info.tex_controls[0].s_tile = v;
            }
            0x177e => {
                let v = r.read_f32()?;
                info.st_tile_t = v;
                info.tex_controls[0].t_tile = v;
            }
            0x177f => {
                let v = r.read_bool()?;
                info.st_tile_s_abs = v;
                info.tex_controls[0].s_tile_absolute = v;
            }
            0x1780 => {
                let v = r.read_bool()?;
                info.st_tile_t_abs = v;
                info.tex_controls[0].t_tile_absolute = v;
            }
            0x1781 => info.angle_profile = r.read_spline()?,
            other => return Err(format!("malformed branch level token {other:#x}")),
        }
    }
}

fn parse_root_supplemental_branch(r: &mut Reader<'_>, info: &mut BranchLevelInfo) -> Result<(), String> {
    loop {
        let tok = r.read_i32()?;
        match tok {
            0x9c48 => return Ok(()),
            0x3a9a => {
                let v = r.read_bool()?;
                info.random_t_offset_legacy = v;
                info.tex_controls[0].random_t_offset = v;
            }
            0x3a9b => {
                let v = r.read_f32()?;
                info.twist_legacy = v;
                info.tex_controls[0].twist = v;
            }
            0x3e82 => info.flare_balance = r.read_f32()?,
            0x3e83 => info.num_flares = r.read_i32()?,
            0x3e84 => info.radial_influence = r.read_f32()?,
            0x3e85 => info.radial_influence_var = r.read_f32()?,
            0x3e86 => info.radial_exponent = r.read_f32()?,
            0x3e87 => info.radial_distance = r.read_f32()?,
            0x3e88 => info.radial_distance_var = r.read_f32()?,
            0x3e89 => info.length_distance = r.read_f32()?,
            0x3e8a => info.length_distance_var = r.read_f32()?,
            0x3e8b => info.length_exponent = r.read_f32()?,
            0x3e8c => info.flare_seed = r.read_f32()?,
            0x59da => info.light_seam_start_angle = r.read_f32()?,
            0x59db => info.light_seam_bias = r.read_f32()?,
            0x6594 => info.rough_girth = r.read_f32()?,
            0x6595 => info.fork_bias = r.read_f32()?,
            0x6596 => info.fork_angle = r.read_f32()?,
            0x6597 => info.fork_limit = r.read_f32()?,
            0x6598 => info.cross_section_resolution = r.read_i32()?,
            0x6599 => info.fork_enabled = r.read_bool()?,
            0x659a => info.cross_section_profile_scale = r.read_f32()?,
            0x659b => info.prune_depth = r.read_f32()?,
            0x659c => info.prune_percent = r.read_i32()?,
            0x659d => info.segment_packing = r.read_spline()?,
            0x659e => info.cross_section_packing = r.read_spline()?,
            0x659f => info.rough_vertical_freq = r.read_f32()?,
            0x65a0 => info.rough_horizontal_freq = r.read_f32()?,
            0x65a1 => info.rough_random = r.read_f32()?,
            0x65a2 => info.roughness_profile = r.read_spline()?,
            0x65a3 => info.frequency_profile = r.read_spline()?,
            0x65a4 => info.light_seam_profile = r.read_spline()?,
            0x65a5 => info.gnarl = r.read_f32()?,
            0x65a6 => info.gnarl_profile = r.read_spline()?,
            0x65a7 => info.gnarl_unison = r.read_bool()?,
            other => return Err(format!("malformed root supplemental branch token {other:#x}")),
        }
    }
}

fn fill_default_supplemental_splines(info: &mut BranchLevelInfo) {
    if info.segment_packing.num_points < 1 {
        info.segment_packing = BezierSpline::constant_one();
    }
    if info.cross_section_packing.num_points < 1 {
        info.cross_section_packing = BezierSpline::constant_one();
    }
    if info.roughness_profile.num_points < 1 {
        info.roughness_profile = BezierSpline::constant_one();
    }
    if info.frequency_profile.num_points < 1 {
        info.frequency_profile = BezierSpline::constant_one();
    }
    if info.light_seam_profile.num_points < 1 {
        info.light_seam_profile = BezierSpline::constant_one();
    }
    if info.gnarl_profile.num_points < 1 {
        info.gnarl_profile = BezierSpline::constant_one();
    }
}
