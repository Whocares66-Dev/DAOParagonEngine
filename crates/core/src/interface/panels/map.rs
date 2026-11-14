//! The area map and the world map as the movies read them (`MapView`, `WorldMapView`), the minimap's rim (`ClampToMapRadius` 0x0060BDE0) and
//! the creatures the maps list (`CCParty::UpdateHostileIndicators` 0x00633E10). Moved from the app's ui/map.rs (#392).

use crate::views::PinView;

/// The picture of an area's map and where it lies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaMap {
    pub texture: String,
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// The part of the picture the map fills.
    pub width: f32,
    pub height: f32,
    /// The size the area map is laid out in: the picture's width and height in pixels times `width` and `height` (`MapImage_mc._width * Area.MinimapWidth`).
    pub pixels: (f32, f32),
}

/// The tooltip and active mark of a plot destination's pins (`Journal::RebuildPlotDestinations` 0x006F20E0): `root` gives a
/// GUID's root plot (`PlotManager::GetRootPlotResRef` 0x0075F160 and `GetRootPlotName` 0x0075EE60: its name string and resref,
/// u32::MAX and "" where it has none). Index 0 sets the tooltip to its root's name text whether or not a plot is found
/// (0x006F22B6); then the first GUID whose root resref equals the active plot's name, exactly (`std::operator==`, 0x006F2332;
/// an empty name matches a GUID with no root, as the exe's strings do) takes the tooltip and the active mark, and the walk
/// stops there (0x006F2339).
pub fn destination_tip(
    guids: &[String],
    active_plot: &str,
    root: &dyn Fn(&str) -> (u32, String),
    text: &dyn Fn(u32) -> String,
) -> (String, bool) {
    let mut tooltip = String::new();
    for (i, guid) in guids.iter().enumerate() {
        // 0x006F22A7: the CALL to `GetRootPlotResRef`, the root plot's resref, not the GUID's own plot's.
        let (name, resref) = root(guid);
        if i == 0 {
            tooltip = text(name);
        }
        if resref == active_plot {
            return (text(name), true);
        }
    }
    (tooltip, false)
}

/// The area `Journal::RebuildPlotDestinations` (0x006F20E0) and `RebuildPlotGivers` (0x006F1FE0) compare the objects' areas with:
/// the player's controlled creature's (`CCPlayer::GetControlledCreatureAreaId` 0x0069D320, -1 with none controlled, so an object
/// whose area is -1 passes, 0x006F2038), and none at all, the lists left empty, where there is no player (`CClientExoApp` +0xD0
/// null, 0x006F219E; the same word `GetParty` 0x005D57C0 reads the party from, whose +0x210 is the `PlotManager`, null at 0x006F21A6
/// only without a party: the player has its party from the start, so the player is the whole gate here).
pub fn plot_pin_area(world: &crate::World) -> Option<u32> {
    // The hero is the player's creature: no such creature is no player.
    world
        .get(world.hero())
        .filter(|h| h.kind == crate::ObjectType::Creature)?;
    Some(crate::controlled_area(world))
}

/// The minimap's rim radius (the float 0x00B03724, passed for the Minimap scene by 0x00610D50; the full map passes 0).
pub const MINIMAP_RADIUS: f32 = 73.0;

impl AreaMap {
    /// `GUI::WorldToMapPosition` (0x0060CA10): a place in the controlled creature's area as the movies lay it out, in the map
    /// picture's pixels: x from the left edge over the width of the rectangle, y from the top edge down (the area's Top, +0x52C,
    /// is the one taken off, over Bottom - Top, +0x50C), each times the area's map size (+0x578, +0x57C). That size
    /// is `pixels`: `CCArea::SetCurrent` (0x006880E0) writes +0x578 and +0x57C as the area's two fractions (+0x54C, +0x55C: `width`
    /// and `height`) times the map texture's width and height (0x00688273, 0x00688282).
    ///
    /// The two differences and their quotient are worked unrounded (x87, 0x0060CAA9-0x0060CAAF) and the quotient rounded to a
    /// float (0x0060CAB1) before the float product with the size.
    pub fn world_to_map_position(&self, x: f32, y: f32) -> (f32, f32) {
        let fraction = |v: f32, from: f32, to: f32| {
            let from = f64::from(from);
            ((f64::from(v) - from) / (f64::from(to) - from)) as f32
        };
        (
            fraction(x, self.left, self.right) * self.pixels.0,
            fraction(y, self.top, self.bottom) * self.pixels.1,
        )
    }
}

/// `DragonAgeGUISystem::ClampToMapRadius` (0x0060BDE0), in the map's pixels as 0x00610D50 calls it: a place `p` against the
/// centre `c` (the camera's pivot). The distance is multiplied by the area's scale (+0x574, what the minimap told it:
/// `Area.OnMinimapScaleChanged`) and, if it is under the radius plus 5, the place is where it is, inside, and its heading is 0 (the
/// icon's own rotation: a creature's facing is not sent). Else it is put on the rim, `c + (p - c) * radius / distance`, with the
/// heading `atan2(dy, dx)` in degrees (57.295776) plus 90 for its arrow, and not inside. A radius of 0 or less keeps the place,
/// inside (the full map passes 0).
///
/// The exe's precision: the squared length is rounded to a float before its root, the root and its scaled distance to floats;
/// the radius plus 5 is compared unrounded (x87), and the rim's place is worked in x87 from the floats and rounded once; the
/// heading's atan2 takes the float differences and each step after it is rounded to a float.
pub fn clamp_to_map_radius(p: (f32, f32), c: (f32, f32), scale: f32, radius: f32) -> ((f32, f32, f32), bool) {
    if radius.is_nan() || radius <= 0.0 {
        return ((p.0, p.1, 0.0), true);
    }
    // SUBPS 0x0060BE4B: the differences in floats.
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    let squared = (f64::from(dx) * f64::from(dx) + f64::from(dy) * f64::from(dy)) as f32;
    let distance = squared.sqrt() * scale;
    // 0x0060BE97-0x0060BEA6: clamped when radius + 5 <= distance, or unordered.
    if f64::from(radius) + MAP_RIM_SLACK > f64::from(distance) {
        return ((p.0, p.1, 0.0), true);
    }
    let rim = |v: f32, centre: f32| {
        let centre = f64::from(centre);
        ((f64::from(v) - centre) / f64::from(distance) * f64::from(radius) + centre) as f32
    };
    let heading = (f64::from(dy).atan2(f64::from(dx)) as f32 as f64 * MAP_RIM_DEGREES_PER_RADIAN) as f32;
    (
        (
            rim(p.0, c.0),
            rim(p.1, c.1),
            (f64::from(heading) + MAP_RIM_HEADING_TURN) as f32,
        ),
        false,
    )
}

/// What the radius is widened by before the rim clamps (the double 5.0 at 0x00B02CD0, `FADD` at 0x0060BE9D).
const MAP_RIM_SLACK: f64 = 5.0;

/// Degrees per radian of the rim arrow's heading (the double at 0x00B02CC8, `FMUL` at 0x0060BEFF: the float 57.295776).
const MAP_RIM_DEGREES_PER_RADIAN: f64 = 57.295_776_367_187_5;

/// The turn added to the rim arrow's heading (the double 90.0 at 0x00B02CC0, `FADD` at 0x0060BF0D).
const MAP_RIM_HEADING_TURN: f64 = 90.0;

/// The camera icon's turn, the first three floats' third (`UpdateSharedMapCreatures` 0x00610D50 sends `GameModeExplore::
/// s_cameraOrientationY`, which `GameModeExplore::UpdateCamera` 0x0070B6C0 sets to `Quaternion::Yaw` 0x004EE310 of the camera's
/// orientation, in degrees): the way the camera looks, 0 along +y and 90 along -x, from the explore camera's `yaw`, the way
/// from the pivot to the camera in radians from +x toward +y (read in play: looking along -x gives 90, along +x -90). The movie
/// turns the cone by its negative.
pub fn camera_orientation(yaw: f32) -> f32 {
    let degrees = yaw.to_degrees() + 90.0;
    // atan2's range.
    if degrees > 180.0 { degrees - 360.0 } else { degrees }
}

/// The icon's speed while the game is paused, m/s (`CCCreature::UpdateMapIconPosition` 0x006A9480, the constant 10.0).
const MAP_ICON_PAUSED_SPEED: f32 = 10.0;
/// The distance the unpaused speed is taken in tenths of (0x006A9535, FDIV 10.0).
const MAP_ICON_SPEED_DIVISOR: f32 = 10.0;
/// The factor on those tenths, which is also added to the product (0x006A953F: FLD 5.0; 0x006A9545 `DC C9`, FMUL ST1,ST0,
/// multiplies the tenths in ST1 by it; 0x006A9547 FADDP adds the 5.0 left in ST0).
const MAP_ICON_SPEED_FACTOR: f32 = 5.0;

/// `CCCreature::UpdateMapIconPosition` (0x006A9480): the place a creature's map icon is drawn at (its +0xD10) follows its real
/// one (+0x120), so a step does not jump. Past 10 m it snaps. Else it moves toward it by `speed * dt / distance` of the way,
/// at 10 m/s while the game is paused, else `distance / 10 * 5 + 5` m/s (0x006A9535 to 0x006A9547). `dt` is the time since the batch was last built
/// (`DragonAgeGUISystem` +0x158); a negative one gives the real place.
pub fn update_map_icon_position(
    shown: &mut Option<(f32, f32)>,
    actual: (f32, f32),
    dt: f32,
    paused: bool,
) -> (f32, f32) {
    // NaN is as a negative.
    if dt.is_nan() || dt < 0.0 {
        return actual;
    }
    // A first sight has nowhere to follow from (the word begins zero: far from any real place, so it snaps).
    let Some(from) = *shown else {
        *shown = Some(actual);
        return actual;
    };
    let (dx, dy) = (actual.0 - from.0, actual.1 - from.1);
    let distance = dx.hypot(dy);
    let now = if distance > 10.0 {
        actual
    } else {
        // 0x006A9535: FLD d, FDIV 10.0, FLD 5.0, then `DC C9` (FMUL ST1,ST0: ST1 = d/10 * 5) and FADDP (+ the 5.0 in ST0).
        let speed = if paused {
            MAP_ICON_PAUSED_SPEED
        } else {
            distance / MAP_ICON_SPEED_DIVISOR * MAP_ICON_SPEED_FACTOR + MAP_ICON_SPEED_FACTOR
        };
        let t = if distance > 0.0 {
            (speed * dt / distance).clamp(0.0, 1.0)
        } else {
            1.0
        };
        (from.0 + dx * t, from.1 + dy * t)
    };
    *shown = Some(now);
    now
}

/// The minimap's batch is built at most every 1/15 s (`0.06666667` at 0x00610DB8's test on the accumulated frame time); the
/// full map's every frame.
pub const MINIMAP_PERIOD: f32 = 0.066_666_67;

/// `DragonAgeGUISystem::UpdateSharedMapCreatures` (0x00610D50): whether a map scene's call builds and sends the batch. The
/// frame's `dt` is added to the GUI system's accumulator (+0x158) on every call; the Minimap scene (0x2A) goes on only once it
/// holds [`MINIMAP_PERIOD`], any other scene always; the accumulator is zeroed after the batch is sent (0x006114C6), whichever
/// scene sent it. The accumulator is the GUI system's, so a movie made again (an area's load) starts on it as it stands.
pub fn shared_map_batch_due(accumulated: &mut f32, dt: f32, minimap: bool) -> bool {
    *accumulated += dt;
    let due = !minimap || *accumulated >= MINIMAP_PERIOD;
    if due {
        *accumulated = 0.0;
    }
    due
}

/// What the map movies read of the area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapView {
    pub map: AreaMap,
    pub north: i32,
    /// The hero's place, which the camera is where the map is large.
    pub pivot: (f32, f32),
    /// The creatures in the batch the movies are given: ids, three floats each (x, y, turn in the map's pixels) and flags.
    pub ids: Vec<i32>,
    pub positions: Vec<f32>,
    pub flags: Vec<i32>,
    /// The minimap's batch: the same creatures with those beyond its rim put on it (`rim`), when the minimap has told the area its scale.
    pub minimap_positions: Vec<f32>,
    pub minimap_flags: Vec<i32>,
    /// The plot givers, the plot destinations and the map notes of the player's area (`Journal.PlotGivers`,
    /// `Journal.PlotDestinations`, `MapNoteList.MapNotes`), as the engine rebuilds them (exe 0x006F1FE0, 0x006F20E0, 0x007C4370).
    pub givers: Vec<MapObject>,
    pub destinations: Vec<DestinationView>,
    pub notes: Vec<NoteView>,
    /// The mask the movie loads is the picture through the explored ground, to be shown as it is (gui.rs sets the clips so).
    pub fogged: bool,
}

/// An object the map marks: what the movie reads of it (`Name`, `WorldPositionX`, `WorldPositionY`, `MapNoteVisible`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapObject {
    pub name: String,
    pub x: f32,
    pub y: f32,
    /// `MapNoteVisible`: on the full map an object shows only within 34.2 m of an explored cell (fog.rs).
    pub visible: bool,
}

impl MapObject {
    pub fn field(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["Name"] => Some(self.name.clone()),
            ["WorldPositionX"] => Some(self.x.to_string()),
            ["WorldPositionY"] => Some(self.y.to_string()),
            ["MapNoteVisible"] => Some(u8::from(self.visible).to_string()),
            _ => None,
        }
    }
}

/// A plot destination: its object, its plot's name and whether the journal's active plot names it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DestinationView {
    pub object: MapObject,
    pub tooltip: String,
    pub active: bool,
}

/// A waypoint's map note: its text and its pin's picture (a library symbol of the movie), and its place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteView {
    pub text: String,
    pub icon: String,
    pub at: MapObject,
}

impl MapView {
    /// A list's notice: its members' names and visibility, which the movie rebuilds its pins on (positions it follows by their
    /// own observers).
    pub fn digest<'a>(&self, members: impl Iterator<Item = &'a MapObject>) -> String {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut n = 0;
        for m in members {
            n += 1;
            m.name.hash(&mut h);
            m.visible.hash(&mut h);
        }
        format!("{n}#{:x}", h.finish())
    }
}

/// The world map as the movie reads it (`WorldMap.PrimaryMap.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldMapView {
    pub map_tag: String,
    /// The row of worldmaps (table 171): 1 the wide open world, 2 Denerim.
    pub kind: i32,
    /// The secondary map's row of worldmaps (`SetWorldMapSecondary`), none without one: the map the movie's toggle button
    /// swaps to (`GetOtherMap() + ".Type"` names it in the button's tooltip).
    pub other: Option<i32>,
    pub resource: String,
    pub pins: Vec<PinView>,
    /// The area the party is in, which the player's marker is at.
    pub player_area: String,
    /// `GUITravelStatus`: the travel's state (0 none, 1 to a random encounter, 2 to the destination), which the movie observes
    /// to draw the route and animate it.
    pub travel_status: u8,
    /// The route (`TravelPathBeforeRandomEncounter`, `...After...`), the script world's.
    pub before: Vec<(f32, f32)>,
    pub after: Vec<(f32, f32)>,
}

/// The creatures the maps list, as `CCParty::UpdateHostileIndicators` (0x00633E10) builds them: walking the active party
/// in its order, each member that exists and is not the controlled creature (`CCCreature::IsControlled` 0x006A7D30) is
/// listed (no test for a repeat), then each creature that member perceives (`ForScript_GetPerceivedCreatureList` 0x006B3330
/// with the filter 0), once each, when it is hostile to that member (`IsHostileTo` 0x006A2B80) or has been shown as an ally
/// on the map (creature +0xCB4, the script `ShowAsAllyOnMap`, 364; `GetMinimapFlags` 0x006A4270 reads it as flag 4); then
/// the party's tracked set (party +0x418, Survival's: every entry not yet listed, hostile or not, in the set's id order,
/// 0x00634076), then the controlled creature last (`GUIMap::OnShow` 0x0072F410 appends it as that function does, and the
/// exe's own call hands the GUI a list of the controlled id alone). A creature no member perceives is not listed, hostile or
/// not: a sleeper out of sight shows no dot.
pub fn map_creatures(w: &crate::World, members: &[u32], controlled: u32) -> Vec<u32> {
    let mut list: Vec<u32> = Vec::new();
    for &m in members {
        let Some(p) = w.get(m) else { continue };
        if m != controlled {
            list.push(m);
        }
        for &c in &p.creature.perceived {
            let ally = w
                .get(c)
                .is_some_and(|c| c.state.get("show_as_ally_on_map").is_some_and(|v| *v != 0));
            if (crate::hostile_to(w, m, c) || ally) && !list.contains(&c) {
                list.push(c);
            }
        }
    }
    // The tracked set is added with no test (a neutral gets no flag of `GetMinimapFlags`, so it is listed and not drawn).
    let mut tracked = w.tracked.clone();
    tracked.sort_unstable();
    for c in tracked {
        if !list.contains(&c) {
            list.push(c);
        }
    }
    list.push(controlled);
    list
}

#[cfg(test)]
mod rim_tests {
    use super::*;

    /// 0x0060BE08-0x0060BE10: unless 0 < radius (0, below 0, NaN: the full map passes 0), the place stays, inside, heading 0.
    #[test]
    fn no_radius_keeps_everything_where_it_is_and_inside() {
        for radius in [0.0, -73.0, f32::NAN] {
            assert_eq!(
                clamp_to_map_radius((900.0, 30.0), (0.0, 0.0), 7.0, radius),
                ((900.0, 30.0, 0.0), true)
            );
        }
    }

    /// 0x0060BE97-0x0060BEA8: a scaled distance under the radius plus 5 keeps the place, inside, heading 0.
    #[test]
    fn a_creature_within_the_radius_and_its_margin_is_where_it_is() {
        // 10 map pixels at 7 screen pixels each is 70, under 73 + 5.
        assert_eq!(
            clamp_to_map_radius((10.0, 0.0), (0.0, 0.0), 7.0, MINIMAP_RADIUS),
            ((10.0, 0.0, 0.0), true)
        );
        assert_eq!(
            clamp_to_map_radius((77.9, 0.0), (0.0, 0.0), 1.0, MINIMAP_RADIUS),
            ((77.9, 0.0, 0.0), true)
        );
        // Under the margin, past the radius itself: still inside.
        assert!(clamp_to_map_radius((13.0, 17.0), (10.0, 10.0), 10.0, MINIMAP_RADIUS).1);
    }

    /// TEST AH,0x41 at 0x0060BEA3: radius + 5 equal to the distance clamps.
    #[test]
    fn a_distance_of_exactly_the_radius_plus_five_is_clamped() {
        let ((x, y, heading), inside) = clamp_to_map_radius((78.0, 0.0), (0.0, 0.0), 1.0, 73.0);
        assert!(!inside);
        assert_eq!((x, y), (73.0, 0.0));
        assert!((heading - 90.0).abs() < 1e-3);
    }

    /// 0x0060BE9D: radius + 5 is not rounded to a float before the compare. 2^24 + 5 as a float is 2^24 + 4, the distance; the
    /// exe compares 2^24 + 5 and keeps the place inside.
    #[test]
    fn the_radius_plus_five_is_compared_unrounded() {
        let p = (16_777_220.0, 0.0);
        assert_eq!(
            clamp_to_map_radius(p, (0.0, 0.0), 1.0, 16_777_216.0),
            ((p.0, p.1, 0.0), true)
        );
    }

    /// 0x0060BEAC-0x0060BEDC: a clamped place is c + (p - c) / distance * radius, the distance being the scaled one.
    #[test]
    fn a_clamped_place_goes_onto_the_rim_along_its_line_from_the_centre() {
        // (6, 8) from the centre is 10 at scale 1; radius 2 puts it 2 along the line.
        let ((x, y, _), inside) = clamp_to_map_radius((16.0, 18.0), (10.0, 10.0), 1.0, 2.0);
        assert!(!inside);
        assert!((x - 11.2).abs() < 1e-5 && (y - 11.6).abs() < 1e-5);
        // 20 map pixels at 7 screen pixels each is 140: 73 / 140 of the way.
        let ((x, y, _), inside) = clamp_to_map_radius((0.0, 20.0), (0.0, 0.0), 7.0, MINIMAP_RADIUS);
        assert!(!inside);
        assert!(x.abs() < 1e-6 && (y - 20.0 * 73.0 / 140.0).abs() < 1e-5);
    }

    /// 0x0060BEE0-0x0060BF13: the heading is atan2(dy, dx) times the degrees factor (0x00B02CC8) plus 90 (0x00B02CC0).
    #[test]
    fn a_clamped_places_heading_is_its_angle_in_degrees_plus_ninety() {
        let heading = |p| clamp_to_map_radius(p, (0.0, 0.0), 1.0, MINIMAP_RADIUS).0.2;
        assert!((heading((200.0, 0.0)) - 90.0).abs() < 1e-3);
        assert!((heading((0.0, 200.0)) - 180.0).abs() < 1e-3);
        assert!((heading((-200.0, 0.0)) - 270.0).abs() < 1e-3);
        assert!(heading((0.0, -200.0)).abs() < 1e-3);
        // The factor is the float 57.295776, each step rounded to a float.
        let angle = std::f32::consts::FRAC_PI_4;
        let expected = ((f64::from(angle) * MAP_RIM_DEGREES_PER_RADIAN) as f32 as f64 + MAP_RIM_HEADING_TURN) as f32;
        assert_eq!(heading((200.0, 200.0)), expected);
    }

    /// SUBPS 0x0060BE4B and the float stores at 0x0060BE71-0x0060BE8C: the distance is taken from float differences.
    /// x - cx = 2^24 + 3 is the float 2^24 + 4, so the distance is 2^24 + 4, which a radius of 2^24 - 1 plus 5 reaches: clamped.
    /// The rim's own x - cx (0x0060BEB6) is unrounded: 16777215 * (2^24 + 3) / (2^24 + 4) - 1 is the float 16777213.
    #[test]
    fn the_distance_is_taken_from_float_differences() {
        let ((x, y, heading), inside) = clamp_to_map_radius((16_777_218.0, 0.0), (-1.0, 0.0), 1.0, 16_777_215.0);
        assert!(!inside);
        assert_eq!((x, y), (16_777_213.0, 0.0));
        assert!((heading - 90.0).abs() < 1e-3);
    }

    /// An unordered compare at 0x0060BE9F sets C0 and C3: a NaN distance (a NaN scale) takes the clamp, not inside.
    #[test]
    fn a_nan_distance_is_clamped() {
        assert!(!clamp_to_map_radius((10.0, 0.0), (0.0, 0.0), f32::NAN, MINIMAP_RADIUS).1);
    }
}

#[cfg(test)]
mod batch_clock_tests {
    use super::*;

    /// A frame's time, the game at 60 frames a second.
    const FRAME: f32 = 1.0 / 60.0;

    /// 0x00610DB8: the minimap's call adds the frame's time and goes on once 1/15 s has gathered, then the sum is zeroed
    /// (0x006114C6), so at 60 frames a second every fourth frame sends.
    #[test]
    fn minimap_sends_once_a_fifteenth_of_a_second_has_gathered() {
        let mut since = 0.0;
        let sent: Vec<bool> = (0..8).map(|_| shared_map_batch_due(&mut since, FRAME, true)).collect();
        assert_eq!(sent, [false, false, false, true, false, false, false, true]);
    }

    /// Any scene but the minimap goes on at every call, and its send zeroes the sum the minimap gathers toward its own.
    #[test]
    fn full_map_sends_every_call_and_zeroes_the_shared_sum() {
        let mut since = 0.0;
        assert!(!shared_map_batch_due(&mut since, 0.05, true));
        assert!(shared_map_batch_due(&mut since, FRAME, false));
        assert_eq!(since, 0.0);
        assert!(!shared_map_batch_due(&mut since, 0.05, true));
    }

    /// The sum is the GUI system's, not the movie's: a minimap made again after a load (its own clock back at zero after
    /// minutes of play) is sent the batch within 1/15 s, as the first one was. With the send's time taken against the new
    /// movie's clock, it waited as long as the old movie had run, the disc black meanwhile.
    #[test]
    fn a_minimap_made_again_is_sent_the_batch_within_the_period() {
        let mut since = 0.0;
        for _ in 0..(300.0 / FRAME) as usize {
            shared_map_batch_due(&mut since, FRAME, true);
        }
        let first = (1..=8).find(|_| shared_map_batch_due(&mut since, FRAME, true));
        assert!(first.is_some_and(|n| n as f32 * FRAME <= MINIMAP_PERIOD + FRAME));
    }
}

#[cfg(test)]
mod creature_list_tests {
    use super::*;
    use crate::math::Vec3;
    use crate::vm::commands::SHOW_AS_ALLY_ON_MAP;
    use crate::{ObjectType, World};

    /// The maps list what the party perceives, not what is merely hostile and near: a hostile no member has perceived
    /// (asleep out of sight) shows no dot, the same one once perceived does, and the controlled creature is last
    /// (`CCParty::UpdateHostileIndicators` 0x00633E10).
    #[test]
    fn a_hostile_is_listed_only_once_a_member_perceives_it() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().state.insert("group", 1);
        assert_eq!(map_creatures(&w, &[hero], hero), [hero]);
        w.get_mut(hero).unwrap().creature.perceived.push(foe);
        assert_eq!(map_creatures(&w, &[hero], hero), [foe, hero]);
    }

    /// A member's listing comes before the creatures it perceives, and a creature a script showed as an ally on the map is
    /// listed though it is not hostile (`ShowAsAllyOnMap` 364 sets +0xCB4; 0x00633FC5).
    #[test]
    fn each_member_is_followed_by_what_it_perceives_and_an_ally_flag_lists_a_friend() {
        use crate::vm::value::Value;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        let foe = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(10.0, 0.0, 0.0));
        let friend = w.add(ObjectType::Creature, "g", "g", area, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(foe).unwrap().state.insert("group", 1);
        w.get_mut(hero).unwrap().creature.perceived = vec![foe, friend];
        assert_eq!(map_creatures(&w, &[hero, b], b), [hero, foe, b]);
        crate::combat::tests::call(
            &mut w,
            hero,
            SHOW_AS_ALLY_ON_MAP,
            &[Value::Object(friend), Value::Int(1)],
        );
        assert_eq!(map_creatures(&w, &[hero, b], b), [hero, foe, friend, b]);
    }

    /// What the party's Survival tracks is listed though no member perceives it, after the perceived hostiles and before
    /// the controlled creature (0x00634076), once each.
    #[test]
    fn a_creature_the_party_tracks_is_listed_without_being_perceived() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let far = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(40.0, 0.0, 0.0));
        let near = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(near).unwrap().state.insert("group", 1);
        w.get_mut(hero).unwrap().creature.perceived.push(near);
        w.tracked = vec![far, near];
        assert_eq!(map_creatures(&w, &[hero], hero), [near, far, hero]);
    }
}

#[cfg(test)]
mod framing_tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, PI};

    fn map() -> AreaMap {
        AreaMap {
            left: 100.0,
            right: 300.0,
            bottom: 50.0,
            top: 250.0,
            width: 1.0,
            height: 1.0,
            pixels: (400.0, 400.0),
            ..Default::default()
        }
    }

    /// 0x0060CA9A-0x0060CABD: x is (x - Left) / (Right - Left) times the map's width in pixels (+0x578).
    #[test]
    fn x_runs_from_left_to_right_across_the_maps_width() {
        let m = AreaMap {
            pixels: (400.0, 900.0),
            ..map()
        };
        assert_eq!(m.world_to_map_position(100.0, 150.0).0, 0.0);
        assert_eq!(m.world_to_map_position(300.0, 150.0).0, 400.0);
        assert_eq!(m.world_to_map_position(150.0, 150.0).0, 100.0);
    }

    /// 0x0060CABF-0x0060CADF: y is (y - Top) / (Bottom - Top) times the map's height (+0x57C): Top at pixel 0, north up the picture.
    #[test]
    fn y_runs_down_from_the_top_across_the_maps_height() {
        let m = AreaMap {
            pixels: (900.0, 400.0),
            ..map()
        };
        assert_eq!(m.world_to_map_position(200.0, 250.0).1, 0.0);
        assert_eq!(m.world_to_map_position(200.0, 50.0).1, 400.0);
        assert_eq!(m.world_to_map_position(200.0, 200.0).1, 100.0);
    }

    /// FSTP float at 0x0060CAB1 and 0x0060CAD1: the fraction is a float before the size multiplies it. 1/3 as a float times 5
    /// is the float above 5/3, where 5/3 itself rounds to the float below.
    #[test]
    fn the_fraction_is_rounded_to_a_float_before_the_size() {
        let m = AreaMap {
            left: 0.0,
            right: 3.0,
            top: 0.0,
            bottom: 3.0,
            pixels: (5.0, 5.0),
            ..map()
        };
        let (x, y) = m.world_to_map_position(1.0, 1.0);
        assert_eq!(x, (1.0f32 / 3.0) * 5.0);
        assert_eq!(x, 1.666_666_7);
        assert_ne!(x, 5.0f32 / 3.0);
        assert_eq!(y, x);
    }

    /// No branch in 0x0060CA10: places outside the rectangle go on past the picture's edges, not clamped.
    #[test]
    fn places_outside_the_rectangle_are_not_clamped() {
        let m = map();
        assert_eq!(m.world_to_map_position(-100.0, 450.0), (-400.0, -400.0));
        assert_eq!(m.world_to_map_position(500.0, -150.0), (800.0, 800.0));
    }

    /// The camera icon turns by the way the camera looks (read in the running game: looking along -x gives 90, along +x -90,
    /// along +y 0). The explore camera's yaw is the way from the pivot to the camera, so looking along +y is a yaw of -90 degrees.
    #[test]
    fn the_camera_icon_turns_with_the_way_the_camera_looks() {
        // Camera at -y of the pivot looks along +y.
        assert!(camera_orientation(-FRAC_PI_2).abs() < 1e-3);
        // Camera at +x looks along -x.
        assert!((camera_orientation(0.0) - 90.0).abs() < 1e-3);
        // Camera at -x looks along +x.
        assert!((camera_orientation(PI) + 90.0).abs() < 1e-3);
        // Camera at +y looks along -y: atan2's end.
        assert!((camera_orientation(FRAC_PI_2).abs() - 180.0).abs() < 1e-3);
    }

    /// The rim's arrow heading is worked out on the map's pixels, where y runs down the picture: a creature below the pivot on
    /// the picture (south) points down, 180 degrees, and one to the right 90.
    #[test]
    fn the_rims_heading_is_taken_in_the_pictures_pixels() {
        assert!((clamp_to_map_radius((0.0, 200.0), (0.0, 0.0), 1.0, 73.0).0.2 - 180.0).abs() < 1e-3);
        assert!((clamp_to_map_radius((200.0, 0.0), (0.0, 0.0), 1.0, 73.0).0.2 - 90.0).abs() < 1e-3);
    }

    /// The icon follows the creature and does not jump: a step of 1 m a tenth of a second at rest moves it a part of the way
    /// (at d/10 * 5 + 5 m/s, 0x006A9535: 5.5 m/s at 1 m), and a leap past 10 m is followed at once.
    #[test]
    fn an_icon_follows_the_creature_and_snaps_past_ten_metres() {
        let mut shown = None;
        // First sight: where it is.
        assert_eq!(update_map_icon_position(&mut shown, (0.0, 0.0), 0.1, false), (0.0, 0.0));
        let (x, y) = update_map_icon_position(&mut shown, (1.0, 0.0), 0.1, false);
        assert!((x - 0.55).abs() < 1e-4 && y == 0.0);
        // Paused: 10 m/s.
        let mut shown = Some((0.0, 0.0));
        let (x, _) = update_map_icon_position(&mut shown, (1.0, 0.0), 0.05, true);
        assert!((x - 0.5).abs() < 1e-4);
        // Over 10 m away: snapped. A long wait arrives, not overshoots.
        let mut shown = Some((0.0, 0.0));
        assert_eq!(
            update_map_icon_position(&mut shown, (10.5, 0.0), 0.01, false),
            (10.5, 0.0)
        );
        let mut shown = Some((0.0, 0.0));
        assert_eq!(update_map_icon_position(&mut shown, (2.0, 0.0), 5.0, false), (2.0, 0.0));
        // A negative time shows the real place.
        let mut shown = Some((0.0, 0.0));
        assert_eq!(
            update_map_icon_position(&mut shown, (3.0, 0.0), -1.0, false),
            (3.0, 0.0)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::destination_tip;
    use super::plot_pin_area;
    use crate::World;
    use crate::vm::value::OBJECT_INVALID;
    use crate::{PlotData, root_plot_of};
    use std::sync::Arc;

    /// Fixture: the controlled creature's area id.
    const AREA: u32 = 77;

    /// `Journal::RebuildPlotDestinations` (0x006F20E0) and `RebuildPlotGivers` (0x006F2038) compare areas with the controlled creature's
    /// (`GetControlledCreatureAreaId` 0x0069D320): the player's creature is the one a new world controls.
    #[test]
    fn plot_pin_area_is_the_controlled_creatures() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = AREA;
        assert_eq!(plot_pin_area(&world), Some(AREA));
        assert_ne!(plot_pin_area(&world), Some(OBJECT_INVALID));
    }

    fn plot(resref: &str, name: u32, entry_type: i32, parent: &str) -> Arc<PlotData> {
        Arc::new(PlotData {
            guid: resref.to_owned(),
            resref: resref.to_owned(),
            name,
            entry_type,
            parent: parent.to_owned(),
            ..PlotData::default()
        })
    }

    fn finder(n: &str) -> Option<Arc<PlotData>> {
        match n {
            "group" => Some(plot("group", 1, 14, "")),
            "quest" => Some(plot("quest", 2, 1, "group")),
            "sub" => Some(plot("sub", 3, 12, "quest")),
            "other" => Some(plot("other", 4, 1, "")),
            _ => None,
        }
    }

    fn root(guid: &str) -> (u32, String) {
        root_plot_of(&finder, guid)
    }

    fn text(n: u32) -> String {
        format!("t{n}")
    }

    fn guids(g: &[&str]) -> Vec<String> {
        g.iter().map(|s| (*s).to_owned()).collect()
    }

    /// 0x006F22A7: a sub-plot's pins are active by, and named for, its topmost non-group ancestor.
    #[test]
    fn rebuild_plot_destinations_uses_the_root_plot() {
        assert_eq!(
            destination_tip(&guids(&["sub"]), "quest", &root, &text),
            ("t2".into(), true)
        );
        assert_eq!(
            destination_tip(&guids(&["sub"]), "sub", &root, &text),
            ("t2".into(), false)
        );
    }

    /// 0x006F22B6: the first GUID sets the tooltip even where it has no plot.
    #[test]
    fn rebuild_plot_destinations_names_the_first_guid_even_unfound() {
        assert_eq!(
            destination_tip(&guids(&["none"]), "quest", &root, &text),
            (text(u32::MAX), false)
        );
    }

    /// 0x006F2339: the walk stops at the first match.
    #[test]
    fn rebuild_plot_destinations_stops_at_the_first_match() {
        assert_eq!(
            destination_tip(&guids(&["quest", "sub"]), "quest", &root, &text),
            ("t2".into(), true)
        );
        assert_eq!(
            destination_tip(&guids(&["other", "quest", "sub"]), "quest", &root, &text),
            ("t2".into(), true)
        );
    }

    /// 0x006F2332: the compare is exact, and an empty active name matches a GUID with no root (0x006F2339).
    #[test]
    fn rebuild_plot_destinations_compares_exactly_and_empty_matches_empty() {
        assert!(!destination_tip(&guids(&["quest"]), "QUEST", &root, &text).1);
        assert_eq!(
            destination_tip(&guids(&["none"]), "", &root, &text),
            (text(u32::MAX), true)
        );
        assert!(!destination_tip(&guids(&["quest"]), "", &root, &text).1);
    }
}

#[cfg(test)]
mod gui_host_tests {

    /// `CCCreature::UpdateMapIconPosition` 0x006A9480 at 0x006A9535: unpaused, the icon's speed is d/10 * 5 + 5 (the FMUL
    /// at 0x006A9545 is `DC C9`, ST1 = ST1 * ST0), 6 m/s at 2 m.
    #[test]
    fn update_map_icon_position_0x006a9480_unpaused_speed_is_half_the_distance_plus_five() {
        let mut shown = Some((0.0, 0.0));
        let (x, _) = crate::panels::map::update_map_icon_position(&mut shown, (2.0, 0.0), 0.1, false);
        // t = speed * dt / d = 6 * 0.1 / 2.
        assert!((x - 0.6).abs() < 1e-4);
    }
}
