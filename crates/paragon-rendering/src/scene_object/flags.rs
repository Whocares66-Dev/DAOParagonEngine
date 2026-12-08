//! Scene object flags and their effects on visibility and animation time.

/// The object's flag 1: shown (SCENE.md; 0x00543B40's proxy and the node flag read it).
pub const SHOWN: u32 = 0x1;
/// The object's flag 2: the second half of the node-visible test of `OnFlagsChanged` (set, the nodes are hidden).
pub const SUPPRESSED: u32 = 0x2;
/// The object's flag 0x20: seen in the last draw (Umbra's visibility sets it), what `IsVisible` (0x0054F6B0) tests: the
/// `AND AL, 0x20` and `CMP AL, 0x20` at 0x0054F6BE and 0x0054F6C2. The animation task reads it before it poses, and
/// `UpdateAnimationNow` sets it itself (PUSH 0x20 at 0x0054960F).
pub const VISIBLE: u32 = 0x20;
/// The object's flag 0x4000: only its Umbra proxy follows it.
pub const PROXY_ONLY: u32 = 0x4000;
/// How far `ISceneInstance::ObjectLacksFlag0x100` (0x00537F90) shifts the flag word down: the `SHR EAX, 0x8` at
/// 0x00537F9E.
const FLAG_0X100_SHIFT: u32 = 8;
/// The bit of the shifted word it keeps: the `AND AL, 0x1` at 0x00537FA3.
const FLAG_0X100_LOW_BIT: u32 = 1;
/// The object's flag 0x100: the bit `ObjectLacksFlag0x100` (0x00537F90) tests, the word's bit 8 (its shift at
/// 0x00537F9E and mask at 0x00537FA3).
pub const FLAG_0X100: u32 = FLAG_0X100_LOW_BIT << FLAG_0X100_SHIFT;
/// The object's flag 0x2000: its animation is timed by the animation manager's real clock, which goes on while the game
/// is paused (`GetFrameDelta` 0x005502D0: the word shifted down 13 at 0x005502E3 and inverted at 0x005502E6 is the
/// `game` argument of `AnimationManager::GetFrameDelta` 0x00810340). An effect's PauseAnimate row sets it (0x007EA9CA).
pub const PAUSE_ANIMATE: u32 = 0x2000;
/// The object's own animation speed (+0x2E8, a double) as its constructor leaves it: the `FLD1` at 0x0054FD5C. Only
/// `Object::SetAnimationSpeed` (0x0054F830) writes it otherwise, and no function of the exe calls that (the effects
/// holder's slot 0x58 on a creature is `CCCreature::SetMovementSpeedMultiplier` 0x006A3700, which writes the movement
/// controller's speed multiplier).
pub const ANIMATION_SPEED: f64 = 1.0;

/// An object's animation frame delta (`Object::GetFrameDelta` 0x005502D0, which `ModelAnimationTree::UpdateWeights`
/// 0x00814340 inlines at 0x00814348..0x0081437A to step its weight tweens): the animation manager's delta of the frame,
/// its real clock's (+0x80) for an object with [`PAUSE_ANIMATE`] and its game clock's (+0x88) otherwise
/// (`AnimationManager::GetFrameDelta` 0x00810340), times the object's animation speed (the `FMUL` of +0x2E8 at
/// 0x005502F3 and 0x0081436B), stored as a float.
pub fn frame_delta(flags: u32, game: f32, real: f32, speed: f64) -> f32 {
    let delta = if flags & PAUSE_ANIMATE != 0 { real } else { game };
    (f64::from(delta) * speed) as f32
}

/// What `OnFlagsChanged` (0x005489A0) asks of the nodes and the proxy after a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagsChanged {
    /// Set when flag 1 or 2 changed: the nodes are to be hidden (true) or shown (false).
    pub nodes_hidden: Option<bool>,
    /// The Umbra proxy's visibility is to be synced (`SyncUmbraProxyVisibility`).
    pub sync_proxy: bool,
}

/// What a change of the object's flags from `old` to `new` does (`OnFlagsChanged`).
pub fn on_flags_changed(old: u32, new: u32) -> FlagsChanged {
    if (old ^ new) & (SHOWN | SUPPRESSED) != 0 {
        FlagsChanged {
            nodes_hidden: Some(!(new & SHOWN != 0 && new & SUPPRESSED == 0)),
            sync_proxy: true,
        }
    } else {
        FlagsChanged {
            nodes_hidden: None,
            sync_proxy: (old ^ new) & PROXY_ONLY != 0,
        }
    }
}

/// An object's flag word.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectFlags(pub u32);

impl ObjectFlags {
    /// `GraphicsStructures::Object::GetFlags` (0x0054F850): the whole flag word, as it stands (the same word
    /// `SetFlagBits` and `ClearFlagBits` change).
    pub const fn get_flags(&self) -> u32 {
        self.0
    }

    /// `SetFlagBits` (0x00549640): the bits on, and what to do (always asked, as the exe calls it whether or not the
    /// word changed; the answer is then empty).
    pub fn set_flag_bits(&mut self, mask: u32) -> FlagsChanged {
        let old = self.0;
        self.0 |= mask;
        on_flags_changed(old, self.0)
    }
}

#[cfg(test)]
mod tests;
