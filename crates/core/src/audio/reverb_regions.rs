//! `CCTriggerAudioReverb` and `CCArea::GetReverbPresetAtPoint`: the reverb regions and the listener's list of them.

use crate::math::Vec2;

/// The reverb preset of a point (`CCArea::GetReverbPresetAtPoint` 0x0067DCB0): of the reverb-capable triggers
/// (`CCTriggerAudioReverb` and `CCTriggerAudioVolume`, cast +0x1D4) whose shape holds the point, the one whose x-y
/// bounding rectangle has the smallest area, the first of equals and only below 9,999,999 (0x00B0DACC); else the
/// area's own. `regions` gives each reverb-capable trigger's preset and whether it holds the point, with its rectangle's
/// width and height.
pub fn reverb_preset_at<'a>(own: &'a str, regions: impl IntoIterator<Item = (&'a str, bool, f32, f32)>) -> &'a str {
    let mut smallest = 9_999_999.0_f32;
    let mut preset = own;
    for (reverb, holds, width, height) in regions {
        if !holds {
            continue;
        }
        let size = width * height;
        if size < smallest {
            smallest = size;
            preset = reverb;
        }
    }
    preset
}

/// A trigger's Type whose class is `CCTriggerAudioReverb` (a reverb region).
pub const TRIGGER_AUDIO_REVERB: i32 = 3;

/// A trigger's Type whose class is `CCTriggerAudioVolume` (a sounds region).
pub const TRIGGER_AUDIO_VOLUME: i32 = 4;

/// [`reverb_preset_at`] over an area's triggers as its file gives them, each (Type, outline on the ground, preset): the
/// two reverb-capable classes ([`TRIGGER_AUDIO_REVERB`], [`TRIGGER_AUDIO_VOLUME`]: the cast at slot 0x1D4 answers for no
/// other), each holding the point by `CCTrigger::ContainsPoint` (0x00799130, the virtual call at 0x0067DCB0's loop), its
/// rectangle the outline's bounds (`CCTrigger::GetBoundingBox`).
pub fn reverb_preset_at_point<'a, 'o>(
    own: &'a str,
    triggers: impl IntoIterator<Item = (i32, &'o [Vec2], &'a str)>,
    point: Vec2,
) -> &'a str {
    reverb_preset_at(
        own,
        triggers
            .into_iter()
            .filter(|(kind, ..)| matches!(*kind, TRIGGER_AUDIO_REVERB | TRIGGER_AUDIO_VOLUME))
            .map(|(_, outline, reverb)| {
                let bounds = |of: fn(&Vec2) -> f32| {
                    outline
                        .iter()
                        .map(of)
                        .fold((f32::MAX, f32::MIN), |(least, most), v| (least.min(v), most.max(v)))
                };
                let ((left, right), (bottom, top)) = (bounds(|p| p.x), bounds(|p| p.y));
                (
                    reverb,
                    crate::world::interact::contains_point(point, outline),
                    right - left,
                    top - bottom,
                )
            }),
    )
}

// --- The listener's reverb (CCTriggerAudioReverb, Type 3, and the sounds region, Type 4) -----------------------------

/// The seconds a trigger's change of preset cross-fades (the fade `time` of -1 becomes 0.33, 0x00AFF1C8).
pub const REVERB_BLEND_S: f32 = 0.33;

/// A preset to give the renderer's first reverb group, and the `time` argument (`< 0` takes [`REVERB_BLEND_S`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ReverbOrder {
    pub preset: String,
    pub time: f32,
}

/// The area's list of reverb regions the listener stands in (area +0x12C, a `std::list<int>`, appended in the order
/// entered): the most recently entered one still occupied wins, and `Priority` is never read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListenerReverb {
    stack: Vec<u32>,
}

impl ListenerReverb {
    /// The regions stood in, oldest first.
    pub fn regions(&self) -> &[u32] {
        &self.stack
    }

    /// The enter slot (+0x1E4, 0x0079B3D0): for the controlled creature, the region's preset is set (cross-fading) and
    /// the region's id appended.
    pub fn enter(&mut self, region: u32, preset: &str, controlled: bool) -> Option<ReverbOrder> {
        if !controlled {
            return None;
        }
        self.stack.push(region);
        Some(ReverbOrder {
            preset: preset.to_owned(),
            time: -1.0,
        })
    }

    /// The leave slot (+0x1E8, 0x0079AB70): for the controlled creature, every node of the region's id is removed;
    /// then the last one left gives its preset (`preset_of`), else the area's own (`area_preset`; `None` for a trigger
    /// with no area gives the empty name). All cross-fade.
    pub fn leave(
        &mut self,
        region: u32,
        controlled: bool,
        preset_of: impl Fn(u32) -> Option<String>,
        area_preset: Option<&str>,
    ) -> Option<ReverbOrder> {
        if !controlled {
            return None;
        }
        self.stack.retain(|&r| r != region);
        let preset = match self.stack.last() {
            Some(&last) => preset_of(last)?,
            None => area_preset.unwrap_or("").to_owned(),
        };
        Some(ReverbOrder { preset, time: -1.0 })
    }

    /// `~CCTriggerAudioReverb` (0x0079AF50): the id leaves the list and no preset is set, so a listener in a destroyed
    /// region keeps its reverb until the next enter or leave.
    pub fn destroy_reverb_region(&mut self, region: u32) {
        self.stack.retain(|&r| r != region);
    }
}

#[cfg(test)]
mod reverb_point_tests {
    use super::*;

    fn square(at: f32, half: f32) -> Vec<Vec2> {
        vec![
            Vec2::new(at - half, -half),
            Vec2::new(at + half, -half),
            Vec2::new(at + half, half),
            Vec2::new(at - half, half),
        ]
    }

    /// 0x0067DCB0: the smallest reverb-capable trigger that holds the point, else the area's own.
    #[test]
    fn a_point_takes_the_smallest_reverb_region_that_holds_it_else_the_areas() {
        let (big, small, music) = (square(0.0, 10.0), square(0.0, 2.0), square(0.0, 1.0));
        let triggers = || {
            [
                (TRIGGER_AUDIO_REVERB, big.as_slice(), "hall"),
                (TRIGGER_AUDIO_VOLUME, small.as_slice(), "closet"),
                // A music region (Type 5) has no preset to give, however small.
                (5, music.as_slice(), "music"),
            ]
        };
        assert_eq!(reverb_preset_at_point("own", triggers(), Vec2::new(0.0, 0.0)), "closet");
        assert_eq!(reverb_preset_at_point("own", triggers(), Vec2::new(5.0, 0.0)), "hall");
        assert_eq!(reverb_preset_at_point("own", triggers(), Vec2::new(50.0, 0.0)), "own");
    }

    fn rect(left: f32, bottom: f32, right: f32, top: f32) -> Vec<Vec2> {
        vec![
            Vec2::new(left, bottom),
            Vec2::new(right, bottom),
            Vec2::new(right, top),
            Vec2::new(left, top),
        ]
    }

    /// 0x0067DCB0: with no triggers at all, or none holding the point, the area's own preset (+0x424) is the answer.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_with_no_holding_trigger_gives_the_areas_own() {
        let none: [(i32, &[Vec2], &str); 0] = [];
        assert_eq!(reverb_preset_at_point("own", none, Vec2::new(0.0, 0.0)), "own");
        let away = square(100.0, 1.0);
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [(TRIGGER_AUDIO_REVERB, away.as_slice(), "cave")],
                Vec2::new(0.0, 0.0)
            ),
            "own"
        );
    }

    /// 0x0067DCB0: only the classes answering the cast at slot +0x1D4 give a preset; a smaller trigger of any other Type
    /// holding the point is passed over, both reverb-capable Types counting.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_only_reverb_and_volume_triggers_count() {
        let (big, tiny) = (square(0.0, 10.0), square(0.0, 1.0));
        for other in [0, 1, 2, 5] {
            assert_eq!(
                reverb_preset_at_point(
                    "own",
                    [
                        (other, tiny.as_slice(), "other"),
                        (TRIGGER_AUDIO_REVERB, big.as_slice(), "hall")
                    ],
                    Vec2::new(0.0, 0.0),
                ),
                "hall"
            );
            assert_eq!(
                reverb_preset_at_point("own", [(other, tiny.as_slice(), "other")], Vec2::new(0.0, 0.0)),
                "own"
            );
        }
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [(TRIGGER_AUDIO_VOLUME, tiny.as_slice(), "vol")],
                Vec2::new(0.0, 0.0)
            ),
            "vol"
        );
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [(TRIGGER_AUDIO_REVERB, tiny.as_slice(), "rev")],
                Vec2::new(0.0, 0.0)
            ),
            "rev"
        );
    }

    /// 0x0067DCB0: a trigger counts only where its outline holds the point (slot +0x180, `ContainsPoint` 0x00799130,
    /// even-odd): a smaller L-shaped trigger whose bounding box covers the point but whose notch leaves it out is passed
    /// over for the larger one that holds it.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_a_trigger_must_hold_the_point_not_just_its_box() {
        let ell = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(4.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 4.0),
            Vec2::new(0.0, 4.0),
        ];
        let hall = square(0.0, 20.0);
        let triggers = || {
            [
                (TRIGGER_AUDIO_REVERB, ell.as_slice(), "ell"),
                (TRIGGER_AUDIO_REVERB, hall.as_slice(), "hall"),
            ]
        };
        assert_eq!(reverb_preset_at_point("own", triggers(), Vec2::new(3.0, 3.0)), "hall");
        assert_eq!(reverb_preset_at_point("own", triggers(), Vec2::new(0.5, 3.0)), "ell");
    }

    /// 0x0067DCB0: the size compared is the x-y bounding rectangle's area (maxX-minX)*(maxY-minY), `GetBoundingBox`
    /// 0x00799010, not either side alone: a long thin trigger (20 x 1 = 20) beats a square one (5 x 5 = 25) though it
    /// is the longer, wherever they lie off the origin.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_the_smallest_bounding_area_wins() {
        let (thin, sq) = (rect(10.0, 30.0, 30.0, 31.0), rect(18.0, 28.0, 23.0, 33.0));
        let point = Vec2::new(20.0, 30.5);
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [
                    (TRIGGER_AUDIO_REVERB, sq.as_slice(), "square"),
                    (TRIGGER_AUDIO_VOLUME, thin.as_slice(), "thin")
                ],
                point,
            ),
            "thin"
        );
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [
                    (TRIGGER_AUDIO_VOLUME, thin.as_slice(), "thin"),
                    (TRIGGER_AUDIO_REVERB, sq.as_slice(), "square")
                ],
                point,
            ),
            "thin"
        );
    }

    /// 0x0067DCB0: a candidate replaces the choice only when strictly smaller (TEST AH,0x41 at 0x0067DDD4): of equal
    /// areas the first in the area's order wins.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_the_first_of_equal_areas_wins() {
        let (a, b) = (rect(0.0, 0.0, 4.0, 2.0), rect(1.0, -1.0, 3.0, 3.0));
        let point = Vec2::new(2.0, 1.0);
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [
                    (TRIGGER_AUDIO_REVERB, a.as_slice(), "first"),
                    (TRIGGER_AUDIO_VOLUME, b.as_slice(), "second")
                ],
                point,
            ),
            "first"
        );
        assert_eq!(
            reverb_preset_at_point(
                "own",
                [
                    (TRIGGER_AUDIO_VOLUME, b.as_slice(), "second"),
                    (TRIGGER_AUDIO_REVERB, a.as_slice(), "first")
                ],
                point,
            ),
            "second"
        );
    }

    /// 0x0067DCB0: the smallest-so-far starts at 9,999,999 (0x00B0DACC): a holding trigger of that area or more never
    /// replaces the area's own preset; just under it does.
    #[test]
    fn get_reverb_preset_at_point_0x0067dcb0_an_area_of_9999999_or_more_never_wins() {
        let point = Vec2::new(1.0, 0.5);
        let at = rect(0.0, 0.0, 9_999_999.0, 1.0);
        assert_eq!(
            reverb_preset_at_point("own", [(TRIGGER_AUDIO_REVERB, at.as_slice(), "vast")], point),
            "own"
        );
        let over = rect(0.0, 0.0, 4000.0, 4000.0);
        assert_eq!(
            reverb_preset_at_point("own", [(TRIGGER_AUDIO_REVERB, over.as_slice(), "vast")], point),
            "own"
        );
        let under = rect(0.0, 0.0, 9_999_998.0, 1.0);
        assert_eq!(
            reverb_preset_at_point("own", [(TRIGGER_AUDIO_REVERB, under.as_slice(), "big")], point),
            "big"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::tests_support::square_at;

    // 0x007C2122 then 0x007C212E: the instance takes the preset GetReverbPresetAtPoint (0x0067DCB0) gives for the object's
    // own place (+0x120): a reverb region's where one holds it, else the area's own.
    #[test]
    fn play_sound_object_0x007c20f0_takes_the_preset_of_the_objects_place() {
        let cave = square_at(0.0, 0.0, 5.0);
        let triggers = || [(TRIGGER_AUDIO_REVERB, cave.as_slice(), "cave")];
        assert_eq!(reverb_preset_at_point("area", triggers(), Vec2::new(1.0, 1.0)), "cave");
        assert_eq!(reverb_preset_at_point("area", triggers(), Vec2::new(20.0, 0.0)), "area");
    }

    #[test]
    fn the_smallest_holding_reverb_region_gives_the_preset_else_the_areas() {
        let regions = [
            ("hall", true, 20.0, 20.0),
            ("closet", true, 4.0, 4.0),
            ("far", false, 1.0, 1.0),
        ];
        assert_eq!(reverb_preset_at("own", regions), "closet");
        assert_eq!(reverb_preset_at("own", [("far", false, 1.0, 1.0)]), "own");
    }

    // The listener's reverb is a stack by entry: the most recently entered region still occupied wins; the area's
    // preset returns when none is left; a destroyed region sets nothing.
    #[test]
    fn the_listeners_reverb_is_the_last_entered_region_still_occupied() {
        let preset = |id: u32| Some(format!("p{id}"));
        let mut l = ListenerReverb::default();
        assert_eq!(l.enter(1, "p1", false), None);
        assert_eq!(l.enter(1, "p1", true).unwrap().preset, "p1");
        assert_eq!(l.enter(2, "p2", true).unwrap().time, -1.0);
        assert_eq!(l.leave(2, true, preset, Some("area")).unwrap().preset, "p1");
        assert_eq!(l.leave(1, true, preset, Some("area")).unwrap().preset, "area");
        assert_eq!(l.leave(1, true, preset, None).unwrap().preset, "");
        l.enter(3, "p3", true);
        l.destroy_reverb_region(3);
        assert!(l.regions().is_empty());
    }

    fn reverb_in(regions: &[u32]) -> ListenerReverb {
        let mut l = ListenerReverb::default();
        for &r in regions {
            l.enter(r, &format!("p{r}"), true);
        }
        l
    }

    fn named(id: u32) -> Option<String> {
        Some(format!("p{id}"))
    }

    /// `CCTriggerAudioReverb::OnExit` (0x0079AB70): a creature not controlled returns at once (JZ at 0x0079ABA7): no
    /// preset, and the list as it was.
    #[test]
    fn on_exit_0x0079ab70_ignores_a_creature_not_controlled() {
        let mut l = reverb_in(&[1, 2]);
        assert_eq!(l.leave(2, false, named, Some("area")), None);
        assert_eq!(l.regions(), [1, 2]);
    }

    /// 0x0079ABDA: `ListRemoveValue` (0x00745230, `std::list::remove`) takes every copy of the id, wherever it stands.
    #[test]
    fn on_exit_0x0079ab70_removes_every_copy_of_the_region() {
        let mut l = reverb_in(&[1, 2, 1, 3, 1]);
        assert_eq!(l.leave(1, true, named, Some("area")).unwrap().preset, "p3");
        assert_eq!(l.regions(), [2, 3]);
    }

    /// 0x0079ABEF: the top of the list (`ECStack::Top` 0x00469870, the head's previous node) is the newest region left,
    /// and its preset is set with the time -1 (0x00AE2E00), not the one left nor the oldest.
    #[test]
    fn on_exit_0x0079ab70_sets_the_newest_remaining_regions_preset_cross_fading() {
        let mut l = reverb_in(&[1, 2, 3]);
        assert_eq!(
            l.leave(2, true, named, Some("area")),
            Some(ReverbOrder {
                preset: "p3".into(),
                time: -1.0
            })
        );
        assert_eq!(l.regions(), [1, 3]);
        assert_eq!(l.leave(3, true, named, Some("area")).unwrap().preset, "p1");
    }

    /// 0x0079AC75: with the list empty the area's own preset (`CCArea::ApplyReverbPreset` 0x0067A080) is set, time -1.
    #[test]
    fn on_exit_0x0079ab70_returns_to_the_areas_preset_when_no_region_is_left() {
        let mut l = reverb_in(&[4]);
        assert_eq!(
            l.leave(4, true, named, Some("area")),
            Some(ReverbOrder {
                preset: "area".into(),
                time: -1.0
            })
        );
        assert!(l.regions().is_empty());
    }

    /// 0x0079AC19: a top region whose trigger is no longer found sets nothing, and the removal stands.
    #[test]
    fn on_exit_0x0079ab70_sets_nothing_when_the_top_regions_trigger_is_gone() {
        let mut l = reverb_in(&[1, 2]);
        assert_eq!(l.leave(2, true, |_| None, Some("area")), None);
        assert_eq!(l.regions(), [1]);
    }

    /// `CCTriggerAudioReverb::OnEnter` (0x0079B3D0): a creature not controlled returns at once (JZ at 0x0079B3D8): no
    /// preset, and the list as it was.
    #[test]
    fn on_enter_0x0079b3d0_ignores_a_creature_not_controlled() {
        let mut l = reverb_in(&[1]);
        assert_eq!(l.enter(2, "p2", false), None);
        assert_eq!(l.regions(), [1]);
    }

    /// 0x0079B3DA: the controlled creature sets the trigger's own preset with the time -1 (0x00AE2E00), a cross-fade.
    #[test]
    fn on_enter_0x0079b3d0_sets_the_regions_preset_cross_fading() {
        let mut l = ListenerReverb::default();
        assert_eq!(
            l.enter(4, "cave", true),
            Some(ReverbOrder {
                preset: "cave".into(),
                time: -1.0
            })
        );
    }

    /// No priority and no look at the top: the region entered sets its preset over any already stood in.
    #[test]
    fn on_enter_0x0079b3d0_sets_its_preset_over_the_regions_already_in() {
        let mut l = reverb_in(&[1, 2]);
        assert_eq!(l.enter(3, "p3", true).unwrap().preset, "p3");
        assert_eq!(l.regions(), [1, 2, 3]);
    }

    /// 0x0079B429: the id goes to the back of the list, so a leave of another region falls back to it first.
    #[test]
    fn on_enter_0x0079b3d0_appends_the_region_at_the_back() {
        let mut l = reverb_in(&[1, 2]);
        l.enter(3, "p3", true);
        assert_eq!(l.regions(), [1, 2, 3]);
        assert_eq!(l.leave(2, true, named, Some("area")).unwrap().preset, "p3");
    }

    /// `push_back` (0x00698C30) searches nothing: an id already in the list is appended again, and the leave
    /// (`ListRemoveValue` 0x00745230) then takes every copy.
    #[test]
    fn on_enter_0x0079b3d0_appends_an_id_already_in_the_list_again() {
        let mut l = reverb_in(&[1, 2]);
        l.enter(1, "p1", true);
        assert_eq!(l.regions(), [1, 2, 1]);
        assert_eq!(l.leave(1, true, named, Some("area")).unwrap().preset, "p2");
        assert_eq!(l.regions(), [2]);
    }

    /// `~CCTriggerAudioReverb` (0x0079AF50): every copy of the destroyed region's id leaves the list (`ListRemoveValue`
    /// 0x00745230 at 0x0079AFCE), the others untouched.
    #[test]
    fn destroy_0x0079af50_removes_every_copy_of_the_region_only() {
        let mut l = reverb_in(&[3, 1, 3, 2, 3]);
        l.destroy_reverb_region(3);
        assert_eq!(l.regions(), [1, 2]);
    }

    /// 0x0079AF50 calls no `SetReverbPreset`: the destruction hands back no order, even of the top region, so the
    /// listener's reverb stays as it was.
    #[test]
    fn destroy_0x0079af50_sets_no_preset() {
        let destroy: fn(&mut ListenerReverb, u32) = ListenerReverb::destroy_reverb_region;
        let mut l = reverb_in(&[1, 2]);
        destroy(&mut l, 2);
        assert_eq!(l.regions(), [1]);
    }

    /// After a destruction the rest keep their order: the next leave sets the newest one left, never the destroyed one.
    #[test]
    fn destroy_0x0079af50_keeps_the_others_order_for_the_next_leave() {
        let mut l = reverb_in(&[1, 2, 3, 4]);
        l.destroy_reverb_region(4);
        assert_eq!(l.regions(), [1, 2, 3]);
        assert_eq!(l.leave(2, true, named, Some("area")).unwrap().preset, "p3");
        assert_eq!(l.leave(3, true, named, Some("area")).unwrap().preset, "p1");
    }

    /// An id not in the list changes nothing (`ListRemoveValue` finds none; an empty list returns at 0x00745234).
    #[test]
    fn destroy_0x0079af50_of_a_region_not_in_the_list_changes_nothing() {
        let mut l = reverb_in(&[1, 2]);
        l.destroy_reverb_region(9);
        assert_eq!(l.regions(), [1, 2]);
        let mut empty = ListenerReverb::default();
        empty.destroy_reverb_region(9);
        assert!(empty.regions().is_empty());
    }

    /// 0x0079ABBB: a trigger with no area sets the empty name (0x0079AC7C), time -1.
    #[test]
    fn on_exit_0x0079ab70_with_no_area_sets_the_empty_name() {
        let mut l = ListenerReverb::default();
        assert_eq!(
            l.leave(5, true, named, None),
            Some(ReverbOrder {
                preset: String::new(),
                time: -1.0
            })
        );
    }
}
