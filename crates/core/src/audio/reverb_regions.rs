//! An area's reverb (`CCArea`'s sound side with its reverb regions, `CCTriggerAudioReverb` Type 3 and the sounds regions
//! `CCTriggerAudioVolume` Type 4): which reverb the listener hears, and which reverb a sound placed elsewhere is in.
//!
//! What happens, in order:
//! - as the area's triggers are read (`CCArea::RebuildReverbPresetList` 0x006866A0), it lists up to three presets for the
//!   player's three reverbs: its own first, then the regions' presets by how much of the area uses them;
//! - as the area is made current (`CCArea::SetCurrent` 0x006880E0), the player is given those three
//!   (`SoundManager::SetReverbPresets`) and the listener the area's own preset at once, whatever regions hold it;
//! - each frame (`CCArea::UpdateTriggersAtListener` 0x00682020, from `CClientExoApp::UpdateSound` 0x005D54B0 with the
//!   listener's place): the regions now holding the listener's point are compared with the frame before's; each newly
//!   holding one is entered (its preset cross-faded in, its id pushed on the stack, 0x0079B3D0), then each no longer
//!   holding one is left (its id taken off, and the preset of the newest region still on the stack, else the area's own,
//!   cross-faded in, 0x0079AB70);
//! - a sound not at the listener (a sound object, another creature, a cutscene's line) is in the preset of the smallest
//!   region holding its own place ([`AreaReverb::preset_at`], 0x0067DCB0).
//!
//! A creature's crossing never reaches these regions: `CCTrigger::SetLocation` (0x0079B6B0) keeps reverb-capable
//! triggers off the list a creature's crossing tests.

use crate::audio::reverb_groups::ReverbGroups;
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

/// The seconds a region's change of preset cross-fades (the fade `time` of -1 becomes 0.33, 0x00AFF1C8).
pub const REVERB_BLEND_S: f32 = 0.33;

/// The `time` a region's enter and leave give the listener's preset (the -1.0 at 0x00AE2E00): the renderer's cross-fade
/// of [`REVERB_BLEND_S`].
const CROSS_FADE: f32 = -1.0;

/// The weight a plain reverb region's preset counts for in the area's list of three (`FLD1` at 0x006867D3), and a sounds
/// region's (the float 0.15 at 0x00ADEEA8, 0x006867E7).
const REVERB_REGION_WEIGHT: f32 = 1.0;
const SOUNDS_REGION_WEIGHT: f32 = 0.15;

/// The presets the area gives the player's three reverbs (+0x414 holds up to three).
const AREA_PRESETS: usize = 3;

/// The two kinds of reverb-capable region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverbRegionKind {
    /// `CCTriggerAudioReverb` (trigger Type 3).
    Reverb,
    /// `CCTriggerAudioVolume` (Type 4), a reverb region that also holds sounds.
    Sounds,
}

impl ReverbRegionKind {
    /// The kind of a trigger's Type; none for a trigger of no reverb.
    pub fn of_type(kind: i32) -> Option<Self> {
        match kind {
            TRIGGER_AUDIO_REVERB => Some(Self::Reverb),
            TRIGGER_AUDIO_VOLUME => Some(Self::Sounds),
            _ => None,
        }
    }
}

/// One reverb-capable region of an area: its id (the trigger's index among the area's), its kind, its `ReverbPreset`
/// (+0x510) and its outline on the ground.
#[derive(Clone, Debug, PartialEq)]
pub struct ReverbRegion {
    pub id: u32,
    pub kind: ReverbRegionKind,
    pub preset: String,
    pub outline: Vec<Vec2>,
}

impl ReverbRegion {
    fn holds(&self, at: Vec2) -> bool {
        self.outline.len() >= 3 && crate::world::interact::contains_point(at, &self.outline)
    }
}

/// An area's reverb: its own preset, its reverb-capable regions in the area's order (+0x348), the three presets it gives
/// the player (+0x414), the regions the listener has entered in the order entered (the stack, +0x12C) and those holding
/// the listener at the last frame (+0x378).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaReverb {
    own: String,
    regions: Vec<ReverbRegion>,
    presets: Vec<String>,
    stack: Vec<u32>,
    holding: Vec<u32>,
}

impl AreaReverb {
    /// An area's reverb as its triggers are read, its list of three presets made (`RebuildReverbPresetList` 0x006866A0).
    pub fn new(own: &str, regions: Vec<ReverbRegion>) -> Self {
        let presets = area_presets(own, &regions);
        Self {
            own: own.to_owned(),
            regions,
            presets,
            stack: Vec::new(),
            holding: Vec::new(),
        }
    }

    /// The three presets the area gives the player's reverbs, its own first.
    pub fn presets(&self) -> &[String] {
        &self.presets
    }

    /// The regions the listener has entered and not left, oldest first.
    pub fn stack(&self) -> &[u32] {
        &self.stack
    }

    /// `CCArea::SetCurrent` (0x006880E0): the player's three reverbs take the area's presets (`SetReverbPresets`), then the
    /// listener the area's own at once (`ApplyReverbPreset(0)` 0x0067A080), the regions not looked at.
    pub fn make_current(&self, groups: &mut ReverbGroups) {
        groups.set_reverb_presets(&self.presets);
        groups.set_reverb(&self.own, 0.0);
    }

    /// `CCArea::UpdateTriggersAtListener` (0x00682020) with the listener's place: the regions newly holding it are entered
    /// in the area's order, then those no longer holding it are left in the order they held it.
    pub fn update_at_listener(&mut self, at: Vec2, groups: &mut ReverbGroups) {
        let before = std::mem::take(&mut self.holding);
        self.holding = self.regions.iter().filter(|r| r.holds(at)).map(|r| r.id).collect();
        for id in self.holding.clone() {
            if !before.contains(&id) {
                self.enter(id, groups);
            }
        }
        for id in before {
            if !self.holding.contains(&id) {
                self.leave(id, groups);
            }
        }
    }

    /// The preset of a point (`GetReverbPresetAtPoint` 0x0067DCB0): the smallest region holding it, else the area's own.
    pub fn preset_at(&self, at: Vec2) -> &str {
        reverb_preset_at_point(
            &self.own,
            self.regions.iter().map(|r| {
                let kind = match r.kind {
                    ReverbRegionKind::Reverb => TRIGGER_AUDIO_REVERB,
                    ReverbRegionKind::Sounds => TRIGGER_AUDIO_VOLUME,
                };
                (kind, r.outline.as_slice(), r.preset.as_str())
            }),
            at,
        )
    }

    /// `CCTriggerAudioReverb::OnEnter` (0x0079B3D0): the region's preset is cross-faded in and its id pushed.
    fn enter(&mut self, id: u32, groups: &mut ReverbGroups) {
        let preset = self.preset_of(id);
        groups.set_reverb(&preset, CROSS_FADE);
        self.stack.push(id);
    }

    /// `CCTriggerAudioReverb::OnExit` (0x0079AB70): every copy of the id is taken off; the newest region left on the
    /// stack gives its preset, else the area's own (`ApplyReverbPreset(-1)`), cross-faded in.
    fn leave(&mut self, id: u32, groups: &mut ReverbGroups) {
        self.stack.retain(|&r| r != id);
        let preset = match self.stack.last() {
            Some(&newest) => self.preset_of(newest),
            None => self.own.clone(),
        };
        groups.set_reverb(&preset, CROSS_FADE);
    }

    fn preset_of(&self, id: u32) -> String {
        self.regions
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.preset.clone())
            .unwrap_or_default()
    }
}

/// `CCArea::RebuildReverbPresetList` (0x006866A0): the area's own preset first where it has one; each region's preset
/// that is neither empty nor the area's own is tallied by name, a reverb region counting 1 and a sounds region 0.15; then
/// the names are taken by the highest tally (the first in name order of equals, the tally map being ordered by name)
/// until the list holds three or none is left.
fn area_presets(own: &str, regions: &[ReverbRegion]) -> Vec<String> {
    let mut presets = Vec::new();
    if !own.is_empty() {
        presets.push(own.to_owned());
    }
    let mut tally: std::collections::BTreeMap<&str, f32> = std::collections::BTreeMap::new();
    for region in regions {
        if region.preset.is_empty() || region.preset == own {
            continue;
        }
        let weight = match region.kind {
            ReverbRegionKind::Reverb => REVERB_REGION_WEIGHT,
            ReverbRegionKind::Sounds => SOUNDS_REGION_WEIGHT,
        };
        *tally.entry(region.preset.as_str()).or_insert(0.0) += weight;
    }
    while presets.len() < AREA_PRESETS {
        let Some((&name, _)) = tally
            .iter()
            .fold(None, |best: Option<(&&str, f32)>, (name, &count)| match best {
                Some((_, most)) if count <= most => best,
                _ => Some((name, count)),
            })
        else {
            break;
        };
        presets.push(name.to_owned());
        tally.remove(name);
    }
    presets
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
    fn a_sound_object_plays_in_the_reverb_of_its_own_place() {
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

    fn region(id: u32, kind: ReverbRegionKind, preset: &str, x: f32, half: f32) -> ReverbRegion {
        ReverbRegion {
            id,
            kind,
            preset: preset.to_owned(),
            outline: square_at(x, 0.0, half),
        }
    }

    /// A hall (id 1, x -10 to 10) holding a closet (id 2, x 2 to 6), in an area whose own preset is "outside".
    fn hall_and_closet() -> AreaReverb {
        AreaReverb::new(
            "outside",
            vec![
                region(1, ReverbRegionKind::Reverb, "hall", 0.0, 10.0),
                region(2, ReverbRegionKind::Reverb, "closet", 4.0, 2.0),
            ],
        )
    }

    fn walk(reverb: &mut AreaReverb, groups: &mut ReverbGroups, x: f32) -> String {
        reverb.update_at_listener(Vec2::new(x, 0.0), groups);
        groups.name(1).to_owned()
    }

    // 0x00682020 with 0x0079B3D0 and 0x0079AB70: the listener's reverb is the newest region entered still holding it,
    // the area's own once none does; each change a cross-fade.
    #[test]
    fn the_listeners_reverb_is_the_newest_region_it_stands_in() {
        let (mut reverb, mut groups) = (hall_and_closet(), ReverbGroups::default());
        reverb.make_current(&mut groups);
        let cases = [
            (20.0, "outside", "outside the hall"),
            (0.0, "hall", "into the hall"),
            (4.0, "closet", "into the closet within it"),
            (0.0, "hall", "back out of the closet"),
            (20.0, "outside", "out of the hall"),
        ];
        for (x, heard, case) in cases {
            assert_eq!(walk(&mut reverb, &mut groups, x), heard, "{case}");
        }
        assert_eq!(
            groups.last_set(1).apply,
            Some(crate::audio::reverb_groups::ReverbApply::Fade)
        );
    }

    // 0x00682020: the regions no longer holding the listener are left in the order they held it, each leave setting the
    // newest still on the stack, so a step out of the closet and the hall at once ends in the area's own preset.
    #[test]
    fn a_step_out_of_two_regions_at_once_returns_to_the_areas_own() {
        let (mut reverb, mut groups) = (hall_and_closet(), ReverbGroups::default());
        assert_eq!(walk(&mut reverb, &mut groups, 4.0), "closet");
        assert_eq!(reverb.stack(), [1, 2]);
        assert_eq!(walk(&mut reverb, &mut groups, 20.0), "outside");
        assert!(reverb.stack().is_empty());
    }

    // 0x006880E0: an area made current gives the player its three presets, then the listener its own preset at once,
    // whatever regions hold the listener.
    #[test]
    fn an_area_made_current_sets_its_own_preset_at_once() {
        let (mut reverb, mut groups) = (hall_and_closet(), ReverbGroups::default());
        walk(&mut reverb, &mut groups, 4.0);
        reverb.make_current(&mut groups);
        assert_eq!(groups.name(1), "outside");
        assert_eq!(
            groups.last_set(1).apply,
            Some(crate::audio::reverb_groups::ReverbApply::Now)
        );
    }

    // 0x006866A0: the area's own preset first; then by tally, a reverb region 1 and a sounds region 0.15, the area's own
    // and empty presets not counted, equals in name order; three at most.
    #[test]
    fn an_area_lists_its_own_preset_then_the_most_used_regions_presets() {
        use ReverbRegionKind::{Reverb, Sounds};
        let presets = |own: &str, regions: &[(ReverbRegionKind, &str)]| {
            let regions = regions
                .iter()
                .enumerate()
                .map(|(i, &(kind, preset))| region(i as u32, kind, preset, 0.0, 1.0))
                .collect();
            AreaReverb::new(own, regions).presets().to_vec()
        };
        let cases: [(&str, &str, &[(ReverbRegionKind, &str)], &[&str]); 6] = [
            ("no regions", "room", &[], &["room"]),
            ("no own preset", "", &[(Reverb, "cave")], &["cave"]),
            (
                "the most used first",
                "room",
                &[(Reverb, "cave"), (Reverb, "hall"), (Reverb, "hall")],
                &["room", "hall", "cave"],
            ),
            (
                "a sounds region counts less",
                "room",
                &[(Sounds, "cave"), (Sounds, "cave"), (Reverb, "hall")],
                &["room", "hall", "cave"],
            ),
            (
                "the area's own and empty ones are not counted; three at most",
                "room",
                &[
                    (Reverb, "room"),
                    (Reverb, ""),
                    (Reverb, "b"),
                    (Reverb, "a"),
                    (Reverb, "c"),
                ],
                &["room", "a", "b"],
            ),
            (
                "equals in name order",
                "",
                &[(Reverb, "z"), (Reverb, "m"), (Reverb, "a"), (Reverb, "q")],
                &["a", "m", "q"],
            ),
        ];
        for (case, own, regions, expected) in cases {
            assert_eq!(presets(own, regions), expected, "{case}");
        }
    }

    // 0x0067DCB0 through the area: a sound placed in the closet is in the closet's reverb, wherever the listener is.
    #[test]
    fn a_sound_is_in_the_reverb_of_its_own_place_not_the_listeners() {
        let (mut reverb, mut groups) = (hall_and_closet(), ReverbGroups::default());
        walk(&mut reverb, &mut groups, 20.0);
        assert_eq!(reverb.preset_at(Vec2::new(4.0, 0.0)), "closet");
        assert_eq!(reverb.preset_at(Vec2::new(-5.0, 0.0)), "hall");
        assert_eq!(reverb.preset_at(Vec2::new(30.0, 0.0)), "outside");
    }
}
