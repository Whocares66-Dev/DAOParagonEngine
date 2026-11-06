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
//! Not ported: CanBeOccluded lamps' visible-light test (no vanilla layout lamp is CanBeOccluded), the lighting-quality-0 path (0x00BF22C8) that lights a figure by its
//! single best lamp as a sun, the intensity (+0x1B4, 1 for a layout lamp; the register colour is rgb times
//! flicker +0x1BC times intensity times fade, 0x0046B482-0x0046B4E2; the flicker is lamp_flicker.rs), and the clear of every slot when the
//! layout changes (the priority mark, +0x194, is set only by a cutscene actor's model, which has no lamps here).
//! A state with no probe takes zero matrices and default_blackcubemap.dds (0x0046B80F-0x0046B8F9).

use crate::render::lamp_flicker::{Factors, LampFlicker, LampSlot};
use crate::render::material::DaoCharacter;
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::{DrawnAs, LevelLamp, LevelLights, LevelRoot, Player};
use bevy::camera::primitives::Aabb;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// The figures' static lights a mesh takes (the state's +0x1F4).
const STATIC_LIGHTS: usize = 3;
/// A fade's rate, a second's share of it (0x00BF29AC): a fade takes 0.25 s.
const FADE_RATE: f32 = 4.0;
/// The share of the sun left to a figure in the sun's shade (0x00AE7BD8).
const SHADED_SUN: f32 = 0.1;

pub struct FigureLightPlugin;

impl Plugin for FigureLightPlugin {
    fn build(&self, app: &mut App) {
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

/// A lamp's score for a body of that centre and radius (`ObjectNodePointLight::Score`, 0x0053D280; 0 is none): none past
/// the reach (the lamp's radius plus the body's); Version 0 gives |intensity| * (reach - d), a layout lamp's intensity
/// being 1; Version 1 gives (reach - d) / reach * |intensity| * brightness (0x0053D390-0x0053D3CA; f is 1 / reach,
/// `Math::ReciprocalNR` 0x004CB490), brightness the mean of the colour's |r|, |g| and |b| (RefreshBrightness 0x0053CE60, which
/// `LightList::RefreshBrightness` 0x00462790 runs over the level's lists each frame from `BeginUpdate` 0x00462800; here it
/// is read where the score is);
/// another Version leaves the stored score alone, which is 0 for a node that has never scored.
fn score(lamp: &LevelLamp, at: Vec3, size: f32) -> f32 {
    let reach = lamp.radius + size;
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

/// `LightList::ChooseFor` (0x00463E40) over `lamps` for a body of that centre and radius (the game's space) in that
/// room, best first: the lamps that score and pass the room test, sorted by the comparator `LightBefore` (0x00461EB0,
/// std::sort 0x00463B40): marked first (a cutscene model's lamps; none here), then the lower Version, then the higher
/// score. Exact ties keep the file's order here; the engine's std::sort leaves them in an order of its own. The level's
/// props (`ChooseForLevel`, 0x00464310) and a figure's mesh (`ChooseForMoving`) choose through it alike.
pub(crate) fn choose(
    lamps: &[LevelLamp],
    light_vis: &HashMap<i32, Vec<i32>>,
    at: Vec3,
    size: f32,
    room: Option<i32>,
) -> Vec<usize> {
    let mut scored: Vec<(u8, f32, usize)> = lamps
        .iter()
        .enumerate()
        .filter_map(|(i, lamp)| {
            let score = score(lamp, at, size);
            (score > 0.0 && room_passes(light_vis, lamp.room, room)).then_some((lamp.version, score, i))
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    scored.into_iter().map(|(_, _, i)| i).collect()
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

#[derive(Clone, Copy, PartialEq)]
enum Fade {
    In,
    Full,
    Out,
}

/// A held light: the fill, its fade and the time its fade has run.
#[derive(Clone, Copy)]
struct Held {
    fill: usize,
    fade: Fade,
    t: f32,
}

impl Held {
    fn weight(&self) -> f32 {
        match self.fade {
            Fade::In => (self.t * FADE_RATE).min(1.0),
            Fade::Full => 1.0,
            Fade::Out => 1.0 - (self.t * FADE_RATE).min(1.0),
        }
    }

    /// 0x0046A430: a fade turned the other way runs on from where the other had reached.
    fn turn(&mut self, fade: Fade) {
        self.t = if matches!((self.fade, fade), (Fade::Out, Fade::In) | (Fade::In, Fade::Out)) {
            (1.0 / FADE_RATE - self.t).max(0.0)
        } else {
            0.0
        };
        self.fade = fade;
    }
}

/// A figure mesh's light state: its held static lights, as the engine's LightState keeps group +0x10.
#[derive(Component, Default)]
pub struct FigureLit {
    held: Vec<Held>,
}

impl FigureLit {
    /// ChooseFor over the best fills, then the fades run on by `step` seconds: `LightList::AdvanceFades` (0x0046AD90, which
    /// `AdvanceLightGroupFades` 0x00461F20 runs for a group not re-chosen this frame) ends a fade in at 0.25 s and drops a
    /// faded-out slot (`RemoveSlot` 0x0046AD40, `LightSlot::~LightSlot` 0x0046AC30); a newcomer takes a free slot
    /// (`LightSlotVector::AddLight` 0x0046B150, `LightSlot` 0x0046B0E0: chosen, fading in unless it is the first choice);
    /// the group is sorted by `LightBefore` (`LightSlotVector::Sort` 0x0046AE60); `LightState::Reset` (0x0046A4E0) gives
    /// the capacities, three static and two dynamic.
    fn choose(&mut self, best: &[usize], first: bool, step: f32) {
        if first {
            self.held = best
                .iter()
                .map(|&fill| Held {
                    fill,
                    fade: Fade::Full,
                    t: 0.0,
                })
                .collect();
            return;
        }
        let mut kept = vec![false; self.held.len()];
        for &fill in best {
            if let Some(i) = self.held.iter().position(|h| h.fill == fill) {
                kept[i] = true;
                if self.held[i].fade == Fade::Out {
                    self.held[i].turn(Fade::In);
                }
            } else if self.held.len() < STATIC_LIGHTS {
                self.held.push(Held {
                    fill,
                    fade: Fade::In,
                    t: 0.0,
                });
                kept.push(true);
            }
        }
        for (held, kept) in self.held.iter_mut().zip(kept) {
            if !kept && held.fade != Fade::Out {
                held.turn(Fade::Out);
            }
        }
        for held in &mut self.held {
            if held.fade != Fade::Full {
                held.t += step;
            }
            if held.fade == Fade::In && held.t * FADE_RATE >= 1.0 {
                held.fade = Fade::Full;
            }
        }
        self.held.retain(|h| !(h.fade == Fade::Out && h.t * FADE_RATE >= 1.0));
    }
}

/// A figure's share of the sun (the state's +0x200), eased each frame toward its cell's target.
#[derive(Component)]
pub struct SunShare(f32);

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
        (&Transform, Option<&crate::scripting::ScriptObject>, Option<&SunShare>),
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
) {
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
            let Ok((transform, object, share)) = figures.get(figure) else {
                return Place { room: None, share: 1.0 };
            };
            let at = transform.translation;
            let room = ground.as_ref().and_then(|g| match (object, &script) {
                (Some(object), Some(script)) => g.room_of(&script.0, object.0),
                _ => g.room_at(at.to_array()),
            });
            let shaded = lights.sun_occluded_char
                && grid
                    .as_ref()
                    .and_then(|g| g.0.light_subset(at.truncate()))
                    .is_some_and(|s| !lights.sun_subsets.get(s).copied().unwrap_or(false));
            let target = if shaded { SHADED_SUN } else { 1.0 };
            let share = match share {
                Some(SunShare(was)) if *was < target => (*was + step * FADE_RATE).min(target),
                Some(SunShare(was)) => (*was - step * FADE_RATE).max(target),
                None => target,
            };
            commands.entity(figure).insert(SunShare(share));
            Place { room, share }
        });
        // The mesh's bounding sphere in the level's space, as the effect lights take it (vfx.rs).
        let world = global.affine();
        let centre = to_level.transform_point3(world.transform_point3(Vec3::from(aabb.center)));
        // The centre is transformed, the radius is not scaled by the node's matrix (0x00A24A0C-0x00A24AB3).
        let size = Vec3::from(aabb.half_extents).length();
        let best = best_fills(&lights, centre, size, place.room);
        let is_new = lit.is_none();
        let mut fresh = FigureLit::default();
        let state = match lit {
            Some(lit) => {
                let lit = lit.into_inner();
                lit.choose(&best, false, step);
                &*lit
            }
            None => {
                fresh.choose(&best, true, step);
                &fresh
            }
        };
        let given: Vec<crate::render::material::PointLight> = state
            .held
            .iter()
            .filter_map(|h| {
                let lamp = lights.fills.get(h.fill)?;
                Some(crate::render::material::PointLight {
                    position: root.transform_point(lamp.at),
                    reach: lamp.radius,
                    // rgb times the flicker (+0x1BC) times the intensity (1) times the fade (0x0046B482-0x0046B4E2).
                    colour: lamp.colour * factors.get(LampSlot::Fill(h.fill)) * h.weight(),
                })
            })
            .collect();
        let probe = best_probe(&lights, centre, place.room);
        let sun = lights.sun_char.map_or(Vec4::ZERO, |c| (c * place.share).extend(1.0));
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
            params.light_position_reach = [Vec4::ZERO; 4];
            params.light_color = [Vec4::ZERO; 4];
            params.set_lights(&given);
            params.sun_color = sun;
            // A state that has no probe takes zero matrices and the black cube (0x0046B80F-0x0046B8F9), where it
            // would otherwise keep the last probe's.
            let irradiance = probe
                .and_then(|i| lights.probes.get(i))
                .map_or([0.0; 48], |p| p.irradiance);
            for (row, v) in params.irradiance.iter_mut().zip(irradiance.as_chunks::<4>().0) {
                *row = Vec4::from_array(*v);
            }
            let cube = Some(
                probe
                    .and_then(|i| lights.probe_cubes.get(i))
                    .unwrap_or(&lights.black_cube)
                    .clone(),
            );
            let changed = params.light_position_reach != material.params.light_position_reach
                || params.light_color != material.params.light_color
                || params.misc != material.params.misc
                || params.sun_color != material.params.sun_color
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

    #[test]
    fn a_light_dropped_fades_out_and_holds_its_slot() {
        let mut lit = FigureLit::default();
        lit.choose(&[0, 1, 2], true, 0.0);
        assert!(lit.held.iter().all(|h| h.fade == Fade::Full));
        // 3 outscores 2: 2 fades out over 0.25 s, and 3 waits for its slot.
        lit.choose(&[0, 1, 3], false, 0.1);
        let two = lit.held.iter().find(|h| h.fill == 2).map(|h| (h.fade, h.weight()));
        assert!(two.is_some_and(|(f, w)| f == Fade::Out && (w - 0.6).abs() < 1e-5));
        assert!(!lit.held.iter().any(|h| h.fill == 3));
        lit.choose(&[0, 1, 3], false, 0.2);
        assert!(!lit.held.iter().any(|h| h.fill == 2));
        // The slot is free: 3 fades in.
        lit.choose(&[0, 1, 3], false, 0.1);
        let three = lit.held.iter().find(|h| h.fill == 3).map(|h| (h.fade, h.weight()));
        assert!(three.is_some_and(|(f, w)| f == Fade::In && (w - 0.4).abs() < 1e-5));
    }

    #[test]
    fn a_fade_turned_back_runs_on_from_where_it_was() {
        let mut held = Held {
            fill: 0,
            fade: Fade::Out,
            t: 0.1,
        };
        let before = held.weight();
        held.turn(Fade::In);
        assert!((held.weight() - before).abs() < 1e-5);
    }
}
