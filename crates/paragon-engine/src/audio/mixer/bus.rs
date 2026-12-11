//! Reverb send selection and output-bus initialization.

use super::{Clip, Controls, Mixer};
use crate::audio::reverb::{NO_SEND, ReverbPresets};
use crate::audio::soundbank::PcmData;
use bevy::prelude::*;
use paragon_core::audio::reverb_groups::{ReverbGroups, ReverbSend, reverb_dry, reverb_send};
use std::sync::Arc;

/// The reverb instance a voice sends to ([`NO_SEND`] for none), by `ApplyReverbInstance` (0x005C1B40) and
/// `SetEventReverbInstance` (0x005BE6A0): core's [`reverb_send`](paragon_core::audio::reverb_groups::reverb_send) with
/// its dry flag ([`paragon_core::audio::reverb_groups::reverb_dry`]).
/// An event with `audio_cat` in its path keeps its authored sends (0x005C1B40 returns before `SetEventReverbInstance`):
/// the events of that project, `audio_categories.fev`, are the ducks and pauses of the categories and hold no wave to
/// send, so there is nothing to send here.
pub(super) fn send_of(path: &str, preset: &str, music: bool, groups: &ReverbGroups) -> u32 {
    match reverb_send(path, preset, reverb_dry(path, music), groups) {
        ReverbSend::Instance(i) => u32::from(i),
        ReverbSend::Authored | ReverbSend::Dry => NO_SEND,
    }
}

/// The reverb buses: starts their outputs once, reads the presets of `master_reverb.fev` once, and each frame gives
/// every instance the design of the preset its group holds, faded as the exe fades it (reverb.rs, [`paragon_core::audio::reverb::GroupProps`]).
pub(super) fn reverb_buses(
    mixer: Res<Mixer>,
    reverb: Option<Res<crate::audio::ambience::ListenerReverbState>>,
    mut presets: ResMut<ReverbPresets>,
    mut clips: ResMut<Assets<Clip>>,
    mut commands: Commands,
    mut started: Local<(
        bool,
        paragon_core::audio::reverb::GroupProps,
        Option<[paragon_core::audio::reverb::ReverbProps; paragon_core::audio::reverb::INSTANCES]>,
    )>,
) {
    if mixer.off {
        return;
    }
    if !started.0 {
        started.0 = true;
        if let Some(fev) = mixer.bank.project("master_reverb") {
            *presets = ReverbPresets::from_fev(&fev);
            info!("reverb: {} presets", fev.project.reverbs.len());
        } else {
            warn!("reverb: master_reverb.fev not found, every reverb is off");
        }
        for (i, instance) in mixer.buses.instances.iter().enumerate() {
            let clip = Clip {
                pcm: Arc::new(PcmData {
                    samples: Vec::new(),
                    rate: paragon_core::audio::reverb::RATE as u32,
                    channels: 2,
                    markers: Vec::new(),
                }),
                controls: Arc::new(Controls::default()),
                start: 0,
                lead: 0,
                looping: false,
                tap: None,
                bus: Some(instance.clone()),
            };
            commands.spawn((
                Name::new(format!("reverb instance {i}")),
                AudioPlayer::<Clip>(clips.add(clip)),
                PlaybackSettings::ONCE,
            ));
        }
    }
    let Some(reverb) = reverb else { return };
    let props = started.1.step(&reverb.groups, &presets);
    let prev = started.2.as_ref();
    for (i, (instance, p)) in mixer.buses.instances.iter().zip(props).enumerate() {
        if prev.is_none_or(|last| last[i] != p) {
            instance.set_design(paragon_core::audio::reverb::ReverbDesign::of(&p));
        }
    }
    started.2 = Some(props);
}
