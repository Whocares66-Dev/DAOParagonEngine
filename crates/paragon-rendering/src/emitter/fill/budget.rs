//! The particle pools' per-frame quad budget (`ParticleVertexPool` 0x00562500, 0x00562560, 0x00562570).

/// A particle pool's numbers (`ParticleVertexPool`, constructed at 0x0054FF1B and 0x0054FF59): the 32-byte vertices'
/// quads and the 68-byte's.
pub const POOL_QUADS: [u32; 2] = [0x3FFF, 5000];

/// The most quads one emitter asks of a pool (+0x40; a shared index buffer's 256).
pub const MOST_QUADS_A_DRAW: u32 = 0x100;

/// The particle pools' budget, each frame (`ParticleVertexPool` 0x00562500, 0x00562560, 0x00562570).
pub struct QuadBudget {
    /// This frame's share, from what the last frame asked.
    pub percentage: [u32; 2],
    pub requested: [u32; 2],
    pub used: [u32; 2],
}

impl Default for QuadBudget {
    fn default() -> Self {
        Self {
            percentage: [100; 2],
            requested: [0; 2],
            used: [0; 2],
        }
    }
}

impl QuadBudget {
    /// `Allocate`: an emitter's quads as granted, every ask counted, none past the pool's end or over the most a draw.
    pub fn allocate(&mut self, pool: usize, quads: u32) -> Option<u32> {
        if quads > MOST_QUADS_A_DRAW {
            return None;
        }
        self.requested[pool] += quads;
        let granted = (quads * self.percentage[pool] / 100).max(1);
        if self.used[pool] + granted > POOL_QUADS[pool] {
            return None;
        }
        self.used[pool] += granted;
        Some(granted)
    }

    /// `Unlock` and `Reset`: the next frame's share, a frame late, and the counts begun again.
    pub fn next_frame(&mut self) {
        for (pool, &capacity) in POOL_QUADS.iter().enumerate() {
            self.percentage[pool] = if self.requested[pool] > capacity {
                capacity * 100 / self.requested[pool]
            } else {
                100
            };
            self.requested[pool] = 0;
            self.used[pool] = 0;
        }
    }
}
