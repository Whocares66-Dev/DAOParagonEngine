use bevy::prelude::*;
use paragon_assets::cache::LruCache;
use paragon_assets::{Gad, Index};
use paragon_core::ai::movement::root_motion::{Clip, GobClip};
use paragon_core::math::Vec3 as CoreVec3;
use std::borrow::Cow;
use std::sync::{Arc, Mutex};

/// A clip's root motion as the controller needs it before the clip plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GadTotals {
    /// Seconds.
    pub length: f32,
    /// The length of its end gob translation, metres.
    pub travel: f32,
    /// Its end turn, degrees (toward -x positive, as Quaternion::Yaw).
    pub end_yaw: f32,
}

/// Maximum `.gad` root-motion files retained across area transitions.
const MAX_GADS: usize = 512;

struct GadCache(Mutex<LruCache<String, Option<Arc<Gad>>>>);

impl Default for GadCache {
    fn default() -> Self {
        Self(Mutex::new(LruCache::with_max_entries(
            paragon_assets::cache::ram_scaled_entries(MAX_GADS),
        )))
    }
}

/// A clip's `.gad` of the install (`<clip>.gad` beside `<clip>.ani`), cached per install in a bounded LRU; none for a
/// clip without one.
pub fn gad(install: &Index, clip_file: &str) -> Option<Arc<Gad>> {
    let stem = clip_file.strip_suffix(".ani").unwrap_or(clip_file);
    let stem = if stem.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(stem.to_ascii_lowercase())
    } else {
        Cow::Borrowed(stem)
    };
    let gads = install.kept(GadCache::default);
    if let Some(gad) = gads.0.lock().ok().and_then(|mut map| map.get(stem.as_ref()).cloned()) {
        return gad;
    }
    let file = format!("{stem}.gad");
    let gad = install
        .read(&file)
        .ok()
        .and_then(|bytes| Gad::parse(&bytes).map_err(|e| warn!("{file}: {e}")).ok().map(Arc::new));
    if let Ok(mut map) = gads.0.lock() {
        map.insert(stem.into_owned(), gad.clone(), 0);
    }
    gad
}

/// A clip's totals (the summary DAOLib's `SummaryOf` gives), where it moves the creature at all.
pub fn totals(install: &Index, clip_file: &str) -> Option<GadTotals> {
    let gad = gad(install, clip_file).filter(|g| g.has_gob_anim())?;
    Some(GadTotals {
        length: gad.length(),
        travel: Vec3::from_array(gad.travel()).length(),
        end_yaw: gad.yaw_degrees(),
    })
}

/// Part of `MovementController::StopClipTravelLeft` (0x00A636B0) (the clip's translations) for a creature: the travel
/// its transition clip has left, 0 where the controller has no anim controller, its `speed` (+0xE0) is not above 0 or
/// there is no clip (the rule is `paragon_core::ai::movement::stop_clip_travel_left`). `clip` is the clip's `.gad` (see
/// [`gad`]) and `playhead` its time in seconds: 0 for the clip the anim controller names by id (the stop chosen,
/// `GetTransitionClipId` 0x00A69BA0), the held clip's own time when the controller is stopping (state 3, `AnimBase`
/// +0xBC ms of the clip at +0xC0), none (`clip` None) otherwise. A `.gad` with no gob track gives 0.
pub fn stop_clip_travel_left(has_anim: bool, speed: f32, clip: Option<(&Gad, f32)>) -> f32 {
    paragon_core::ai::movement::stop_clip_travel_left(
        has_anim,
        speed,
        clip.map(|(gad, playhead)| {
            (
                CoreVec3::from_array(gad.travel()),
                gad.position_at(playhead).map(CoreVec3::from_array),
            )
        }),
    )
}

/// A clip's `.gad` as core's root motion reads it ([`GobClip`]): its length and its root's gob translation and
/// rotation.
#[derive(Clone)]
pub struct GadClip(pub Arc<Gad>);

impl GobClip for GadClip {
    fn length(&self) -> f32 {
        self.0.length()
    }

    fn translation_at(&self, seconds: f32) -> Option<CoreVec3> {
        self.0.position_at(seconds).map(CoreVec3::from_array)
    }

    fn rotation_at(&self, seconds: f32) -> Option<paragon_core::math::Quat> {
        self.0.orientation_at(seconds).map(paragon_core::math::Quat::from_array)
    }
}

/// A clip's `.gad` as a creature's record holds it.
pub fn record_clip(gad: Arc<Gad>) -> Clip {
    Clip(Arc::new(GadClip(gad)))
}
