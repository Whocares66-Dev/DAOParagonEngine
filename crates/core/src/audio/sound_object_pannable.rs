//! `CCSoundObjectPannable`: a sounds region's sound object, placed on the region's outline.

use crate::gui::GameMode;
use crate::math::Vec3;

// --- A sounds region's sound object (CCSoundObjectPannable, 0x4E0 bytes) -------------------------------------------------

/// The float 4.0 at 0x00ADEF1C: the margin a sounds region's radius has beyond its farthest corner (the constructor
/// 0x0079B550 stores it at +0x534, `Load` adds it), and how far the listener moves before a pannable object is placed again
/// before its time (0x007C3034).
pub const PANNABLE_MARGIN: f32 = 4.0;

/// The float 0.06 (0x3D75C28F): the seconds a pannable object waits before it is placed again, compared as the double at
/// 0x00B0E1F0 (0x007C3027), which is this float widened (0x3FAEB851E0000000), and the timer a placing leaves (the float at
/// 0x00B225A8, 0x007C30FC). One value, so a timer a placing left is due at the next tick, whatever its time.
const PANNABLE_WAIT_S: f32 = 0.06;

/// The seconds per step of the timer's random start (0x007C305E): the double at 0x00B225B8, the float 0x399D4951 widened
/// (0x3F33A92A20000000).
const PANNABLE_JITTER_STEP_S: f32 = 0.000_299_999_99;

/// What the random start is lowered by (0x007C3064): the double at 0x00B225B0, the float 0.005 widened
/// (0x3F747AE140000000).
const PANNABLE_JITTER_OFFSET_S: f32 = 0.005;

/// The 100 at 0x007C304F the random draw is taken modulo.
const PANNABLE_JITTER_STEPS: u32 = 100;

/// The float 0.25 at 0x00AFF3E8: the listener must have moved further than this since the last placing to be placed
/// again (0x007C3070).
const PANNABLE_MIN_MOVE: f32 = 0.25;

/// The float 10000 at 0x00AFB900: the nearest distance `GetNearestPointOnOutline` starts from; no corner farther counts.
const OUTLINE_SEARCH_START: f32 = 10000.0;

/// A sounds region's radius (`CCTriggerAudioVolume::Load` 0x0079A490, +0x530): the distance from its place (+0x120) to
/// the farthest of its corners (`at` - corner, each distance a float; a corner not nearer than the radius so far replaces
/// it, so a NaN does), plus [`PANNABLE_MARGIN`]; the margin alone with no corners.
pub fn audio_volume_radius(at: Vec3, corners: &[Vec3]) -> f32 {
    let mut radius = 0.0f32;
    for &corner in corners {
        let d = (at - corner).length();
        radius = if d < radius { radius } else { d };
    }
    radius + PANNABLE_MARGIN
}

/// `CCTrigger::GetNearestPointOnOutline` (0x00798DE0): the point of the outline (each corner to the next, the last to the
/// first) nearest `point`, in 3D. On each edge `a` to `b` the share t = (p - a) . (b - a) / |b - a|² (each sum a float):
/// over 1 gives `a` + (`b` - `a`), under 0 gives `a`, else `a` + t (`b` - `a`); a NaN share gives a NaN point, never taken. The
/// first point strictly nearer than any before (from [`OUTLINE_SEARCH_START`]) is the answer; none (no corners, or all
/// 10000 or more away) gives (0, 0, 0). The trigger's cache of the last point asked (+0x4E0, +0x4F0) answers the same.
pub fn get_nearest_point_on_outline(outline: &[Vec3], point: Vec3) -> Vec3 {
    let mut best = (OUTLINE_SEARCH_START, Vec3::ZERO);
    let n = outline.len();
    for i in 0..n {
        let (a, b) = (outline[i], outline[if i == n - 1 { 0 } else { i + 1 }]);
        let ap = point - a;
        let ab = b - a;
        let [ax, ay, az] = ab.to_array().map(f64::from);
        let [px, py, pz] = ap.to_array().map(f64::from);
        let along = (ay * py + ax * px + az * pz) as f32;
        let length = (ay * ay + ax * ax + az * az) as f32;
        let t = along / length;
        let candidate = if t > 1.0 {
            a + ab
        } else if t < 0.0 {
            a
        } else {
            // t in [0, 1], or NaN (0x00798F28: `FLDZ; FCOMP`, an unordered compare falls to the scaling).
            a + ab * t
        };
        let d = (point - candidate).length();
        if d < best.0 {
            best = (d, candidate);
        }
    }
    best.1
}

/// What the host does to a pannable object's event after [`Pannable::ai_update`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PannableOrder {
    /// `SoundEventInstance::Set3DPosition` (0x005B67D0) only: the listener stands in the region.
    Position(Vec3),
    /// Set3DPosition to the outline's point, then `Set3DOrientation` (0x005B67F0) to the unit direction from it to the
    /// listener.
    Panned { position: Vec3, orientation: Vec3 },
}

/// The region a pannable object belongs to, as its tick reads it: its place (+0x120), radius (+0x530,
/// [`audio_volume_radius`]) and outline's corners in the world.
#[derive(Clone, Copy, Debug)]
pub struct PannableRegion<'a> {
    pub at: Vec3,
    pub radius: f32,
    pub outline: &'a [Vec3],
}

/// A sounds region's sound object's own state (`CCSoundObjectPannable`, constructor 0x007C2B20 zeroes both): the listener's
/// place at the last placing (+0x4C0) and the seconds since (+0x4D0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pannable {
    pub listener_at: Vec3,
    pub timer: f32,
}

impl Pannable {
    /// `CCSoundObjectPannable::AIUpdate` (0x007C2EE0), with an event instance and a region (else nothing, not even the
    /// timer): the timer gains `seconds`, then the base tick runs ([`SoundObjectState::ai_update_plays`](crate::audio::sound_object::SoundObjectState::ai_update_plays), the host's).
    /// Not while loading ([`GameMode::Loading`], the manager's +0x5C), and only while the listener is within the event's
    /// `max_distance` (instance +0x10) of the region's radius (distance to its place less `max_distance` not above the
    /// radius; a NaN passes): with the listener inside the region (`inside`, the area's list at +0x368 of the sounds
    /// regions holding it, `CCArea::UpdateTriggersAtListener` 0x00682020) the event is at the listener, timer untouched.
    /// Else, once the timer is 0.06 or more or the listener has moved more than 4 since the last placing, the timer restarts
    /// at `rand() % 100` x 0.0003 - 0.005 (`rand` drawn only then), and if that move is over 0.25 the listener's place is
    /// kept, the event goes to the outline's nearest point ([`get_nearest_point_on_outline`]) at the listener's height,
    /// facing the listener ([`Vec3::normalized`]), and the timer is set to 0.06. Otherwise the event stays where it
    /// was.
    pub fn ai_update(
        &mut self,
        seconds: f32,
        mode: GameMode,
        listener: Vec3,
        region: PannableRegion<'_>,
        max_distance: f32,
        inside: bool,
        rand: impl FnOnce() -> u32,
    ) -> Option<PannableOrder> {
        self.timer += seconds;
        if mode == GameMode::Loading {
            return None;
        }
        let reach = f64::from((region.at - listener).length()) - f64::from(max_distance);
        if f64::from(region.radius) < reach {
            return None;
        }
        if inside {
            return Some(PannableOrder::Position(listener));
        }
        let moved = (listener - self.listener_at).length();
        // The float timer widened against the widened float: the same as comparing the floats.
        if !(self.timer >= PANNABLE_WAIT_S || PANNABLE_MARGIN < moved) {
            return None;
        }
        let step = rand() % PANNABLE_JITTER_STEPS;
        self.timer = (f64::from(step) * f64::from(PANNABLE_JITTER_STEP_S) - f64::from(PANNABLE_JITTER_OFFSET_S)) as f32;
        // 0x007C3070: `FLD 0.25; FCOMP moved; TEST AH,5; JP` places only for 0.25 < moved (a NaN move does not).
        let moved_enough = PANNABLE_MIN_MOVE < moved;
        if !moved_enough {
            return None;
        }
        self.listener_at = listener;
        // The outline's point at the listener's height (0x007C30B4).
        let Vec3 { x, y, z: _ } = get_nearest_point_on_outline(region.outline, listener);
        let Vec3 { x: _, y: _, z } = listener;
        let position = Vec3::new(x, y, z);
        let orientation = (listener - position).normalized();
        self.timer = PANNABLE_WAIT_S;
        Some(PannableOrder::Panned { position, orientation })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::event_properties::SoundObjectFields;
    use crate::audio::tests_support::event;
    use crate::audio::tests_support::fields;

    // CCSoundObjectPannable::CreateEventInstance 0x007C2750 (FLD1, FSTP to block +0x30 at 0x007C2778): after the base
    // step, the cone's outside volume is 1, whether or not the base step applied the object's fields.
    #[test]
    fn a_pannable_objects_cone_outside_volume_is_1_after_the_step() {
        for m in [0.0, -1.0, f32::NAN, 0.5, 3.0] {
            for db in [0.0, -20.0, 3.0] {
                let mut e = event();
                e.apply_object_fields_to_event(
                    &SoundObjectFields {
                        max_distance_mult: m,
                        cone_volume_db: db,
                        ..fields()
                    },
                    true,
                );
                assert_eq!(e.cone_outside_volume, 1.0, "{m} {db}");
            }
        }
    }

    // 0x007C2750: the 1 replaces what the base step left, so a ConeVolume of -60 dB, which silences a plain object's
    // outside volume, leaves a pannable one's at 1.
    #[test]
    fn a_pannable_objects_1_overrides_a_silencing_cone_volume() {
        let silencing = SoundObjectFields {
            cone_volume_db: -60.0,
            ..fields()
        };
        let mut plain = event();
        plain.apply_object_fields_to_event(&silencing, false);
        assert_eq!(plain.cone_outside_volume, 0.0);
        let mut pannable = event();
        pannable.apply_object_fields_to_event(&silencing, true);
        assert_eq!(pannable.cone_outside_volume, 1.0);
    }

    // --- CCSoundObjectPannable::AIUpdate 0x007C2EE0 and what it calls ---

    /// Fixture: a 20 by 20 square region on the ground about the origin, corners in order.
    const SQUARE: [Vec3; 4] = [
        Vec3::new(-10.0, -10.0, 0.0),
        Vec3::new(10.0, -10.0, 0.0),
        Vec3::new(10.0, 10.0, 0.0),
        Vec3::new(-10.0, 10.0, 0.0),
    ];

    /// Fixture: the event's max distance, long enough that the listeners below are within reach.
    const REACH: f32 = 50.0;

    fn square_region(radius: f32) -> PannableRegion<'static> {
        PannableRegion {
            at: Vec3::ZERO,
            radius,
            outline: &SQUARE,
        }
    }

    fn no_rand() -> u32 {
        panic!("rand() is drawn only when the timer restarts")
    }

    /// 0x007C2F07-0x007C2F13: the timer gains the seconds first, even while loading or out of reach.
    #[test]
    fn a_pannable_tick_adds_its_seconds_to_the_timer_whatever_follows() {
        let mut loading = Pannable::default();
        assert_eq!(
            loading.ai_update(
                0.25,
                GameMode::Loading,
                Vec3::new(20.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                false,
                no_rand
            ),
            None
        );
        assert_eq!(loading.timer, 0.25);
        let mut far = Pannable::default();
        assert_eq!(
            far.ai_update(
                0.5,
                GameMode::Explore,
                Vec3::new(1000.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                false,
                no_rand
            ),
            None
        );
        assert_eq!(far.timer, 0.5);
    }

    /// 0x007C2F26: while the manager's mode is Loading (9) nothing is placed, not even for a listener inside or far moved.
    #[test]
    fn a_pannable_object_is_not_placed_while_loading() {
        let mut p = Pannable::default();
        assert_eq!(
            p.ai_update(
                1.0,
                GameMode::Loading,
                Vec3::new(20.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                true,
                no_rand
            ),
            None
        );
        assert_eq!(
            p.ai_update(
                1.0,
                GameMode::Loading,
                Vec3::new(20.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                false,
                no_rand
            ),
            None
        );
        assert_eq!(p.listener_at, Vec3::ZERO);
    }

    /// 0x007C2F8C-0x007C2FA2: the distance to the region's place less the event's max distance must not be above the
    /// radius; exactly the radius passes.
    #[test]
    fn a_pannable_object_is_placed_only_within_its_max_distance_of_the_regions_radius() {
        let mut edge = Pannable::default();
        assert_eq!(
            edge.ai_update(
                0.0,
                GameMode::Explore,
                Vec3::new(30.0, 0.0, 0.0),
                square_region(10.0),
                20.0,
                true,
                no_rand
            ),
            Some(PannableOrder::Position(Vec3::new(30.0, 0.0, 0.0)))
        );
        let mut beyond = Pannable::default();
        assert_eq!(
            beyond.ai_update(
                0.0,
                GameMode::Explore,
                Vec3::new(30.5, 0.0, 0.0),
                square_region(10.0),
                20.0,
                true,
                no_rand
            ),
            None
        );
        assert_eq!(
            beyond.ai_update(
                0.0,
                GameMode::Explore,
                Vec3::new(30.5, 0.0, 0.0),
                square_region(10.0),
                20.0,
                false,
                no_rand
            ),
            None,
            "out of reach the timer is not restarted however far the listener moved"
        );
        assert_eq!(beyond.listener_at, Vec3::ZERO);
    }

    /// 0x007C2FC7-0x007C2FF9: inside the region the event is at the listener every tick; timer and kept place untouched.
    #[test]
    fn inside_its_region_a_pannable_object_is_at_the_listener() {
        let mut p = Pannable {
            listener_at: Vec3::new(1.0, 2.0, 3.0),
            timer: 0.5,
        };
        assert_eq!(
            p.ai_update(
                0.1,
                GameMode::Explore,
                Vec3::new(2.0, -3.0, 1.5),
                square_region(18.0),
                REACH,
                true,
                no_rand
            ),
            Some(PannableOrder::Position(Vec3::new(2.0, -3.0, 1.5)))
        );
        assert_eq!(p.timer, 0.5 + 0.1);
        assert_eq!(p.listener_at, Vec3::new(1.0, 2.0, 3.0));
    }

    /// 0x007C3027-0x007C3043: outside, a timer under 0.06 and a move of 4 or less (exactly 4 included) do nothing.
    #[test]
    fn outside_a_pannable_object_waits_for_its_time_or_a_move_over_4() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        let at = Vec3::new(20.0 + PANNABLE_MARGIN, 0.0, 0.0);
        assert_eq!(
            p.ai_update(0.01, GameMode::Explore, at, square_region(18.0), REACH, false, no_rand),
            None
        );
        assert_eq!(p.timer, 0.01);
        assert_eq!(p.listener_at, Vec3::new(20.0, 0.0, 0.0));
    }

    /// 0x007C3049-0x007C306A: the time reached, the timer restarts at rand() % 100 x 0.0003 - 0.005.
    #[test]
    fn a_pannable_timer_restarts_at_a_random_hundredth_step() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        assert_eq!(
            p.ai_update(
                0.07,
                GameMode::Explore,
                Vec3::new(20.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                false,
                || 150
            ),
            None,
            "no move, so the event stays"
        );
        let want = (50.0 * f64::from(PANNABLE_JITTER_STEP_S) - f64::from(PANNABLE_JITTER_OFFSET_S)) as f32;
        assert_eq!(p.timer, want);
        assert!((p.timer - 0.01).abs() < 1e-6);
        let mut zero = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        zero.ai_update(
            0.07,
            GameMode::Explore,
            Vec3::new(20.0, 0.0, 0.0),
            square_region(18.0),
            REACH,
            false,
            || 0,
        );
        assert_eq!(zero.timer, -PANNABLE_JITTER_OFFSET_S);
    }

    /// 0x007C303A: a move over 4 restarts the timer however little time passed.
    #[test]
    fn a_move_over_4_restarts_the_pannable_timer_before_its_time() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        let order = p.ai_update(
            0.0,
            GameMode::Explore,
            Vec3::new(20.0, 4.5, 0.0),
            square_region(18.0),
            REACH,
            false,
            || 0,
        );
        assert!(matches!(order, Some(PannableOrder::Panned { .. })));
        assert_eq!(p.listener_at, Vec3::new(20.0, 4.5, 0.0));
    }

    /// 0x007C3070-0x007C307F: after the restart, a move of 0.25 or less leaves the event and the kept place.
    #[test]
    fn a_move_of_a_quarter_or_less_leaves_a_pannable_object_where_it_was() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        let at = Vec3::new(20.0 + PANNABLE_MIN_MOVE, 0.0, 0.0);
        assert_eq!(
            p.ai_update(0.07, GameMode::Explore, at, square_region(18.0), REACH, false, || 0),
            None
        );
        assert_eq!(p.listener_at, Vec3::new(20.0, 0.0, 0.0));
        assert_eq!(p.timer, -PANNABLE_JITTER_OFFSET_S, "the timer restarted all the same");
    }

    /// 0x007C3085-0x007C3102: a move over 0.25 keeps the listener's place, puts the event at the outline's nearest point
    /// at the listener's height facing the listener, and sets the timer to 0.06.
    #[test]
    fn a_pannable_object_moves_to_its_outlines_nearest_point_facing_the_listener() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 0.0, 0.0),
            timer: 0.0,
        };
        let listener = Vec3::new(20.0, 0.0, 5.0);
        assert_eq!(
            p.ai_update(
                0.07,
                GameMode::Explore,
                listener,
                square_region(18.0),
                REACH,
                false,
                || 0
            ),
            Some(PannableOrder::Panned {
                position: Vec3::new(10.0, 0.0, 5.0),
                orientation: Vec3::new(1.0, 0.0, 0.0),
            })
        );
        assert_eq!(p.listener_at, listener);
        assert_eq!(p.timer, PANNABLE_WAIT_S);
    }

    /// The doubles `AIUpdate` (0x007C2EE0) compares and computes with are floats widened, their bytes as the exe holds
    /// them: 0.06 at 0x00B0E1F0 (the float at 0x00B225A8 too), 0.0003 at 0x00B225B8, 0.005 at 0x00B225B0.
    #[test]
    fn the_pannable_doubles_are_widened_floats() {
        assert_eq!(f64::from(PANNABLE_WAIT_S).to_bits(), 0x3FAE_B851_E000_0000);
        assert_eq!(PANNABLE_WAIT_S.to_bits(), 0x3D75_C28F);
        assert_eq!(f64::from(PANNABLE_JITTER_STEP_S).to_bits(), 0x3F33_A92A_2000_0000);
        assert_eq!(f64::from(PANNABLE_JITTER_OFFSET_S).to_bits(), 0x3F74_7AE1_4000_0000);
    }

    /// 0x007C30FC and 0x007C3027: the float 0.06 a placing leaves is the double 0.06 it is compared with (that float
    /// widened, 0x00B0E1F0), so the next tick restarts the timer even with no time. (Paragon held the double as the exact
    /// 0.06, above the float, and had such a tick wait.)
    #[test]
    fn after_a_placing_the_next_tick_looks_again_even_with_no_time() {
        let mut p = Pannable {
            listener_at: Vec3::new(20.0, 3.0, 5.0),
            timer: PANNABLE_WAIT_S,
        };
        let listener = Vec3::new(20.0, 3.0, 5.0);
        let mut drawn = false;
        let order = p.ai_update(
            0.0,
            GameMode::Explore,
            listener,
            square_region(18.0),
            REACH,
            false,
            || {
                drawn = true;
                0
            },
        );
        assert_eq!(order, None, "no move, so the event stays");
        assert!(drawn);
        assert_eq!(p.timer, -PANNABLE_JITTER_OFFSET_S);
    }

    /// Constructor 0x007C2B20: kept place (0, 0, 0) and timer 0, so a listener away from the origin is placed at once.
    #[test]
    fn a_new_pannable_object_is_placed_on_its_first_tick() {
        let mut p = Pannable::default();
        assert_eq!(
            p,
            Pannable {
                listener_at: Vec3::ZERO,
                timer: 0.0
            }
        );
        assert_eq!(
            p.ai_update(
                0.0,
                GameMode::Explore,
                Vec3::new(20.0, 0.0, 0.0),
                square_region(18.0),
                REACH,
                false,
                || 0
            ),
            Some(PannableOrder::Panned {
                position: Vec3::new(10.0, 0.0, 0.0),
                orientation: Vec3::new(1.0, 0.0, 0.0),
            })
        );
    }

    /// 0x00798DE0: each edge corner to corner, the last to the first, in 3D; past an end the end, before a start the
    /// start, else the projection; the first strictly nearest wins.
    #[test]
    fn the_nearest_point_on_an_outline_is_sought_on_every_edge_in_3d() {
        // The closing edge (the last corner to the first) is an edge.
        assert_eq!(
            get_nearest_point_on_outline(&SQUARE, Vec3::new(-20.0, 0.0, 0.0)),
            Vec3::new(-10.0, 0.0, 0.0)
        );
        // Past both edges at a corner: the corner, from the edge ending there.
        assert_eq!(
            get_nearest_point_on_outline(&SQUARE, Vec3::new(20.0, 20.0, 0.0)),
            Vec3::new(10.0, 10.0, 0.0)
        );
        // Equally near all four edges: the first edge's point.
        assert_eq!(
            get_nearest_point_on_outline(&SQUARE, Vec3::new(0.0, 0.0, 0.0)),
            Vec3::new(0.0, -10.0, 0.0)
        );
        // Height counts: an upright edge.
        let upright = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 10.0)];
        assert_eq!(
            get_nearest_point_on_outline(&upright, Vec3::new(1.0, 0.0, 5.0)),
            Vec3::new(0.0, 0.0, 5.0)
        );
        assert_eq!(
            get_nearest_point_on_outline(&upright, Vec3::new(1.0, 0.0, -5.0)),
            Vec3::new(0.0, 0.0, 0.0)
        );
    }

    /// 0x00798DE0: from 10000 with nothing found, (0, 0, 0): no corners, or every edge 10000 or more away.
    #[test]
    fn an_outline_with_nothing_within_10000_gives_the_origin() {
        assert_eq!(get_nearest_point_on_outline(&[], Vec3::new(5.0, 5.0, 5.0)), Vec3::ZERO);
        let far = [
            Vec3::new(OUTLINE_SEARCH_START + 100.0, 0.0, 0.0),
            Vec3::new(OUTLINE_SEARCH_START + 100.0, 10.0, 0.0),
        ];
        assert_eq!(get_nearest_point_on_outline(&far, Vec3::ZERO), Vec3::ZERO);
    }

    /// CCTriggerAudioVolume::Load 0x0079A490 with +0x534 (0x0079B550): the farthest corner's distance plus 4.
    #[test]
    fn a_sounds_regions_radius_is_its_farthest_corner_plus_4() {
        assert_eq!(
            audio_volume_radius(
                Vec3::new(1.0, 1.0, 1.0),
                &[
                    Vec3::new(4.0, 5.0, 1.0),
                    Vec3::new(1.0, 1.0, 13.0),
                    Vec3::new(0.0, 1.0, 1.0)
                ]
            ),
            12.0 + PANNABLE_MARGIN
        );
        assert_eq!(audio_volume_radius(Vec3::new(1.0, 1.0, 1.0), &[]), PANNABLE_MARGIN);
    }
}
