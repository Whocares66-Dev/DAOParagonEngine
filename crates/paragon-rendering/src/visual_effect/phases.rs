//! A visual effect's life through its phases (`CCVisualEffect`'s phase, +0x444): an effect is placed, starts at the
//! first of its cast, impact, duration and cessation its animation tree has a clip for, moves on as a clip ends, loops
//! its duration until it is stopped, plays its cessation when stopped and is destroyed at its end. The phase decides
//! which clip plays and which of the row's sounds is heard; the host plays, fades and stops the clips and is told when
//! to destroy the effect.
//!
//! In order, as the exe runs it:
//! 1. Placed (`VfxManager::FinishPlacement` 0x0079D9F0): unless placed held, `AdvancePhase` (0x007EAC30) enters the
//!    first phase the tree has; held, it stays unstarted until `StartHeldEffect` (0x0079D810) advances it the same way.
//! 2. A clip's end (the animation system's event 13, `VfxManager::DestroyEffectIfFinished` 0x0079E3A0): the effect
//!    advances to the next phase its tree has, and is destroyed past its last. A duration's clip loops and raises no
//!    end, so a duration lasts until stopped.
//! 3. A stop (`VfxManager::StopEffect` 0x0079E3E0): an unstarted or done effect is destroyed; an impact alone
//!    (`GetStopMode` 0x007E9AD0) and an effect in its cessation play out; any other leaves for its cessation, the
//!    duration's clip fading out, or is destroyed where the tree has no cessation.
//!
//! Each phase's clip is the tree's animation of that phase's row (`SetPhase::s_phaseAnimationTable` 0x00B23D94: cast
//! 500 vfxcast, impact 502 vfximpact, duration 501 vfxduration, cessation 503 vfxcessation).

mod clips;
mod life;
mod phase;

pub use clips::{ClipLengths, TreeClips};
pub use life::{ClipEnd, EffectLife, Lasting, PhaseChange, Stop};
pub use phase::{CLIP_PHASES, PLAYED, Phase, PhaseSound, plays_phase_sound};
