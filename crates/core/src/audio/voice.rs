//! A voice's rules in the host's mixer: where it is heard from, what its distance leaves of it, how it fades, where it
//! starts. The exe gives these to FMOD, whose own rolloff and pan are closed; what is cited is the exe's, the rest is the
//! mixer's design and says so.

use crate::math::Vec3;

/// The categories whose voices `sound_settings` row 1 limits (the manager's recount, 0x005BD880; lower case).
pub const AMBIENT_VO: [&str; 3] = ["voambient", "voambient_ss", "crambient_ss"];

/// How far past the old track's place a sync point must be for the new track to switch on it, ms
/// (`CMusicThemeContent_FMOD::Update` 0x005C4B10, the `ADD EAX, 0x190` at 0x005C4D2E).
pub const SYNC_LEAD_MS: u32 = 400;

/// How far on from the old track's place a sync point is still taken, ms (0x005C4B10, the `CMP EAX, 0x3a98` at
/// 0x005C4E0D).
pub const SYNC_WINDOW_MS: u32 = 15_000;

/// The mixer's design: the least distance a rolloff divides by, so a voice at the listener is at its full level.
const NEAREST: f32 = 1e-3;

/// The mixer's design: the distance to the side at which a voice is panned whole, metres; nearer, it comes to the centre.
const PAN_FULL_AT: f32 = 2.0;

/// The mixer's design: how far of the quarter turn between the two sides a voice wholly to one side is panned.
const PAN_WIDTH: f32 = 0.7;

/// The distance a voice's rolloff runs out at: the max distance, widened by the scale for a custom rolloff
/// (`ApplyMaxDistanceScale` 0x005B6AF0 sets the content's property to scale x max and answers whether that took, 0x005B6B13;
/// without a content, 0x005B6AF7, it does nothing).
pub fn rolloff_reach(max: f32, scale: f32, custom_rolloff: bool) -> f32 {
    if custom_rolloff { max * scale } else { max }
}

/// The listener's offset to a sound, as FMOD takes it: the position itself when it is head-relative (the occlusion test's
/// start distance is the position's length then, 0x005B7273).
pub fn listener_offset(at: Vec3, listener: Vec3, relative: bool) -> Vec3 {
    if relative { at } else { at - listener }
}

/// The level a voice's distance gives it: its own curve over the distance (`curve`, asked at the distance over the reach),
/// or FMOD's rolloff (1 within `min`, `min` over the distance beyond); nothing at the reach and past it. The mixer's design.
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

/// A voice's audibility, what `Event::getInfo` answers the occlusion test with (0x005B72F9): its gain before distance, the
/// rolloff at its distance (`level`) and what its occlusion lets through; 0 beyond its reach or fully occluded. The mixer's
/// design: FMOD's own is closed.
pub fn audibility(gain: f32, level: f32, occlusion: f32) -> f32 {
    gain * level * (1.0 - occlusion)
}

/// The left and right gains of a voice `to` from the listener, whose right is `right`: panned by the side it is on, less as
/// it comes near (a voice at the listener is centred), at equal power. The mixer's design.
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
/// slider's gain ([`crate::audio::mixer::slider_gain`]).
pub fn options_gain(disabled: bool, sound_disabled: bool, volume: f32) -> f32 {
    if disabled || sound_disabled {
        0.0
    } else {
        crate::audio::mixer::slider_gain(volume)
    }
}

/// Whether the ambient VO playing (the voices counted last frame, the manager's +0x58, and `others`, barks outside the
/// mixer) has reached `sound_settings` row 1's limit; never with no such row.
pub fn ambient_vo_full(limit: Option<usize>, playing: usize, others: usize) -> bool {
    limit.is_some_and(|limit| playing + others >= limit)
}

/// `SoundManager::Update`'s recount (0x005BD880) of the ambient VO playing, the manager's +0x58: zeroed before the walk
/// over the instances (0x005BD8EE), then one more for each instance that is playing whose category is one of
/// [`AMBIENT_VO`] (`VOambient` 0x00AFEB60, `VOambient_ss` 0x00AFEB44, `CRambient_ss` 0x00AFECF4; `ADD [EBX + 0x58], EBP` at
/// 0x005BDBC1, EBP holding 1). It counts instances, not what each sounds: `playing` gives, for every voice playing, its
/// category (lower case) and the instance it is of, and an instance of several voices is counted once.
pub fn update_ambient_vo_count<'a, I: Ord>(playing: impl Iterator<Item = (&'a str, I)>) -> usize {
    playing
        .filter(|(category, _)| AMBIENT_VO.contains(category))
        .map(|(_, instance)| instance)
        .collect::<std::collections::BTreeSet<I>>()
        .len()
}

/// Whether an event is refused at its start: a voice event (its path holds `/VO/`, `CContent_FMOD` slot +0xAC 0x005C32D0)
/// of the ambient VO categories while those playing have reached row 1's limit (`full`, [`ambient_vo_full`]; the resolver,
/// 0x005BA66C..0x005BA691; silently). The count is of those three categories alone (the recount zeroes it at 0x005BD8EE
/// and adds a voice of exactly those names that is playing at 0x005BDBC1).
pub fn refuses_ambient_vo(path: &str, category: &str, full: bool) -> bool {
    path.contains("/VO/") && AMBIENT_VO.iter().any(|c| c.eq_ignore_ascii_case(category)) && full
}

/// The sync point a track that switches on another's timeline is set to (`CMusicThemeContent_FMOD::Update` 0x005C4B10,
/// the walk at 0x005C4D2E): of the new track's points in order (ms, `CollectSyncPoints`), the first more than
/// [`SYNC_LEAD_MS`] past the old track's `position_ms` (`GetChannelGroupPositionMs`) ends the walk, and is taken where it
/// is less than [`SYNC_WINDOW_MS`] on from that position (both compares unsigned); else none, and the exe sets the new
/// track no position (`SetChannelGroupPositionMs` is called only for a point).
pub fn sync_point(position_ms: u32, points_ms: impl IntoIterator<Item = u32>) -> Option<u32> {
    let first = points_ms
        .into_iter()
        .find(|&point| position_ms.wrapping_add(SYNC_LEAD_MS) < point)?;
    (first.wrapping_sub(position_ms) < SYNC_WINDOW_MS).then_some(first)
}

/// `SoundEventInstance::SetPlaybackPositionMs` (0x005B6600) on a voice not yet sounding: `secs` into its own timeline
/// uses up the silence before its wave first, then goes into the wave. Answers the lead left and the start.
pub fn seek(lead: f32, start: f32, secs: f32) -> (f32, f32) {
    let into_lead = secs.min(lead);
    (lead - into_lead, start + secs - into_lead)
}

/// How fast a voice's fade moves, a second's share: over the fade asked of it while it loaded (`stop_after`) where there
/// is one, else over its fade-in; at once where the time is 0.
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

/// How long a voice that is not looped sounds: its wave's time at its speed (`seconds`) less where it started in it (the
/// wave's `start` over the speed), and the silence before it.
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

    /// The resolver's refusal, 0x005BA66C: a `/VO/` event of the three categories, once the limit is reached.
    #[test]
    fn ambient_vo_is_refused_at_the_limit_and_only_a_voice_event_of_its_categories() {
        assert!(!ambient_vo_full(None, 9, 9), "no row, no limit");
        assert!(!ambient_vo_full(Some(3), 1, 1));
        assert!(ambient_vo_full(Some(3), 2, 1));
        assert!(refuses_ambient_vo("a/VO/1_m", "VOambient", true));
        assert!(!refuses_ambient_vo("a/VO/1_m", "VOambient", false));
        assert!(!refuses_ambient_vo("a/sfx/1", "VOambient", true), "not a voice event");
        assert!(
            !refuses_ambient_vo("a/VO/1_m", "VOconversation", true),
            "not an ambient category"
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
        ];
        assert_eq!(
            update_ambient_vo_count(playing.into_iter()),
            3,
            "the instance of two sounds is one"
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

    /// 0x005C4B10: the first point more than 400 ms on ends the walk; it is taken within 15 s of the position.
    #[test]
    fn a_track_switches_on_the_first_sync_point_past_the_lead_within_the_window() {
        assert_eq!(sync_point(10_000, [2_000, 12_000, 40_000]), Some(12_000));
        assert_eq!(
            sync_point(10_000, [10_400, 12_000]),
            Some(12_000),
            "400 ms on is not past the lead"
        );
        assert_eq!(sync_point(10_000, [10_401]), Some(10_401));
        assert_eq!(
            sync_point(13_000, [2_000, 12_000, 40_000]),
            None,
            "the first point past the lead is beyond the window, and the walk ends there"
        );
        assert_eq!(sync_point(13_000, [27_999]), Some(27_999));
        assert_eq!(
            sync_point(13_000, [28_000]),
            None,
            "15 s from the position, not from the lead"
        );
        assert_eq!(sync_point(13_000, []), None);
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
        assert_eq!(options_gain(false, false, 1.0), crate::audio::mixer::slider_gain(1.0));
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
}
