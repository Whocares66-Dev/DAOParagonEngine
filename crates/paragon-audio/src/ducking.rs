//! `SoundDuck` and `SoundManager::UpdateDucking`: the duck orders, their envelopes and the ducks running.
//!
//! A duck is an order in an event's parameter names, `#duck:<category>,<attack ms>,<hold ms>,<release ms>,<dB>`, taken
//! as the event's instance is made; while the event plays its category's gain goes down to 10^(dB/20) over the attack
//! (1 - (1 - G)·t/A), holds there while the event plays and for the hold after it stops, then comes back over the
//! release (G + (1 - G)·t/R); starting the event again (`SoundDuck::OnStart` 0x005B6240) goes back to the attack from 0
//! only from the release or the end: in the attack it goes on, in the hold it holds on from 0. Of several ducks on a
//! category the smallest gain wins (0x005C3A80). The host says which sources play (the engine's events by the mode and
//! the pause, the music's, the voices'); [`Ducking`] keeps their envelopes by the host's key.

mod category;
mod envelope;
mod manager;
mod order;

#[cfg(test)]
mod envelope_tests;
#[cfg(test)]
mod manager_tests;

pub use category::{CategoryDucking, ON_CUTSCENE, ON_DEATH, ON_GAME_LOADING, ON_GAME_PAUSE, ON_MOVIE};
pub use envelope::{DuckEnvelope, DuckStage};
pub use manager::Ducking;
pub(super) use order::MS_TO_SECONDS;
pub use order::{DuckOrder, parse_duck_order};
