use std::sync::Arc;

use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::audio::clip_sounds::clip_name;

/// The animation event ids that make a sound (events.gda; AUDIO.md 8.2).
const SOUND_IDS: [u32; 14] = [1, 3, 4, 5, 6, 7, 9, 10, 14, 17, 18, 19, 20, 28];

/// A sound event of a clip, reached.
#[derive(Message, Clone, Debug)]
pub struct ClipSound {
    pub entity: Entity,
    /// The name of the clip that raised it (the event's +0x18, `PlayAnimationEventSound` 0x006B6290): what the sounds
    /// it keeps are filed under (`KeepClipEventHandle` 0x00A60260).
    pub clip: Arc<str>,
    pub id: u32,
    pub text: String,
    pub weight: f32,
}

/// The names of the clips `add_events` made, by asset, written where a clip is put into the assets
/// (`creature::anim::figure_clip`, and the area's drawing as it reserves a clip's handle): a clip let go is
/// named by its node's clip (the name `SetWeight` 0x00A605E0 gives `ReleaseClipAttachments` 0x00A603C0).
/// Each with the game clip's length in seconds, which `ReleaseClipAttachments` reads (`GetNodeLengthByName`
/// 0x00A5EE50).
#[derive(Resource, Default)]
pub struct ClipNames(std::collections::HashMap<AssetId<AnimationClip>, (Arc<str>, f32)>);

impl ClipNames {
    /// Records the name of the clip `handle` holds, made by [`add_events`] for `file`, and the clip's `length` in
    /// seconds.
    pub fn insert(&mut self, handle: &Handle<AnimationClip>, file: &str, length: f32) {
        self.0.insert(handle.id(), (clip_name(file), length));
    }

    pub(super) fn of(&self, id: AssetId<AnimationClip>) -> Option<(&str, f32)> {
        self.0.get(&id).map(|(name, length)| (name.as_ref(), *length))
    }

    /// Drops entries whose `AnimationClip` asset is no longer loaded.
    pub fn retain_live(&mut self, assets: &Assets<AnimationClip>) {
        self.0.retain(|id, _| assets.contains(*id));
    }
}

/// The animation clip assets with the names of their clips, for a system that makes clips with [`add_events`], and the
/// area's figure clips made so far (`creature::anim::figure_clip`).
#[derive(bevy::ecs::system::SystemParam)]
pub struct NamedClips<'w> {
    pub assets: ResMut<'w, Assets<AnimationClip>>,
    pub names: ResMut<'w, ClipNames>,
    pub cache: ResMut<'w, crate::creature::anim::ClipCache>,
}

/// A clip's events (`<stem>.evt`), in the file's order; none where it has no such file.
fn clip_events(install: &Index, file: &str) -> Vec<paragon_assets::ClipEvent> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| paragon_assets::clip_events(&b).ok())
        .unwrap_or_default()
}

/// A clip's sound events, for a player that sets the clip's time itself: a cutscene's, which drives its clips by
/// `set_seek_time` with no speed, so that Bevy's events, which fire only as the player advances a clip, never come.
/// `EC::Cutscene::Actor::SetAnimationTime` (0x007CE1B0) seeks the node with its events fired (the player's +0x11B), and
/// the seek (`ModelAnimationTree::Seek` 0x00813B00, replaced in the ledger by Bevy's `seek_to`) sweeps the events
/// between the node's previous time and its new one as Bevy's forward sweep does: [`ClipSounds::crossed`].
pub struct ClipSounds {
    /// The clip's name, what the sounds it keeps are filed under ([`ClipSound::clip`]).
    pub name: Arc<str>,
    /// Its sound events by time, earliest first.
    events: Vec<paragon_assets::ClipEvent>,
}

impl ClipSounds {
    /// The sound events of `file`'s `.evt`.
    pub fn read(install: &Index, file: &str) -> Self {
        Self::new(clip_name(file), clip_events(install, file))
    }

    /// The sound events among `events`, in the order of their times.
    pub(crate) fn new(name: Arc<str>, mut events: Vec<paragon_assets::ClipEvent>) -> Self {
        events.retain(|event| SOUND_IDS.contains(&event.id));
        events.sort_by(|a, b| a.time.total_cmp(&b.time));
        Self { name, events }
    }

    /// The events the clip's time passed going from `from` to `to`, both within the clip (`from <= time < to`, as
    /// Bevy's forward sweep takes them); a time that went back has wrapped past the clip's end, and takes those from
    /// `from` on and those before `to` (Bevy's looping sweep).
    pub fn crossed(&self, from: f32, to: f32) -> impl Iterator<Item = &paragon_assets::ClipEvent> {
        let at = |t: f32| self.events.partition_point(|e| (e.time as f32) < t);
        let (first, second) = if to >= from {
            (at(from)..at(to), 0..0)
        } else {
            (at(from)..self.events.len(), 0..at(to))
        };
        self.events[first].iter().chain(&self.events[second])
    }

    /// The message of `event` raised on `entity`'s clip at `weight`.
    pub fn sound(&self, entity: Entity, event: &paragon_assets::ClipEvent, weight: f32) -> ClipSound {
        ClipSound {
            entity,
            clip: self.name.clone(),
            id: event.id,
            text: event.text.clone(),
            weight,
        }
    }
}

/// A clip's events (`<stem>.evt`) put into the Bevy clip: every mark for the game's hand-out (creature/clip_events.rs),
/// and the sound events for their sounds. A sound is a mark like any other, raised only while its clip has weight
/// ([`marks_raised`](crate::creature::anim::sampling::marks_raised): `Entry::FireEvents` 0x00811D10 gives
/// `SweepEvents` `currentWeight > 0`); `PlayAnimationEventSound` (0x006B6290) itself tests no weight.
pub fn add_events(install: &Index, file: &str, clip: &mut AnimationClip) {
    add_sound_events(install, file, clip, true, |id| SOUND_IDS.contains(&id));
}

fn add_sound_events(install: &Index, file: &str, clip: &mut AnimationClip, all_marks: bool, keep: fn(u32) -> bool) {
    let clip_name = clip_name(file);
    let events = clip_events(install, file);
    if all_marks {
        crate::creature::clip_events::add_events(file, &events, clip);
    }
    for e in events.into_iter().filter(|e| keep(e.id)) {
        add_sound_event(clip, &clip_name, e);
    }
}

/// Raises `event` as a [`ClipSound`] of the clip named `clip_name` each time `clip` plays past it with weight.
fn add_sound_event(clip: &mut AnimationClip, clip_name: &Arc<str>, event: paragon_assets::ClipEvent) {
    let (id, text, clip_name) = (event.id, event.text, clip_name.clone());
    clip.add_event_fn(event.time as f32, move |commands, entity, _time, weight| {
        if crate::creature::anim::sampling::marks_raised(weight) {
            commands.write_message(ClipSound {
                entity,
                clip: clip_name.clone(),
                id,
                text: text.clone(),
                weight,
            });
        }
    });
}

/// The clip event a placeable's own sound is (events.gda 27, PlaceableSound: a door's ClosedToOpened).
pub(super) const PLACEABLE_SOUND: u32 = 27;
/// Direct FMOD event path clip event (events.gda 20, Playsound: e.g. bear trap `trap_hinge`, portcullis, ballista).
pub(super) const PLAY_SOUND: u32 = 20;

/// A placeable's clip's events put into the Bevy clip: every gameplay mark for core's hand-out
/// (`creature/clip_events.rs`, e.g. a ballista's `ProjectileLoad` / `ProjectileLaunch` marks), its PlaceableSound
/// events (whose text names a column of placeable_types that its row gives the event of, CCPlaceable's handler
/// 0x0074C360), and direct Playsound (20) clip events. Played at the placeable, attenuated: `ForScript_PlaySound`
/// (0x005BC7F0) gives the instance the position with `Set3DPosition`, and a 3-D event's rolloff is the event's own.
pub fn add_placeable_events(install: &Index, file: &str, clip: &mut AnimationClip) {
    add_sound_events(install, file, clip, true, |id| {
        id == PLACEABLE_SOUND || id == PLAY_SOUND
    });
}
