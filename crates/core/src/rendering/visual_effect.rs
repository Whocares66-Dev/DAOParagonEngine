//! Visual effects as objects of the game (`VfxManager`, `CCVisualEffect`): a small animated model put on an object or
//! at a place in an area to show something (a spell's glow, a selection ring, the mark where a creature walks to). Core
//! holds the rules of an effect's life; the host (the app's render/vfx) makes its model, plays its clips, draws it and
//! asks these rules at each step.
//!
//! An effect's life, in order:
//! 1. Placed ([`placement`]): its row's tint, the scene it enters, its join to its owner's model (crust-bound at the
//!    owner's hooks, or a model of its own), and its place.
//! 2. Its phases ([`phases`]): started unless held, moved on as its clips end, its sounds played as each phase is
//!    entered, the duration looped.
//! 3. Each update: an effect that is not crust-bound follows its owner ([`placement::follow_owner`]); its clip's events
//!    fire its burst emitters ([`clip`]).
//! 4. Ended ([`ending`]): by its holder's stop, its object's end, its object made inactive or its area left; stopped
//!    gracefully it plays its cessation out ([`phases::EffectLife::stop`]), else it goes at once.
//!
//! The effects area decides why an effect exists and asks for it (`crate::game::effects::visuals`); the emitters,
//! lights and meshes inside the model are the emitters' and lights' (`crate::rendering::emitter`,
//! `crate::rendering::effect_light`); the remote material a crust-bound effect lays is
//! [`crate::rendering::remote_material`]'s.
//!
//! Departures in shape, each standing for the exe's: the manager's pool and its kept list of 16 destroyed effects
//! (`CCVisualEffectPool`, `VfxManager` +0x64) keep models loaded and are the host's asset cache; the load on a task
//! thread (`LoadVFXTask`, `FinalizeVFXTask`) is the host's; and an effect's handle is the holder and the game effect's
//! id ([`ending::EffectKey`]), the host finding the effect by it, where the exe keeps the effect's object id.

pub mod clip;
#[cfg(test)]
mod contract_tests;
pub mod ending;
pub mod phases;
pub mod placement;
