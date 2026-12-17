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

/// The mixer's design: the distance at which a spatial voice reaches full stereo pan width, metres; nearer, a
/// smoothstep ramp narrows it toward the centre so voices near the listener's head do not snap across ears.
const PAN_FULL_AT: f32 = 2.0;

/// The mixer's design: how far of the quarter turn between the two sides a voice wholly to one side is panned.
const PAN_WIDTH: f32 = 0.7;

/// Open (near-unoccluded) dry low-pass cutoff in Hz (INFERRED: FMOD Ex's closed software occlusion LPF curve).
pub const OCCLUSION_LPF_OPEN_HZ: f32 = 20_000.0;

/// Fully occluded (`occlusion == 1.0`) dry low-pass cutoff in Hz.
pub const OCCLUSION_LPF_CLOSED_HZ: f32 = 600.0;

/// 3D listener-to-source distance (metres) where gentle high-frequency air absorption begins.
pub const AIR_ABSORPTION_START_M: f32 = 12.0;

/// 3D listener-to-source distance (metres) where air absorption reaches its full high-frequency rolloff.
pub const AIR_ABSORPTION_END_M: f32 = 60.0;

/// Air-absorption low-pass cutoff at [`AIR_ABSORPTION_END_M`] and beyond, in Hz.
pub const AIR_ABSORPTION_FAR_HZ: f32 = 3_500.0;

/// Amplitude knee below which [`soft_limit`] is bit-exact identity.
pub const SOFT_LIMIT_KNEE: f32 = 0.85;

/// Asymptotic ceiling of [`soft_limit`], keeping peaks strictly below unity.
const SOFT_LIMIT_CEIL: f32 = 0.999;

/// Fallback orientation `CContent_FMOD::Set3DOrientation` (0x005BF660) uses when the given forward vector's length
/// is above 1.001 or below 0.9999 (zero, non-unit, or infinite).
pub const DEFAULT_CONE_DIRECTION: Vec3 = Vec3::new(0.0, -1.0, 0.0);

/// Normalizes an emitter's forward axis as `CContent_FMOD::Set3DOrientation` (0x005BF660) does: a vector whose length
/// is above 1.001 or below 0.9999 falls back to `(0, -1, 0)`; any other, a NaN included (both
/// compares false), is made unit by `Vector3::Normalized` (0x00451A30), which leaves a NaN all NaNs.
pub fn cone_direction(forward: Vec3) -> Vec3 {
    let len = forward.length();
    if len > 1.001 || len < 0.9999 {
        DEFAULT_CONE_DIRECTION
    } else {
        forward.normalized()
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
/// - Omnidirectional (`inside >= 360°`), non-attenuating (`outside_volume >= 1.0`), non-finite cone fields or axis, or
///   a listener co-located with the emitter (`|to| <= NEAREST`) answers `1.0`.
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
    let angle_deg = 2.0 * (f64::from(cos_half).acos() as f32).to_degrees();
    // A NaN axis (`Set3DOrientation` keeps a NaN forward as NaNs) makes no angle: unattenuated, as a NaN cone field is.
    if angle_deg.is_nan() || angle_deg <= inside {
        1.0
    } else if angle_deg >= outside {
        out_vol
    } else {
        let t = (angle_deg - inside) / (outside - inside);
        1.0 + t * (out_vol - 1.0)
    }
}

/// The distance at which the curve ends or inverse attenuation levels off. `ApplyMaxDistanceScale` (0x005B6AF0)
/// calls `SetCustomRolloffMaxDistance` (0x005C0790), which only scales events with FMOD_3D_CUSTOMROLLOFF.
pub fn rolloff_reach(max: f32, scale: f32, custom_rolloff: bool) -> f32 {
    if custom_rolloff { max * scale } else { max }
}

/// The listener's offset to a sound, as FMOD takes it: the position itself when it is head-relative (the occlusion
/// test's start distance is the position's length then, 0x005B7273).
pub fn listener_offset(at: Vec3, listener: Vec3, relative: bool) -> Vec3 {
    if relative { at } else { at - listener }
}

/// Custom events end at their reach, even if a layer has no envelope. Inverse rolloff holds its final level.
pub fn rolloff(reach: f32, min: f32, custom: bool, curve: Option<&dyn Fn(f32) -> f32>, d: f32) -> f32 {
    if (custom || curve.is_some()) && d >= reach {
        return 0.0;
    }
    if let Some(curve) = curve {
        return curve(d / reach.max(f32::EPSILON));
    }
    let min = min.max(NEAREST);
    min / d.min(reach).max(min)
}

/// A voice's audibility, what `Event::getInfo` answers the occlusion test with (0x005B72F9): its gain before distance,
/// the rolloff at its distance (`level`) and what its occlusion lets through; 0 beyond a custom curve or fully occluded. The
/// mixer's design: FMOD's own is closed.
pub fn audibility(gain: f32, level: f32, occlusion: f32) -> f32 {
    gain * level * (1.0 - occlusion)
}

/// The left and right gains of a voice `to` from the listener, whose right is `right`: equal-power cosine/sine
/// panning preserving constant stereo power (`l^2 + r^2 == 2.0`, centred at `(1.0, 1.0)`), using full 3D direction
/// and a smooth close-range spread ramp so voices near or overhead glide smoothly across the centre. The mixer's design
/// (INFERRED).
pub fn pan_gains(to: Vec3, right: Vec3) -> (f32, f32) {
    let d = to.length();
    let right_len = right.length();
    let side = if d.is_finite() && d > NEAREST && right_len.is_finite() && right_len > NEAREST {
        let t = (d / PAN_FULL_AT).clamp(0.0, 1.0);
        let spread = t * t * (3.0 - 2.0 * t);
        let lateral = (to.dot(right) / (d * right_len)).clamp(-1.0, 1.0);
        (lateral * spread).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let angle = (side * PAN_WIDTH + 1.0) * std::f32::consts::FRAC_PI_4;
    let (sin, cos) = f64::from(angle).sin_cos();
    (
        cos as f32 * std::f32::consts::SQRT_2,
        sin as f32 * std::f32::consts::SQRT_2,
    )
}

/// The output's speaker layouts: FMOD's stereo, 5.1 and 7.1 speaker modes, as [`speaker_mode`] chooses them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeakerMode {
    #[default]
    Stereo,
    Surround51,
    Surround71,
}

/// The most channels a layout has.
pub const MAX_SPEAKERS: usize = 8;

impl SpeakerMode {
    /// Measured at FMOD Ex 4.24.24's master output by varying the eight FEV speaker levels
    /// independently. Surround uses each available speaker. Stereo adds half the centre
    /// power and a quarter of the corresponding rear's power to each front channel.
    pub fn event_gains(self, mut levels: [f32; MAX_SPEAKERS]) -> [f32; MAX_SPEAKERS] {
        match self {
            Self::Stereo => {
                let [l, r, c, _, back_l, back_r, _, _] = levels;
                let centre = 0.5 * c * c;
                let side = |front: f32, rear: f32| (front * front + centre + 0.25 * rear * rear).sqrt();
                [side(l, back_l), side(r, back_r), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
            }
            Self::Surround51 => {
                levels[6..].fill(0.0);
                levels
            }
            Self::Surround71 => levels,
        }
    }

    /// The layout's speakers in the device's channel order (WAVEFORMATEXTENSIBLE's, which cpal and Core Audio follow:
    /// front left, front right, centre, LFE, then the back or surround pair, then 7.1's side pair): each one's azimuth
    /// in degrees, right positive, at ITU-R BS.775's places; none for the LFE, which no 3-D sound feeds.
    fn speakers(self) -> &'static [Option<f32>] {
        const FRONT: [Option<f32>; 4] = [Some(-30.0), Some(30.0), Some(0.0), None];
        match self {
            Self::Stereo => &[Some(-90.0), Some(90.0)],
            Self::Surround51 => &[FRONT[0], FRONT[1], FRONT[2], FRONT[3], Some(-110.0), Some(110.0)],
            Self::Surround71 => &[
                FRONT[0],
                FRONT[1],
                FRONT[2],
                FRONT[3],
                Some(-150.0),
                Some(150.0),
                Some(-90.0),
                Some(90.0),
            ],
        }
    }

    /// The channels the layout's output has.
    pub fn channels(self) -> usize {
        self.speakers().len()
    }

    /// What a channel of the layout plays of a stereo source's `pair`: a left speaker its left, a right one its right,
    /// the centre and the LFE the mean.
    pub fn source(self, channel: usize, pair: [f32; 2]) -> f32 {
        match self.speakers().get(channel).copied().flatten() {
            Some(a) if a < 0.0 => pair[0],
            Some(a) if a > 0.0 => pair[1],
            _ => (pair[0] + pair[1]) * 0.5,
        }
    }
}

/// `CContentRenderer_FMOD::Init` (0x005C54B0)'s speaker mode: the driver's (`getDriverCaps`, here the device's channel
/// count), stereo where the options' `UseStereoSound` forces it (0x005C5618, `SoundManager::Initialize`'s
/// `forceStereo`), and 7.1 set to 5.1 where `sound_settings` row 20 asks (0x005C5636; the install's is 1). The rest of
/// Init is FMOD's own set-up (software format, buffers, codecs, the file system), which the host's output does not
/// need; its reverb groups are [`crate::reverb_groups`]'s and its `LoadAudioCategories` the ducking's load.
pub fn speaker_mode(device_channels: u16, force_stereo: bool, limit_to_51: bool) -> SpeakerMode {
    match device_channels {
        _ if force_stereo => SpeakerMode::Stereo,
        8.. if !limit_to_51 => SpeakerMode::Surround71,
        6.. => SpeakerMode::Surround51,
        _ => SpeakerMode::Stereo,
    }
}

/// The gains of a voice `to` from the listener over `mode`'s speakers, in its channel order, the listener's right being
/// `right` (game space, Z up). Stereo uses [`pan_gains`]. Surround crossfades between adjacent speakers at
/// constant power 2. Near the head or overhead the sound spreads evenly. The LFE stays silent.
pub fn speaker_gains(mode: SpeakerMode, to: Vec3, right: Vec3) -> [f32; MAX_SPEAKERS] {
    let mut out = [0.0; MAX_SPEAKERS];
    if mode == SpeakerMode::Stereo {
        (out[0], out[1]) = pan_gains(to, right);
        return out;
    }
    let speakers = mode.speakers();
    let ring = speakers.iter().flatten().count() as f32;
    let (d, right_len) = (to.length(), right.length());
    let valid = d.is_finite() && d > NEAREST && right_len.is_finite() && right_len > NEAREST;
    let (x, y) = if valid {
        (to.dot(right) / right_len, to.dot(Vec3::Z.cross(right)) / right_len)
    } else {
        (0.0, 1.0)
    };
    let t = if valid { (d / PAN_FULL_AT).clamp(0.0, 1.0) } else { 0.0 };
    let spread = t * t * (3.0 - 2.0 * t) * (x.hypot(y) / d.max(NEAREST)).min(1.0);
    let azimuth = (f64::from(x).atan2(f64::from(y)) as f32).to_degrees();
    // The speakers either side of the azimuth: the nearest at or before it and the nearest after it, round the ring.
    let past = |a: f32| (azimuth - a).rem_euclid(360.0);
    let nearest = |key: &dyn Fn(f32) -> f32| {
        (0..speakers.len())
            .filter_map(|k| speakers[k].map(|a| (k, key(a))))
            .min_by(|p, q| p.1.total_cmp(&q.1))
            .unwrap_or((0, 0.0))
    };
    let (before, behind) = nearest(&past);
    let (after, ahead) = nearest(&|a| (a - azimuth).rem_euclid(360.0));
    // Each arc must reach its endpoint before the speaker pair changes. Applying stereo width here
    // left a gain of 0.33 on the outgoing speaker, which jumped to the opposite side at the centre.
    let share = if before == after {
        0.0
    } else {
        behind / (behind + ahead)
    };
    let angle = share * std::f32::consts::FRAC_PI_2;
    let mut power = [0.0; MAX_SPEAKERS];
    let (sin, cos) = f64::from(angle).sin_cos();
    power[before] += 2.0 * (cos as f32).powi(2);
    power[after] += 2.0 * (sin as f32).powi(2);
    for (k, gain) in out.iter_mut().enumerate().take(speakers.len()) {
        if speakers[k].is_some() {
            *gain = (spread * power[k] + (1.0 - spread) * 2.0 / ring).sqrt();
        }
    }
    out
}

/// Maps direct occlusion in `[0, 1]` to a dry-only low-pass cutoff in Hz (`0.0` when bypassed at `<= 0.0`), sweeping
/// exponentially from [`OCCLUSION_LPF_OPEN_HZ`] down to [`OCCLUSION_LPF_CLOSED_HZ`]. The mixer's design (INFERRED).
pub fn occlusion_lowpass_hz(occlusion: f32) -> f32 {
    if !occlusion.is_finite() || occlusion <= 0.0 {
        return 0.0;
    }
    let o = occlusion.clamp(0.0, 1.0);
    OCCLUSION_LPF_OPEN_HZ * f64::from(OCCLUSION_LPF_CLOSED_HZ / OCCLUSION_LPF_OPEN_HZ).powf(f64::from(o)) as f32
}

/// Maps 3D listener-to-source distance (metres) to a gentle air-absorption low-pass cutoff in Hz (`0.0` within
/// [`AIR_ABSORPTION_START_M`]), sweeping exponentially from [`OCCLUSION_LPF_OPEN_HZ`] down to
/// [`AIR_ABSORPTION_FAR_HZ`] at [`AIR_ABSORPTION_END_M`] and beyond. Improvement over the exe: vanilla's init flags
/// (0x88, `CContentRenderer_FMOD::Init` 0x005C54B0) leave FMOD's distance filtering (`FMOD_INIT_DISTANCE_FILTERING`,
/// 0x200) off, so its far sounds keep their highs; Paragon muffles them (A77, kept by the user's decision). Pinned by
/// `dry_lowpass_combines_occlusion_and_distance_air_absorption`.
pub fn air_absorption_lowpass_hz(distance: f32) -> f32 {
    if !distance.is_finite() || distance <= AIR_ABSORPTION_START_M {
        return 0.0;
    }
    let t = ((distance - AIR_ABSORPTION_START_M) / (AIR_ABSORPTION_END_M - AIR_ABSORPTION_START_M)).clamp(0.0, 1.0);
    OCCLUSION_LPF_OPEN_HZ * f64::from(AIR_ABSORPTION_FAR_HZ / OCCLUSION_LPF_OPEN_HZ).powf(f64::from(t)) as f32
}

/// Combined dry-only low-pass cutoff in Hz from direct occlusion and 3D distance air absorption (`0.0` when neither is
/// active, otherwise the lower of the active cutoffs).
pub fn dry_lowpass_hz(occlusion: f32, distance: f32) -> f32 {
    let occ = occlusion_lowpass_hz(occlusion);
    let air = air_absorption_lowpass_hz(distance);
    match (occ > 0.0, air > 0.0) {
        (true, true) => occ.min(air),
        (true, false) => occ,
        (false, true) => air,
        (false, false) => 0.0,
    }
}

/// Gentle C1-continuous soft limiter: exact identity for `|x| <= SOFT_LIMIT_KNEE` (`0.85`), smoothly compressing
/// louder peaks via hyperbolic tangent so output stays strictly in `(-1.0, 1.0)`. Non-finite inputs return `0.0`.
#[inline]
pub fn soft_limit(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let a = x.abs();
    if a <= SOFT_LIMIT_KNEE {
        x
    } else {
        let headroom = SOFT_LIMIT_CEIL - SOFT_LIMIT_KNEE;
        x.signum() * (SOFT_LIMIT_KNEE + headroom * ((a - SOFT_LIMIT_KNEE) / headroom).tanh())
    }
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
/// `playing` supplies active voices in instance ID order. The mixer reserves each event's layers together
/// and walks the ordered voice map, so the previous ID suffices even when some layers are dormant.
pub fn update_ambient_vo_count<'a, I: Ord>(playing: impl Iterator<Item = (&'a str, I)>) -> usize {
    let mut previous = None;
    let mut count = 0;
    for (category, instance) in playing {
        debug_assert!(previous.as_ref().is_none_or(|id| id <= &instance));
        if previous.as_ref() != Some(&instance) && AMBIENT_VO.iter().any(|a| a.eq_ignore_ascii_case(category)) {
            count += 1;
            previous = Some(instance);
        }
    }
    count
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Output ratios from FMOD `System_GetWaveData`, speaker mode 2, against full left and right.
    #[test]
    fn stereo_output_folds_the_authored_speakers_by_power() {
        for (speakers, expected) in [
            ([1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], [1.0, 1.0]),
            ([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0], [0.0, 0.0]),
            ([1.0; 8], [1.322_876; 2]),
            ([0.4, 0.8, 0.9, 1.0, 0.2, 0.6, 0.5, 0.9], [0.758_288, 1.065_364]),
        ] {
            for (got, want) in SpeakerMode::Stereo.event_gains(speakers).into_iter().zip(expected) {
                assert!((got - want).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn surround_preserves_the_authored_speaker_levels_including_lfe() {
        let levels = [0.75, 0.2, 0.0, 0.3, 0.8, 0.4, 0.6, 0.2];
        assert_eq!(
            SpeakerMode::Surround51.event_gains(levels),
            [0.75, 0.2, 0.0, 0.3, 0.8, 0.4, 0.0, 0.0]
        );
        assert_eq!(SpeakerMode::Surround71.event_gains(levels), levels);
    }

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
            let level = rolloff(20.0, 1.0, true, None, to.length());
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
        assert_eq!(rolloff(10.0, 1.0, true, Some(&curve), 5.0), 0.5);
        assert_eq!(rolloff(10.0, 1.0, true, Some(&curve), 10.0), 0.0);
        assert_eq!(rolloff(10.0, 4.0, false, None, 2.0), 1.0, "within the nearest distance");
        assert_eq!(rolloff(10.0, 4.0, false, None, 8.0), 0.5);
        assert_eq!(rolloff(10.0, 4.0, false, None, 30.0), 0.4);
        assert_eq!(rolloff(10.0, 4.0, false, None, 10.0), 0.4);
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
        // IsAmbientVO 0x005C32D0 compares the three names exactly.
        for category in ["VOambient", "VOambient_ss", "CRambient_ss"] {
            assert!(refuses_ambient_vo("a/VO/1_m", Some(category), true));
        }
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
        assert_eq!(options_gain(true, false, 10.0), 0.0);
        assert_eq!(options_gain(true, false, 5.0), 0.0);
        assert_eq!(options_gain(false, false, 0.01), 0.0);
        assert_eq!(options_gain(false, false, 1.0), 0.044_668_358);
        assert_eq!(options_gain(false, false, 5.0), 0.177_827_94);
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
    }

    /// `CContent_FMOD::Set3DOrientation` (0x005BF660): unit vectors in `[0.9999, 1.001]` are normalized; zero or
    /// non-unit vectors fall back to `(0, -1, 0)`.
    #[test]
    fn cone_direction_normalizes_unit_vectors_and_falls_back_otherwise() {
        let unit = cone_direction(Vec3::new(0.0, 1.0005, 0.0));
        assert!((unit - Vec3::new(0.0, 1.0, 0.0)).length() < 1e-6);
        for input in [Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0)] {
            assert_eq!(cone_direction(input), Vec3::new(0.0, -1.0, 0.0));
        }
    }

    // Set3DOrientation 0x005BF660 tests len > 1.001 || len < 0.9999. Both fail for NaN.
    // Vector3::Normalized 0x00451A30 then multiplies all components by the NaN inverse length.
    #[test]
    fn unordered_cone_direction_propagates_nan() {
        let axis = cone_direction(Vec3::new(f32::NAN, 0.0, 0.0));
        assert!(axis.x.is_nan() && axis.y.is_nan() && axis.z.is_nan());
    }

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

    #[test]
    fn equal_power_panning_conserves_stereo_energy_and_narrows_near_the_head() {
        let right = Vec3::new(1.0, 0.0, 0.0);
        // Across all azimuths, distances, and elevations, stereo power l^2 + r^2 stays constant at 2.0.
        for deg in (-180..=180).step_by(15) {
            let rad = (deg as f32).to_radians();
            for dist in [0.0, 0.25, 0.5, 1.0, 2.0, 10.0] {
                for z in [0.0, 1.5, 5.0] {
                    let to = Vec3::new(rad.sin() * dist, rad.cos() * dist, z);
                    let (l, r) = pan_gains(to, right);
                    assert!(l.is_finite() && r.is_finite());
                    assert!(
                        (l * l + r * r - 2.0).abs() < 1e-5,
                        "power drifted at deg={deg} dist={dist} z={z}: l={l}, r={r}"
                    );
                }
            }
        }
        // Close-range spread: within 0.5 m of the listener's head, pan narrows gently toward centre.
        let (l_near, r_near) = pan_gains(Vec3::new(0.4, 0.0, 0.0), right);
        let (l_mid, r_mid) = pan_gains(Vec3::new(1.0, 0.0, 0.0), right);
        let (l_far, r_far) = pan_gains(Vec3::new(2.5, 0.0, 0.0), right);
        assert!(
            (r_near - l_near) < 0.25,
            "narrow pan within 0.5 m: ({l_near}, {r_near})"
        );
        assert!((r_near - l_near) < (r_mid - l_mid) && (r_mid - l_mid) < (r_far - l_far));

        // High elevation narrows horizontal pan compared to ear-level.
        let (l_high, r_high) = pan_gains(Vec3::new(0.5, 0.0, 5.0), right);
        assert!((r_high - l_high) < (r_far - l_far) * 0.2);

        // Non-finite or zero inputs fall back cleanly to centred unity.
        for (to, axis) in [
            (Vec3::ZERO, right),
            (Vec3::new(f32::NAN, 0.0, 0.0), right),
            (Vec3::new(5.0, 0.0, 0.0), Vec3::ZERO),
            (Vec3::new(5.0, 0.0, 0.0), Vec3::new(f32::NAN, 0.0, 0.0)),
        ] {
            let (l, r) = pan_gains(to, axis);
            assert!((l - 1.0).abs() < 1e-6 && (r - 1.0).abs() < 1e-6);
        }
    }

    /// A77: the distance low-pass is an improvement over the exe (which leaves FMOD's distance filtering off) and is
    /// kept: a voice beyond [`AIR_ABSORPTION_START_M`] is muffled with no occlusion at all.
    /// `CContentRenderer_FMOD::Init` 0x005C54B0: the device's layout unless stereo is forced, 7.1 kept only where row
    /// 20 does not limit it to 5.1, anything short of 5.1 stereo.
    #[test]
    fn speaker_mode_follows_the_device_the_option_and_row_20() {
        use SpeakerMode::*;
        assert_eq!(speaker_mode(6, false, true), Surround51);
        assert_eq!(speaker_mode(8, false, true), Surround51, "7.1 limited to 5.1");
        assert_eq!(speaker_mode(8, false, false), Surround71);
        assert_eq!(speaker_mode(8, true, false), Stereo, "the option forces stereo");
        assert_eq!(speaker_mode(2, false, false), Stereo);
        assert_eq!(speaker_mode(1, false, false), Stereo);
        assert_eq!([Stereo, Surround51, Surround71].map(SpeakerMode::channels), [2, 6, 8]);
    }

    /// Each layout's mixdown: stereo is `pan_gains`; over 5.1 and 7.1 a voice ahead is the centre's, one to the left
    /// the left speakers', one behind the rear pair's, the power is stereo's 2 wherever it is, the LFE is silent, and
    /// at the head every speaker has the same.
    #[test]
    fn speaker_gains_spread_each_layout() {
        let right = Vec3::X;
        let at = |deg: f32| Vec3::new(deg.to_radians().sin() * 10.0, deg.to_radians().cos() * 10.0, 0.0);
        let (l, r) = pan_gains(at(60.0), right);
        assert_eq!(speaker_gains(SpeakerMode::Stereo, at(60.0), right)[..2], [l, r]);
        for mode in [SpeakerMode::Surround51, SpeakerMode::Surround71] {
            let n = mode.channels();
            let of = |deg: f32| speaker_gains(mode, at(deg), right);
            for deg in (-180..=180).step_by(10) {
                let g = of(deg as f32);
                assert!(
                    (g.iter().map(|g| g * g).sum::<f32>() - 2.0).abs() < 1e-4,
                    "{mode:?} {deg}"
                );
                assert_eq!(g[3], 0.0, "LFE");
                assert!(g[n..].iter().all(|&g| g == 0.0));
            }
            // Crossing a speaker changes the active pair. No channel should jump at the handover.
            for &angle in mode.speakers().iter().flatten() {
                let at_speaker = of(angle);
                for side in [angle - 0.001, angle + 0.001] {
                    let adjacent = of(side);
                    for i in 0..n {
                        assert!(
                            (adjacent[i] - at_speaker[i]).abs() < 0.001,
                            "{mode:?} at {side}°, channel {i}"
                        );
                    }
                }
            }
            let loudest = |g: [f32; MAX_SPEAKERS]| (0..n).max_by(|&a, &b| g[a].total_cmp(&g[b])).unwrap();
            assert_eq!(loudest(of(0.0)), 2, "{mode:?}: ahead is the centre's");
            assert_eq!(loudest(of(-30.0)), 0, "{mode:?}: front left");
            let left = of(-100.0);
            let on = |side: f32| -> f32 {
                let speakers = mode.speakers().iter().enumerate();
                speakers
                    .filter(|(_, a)| a.is_some_and(|a| a * side > 0.0))
                    .map(|(k, _)| left[k] * left[k])
                    .sum()
            };
            assert!(
                (on(-1.0) - 2.0).abs() < 1e-4 && on(1.0) < 1e-6,
                "{mode:?}: the left is the left speakers'"
            );
            let behind = of(180.0);
            assert!(
                (behind[4] - behind[5]).abs() < 1e-5 && behind[4] > 0.9,
                "{mode:?}: behind is the rear pair's"
            );
            let near = speaker_gains(mode, Vec3::ZERO, right);
            let even = (2.0 / (n - 1) as f32).sqrt();
            assert!(
                (0..n).filter(|&k| k != 3).all(|k| (near[k] - even).abs() < 1e-6),
                "{mode:?}: at the head"
            );
        }
        // A 5.1 source of a stereo pair: left speakers the left, right ones the right, the centre the mean.
        let pair = [1.0, 3.0];
        let five = (0..6)
            .map(|k| SpeakerMode::Surround51.source(k, pair))
            .collect::<Vec<_>>();
        assert_eq!(five, [1.0, 3.0, 2.0, 2.0, 1.0, 3.0]);
    }

    #[test]
    fn dry_lowpass_combines_occlusion_and_distance_air_absorption() {
        assert!(
            dry_lowpass_hz(0.0, AIR_ABSORPTION_END_M) > 0.0,
            "A77: the far voice is muffled unoccluded"
        );
        assert_eq!(occlusion_lowpass_hz(0.0), 0.0);
        assert_eq!(occlusion_lowpass_hz(-0.5), 0.0);
        assert_eq!(occlusion_lowpass_hz(f32::NAN), 0.0);
        let mid_occ = occlusion_lowpass_hz(0.5);
        let full_occ = occlusion_lowpass_hz(1.0);
        assert!(mid_occ < OCCLUSION_LPF_OPEN_HZ && mid_occ > full_occ);
        assert!((full_occ - OCCLUSION_LPF_CLOSED_HZ).abs() < 1e-3);
        assert!((occlusion_lowpass_hz(2.0) - OCCLUSION_LPF_CLOSED_HZ).abs() < 1e-3);

        assert_eq!(air_absorption_lowpass_hz(0.0), 0.0);
        assert_eq!(air_absorption_lowpass_hz(AIR_ABSORPTION_START_M), 0.0);
        assert_eq!(air_absorption_lowpass_hz(f32::NAN), 0.0);
        let mid_air = air_absorption_lowpass_hz(36.0);
        let far_air = air_absorption_lowpass_hz(60.0);
        assert!(mid_air < OCCLUSION_LPF_OPEN_HZ && mid_air > far_air);
        assert!((far_air - AIR_ABSORPTION_FAR_HZ).abs() < 1e-3);
        assert!((air_absorption_lowpass_hz(200.0) - AIR_ABSORPTION_FAR_HZ).abs() < 1e-3);

        // Combined cutoff takes the lower of the active cutoffs, or 0 when neither applies.
        assert_eq!(dry_lowpass_hz(0.0, 5.0), 0.0);
        assert_eq!(dry_lowpass_hz(0.0, 60.0), far_air);
        assert_eq!(dry_lowpass_hz(1.0, 5.0), full_occ);
        assert_eq!(dry_lowpass_hz(1.0, 60.0), full_occ);
        assert_eq!(dry_lowpass_hz(0.1, 60.0), far_air);
    }

    #[test]
    fn soft_limiter_is_linear_below_knee_and_smoothly_bounded_above() {
        for x in [-0.85, -0.5, -0.1, 0.0, 0.1, 0.5, 0.85] {
            assert_eq!(soft_limit(x), x, "exact identity below knee for {x}");
        }
        let mut prev = soft_limit(0.85);
        for &x in &[0.9, 1.0, 1.5, 2.0, 5.0, 50.0, 1000.0] {
            let y = soft_limit(x);
            assert!(y > prev || (y - prev).abs() < 1e-6, "monotonic at {x}: {prev} -> {y}");
            assert!(y < 1.0, "strictly below 1.0 at {x}: {y}");
            assert_eq!(soft_limit(-x), -y, "odd symmetry at {x}");
            prev = y;
        }
        assert_eq!(soft_limit(f32::NAN), 0.0);
        assert_eq!(soft_limit(f32::INFINITY), 0.0);
        assert_eq!(soft_limit(f32::NEG_INFINITY), 0.0);
    }

    /// `SoundManager::Update` 0x005BD8EE..0x005BDBC1: the count starts from 0 each call and takes one for each playing
    /// instance of the three categories, however many sounds the instance plays; another category adds nothing. The
    /// resolver refuses a new ambient voice once the count reaches the limit (0x005BA66C, the recount 0x005BDA86).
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
        let playing = [
            ("voambient", 1u64),
            ("voambient", 1),
            ("crambient_ss", 2),
            ("voconversation", 3),
        ];
        let count = update_ambient_vo_count(playing.into_iter());
        assert_eq!(count, 2);
        assert!(!ambient_vo_full(Some(3), count));
        assert!(ambient_vo_full(Some(2), count));
    }
}
