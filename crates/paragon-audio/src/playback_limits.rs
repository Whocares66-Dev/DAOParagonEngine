//! `SoundManager::UpdatePlaybackLimits`: an event's maximum playbacks, by distance.

use paragon_math::math::Vec3;

// --- Playback limits (SoundManager::UpdatePlaybackLimits 0x005BBFF0, SoundEventInstance::LessByDistance 0x005B6180)
// ---

/// The event's user property that registers its instances for the playback limits (the string `Resolve` 0x005BA530
/// asks).
pub const USE_MAX_PLAYBACKS_FIX: &str = "UseMaxPlaybacksFix";

/// The fade-in the engine gives an event under the max-playbacks fix when it is 3-D and not head-relative and its own
/// is shorter (the literal 0x64 at 0x005BAB4B in `Resolve` 0x005BA530): ms. It is the fade-in, not the fade-out the
/// table's label for this fix speaks of (`sound_settings` row 8, which the exe never reads): the field compared and
/// written is the properties' +0x44 (`[ESP+0x6C]` of the block at `ESP+0x28`), which
/// `CContent_FMOD::SetEventProperties` (0x005BEC30) gives FMOD as property 0x24, the fade-in; the fade-out is +0x48,
/// property 0x25.
pub const LIMITED_MIN_FADE_IN_MS: i32 = 100;

/// `Resolve` 0x005BA530, after the event is registered for limits (0x005BAB36-0x005BAB5F): the fade-in its event gets.
/// Only a 3-D event (+0x14 is 1) that is not head-relative (+0x24 is 0), with a fade-in under
/// [`LIMITED_MIN_FADE_IN_MS`] (`JGE` past the store), is raised (then `SetEventProperties`); the fade-out is left as it
/// is.
pub fn limited_fade_in_ms(is_3d: bool, head_relative: bool, fade_in_ms: i32) -> i32 {
    if is_3d && !head_relative && fade_in_ms < LIMITED_MIN_FADE_IN_MS {
        LIMITED_MIN_FADE_IN_MS
    } else {
        fade_in_ms
    }
}

/// One instance of an event that is registered for limits (`Resolve` registers an instance, by its event's name, only
/// when the event's user property `UseMaxPlaybacksFix` is 1, instance +0xBF).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimitedVoice {
    /// The host's key for the instance, carried through the sort.
    pub key: u64,
    /// Where it is (`GetPosition` 0x005B67A0, the content's 3-D position; the origin without content).
    pub at: Vec3,
    /// The event's maximum distance (instance +0x10).
    pub max_distance: f32,
    /// The event's maximum playbacks (instance +0x14); read from the last instance of the group that has one above 0.
    pub max_playbacks: i32,
    /// `IsPlaying` (0x005B6560).
    pub playing: bool,
    /// `IsValid` (0x005B6580): it has an event to stop.
    pub valid: bool,
    /// Instance +0xC0: stopped on purpose (`Stop` sets it, `Start` clears it), so the limits leave it alone.
    pub stopped: bool,
}

/// What `UpdatePlaybackLimits` does to the instance at `index` of the group it was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitOrder {
    /// `SoundEventInstance::Stop(false)`, then the instance's +0xC0 is cleared again so a later pass may restart it.
    Stop(usize),
    /// `SoundEventInstance::Start(0, false)`.
    Start(usize),
}

/// A farther instance than the nth one's is stopped only by more than this (metres; 0x00AE7104).
const LIMIT_STOP_MARGIN: f32 = 0.5;
/// An instance within its maximum distance times this, plus [`LIMIT_START_SLACK`], is started (0x00AFEDB0, 0x00AE7108).
const LIMIT_START_SCALE: f32 = 1.1;
const LIMIT_START_SLACK: f32 = 2.0;

/// The per-event maximum playbacks, by distance (`UpdatePlaybackLimits`, once per event name's group each frame): each
/// instance's distance to the listener is taken, the group is ordered nearest first (`LessByDistance`: `a` before `b`
/// only when `a`'s distance is less), and the nearest `max_playbacks` stay. Walking from the farthest, an instance
/// past the limit that is not stopped on purpose, is valid and is more than 0.5 m beyond the nth one's distance is
/// stopped; one within the limit that is not playing, not stopped on purpose, and nearer than 1.1 times its maximum
/// distance plus 2 m is started (a playing one within the limit is left, but for a negative distance, which the
/// square root never gives). With no maximum playbacks above 0 in the group the limit is 0: every instance is past it
/// and the threshold distance 0.
///
/// `group` is the engine's vector of the event's instances, and is left sorted nearest first, as the exe sorts its
/// vector in place (so the next pass starts from this order); the orders are for indices of the sorted group, whose
/// [`LimitedVoice::key`] names the instance. The sort is the exe's own `std::sort` (`std::_Sort` 0x007C51D0,
/// [`crate::msvc_sort`]), so which of two instances at exactly the same distance is nearer is the exe's: the group's
/// order up to 32 instances, the introsort's beyond. The distance (instance +0xC4) is the square root of the squared
/// offsets summed in single precision (0x005BC0E3..0x005BC0FF).
pub fn update_playback_limits(group: &mut [LimitedVoice], listener: Vec3) -> Vec<LimitOrder> {
    let mut limit = 0;
    let mut by_distance: Vec<(f32, LimitedVoice)> = Vec::with_capacity(group.len());
    for v in group.iter() {
        by_distance.push(((v.at - listener).length(), *v));
        if v.max_playbacks > 0 {
            limit = v.max_playbacks;
        }
    }
    paragon_math::msvc_sort::sort(&mut by_distance, |a, b| a.0 < b.0);
    for (slot, &(_, v)) in group.iter_mut().zip(&by_distance) {
        *slot = v;
    }
    let nth = if limit > 0 && (limit as usize) <= by_distance.len() {
        by_distance[limit as usize - 1].0
    } else {
        0.0
    };
    let mut orders = Vec::new();
    for (i, &(distance, v)) in by_distance.iter().enumerate().rev() {
        if i as i64 >= i64::from(limit) {
            if !v.stopped && distance - nth > LIMIT_STOP_MARGIN && v.valid {
                orders.push(LimitOrder::Stop(i));
            }
        } else if !v.playing && !v.stopped && distance < v.max_distance * LIMIT_START_SCALE + LIMIT_START_SLACK {
            orders.push(LimitOrder::Start(i));
        }
    }
    orders
}

/// One currently active instance of an event considered by native FMOD `max_playbacks` enforcement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActivePlayback {
    /// Monotonic instance key (smaller = older, larger = newer).
    pub id: u64,
    /// Estimated or last-frame audibility in `[0.0, ..)`.
    pub audibility: f32,
}

/// FMOD Ex `Event.max_playbacks_behaviour` (`fmod_event.dll` `0x1000c4d2` -> `0x1000c950`, `0x1000a960..0x1000abd7`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaxPlaybacksBehaviour {
    /// Values `0`, `1`, or any unrecognized value: steal the oldest active instance.
    StealOldest,
    /// Value `2`: steal the newest active instance.
    StealNewest,
    /// Value `3`: steal the quietest active instance (oldest breaks ties).
    StealQuietest,
    /// Value `4`: refuse the new instance without stopping any active instance.
    JustFail,
    /// Value `5`: refuse the new instance if its audibility is not strictly louder than the quietest active instance;
    /// otherwise steal the quietest active instance.
    JustFailIfQuietest,
}

impl MaxPlaybacksBehaviour {
    /// Decodes the authored FEV `max_playbacks_behaviour` integer.
    pub fn from_fev(raw: u32) -> Self {
        match raw {
            2 => Self::StealNewest,
            3 => Self::StealQuietest,
            4 => Self::JustFail,
            5 => Self::JustFailIfQuietest,
            _ => Self::StealOldest,
        }
    }
}

/// Outcome of enforcing native FMOD `max_playbacks` before starting a new event instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackLimitDecision {
    /// Active count is below `max_playbacks` (or `max_playbacks == 0`): start immediately.
    Allow,
    /// Stop the identified active instance to free a slot for the new instance.
    Steal(u64),
    /// Refuse to start the new instance.
    Fail,
}

/// Resolves FMOD Ex native `max_playbacks` / `max_playbacks_behaviour` (`fmod_event.dll` `0x1000a960..0x1000abd7`) for
/// events not opted into DAO's distance-based `UseMaxPlaybacksFix` (`0x005BBFF0`).
pub fn resolve_max_playbacks(
    max_playbacks: u32,
    behaviour: u32,
    active: &[ActivePlayback],
    new_audibility: f32,
) -> PlaybackLimitDecision {
    if max_playbacks == 0 || active.len() < max_playbacks as usize {
        return PlaybackLimitDecision::Allow;
    }
    let quietest = || {
        active
            .iter()
            .min_by(|a, b| a.audibility.total_cmp(&b.audibility).then_with(|| a.id.cmp(&b.id)))
    };
    match MaxPlaybacksBehaviour::from_fev(behaviour) {
        MaxPlaybacksBehaviour::StealOldest => active
            .iter()
            .min_by_key(|a| a.id)
            .map_or(PlaybackLimitDecision::Allow, |v| PlaybackLimitDecision::Steal(v.id)),
        MaxPlaybacksBehaviour::StealNewest => active
            .iter()
            .max_by_key(|a| a.id)
            .map_or(PlaybackLimitDecision::Allow, |v| PlaybackLimitDecision::Steal(v.id)),
        MaxPlaybacksBehaviour::StealQuietest => {
            quietest().map_or(PlaybackLimitDecision::Allow, |v| PlaybackLimitDecision::Steal(v.id))
        }
        MaxPlaybacksBehaviour::JustFail => PlaybackLimitDecision::Fail,
        MaxPlaybacksBehaviour::JustFailIfQuietest => {
            let Some(victim) = quietest() else {
                return PlaybackLimitDecision::Allow;
            };
            if new_audibility > victim.audibility {
                PlaybackLimitDecision::Steal(victim.id)
            } else {
                PlaybackLimitDecision::Fail
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests_support::at;

    /// [`at`] the point `x` metres along the x axis.
    fn on_x(x: f32, max_playbacks: i32, playing: bool) -> LimitedVoice {
        at(Vec3::new(x, 0.0, 0.0), max_playbacks, playing)
    }

    fn limited(x: f32, playing: bool) -> LimitedVoice {
        LimitedVoice {
            key: 0,
            at: Vec3::new(x, 0.0, 0.0),
            max_distance: 20.0,
            max_playbacks: 2,
            playing,
            valid: true,
            stopped: false,
        }
    }

    // UpdatePlaybackLimits 0x005BBFF0 leaves a playing instance within the limit alone, however far it is.
    #[test]
    fn a_playing_instance_within_the_limit_is_left_alone() {
        let mut group = [
            at(Vec3::new(1.0, 0.0, 0.0), 2, true),
            at(Vec3::new(500.0, 0.0, 0.0), 2, true),
        ];
        assert!(update_playback_limits(&mut group, Vec3::ZERO).is_empty());
    }

    // UpdatePlaybackLimits 0x005BBFF0: of the instances of one event only the nearest `max_playbacks` sound. Farther
    // ones are stopped, and a near one that was stopped by the limit starts again once it is among the nearest.
    #[test]
    fn only_the_nearest_instances_of_an_event_sound_and_a_near_one_restarts() {
        let mut group = [
            limited(30.0, true),
            limited(2.0, true),
            limited(10.0, true),
            limited(4.0, false),
        ];
        let orders = update_playback_limits(&mut group, Vec3::ZERO);
        // Sorted in place: 2, 4, 10, 30 m. The 10 m and 30 m instances are past the limit of 2 (the 4 m one is second);
        // the 10 m is 6 m beyond it.
        assert_eq!(orders, [LimitOrder::Stop(3), LimitOrder::Stop(2), LimitOrder::Start(1)]);
    }

    // The same pass leaves an instance stopped on purpose (+0xC0) alone, neither stopped past the limit nor started
    // within it, and one just beyond the nth's distance (under 0.5 m).
    #[test]
    fn a_limit_never_touches_what_was_stopped_on_purpose_or_ties_within_half_a_metre() {
        let mut far = limited(30.0, true);
        far.stopped = true;
        let mut group = [limited(1.0, true), limited(2.0, true), far, limited(2.3, true)];
        assert!(update_playback_limits(&mut group, Vec3::ZERO).is_empty());
        // A stopped near instance is not restarted either.
        let mut near = limited(1.0, false);
        near.stopped = true;
        assert!(update_playback_limits(&mut [near], Vec3::ZERO).is_empty());
        // Past a limit of 1, a far instance stopped on purpose is not stopped again.
        let mut near = on_x(1.0, 1, false);
        near.stopped = true;
        let mut far = on_x(30.0, 1, true);
        far.stopped = true;
        assert!(update_playback_limits(&mut [far, near], Vec3::ZERO).is_empty());
    }

    /// Where an event under the max-playbacks fix is 3-D and not head-relative, the engine shall raise its fade-in to
    /// 100 ms where it is shorter, and leave a longer one, a head-relative event's and a 2-D event's as they are.
    /// [Resolve 0x005BA530: 0x005BAB36-0x005BAB5F, the properties' +0x44]
    #[test]
    fn a_limited_3d_events_fade_in_is_at_least_a_tenth_of_a_second() {
        assert_eq!(limited_fade_in_ms(true, false, 0), 100);
        assert_eq!(limited_fade_in_ms(true, false, 99), 100);
        assert_eq!(limited_fade_in_ms(true, false, 100), 100);
        assert_eq!(limited_fade_in_ms(true, false, 250), 250);
        assert_eq!(limited_fade_in_ms(true, true, 0), 0);
        assert_eq!(limited_fade_in_ms(false, false, 0), 0);
    }

    // LessByDistance 0x005B6180: `a` goes before `b` only when its distance is strictly less, so the nearer instance
    // ranks first wherever it sits in the group, and two at the same distance keep the group's order.
    #[test]
    fn the_nearer_instance_ranks_first_and_equal_distances_keep_the_group_order() {
        let mut far = limited(5.0, false);
        far.max_playbacks = 1;
        let mut near = limited(3.0, false);
        near.max_playbacks = 1;
        // The nearer comes first whichever order the group had; the farther, 2 m beyond it, is past the limit of 1.
        for mut group in [[far, near], [near, far]] {
            assert_eq!(
                update_playback_limits(&mut group, Vec3::ZERO),
                vec![LimitOrder::Stop(1), LimitOrder::Start(0)]
            );
            assert_eq!(group, [near, far]);
        }
        // Same distance on either side of the listener: neither is less, so the group's order stands, and the second,
        // 0 m beyond the first, is not stopped.
        let mut other = limited(-5.0, false);
        other.max_playbacks = 1;
        for (a, b) in [(far, other), (other, far)] {
            let mut group = [a, b];
            assert_eq!(
                update_playback_limits(&mut group, Vec3::ZERO),
                vec![LimitOrder::Start(0)]
            );
            assert_eq!(group, [a, b]);
        }
    }

    // UpdatePlaybackLimits 0x005BBFF0: the distance is from the listener's position, in three dimensions. Seen from the
    // listener (1, 2, 3) the instances are 4 m and 5 m away, so the farther one is more than 0.5 m beyond the nth and
    // stops; seen from the origin they would be 7.35 m and 7.81 m, under 0.5 m apart, and none would.
    #[test]
    fn the_distance_is_from_the_listener_in_three_dimensions() {
        let near = at(Vec3::new(1.0, 2.0, 7.0), 1, true);
        let far = at(Vec3::new(4.0, 6.0, 3.0), 1, true);
        let mut group = [far, near];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::new(1.0, 2.0, 3.0)),
            vec![LimitOrder::Stop(1)]
        );
        assert_eq!(group, [near, far]);
        assert!(update_playback_limits(&mut [far, near], Vec3::ZERO).is_empty());
    }

    // The exe sorts the group's own vector, nearest first, and leaves it so: the next pass starts from that order.
    // Instances at the same distance keep the order they had.
    #[test]
    fn the_group_is_left_sorted_nearest_first_and_ties_keep_their_order() {
        let mut group = [
            limited(30.0, true),
            limited(2.0, true),
            limited(10.0, true),
            limited(4.0, true),
        ];
        update_playback_limits(&mut group, Vec3::ZERO);
        assert_eq!(group.map(|v| v.at.x), [2.0, 4.0, 10.0, 30.0]);
        let (a, b) = (limited(5.0, true), limited(-5.0, true));
        let mut tie = [a, b];
        update_playback_limits(&mut tie, Vec3::ZERO);
        assert_eq!(tie, [a, b]);
        let mut tie = [b, a];
        update_playback_limits(&mut tie, Vec3::ZERO);
        assert_eq!(tie, [b, a]);
        // The sorted group is what the next pass takes, and it stays as it is.
        let mut again = group;
        update_playback_limits(&mut again, Vec3::ZERO);
        assert_eq!(again, group);
    }

    // The limit is the max playbacks of the last instance above 0 in the group's order before it is sorted.
    #[test]
    fn the_limit_is_the_last_positive_max_playbacks_before_the_sort() {
        // In the vector's order: 3 (at 1 m), 1 (at 2 m), 0 and -1: the limit is 1, and all but the nearest stop.
        let mut group = [
            on_x(1.0, 3, true),
            on_x(2.0, 1, true),
            on_x(3.0, 0, true),
            on_x(4.0, -1, true),
        ];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::ZERO),
            vec![LimitOrder::Stop(3), LimitOrder::Stop(2), LimitOrder::Stop(1)]
        );
        // Before the sort the 3 is last (the sorted group would end on the 1): with a limit of 3 none is past it.
        assert!(update_playback_limits(&mut [on_x(2.0, 1, true), on_x(1.0, 3, true)], Vec3::ZERO).is_empty());
    }

    // With no max playbacks above 0 the limit is 0: every instance is past it, measured from 0 m.
    #[test]
    fn without_a_positive_max_playbacks_every_instance_is_past_a_limit_of_nought() {
        let mut group = [on_x(0.3, 0, true), on_x(1.0, 0, true)];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
        // Not playing and near, but past a limit of 0: not started.
        assert!(update_playback_limits(&mut [on_x(0.1, 0, false)], Vec3::ZERO).is_empty());
    }

    // The reference distance is the limit-th nearest's; with a limit above the group's size nothing is past it.
    #[test]
    fn the_reference_distance_is_the_limit_th_nearest_instance() {
        let mut group = [
            on_x(1.0, 2, true),
            on_x(3.0, 2, true),
            on_x(3.5, 2, true),
            on_x(3.6, 2, true),
        ];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::ZERO),
            vec![LimitOrder::Stop(3)]
        );
        let mut few = [on_x(1.0, 5, true), on_x(30.0, 5, true)];
        assert!(update_playback_limits(&mut few, Vec3::ZERO).is_empty());
    }

    // Past the limit an instance is stopped only when it is more than 0.5 m beyond the nth (exactly 0.5 m is left), not
    // stopped on purpose, and valid (IsValid 0x005B6580: it has an event to stop).
    #[test]
    fn past_the_limit_only_a_valid_instance_beyond_the_margin_is_stopped() {
        let nth = on_x(2.0, 1, true);
        let edge = on_x(2.5, 1, true);
        assert!(update_playback_limits(&mut [nth, edge], Vec3::ZERO).is_empty());
        let beyond = on_x(3.0, 1, true);
        assert_eq!(
            update_playback_limits(&mut [nth, beyond], Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
        let mut invalid = beyond;
        invalid.valid = false;
        assert!(update_playback_limits(&mut [nth, invalid], Vec3::ZERO).is_empty());
        let mut kept = beyond;
        kept.stopped = true;
        assert!(update_playback_limits(&mut [nth, kept], Vec3::ZERO).is_empty());
        // Not playing does not spare it: a stop goes to every valid one past the limit.
        let mut silent = beyond;
        silent.playing = false;
        assert_eq!(
            update_playback_limits(&mut [nth, silent], Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
    }

    // IsValid 0x005B6580..0x005B6584, 0x005B6590: an instance with no content answers false, so UpdatePlaybackLimits
    // does not stop it by the limit, however far past the limit it is, playing or not.
    #[test]
    fn an_instance_with_no_content_is_never_stopped_by_the_limit() {
        let nth = on_x(2.0, 1, true);
        for playing in [true, false] {
            for x in [3.0, 10.0, 1000.0] {
                let mut bare = on_x(x, 1, playing);
                bare.valid = false;
                let mut group = [bare, nth];
                assert!(
                    update_playback_limits(&mut group, Vec3::ZERO).is_empty(),
                    "{x} {playing}"
                );
                assert_eq!(group, [nth, bare]);
            }
        }
    }

    // IsValid 0x005B6586..0x005B658E: an instance with content answers its own content's validity, unchanged. Past the
    // limit each instance is stopped by its own answer alone, and the answer is asked only there: an instance within
    // the limit is started whatever its validity.
    #[test]
    fn each_instance_past_the_limit_is_stopped_by_its_own_validity_alone() {
        let mut near = on_x(2.0, 1, true);
        near.valid = false;
        let valid = on_x(10.0, 1, true);
        let mut farthest = on_x(30.0, 1, true);
        farthest.valid = false;
        // Neither the invalid nth nor the invalid farthest decides the valid one's stop.
        assert_eq!(
            update_playback_limits(&mut [near, valid, farthest], Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
        let mut all_valid = [on_x(2.0, 1, true), valid, on_x(30.0, 1, true)];
        assert_eq!(
            update_playback_limits(&mut all_valid, Vec3::ZERO),
            vec![LimitOrder::Stop(2), LimitOrder::Stop(1)]
        );
        // Within the limit and not playing: started, valid or not.
        near.playing = false;
        assert_eq!(
            update_playback_limits(&mut [near, valid], Vec3::ZERO),
            vec![LimitOrder::Stop(1), LimitOrder::Start(0)]
        );
    }

    // A stop by the limits clears the instance's +0xC0 again, so it is not "stopped on purpose": once it is among the
    // nearest again (and not playing) the next pass starts it.
    #[test]
    fn an_instance_the_limit_stopped_is_started_again_once_it_is_near() {
        let mut group = [on_x(1.0, 1, true), on_x(5.0, 1, true)];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
        group[1].playing = false;
        assert!(!group[1].stopped);
        // The listener walks over to it: it is now the nearest, and the other one is 4 m beyond it.
        assert_eq!(
            update_playback_limits(&mut group, Vec3::new(5.0, 0.0, 0.0)),
            vec![LimitOrder::Stop(1), LimitOrder::Start(0)]
        );
        assert_eq!(group[0].at, Vec3::new(5.0, 0.0, 0.0));
    }

    // Within the limit an instance not playing (IsPlaying 0x005B6560 with 0) is started when strictly nearer than its
    // maximum distance times 1.1 plus 2 m.
    #[test]
    fn within_the_limit_a_silent_instance_starts_only_inside_its_widened_maximum_distance() {
        let mut v = on_x(LIMIT_START_SLACK, 1, false);
        v.max_distance = 0.0;
        assert!(update_playback_limits(&mut [v], Vec3::ZERO).is_empty());
        v.at = Vec3::new(1.9, 0.0, 0.0);
        assert_eq!(update_playback_limits(&mut [v], Vec3::ZERO), vec![LimitOrder::Start(0)]);
        v.max_distance = 10.0;
        v.at = Vec3::new(12.9, 0.0, 0.0);
        assert_eq!(update_playback_limits(&mut [v], Vec3::ZERO), vec![LimitOrder::Start(0)]);
        v.at = Vec3::new(13.1, 0.0, 0.0);
        assert!(update_playback_limits(&mut [v], Vec3::ZERO).is_empty());
    }

    // The pass walks the sorted group from the farthest to the nearest, and its orders come in that order.
    #[test]
    fn the_orders_come_from_the_farthest_instance_to_the_nearest() {
        let mut group = [
            on_x(20.0, 2, true),
            on_x(1.0, 2, false),
            on_x(30.0, 2, true),
            on_x(2.0, 2, false),
            on_x(10.0, 2, true),
        ];
        assert_eq!(
            update_playback_limits(&mut group, Vec3::ZERO),
            vec![
                LimitOrder::Stop(4),
                LimitOrder::Stop(3),
                LimitOrder::Stop(2),
                LimitOrder::Start(1),
                LimitOrder::Start(0),
            ]
        );
    }

    // Each event name's group is limited on its own: one event's instances do not count against another's.
    #[test]
    fn each_event_group_is_limited_on_its_own() {
        let mut first = [on_x(1.0, 1, true), on_x(5.0, 1, true)];
        let mut second = [on_x(3.0, 1, false)];
        assert_eq!(
            update_playback_limits(&mut first, Vec3::ZERO),
            vec![LimitOrder::Stop(1)]
        );
        assert_eq!(
            update_playback_limits(&mut second, Vec3::ZERO),
            vec![LimitOrder::Start(0)]
        );
    }

    #[test]
    fn native_max_playbacks_enforces_all_fmod_behaviours() {
        let active = [
            ActivePlayback {
                id: 10,
                audibility: 0.5,
            },
            ActivePlayback {
                id: 20,
                audibility: 0.2,
            },
            ActivePlayback {
                id: 30,
                audibility: 0.8,
            },
        ];
        // Unlimited or under limit always allows.
        assert_eq!(resolve_max_playbacks(0, 4, &active, 0.1), PlaybackLimitDecision::Allow);
        assert_eq!(resolve_max_playbacks(4, 4, &active, 0.1), PlaybackLimitDecision::Allow);
        // 0 and 1 steal oldest.
        assert_eq!(
            resolve_max_playbacks(3, 0, &active, 0.1),
            PlaybackLimitDecision::Steal(10)
        );
        assert_eq!(
            resolve_max_playbacks(3, 1, &active, 0.1),
            PlaybackLimitDecision::Steal(10)
        );
        // 2 steals newest.
        assert_eq!(
            resolve_max_playbacks(3, 2, &active, 0.1),
            PlaybackLimitDecision::Steal(30)
        );
        // 3 steals quietest (with oldest breaking ties).
        assert_eq!(
            resolve_max_playbacks(3, 3, &active, 0.1),
            PlaybackLimitDecision::Steal(20)
        );
        let tied = [
            ActivePlayback { id: 5, audibility: 0.4 },
            ActivePlayback { id: 8, audibility: 0.4 },
        ];
        assert_eq!(resolve_max_playbacks(2, 3, &tied, 0.9), PlaybackLimitDecision::Steal(5));
        // 4 refuses without stealing.
        assert_eq!(resolve_max_playbacks(3, 4, &active, 1.0), PlaybackLimitDecision::Fail);
        // 5 refuses if not strictly louder than quietest, steals quietest otherwise.
        assert_eq!(resolve_max_playbacks(3, 5, &active, 0.2), PlaybackLimitDecision::Fail);
        assert_eq!(resolve_max_playbacks(3, 5, &active, 0.1), PlaybackLimitDecision::Fail);
        assert_eq!(
            resolve_max_playbacks(3, 5, &active, 0.25),
            PlaybackLimitDecision::Steal(20)
        );
    }
}
