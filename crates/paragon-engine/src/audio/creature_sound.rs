//! The sounds creatures make as their clips play (#30): footsteps by the ground's surface, foley,
//! swishes, weapon hits, body falls, the sheathing and drawing of weapons, and the clips' own
//! `Playsound` events. All of it is the creature's animation-event sound player of the exe
//! (`0x006B6290`, DAOLib dev/AUDIO.md "Q8. Animation events", lib-agent-2's reading), which runs on
//! every event a clip raises and turns it into FMOD event paths through the `sound_*` tables.
//!
//! The clips' events ride the clips: [`add_events`] puts a clip's sound events (its `.evt`) into
//! the Bevy clip, which raises them as it plays at whatever rate, looped or not, and [`ClipSound`]
//! carries each to the one system here.
//!
//! The walk/run parameter is ramped by the creature's movement state (`UpdateMovementSoundState` 0x006AD8F0, read from
//! the creature's controller: [`paragon_core::ai::movement::movement_controller::MovementController::sound_state`]),
//! not from its speed. That function's rules (the gait, the vegetation's rustle, the reverb's countdown) are core's
//! ([`paragon_core::audio::movement_sound_state`]), run in each creature's turn of the client pass
//! ([`movement_sound_turns`]); the rustles and the presets they tell are played here ([`play_vegetation`],
//! [`update_sound_emitters`]).
//!
//! Each sound plays on one of the creature's two emitters, the body's or the main-hand weapon's, which
//! `UpdateSoundEmitters` (0x006AA4D0, [`update_sound_emitters`]) places every update and gives the reverb preset of
//! their place; the hit of an ability cast (`|PlayHit`) takes the creature's attack target.

use bevy::prelude::*;

mod clip_playback;
mod emitters;
mod events;
mod movement;
mod playback;
mod projectiles;
#[cfg(test)]
mod tests;

pub(crate) use emitters::{BodyReverb, stop_all_sounds};
pub use emitters::{ModelCentre, StopAllSounds};
pub use events::{ClipNames, ClipSound, ClipSounds, NamedClips, add_events, add_placeable_events};
pub(crate) use movement::movement_sound_turns;
pub use playback::{event_allowed, play_event, resolve_event, start_event, start_voice};
pub use projectiles::ProjectileSound;

use clip_playback::{clip_sounds, release_clip_sounds};
use emitters::{cache_model_centres, update_sound_emitters};
use movement::play_vegetation;
use projectiles::{Flights, projectile_sounds};

/// The fade of a sound stopped by its clip (`StopEvent` 0x005BE650: event property 0x25, the fade-out, set to 400 ms
/// before `Event::stop`; `sound_settings` row 6).
pub(crate) const CLIP_RELEASE_FADE: f32 = 0.4;

pub struct CreatureSoundPlugin;

/// Animations and scripts produce these events even when sound playback is disabled.
pub(super) fn register_inputs(app: &mut App) {
    app.init_resource::<ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .add_message::<ClipSound>()
        .add_message::<ProjectileSound>()
        .add_message::<StopAllSounds>();
}

impl Plugin for CreatureSoundPlugin {
    fn build(&self, app: &mut App) {
        register_inputs(app);
        app.add_observer(emitters::stop_destroyed_creature);
        app.add_systems(
            Update,
            cache_model_centres
                .in_set(crate::frame::WorldLiveSet)
                .before(update_sound_emitters),
        )
        .init_resource::<Flights>()
        // The movement sounds' part of each creature's client update (`UpdateMovementSoundState` 0x006AD8F0, CALL
        // at 0x006BD53A in `AIUpdate` 0x006BD4D0), past its throttle, with the movement's position change after it:
        // in the client pass, after the gate and the movement with its root motion, before the look-at.
        .add_systems(
            crate::scripting::world_pass::ClientPass,
            movement_sound_turns
                .after(crate::creature::update_gate::UpdateGateSet)
                .after(crate::creature::root_motion::RootMotionSet)
                .before(crate::creature::lookat::update_look_at),
        )
        .add_systems(
            Update,
            (
                play_vegetation,
                update_sound_emitters,
                release_clip_sounds,
                clip_sounds,
                // A cut's bind stops them in the frame it binds (`bound_to_cut`, after the cutscene mode's enter).
                stop_all_sounds.after(crate::scripting::performer::combat_moves::bound_to_cut),
            )
                .chain()
                // What the creatures' updates of the world pass asked of their emitters, in the frame they asked.
                .after(crate::frame::WorldPassSet)
                .before(crate::frame::ModeUpdateSet),
        )
        // In the frame the scripts launch or land a projectile (carry_out).
        .add_systems(
            Update,
            projectile_sounds
                .after(crate::frame::WorldPassSet)
                .before(crate::frame::ModeUpdateSet),
        );
    }
}
