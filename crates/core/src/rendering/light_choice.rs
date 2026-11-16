//! What chooses a mesh's lights: the scores `LightList::ChooseFor` (0x00463E40) sorts its candidates by, the room test in
//! front of them, the sun's share a figure eases to, and the colour a held light puts in its register. The group that
//! holds the chosen lights and fades them is [`crate::rendering::light_group::LightGroup`].
//!
//! - **The score.** A point light's (`ObjectNodePointLight::Score`, 0x0053D280; its reach is the getter 0x0053C870): with
//!   reach its radius plus the body's bounding radius, none past the reach or for a light failing the room test, else by
//!   its `Version`. A probe's (`ObjectNodeLightProbe::Score`, 0x0053D3E0): one over its distance (1e-5 at none), none
//!   failing the room test.
//! - **The room test** (0x0053D210): a light passes for an object in no room (-1), a light with no room (+0x188 null), the
//!   light's own room (+0x168), or a room in its room's list (CRoom +0xC0, which CRoom::vfunction4 reads from the room
//!   definition's EnvRoomLightVisList, 3164, at 0x005D3C73); an empty list passes nothing more, a list of the one entry -1
//!   everything.
//! - **The sun's share** (`LightState::EaseSun`, 0x0046A520): the share moves toward its target by at most the frame's
//!   time times the fade rate 4.0, at once the first time and where the layout changed.

use crate::math::Vec3;
use crate::rendering::light_group::{
    Candidate, FADE_RATE, LayoutStamp, LightGroup, LightLimits, LightsStamp, SeenLayout, SeenLights,
};

/// The figures' static lights a mesh takes (the state's +0x1F4, set by `LightState::Reset` 0x0046A4E0 at 0x0046A4F9).
pub const STATIC_LIGHTS: usize = 3;
/// The share of the sun left to a figure in the sun's shade (0x00AE7BD8).
pub const SHADED_SUN: f32 = 0.1;
/// A room's light list that passes every room: its one entry (`CMP dword ptr [...], -1` in 0x0053D210).
const EVERY_ROOM: i32 = -1;
/// The distance a probe's score divides by in place of 0 (the float at 0x00AF7D38, loaded at 0x0053D496 in
/// `ObjectNodeLightProbe::Score` 0x0053D3E0).
const PROBE_LEAST_DISTANCE: f32 = 1e-5;
/// The channels a Version 1 light's brightness is the mean of (`RefreshBrightness` 0x0053CE60: |r|, |g| and |b|).
const BRIGHTNESS_CHANNELS: f32 = 3.0;

/// A point light as its score reads it (`ObjectNodePointLight`): a layout's lamp or a figure's fill.
pub trait PointLightNode {
    /// Its place, in the space the body's centre is given in.
    fn position(&self) -> Vec3;
    /// `ObjectNodePointLight::Reach` (0x0053C870): its radius (+0x1B0) as stored.
    fn reach(&self) -> f32;
    /// Its `Version` (+0x197).
    fn version(&self) -> u8;
    /// `ObjectNodeLight::Color` (0x0053CD90): its rgb.
    fn color(&self) -> Vec3;
    /// Its intensity (+0x1B4): 1 from the constructor (`ObjectNodePointLight` 0x0053CCA0, `FLD1` at 0x0053CCFB), which a
    /// cutscene's SetLightIntensity (0x0053C880) writes.
    fn intensity(&self) -> f32;
    /// The room its layout was placed by (+0x168), none for a light with no room (+0x188 null).
    fn room(&self) -> Option<i32>;
}

/// Whether a light of `light_room` passes the room test for an object in `object_room` (0x0053D210), by the rooms' light
/// lists: `list_of` gives a room's EnvRoomLightVisList, none for a room that has no list.
pub fn room_passes<'a>(
    list_of: impl Fn(i32) -> Option<&'a [i32]>,
    light_room: Option<i32>,
    object_room: Option<i32>,
) -> bool {
    let (Some(object), Some(light)) = (object_room, light_room) else {
        return true;
    };
    if object == light {
        return true;
    }
    match list_of(light) {
        Some([EVERY_ROOM]) => true,
        Some(list) => list.contains(&object),
        None => false,
    }
}

/// `ObjectNodePointLight::Score` (0x0053D280): a light's score for a body of that centre and radius (0 is none). The
/// reach is the light's radius plus the body's, stored as a float (0x0053D2C4); the squared distance (`SUBPS` at
/// 0x0053D2C8, the squares summed and stored as a float, 0x0053D2EC) past the squared reach (stored as a float,
/// 0x0053D2FE; a NaN compares as within, `TEST AH, 0x5` / `JP` at 0x0053D30A) scores none (0x0053D30F). Within, d is the
/// root of the squared distance (`Math::FastSqrtNoRefine` 0x0053CA20: a bare `RSQRTSS` times the square, 0 at 0 or less;
/// the exact root here) and by the Version (+0x197):
/// - 0: |intensity| * (reach - d), each stored as a float (0x0053D35F-0x0053D37F);
/// - 1: (reach - d) * (1 / reach), stored as a float, times |intensity| * brightness (0x0053D390-0x0053D3CA; 1 / reach is
///   `Math::ReciprocalNR` 0x004CB490, `RCPSS` with a Newton step returned as a float, 0x004CB4B7: the exact reciprocal
///   here, as a float), brightness being the mean of the colour's
///   |r|, |g| and |b| stored as a float (RefreshBrightness 0x0053CE60, which `LightList::RefreshBrightness` 0x00462790
///   runs over the level's lists each frame from `BeginUpdate` 0x00462800; here it is read where the score is);
/// - another leaves the stored score (+0x184) alone (0x0053D38E), and a node of such a Version only ever stores the none
///   of a body out of reach or failing the room test: 0.
///
/// The room test (0x0053D210) in front of the Version is [`candidates`]'s, on the one room. The second room the exe tries
/// where the first fails (0x0053D32D-0x0053D33F, skipped at -1) is not ported: `ChooseForMoving` (0x00464560) passes -1
/// in each of its calls, and `ChooseForLevel` (0x00464310) passes -1 too (0x00464360) but for a renderable whose owner
/// (slot +0x38) has the flag 0x100000 (0x0046437E), whose slot +0x178 then gives both rooms (0x0046439B); the level's
/// props choose through [`candidates`] with the one room.
pub fn point_light_score(light: &impl PointLightNode, at: Vec3, size: f32) -> f32 {
    let reach = light.reach() + size;
    let squared = light.position().distance_squared(at);
    if squared > reach * reach {
        return 0.0;
    }
    let d = f64::from(squared).sqrt() as f32;
    let intensity = light.intensity().abs();
    match light.version() {
        0 => intensity * (reach - d),
        1 => {
            let reciprocal = 1.0 / reach;
            let share = ((f64::from(reach) - f64::from(d)) * f64::from(reciprocal)) as f32;
            let colour = light.color().to_array().map(|c| f64::from(c.abs()));
            let brightness = ((colour[0] + colour[1] + colour[2]) / f64::from(BRIGHTNESS_CHANNELS)) as f32;
            (f64::from(intensity) * f64::from(brightness) * f64::from(share)) as f32
        }
        _ => 0.0,
    }
}

/// The candidates `LightList::ChooseFor` (0x00463E40) takes of `lights` for a body of that centre and radius in that
/// room: every light, with the score it has for the body (0 for one that fails the room test, 0x0053D210).
pub fn candidates<'a, L: PointLightNode>(
    lights: &[L],
    list_of: impl Fn(i32) -> Option<&'a [i32]>,
    at: Vec3,
    size: f32,
    room: Option<i32>,
) -> Vec<Candidate> {
    lights
        .iter()
        .enumerate()
        .map(|(id, light)| Candidate {
            id,
            version: light.version(),
            score: if room_passes(&list_of, light.room(), room) {
                point_light_score(light, at, size)
            } else {
                0.0
            },
            marked: false,
        })
        .collect()
}

/// The lights a fresh group of `capacity` (the static list's limit, [`crate::rendering::light_group::apply_quality`]) chooses
/// (`LightList::ChooseFor`, [`LightGroup::choose_for`]), best first: sorted by `LightBefore` (0x00461EB0, std::sort 0x00463B40), marked first (a cutscene model's lamps; none here),
/// then the lower Version, then the higher score. Exact ties keep the list's order here; the engine's std::sort leaves
/// them in an order of its own. The level's props (`ChooseForLevel`) and a figure's mesh (`ChooseForMoving`) choose
/// through it alike.
pub fn choose<'a, L: PointLightNode>(
    lights: &[L],
    list_of: impl Fn(i32) -> Option<&'a [i32]>,
    at: Vec3,
    size: f32,
    room: Option<i32>,
    capacity: usize,
) -> Vec<usize> {
    let mut group = LightGroup::new(capacity);
    group.choose_for(&candidates(lights, list_of, at, size, room), false, 0.0);
    group.slots().iter().map(|slot| slot.id).collect()
}

/// `ObjectNodeLightProbe::Score` (0x0053D3E0): a probe's score for a body at `at`, one over its distance. The distance is
/// the root (`Math::FastSqrt` 0x0052CFF0, `RSQRTSS` with a Newton step; the exact root here) of the squared distance
/// (`SUBPS` at 0x0053D44D, the squares summed and stored as a float, 0x0053D472), stored as a float; a distance of
/// exactly 0 is taken as [`PROBE_LEAST_DISTANCE`] (`TEST AH, 0x44` / `JP` at 0x0053D491, 0x0053D496), any other as it is.
/// The reciprocal is `RCPSS` with a Newton step (0x0053D4A6-0x0053D4C1), exact here.
///
/// The room test (0x0053D210) in front of it is [`nearest_probe`]'s, on the one room: a probe that fails it is left out
/// of the choice, where the exe stores it a score of 0 (0x0053D411) that `ChooseFor` does not count (0x00463FF9). The
/// second room the exe tries when the first fails (0x0053D400) is left as [`point_light_score`]'s is: -1 from
/// `ChooseForMoving` (0x00464560), and from `ChooseForLevel` (0x00464310) one only for a renderable whose owner has the
/// flag 0x100000 (0x0046437E), given by the owner's slot +0x178 (0x0046439B).
pub fn light_probe_score(place: Vec3, at: Vec3) -> f32 {
    let d = place.distance(at);
    let d = if d == 0.0 { PROBE_LEAST_DISTANCE } else { d };
    1.0 / d
}

/// Of the probes (each its place and its room), the one of the best score (`ObjectNodeLightProbe::Score`, 0x0053D3E0: one
/// over the distance, none failing the room test) for a body at `at` in `room`, as ChooseForMoving and ChooseForLevel
/// (0x00464310) choose their probe group (+0x20) from the probes (+0x3C). Of equal scores the first stays.
pub fn nearest_probe<'a>(
    probes: impl IntoIterator<Item = (Vec3, Option<i32>)>,
    list_of: impl Fn(i32) -> Option<&'a [i32]>,
    at: Vec3,
    room: Option<i32>,
) -> Option<usize> {
    probes
        .into_iter()
        .enumerate()
        .filter(|(_, (_, probe_room))| room_passes(&list_of, *probe_room, room))
        .map(|(i, (place, _))| (light_probe_score(place, at), i))
        .fold(None, |best: Option<(f32, usize)>, (s, i)| match best {
            Some((b, _)) if b >= s => best,
            _ => Some((s, i)),
        })
        .map(|(_, i)| i)
}

/// The candidates `LightList::ChooseFor` (0x00463E40) takes of the probes (each its place and its room) for a body at `at`
/// in `room`: every probe, with its score ([`light_probe_score`]; 0 for one failing the room test, 0x0053D411). The probes
/// are of one kind, so their `Version` (+0x197) orders none before another: 0 here.
pub fn probe_candidates<'a>(
    probes: impl IntoIterator<Item = (Vec3, Option<i32>)>,
    list_of: impl Fn(i32) -> Option<&'a [i32]>,
    at: Vec3,
    room: Option<i32>,
) -> Vec<Candidate> {
    probes
        .into_iter()
        .enumerate()
        .map(|(id, (place, probe_room))| Candidate {
            id,
            version: 0,
            score: if room_passes(&list_of, probe_room, room) {
                light_probe_score(place, at)
            } else {
                0.0
            },
            marked: false,
        })
        .collect()
}

/// A held light's colour register in `LightState::Fill` (0x0046B260, 0x0046B47A-0x0046B4DB and 0x0046B5FF-0x0046B660):
/// the light's flicker (+0x1BC) times its intensity (+0x1B4), that times its slot's fade weight (`LightSlot::Weight`
/// 0x0046A470), and each of its rgb (`ObjectNodeLight::Color` 0x0053CD90) times that one factor.
pub fn register_colour(rgb: Vec3, flicker: f32, intensity: f32, weight: f32) -> Vec3 {
    rgb * (flicker * intensity * weight)
}

/// `LightState::EaseSun` (0x0046A520): a figure's share of the sun (the state's +0x200) moved toward `target` by at most
/// the frame's time times the fade rate (4.0, 0x00BF29AC), and set to it at once where the layout changed or the state
/// has no share yet (`was` none). The move is the gap to the target (target - share, 0x0046A540) cut to the step
/// (0x0046A570), signed as the gap (+1 at a gap of 0 or more, 0x0046A583) and added to the share (0x0046A5AC), so a
/// share within a step of its target lands on share + gap, each sum rounded to a float as the exe stores it.
pub fn ease_sun(was: Option<f32>, at_once: bool, target: f32, step: f32) -> f32 {
    match was {
        Some(was) if !at_once => {
            let gap = target - was;
            let moved = gap.abs().min(step * FADE_RATE);
            was + if gap >= 0.0 { moved } else { -moved }
        }
        _ => target,
    }
}

/// A light subset's first entry that lets the sun in (`CMP dword ptr [EAX], -1` at 0x00462491).
pub const SUBSET_LETS_SUN_IN: u32 = u32::MAX;

/// The sun a light state is given by `SetSunOf`: its eased share (+0x200), and the direction and colour handed to
/// `LightState::SetSun` (0x0046BB80).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunOf {
    pub share: f32,
    pub direction: Vec3,
    pub colour: Vec3,
}

/// `LightManagerDefault::SetSunOf` (0x00462470): a light state's share of the sun eased (`EaseSun` 0x0046A520) toward
/// 1, or toward [`SHADED_SUN`] where the sun can be occluded (the manager's +0x120, EnvAreaSunlightCanBeOccludedChar)
/// and the state has a light subset (`LightSubsetOf` 0x004622C0) that is empty or does not start with
/// [`SUBSET_LETS_SUN_IN`]; then the sun handed on: the direction as given, the colour's rgb times the eased share.
///
/// Left: the colour's w, handed on unscaled (0x004624D9): the figures' sun colour is held as rgb alone and the sun
/// register's w is written as 1 by the caller. A level object's call is [`choose_for_level`]'s (`ChooseForLevel`
/// 0x00464310).
pub fn set_sun_of(
    was: Option<f32>,
    at_once: bool,
    occludable: bool,
    subset: Option<&[u32]>,
    direction: Vec3,
    colour: Vec3,
    step: f32,
) -> SunOf {
    let shaded = occludable && subset.is_some_and(|s| s.first() != Some(&SUBSET_LETS_SUN_IN));
    let target = if shaded { SHADED_SUN } else { 1.0 };
    let share = ease_sun(was, at_once, target, step);
    SunOf {
        share,
        direction,
        colour: colour * share,
    }
}

/// The subset a figure is shaded by: the one a cut set on its model (`Actor::SetModelPlace` 0x007CF450; -1,
/// `GetLightSubset` 0x00A49010's no subset, is none), else the walk grid's under it (`LightSubsetOf` 0x004622C0).
pub fn light_subset_of(held: Option<i32>, under: impl FnOnce() -> Option<usize>) -> Option<usize> {
    match held {
        Some(index) => usize::try_from(index).ok(),
        None => under(),
    }
}

/// A level object's light state (`LightState`, the one its renderable's slot +0x68 gives `ChooseForLevel` 0x00464310): its
/// four groups, its share of the sun and the manager's stamps it last saw.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelLight {
    /// The dynamic (effect) lights, chosen from the level's dynamic list (+0xC) into the state's +0x0.
    pub dynamic: LightGroup,
    /// The static lamps, from the level's static list (+0x24) into +0x10.
    pub statics: LightGroup,
    /// The probe, from the probes' list (+0x3C) into +0x20.
    pub probes: LightGroup,
    /// The ambient light, from the ambient list (+0x54) into +0x30: chosen only for a prop.
    pub ambient: LightGroup,
    /// The share of the sun (+0x200), none until the first choice.
    sun: Option<f32>,
    /// The lights stamp last seen (+0x210).
    seen_lights: SeenLights,
    /// The layout stamp last seen (+0x214).
    seen_layout: SeenLayout,
}

impl LevelLight {
    /// A new state (`LightState` 0x0046C440): every group empty, held to its list's limit, no stamp seen.
    pub fn new(limits: LightLimits) -> Self {
        Self {
            dynamic: LightGroup::new(limits.dynamic),
            statics: LightGroup::new(limits.statics),
            probes: LightGroup::new(limits.probes),
            ambient: LightGroup::new(limits.ambient),
            sun: None,
            seen_lights: SeenLights::default(),
            seen_layout: SeenLayout::default(),
        }
    }
}

/// The light manager's two stamps `ChooseForLevel` (0x00464310) reads: the layout's (+0xD4, 0x0046434E) and the lights'
/// (+0xD0, 0x00464417), each 1 from the constructor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LevelStamps {
    pub layout: LayoutStamp,
    pub lights: LightsStamp,
}

/// The candidates of each of the level's lists for the body this frame, scored as `LightList::ChooseFor` (0x00463E40)
/// scores them: the dynamic list (+0xC, its owner-flag test in front of the score is the caller's), the static lamps
/// (+0x24, its light-subset filter of CanBeOccluded lamps the caller's), the probes (+0x3C) and the ambient lights (+0x54).
#[derive(Clone, Copy, Debug, Default)]
pub struct LevelCandidates<'a> {
    pub dynamic: &'a [Candidate],
    pub statics: &'a [Candidate],
    pub probes: &'a [Candidate],
    pub ambient: &'a [Candidate],
}

/// The sun `ChooseForLevel` hands `SetSunOf` (0x00462470): the manager's level sun (direction +0xF0, colour +0x100, from
/// `ChooseLightsOf` 0x004654E0), whether it can be occluded (+0x120), and the light subset under the object
/// (`LightSubsetOf` 0x004622C0, none while the manager's switch is off).
#[derive(Clone, Copy, Debug)]
pub struct LevelSun<'a> {
    pub occludable: bool,
    pub subset: Option<&'a [u32]>,
    pub direction: Vec3,
    pub colour: Vec3,
}

/// `LightManagerDefault::ChooseForLevel` (0x00464310): a level object's lights for this frame, and the sun it is given.
///
/// - At once where the state has not seen the manager's layout stamp (+0x214 against +0xD4, `SETNZ` at 0x0046435B).
/// - The sun: `SetSunOf` (0x00462470, [`set_sun_of`]) with the subset only for a `prop` (0x004643AC, the subset else none).
/// - The dynamic group is chosen every call (CALL 0x00463E40 at 0x0046445F).
/// - The lights are to be chosen afresh where at once or the manager's lights stamp is not the one the state saw (+0x210
///   against +0xD0, 0x0046440A-0x00464424). Then, or where the object is not `still` (its renderable's slot +0x78 answering
///   false, 0x00464464), the static lamps and the probe are chosen (0x004644B9, 0x004644E6); else their fades only are
///   advanced (`AdvanceLightGroupFades` 0x00461F20, 0x0046447A and 0x00464487), never forced: the at-once flag they are
///   handed is false wherever the lights are not chosen afresh. INFERRED: the slot's answer is read as the object
///   standing still; the function settles only that a true answer keeps the lamps and probe held.
/// - A `prop` (its owner flagged 0x10000, which `ChooseLightsOf` hands as both its last arguments) has its ambient group
///   chosen where the lights are to be chosen afresh (0x00464520), else its fades advanced (0x0046452F); any other object's
///   ambient group is left alone (0x004644EF).
/// - The state then takes the manager's lights and layout stamps (0x00464534-0x00464546).
///
/// Left: a renderable with no light state (slot +0x68 null, 0x00464330) and the skip of a state whose +0x218 is the
/// manager's frame count (+0xD8, 0x0046433C), a field this function never writes: both are the caller's, which holds the
/// state and calls once for it. The second room of an owner flagged 0x100000 (0x0046437E) is [`point_light_score`]'s
/// left. The bounds (`BoundsOf` 0x00462520) and the room (slot +0x6C) are in the candidates' scores, the caller's.
pub fn choose_for_level(
    state: &mut LevelLight,
    LevelStamps { layout, lights }: LevelStamps,
    candidates: LevelCandidates<'_>,
    sun: LevelSun<'_>,
    still: bool,
    prop: bool,
    step: f32,
) -> SunOf {
    let at_once = state.seen_layout.at_once(layout);
    let subset = sun.subset.filter(|_| prop);
    let given = set_sun_of(
        state.sun,
        at_once,
        sun.occludable,
        subset,
        sun.direction,
        sun.colour,
        step,
    );
    state.sun = Some(given.share);
    let afresh = at_once || state.seen_lights.changed(lights);
    state.dynamic.choose_for(candidates.dynamic, at_once, step);
    if still && !afresh {
        // The force handed on is the at-once flag (EBX at 0x00464472), false here.
        state.statics.advance_fades(at_once, step);
        state.probes.advance_fades(at_once, step);
    } else {
        state.statics.choose_for(candidates.statics, at_once, step);
        state.probes.choose_for(candidates.probes, at_once, step);
    }
    if prop {
        if afresh {
            state.ambient.choose_for(candidates.ambient, at_once, step);
        } else {
            state.ambient.advance_fades(at_once, step);
        }
    }
    state.seen_lights.see(lights);
    given
}

/// A mesh node's kind, what a renderable's slot +0x1C answers for it (`CMP EAX, 0x1` at 0x004654F4 in `ChooseLightsOf`
/// 0x004654E0; the same 1 `Object::SetTextureVariant` 0x005459E0 knows a mesh node by, 0x00545A48).
pub const RENDERABLE_MESH: u32 = 1;
/// The third kind that takes lights: a renderable whose slot +0x1C answers 8 is lit as a mesh is (`CMP EAX, 0x8` at
/// 0x004654FE, falling into the same flag test at 0x00465507).
pub const RENDERABLE_KIND_8: u32 = 8;
/// A cloth node's kind (`CMP EAX, 0xa` at 0x004654F9; `ObjectNodeCloth::GetKind` 0x00564940 answers it).
pub const RENDERABLE_CLOTH: u32 = 10;
/// The renderable's flag (its +0x24) that has it lit as a moving object (`TEST dword ptr [ESI + 0x24], 0x4000` at
/// 0x00465507): the bit `AnimBase::SetMeshes28` (0x00A61500) knows a model's own meshes by.
pub const LIT_AS_MOVING: u32 = 0x4000;
/// The owner object's flag (its slot +0xA4) that makes a level renderable a prop (`TEST EAX, 0x10000` at 0x00465533):
/// the flag a prop-class mesh gives its object.
pub const OWNER_PROP: u32 = crate::rendering::scene_object::KEEPS_SPHERE;

/// Which of the manager's two choices a renderable's lights are made by this frame ([`choose_lights_of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightsChoice {
    /// `ChooseForLevel` (0x00464310, [`choose_for_level`]) with the level's sun (direction +0xF0, colour +0x100) and
    /// `prop` as both its last arguments (0x0046554C, 0x0046554D).
    Level { prop: bool },
    /// `ChooseForMoving` (0x00464560) with the figures' sun (direction +0xF0, colour +0x110) and no ambient asked for
    /// (`PUSH 0x0` at 0x00465570).
    Moving,
}

/// `LightManagerDefault::ChooseLightsOf` (0x004654E0): the choice that makes a visible renderable's lights, which
/// `DrawVisible` (0x0045BDB0) asks for each renderable of the visible list (0x0045BE65).
///
/// - `kind` is the renderable's slot +0x1C: only a mesh (1), a cloth (10) or kind 8 takes lights; any other is left as it
///   is (the `JNZ` at 0x00465501).
/// - `flags` is the renderable's +0x24: with 0x4000 it is lit as a moving object (the `JNZ` at 0x0046550E).
/// - Else it is lit as the level's, a prop where `owner_flags` (the flags of the object that has it, the owner's slot
///   +0xA4 on the renderable's slot +0x38) hold 0x10000 (0x00465533).
///
/// Left: a renderable with no owner (the null test at 0x00465523), not a prop; every renderable Paragon lights as the
/// level's is a mesh of a placed model, which is its owner. Left as the compiler's: the two bool arguments pushed as
/// whole dwords whose upper bytes are stale stack (0x00465544, 0x00465548; `ChooseForLevel` reads the bytes), and the
/// renderable handed on by the address of its argument slot (0x0046555C, 0x00465580).
pub fn choose_lights_of(kind: u32, flags: u32, owner_flags: u32) -> Option<LightsChoice> {
    if !matches!(kind, RENDERABLE_MESH | RENDERABLE_CLOTH | RENDERABLE_KIND_8) {
        return None;
    }
    if flags & LIT_AS_MOVING != 0 {
        return Some(LightsChoice::Moving);
    }
    Some(LightsChoice::Level {
        prop: owner_flags & OWNER_PROP != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Lamp {
        version: u8,
        radius: f32,
        x: f32,
        room: Option<i32>,
    }

    impl PointLightNode for Lamp {
        fn position(&self) -> Vec3 {
            Vec3::new(self.x, 0.0, 0.0)
        }
        fn reach(&self) -> f32 {
            self.radius
        }
        fn version(&self) -> u8 {
            self.version
        }
        fn color(&self) -> Vec3 {
            Vec3::new(3.0, 3.0, 3.0)
        }
        fn intensity(&self) -> f32 {
            1.0
        }
        fn room(&self) -> Option<i32> {
            self.room
        }
    }

    fn lamp(version: u8, radius: f32, x: f32) -> Lamp {
        Lamp {
            version,
            radius,
            x,
            room: None,
        }
    }

    fn no_lists(_room: i32) -> Option<&'static [i32]> {
        None
    }

    #[test]
    fn a_lower_version_sorts_before_a_higher_score() {
        // 0: Version 1 and very near, 1: Version 0 farther, 2: Version 0 nearer than 1.
        let lamps = [lamp(1, 10.0, 0.0), lamp(0, 10.0, 5.0), lamp(0, 10.0, 2.0)];
        assert_eq!(
            choose(&lamps, no_lists, Vec3::ZERO, 0.0, None, STATIC_LIGHTS),
            [2, 1, 0]
        );
    }

    #[test]
    fn a_version_one_scores_by_the_share_of_its_reach_times_its_brightness() {
        let l = lamp(1, 10.0, 5.0);
        assert!((point_light_score(&l, Vec3::ZERO, 0.0) - 0.5 * 3.0).abs() < 1e-6);
        assert_eq!(point_light_score(&lamp(2, 10.0, 5.0), Vec3::ZERO, 0.0), 0.0);
        assert_eq!(point_light_score(&lamp(0, 10.0, 11.0), Vec3::ZERO, 0.0), 0.0);
    }

    /// Fixture: room 1 lists rooms 4 and 7, room 2 every room, room 3 none (an empty list), room 6 rooms 4 and -1;
    /// any other room has no list.
    fn room_lists(room: i32) -> Option<&'static [i32]> {
        const LISTED: &[i32] = &[4, 7];
        const EVERY: &[i32] = &[EVERY_ROOM];
        const MIXED: &[i32] = &[4, EVERY_ROOM];
        match room {
            1 => Some(LISTED),
            2 => Some(EVERY),
            3 => Some(&[][..]),
            6 => Some(MIXED),
            _ => None,
        }
    }

    /// `PassesRoomTest` (0x0053D214): an object in no room passes every light, even one whose room lists nothing.
    #[test]
    fn passes_room_test_0x0053d210_an_object_in_no_room_passes() {
        assert!(room_passes(room_lists, Some(1), None));
        assert!(room_passes(room_lists, Some(3), None));
        assert!(room_passes(room_lists, Some(5), None));
    }

    /// `PassesRoomTest` (0x0053D221): a light with no room passes for an object in any room.
    #[test]
    fn passes_room_test_0x0053d210_a_light_with_no_room_passes() {
        assert!(room_passes(room_lists, None, Some(9)));
        assert!(room_passes(room_lists, None, None));
    }

    /// `PassesRoomTest` (0x0053D223): the light's own room passes, though its list does not hold it or it has none.
    #[test]
    fn passes_room_test_0x0053d210_the_lights_own_room_passes() {
        assert!(room_passes(room_lists, Some(1), Some(1)));
        assert!(room_passes(room_lists, Some(3), Some(3)));
        assert!(room_passes(room_lists, Some(5), Some(5)));
    }

    /// `PassesRoomTest` (0x0053D23F, 0x0053D249): a room with no list, or an empty one, passes no other room.
    #[test]
    fn passes_room_test_0x0053d210_no_list_or_an_empty_one_passes_no_other_room() {
        assert!(!room_passes(room_lists, Some(3), Some(9)));
        assert!(!room_passes(room_lists, Some(5), Some(9)));
    }

    /// `PassesRoomTest` (0x0053D251-0x0053D262): a list of the one entry -1 passes every room.
    #[test]
    fn passes_room_test_0x0053d210_a_list_of_the_one_entry_every_room_passes_all() {
        assert!(room_passes(room_lists, Some(2), Some(9)));
        assert!(room_passes(room_lists, Some(2), Some(4)));
    }

    /// `PassesRoomTest` (0x0053D271): otherwise a room passes only where the light's room's list holds it.
    #[test]
    fn passes_room_test_0x0053d210_a_listed_room_passes_and_no_other() {
        assert!(room_passes(room_lists, Some(1), Some(4)));
        assert!(room_passes(room_lists, Some(1), Some(7)));
        assert!(!room_passes(room_lists, Some(1), Some(9)));
    }

    /// `PassesRoomTest` (0x0053D251): -1 passes every room only as the list's one entry; in a longer list it is searched
    /// for like any room, so only the listed rooms pass.
    #[test]
    fn passes_room_test_0x0053d210_every_room_among_others_passes_nothing_more() {
        assert!(room_passes(room_lists, Some(6), Some(4)));
        assert!(!room_passes(room_lists, Some(6), Some(9)));
    }

    /// A light that fails the room test is a candidate still, with no score (0x0053D210 in front of the score).
    #[test]
    fn a_light_failing_the_room_test_scores_nothing() {
        let mut far_room = lamp(0, 10.0, 1.0);
        far_room.room = Some(5);
        let scored = candidates(&[far_room, lamp(0, 10.0, 2.0)], no_lists, Vec3::ZERO, 0.0, Some(9));
        assert_eq!(scored.len(), 2);
        assert_eq!(scored[0].score, 0.0);
        assert_eq!(scored[1].score, 8.0);
    }

    /// `ObjectNodeLightProbe::Score` (0x0053D3E0): one over the distance, so the nearest probe that passes the room test;
    /// of two as near, the first.
    #[test]
    fn the_nearest_probe_that_passes_the_room_test_is_chosen() {
        let probes = [
            (Vec3::new(1.0, 0.0, 0.0), Some(5)),
            (Vec3::new(3.0, 0.0, 0.0), None),
            (Vec3::new(-3.0, 0.0, 0.0), None),
        ];
        assert_eq!(nearest_probe(probes, no_lists, Vec3::ZERO, Some(9)), Some(1));
        assert_eq!(nearest_probe(probes, no_lists, Vec3::ZERO, None), Some(0));
        assert_eq!(nearest_probe([], no_lists, Vec3::ZERO, None), None);
    }

    /// `ObjectNodeLightProbe::Score` (0x0053D445-0x0053D4CB): one over the distance, whatever the direction.
    #[test]
    fn light_probe_score_0x0053d3e0_is_one_over_the_distance() {
        assert_eq!(light_probe_score(Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO), 1.0);
        assert_eq!(light_probe_score(Vec3::new(0.0, 2.0, 0.0), Vec3::ZERO), 0.5);
        assert_eq!(light_probe_score(Vec3::new(0.0, 0.0, -4.0), Vec3::ZERO), 0.25);
        assert_eq!(light_probe_score(Vec3::new(3.0, 4.0, 0.0), Vec3::ZERO), 0.2);
        assert_eq!(
            light_probe_score(Vec3::new(4.0, 5.0, 6.0), Vec3::new(1.0, 1.0, 6.0)),
            0.2
        );
    }

    /// `ObjectNodeLightProbe::Score` (0x0053D489-0x0053D49C): a distance of exactly 0 is divided by as 1e-5 (0x00AF7D38),
    /// wherever the probe and the body are.
    #[test]
    fn light_probe_score_0x0053d3e0_a_distance_of_zero_divides_by_the_least() {
        assert_eq!(light_probe_score(Vec3::ZERO, Vec3::ZERO), 1.0 / PROBE_LEAST_DISTANCE);
        let place = Vec3::new(7.0, -2.0, 3.5);
        assert_eq!(light_probe_score(place, place), 1.0 / PROBE_LEAST_DISTANCE);
    }

    /// `ObjectNodeLightProbe::Score` (the `JP` at 0x0053D494): a distance other than 0 is divided by as it is, one
    /// below 1e-5 too, so a probe a hair away outscores one on the body and is chosen over it.
    #[test]
    fn light_probe_score_0x0053d3e0_a_distance_below_the_least_is_divided_by_as_it_is() {
        // 2^-20, under 1e-5: its square, root and reciprocal are all exact.
        let hair = Vec3::new(0.0, 1.0 / 1_048_576.0, 0.0);
        let score = light_probe_score(hair, Vec3::ZERO);
        assert_eq!(score, 1_048_576.0);
        assert!(score > 1.0 / PROBE_LEAST_DISTANCE, "{score}");
        let probes = [(Vec3::ZERO, None), (hair, None)];
        assert_eq!(nearest_probe(probes, no_lists, Vec3::ZERO, None), Some(1));
    }

    /// `ObjectNodeLightProbe::Score` (0x0053D3F4-0x0053D413): a probe failing the room test scores none, so it is not
    /// chosen even on the body, and with every probe failing none is chosen; one in the body's own room is scored by
    /// its distance.
    #[test]
    fn light_probe_score_0x0053d3e0_a_probe_failing_the_room_test_is_never_chosen() {
        let probes = [(Vec3::ZERO, Some(5)), (Vec3::new(50.0, 0.0, 0.0), Some(9))];
        assert_eq!(nearest_probe(probes, no_lists, Vec3::ZERO, Some(9)), Some(1));
        assert_eq!(nearest_probe(probes, no_lists, Vec3::ZERO, Some(5)), Some(0));
        assert_eq!(nearest_probe(probes, no_lists, Vec3::ZERO, Some(7)), None);
    }

    /// A subset a cut set on the model (`SetModelPlace` 0x007CF450) is the one it is shaded by, -1 none; with none set
    /// the grid's applies.
    #[test]
    fn a_held_subset_replaces_the_one_under_the_figure() {
        /// Fixture: the subset under the figure.
        const UNDER: usize = 5;
        /// Fixture: the subset a cut set.
        const SET: usize = 2;
        assert_eq!(light_subset_of(None, || Some(UNDER)), Some(UNDER));
        assert_eq!(light_subset_of(Some(SET as i32), || Some(UNDER)), Some(SET));
        assert_eq!(light_subset_of(Some(-1), || Some(UNDER)), None);
    }

    /// 0x0046B47A-0x0046B4DB: an effect light's colour is its rgb times its flicker times its intensity times its weight.
    #[test]
    fn fill_0x0046b260_scales_a_light_by_flicker_intensity_and_weight() {
        let (flicker, intensity) = (0.5, 3.0);
        assert_eq!(
            register_colour(Vec3::new(1.0, 2.0, 4.0), flicker, intensity, 0.25),
            Vec3::new(0.375, 0.75, 1.5)
        );
        assert_eq!(register_colour(Vec3::new(1.0, 1.0, 1.0), 1.0, 1.0, 0.0), Vec3::ZERO);
    }

    /// 0x0046B607-0x0046B660: flicker times intensity, that times the weight, is one factor each channel is multiplied by;
    /// not the channel by each in turn, which rounds otherwise.
    #[test]
    fn fill_0x0046b260_multiplies_each_channel_by_the_one_factor() {
        let (flicker, intensity, weight) = (0.7_f32, 1.3_f32, 0.9_f32);
        let factor = flicker * intensity * weight;
        let rgb = Vec3::new(0.1, 0.3, 0.7);
        assert_eq!(
            register_colour(rgb, flicker, intensity, weight),
            Vec3::new(rgb.x * factor, rgb.y * factor, rgb.z * factor)
        );
    }

    /// A Version 1 light of a colour of its own, at x on the axis with reach 10.
    struct Tinted {
        x: f32,
        colour: Vec3,
    }

    impl PointLightNode for Tinted {
        fn position(&self) -> Vec3 {
            Vec3::new(self.x, 0.0, 0.0)
        }
        fn reach(&self) -> f32 {
            10.0
        }
        fn version(&self) -> u8 {
            1
        }
        fn color(&self) -> Vec3 {
            self.colour
        }
        fn intensity(&self) -> f32 {
            1.0
        }
        fn room(&self) -> Option<i32> {
            None
        }
    }

    /// `LightList::RefreshBrightness` (0x00462790) refreshes every light's brightness each frame (0x0053CE60), so a
    /// Version 1 light's score follows its colour as it is now, after a change too.
    #[test]
    fn refresh_brightness_0x00462790_a_score_follows_the_lights_current_colour() {
        let mut light = Tinted {
            x: 5.0,
            colour: Vec3::new(3.0, 3.0, 3.0),
        };
        assert!((point_light_score(&light, Vec3::ZERO, 0.0) - 0.5 * 3.0).abs() < 1e-6);
        light.colour = Vec3::new(1.0, 2.0, 0.0);
        assert!((point_light_score(&light, Vec3::ZERO, 0.0) - 0.5 * 1.0).abs() < 1e-6);
    }

    /// 0x004627B0-0x004627F7: each light in the list has its own brightness; one that gives none (0x004627D6 skips a light
    /// with no node) does not stop the ones after it being scored by theirs.
    #[test]
    fn refresh_brightness_0x00462790_every_light_in_the_list_is_scored_by_its_own_brightness() {
        let lights = [
            Tinted {
                x: 5.0,
                colour: Vec3::new(3.0, 3.0, 3.0),
            },
            Tinted {
                x: 5.0,
                colour: Vec3::ZERO,
            },
            Tinted {
                x: 5.0,
                colour: Vec3::new(6.0, 0.0, 0.0),
            },
        ];
        let scored = candidates(&lights, no_lists, Vec3::ZERO, 0.0, None);
        assert_eq!(scored.len(), 3);
        assert!((scored[0].score - 1.5).abs() < 1e-6);
        assert_eq!(scored[1].score, 0.0);
        assert!((scored[2].score - 1.0).abs() < 1e-6);
    }

    /// `BeginUpdate` (0x00462800) refreshes both of the manager's lists, +0xC and +0x24 (0x00462826, 0x0046282E): a light
    /// of the same colour scores the same in either, and a recoloured light in the second list scores by its new colour.
    #[test]
    fn begin_update_0x00462800_both_lists_score_by_their_lights_current_colour() {
        let first = [Tinted {
            x: 5.0,
            colour: Vec3::new(3.0, 3.0, 3.0),
        }];
        let mut second = [Tinted {
            x: 5.0,
            colour: Vec3::new(3.0, 3.0, 3.0),
        }];
        let score = |lights: &[Tinted]| candidates(lights, no_lists, Vec3::ZERO, 0.0, None)[0].score;
        assert_eq!(score(&first), score(&second));
        second[0].colour = Vec3::new(0.0, 0.0, 6.0);
        assert!((score(&second) - 0.5 * 2.0).abs() < 1e-6);
        assert!((score(&first) - 0.5 * 3.0).abs() < 1e-6);
    }

    /// `ObjectNodePointLight::RefreshBrightness` (0x0053CE60): the brightness is (|r| + |g| + |b|) / 3, the mean of the
    /// three channels, not their sum or their largest; a Version 1 light at the body scores it whole.
    #[test]
    fn refresh_brightness_0x0053ce60_is_the_mean_of_the_three_channels() {
        let at_body = Tinted {
            x: 0.0,
            colour: Vec3::new(0.5, 1.0, 1.5),
        };
        assert_eq!(point_light_score(&at_body, Vec3::ZERO, 0.0), 1.0);
        let one_channel = Tinted {
            x: 0.0,
            colour: Vec3::new(0.0, 3.0, 0.0),
        };
        assert_eq!(point_light_score(&one_channel, Vec3::ZERO, 0.0), 1.0);
        let half_reach = Tinted {
            x: 5.0,
            colour: Vec3::new(0.5, 1.0, 1.5),
        };
        assert_eq!(point_light_score(&half_reach, Vec3::ZERO, 0.0), 0.5);
    }

    /// `ObjectNodePointLight::RefreshBrightness` (0x0053CE60) sums |r|, |g| and |b|: a negative channel adds as much
    /// brightness as a positive one.
    #[test]
    fn refresh_brightness_0x00462790_a_negative_channel_adds_its_magnitude() {
        let negative = Tinted {
            x: 5.0,
            colour: Vec3::new(-3.0, 3.0, -3.0),
        };
        let positive = Tinted {
            x: 5.0,
            colour: Vec3::new(3.0, 3.0, 3.0),
        };
        assert_eq!(
            point_light_score(&negative, Vec3::ZERO, 0.0),
            point_light_score(&positive, Vec3::ZERO, 0.0)
        );
        assert!((point_light_score(&negative, Vec3::ZERO, 0.0) - 0.5 * 3.0).abs() < 1e-6);
    }

    /// A point light of every field its score reads, on the x axis.
    struct Point {
        version: u8,
        radius: f32,
        at: Vec3,
        colour: Vec3,
        intensity: f32,
        room: Option<i32>,
    }

    impl PointLightNode for Point {
        fn position(&self) -> Vec3 {
            self.at
        }
        fn reach(&self) -> f32 {
            self.radius
        }
        fn version(&self) -> u8 {
            self.version
        }
        fn color(&self) -> Vec3 {
            self.colour
        }
        fn intensity(&self) -> f32 {
            self.intensity
        }
        fn room(&self) -> Option<i32> {
            self.room
        }
    }

    /// A light of that Version and radius at x, white and of intensity 1, in no room.
    fn point(version: u8, radius: f32, x: f32) -> Point {
        Point {
            version,
            radius,
            at: Vec3::new(x, 0.0, 0.0),
            colour: Vec3::new(1.0, 1.0, 1.0),
            intensity: 1.0,
            room: None,
        }
    }

    /// 0x0053D2C8-0x0053D311: past the reach (its square under the squared distance) nothing is scored, whatever the
    /// Version; at the reach exactly the light scores, and its score there is 0.
    #[test]
    fn score_0x0053d280_nothing_past_the_reach() {
        for version in [0, 1] {
            assert_eq!(point_light_score(&point(version, 10.0, 10.5), Vec3::ZERO, 0.0), 0.0);
            assert_eq!(point_light_score(&point(version, 10.0, -10.5), Vec3::ZERO, 0.0), 0.0);
            assert_eq!(point_light_score(&point(version, 10.0, 10.0), Vec3::ZERO, 0.0), 0.0);
        }
        assert_eq!(point_light_score(&point(0, 10.0, 9.0), Vec3::ZERO, 0.0), 1.0);
        // Off the axis: a squared distance of 25 against a squared reach of 25 is within.
        let mut diagonal = point(0, 5.0, 0.0);
        diagonal.at = Vec3::new(3.0, 4.0, 0.0);
        assert_eq!(point_light_score(&diagonal, Vec3::ZERO, 0.0), 0.0);
        diagonal.radius = 6.0;
        assert_eq!(point_light_score(&diagonal, Vec3::ZERO, 0.0), 1.0);
    }

    /// 0x0053D35F-0x0053D37F: Version 0 scores |intensity| * (reach - d).
    #[test]
    fn score_0x0053d280_version_zero_is_the_intensity_times_what_is_left_of_the_reach() {
        let mut light = point(0, 10.0, 4.0);
        assert_eq!(point_light_score(&light, Vec3::ZERO, 0.0), 6.0);
        light.intensity = 2.0;
        assert_eq!(point_light_score(&light, Vec3::ZERO, 0.0), 12.0);
        light.intensity = -2.0;
        assert_eq!(point_light_score(&light, Vec3::ZERO, 0.0), 12.0);
        light.intensity = 0.0;
        assert_eq!(point_light_score(&light, Vec3::ZERO, 0.0), 0.0);
    }

    /// 0x0053D390-0x0053D3CA: Version 1 scores the share of the reach left, (reach - d) / reach, times |intensity| times
    /// the brightness, the mean of |r|, |g| and |b|.
    #[test]
    fn score_0x0053d280_version_one_is_the_share_left_times_intensity_and_brightness() {
        assert_eq!(point_light_score(&point(1, 10.0, 0.0), Vec3::ZERO, 0.0), 1.0);
        assert_eq!(point_light_score(&point(1, 10.0, 5.0), Vec3::ZERO, 0.0), 0.5);
        let mut light = point(1, 10.0, 5.0);
        light.intensity = -2.0;
        assert_eq!(point_light_score(&light, Vec3::ZERO, 0.0), 1.0);
        light.colour = Vec3::new(3.0, 3.0, 3.0);
        assert_eq!(point_light_score(&light, Vec3::ZERO, 0.0), 3.0);
    }

    /// 0x0053D398-0x0053D3AA: the reach's reciprocal is a float (`Math::ReciprocalNR` 0x004CB490 returns one, 0x004CB4B7)
    /// that what is left of the reach is multiplied by, not divided by the reach, and the share is rounded to a float
    /// before it multiplies the intensity and brightness.
    #[test]
    fn score_0x0053d280_the_reciprocal_and_the_share_are_floats() {
        // Reach 3, d 0.5: 2.5 times the float nearest a third is 0x3F555556; 2.5 / 3 is one bit under, 0x3F555555.
        let light = point(1, 3.0, 0.5);
        assert_eq!(point_light_score(&light, Vec3::ZERO, 0.0).to_bits(), 0x3F55_5556);
        // Reach 3, d 1, intensity 3: the share, 2 times the float third, is a float before the product.
        let mut third = point(1, 3.0, 1.0);
        third.intensity = 3.0;
        let share = 2.0 * (1.0_f32 / 3.0);
        assert_eq!(
            point_light_score(&third, Vec3::ZERO, 0.0),
            (3.0 * f64::from(share)) as f32
        );
    }

    /// `Math::ReciprocalNR` (0x004CB49E-0x004CB4AC): the reciprocal of a reach of 0 is no number (`RCPSS` gives infinity,
    /// infinity times 0 is NaN), so a Version 1 light of radius 0 on the body's centre of radius 0 scores NaN.
    #[test]
    fn score_0x0053d280_a_reach_of_0_scores_nan() {
        let light = point(1, 0.0, 0.0);
        assert!(point_light_score(&light, Vec3::ZERO, 0.0).is_nan());
    }

    /// 0x0053D38C: a Version other than 0 or 1 is given no score, however near and bright.
    #[test]
    fn score_0x0053d280_another_version_scores_nothing() {
        for version in [2, 3, 255] {
            let mut light = point(version, 10.0, 0.0);
            light.intensity = 5.0;
            assert_eq!(point_light_score(&light, Vec3::ZERO, 0.0), 0.0);
        }
    }

    /// 0x0053D31E-0x0053D333: a light within reach that fails the room test (0x0053D210) scores nothing; one that passes
    /// scores by its Version; one out of reach scores nothing in any room.
    #[test]
    fn score_0x0053d280_a_light_failing_the_room_test_scores_nothing() {
        let mut near = point(0, 10.0, 1.0);
        near.room = Some(5);
        let mut far = point(0, 10.0, 11.0);
        far.room = Some(5);
        let lights = [near, far];
        let scores = |room| {
            candidates(&lights, room_lists, Vec3::ZERO, 0.0, room)
                .iter()
                .map(|c| c.score)
                .collect::<Vec<_>>()
        };
        assert_eq!(scores(Some(9)), [0.0_f32, 0.0]);
        assert_eq!(scores(Some(5)), [9.0_f32, 0.0]);
        assert_eq!(scores(None), [9.0_f32, 0.0]);
    }

    /// 0x0053D2B6: the reach is the light's radius plus the body's, so a body's radius brings a light that falls short of
    /// its centre within reach.
    #[test]
    fn score_0x0053d280_the_bodys_radius_adds_to_the_reach() {
        let light = point(0, 2.0, 5.0);
        assert_eq!(point_light_score(&light, Vec3::ZERO, 0.0), 0.0);
        assert_eq!(point_light_score(&light, Vec3::ZERO, 4.0), 1.0);
        let light = point(1, 2.0, 5.0);
        // reach 10, d 5.
        assert_eq!(point_light_score(&light, Vec3::ZERO, 8.0), 0.5);
    }

    /// `EaseSun` (0x0046A52C-0x0046A533): a share already at its target stays, eased or at once.
    #[test]
    fn ease_sun_0x0046a520_a_share_at_its_target_stays() {
        assert_eq!(ease_sun(Some(SHADED_SUN), false, SHADED_SUN, 0.1), SHADED_SUN);
        assert_eq!(ease_sun(Some(SHADED_SUN), true, SHADED_SUN, 0.1), SHADED_SUN);
        assert_eq!(ease_sun(Some(1.0), false, 1.0, 0.0), 1.0);
    }

    /// `EaseSun` (0x0046A539, 0x0046A5B2): at once, the share takes the target whatever the step; a state with no share
    /// yet takes it too.
    #[test]
    fn ease_sun_0x0046a520_at_once_takes_the_target() {
        assert_eq!(ease_sun(Some(1.0), true, SHADED_SUN, 0.0), SHADED_SUN);
        assert_eq!(ease_sun(Some(SHADED_SUN), true, 1.0, 0.01), 1.0);
        assert_eq!(ease_sun(None, false, SHADED_SUN, 0.0), SHADED_SUN);
    }

    /// `EaseSun` (0x0046A54F-0x0046A552): the share moves by the frame's time times the fade rate, up or down.
    #[test]
    fn ease_sun_0x0046a520_moves_by_the_frames_time_times_the_fade_rate() {
        assert_eq!(ease_sun(Some(1.0), false, SHADED_SUN, 0.1), 1.0 - 0.1 * FADE_RATE);
        assert_eq!(
            ease_sun(Some(SHADED_SUN), false, 1.0, 0.1),
            SHADED_SUN + 0.1 * FADE_RATE
        );
        assert_eq!(ease_sun(Some(0.5), false, 1.0, 0.0), 0.5);
    }

    /// `EaseSun` (0x0046A570-0x0046A5B2): the move is cut to the gap, so the share never passes its target, and a share
    /// within a step lands on share + (target - share) as floats: 1.0 toward 3 * 2^-26 makes a gap that rounds to
    /// -(1 - 2^-24), so the share lands on 2^-24, not on the target.
    #[test]
    fn ease_sun_0x0046a520_never_passes_the_target_and_lands_on_share_plus_gap() {
        assert_eq!(ease_sun(Some(0.2), false, SHADED_SUN, 0.1), SHADED_SUN);
        assert_eq!(ease_sun(Some(0.9), false, 1.0, 0.1), 1.0);
        let target = 3.0 * 2f32.powi(-26);
        assert_eq!(ease_sun(Some(1.0), false, target, 1.0), 2f32.powi(-24));
    }

    /// `EaseSun` (0x0046A583-0x0046A596): the move takes the gap's sign, so a gap up and the same gap down move alike.
    #[test]
    fn ease_sun_0x0046a520_a_gap_up_and_down_moves_the_same() {
        let up = ease_sun(Some(0.25), false, 0.75, 0.0625) - 0.25;
        let down = 0.75 - ease_sun(Some(0.75), false, 0.25, 0.0625);
        assert_eq!(up, 0.0625 * FADE_RATE);
        assert_eq!(down, up);
    }

    fn sun(occludable: bool, subset: Option<&[u32]>) -> SunOf {
        set_sun_of(
            None,
            true,
            occludable,
            subset,
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(1.0, 1.0, 1.0),
            0.0,
        )
    }

    /// `SetSunOf` (0x00462470): with no subset (none under the figure, or the occlusion switch off in
    /// `LightSubsetOf`) the target is the whole sun, even where the sun can be occluded.
    #[test]
    fn no_subset_gives_the_whole_sun() {
        assert_eq!(sun(true, None).share, 1.0);
    }

    /// `SetSunOf` (0x00462470, 0x00462480): with the area's sun not occludable the subset does not count.
    #[test]
    fn a_sun_that_cannot_be_occluded_is_whole_whatever_the_subset() {
        assert_eq!(sun(false, Some(&[3])).share, 1.0);
        assert_eq!(sun(false, Some(&[])).share, 1.0);
    }

    /// `SetSunOf` (0x0046248F-0x00462494): a subset starting with -1 lets the sun in.
    #[test]
    fn a_subset_starting_with_minus_one_lets_the_sun_in() {
        assert_eq!(sun(true, Some(&[SUBSET_LETS_SUN_IN, 2])).share, 1.0);
    }

    /// `SetSunOf` (0x00462489-0x0046249C): an empty subset, or one starting elsewhere, shades the sun to 0.1.
    #[test]
    fn an_empty_subset_or_one_not_starting_with_minus_one_shades_the_sun() {
        assert_eq!(sun(true, Some(&[])).share, SHADED_SUN);
        assert_eq!(sun(true, Some(&[2, SUBSET_LETS_SUN_IN])).share, SHADED_SUN);
    }

    /// `SetSunOf` eases through `EaseSun` (0x0046A520): by the frame's time times the fade rate from the share held,
    /// at once where asked or with no share yet.
    #[test]
    fn set_sun_of_eases_the_held_share_toward_its_target() {
        let d = Vec3::new(0.0, 0.0, -1.0);
        let c = Vec3::new(1.0, 1.0, 1.0);
        let shaded: Option<&[u32]> = Some(&[]);
        assert_eq!(
            set_sun_of(Some(1.0), false, true, shaded, d, c, 0.1).share,
            1.0 - 0.1 * FADE_RATE
        );
        assert_eq!(set_sun_of(Some(1.0), true, true, shaded, d, c, 0.1).share, SHADED_SUN);
        assert_eq!(set_sun_of(None, false, true, shaded, d, c, 0.1).share, SHADED_SUN);
        assert_eq!(
            set_sun_of(Some(SHADED_SUN), false, true, None, d, c, 0.1).share,
            SHADED_SUN + 0.1 * FADE_RATE
        );
    }

    /// `SetSunOf` (0x004624B7-0x0046250C): the colour handed on is the rgb times the share as eased in this call.
    #[test]
    fn the_sun_colour_is_scaled_by_the_eased_share() {
        let colour = Vec3::new(0.5, 0.25, 2.0);
        let out = set_sun_of(Some(1.0), false, true, Some(&[]), Vec3::new(1.0, 0.0, 0.0), colour, 0.1);
        let share = 1.0 - 0.1 * FADE_RATE;
        assert_eq!(out.share, share);
        assert_eq!(out.colour, Vec3::new(0.5 * share, 0.25 * share, 2.0 * share));
    }

    /// `SetSunOf` (0x004624EA, 0x004624FD): the direction is handed on as given.
    #[test]
    fn the_sun_direction_is_handed_on_unchanged() {
        let direction = Vec3::new(0.3, -0.4, -2.0);
        let out = set_sun_of(
            Some(0.5),
            false,
            true,
            Some(&[]),
            direction,
            Vec3::new(1.0, 1.0, 1.0),
            0.1,
        );
        assert_eq!(out.direction, direction);
    }

    use crate::rendering::light_group::{Fade, apply_quality};

    fn scored(id: usize, score: f32) -> Candidate {
        Candidate {
            id,
            version: 0,
            score,
            marked: false,
        }
    }

    fn held(group: &LightGroup) -> Vec<(usize, Fade)> {
        group.slots().iter().map(|s| (s.id, s.fade)).collect()
    }

    /// An occludable level sun of colour (2, 4, 6) over that subset.
    fn level_sun(subset: Option<&[u32]>) -> LevelSun<'_> {
        LevelSun {
            occludable: true,
            subset,
            direction: Vec3::new(0.0, 0.0, -1.0),
            colour: Vec3::new(2.0, 4.0, 6.0),
        }
    }

    const LETS_IN: &[u32] = &[SUBSET_LETS_SUN_IN];
    const SHADES: &[u32] = &[];

    /// One call with only the static and probe lists given.
    fn call(
        state: &mut LevelLight,
        layout: LayoutStamp,
        lights: LightsStamp,
        statics: &[Candidate],
        probes: &[Candidate],
        still: bool,
    ) -> SunOf {
        choose_for_level(
            state,
            LevelStamps { layout, lights },
            LevelCandidates {
                statics,
                probes,
                ..Default::default()
            },
            level_sun(None),
            still,
            false,
            0.1,
        )
    }

    /// 0x0046435B: a new state's +0x214 (0, 0x0046C476) is not the manager's first stamp (1), so its first choice is at
    /// once: a lamp is held at full weight though a frame has run, and the sun share is its target straight away.
    #[test]
    fn choose_for_level_0x00464310_a_new_states_first_choice_is_at_once() {
        let mut state = LevelLight::new(apply_quality(1));
        let given = choose_for_level(
            &mut state,
            LevelStamps::default(),
            LevelCandidates {
                statics: &[scored(0, 1.0)],
                ..Default::default()
            },
            level_sun(Some(SHADES)),
            true,
            true,
            0.1,
        );
        assert_eq!(held(&state.statics), [(0, Fade::Full)]);
        assert_eq!(state.statics.slots()[0].weight(), 1.0);
        assert_eq!(given.share, SHADED_SUN);
    }

    /// 0x00464546: the state takes the manager's layout stamp, so the next call under it eases the sun (not at once); a
    /// raised stamp makes the next at once again.
    #[test]
    fn choose_for_level_0x00464310_a_seen_layout_stamp_eases_and_a_raised_one_is_at_once() {
        let mut state = LevelLight::new(apply_quality(1));
        let mut layout = LayoutStamp::default();
        let lights = LightsStamp::default();
        let sun_call = |state: &mut LevelLight, layout, subset| {
            choose_for_level(
                state,
                LevelStamps { layout, lights },
                LevelCandidates::default(),
                level_sun(subset),
                true,
                true,
                0.1,
            )
            .share
        };
        assert_eq!(sun_call(&mut state, layout, Some(LETS_IN)), 1.0);
        let eased = sun_call(&mut state, layout, Some(SHADES));
        assert!((eased - (1.0 - 0.1 * FADE_RATE)).abs() < 1e-6, "{eased}");
        layout.mark_layout_changed();
        assert_eq!(sun_call(&mut state, layout, Some(SHADES)), SHADED_SUN);
    }

    /// 0x0046445F: the dynamic group is chosen on every call, even for a still object that has seen both stamps.
    #[test]
    fn choose_for_level_0x00464310_the_dynamic_group_is_chosen_every_call() {
        let mut state = LevelLight::new(apply_quality(1));
        let (layout, lights) = (LayoutStamp::default(), LightsStamp::default());
        let dynamic_call = |state: &mut LevelLight, dynamic: &[Candidate]| {
            choose_for_level(
                state,
                LevelStamps { layout, lights },
                LevelCandidates {
                    dynamic,
                    ..Default::default()
                },
                level_sun(None),
                true,
                false,
                0.1,
            );
        };
        dynamic_call(&mut state, &[scored(0, 1.0)]);
        assert_eq!(held(&state.dynamic), [(0, Fade::Full)]);
        dynamic_call(&mut state, &[scored(0, 0.0), scored(1, 1.0)]);
        assert_eq!(held(&state.dynamic), [(1, Fade::Full), (0, Fade::Out)]);
    }

    /// 0x00464464-0x0046448C: a still object that has seen both stamps only advances its static and probe fades: a lamp
    /// come into reach is not taken and one gone out of reach is kept in full.
    #[test]
    fn choose_for_level_0x00464310_a_still_object_with_both_stamps_seen_keeps_its_lamps_and_probe() {
        let mut state = LevelLight::new(apply_quality(1));
        let (layout, lights) = (LayoutStamp::default(), LightsStamp::default());
        call(&mut state, layout, lights, &[scored(0, 1.0)], &[scored(0, 1.0)], true);
        call(
            &mut state,
            layout,
            lights,
            &[scored(0, 0.0), scored(1, 1.0)],
            &[scored(0, 0.0), scored(1, 1.0)],
            true,
        );
        assert_eq!(held(&state.statics), [(0, Fade::Full)]);
        assert_eq!(held(&state.probes), [(0, Fade::Full)]);
    }

    /// 0x00464411-0x00464424: a raised lights stamp (`MarkChanged` 0x00461F40) makes a still object choose afresh, with
    /// fades (the layout stamp seen): the newcomer is taken, the lamp gone out of reach fades out.
    #[test]
    fn choose_for_level_0x00464310_a_raised_lights_stamp_chooses_afresh_with_fades() {
        let mut state = LevelLight::new(apply_quality(1));
        let (layout, mut lights) = (LayoutStamp::default(), LightsStamp::default());
        call(&mut state, layout, lights, &[scored(0, 1.0)], &[scored(0, 1.0)], true);
        lights.mark_changed();
        call(
            &mut state,
            layout,
            lights,
            &[scored(0, 0.0), scored(1, 1.0)],
            &[scored(0, 0.0), scored(1, 1.0)],
            true,
        );
        assert_eq!(held(&state.statics), [(1, Fade::Full), (0, Fade::Out)]);
        // The probe group of one has no free slot while the old probe fades out (ChooseFor 0x00464110).
        assert_eq!(held(&state.probes), [(0, Fade::Out)]);
    }

    /// 0x00464534: having chosen afresh under a raised lights stamp, the state has seen it: the next call under it is
    /// not afresh, and a still object takes no newcomer.
    #[test]
    fn choose_for_level_0x00464310_the_lights_stamp_is_seen_after_a_choice() {
        let mut state = LevelLight::new(apply_quality(1));
        let (layout, mut lights) = (LayoutStamp::default(), LightsStamp::default());
        call(&mut state, layout, lights, &[scored(0, 1.0)], &[], true);
        lights.mark_changed();
        call(&mut state, layout, lights, &[scored(0, 1.0)], &[], true);
        call(&mut state, layout, lights, &[scored(0, 1.0), scored(1, 2.0)], &[], true);
        assert_eq!(held(&state.statics), [(0, Fade::Full)]);
    }

    /// 0x00464469: an object that is not still (slot +0x78 false) chooses its lamps and probe on every call.
    #[test]
    fn choose_for_level_0x00464310_an_object_not_still_chooses_every_call() {
        let mut state = LevelLight::new(apply_quality(1));
        let (layout, lights) = (LayoutStamp::default(), LightsStamp::default());
        call(&mut state, layout, lights, &[scored(0, 1.0)], &[scored(0, 1.0)], false);
        call(
            &mut state,
            layout,
            lights,
            &[scored(0, 0.0), scored(1, 1.0)],
            &[scored(0, 0.0), scored(1, 1.0)],
            false,
        );
        assert_eq!(held(&state.statics), [(1, Fade::Full), (0, Fade::Out)]);
        assert_eq!(held(&state.probes), [(0, Fade::Out)]);
    }

    /// The static group holds the static list's limit (`ApplyQuality` 0x00462210: three above detail 0, one at it), the
    /// probe group one, each the best scored.
    #[test]
    fn choose_for_level_0x00464310_groups_hold_their_lists_limits() {
        let five: Vec<Candidate> = (0..5).map(|i| scored(i, i as f32 + 1.0)).collect();
        for detail in [0, 1] {
            let limits = apply_quality(detail);
            let mut state = LevelLight::new(limits);
            call(
                &mut state,
                LayoutStamp::default(),
                LightsStamp::default(),
                &five,
                &five,
                true,
            );
            let statics: Vec<usize> = held(&state.statics).iter().map(|h| h.0).collect();
            let expected: Vec<usize> = (0..5).rev().take(limits.statics).collect();
            assert_eq!(statics, expected, "detail {detail}");
            assert_eq!(held(&state.probes), [(4, Fade::Full)]);
        }
    }

    /// The LEA ECX before each CALL 0x00463E40 (0x0046445C, 0x004644B6, 0x004644E3, 0x0046451D): each group is chosen
    /// from its own list, the dynamic from +0xC, the statics from +0x24, the probe from +0x3C, the ambient from +0x54.
    #[test]
    fn choose_for_level_0x00464310_each_group_is_chosen_from_its_own_list() {
        let mut state = LevelLight::new(apply_quality(1));
        choose_for_level(
            &mut state,
            LevelStamps::default(),
            LevelCandidates {
                dynamic: &[scored(10, 1.0)],
                statics: &[scored(20, 1.0)],
                probes: &[scored(30, 1.0)],
                ambient: &[scored(40, 1.0)],
            },
            level_sun(None),
            true,
            true,
            0.1,
        );
        assert_eq!(held(&state.dynamic), [(10, Fade::Full)]);
        assert_eq!(held(&state.statics), [(20, Fade::Full)]);
        assert_eq!(held(&state.probes), [(30, Fade::Full)]);
        assert_eq!(held(&state.ambient), [(40, Fade::Full)]);
    }

    /// 0x004644EF-0x0046452F: only a prop's ambient group is touched: chosen afresh, else its fades advanced (a new
    /// ambient candidate is not taken); a non-prop's ambient group stays empty.
    #[test]
    fn choose_for_level_0x00464310_only_a_prop_chooses_its_ambient() {
        let (layout, lights) = (LayoutStamp::default(), LightsStamp::default());
        let ambient_call = |state: &mut LevelLight, ambient: &[Candidate], prop| {
            choose_for_level(
                state,
                LevelStamps { layout, lights },
                LevelCandidates {
                    ambient,
                    ..Default::default()
                },
                level_sun(None),
                true,
                prop,
                0.1,
            );
        };
        let mut plain = LevelLight::new(apply_quality(1));
        ambient_call(&mut plain, &[scored(0, 1.0)], false);
        assert!(plain.ambient.slots().is_empty());
        let mut prop = LevelLight::new(apply_quality(1));
        ambient_call(&mut prop, &[scored(0, 1.0)], true);
        assert_eq!(held(&prop.ambient), [(0, Fade::Full)]);
        ambient_call(&mut prop, &[scored(0, 1.0), scored(1, 5.0)], true);
        assert_eq!(held(&prop.ambient), [(0, Fade::Full)]);
    }

    /// 0x004643AC-0x004643DB: SetSunOf gets the subset only for a prop: in an occludable sun over a shading subset a
    /// non-prop's share is 1 and a prop's [`SHADED_SUN`], the colour handed on times the share.
    #[test]
    fn choose_for_level_0x00464310_only_a_prop_is_shaded_by_its_subset() {
        let sun_of = |prop| {
            let mut state = LevelLight::new(apply_quality(1));
            choose_for_level(
                &mut state,
                LevelStamps::default(),
                LevelCandidates::default(),
                level_sun(Some(SHADES)),
                true,
                prop,
                0.1,
            )
        };
        let plain = sun_of(false);
        assert_eq!(plain.share, 1.0);
        assert_eq!(plain.colour, Vec3::new(2.0, 4.0, 6.0));
        let prop = sun_of(true);
        assert_eq!(prop.share, SHADED_SUN);
        assert_eq!(prop.colour, Vec3::new(2.0, 4.0, 6.0) * SHADED_SUN);
        assert_eq!(prop.direction, Vec3::new(0.0, 0.0, -1.0));
    }

    /// The at-once choice (ChooseFor's force, from 0x0046435B) clears a group: after a raised layout stamp a lamp gone
    /// out of reach is dropped with no fade out.
    #[test]
    fn choose_for_level_0x00464310_an_at_once_choice_drops_a_lamp_without_a_fade() {
        let mut state = LevelLight::new(apply_quality(1));
        let (mut layout, lights) = (LayoutStamp::default(), LightsStamp::default());
        call(&mut state, layout, lights, &[scored(0, 1.0)], &[], true);
        layout.mark_layout_changed();
        call(&mut state, layout, lights, &[scored(0, 0.0), scored(1, 1.0)], &[], true);
        assert_eq!(held(&state.statics), [(1, Fade::Full)]);
    }

    /// 0x004654F4-0x004654F7: a mesh, kind 1, takes lights.
    #[test]
    fn choose_lights_of_0x004654e0_a_mesh_takes_lights() {
        assert_eq!(RENDERABLE_MESH, 1);
        assert_eq!(
            choose_lights_of(RENDERABLE_MESH, 0, 0),
            Some(LightsChoice::Level { prop: false })
        );
    }

    /// 0x004654F9-0x004654FC: a cloth, kind 10, takes lights as a mesh does.
    #[test]
    fn choose_lights_of_0x004654e0_a_cloth_takes_lights() {
        assert_eq!(RENDERABLE_CLOTH, 10);
        assert_eq!(
            choose_lights_of(RENDERABLE_CLOTH, 0, 0),
            Some(LightsChoice::Level { prop: false })
        );
    }

    /// 0x004654FE: kind 8 takes lights as a mesh does.
    #[test]
    fn choose_lights_of_0x004654e0_kind_8_takes_lights() {
        assert_eq!(RENDERABLE_KIND_8, 8);
        assert_eq!(
            choose_lights_of(RENDERABLE_KIND_8, 0, 0),
            Some(LightsChoice::Level { prop: false })
        );
    }

    /// 0x00465501: any other kind gets no choice, whatever its flags or its owner's.
    #[test]
    fn choose_lights_of_0x004654e0_any_other_kind_gets_no_choice() {
        for kind in [0, 2, 3, 4, 5, 6, 7, 9, 11, 0x10, u32::MAX] {
            for flags in [0, LIT_AS_MOVING, u32::MAX] {
                for owner in [0, OWNER_PROP, u32::MAX] {
                    assert_eq!(choose_lights_of(kind, flags, owner), None, "kind {kind}");
                }
            }
        }
    }

    /// 0x00465507-0x0046550E: flag 0x4000 of the renderable's +0x24 has it chosen for as a moving object, whatever its
    /// owner's flags and its other bits; every bit but 0x4000 leaves it the level's.
    #[test]
    fn choose_lights_of_0x004654e0_flag_0x4000_is_lit_as_moving() {
        assert_eq!(LIT_AS_MOVING, 0x4000);
        for kind in [RENDERABLE_MESH, RENDERABLE_CLOTH, RENDERABLE_KIND_8] {
            for owner in [0, OWNER_PROP, u32::MAX] {
                assert_eq!(choose_lights_of(kind, 0x4000, owner), Some(LightsChoice::Moving));
                assert_eq!(choose_lights_of(kind, u32::MAX, owner), Some(LightsChoice::Moving));
            }
            assert_eq!(
                choose_lights_of(kind, !0x4000, 0),
                Some(LightsChoice::Level { prop: false })
            );
        }
    }

    /// 0x00465533-0x0046553F: without flag 0x4000 it is the level's, a prop exactly where its owner's flags hold
    /// 0x10000; every other owner bit leaves it no prop.
    #[test]
    fn choose_lights_of_0x004654e0_the_owners_flag_0x10000_makes_a_level_prop() {
        assert_eq!(OWNER_PROP, 0x10000);
        for kind in [RENDERABLE_MESH, RENDERABLE_CLOTH, RENDERABLE_KIND_8] {
            assert_eq!(
                choose_lights_of(kind, 0, 0x10000),
                Some(LightsChoice::Level { prop: true })
            );
            assert_eq!(
                choose_lights_of(kind, 0, u32::MAX),
                Some(LightsChoice::Level { prop: true })
            );
            assert_eq!(
                choose_lights_of(kind, 0, !0x10000),
                Some(LightsChoice::Level { prop: false })
            );
        }
    }

    /// 0x0046554C-0x00465563: the prop answer is what `ChooseForLevel` is handed, so only a renderable whose owner has
    /// 0x10000 gets its ambient group chosen.
    #[test]
    fn choose_lights_of_0x004654e0_hands_choose_for_level_its_prop() {
        let ambient_of = |owner_flags| {
            let Some(LightsChoice::Level { prop }) = choose_lights_of(RENDERABLE_MESH, 0, owner_flags) else {
                panic!("a mesh without 0x4000 is the level's");
            };
            let mut state = LevelLight::new(apply_quality(1));
            choose_for_level(
                &mut state,
                LevelStamps::default(),
                LevelCandidates {
                    ambient: &[scored(0, 1.0)],
                    ..Default::default()
                },
                level_sun(None),
                true,
                prop,
                0.1,
            );
            state.ambient.slots().len()
        };
        assert_eq!(ambient_of(0), 0);
        assert_eq!(ambient_of(OWNER_PROP), 1);
    }
}
