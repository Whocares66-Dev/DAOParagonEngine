//! SpeedTree RT 4.1 3D math, `CRotTransform`, MSVC `rand()`, and `CIndexedGeometry` primitives.

pub const PI: f32 = std::f32::consts::PI;
pub const TWO_PI: f32 = 6.283_185_5; // 0x100501f8
pub const HALF_PI: f32 = 1.570_796_4; // 0x100501f0
pub const RAD_TO_DEG: f64 = 57.295_780_181_884_766; // 0x10042310

/// SpeedTree bit-hack fast square root (`(bits >> 1) + 0x1fc00000`) used in distances,
/// volumes, and billboard width (`FUN_10002950`, `FUN_100037d0`, `CSpeedTreeRT::Compute`).
#[inline]
pub fn fast_sqrt(x: f32) -> f32 {
    let bits = x.to_bits() as i32;
    f32::from_bits(((bits >> 1).wrapping_add(0x1fc0_0000)) as u32)
}

#[inline]
pub fn fast_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    fast_sqrt(dz * dz + dx * dx + dy * dy)
}

#[inline]
pub fn fast_magnitude(v: [f32; 3]) -> f32 {
    fast_sqrt(v[2] * v[2] + v[0] * v[0] + v[1] * v[1])
}

#[inline]
pub fn vec3_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn vec3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub fn vec3_scale(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[inline]
pub fn vec3_neg(v: [f32; 3]) -> [f32; 3] {
    [-v[0], -v[1], -v[2]]
}

#[inline]
pub fn vec3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[2] * b[2] + a[0] * b[0] + a[1] * b[1]
}

/// Cross product `a x b` (`FUN_100029e0`).
#[inline]
pub fn vec3_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        b[2] * a[1] - b[1] * a[2],
        a[2] * b[0] - a[0] * b[2],
        b[1] * a[0] - b[0] * a[1],
    ]
}

/// Vector normalization matching `FUN_100013a0`: falls back to `len = 0.01` when `len_sq <= 1.1920929e-5`.
#[inline]
pub fn vec3_normalize(v: [f32; 3]) -> [f32; 3] {
    let sq = v[2] * v[2] + v[0] * v[0] + v[1] * v[1];
    let len = if sq <= 1.192_092_9e-5 { 0.01 } else { sq.sqrt() };
    let inv = 1.0 / len;
    [v[0] * inv, v[1] * inv, v[2] * inv]
}

/// Linear interpolation `a + (b - a) * t` (`FUN_10003000`).
#[inline]
pub fn vec3_lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Angle in radians between two unit vectors (`FUN_10001f20`).
#[inline]
pub fn vec3_angle(a: [f32; 3], b: [f32; 3]) -> f32 {
    vec3_dot(a, b).clamp(-1.0, 1.0).acos()
}

/// 3x3 row-major rotation matrix matching `CRotTransform` (`FUN_10002a20..FUN_10002f10`).
#[derive(Clone, Copy, Debug)]
pub struct RotMat3 {
    pub m: [f32; 9],
}

impl Default for RotMat3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl RotMat3 {
    pub const IDENTITY: Self = Self {
        m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
    };

    /// Row-vector * matrix (`FUN_10002a20`).
    #[inline]
    pub fn mul_row_vec(&self, v: [f32; 3]) -> [f32; 3] {
        let m = &self.m;
        [
            m[6] * v[2] + m[0] * v[0] + m[3] * v[1],
            m[7] * v[2] + m[4] * v[1] + m[1] * v[0],
            m[8] * v[2] + m[5] * v[1] + m[2] * v[0],
        ]
    }

    /// Matrix * column-vector (`FUN_10002b70`).
    #[inline]
    pub fn mul_col_vec(&self, v: [f32; 3]) -> [f32; 3] {
        let m = &self.m;
        [
            m[2] * v[2] + m[0] * v[0] + m[1] * v[1],
            m[5] * v[2] + m[4] * v[1] + m[3] * v[0],
            m[8] * v[2] + m[7] * v[1] + m[6] * v[0],
        ]
    }

    /// Matrix multiplication `self * rhs` (`FUN_10002a80`).
    #[inline]
    pub fn mul(&self, rhs: &Self) -> Self {
        let a = &self.m;
        let b = &rhs.m;
        Self {
            m: [
                b[6] * a[2] + b[0] * a[0] + b[3] * a[1],
                a[2] * b[7] + b[1] * a[0] + b[4] * a[1],
                b[8] * a[2] + a[0] * b[2] + b[5] * a[1],
                b[6] * a[5] + a[3] * b[0] + b[3] * a[4],
                b[7] * a[5] + b[1] * a[3] + b[4] * a[4],
                b[8] * a[5] + b[5] * a[4] + a[3] * b[2],
                b[6] * a[8] + b[0] * a[6] + a[7] * b[3],
                a[8] * b[7] + a[7] * b[4] + b[1] * a[6],
                b[8] * a[8] + a[6] * b[2] + b[5] * a[7],
            ],
        }
    }

    /// Left-multiplies by X rotation (`angle_deg` in degrees, `FUN_1000d8e0`).
    pub fn rotate_x(&mut self, angle_deg: f32) {
        let rad = (f64::from(angle_deg) / RAD_TO_DEG) as f32;
        let (s, c) = rad.sin_cos();
        let r = Self {
            m: [1.0, 0.0, 0.0, 0.0, c, s, 0.0, -s, c],
        };
        *self = r.mul(self);
    }

    /// Left-multiplies by Y rotation (`angle_deg` in degrees, `FUN_10002bd0`).
    pub fn rotate_y(&mut self, angle_deg: f32) {
        let rad = (f64::from(angle_deg) / RAD_TO_DEG) as f32;
        let (s, c) = rad.sin_cos();
        let r = Self {
            m: [c, 0.0, -s, 0.0, 1.0, 0.0, s, 0.0, c],
        };
        *self = r.mul(self);
    }

    /// Left-multiplies by Z rotation (`angle_deg` in degrees, `FUN_10002c70`).
    pub fn rotate_z(&mut self, angle_deg: f32) {
        let rad = (f64::from(angle_deg) / RAD_TO_DEG) as f32;
        let (s, c) = rad.sin_cos();
        let r = Self {
            m: [c, s, 0.0, -s, c, 0.0, 0.0, 0.0, 1.0],
        };
        *self = r.mul(self);
    }

    /// Left-multiplies by combined Y then Z rotation (`y_deg`, `z_deg` in degrees, `FUN_10002d10`).
    pub fn rotate_yz(&mut self, y_deg: f32, z_deg: f32) {
        let yr = (f64::from(y_deg) / RAD_TO_DEG) as f32;
        let zr = (f64::from(z_deg) / RAD_TO_DEG) as f32;
        let (sy, cy) = yr.sin_cos();
        let (sz, cz) = zr.sin_cos();
        let r = Self {
            m: [cy * cz, sz * cy, -sy, -sz, cz, 0.0, cz * sy, sz * sy, cy],
        };
        *self = r.mul(self);
    }

    /// Builds axis-angle rotation matrix from identity (`angle_deg` in degrees, `FUN_10002f10`).
    pub fn from_axis_angle(angle_deg: f32, axis: [f32; 3]) -> Self {
        let rad = (f64::from(angle_deg) / RAD_TO_DEG) as f32;
        let (s, c) = rad.sin_cos();
        let t = 1.0 - c;
        let [x, y, z] = axis;
        let tx = t * x;
        let tyz = z * y * t;
        Self {
            m: [
                x * tx + c,
                z * s + y * tx,
                z * tx - y * s,
                y * tx - z * s,
                c + y * y * t,
                s * x + tyz,
                y * s + z * tx,
                tyz - s * x,
                z * z * t + c,
            ],
        }
    }

    /// Left-multiplies by axis-angle rotation (`angle_deg` in degrees, `FUN_10002e00`).
    pub fn rotate_axis(&mut self, angle_deg: f32, axis: [f32; 3]) {
        let r = Self::from_axis_angle(angle_deg, axis);
        *self = r.mul(self);
    }

    #[inline]
    pub fn row1(&self) -> [f32; 3] {
        [self.m[3], self.m[4], self.m[5]]
    }

    #[inline]
    pub fn row2(&self) -> [f32; 3] {
        [self.m[6], self.m[7], self.m[8]]
    }
}

/// MSVC 8.0 CRT `srand` / `rand` LCG (used by flare generation in `FUN_100093f0`).
#[derive(Clone, Debug)]
pub struct MsvcRng {
    state: u32,
}

impl MsvcRng {
    pub fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub fn next_i32(&mut self) -> i32 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((self.state >> 16) & 0x7fff) as i32
    }

    #[inline]
    pub fn uniform(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * (self.next_i32() as f32 / 32767.0)
    }
}

/// Pure-Rust equivalent of SpeedTree's `CIndexedGeometry` (branches & fronds).
#[derive(Clone, Debug, Default)]
pub struct IndexedGeometry {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub binormals: Vec<[f32; 3]>,
    pub tangents: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    /// Unflipped diffuse UVs kept for frond atlas remapping (`m_vOrigTexCoords0`).
    pub orig_uv: Vec<[f32; 2]>,
    /// Per-vertex map index (used by fronds for atlas UV remapping).
    pub map_indices: Vec<u8>,
    pub wind_weights: Vec<[f32; 2]>,
    pub wind_matrices: Vec<[u8; 2]>,
    /// Raw triangle strips per LOD before `combine_strips`.
    pub raw_strips: Vec<Vec<Vec<u32>>>,
    /// Final triangle lists per LOD (converted from combined strips matching `spt_bake.cpp`).
    pub lods: Vec<Vec<u32>>,
    /// Number of LOD levels (`m_nNumLodLevels`, preserved even if `positions` is empty).
    pub num_lod_levels: usize,
    /// Vertex cursor (`m_nVertexCounter`), used when updating normals in-place (`ComputeRoughNormals`).
    pub vertex_counter: usize,
}

impl IndexedGeometry {
    pub fn set_num_lod_levels(&mut self, n: usize) {
        self.num_lod_levels = n;
        self.raw_strips = vec![Vec::new(); n];
        self.lods.clear();
    }

    pub fn add_uv0(&mut self, u: f32, v: f32, map_index: Option<u8>) {
        // SetTextureFlip(true) negates V (`FUN_10019510`).
        let flipped = [u, -v];
        if self.vertex_counter == self.uv.len() {
            self.uv.push(flipped);
            if let Some(m) = map_index {
                self.orig_uv.push([u, v]);
                self.map_indices.push(m);
            }
        } else {
            self.uv[self.vertex_counter] = flipped;
            if let Some(m) = map_index
                && self.vertex_counter < self.orig_uv.len()
            {
                self.orig_uv[self.vertex_counter] = [u, v];
                self.map_indices[self.vertex_counter] = m;
            }
        }
    }

    pub fn add_position(&mut self, pos: [f32; 3]) {
        self.positions.push(pos);
    }

    pub fn add_normal(&mut self, n: [f32; 3]) {
        if self.vertex_counter == self.normals.len() {
            self.normals.push(n);
        } else if self.vertex_counter < self.normals.len() {
            self.normals[self.vertex_counter] = n;
        } else {
            self.normals.resize(self.vertex_counter + 1, [0.0; 3]);
            self.normals[self.vertex_counter] = n;
        }
    }

    pub fn add_tangent(&mut self, t: [f32; 3]) {
        self.tangents.push(t);
    }

    pub fn add_binormal(&mut self, b: [f32; 3]) {
        self.binormals.push(b);
    }

    pub fn add_wind(&mut self, w1: f32, m1: u8, w2: f32, m2: u8) {
        // Matches FUN_10019370 & FUN_100193f0 with SetNumWindMatrices(6), offset=0.
        let sw1 = (1.0 - w1).clamp(0.0, 1.0);
        let sw2 = (1.0 - w2).clamp(0.0, 1.0);
        let sm1 = (u32::from(m1) % 6) as u8;
        let sm2 = (u32::from(m2) % 6) as u8;
        self.wind_weights.push([sw1, sw2]);
        self.wind_matrices.push([sm1, sm2]);
    }

    pub fn add_strip(&mut self, lod: usize, strip: Vec<u32>) {
        if lod < self.raw_strips.len() {
            self.raw_strips[lod].push(strip);
        }
    }

    pub fn clear_lod_strips(&mut self, lod: usize) {
        if lod < self.raw_strips.len() {
            self.raw_strips[lod].clear();
        }
    }

    /// Combines per-LOD strips with 2-index degenerate connectors (`CIndexedGeometry::CombineStrips(false)`,
    /// `FUN_10018940`) and converts to triangle lists preserving D3D9 strip parity (`spt_bake.cpp`).
    pub fn finalize_triangles(&mut self) {
        let n_verts = self.positions.len() as u32;
        if n_verts == 0 {
            self.lods.clear();
            return;
        }
        self.lods = Vec::with_capacity(self.num_lod_levels);
        for lod in 0..self.num_lod_levels {
            let strips = &self.raw_strips[lod];
            let mut combined: Vec<u32> = Vec::new();
            let non_empty: Vec<&Vec<u32>> = strips.iter().filter(|s| !s.is_empty()).collect();
            for (idx, s) in non_empty.iter().enumerate() {
                combined.extend_from_slice(s);
                if idx + 1 < non_empty.len() {
                    let last = *s.last().unwrap();
                    let next_first = non_empty[idx + 1][0];
                    combined.push(last);
                    combined.push(next_first);
                }
            }
            let mut tris = Vec::with_capacity(combined.len().saturating_sub(2) * 3);
            for i in 0..combined.len().saturating_sub(2) {
                let mut a = combined[i];
                let mut b = combined[i + 1];
                let c = combined[i + 2];
                if a == b || b == c || a == c || a >= n_verts || b >= n_verts || c >= n_verts {
                    continue;
                }
                if i % 2 == 1 {
                    std::mem::swap(&mut a, &mut b);
                }
                tris.push(a);
                tris.push(b);
                tris.push(c);
            }
            self.lods.push(tris);
        }
    }

    /// Remaps diffuse UVs for all vertices matching `map_idx` into the composite atlas
    /// (`FUN_1000e410` + `FUN_100196d0`, with `SetTextureFlip(true)`).
    pub fn remap_atlas_uvs(&mut self, map_idx: u8, atlas: &[f32; 8]) {
        // FUN_1000e410 negates V corners [1, 3, 5, 7] when texture flip is enabled;
        // FUN_100196d0 interpolates using [2]..[0] for U and [5]..[1] for V, then negates V
        // before passing to add_uv0 (which negates V again -> cancels out!).
        let u_right = atlas[0];
        let v_top = -atlas[1];
        let u_left = atlas[2];
        let v_bottom = -atlas[5];
        for i in 0..self.positions.len() {
            if i < self.map_indices.len() && self.map_indices[i] == map_idx {
                let [ou, ov] = self.orig_uv[i];
                let u = u_left + ou * (u_right - u_left);
                let v = v_bottom + ov * (v_top - v_bottom);
                self.uv[i] = [u, v];
            }
        }
    }

    /// Updates `(min, max)` with every vertex position (`FUN_10017c80`).
    pub fn extend_bbox(&self, min: &mut [f32; 3], max: &mut [f32; 3]) {
        for p in &self.positions {
            for k in 0..3 {
                if p[k] < min[k] {
                    min[k] = p[k];
                }
                if p[k] > max[k] {
                    max[k] = p[k];
                }
            }
        }
    }
}
