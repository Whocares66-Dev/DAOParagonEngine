//! Attack / hold / release envelope state machine (`SoundDuck` 0x005B6270).

use super::DuckOrder;

/// A duck's stage (+0x40; the exe's idle stage 0 is not kept: a duck is made and started at once).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DuckStage {
    Attack,
    /// Held at the gain; the hold is counted only once the event has stopped.
    Hold,
    Release,
    /// Released (the exe's stage 4): over until the event starts again.
    Finished,
}

/// An order's envelope (0x005B6270).
#[derive(Clone, Debug)]
pub struct DuckEnvelope {
    pub order: DuckOrder,
    pub stage: DuckStage,
    /// The stage's timer (+0x34).
    pub(super) t: f32,
    /// The event has stopped (+0x44): set by `SoundDuck::OnStop` (0x005B6230, called from `SoundEventInstance::OnStop`
    /// at 0x005B9295), cleared by `OnStart`.
    pub(super) stopped: bool,
    /// The gain it gives now (+0x38).
    pub(super) gain: f32,
    /// The pitch it gives now (+0x3C).
    pub(super) pitch: f32,
}

impl DuckEnvelope {
    pub fn new(order: DuckOrder) -> Self {
        Self {
            order,
            stage: DuckStage::Attack,
            t: 0.0,
            stopped: false,
            gain: 1.0,
            pitch: 0.0,
        }
    }

    /// `SoundDuck::OnStart` (0x005B6240): the stopped flag is cleared and the timer zeroed unless it is attacking
    /// (0x005B624A); a release or a finished duck goes to the attack (0x005B6254, 0x005B6258, 0x005B625D), a hold stays
    /// a hold.
    pub fn on_start(&mut self) {
        self.stopped = false;
        if self.stage != DuckStage::Attack {
            self.t = 0.0;
        }
        self.stage = match self.stage {
            DuckStage::Attack | DuckStage::Release | DuckStage::Finished => DuckStage::Attack,
            DuckStage::Hold => DuckStage::Hold,
        };
    }

    /// Steps it by dt with the event playing or not (not playing: `SoundDuck::OnStop` 0x005B6230 has set the stopped
    /// flag); its gain now, or none once released.
    /// The pitch it gives now (`SoundDuck::Update` 0x005B6270's +0x3C).
    pub fn pitch(&self) -> f32 {
        self.pitch
    }

    pub fn step(&mut self, dt: f32, playing: bool) -> Option<f32> {
        if !playing {
            self.stopped = true;
        }
        self.update(dt);
        (self.stage != DuckStage::Finished).then_some(self.gain)
    }

    /// `SoundDuck::Update` (0x005B6270): one step of the stage's timer, at most one change of stage, the timer zeroed
    /// by each; true as the release ends.
    /// - the attack (0x005B6327): gain 1 - (1 - G)·t/A; past the attack (t > A, 0x005B6363) it holds at G from 0;
    /// - the hold (0x005B62EE): its timer runs only once the event has stopped; at the hold (t >= H, 0x005B6311) the
    ///   release begins from 0, the gain still G;
    /// - the release (0x005B628A): gain G + (1 - G)·t/R; past the release (t > R, 0x005B62CF) it is over at gain 1
    ///   (0x005B62D8);
    /// - over: nothing.
    pub fn update(&mut self, dt: f32) -> bool {
        let o = &self.order;
        match self.stage {
            DuckStage::Attack => {
                self.t += dt;
                self.gain = 1.0 - self.t * (1.0 - o.gain) / o.attack;
                self.pitch = self.t * o.pitch / o.attack;
                if o.attack < self.t {
                    self.stage = DuckStage::Hold;
                    self.gain = o.gain;
                    self.pitch = o.pitch;
                    self.t = 0.0;
                }
                false
            }
            DuckStage::Hold => {
                if self.stopped {
                    self.t += dt;
                    if o.hold <= self.t {
                        self.stage = DuckStage::Release;
                        self.t = 0.0;
                    }
                }
                false
            }
            DuckStage::Release => {
                self.t += dt;
                self.gain = o.gain + self.t * (1.0 - o.gain) / o.release;
                // The exe's release divides the pitch's ramp by the attack (0x005B62A9), not the release.
                self.pitch = (1.0 - self.t / o.attack) * o.pitch;
                if o.release < self.t {
                    self.stage = DuckStage::Finished;
                    self.gain = 1.0;
                    self.pitch = 0.0;
                    return true;
                }
                false
            }
            DuckStage::Finished => false,
        }
    }
}
