//! A voice's rules in the host's mixer: where it is heard from, what its distance leaves of it, how it fades, where it
//! starts. The exe gives these to FMOD, whose own rolloff and pan are closed; what is cited is the exe's, the rest is
//! the mixer's design and says so.

use paragon_math::math::Vec3;

/// The categories whose voices `sound_settings` row 1 limits, as the exe spells them: `IsAmbientVO` (0x005C32D0) and
/// the manager's recount (0x005BD880) compare an event's category with them by `strcmp` and `operator==`, case and all
/// (`VOambient` 0x00AFEB60, `VOambient_ss` 0x00AFEB44, `CRambient_ss` 0x00AFECF4).
pub const AMBIENT_VO: [&str; 3] = ["VOambient", "VOambient_ss", "CRambient_ss"];

/// The mixer's design: the least distance a rolloff divides by, so a voice at the listener is at its full level.
const NEAREST: f32 = 1e-3;

/// The mixer's design: the distance to the side at which a voice is panned whole, metres; nearer, it comes to the
/// centre.
const PAN_FULL_AT: f32 = 2.0;

/// The mixer's design: how far of the quarter turn between the two sides a voice wholly to one side is panned.
const PAN_WIDTH: f32 = 0.7;

/// Fallback orientation `CContent_FMOD::Set3DOrientation` (0x005BF660) uses when the given forward vector's length
/// falls outside `[0.9999, 1.001]` (zero, non-unit, or non-finite).
pub const DEFAULT_CONE_DIRECTION: Vec3 = Vec3::new(0.0, -1.0, 0.0);

/// Normalizes an emitter's forward axis as `CContent_FMOD::Set3DOrientation` (0x005BF660) does: vectors whose length
/// lies in `[0.9999, 1.001]` are normalized; any other vector (zero, non-unit, or NaN) falls back to `(0, -1, 0)`.
pub fn cone_direction(forward: Vec3) -> Vec3 {
    let len = forward.length();
    if (0.9999..=1.001).contains(&len) {
        forward * (1.0 / len)
    } else {
        DEFAULT_CONE_DIRECTION
    }
}

/// Directional 3D cone settings (`FMOD_EVENT_PROPERTY` 0x14 `ConeInsideAngle`, 0x15 `ConeOutsideAngle`, 0x16
/// `ConeOutsideVolume`), with the emitter's unit forward axis in game space (Z up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    /// Full inner cone angle in degrees (`0..=360`; `360` is omnidirectional).
    pub inside: f32,
    /// Full outer cone angle in degrees (`inside..=360`).
    pub outside: f32,
    /// Linear gain outside the outer cone (`0.0..=1.0`; `1.0` never attenuates).
    pub outside_volume: f32,
    /// Unit forward direction the cone points along (`CContent_FMOD::Set3DOrientation` 0x005BF660).
    pub direction: Vec3,
}

impl Cone {
    /// An omnidirectional cone that never attenuates (FMOD defaults: 360°, 360°, 1.0).
    pub const OMNI: Self = Self {
        inside: 360.0,
        outside: 360.0,
        outside_volume: 1.0,
        direction: DEFAULT_CONE_DIRECTION,
    };

    /// Builds a cone from FMOD cone properties and an emitter forward vector (normalized per 0x005BF660).
    pub fn new(inside: f32, outside: f32, outside_volume: f32, direction: Vec3) -> Self {
        Self {
            inside,
            outside,
            outside_volume,
            direction: cone_direction(direction),
        }
    }
}

impl Default for Cone {
    fn default() -> Self {
        Self::OMNI
    }
}

/// Directional cone attenuation in `[0.0, 1.0]` for a listener offset `to` (`emitter - listener`, as
/// [`listener_offset`] returns).
///
/// Follows FMOD Ex's 3D cone model:
/// - Omnidirectional (`inside >= 360°`), non-attenuating (`outside_volume >= 1.0`), non-finite cone fields, or a
///   listener co-located with the emitter (`|to| <= NEAREST`) answers `1.0`.
/// - Otherwise computes the full angle `2 * acos(dot(normalize(-to), dir))` in degrees:
///   - `angle <= inside`: `1.0`
///   - `angle >= outside`: `outside_volume`
///   - `inside < angle < outside`: linear interpolation from `1.0` at `inside` to `outside_volume` at `outside`.
pub fn cone_gain(cone: &Cone, to: Vec3) -> f32 {
    if !cone.inside.is_finite() || !cone.outside.is_finite() || !cone.outside_volume.is_finite() {
        return 1.0;
    }
    let out_vol = cone.outside_volume.clamp(0.0, 1.0);
    let inside = cone.inside.clamp(0.0, 360.0);
    if out_vol >= 1.0 || inside >= 360.0 {
        return 1.0;
    }
    let d = to.length();
    if d <= NEAREST || !d.is_finite() {
        return 1.0;
    }
    let outside = cone.outside.clamp(inside, 360.0);
    let dir = cone_direction(cone.direction);
    // `to` is emitter - listener, so `-to / d` points from the emitter toward the listener.
    let cos_half = ((-to).dot(dir) / d).clamp(-1.0, 1.0);
    let angle_deg = 2.0 * cos_half.acos().to_degrees();
    if angle_deg <= inside {
        1.0
    } else if angle_deg >= outside {
        out_vol
    } else {
        let t = (angle_deg - inside) / (outside - inside);
        1.0 + t * (out_vol - 1.0)
    }
}

/// The distance a voice's rolloff runs out at: the max distance, widened by the scale for a custom rolloff
/// (`ApplyMaxDistanceScale` 0x005B6AF0 sets the content's property to scale x max and answers whether that took,
/// 0x005B6B13; without a content, 0x005B6AF7, it does nothing).
pub fn rolloff_reach(max: f32, scale: f32, custom_rolloff: bool) -> f32 {
    if custom_rolloff { max * scale } else { max }
}

/// The listener's offset to a sound, as FMOD takes it: the position itself when it is head-relative (the occlusion
/// test's start distance is the position's length then, 0x005B7273).
pub fn listener_offset(at: Vec3, listener: Vec3, relative: bool) -> Vec3 {
    if relative { at } else { at - listener }
}

/// The level a voice's distance gives it: its own curve over the distance (`curve`, asked at the distance over the
/// reach), or FMOD's rolloff (1 within `min`, `min` over the distance beyond); nothing at the reach and past it. The
/// mixer's design.
pub fn rolloff(reach: f32, min: f32, curve: Option<&dyn Fn(f32) -> f32>, d: f32) -> f32 {
    if d >= reach {
        return 0.0;
    }
    match curve {
        Some(curve) => curve(d / reach.max(f32::EPSILON)),
        None if d <= min.max(NEAREST) => 1.0,
        None => min.max(NEAREST) / d,
    }
}

/// A voice's audibility, what `Event::getInfo` answers the occlusion test with (0x005B72F9): its gain before distance,
/// the rolloff at its distance (`level`) and what its occlusion lets through; 0 beyond its reach or fully occluded. The
/// mixer's design: FMOD's own is closed.
pub fn audibility(gain: f32, level: f32, occlusion: f32) -> f32 {
    gain * level * (1.0 - occlusion)
}

/// The left and right gains of a voice `to` from the listener, whose right is `right`: panned by the side it is on,
/// less as it comes near (a voice at the listener is centred), at equal power. The mixer's design.
pub fn pan_gains(to: Vec3, right: Vec3) -> (f32, f32) {
    let flat = Vec3::new(to.x, to.y, 0.0);
    let side = if flat.length() > NEAREST {
        (flat.normalized().dot(right) * (flat.length() / PAN_FULL_AT).min(1.0)).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let angle = (side * PAN_WIDTH + 1.0) * std::f32::consts::FRAC_PI_4;
    (
        angle.cos() * std::f32::consts::SQRT_2,
        angle.sin() * std::f32::consts::SQRT_2,
    )
}

/// A category's gain from the options (`AudioOptions`): silent where its own sounds or all sound are disabled, else its
/// slider's gain ([`crate::mixer::slider_gain`]).
pub fn options_gain(disabled: bool, sound_disabled: bool, volume: f32) -> f32 {
    if disabled || sound_disabled {
        0.0
    } else {
        crate::mixer::slider_gain(volume)
    }
}

/// Whether the ambient VO playing (the instances counted last frame, the manager's +0x58) has reached `sound_settings`
/// row 1's limit; never with no such row.
pub fn ambient_vo_full(limit: Option<usize>, playing: usize) -> bool {
    limit.is_some_and(|limit| playing >= limit)
}

/// `SoundManager::Update`'s recount (0x005BD880) of the ambient VO playing, the manager's +0x58: zeroed before the walk
/// over the instances (0x005BD8EE), then one more for each instance that is playing whose category is one of
/// [`AMBIENT_VO`] (`ADD [EBX + 0x58], EBP` at 0x005BDBC1, EBP holding 1). It counts instances, not what each sounds:
/// `playing` gives, for every voice playing, its category and the instance it is of, and an instance of several voices
/// is counted once. The mixer holds its categories lower-cased, so they are compared in any case here; the game's
/// projects spell these three as the exe does, so the count is the same.
pub fn update_ambient_vo_count<'a, I: Ord>(playing: impl Iterator<Item = (&'a str, I)>) -> usize {
    playing
        .filter(|(category, _)| AMBIENT_VO.iter().any(|a| a.eq_ignore_ascii_case(category)))
        .map(|(_, instance)| instance)
        .collect::<std::collections::BTreeSet<I>>()
        .len()
}

/// Whether an event is refused at its start (`SoundEventInstance::Resolve` 0x005BA530, 0x005BA66C..0x005BA691,
/// silently, before the event is loaded): `CContent_FMOD::IsAmbientVO` (slot +0xAC, 0x005C32D0) says the path is an
/// ambient voice, its path holding `/VO/` past its first character (`Find(L"/VO/", 0) > 0`, so a path that begins with
/// it is not one) and the event of that very path (`category`, none where the path has no event of its own: a voice
/// line played through a template is never refused, `GetEventFromSystem` 0x005C1C20 failing) of the [`AMBIENT_VO`]
/// categories, compared with their case; while those playing have reached row 1's limit (`full`, [`ambient_vo_full`]).
pub fn refuses_ambient_vo(path: &str, category: Option<&str>, full: bool) -> bool {
    path.find("/VO/").is_some_and(|at| at > 0) && category.is_some_and(|c| AMBIENT_VO.contains(&c)) && full
}

/// `SoundEventInstance::SetPlaybackPositionMs` (0x005B6600) on a voice not yet sounding: `secs` into its own timeline
/// uses up the silence before its wave first, then goes into the wave. Answers the lead left and the start.
pub fn seek(lead: f32, start: f32, secs: f32) -> (f32, f32) {
    let into_lead = secs.min(lead);
    (lead - into_lead, start + secs - into_lead)
}

/// How fast a voice's fade moves, a second's share: over the fade asked of it while it loaded (`stop_after`) where
/// there is one, else over its fade-in; at once where the time is 0.
pub fn fade_rate(stop_after: Option<f32>, fade_in: f32) -> f32 {
    match stop_after {
        Some(s) if s > 0.0 => 1.0 / s,
        Some(_) => f32::INFINITY,
        None if fade_in > 0.0 => 1.0 / fade_in,
        None => f32::INFINITY,
    }
}

/// A fade moved toward its target for a frame, never past it.
pub fn fade_step(fade: f32, target: f32, rate: f32, dt: f32) -> f32 {
    if fade < target {
        (fade + rate * dt).min(target)
    } else {
        (fade - rate * dt).max(target)
    }
}

/// How long a voice that is not looped sounds: its wave's time at its speed (`seconds`) less where it started in it
/// (the wave's `start` over the speed), and the silence before it.
pub fn voice_seconds(seconds: f32, start: f32, speed: f32, lead: f32) -> f32 {
    seconds - (start / speed).min(seconds) + lead
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ApplyMaxDistanceScale` 0x005B6AF0 widens a custom rolloff alone; a head-relative position is the offset itself
    /// (0x005B7273).
    #[test]
    fn the_scale_widens_a_custom_rolloff_and_a_relative_position_is_the_offset() {
        let (at, listener) = (Vec3::new(105.0, 0.0, 0.0), Vec3::new(100.0, 0.0, 0.0));
        assert_eq!(rolloff_reach(10.0, 1.8, false), 10.0);
        assert!((rolloff_reach(10.0, 1.8, true) - 18.0).abs() < 1e-5);
        assert_eq!(listener_offset(at, listener, false), Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(listener_offset(at, listener, true), at);
    }

    #[test]
    fn a_voice_is_louder_near_and_silent_beyond_its_distance_and_panned_to_its_side() {
        let gains = |x: f32| {
            let to = Vec3::new(x, 0.0, 0.0);
            let level = rolloff(20.0, 1.0, None, to.length());
            let (l, r) = pan_gains(to, Vec3::new(1.0, 0.0, 0.0));
            (level * l, level * r)
        };
        let ((nl, nr), (fl, fr)) = (gains(2.0), gains(10.0));
        assert!(nr > fr && nr > nl);
        assert!(fl < nl);
        assert_eq!(gains(25.0).0, 0.0);
    }

    #[test]
    fn a_curve_is_asked_at_the_distance_over_the_reach_and_ends_at_it() {
        let curve = |x: f32| 1.0 - x;
        assert_eq!(rolloff(10.0, 1.0, Some(&curve), 5.0), 0.5);
        assert_eq!(rolloff(10.0, 1.0, Some(&curve), 10.0), 0.0);
        assert_eq!(rolloff(10.0, 4.0, None, 2.0), 1.0, "within the nearest distance");
        assert_eq!(rolloff(10.0, 4.0, None, 8.0), 0.5);
    }

    #[test]
    fn a_voice_at_the_listener_is_centred_and_occlusion_takes_its_share() {
        let (l, r) = pan_gains(Vec3::new(0.0, 0.0, 3.0), Vec3::new(1.0, 0.0, 0.0));
        assert!((l - r).abs() < 1e-6);
        assert_eq!(audibility(0.5, 0.5, 0.0), 0.25);
        assert_eq!(audibility(0.5, 0.5, 1.0), 0.0);
    }

    /// While the ambient VO playing has reached its limit, the resolver shall refuse an event whose path holds `/VO/`
    /// past its first character and whose own event's category is exactly `VOambient`, `VOambient_ss` or
    /// `CRambient_ss`, and no other; a line with no event of its own (played through a template) is never refused. [the
    /// resolver 0x005BA66C; IsAmbientVO 0x005C32D0: `Find(L"/VO/", 0) > 0`, `GetEventFromSystem` 0x005C1C20 on the
    /// path, `strcmp`]
    #[test]
    fn ambient_vo_is_refused_at_the_limit_and_only_a_voice_event_of_its_categories() {
        assert!(!ambient_vo_full(None, 9), "no row, no limit");
        assert!(!ambient_vo_full(Some(3), 2));
        assert!(ambient_vo_full(Some(3), 3));
        assert!(refuses_ambient_vo("a/VO/1_m", Some("VOambient"), true));
        assert!(!refuses_ambient_vo("a/VO/1_m", Some("VOambient"), false));
        assert!(
            !refuses_ambient_vo("a/sfx/1", Some("VOambient"), true),
            "not a voice event"
        );
        assert!(
            !refuses_ambient_vo("/VO/1_m", Some("VOambient"), true),
            "the path begins with it"
        );
        assert!(
            !refuses_ambient_vo("a/VO/1_m", Some("voambient"), true),
            "the category's case is compared"
        );
        assert!(
            !refuses_ambient_vo("a/VO/1_m", Some("VOconversation"), true),
            "not an ambient category"
        );
        assert!(
            !refuses_ambient_vo("a/VO/1_m", None, true),
            "a template's line: the path has no event of its own"
        );
    }

    /// `SoundManager::Update` 0x005BD8EE..0x005BDBC1: the count starts from 0 each call and takes one for each playing
    /// instance of the three categories, however many sounds the instance plays; another category adds nothing.
    #[test]
    fn update_0x005bd880_counts_each_playing_ambient_vo_instance_once() {
        assert_eq!(
            update_ambient_vo_count(std::iter::empty::<(&str, u64)>()),
            0,
            "0x005BD8EE"
        );
        let playing = [
            (AMBIENT_VO[0], 1u64),
            (AMBIENT_VO[0], 1),
            (AMBIENT_VO[1], 2),
            (AMBIENT_VO[2], 3),
            ("voconversation", 4),
            ("vfx", 5),
            ("voambient", 6),
        ];
        assert_eq!(
            update_ambient_vo_count(playing.into_iter()),
            4,
            "the instance of two sounds is one; the mixer's lower-cased category is the project's"
        );
        assert_eq!(
            update_ambient_vo_count([("voambient_ss_x", 1u64), ("ambient", 2)].into_iter()),
            0,
            "0x005BDB94..0x005BDBB8: the whole name is compared"
        );
        assert_eq!(
            update_ambient_vo_count([(AMBIENT_VO[2], 7u64), (AMBIENT_VO[2], 8)].into_iter()),
            2,
            "two instances of one category are two"
        );
    }

    /// `SetPlaybackPositionMs` 0x005B6600: the silence first, then the wave.
    #[test]
    fn a_seek_uses_up_the_lead_before_it_goes_into_the_wave() {
        assert_eq!(seek(2.0, 1.0, 0.5), (1.5, 1.0));
        assert_eq!(seek(2.0, 1.0, 3.0), (0.0, 2.0));
    }

    #[test]
    fn a_disabled_category_is_silent_whatever_its_slider() {
        assert_eq!(options_gain(true, false, 1.0), 0.0);
        assert_eq!(options_gain(false, true, 1.0), 0.0);
        assert_eq!(options_gain(false, false, 1.0), crate::mixer::slider_gain(1.0));
    }

    #[test]
    fn a_fade_moves_to_its_target_and_not_past_it() {
        assert_eq!(fade_rate(None, 0.0), f32::INFINITY);
        assert_eq!(fade_rate(None, 0.5), 2.0);
        assert_eq!(fade_rate(Some(0.25), 0.5), 4.0, "a stop asked while loading wins");
        assert_eq!(fade_rate(Some(0.0), 0.5), f32::INFINITY);
        assert_eq!(fade_step(0.0, 1.0, 2.0, 0.25), 0.5);
        assert_eq!(fade_step(0.9, 1.0, 2.0, 0.25), 1.0);
        assert_eq!(fade_step(0.2, 0.0, 2.0, 0.25), 0.0);
        assert_eq!(voice_seconds(4.0, 2.0, 2.0, 0.5), 3.5);
        assert_eq!(voice_seconds(4.0, 20.0, 2.0, 0.0), 0.0);
    }

    /// `CContent_FMOD::Set3DOrientation` (0x005BF660): unit vectors in `[0.9999, 1.001]` are normalized; zero,
    /// non-unit, or NaN vectors fall back to `(0, -1, 0)`.
    #[test]
    fn cone_direction_normalizes_unit_vectors_and_falls_back_otherwise() {
        let unit = cone_direction(Vec3::new(0.0, 1.0005, 0.0));
        assert!((unit - Vec3::new(0.0, 1.0, 0.0)).length() < 1e-6);
        assert_eq!(cone_direction(Vec3::ZERO), DEFAULT_CONE_DIRECTION);
        assert_eq!(cone_direction(Vec3::new(0.0, 2.0, 0.0)), DEFAULT_CONE_DIRECTION);
        assert_eq!(cone_direction(Vec3::new(f32::NAN, 0.0, 0.0)), DEFAULT_CONE_DIRECTION);
    }

    /// FMOD 3D cone attenuation: full gain inside `inside`, linear ramp across `inside..outside`, constant
    /// `outside_volume` beyond `outside`, and `1.0` for omnidirectional / non-attenuating / co-located emitters.
    #[test]
    fn cone_gain_attenuates_across_inside_transition_outside_and_omni() {
        let cone = Cone::new(60.0, 120.0, 0.2, Vec3::new(0.0, 1.0, 0.0));
        let at_half_angle = |deg: f32| {
            let rad = deg.to_radians();
            // Listener at angle `deg` from +Y, so offset `to = emitter - listener` is `-dir`.
            let from_emitter = Vec3::new(rad.sin() * 5.0, rad.cos() * 5.0, 0.0);
            cone_gain(&cone, -from_emitter)
        };
        assert_eq!(at_half_angle(0.0), 1.0, "directly on axis");
        assert!(
            (at_half_angle(30.0) - 1.0).abs() < 1e-5,
            "inner cone boundary (full 60 deg)"
        );
        assert!(
            (at_half_angle(45.0) - 0.6).abs() < 1e-5,
            "transition midpoint (full 90 deg)"
        );
        assert!(
            (at_half_angle(60.0) - 0.2).abs() < 1e-5,
            "outer cone boundary (full 120 deg)"
        );
        assert_eq!(at_half_angle(180.0), 0.2, "directly behind emitter");
        assert_eq!(cone_gain(&cone, Vec3::ZERO), 1.0, "co-located listener");

        let omni = Cone::new(360.0, 360.0, 0.0, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(cone_gain(&omni, Vec3::new(0.0, 5.0, 0.0)), 1.0, "360 deg cone");

        let no_atten = Cone::new(30.0, 60.0, 1.0, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(
            cone_gain(&no_atten, Vec3::new(0.0, 5.0, 0.0)),
            1.0,
            "outside_volume 1.0 (pannable)"
        );

        let sharp = Cone::new(60.0, 30.0, 0.25, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(cone_gain(&sharp, Vec3::new(0.0, -5.0, 0.0)), 1.0);
        assert_eq!(cone_gain(&sharp, Vec3::new(0.0, 5.0, 0.0)), 0.25);

        let nan_cone = Cone {
            inside: f32::NAN,
            ..cone
        };
        assert_eq!(cone_gain(&nan_cone, Vec3::new(0.0, 5.0, 0.0)), 1.0);
    }
}
