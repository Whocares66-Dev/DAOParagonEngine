//! A figure's own light (issue #78): what the engine's light manager gives each mesh of a creature every frame,
//! on the vanilla path. Read in the exe (GOG 1.05) for this, over DAOLib dev/EFFECTS.md ("What a draw takes",
//! "The sun, [2] and [3]") and DAOElgaraShaders dev/NOTES.md ("What lights a figure"):
//!
//! - **Who chooses.** `ChooseForMoving` (0x00464560, ID 2694) runs for each moving object's mesh node, once a
//!   frame (its state's +0x218 against the manager's frame count +0xD8), of those the camera sees: the scene's
//!   pass (0x00467050) resolves the camera's visibility (`Umbra::Camera::resolveVisibility`), then 0x0045BDB0
//!   calls `ChooseLightsOf` (0x004654E0) for each renderable of the list that gave it (0x0045BE65) and draws
//!   that list. A mesh hidden or out of view keeps its held lights unchanged until it is seen again. It takes the node's bounding sphere
//!   (0x00462520: the renderable's slot +0x70, the centre at +0x10 and the radius at +0x20) and its room (slot
//!   +0x6C), and chooses through `LightList::ChooseFor` (0x00463E40, ID 2691): the figures' static lights
//!   (+0x6C, the rooms' `_lc` lamps of affect domain 1) into group +0x10, three at most; the figures' dynamic
//!   lights (+0x84, an effect's: vfx.rs) into group +0; the probes (+0x3C) into group +0x20. The flat ambient is
//!   not asked for (its one call site, 0x00465587, passes 0), so a figure's ambient is its probe's alone.
//! - **The score.** A point light's (`ObjectNodePointLight::Score`, 0x0053D280, ID 7628; its reach is the getter 0x0053C870, read too by `LightState::Fill`): with reach its radius
//!   plus the sphere's radius, none past the reach or for a light failing the room test, else
//!   |intensity| (reach - distance), a layout lamp's intensity being 1. A probe's (`ObjectNodeLightProbe::Score`,
//!   0x0053D3E0, ID 7629): one over its distance (1e-5 at none), none failing the room test. The best non-zero
//!   ones are kept, the group's capacity at most (std::sort descending, 0x00463B40).
//! - **The room test** (0x0053D210, ID 7627): a light passes for an object in no room (-1), a light with no room
//!   (+0x188 null), the light's own room (+0x168), or a room in its room's list (CRoom +0xC0, which
//!   CRoom::vfunction4 reads from the room definition's EnvRoomLightVisList, 3164, at 0x005D3C73); an empty list
//!   passes nothing more, a list of the one entry -1 everything. INFERRED: a layout lamp's or probe's room is the
//!   room whose `.rml` placed its layout.
//! - **Held lights and their fades** (ChooseFor, 0x0046A430, 0x0046A470): a light still chosen keeps its slot
//!   (one fading out fades back in from where it was, its time 0.25 s less what it had run); one no longer
//!   chosen fades out and holds its slot until its fade ends; a newcomer takes a free slot only, fading in. A
//!   fade's weight is min(1, 4t), or one less that fading out (the rate 4.0 at 0x00BF29AC), and scales the
//!   light's colour in the registers (`LightState::Fill`, 0x0046B260). The first choice of a mesh is at once.
//!   INFERRED: t in seconds of the frame's time.
//! - **The sun's share** (0x00462470, ID 2638; `LightState::EaseSun`, 0x0046A520, ID 2824: the share moves toward its target by at most the frame's time times the fade rate 4.0, at once when asked to): the figures' sun colour
//!   (EnvAreaSunlightColorChar) times a share that eases toward 1.0, or toward 0.1 where the area's
//!   EnvAreaSunlightCanBeOccludedChar is set and the walk grid's light subset under the creature (the grid's
//!   AreaGridLightSubsetData8, given to the creature's visual, DAOLib's Grid.h) is empty or does not start with
//!   -1, by at most four a second; at once the first time. A room level has no sun at all (GetSun).
//! - **The registers**: the three static lights as [0]/[1], [5]/[6] and [7]/[8], the sun as [2]/[3], the probe's
//!   irradiance as g_mLightParams and its cube as smpCubemap0; here `DaoCharacterParams`' lights, sun, irradiance
//!   and the material's reflection cube.
//!
//! Not ported: CanBeOccluded lamps' visible-light test (no vanilla layout lamp is CanBeOccluded), the intensity (+0x1B4, 1 for a layout lamp; the register colour is rgb times
//! flicker +0x1BC times intensity times fade, 0x0046B482-0x0046B4E2; the flicker is lamp_flicker.rs), and the clear of every slot when the
//! layout changes (the priority mark, +0x194, is set only by a cutscene actor's model, which has no lamps here).
//! A state with no probe takes zero matrices and default_blackcubemap.dds (0x0046B80F-0x0046B8F9).

use crate::render::lamp_flicker::{Factors, LampFlicker, LampSlot};
use crate::render::material::DaoCharacter;
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{DrawnAs, LevelLamp, LevelLights, LevelRoot, Player};
use bevy::camera::primitives::Aabb;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::light_group::{Candidate, LightGroup};

/// The figures' static lights a mesh takes (the state's +0x1F4).
const STATIC_LIGHTS: usize = 3;
/// A fade's rate, a second's share of it (0x00BF29AC): a fade takes 0.25 s (core's `light_group::FADE_RATE`).
const FADE_RATE: f32 = paragon_core::light_group::FADE_RATE;
/// The share of the sun left to a figure in the sun's shade (0x00AE7BD8).
const SHADED_SUN: f32 = 0.1;

pub struct FigureLightPlugin;

impl Plugin for FigureLightPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LightLayout>();
        // After the cameras' culling and before the lights' (which marks visible what only a shadow sees): the meshes
        // a camera draws this frame, as the engine's visible list.
        app.add_systems(
            PostUpdate,
            light_figures
                .after(TransformSystems::Propagate)
                .after(bevy::camera::visibility::VisibilitySystems::CheckVisibility)
                .before(bevy::light::SimulationLightSystems::CheckLightVisibility),
        );
    }
}

/// Whether a light of `light_room` passes the room test for an object in `object_room` (0x0053D210), by the rooms'
/// light lists (`LevelLights::light_vis`).
pub(crate) fn room_passes(
    light_vis: &HashMap<i32, Vec<i32>>,
    light_room: Option<i32>,
    object_room: Option<i32>,
) -> bool {
    let (Some(object), Some(light)) = (object_room, light_room) else {
        return true;
    };
    if object == light {
        return true;
    }
    match light_vis.get(&light).map(Vec::as_slice) {
        Some([-1]) => true,
        Some(list) => list.contains(&object),
        None => false,
    }
}

/// `ObjectNodePointLight::Reach` (0x0053C870): a point light's reach, its radius (+0x1B0) as stored.
pub(crate) fn reach(lamp: &LevelLamp) -> f32 {
    lamp.radius
}

/// A lamp's score for a body of that centre and radius (`ObjectNodePointLight::Score`, 0x0053D280; 0 is none): none past
/// the reach (the lamp's radius plus the body's); Version 0 gives |intensity| * (reach - d), a layout lamp's intensity
/// being 1; Version 1 gives (reach - d) / reach * |intensity| * brightness (0x0053D390-0x0053D3CA; f is 1 / reach,
/// `Math::ReciprocalNR` 0x004CB490), brightness the mean of the colour's |r|, |g| and |b| (RefreshBrightness 0x0053CE60, which
/// `LightList::RefreshBrightness` 0x00462790 runs over the level's lists each frame from `BeginUpdate` 0x00462800; here it
/// is read where the score is);
/// another Version leaves the stored score alone, which is 0 for a node that has never scored.
fn score(lamp: &LevelLamp, at: Vec3, size: f32) -> f32 {
    let reach = reach(lamp) + size;
    let d = lamp.at.distance(at);
    if d > reach {
        return 0.0;
    }
    match lamp.version {
        0 => reach - d,
        1 => (reach - d) / reach * (lamp.colour.abs().element_sum() / 3.0),
        _ => 0.0,
    }
}

/// The candidates `LightList::ChooseFor` (0x00463E40) takes of `lamps` for a body of that centre and radius (the game's
/// space) in that room: every lamp, with the score it has for the body (0 for one that fails the room test, 0x0053D210).
pub(crate) fn candidates(
    lamps: &[LevelLamp],
    light_vis: &HashMap<i32, Vec<i32>>,
    at: Vec3,
    size: f32,
    room: Option<i32>,
) -> Vec<Candidate> {
    lamps
        .iter()
        .enumerate()
        .map(|(id, lamp)| Candidate {
            id,
            version: lamp.version,
            score: if room_passes(light_vis, lamp.room, room) {
                score(lamp, at, size)
            } else {
                0.0
            },
            marked: false,
        })
        .collect()
}

/// The lamps a fresh group of the static capacity chooses (`LightList::ChooseFor`, core's `LightGroup::choose`), best
/// first: sorted by `LightBefore` (0x00461EB0, std::sort 0x00463B40), marked first (a cutscene model's lamps; none here),
/// then the lower Version, then the higher score. Exact ties keep the file's order here; the engine's std::sort leaves them
/// in an order of its own. The level's props (`ChooseForLevel`) and a figure's mesh (`ChooseForMoving`)
/// choose through it alike.
pub(crate) fn choose(
    lamps: &[LevelLamp],
    light_vis: &HashMap<i32, Vec<i32>>,
    at: Vec3,
    size: f32,
    room: Option<i32>,
) -> Vec<usize> {
    let mut group = LightGroup::new(STATIC_LIGHTS);
    group.choose_for(&candidates(lamps, light_vis, at, size, room), false, 0.0);
    group.slots().iter().map(|slot| slot.id).collect()
}

/// The fills ChooseForMoving would choose afresh for a body there: the best three.
pub(crate) fn best_fills(lights: &LevelLights, at: Vec3, size: f32, room: Option<i32>) -> Vec<usize> {
    let mut best = choose(&lights.fills, &lights.light_vis, at, size, room);
    best.truncate(STATIC_LIGHTS);
    best
}

/// The probe of the best score for a body there: the nearest that passes the room test.
pub(crate) fn best_probe(lights: &LevelLights, at: Vec3, room: Option<i32>) -> Option<usize> {
    nearest_probe(&lights.probes, &lights.light_vis, at, room)
}

/// Of `probes`, the one of the best score (`ObjectNodeLightProbe::Score`, 0x0053D3E0: one over the distance, none
/// failing the room test) for a body at `at` in `room`, as ChooseForMoving and ChooseForLevel (0x00464310) choose
/// their probe group (+0x20) from the probes (+0x3C).
pub(crate) fn nearest_probe(
    probes: &[crate::world::level::LevelProbe],
    light_vis: &HashMap<i32, Vec<i32>>,
    at: Vec3,
    room: Option<i32>,
) -> Option<usize> {
    probes
        .iter()
        .enumerate()
        .filter(|(_, p)| room_passes(light_vis, p.room, room))
        .map(|(i, p)| (1.0 / p.at.distance(at).max(1e-5), i))
        .fold(None, |best: Option<(f32, usize)>, (s, i)| match best {
            Some((b, _)) if b >= s => best,
            _ => Some((s, i)),
        })
        .map(|(_, i)| i)
}

/// The irradiance of a state with no probe: `Math::Matrix4x4f::GetZero`'s (0x004D33C0) zero matrix, thrice
/// (0x0046B859-0x0046B8F2).
const NO_IRRADIANCE: [f32; 48] = [0.0; 48];
/// A layout lamp's intensity (+0x1B4): the point light's constructor sets it to 1 (`ObjectNodePointLight` 0x0053CCA0,
/// `FLD1` at 0x0053CCFB stored at 0x0053CCFD).
const LAYOUT_LAMP_INTENSITY: f32 = 1.0;
/// The ambient register's w (`FLD1` at 0x0046B2B0, stored at 0x0046B2B2).
const AMBIENT_W: f32 = 1.0;

/// A held light's colour register in `LightState::Fill` (0x0046B260, 0x0046B47A-0x0046B4DB and 0x0046B5FF-0x0046B660):
/// the light's flicker (+0x1BC) times its intensity (+0x1B4), that times its slot's fade weight (`LightSlot::Weight`
/// 0x0046A470), and each of its rgb (`ObjectNodeLight::Color` 0x0053CD90) times that one factor. Color's w goes to the
/// register as it is (0x0046B4DE, 0x0046B663).
pub(crate) fn register_colour(rgb: Vec3, flicker: f32, intensity: f32, weight: f32) -> Vec3 {
    rgb * (flicker * intensity * weight)
}

/// `LightState::Fill` (0x0046B260): a figure mesh's light registers from its state. The ambient register's w is 1
/// (0x0046B2B0) and its rgb the ambient the material holds (0x0046B2B8-0x0046B2D4): the state's ambient group, added to
/// it at 0x0046B349, is never chosen for a figure (0x00465587). Each held static light `given[i]` takes position and
/// reach register i and colour register i, and the registers past them are zeroed (0x0046B67F-0x0046B6CA); the
/// irradiance is the probe's, or zero with no probe (0x0046B80F); the cube returned is the probe's, or `black`
/// (default_blackcubemap, 0x0046B824). The dynamic group's registers (0x0046B3C4-0x0046B53E) are vfx/lights.rs's.
///
/// Left: a static colour register's w is 1 here where the exe stores Color's w (0x0046B663): a layout lamp's colour is
/// loaded as rgb alone, and no shader reads that w. The skips of a state already filled this generation (0x0046BAF8) or
/// holding the same probe (0x0046B743) are not kept: filling again from the same lights and probe gives the same.
pub(crate) fn fill(
    params: &mut crate::render::material::DaoCharacterParams,
    given: &[crate::render::material::PointLight],
    irradiance: Option<&[f32; 48]>,
    cube: Option<&Handle<Image>>,
    black: &Handle<Image>,
) -> Handle<Image> {
    params.ambient.w = AMBIENT_W;
    params.light_position_reach = [Vec4::ZERO; 4];
    params.light_color = [Vec4::ZERO; 4];
    params.set_lights(given);
    let irradiance = irradiance.unwrap_or(&NO_IRRADIANCE);
    for (row, v) in params.irradiance.iter_mut().zip(irradiance.as_chunks().0) {
        *row = Vec4::from_array(*v);
    }
    cube.unwrap_or(black).clone()
}

/// A figure mesh's light state: its static group (+0x10), as the engine's LightState keeps it (core's `LightGroup`: the
/// held lights, their fades and the rule that chooses them, `LightList::ChooseFor` 0x00463E40).
#[derive(Component)]
pub struct FigureLit {
    statics: LightGroup,
    /// The state's last-seen layout stamp (+0x214).
    seen: paragon_core::light_group::SeenLayout,
}

impl Default for FigureLit {
    /// `LightState::Reset` (0x0046A4E0) gives the static group its capacity, three (+0x1F4).
    fn default() -> Self {
        Self {
            statics: LightGroup::new(STATIC_LIGHTS),
            seen: Default::default(),
        }
    }
}

/// A figure's share of the sun (the state's +0x200), eased each frame toward its cell's target, and the layout stamp it last
/// saw (+0x214): a changed layout sets it at once (`EaseSun` 0x0046A520's at-once, from `SetSunOf` 0x00462470).
#[derive(Component)]
pub struct SunShare(f32, paragon_core::light_group::SeenLayout);

/// The light manager's layout stamp (+0xD4), raised by the cutscene player (core's `LayoutStamp`), and its light-subset switch
/// (+0x121): `LightSubsetOf` (0x004622C0) gives a figure the walk grid's light subset, the sun's shade under it, only while it is
/// on (`CMP byte ptr [ECX + 0x121], 0x0` at 0x004622C0). On from the manager's constructor (0x00464D88, EBX 1); a cut's start sets
/// it to the cut's `CutsceneLightOcclusion` (0x007E4294) and its teardown back on (0x007E1752).
#[derive(Resource)]
pub struct LightLayout {
    pub stamp: paragon_core::light_group::LayoutStamp,
    pub light_occlusion: bool,
}

impl Default for LightLayout {
    fn default() -> Self {
        Self {
            stamp: Default::default(),
            light_occlusion: true,
        }
    }
}

/// The light subset index a cut set on an actor's model (`Actor::SetModelPlace` 0x007CF450, [`paragon_core::light_group::CutActorSubset`]):
/// the figure is shaded by it (`LightSubsetOf` 0x004622C0 gives the model's own index) in place of the one under where it stands, until
/// the cut lets the actor go. -1 is none (`GetLightSubset` 0x00A49010's no subset).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldSubset(pub i32);

/// The subset a figure is shaded by: the one a cut set, else the walk grid's under it.
fn subset_of(held: Option<&HeldSubset>, under: impl FnOnce() -> Option<usize>) -> Option<usize> {
    match held {
        Some(HeldSubset(index)) => usize::try_from(*index).ok(),
        None => under(),
    }
}

/// What a figure is lit by in its place: its room and the share of the sun its cell gives it.
#[derive(Clone, Copy)]
struct Place {
    room: Option<i32>,
    share: f32,
}

/// The lights, sun share and probe of each figure mesh, chosen as ChooseForMoving chooses them, into its
/// material's registers.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn light_figures(
    mut commands: Commands,
    lights: Option<Res<LevelLights>>,
    grid: Option<Res<crate::movement::walk::Grid>>,
    script: Option<Res<crate::scripting::ScriptWorld>>,
    time: Res<Time>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    parents: Query<&ChildOf>,
    figures: Query<
        (
            &Transform,
            Option<&crate::scripting::ScriptObject>,
            Option<&SunShare>,
            Option<&HeldSubset>,
        ),
        Or<(With<DrawnAs>, With<Player>)>,
    >,
    mut meshes: Query<(
        Entity,
        &PathMaterials,
        Option<&MeshMaterial3d<DaoCharacter>>,
        &GlobalTransform,
        &Aabb,
        &ViewVisibility,
        Option<&mut FigureLit>,
    )>,
    mut materials: ResMut<Assets<DaoCharacter>>,
    flickers: Query<&LampFlicker>,
    layout: Res<LightLayout>,
) {
    let stamp = layout.stamp;
    let (Some(lights), Ok(root)) = (lights, roots.single()) else {
        return;
    };
    let step = time.delta_secs();
    let factors = Factors::of(&flickers);
    let ground = crate::movement::ground::current();
    let to_level = root.affine().inverse();
    let mut places: HashMap<Entity, Place> = HashMap::default();
    for (entity, path, bound, global, aabb, seen, lit) in &mut meshes {
        let Vanilla::Character(vanilla) = &path.vanilla else {
            continue;
        };
        // Only what a camera draws this frame (0x0045BE65).
        if !seen.get() {
            continue;
        }
        // The figure the mesh is a part of: the creature under the level's root.
        let Some(figure) = std::iter::successors(Some(entity), |e| parents.get(*e).ok().map(ChildOf::parent))
            .find(|e| figures.contains(*e))
        else {
            continue;
        };
        let place = *places.entry(figure).or_insert_with(|| {
            let Ok((transform, object, share, held)) = figures.get(figure) else {
                return Place { room: None, share: 1.0 };
            };
            let at = transform.translation;
            let room = ground.as_ref().and_then(|g| match (object, &script) {
                (Some(object), Some(script)) => g.room_of(&script.0, object.0),
                _ => g.room_at(at.to_array()),
            });
            let shaded = lights.sun_occluded_char
                && layout.light_occlusion // LightSubsetOf 0x004622C0
                && subset_of(held, || grid.as_ref().and_then(|g| g.0.light_subset(at.truncate().core()))) // GetLightSubset CALL 0x00A49010 at 0x00A468CD, 0x007CF450's held index otherwise
                    .is_some_and(|s| !lights.sun_subsets.get(s).copied().unwrap_or(false));
            let target = if shaded { SHADED_SUN } else { 1.0 };
            let mut seen = share.map_or_else(Default::default, |s| s.1);
            let share = match share {
                _ if seen.at_once(stamp) => target, // 0x004645C8, given to SetSunOf at 0x004645FF
                Some(SunShare(was, _)) if *was < target => (*was + step * FADE_RATE).min(target),
                Some(SunShare(was, _)) => (*was - step * FADE_RATE).max(target),
                None => target,
            };
            commands.entity(figure).insert(SunShare(share, seen));
            Place { room, share }
        });
        // The mesh's bounding sphere in the level's space, as the effect lights take it (vfx.rs).
        let world = global.affine();
        let centre = to_level.transform_point3(world.transform_point3(Vec3::from(aabb.center)));
        // The centre is transformed, the radius is not scaled by the node's matrix (0x00A24A0C-0x00A24AB3).
        let size = Vec3::from(aabb.half_extents).length();
        let candidates = candidates(&lights.fills, &lights.light_vis, centre, size, place.room);
        let is_new = lit.is_none();
        let mut fresh = FigureLit::default();
        // `atOnce`: the state's +0x214 against the manager's +0xD4 (0x004645C8), raised by `MarkLayoutChanged` (0x00461F60)
        // from the cutscene player (`drive_render_state`), and true on a new state's first choice.
        let state = match lit {
            Some(lit) => {
                let lit = lit.into_inner();
                let at_once = lit.seen.at_once(stamp); // 0x004645C8
                lit.statics.choose_for(&candidates, at_once, step); // the static group's CALL 0x00463E40 at 0x004646A8
                &*lit
            }
            None => {
                let at_once = fresh.seen.at_once(stamp); // 0x004645C8
                fresh.statics.choose_for(&candidates, at_once, step); // CALL 0x00463E40 at 0x004646A8
                &fresh
            }
        };
        let given: Vec<crate::render::material::PointLight> = state
            .statics
            .slots()
            .iter()
            .filter_map(|slot| {
                let lamp = lights.fills.get(slot.id)?;
                Some(crate::render::material::PointLight {
                    position: root.transform_point(lamp.at),
                    reach: reach(lamp), // Fill's CALL 0x0053C870 at 0x0046B5EE
                    colour: register_colour(
                        lamp.colour,
                        factors.get(LampSlot::Fill(slot.id)),
                        LAYOUT_LAMP_INTENSITY,
                        slot.weight(),
                    ),
                })
            })
            .collect();
        let probe = best_probe(&lights, centre, place.room);
        let sun = lights
            .sun_char
            .map_or(Vec4::ZERO, |(_, c)| (c * place.share).extend(1.0));
        // At graphics detail 0 with a black figure sun, the figures' second static lamp is the sun
        // (`ChooseForMoving` 0x0046471D, core's `low_detail_sun`).
        let detail = script.as_ref().map(|s| s.0.interface.graphics_detail_level);
        let sun_colour = lights.sun_char.map_or([0.0; 3], |(_, c)| c.to_array());
        let low_detail = (detail == Some(0))
            .then(|| {
                let lamps: Vec<(paragon_core::math::Vec3, [f32; 3])> = lights
                    .fills
                    .iter()
                    .map(|l| (l.at.core(), l.colour.to_array()))
                    .collect();
                paragon_core::light::low_detail_sun(0, sun_colour, &lamps, centre.core())
            })
            .flatten();
        let (sun, sun_direction) = match low_detail {
            Some((direction, colour)) => (
                Vec3::from_array(colour).extend(1.0),
                crate::coords::to_bevy(direction.glam()).extend(1.0),
            ),
            None => (
                sun,
                lights.sun_char.map_or(Vec4::ZERO, |(d, _)| {
                    crate::coords::to_bevy(d).normalize_or_zero().extend(1.0)
                }),
            ),
        };
        // Always: a mesh with no lamp in reach has still made its first choice, and a lamp that comes later fades in.
        if is_new {
            commands.entity(entity).insert(fresh);
        }
        let mut handles = vec![vanilla.clone()];
        if let Some(bound) = bound
            && bound.0 != *vanilla
        {
            handles.push(bound.0.clone());
        }
        for handle in handles {
            let Some(material) = materials.get(&handle) else {
                continue;
            };
            let mut params = material.params.clone();
            let cube = Some(fill(
                &mut params,
                &given,
                probe.and_then(|i| lights.probes.get(i)).map(|p| &p.irradiance),
                probe.and_then(|i| lights.probe_cubes.get(i)),
                &lights.black_cube,
            ));
            params.sun_color = sun;
            params.sun_direction = sun_direction;
            let changed = params.ambient != material.params.ambient
                || params.light_position_reach != material.params.light_position_reach
                || params.light_color != material.params.light_color
                || params.misc != material.params.misc
                || params.sun_color != material.params.sun_color
                || params.sun_direction != material.params.sun_direction
                || params.irradiance != material.params.irradiance
                || cube.as_ref().is_some_and(|c| *c != material.reflection);
            if changed && let Some(mut material) = materials.get_mut(&handle) {
                material.params = params;
                if let Some(cube) = cube {
                    material.reflection = cube;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(version: u8, radius: f32, x: f32) -> LevelLamp {
        LevelLamp {
            name: String::new(),
            at: Vec3::new(x, 0.0, 0.0),
            colour: Vec3::splat(3.0),
            radius,
            version,
            room: None,
            variation: 0.0,
            period: 0.0,
            period_delta: 0.0,
        }
    }

    #[test]
    fn a_lower_version_sorts_before_a_higher_score() {
        // 0: Version 1 and very near, 1: Version 0 farther, 2: Version 0 nearer than 1.
        let lamps = [lamp(1, 10.0, 0.0), lamp(0, 10.0, 5.0), lamp(0, 10.0, 2.0)];
        assert_eq!(choose(&lamps, &HashMap::new(), Vec3::ZERO, 0.0, None), [2, 1, 0]);
    }

    #[test]
    fn a_version_one_scores_by_the_share_of_its_reach_times_its_brightness() {
        let l = lamp(1, 10.0, 5.0);
        assert!((score(&l, Vec3::ZERO, 0.0) - 0.5 * 3.0).abs() < 1e-6);
        assert_eq!(score(&lamp(2, 10.0, 5.0), Vec3::ZERO, 0.0), 0.0);
        assert_eq!(score(&lamp(0, 10.0, 11.0), Vec3::ZERO, 0.0), 0.0);
    }

    /// A subset a cut set on the model (`SetModelPlace` 0x007CF450) is the one it is shaded by, -1 none; with none set the grid's applies.
    #[test]
    fn a_held_subset_replaces_the_one_under_the_figure() {
        /// Fixture: the subset under the figure.
        const UNDER: usize = 5;
        /// Fixture: the subset a cut set.
        const SET: usize = 2;
        assert_eq!(subset_of(None, || Some(UNDER)), Some(UNDER));
        assert_eq!(subset_of(Some(&HeldSubset(SET as i32)), || Some(UNDER)), Some(SET));
        assert_eq!(subset_of(Some(&HeldSubset(-1)), || Some(UNDER)), None);
    }

    /// `LightState::Reset` (0x0046A4E0): a new figure's state holds no lights (its registers zeroed, 0x0046A50C).
    #[test]
    fn reset_0x0046a4e0_holds_no_lights() {
        assert!(FigureLit::default().statics.slots().is_empty());
    }

    /// `LightState::Reset` (0x0046A4E0) sets the static count to three (+0x1F4, 0x0046A4F9): of five scoring lamps, a new
    /// state holds the best three.
    #[test]
    fn reset_0x0046a4e0_takes_three_static_lights_at_most() {
        let mut lit = FigureLit::default();
        let candidates: Vec<Candidate> = (0..5)
            .map(|id| Candidate {
                id,
                version: 0,
                score: 10.0 - id as f32,
                marked: false,
            })
            .collect();
        lit.statics.choose_for(&candidates, true, 0.0);
        let held: Vec<usize> = lit.statics.slots().iter().map(|slot| slot.id).collect();
        assert_eq!(held.len(), STATIC_LIGHTS);
        assert_eq!(held, [0, 1, 2]);
    }

    use crate::render::material::{DaoCharacterParams, PointLight};

    fn light(x: f32, reach: f32, colour: Vec3) -> PointLight {
        PointLight {
            position: Vec3::new(x, 2.0, 3.0),
            reach,
            colour,
        }
    }

    fn cube(n: u128) -> Handle<Image> {
        Handle::from(bevy::asset::uuid::Uuid::from_u128(n))
    }

    /// `ObjectNodePointLight::Reach` (0x0053C870): a lamp's reach is its radius as stored, and `Fill` puts it in the
    /// position register's w (0x0046B5F7).
    #[test]
    fn reach_0x0053c870_is_the_radius_into_the_register_w() {
        let l = lamp(0, 7.5, 2.0);
        assert_eq!(reach(&l), 7.5);
        let mut params = DaoCharacterParams::default();
        fill(&mut params, &[light(l.at.x, reach(&l), l.colour)], None, None, &cube(1));
        assert_eq!(params.light_position_reach[0].w, 7.5);
    }

    /// 0x0046B2B0-0x0046B2D4: the ambient register is the ambient given, its w 1; the held ambient lights' colours are
    /// added (0x0046B349), and a figure holds none.
    #[test]
    fn fill_0x0046b260_the_ambient_is_the_one_given_with_w_one() {
        let mut params = DaoCharacterParams {
            ambient: Vec4::new(0.25, 0.5, 0.75, 0.0),
            ..Default::default()
        };
        fill(&mut params, &[light(1.0, 5.0, Vec3::ONE)], None, None, &cube(1));
        assert_eq!(params.ambient, Vec4::new(0.25, 0.5, 0.75, AMBIENT_W));
    }

    /// 0x0046B5D6-0x0046B5F7: held static light i gives position register i its place and its reach.
    #[test]
    fn fill_0x0046b260_puts_each_static_light_place_and_reach_in_its_register() {
        let mut params = DaoCharacterParams::default();
        fill(
            &mut params,
            &[light(1.0, 5.0, Vec3::ONE), light(4.0, 7.0, Vec3::ONE)],
            None,
            None,
            &cube(1),
        );
        assert_eq!(params.light_position_reach[0], Vec4::new(1.0, 2.0, 3.0, 5.0));
        assert_eq!(params.light_position_reach[1], Vec4::new(4.0, 2.0, 3.0, 7.0));
    }

    /// 0x0046B5FF-0x0046B660: the colour register is rgb times flicker times intensity times the fade weight; a lamp
    /// a quarter-second fade has half run out of gives half its colour.
    #[test]
    fn fill_0x0046b260_scales_a_static_colour_by_its_fade() {
        let mut group = LightGroup::new(STATIC_LIGHTS);
        let lamp = |score| Candidate {
            id: 0,
            version: 0,
            score,
            marked: false,
        };
        group.choose_for(&[lamp(1.0)], true, 0.0);
        group.choose_for(&[lamp(0.0)], false, 0.0);
        group.choose_for(&[lamp(0.0)], false, 0.5 / FADE_RATE);
        let weight = group.slots()[0].weight();
        assert_eq!(weight, 0.5);
        let colour = register_colour(Vec3::new(2.0, 4.0, 6.0), 1.0, LAYOUT_LAMP_INTENSITY, weight);
        let mut params = DaoCharacterParams::default();
        fill(&mut params, &[light(1.0, 5.0, colour)], None, None, &cube(1));
        assert_eq!(params.light_color[0].truncate(), Vec3::new(1.0, 2.0, 3.0));
    }

    /// 0x0046B67F-0x0046B6CA: the static registers past those held are zeroed, whatever they held before.
    #[test]
    fn fill_0x0046b260_zeroes_the_registers_past_the_held_lights() {
        let mut params = DaoCharacterParams::default();
        let three = [
            light(1.0, 5.0, Vec3::ONE),
            light(2.0, 5.0, Vec3::ONE),
            light(3.0, 5.0, Vec3::ONE),
        ];
        fill(&mut params, &three, None, None, &cube(1));
        fill(&mut params, &three[..1], None, None, &cube(1));
        for i in 1..STATIC_LIGHTS {
            assert_eq!(params.light_position_reach[i], Vec4::ZERO);
            assert_eq!(params.light_color[i], Vec4::ZERO);
        }
    }

    /// 0x0046B47A-0x0046B4DB: an effect light's colour is its rgb times its flicker times its intensity times its weight.
    #[test]
    fn fill_0x0046b260_scales_a_light_by_flicker_intensity_and_weight() {
        let (flicker, intensity) = (0.5, 3.0);
        assert_eq!(
            register_colour(Vec3::new(1.0, 2.0, 4.0), flicker, intensity, 0.25),
            Vec3::new(0.375, 0.75, 1.5)
        );
        assert_eq!(register_colour(Vec3::ONE, 1.0, 1.0, 0.0), Vec3::ZERO);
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

    /// 0x0046B758-0x0046B803: a held probe gives its cube and its red, green and blue irradiance matrices.
    #[test]
    fn fill_0x0046b260_takes_the_held_probe_cube_and_irradiance() {
        let mut params = DaoCharacterParams::default();
        let irradiance: [f32; 48] = std::array::from_fn(|i| i as f32);
        let given = fill(&mut params, &[], Some(&irradiance), Some(&cube(2)), &cube(1));
        assert_eq!(given, cube(2));
        assert_eq!(params.irradiance[0], Vec4::new(0.0, 1.0, 2.0, 3.0));
        assert_eq!(params.irradiance[11], Vec4::new(44.0, 45.0, 46.0, 47.0));
    }

    /// 0x0046B80F-0x0046B8F9: with no probe held, a state that showed one takes zero matrices and the black cube.
    #[test]
    fn fill_0x0046b260_without_a_probe_takes_zero_and_the_black_cube() {
        let mut params = DaoCharacterParams::default();
        let irradiance = [1.0; 48];
        fill(&mut params, &[], Some(&irradiance), Some(&cube(2)), &cube(1));
        let given = fill(&mut params, &[], None, None, &cube(1));
        assert_eq!(given, cube(1));
        assert!(params.irradiance.iter().all(|row| *row == Vec4::ZERO));
    }
}
