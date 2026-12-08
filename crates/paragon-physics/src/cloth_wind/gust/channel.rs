/// `ClothWindChannel::Advance`'s clamp on dt (0x00AF70B0, 0x00AFAFF8).
const MOST_STEP: f32 = 0.05;

/// One of the wind's four channels (`ClothWindChannel`): a value chasing its target.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Channel {
    pub(super) target: f32,
    pub(super) current: f32,
    pub(super) last_step: f32,
    pub(super) last_dt: f32,
}

impl Channel {
    /// `ClothWindChannel::Advance` (0x00586270): the current value goes `(dt * response) * (target - current)` nearer
    /// (one rounding to a float, 0x00586291-0x0058629E), dt cut to 0.05 s only when greater (a NaN dt stays,
    /// 0x0058627C). With a limit (any but 0; a NaN limit counts, 0x005862B0), a step strictly larger than the last
    /// (0x005862DA), with dt and the last dt both positive (0x005862E9, 0x005862F9), is held to `limit` per second: the
    /// rate is raised to `-limit` and then cut to `limit`, each only on an ordered compare (0x00586322, 0x00586337), so
    /// a negative limit gives `limit` and a NaN limit leaves the rate. The step and dt are kept.
    pub(super) fn advance(&mut self, dt: f32, response: f32, limit: f32) {
        let dt = if dt > MOST_STEP { MOST_STEP } else { dt };
        let mut step =
            ((f64::from(dt) * f64::from(response)) * (f64::from(self.target) - f64::from(self.current))) as f32;
        if limit != 0.0 {
            if step.abs() > self.last_step.abs() && dt > 0.0 && self.last_dt > 0.0 {
                let mut rate = step / dt;
                if -limit > rate {
                    rate = -limit;
                }
                if rate > limit {
                    rate = limit;
                }
                step = rate * dt;
            }
            self.last_step = step;
            self.last_dt = dt;
        }
        self.current += step;
    }
}

#[cfg(test)]
mod tests;
