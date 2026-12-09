use std::hash::{Hash, Hasher};

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::Clip;

use super::clip::{bevy_clip_scaled, rest_for};

/// Compact hash/count fingerprint of a skeleton's rest at the nodes a clip translates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct RestFingerprint {
    hash: u64,
    count: usize,
}

/// Compact fingerprint of a clip's rest and effective animation scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct FitFingerprint {
    rest: RestFingerprint,
    scale: [u32; 3],
}

fn rest_fingerprint(clip: &Clip, rest: &HashMap<String, Vec3>) -> RestFingerprint {
    if clip.additive {
        return RestFingerprint { hash: 0, count: 0 };
    }
    let mut hasher = std::hash::DefaultHasher::new();
    let mut count = 0;
    for channel in clip
        .channels
        .iter()
        .filter(|c| !c.keys.is_empty() && !c.is_rotation && c.what == "translation")
    {
        channel.node.hash(&mut hasher);
        rest_for(rest, &channel.node)
            .to_array()
            .map(f32::to_bits)
            .hash(&mut hasher);
        count += 1;
    }
    RestFingerprint {
        hash: hasher.finish(),
        count,
    }
}

fn fit_fingerprint(clip: &Clip, rest: &HashMap<String, Vec3>, scale: Vec3) -> FitFingerprint {
    let scale = paragon_core::animation::character::clip_translation_scale(scale.to_array(), clip.ignore_scale);
    FitFingerprint {
        rest: rest_fingerprint(clip, rest),
        scale: scale.map(f32::to_bits),
    }
}

/// What of a skeleton's rest makes a clip's Bevy form differ (`bevy_clip` reads the rest only at the nodes the clip
/// translates): equal for two creatures that rest alike where the clip moves them, so that they share the clip made.
#[cfg(test)]
pub fn rest_key(clip: &Clip, rest: &HashMap<String, Vec3>) -> String {
    let RestFingerprint { hash, count } = rest_fingerprint(clip, rest);
    format!("{hash:016x}/{count}")
}

/// [`rest_key`] for a figure whose animation scale is `scale`: the key of the clip as [`bevy_clip_scaled`] makes it,
/// equal for two figures that rest alike where the clip moves them and scale its keys alike (a clip that ignores the
/// scale is made the same whatever the figure's).
#[cfg(test)]
pub fn fit_key(clip: &Clip, rest: &HashMap<String, Vec3>, scale: Vec3) -> String {
    let FitFingerprint {
        rest: RestFingerprint { hash, count },
        scale: [x, y, z],
    } = fit_fingerprint(clip, rest, scale);
    format!("{hash:016x}/{count}/{x:08x}{y:08x}{z:08x}")
}

/// Whether a clip made for a figure carries its file's marks: a creature's rows raise theirs as Bevy's player crosses
/// them (`audio::creature_sound::add_events`, which puts in the game's marks and the sounds'); a cut's clips and the
/// party picker's poses are sought by their own players, which take their marks' times from the file themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Marks {
    Raised,
    Left,
}

/// What makes a clip's Bevy form differ for a figure: its file (in lower case), [`fit_key`] of the figure's rest and
/// animation scale, and whether it carries its marks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClipKey(String, FitFingerprint, Marks);

impl ClipKey {
    /// The key of `file`'s clip `clip` made for a figure resting at `rest` with the animation scale `scale`.
    pub fn new(file: &str, clip: &Clip, rest: &HashMap<String, Vec3>, scale: Vec3, marks: Marks) -> Self {
        Self(file.to_ascii_lowercase(), fit_fingerprint(clip, rest, scale), marks)
    }
}

/// The area's creature clips as Bevy's, each made once for every figure it is made the same for ([`ClipKey`]) and
/// shared by them, whether made as the area is drawn or as a creature fetches a row later: its handle and its length in
/// seconds. Emptied as an area list is loaded (world/level/area_contents.rs), so a clip is kept no longer than a graph
/// holds it.
#[derive(Resource, Default)]
pub struct ClipCache(HashMap<ClipKey, (Handle<AnimationClip>, f32)>);

impl ClipCache {
    /// Every clip let go: the next figure makes its own.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The clip of `key`, of `length` seconds, `make` called to make it where none is made yet.
    pub fn get_or_make(
        &mut self,
        key: ClipKey,
        length: f32,
        make: impl FnOnce() -> Handle<AnimationClip>,
    ) -> (Handle<AnimationClip>, f32) {
        self.0.entry(key).or_insert_with(|| (make(), length)).clone()
    }
}

/// The clip of `file` (read as `clip`) for a figure resting at `rest` with the animation scale `scale`: the one the
/// area made already for such a figure, else made here ([`bevy_clip_scaled`], its marks put in where `marks` says) and
/// put into the assets under its name.
pub fn figure_clip(
    clips: &mut crate::audio::creature_sound::NamedClips,
    install: &paragon_assets::Index,
    file: &str,
    clip: &Clip,
    rest: &HashMap<String, Vec3>,
    scale: Vec3,
    marks: Marks,
) -> Handle<AnimationClip> {
    let crate::audio::creature_sound::NamedClips { assets, names, cache } = clips;
    figure_clip_in(assets, names, cache, install, file, clip, rest, scale, marks)
}

/// [`figure_clip`] over the clips' assets, names and cache held apart from the app's world (a creature's command step
/// holds them across a rule over the whole world: scripting/commands.rs).
pub fn figure_clip_in(
    assets: &mut impl std::ops::DerefMut<Target = Assets<AnimationClip>>,
    names: &mut impl std::ops::DerefMut<Target = crate::audio::creature_sound::ClipNames>,
    cache: &mut impl std::ops::DerefMut<Target = ClipCache>,
    install: &paragon_assets::Index,
    file: &str,
    clip: &Clip,
    rest: &HashMap<String, Vec3>,
    scale: Vec3,
    marks: Marks,
) -> Handle<AnimationClip> {
    let key = ClipKey::new(file, clip, rest, scale, marks);
    let made = cache.get_or_make(key, clip.length, || {
        let mut made = bevy_clip_scaled(clip, rest, scale);
        if marks == Marks::Raised {
            crate::audio::creature_sound::add_events(install, file, &mut made);
        }
        let handle = assets.add(made);
        names.insert(&handle, file, clip.length);
        handle
    });
    made.0
}
