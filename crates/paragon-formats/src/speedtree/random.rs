//! Exact port of SpeedTree RT 4.1's `CRandom` (Robert Davies' Newran: Park-Miller LCG
//! with 128-element Bays-Durham shuffle table).

const A: i32 = 16_807; // 0x41a7
const M: i32 = 2_147_483_647; // 0x7fffffff
const Q: i32 = 127_773; // 0x1f31d
const INV_M_PLUS_1: f64 = 4.656_612_873_077_393e-10; // 0x10044dd8 (1.0 / 2147483648.0)

/// Deterministic Newran PRNG matching `speedtreert.dll` (`0x1003ba90`, `0x1003bb00`, `0x1003bcd0`).
#[derive(Clone, Debug)]
pub struct SpeedTreeRng {
    seed: i32,
    buffer: [f32; 128],
}

impl SpeedTreeRng {
    /// Seeds the Park-Miller generator and populates the 128-element shuffle buffer (`FUN_1003bcd0`).
    pub fn with_seed(seed: i32) -> Self {
        let mut rng = Self {
            seed,
            buffer: [0.0; 128],
        };
        rng.reseed(seed);
        rng
    }

    /// Reseeds the generator and refills the 128-element shuffle buffer (`FUN_1003bcd0`).
    pub fn reseed(&mut self, seed: i32) {
        self.seed = seed;
        for i in 0..self.buffer.len() {
            self.buffer[i] = self.raw();
        }
    }

    /// Raw Park-Miller step (`FUN_1003ba90`).
    fn raw(&mut self) -> f32 {
        let s = self.seed;
        let k = s / Q;
        let mut next = s.wrapping_mul(A).wrapping_sub(k.wrapping_mul(M));
        if next <= 0 {
            next = next.wrapping_add(M);
        }
        self.seed = next;
        // Matches `fildl; fstps; flds; fmull 0x10044dd8; fstps` in speedtreert.dll.
        (f64::from(next as f32) * INV_M_PLUS_1) as f32
    }

    /// Next shuffled uniform sample in `[0, 1)` (`FUN_1003bb00`).
    pub fn next_unit(&mut self) -> f32 {
        let idx = ((f64::from(self.raw()) * 128.0) as usize).min(127);
        let out = self.buffer[idx];
        self.buffer[idx] = self.raw();
        out
    }

    /// Uniform sample in `[min, max]` (`FUN_1003b980`).
    pub fn uniform(&mut self, min: f32, max: f32) -> f32 {
        min + self.next_unit() * (max - min)
    }

    /// Uniform integer sample in `[min, max]` (inclusive), if used.
    pub fn uniform_i32(&mut self, min: i32, max: i32) -> i32 {
        if min >= max {
            return min;
        }
        let u = self.next_unit();
        min + (u * (max - min + 1) as f32) as i32
    }
}
