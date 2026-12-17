use super::AreaMap;
use crate::world::World;
use std::collections::HashMap;

/// The minimap's rim radius (the float 0x00B03724, passed for the Minimap scene by 0x00610D50; the full map passes 0).
pub(super) const MINIMAP_RADIUS: f32 = 73.0;

/// What the radius is widened by before the rim clamps (the double 5.0 at 0x00B02CD0, `FADD` at 0x0060BE9D).
const MAP_RIM_SLACK: f32 = 5.0;

/// Degrees per radian of the rim arrow's heading (the double at 0x00B02CC8, `FMUL` at 0x0060BEFF): its bytes are
/// 0x404CA5DC0D03CF26, 180 over the float pi (57.29577791868205), not the float nearest 180/pi.
const MAP_RIM_DEGREES_PER_RADIAN: f64 = 180.0 / std::f32::consts::PI as f64;

/// The turn added to the rim arrow's heading (the double 90.0 at 0x00B02CC0, `FADD` at 0x0060BF0D).
const MAP_RIM_HEADING_TURN: f32 = 90.0;

/// `DragonAgeGUISystem::ClampToMapRadius` (0x0060BDE0), in the map's pixels as 0x00610D50 calls it: a place `p` against
/// the centre `c` (the camera's pivot). The distance is multiplied by the area's scale (+0x574, what the minimap told
/// it: `Area.OnMinimapScaleChanged`) and, if it is under the radius plus 5, the place is where it is, inside, and its
/// heading is 0 (the icon's own rotation: a creature's facing is not sent). Else it is put on the rim, `c + (p - c) *
/// radius / distance`, with the heading `atan2(dy, dx)` in degrees (57.295776) plus 90 for its arrow, and not inside. A
/// radius of 0 or less keeps the place, inside (the full map passes 0).
///
/// The exe's precision: every x87 step is a float's, the game thread's x87 rounding to 24 bits (the device made without
/// D3DCREATE_FPU_PRESERVE, `D3DDriver::ChooseBehaviorFlags` 0x00865610). So the radius plus 5 is rounded before the
/// compare (`FADD` at 0x0060BE9D: 2^24 + 5 is 2^24 + 4), and the rim's `x - cx` (`FSUBR` at 0x0060BEB6) is the `SUBPS`
/// difference (0x0060BE4B) the distance was taken from; the heading's atan2 takes the float differences, and its
/// product with the double degrees factor is rounded once.
pub fn clamp_to_map_radius(p: (f32, f32), c: (f32, f32), scale: f32, radius: f32) -> ((f32, f32, f32), bool) {
    if radius.is_nan() || radius <= 0.0 {
        return ((p.0, p.1, 0.0), true);
    }
    // SUBPS 0x0060BE4B: the differences in floats.
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    let distance = ground_distance(dx, dy) * scale;
    // 0x0060BE97-0x0060BEA6: clamped when radius + 5 <= distance, or unordered.
    if radius + MAP_RIM_SLACK > distance {
        return ((p.0, p.1, 0.0), true);
    }
    let heading = (f64::from(dy).atan2(f64::from(dx)) as f32 as f64 * MAP_RIM_DEGREES_PER_RADIAN) as f32;
    (
        (
            dx / distance * radius + c.0,
            dy / distance * radius + c.1,
            heading + MAP_RIM_HEADING_TURN,
        ),
        false,
    )
}

/// The square root of dx*dx + dy*dy (and the square of a zero z), each step a float's at the game thread's single
/// precision (`ClampToMapRadius` 0x0060BDE0; `UpdateMapIconPosition`'s `Dot` and `sqrtf`, 0x006A94C9-0x006A94F4).
fn ground_distance(dx: f32, dy: f32) -> f32 {
    (dx * dx + dy * dy).sqrt()
}

/// The camera icon's turn, the first three floats' third (`UpdateSharedMapCreatures` 0x00610D50 sends
/// `GameModeExplore:: s_cameraOrientationY`, which `GameModeExplore::UpdateCamera` 0x0070B6C0 sets to `Quaternion::Yaw`
/// 0x004EE310 of the camera's orientation, in degrees): the way the camera looks, 0 along +y and 90 along -x, from the
/// explore camera's `yaw`, the way from the pivot to the camera in radians from +x toward +y (read in play: looking
/// along -x gives 90, along +x -90). The movie turns the cone by its negative. `Quaternion::Yaw` is `Vector3::ToAngle`
/// (0x004EE570) of the orientation's y axis, the way the camera looks: from the camera to the pivot, the negation of
/// `yaw`'s way.
pub fn camera_orientation(yaw: f32) -> f32 {
    let (sin, cos) = yaw.sin_cos();
    crate::math::Vec3::new(-cos, -sin, 0.0).to_angle()
}

/// The icon's speed while the game is paused, m/s (`CCCreature::UpdateMapIconPosition` 0x006A9480, the constant 10.0).
const MAP_ICON_PAUSED_SPEED: f32 = 10.0;
/// The distance the unpaused speed is taken in tenths of (0x006A9535, FDIV 10.0).
const MAP_ICON_SPEED_DIVISOR: f32 = 10.0;
/// The factor on those tenths, which is also added to the product (0x006A953F: FLD 5.0; 0x006A9545 `DC C9`, FMUL
/// ST1,ST0, multiplies the tenths in ST1 by it; 0x006A9547 FADDP adds the 5.0 left in ST0).
const MAP_ICON_SPEED_FACTOR: f32 = 5.0;
/// The distance past which the icon snaps to the real place, m (the float at 0x00B0F298, compared at 0x006A94FE).
const MAP_ICON_SNAP_DISTANCE: f32 = 10.0;

/// `CCCreature::UpdateMapIconPosition` (0x006A9480): the place a creature's map icon is drawn at (its +0xD10) follows
/// its real one (+0x120), so a step does not jump. Past 10 m it snaps. Else it moves toward it by `speed * dt /
/// distance` of the way, at 10 m/s while the game is paused, else `distance / 10 * 5 + 5` m/s (0x006A9535 to
/// 0x006A9547). `dt` is the time since the batch was last built (`DragonAgeGUISystem` +0x158); a negative one gives the
/// real place and leaves the icon's place as it was (0x006A95B3).
///
/// Every step is a float's, the game thread's x87 rounding to 24 bits (0x00865610): the distance is [`ground_distance`]
/// (0x006A94C9-0x006A94F4), the speed's quotient, product and sum (0x006A9535-0x006A9549) and the share `speed * dt /
/// distance`, then 1 at or above 1, 0 at or below 0 or NaN (a zero distance with dt 0, 0x006A9558-0x006A9583). The step is `Vector3::Lerp` (0x005B0DB0) from the icon's place to the real one
/// by that share.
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
    // SUBPS at 0x006A94BF: the icon's place less the real one, each a float.
    let distance = ground_distance(from.0 - actual.0, from.1 - actual.1);
    let now = if distance > MAP_ICON_SNAP_DISTANCE {
        actual
    } else {
        // 0x006A9535: FLD d, FDIV 10.0, FLD 5.0, then `DC C9` (FMUL ST1,ST0: ST1 = d/10 * 5) and FADDP (+ the 5.0 in
        // ST0).
        let speed = if paused {
            MAP_ICON_PAUSED_SPEED
        } else {
            distance / MAP_ICON_SPEED_DIVISOR * MAP_ICON_SPEED_FACTOR + MAP_ICON_SPEED_FACTOR
        };
        let share = speed * dt / distance;
        let t = if share >= 1.0 {
            1.0
        } else if share > 0.0 {
            share
        } else {
            0.0
        };
        let v = crate::math::Vec3::new(from.0, from.1, 0.0).lerp(crate::math::Vec3::new(actual.0, actual.1, 0.0), t);
        (v.x, v.y)
    };
    *shown = Some(now);
    now
}

/// The minimap's batch is built at most every 1/15 s (the float `0.06666667` at 0x00B01EEC, which
/// `UpdateSharedMapCreatures` compares the accumulated time with at 0x00610E87); the full map's at each call, which is
/// its show.
const MINIMAP_PERIOD: f32 = 0.066_666_67;

/// The time `GUIMap::OnShow` (0x0072F410) passes `UpdateSharedMapCreatures` when the full map is shown (the float -1.0
/// at 0x00AE2E00): the accumulator it leaves is negative, so the icons are drawn at the creatures' own places and do
/// not move.
pub const MAP_ON_SHOW_DT: f32 = -1.0;

/// `DragonAgeGUISystem::UpdateSharedMapCreatures` (0x00610D50): whether a map scene's call builds and sends the batch,
/// and with what step for the icons. The call's `dt` is added to the GUI system's accumulator (+0x158, rounded to a
/// float at 0x00610E79) on every call; the Minimap scene (0x2A) goes on only once it holds `MINIMAP_PERIOD` (an
/// unordered sum does not, 0x00610E8F), any other scene always. The batch's icons step by the accumulator as it stands
/// (`UpdateMapIconPosition` is passed +0x158, 0x0061108F), and it is zeroed after the batch is sent (0x006114C6),
/// whichever scene sent it. The accumulator is the GUI system's, so a movie made again (an area's load) starts on it as
/// it stands.
///
/// Left: the exe returns before the add when the scene has no movie (`Scene`, then `ScaleformManager::FindMovie`,
/// 0x00610E46-0x00610E6A). Whether a movie is there is the host's to know, and its movie starts frames after its scene
/// is shown, where the exe's is loaded before `GUIMap::OnShow`: so the call is made whatever the movie, and the host
/// holds the batch built until the movie has started (the app's gui.rs). While the minimap has no movie (the HUD
/// closed) the icons keep following their creatures, where the exe's stay and catch up over the first batches after.
/// The Minimap scene's other gate, the GUI system's `MinimapOpen` byte (+0x148, 0x00610E2B), is 1 from the constructor
/// and never cleared.
pub fn shared_map_batch_due(accumulated: &mut f32, dt: f32, minimap: bool) -> Option<f32> {
    *accumulated += dt;
    // 0x00610E8F: C0 is set below the period and by an unordered compare.
    if minimap && (accumulated.is_nan() || *accumulated < MINIMAP_PERIOD) {
        return None;
    }
    Some(std::mem::take(accumulated))
}

/// The creatures the maps list, as `CCParty::UpdateHostileIndicators` (0x00633E10) builds them: walking the active
/// party in its order, each member that exists and is not the controlled creature (`CCCreature::IsControlled`
/// 0x006A7D30) is listed (no test for a repeat), then each creature that member perceives
/// (`ForScript_GetPerceivedCreatureList` 0x006B3330 with the filter 0), once each, when it is hostile to that member
/// (`IsHostileTo` 0x006A2B80) or has been shown as an ally on the map (creature +0xCB4, the script `ShowAsAllyOnMap`,
/// 364; `GetMinimapFlags` 0x006A4270 reads it as flag 4); then the party's tracked set (party +0x418, Survival's: every
/// entry not yet listed, hostile or not, in the set's id order, 0x00634076), then the controlled creature last
/// (`GUIMap::OnShow` 0x0072F410 appends it as that function does, and the exe's own call hands the GUI a list of the
/// controlled id alone). A creature no member perceives is not listed, hostile or not: a sleeper out of sight shows no
/// dot.
pub fn map_creatures(w: &crate::world::World, members: &[u32], controlled: u32) -> Vec<u32> {
    let mut list = Vec::with_capacity(members.len() + 1);
    for &m in members {
        let Some(p) = w.creature(m) else { continue };
        if m != controlled {
            list.push(m);
        }
        for c in p.perception.perceived() {
            let ally = w.creature(c).is_some_and(|c| c.ally_marker.show_as_ally_on_map);
            if (crate::game::combat::hostile_to(w, m, c) || ally) && !list.contains(&c) {
                list.push(c);
            }
        }
    }
    // The tracked set is added with no test (a neutral gets no flag of `GetMinimapFlags`, so it is listed and not
    // drawn).
    let tracked_start = list.len();
    for &c in &w.tracking().tracked {
        if !list.contains(&c) {
            list.push(c);
        }
    }
    list[tracked_start..].sort_unstable();
    list.push(controlled);
    list
}

/// The batch a map scene's movie is given (`SharedLibrary.SharedMap.BatchCreatureIDs`,
/// `...BatchCreaturePositionsOrientations`, `...BatchCreatureFlags`), as `UpdateSharedMapCreatures` builds it: an id,
/// three floats (x, y, turn in the map's pixels) and flags for each element. `serial` numbers it among the builds
/// ([`SharedMapBatches::update`]), so the host sends each batch once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Built {
    pub ids: Vec<i32>,
    pub positions: Vec<f32>,
    pub flags: Vec<i32>,
    pub serial: u64,
}

/// The GUI system's batches for the map scenes (`UpdateSharedMapCreatures` 0x00610D50): the accumulator the two scenes
/// share (+0x158, [`shared_map_batch_due`]) and the count of batches built, which numbers each ([`Built::serial`]).
#[derive(Clone, Debug, Default)]
pub struct SharedMapBatches {
    since: f32,
    built: u64,
}

impl SharedMapBatches {
    /// A call of `UpdateSharedMapCreatures` (0x00610D50) for a scene, `dt` on: where a batch is due
    /// ([`shared_map_batch_due`]), `build` makes it from the step and it is numbered as a new one. The exe sends every
    /// batch it builds (the three `SetVariableArray` calls) and calls the minimap's `UpdateMinimap` after each, whether
    /// or not it repeats the one before, so the movie lays itself out within a period of anything it reads changing:
    /// its batch, or the tokens it observes (the area's picture and extents, the pivot, the scale), which a movie made
    /// again by a load is told frames after its first batch. No batch is held back for repeating the last.
    pub fn update(&mut self, dt: f32, minimap: bool, build: impl FnOnce(f32) -> Built) -> Option<Built> {
        let step = shared_map_batch_due(&mut self.since, dt, minimap)?;
        let mut built = build(step);
        self.built = self.built.wrapping_add(1);
        built.serial = self.built;
        Some(built)
    }
}

/// The flag added to an element [`clamp_to_map_radius`] leaves inside the rim (`ADD dword ptr [EAX], 0x10` at
/// 0x00611234).
const MINIMAP_INSIDE: i32 = 0x10;

/// `DragonAgeGUISystem::UpdateSharedMapCreatures` (0x00610D50), the batch of one map scene, the Minimap (0x2A) or the
/// full map (0xF): element 0 is the camera (id 0, the pivot's place on the map, the way it looks, flags 0), then each
/// listed creature at its icon's place (`UpdateMapIconPosition` stepped by `dt`, the accumulator
/// [`shared_map_batch_due`] answers), put on the rim past it (`ClampToMapRadius` about the pivot with the area's
/// `scale`, radius `MINIMAP_RADIUS` for the minimap and 0 for the full map), with its id and `GetMinimapFlags`, plus
/// `MINIMAP_INSIDE` when inside the rim.
///
/// Left: an id `GetCreatureById` does not find keeps its element in the exe, with whatever the static arrays held there
/// (0x00611083-0x00611085). Both callers list creatures they have just found (`CCParty::UpdateHostileIndicators`
/// 0x00633E10, `GUIMap::OnShow` 0x0072F410), so no such element is sent in play; here the id is skipped. The client
/// finds only the creatures of the area it has loaded, which is the test on the area here.
///
/// `camera` is the explore camera's pivot and the way it looks (`GameModeExplore::s_cameraPivotPosition`,
/// `s_cameraOrientationY`).
pub fn update_shared_map_creatures(
    w: &World,
    map: &AreaMap,
    (pivot, look): ((f32, f32), f32),
    dt: f32,
    scale: f32,
    minimap: bool,
    shown: &mut HashMap<u32, Option<(f32, f32)>>,
) -> Built {
    let area = w.place(w.hero()).map(|h| h.area);
    let (px, py) = map.world_to_map_position(pivot.0, pivot.1);
    // 0x006110BB: the float 73 for the Minimap scene, else 0 (every place inside).
    let radius = if minimap { MINIMAP_RADIUS } else { 0.0 };
    let members = w.party_state().membership.active();
    let controlled = crate::game::party::selection::controlled(w.party_state());
    let creatures = map_creatures(w, members, controlled);
    let count = creatures.len() + 1;
    let mut b = Built {
        ids: Vec::with_capacity(count),
        positions: Vec::with_capacity(count * 3),
        flags: Vec::with_capacity(count),
        serial: 0,
    };
    b.ids.push(0);
    b.positions.extend([px, py, look]);
    b.flags.push(0);
    for id in creatures {
        let (Some(o), Some(here)) = (w.get(id), w.place(id)) else {
            continue;
        };
        if o.kind != crate::world::state::object::ObjectType::Creature || Some(here.area) != area {
            continue;
        }
        let at = update_map_icon_position(
            shown.entry(id).or_default(),
            (here.position.x, here.position.y),
            dt,
            w.paused(),
        );
        let (x, y) = map.world_to_map_position(at.0, at.1);
        // `GetMinimapFlags` (0x006A4270): hostile, in the party, shown as an ally (ShowAsAllyOnMap), the controlled
        // one. CALL 0x00611201 in 0x00610D50 (`UpdateSharedMapCreatures`).
        let flags = crate::world::creature::minimap::get_minimap_flags(w, id, controlled);
        // A scale the minimap has not told (0) makes every distance 0: inside.
        let ((cx, cy, heading), inside) = clamp_to_map_radius((x, y), (px, py), scale, radius);
        b.ids.push(id as i32);
        b.positions.extend([cx, cy, heading]);
        b.flags.push(if inside { flags + MINIMAP_INSIDE } else { flags });
    }
    b
}

#[cfg(test)]
#[path = "creatures_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "creature_list_tests.rs"]
mod creature_list_tests;
