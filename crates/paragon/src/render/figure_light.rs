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
//!   (+0x6C, the rooms' `_lc` lamps of affect domain 1) into group +0x10, three at most (one at graphics detail 0:
//!   the list's limit, `ApplyQuality` 0x00462210, core's `light_group::apply_quality`); the figures' dynamic
//!   lights (+0x84, an effect's: vfx.rs) into group +0; the probes (+0x3C) into group +0x20. The flat ambient is
//!   not asked for (its one call site, 0x00465587, passes 0), so a figure's ambient is its probe's alone.
//! - **The score and the room test** in front of it are core's (`paragon_core::rendering::light_choice`). INFERRED:
//!   a layout lamp's or probe's room is the room whose `.rml` placed its layout.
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
use crate::render::material::character::DaoCharacter;
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{LevelRoot, creature_spawn::DrawnAs, hero::Player, lights::LevelLamp, lights::LevelLights};
use bevy::camera::primitives::Aabb;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::rendering::light_choice::{PointLightNode, SunOf, light_subset_of, set_sun_of};
use paragon_core::rendering::light_group::{Candidate, LightGroup};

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

/// A level's lamp as core's scores read it.
impl PointLightNode for LevelLamp {
    fn position(&self) -> paragon_core::math::Vec3 {
        self.at.core()
    }
    fn reach(&self) -> f32 {
        self.radius
    }
    fn version(&self) -> u8 {
        self.version
    }
    fn color(&self) -> paragon_core::math::Vec3 {
        self.colour.core()
    }
    fn intensity(&self) -> f32 {
        LAYOUT_LAMP_INTENSITY
    }
    fn room(&self) -> Option<i32> {
        self.room
    }
}

/// The rooms' light lists (`LevelLights::light_vis`) as core's room test asks for them.
fn lists<'a>(light_vis: &'a HashMap<i32, Vec<i32>>) -> impl Fn(i32) -> Option<&'a [i32]> + 'a {
    move |room| light_vis.get(&room).map(Vec::as_slice)
}

/// `ObjectNodePointLight::Reach` (0x0053C870): a point light's reach, its radius (+0x1B0) as stored.
pub(crate) fn reach(lamp: &LevelLamp) -> f32 {
    PointLightNode::reach(lamp)
}

/// The candidates `LightList::ChooseFor` (0x00463E40) takes of `lamps` for a body of that centre and radius (the game's
/// space) in that room (core's `light_choice::candidates`).
pub(crate) fn candidates(
    lamps: &[LevelLamp],
    light_vis: &HashMap<i32, Vec<i32>>,
    at: Vec3,
    size: f32,
    room: Option<i32>,
) -> Vec<Candidate> {
    paragon_core::rendering::light_choice::candidates(lamps, lists(light_vis), at.core(), size, room)
}

/// The lamps a fresh group of `capacity` chooses, best first (core's `light_choice::choose`).
pub(crate) fn choose(
    lamps: &[LevelLamp],
    light_vis: &HashMap<i32, Vec<i32>>,
    at: Vec3,
    size: f32,
    room: Option<i32>,
    capacity: usize,
) -> Vec<usize> {
    paragon_core::rendering::light_choice::choose(lamps, lists(light_vis), at.core(), size, room, capacity)
}

/// The fills ChooseForMoving would choose afresh for a body there: the best its static list's limit allows (+0x6C,
/// `ApplyQuality` 0x00462210).
pub(crate) fn best_fills(lights: &LevelLights, at: Vec3, size: f32, room: Option<i32>) -> Vec<usize> {
    choose(&lights.fills, &lights.light_vis, at, size, room, lights.limits.statics)
}

/// The probe of the best score for a body there: the nearest that passes the room test.
pub(crate) fn best_probe(lights: &LevelLights, at: Vec3, room: Option<i32>) -> Option<usize> {
    nearest_probe(&lights.probes, &lights.light_vis, at, room)
}

/// Of `probes`, the one of the best score for a body at `at` in `room` (core's `light_choice::nearest_probe`).
pub(crate) fn nearest_probe(
    probes: &[crate::world::level::lights::LevelProbe],
    light_vis: &HashMap<i32, Vec<i32>>,
    at: Vec3,
    room: Option<i32>,
) -> Option<usize> {
    paragon_core::rendering::light_choice::nearest_probe(
        probes.iter().map(|p| (p.at.core(), p.room)),
        lists(light_vis),
        at.core(),
        room,
    )
}

/// The irradiance of a state with no probe: `Math::Matrix4x4f::GetZero`'s (0x004D33C0) zero matrix, thrice
/// (0x0046B859-0x0046B8F2).
const NO_IRRADIANCE: [f32; 48] = [0.0; 48];
/// A layout lamp's intensity (+0x1B4): the point light's constructor sets it to 1 (`ObjectNodePointLight` 0x0053CCA0,
/// `FLD1` at 0x0053CCFB stored at 0x0053CCFD).
const LAYOUT_LAMP_INTENSITY: f32 = 1.0;
/// The ambient register's w (`FLD1` at 0x0046B2B0, stored at 0x0046B2B2).
const AMBIENT_W: f32 = 1.0;

/// A held light's colour register in `LightState::Fill` (core's `light_choice::register_colour`), on Bevy's vector.
pub(crate) fn register_colour(rgb: Vec3, flicker: f32, intensity: f32, weight: f32) -> Vec3 {
    paragon_core::rendering::light_choice::register_colour(rgb.core(), flicker, intensity, weight).glam()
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
    params: &mut crate::render::material::character::DaoCharacterParams,
    given: &[crate::render::material::static_mesh::PointLight],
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
    seen: paragon_core::rendering::light_group::SeenLayout,
}

impl FigureLit {
    /// A new state, its static group held to the figures' static list's limit (+0x6C's +0x4, which `ChooseFor`
    /// 0x00463E40 reads; set by `ApplyQuality` 0x00462210).
    fn new(capacity: usize) -> Self {
        Self {
            statics: LightGroup::new(capacity),
            seen: Default::default(),
        }
    }
}

/// A figure's share of the sun (the state's +0x200), eased each frame toward its cell's target, and the layout stamp it last
/// saw (+0x214): a changed layout sets it at once (`EaseSun` 0x0046A520's at-once, from `SetSunOf` 0x00462470).
#[derive(Component)]
pub struct SunShare(f32, paragon_core::rendering::light_group::SeenLayout);

/// The light manager's layout stamp (+0xD4), raised by the cutscene player (core's `LayoutStamp`), and its light-subset switch
/// (+0x121): `LightSubsetOf` (0x004622C0) gives a figure the walk grid's light subset, the sun's shade under it, only while it is
/// on (`CMP byte ptr [ECX + 0x121], 0x0` at 0x004622C0). On from the manager's constructor (0x00464D88, EBX 1); a cut's start sets
/// it to the cut's `CutsceneLightOcclusion` (0x007E4294) and its teardown back on (0x007E1752).
#[derive(Resource)]
pub struct LightLayout {
    pub stamp: paragon_core::rendering::light_group::LayoutStamp,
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

/// The light subset index a cut set on an actor's model (`Actor::SetModelPlace` 0x007CF450, [`paragon_core::rendering::light_group::CutActorSubset`]):
/// the figure is shaded by it (`LightSubsetOf` 0x004622C0 gives the model's own index) in place of the one under where it stands, until
/// the cut lets the actor go. -1 is none (`GetLightSubset` 0x00A49010's no subset).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldSubset(pub i32);

/// The room a cut gave the model of a figure of its own (`EC::Cutscene::Actor::UpdateRoom` 0x007D06C0 through
/// `GraphicsStructures::Object::SetRoom` 0x00548D50, at the end of `CutscenePlayer::Step` 0x007DD4C0): the figure's lights
/// are chosen by it in place of the room under where it stands, since the step finds the room again only where it moved
/// the actor along all three axes (`paragon_core::conversation::cutscene::step::step_updates_room`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldRoom(pub i32);

/// What a figure is lit by in its place: its room and the sun its cell gives it (`SetSunOf` 0x00462470).
#[derive(Clone, Copy)]
struct Place {
    room: Option<i32>,
    sun: SunOf,
}

/// The lights, sun share and probe of each figure mesh, chosen as ChooseForMoving chooses them, into its
/// material's registers.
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
            Option<&HeldRoom>,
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
            let (direction, colour) = lights.sun_char.unwrap_or_default();
            let Ok((transform, object, share, held, held_room)) = figures.get(figure) else {
                return Place {
                    room: None,
                    sun: SunOf {
                        share: 1.0,
                        direction: direction.core(),
                        colour: colour.core(),
                    },
                };
            };
            let at = transform.translation;
            let room = ground.as_ref().and_then(|g| match (held_room, object, &script) {
                (Some(held), ..) => Some(held.0),
                (None, Some(object), Some(script)) => g.room_of(&script.0, object.0),
                _ => g.room_at(at.to_array()),
            });
            // LightSubsetOf 0x004622C0: none while the occlusion switch (+0x121) is off.
            let subset = layout
                .light_occlusion
                .then(|| {
                    light_subset_of(held.map(|h| h.0), || {
                        grid.as_ref().and_then(|g| g.0.light_subset(at.truncate().core()))
                    })
                }) // GetLightSubset CALL 0x00A49010 at 0x00A468CD, 0x007CF450's held index otherwise
                .flatten()
                .map(|s| lights.sun_subsets.get(s).map_or(&[][..], Vec::as_slice));
            let mut seen = share.map_or_else(Default::default, |s| s.1);
            // The at-once: 0x004645C8, given to SetSunOf at 0x004645FF.
            let at_once = seen.at_once(stamp);
            let sun = set_sun_of(
                share.map(|s| s.0),
                at_once,
                lights.sun_occluded_char,
                subset,
                direction.core(),
                colour.core(),
                step,
            );
            commands.entity(figure).insert(SunShare(sun.share, seen));
            Place { room, sun }
        });
        // The mesh's bounding sphere in the level's space, as the effect lights take it (vfx.rs).
        let world = global.affine();
        let centre = to_level.transform_point3(world.transform_point3(Vec3::from(aabb.center)));
        // The centre is transformed, the radius is not scaled by the node's matrix (0x00A24A0C-0x00A24AB3).
        let size = Vec3::from(aabb.half_extents).length();
        let candidates = candidates(&lights.fills, &lights.light_vis, centre, size, place.room);
        let is_new = lit.is_none();
        let mut fresh = FigureLit::new(lights.limits.statics);
        // `atOnce`: the state's +0x214 against the manager's +0xD4 (0x004645C8), raised by `MarkLayoutChanged` (0x00461F60)
        // from the cutscene player (`drive_render_state`), and true on a new state's first choice.
        let state = match lit {
            Some(lit) => {
                let lit = lit.into_inner();
                let at_once = lit.seen.at_once(stamp); // 0x004645C8
                // The list's limit as it is now (+0x6C's +0x4, which `ApplyQuality` 0x00462210 sets again where the
                // graphics detail changes).
                lit.statics.set_limits(lights.limits.statics);
                lit.statics.choose_for(&candidates, at_once, step); // the static group's CALL 0x00463E40 at 0x004646A8
                &*lit
            }
            None => {
                let at_once = fresh.seen.at_once(stamp); // 0x004645C8
                fresh.statics.choose_for(&candidates, at_once, step); // CALL 0x00463E40 at 0x004646A8
                &fresh
            }
        };
        let given: Vec<crate::render::material::static_mesh::PointLight> = state
            .statics
            .slots()
            .iter()
            .filter_map(|slot| {
                let lamp = lights.fills.get(slot.id)?;
                Some(crate::render::material::static_mesh::PointLight {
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
        // A room level has no sun (GetSun): its registers stay zero.
        let sun = if lights.sun_char.is_some() {
            place.sun.colour.glam().extend(1.0)
        } else {
            Vec4::ZERO
        };
        // At graphics detail 0 with a black figure sun, the figures' second static lamp is the sun
        // (`ChooseForMoving` 0x0046471D, core's `low_detail_sun`).
        let detail = script.as_ref().map(|s| s.0.interface.graphics_detail_level);
        let sun_colour = lights.sun_char.map_or([0.0; 3], |(_, c)| c.to_array());
        let low_detail = (detail == Some(0))
            .then(|| {
                // The list as the static group's ChooseFor sorted it for this mesh (0x004646A8, read at 0x0046477A).
                let lamps: Vec<(paragon_core::math::Vec3, [f32; 3])> =
                    paragon_core::rendering::light_group::light_before_order(&candidates)
                        .iter()
                        .filter_map(|c| lights.fills.get(c.id))
                        .map(|l| (l.at.core(), l.colour.to_array()))
                        .collect();
                paragon_core::rendering::light::low_detail_sun(0, sun_colour, &lamps, centre.core())
            })
            .flatten();
        let (sun, sun_direction) = match low_detail {
            Some((direction, colour)) => (
                Vec3::from_array(colour).extend(1.0),
                crate::coords::to_bevy(direction.glam()).extend(1.0),
            ),
            None => (
                sun,
                if lights.sun_char.is_some() {
                    crate::coords::to_bevy(place.sun.direction.glam())
                        .normalize_or_zero()
                        .extend(1.0)
                } else {
                    Vec4::ZERO
                },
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
    use paragon_core::rendering::light_choice::STATIC_LIGHTS;
    use paragon_core::rendering::light_group::FADE_RATE;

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

    /// `LightState::Reset` (0x0046A4E0): a new figure's state holds no lights (its registers zeroed, 0x0046A50C).
    #[test]
    fn reset_0x0046a4e0_holds_no_lights() {
        assert!(FigureLit::new(STATIC_LIGHTS).statics.slots().is_empty());
    }

    /// `ChooseFor` (0x00463E40) holds the figures' static group to its list's limit (+0x6C's +0x4), which `ApplyQuality`
    /// (0x00462210) sets to three above graphics detail 0: of five scoring lamps, a new state holds the best three.
    #[test]
    fn apply_quality_0x00462210_a_figure_takes_three_static_lights_at_most() {
        let mut lit = FigureLit::new(paragon_core::rendering::light_group::apply_quality(1).statics);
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

    /// A level of one figure lamp beside the origin, its root, and the frame's choice as `Renderer::DrawVisible`
    /// (0x0045BDB0) runs it: no device, no window.
    fn level() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<LightLayout>()
            .init_resource::<Assets<DaoCharacter>>()
            .insert_resource(LevelLights::of_fills(
                vec![lamp(0, 10.0, 1.0)],
                paragon_core::rendering::light_group::apply_quality(1),
            ))
            .add_systems(Update, light_figures);
        app.world_mut().spawn((LevelRoot, GlobalTransform::default()));
        app
    }

    /// A figure's mesh at the origin, in the camera's visible list or out of it.
    fn mesh(app: &mut App, seen: ViewVisibility) -> Entity {
        app.world_mut()
            .spawn((
                Player,
                Transform::default(),
                GlobalTransform::default(),
                PathMaterials {
                    vanilla: Vanilla::Character(Handle::default()),
                    instance: None,
                },
                Aabb::from_min_max(Vec3::splat(-0.5), Vec3::splat(0.5)),
                seen,
            ))
            .id()
    }

    /// One frame of `seconds`.
    fn frame(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    /// The static lights a mesh's state holds, none where it has never chosen.
    fn held(app: &App, mesh: Entity) -> Option<Vec<paragon_core::rendering::light_group::Slot>> {
        app.world()
            .get::<FigureLit>(mesh)
            .map(|lit| lit.statics.slots().to_vec())
    }

    /// 0x0045BE60-0x0045BE71: each renderable of the visible list gets `ChooseLightsOf` (0x004654E0), every one of them.
    #[test]
    fn draw_visible_0x0045bdb0_chooses_lights_for_each_visible_renderable() {
        let mut app = level();
        let meshes = [
            mesh(&mut app, ViewVisibility::VISIBLE),
            mesh(&mut app, ViewVisibility::VISIBLE),
        ];
        frame(&mut app, 0.0);
        for mesh in meshes {
            let slots = held(&app, mesh).expect("chosen");
            assert_eq!(slots.iter().map(|slot| slot.id).collect::<Vec<_>>(), [0]);
        }
    }

    /// The loop's only source is the visible list: a renderable out of it gets no choice, beside one in it that does,
    /// and a state it holds stays as it was however long it is hidden, its fades not run.
    #[test]
    fn draw_visible_0x0045bdb0_leaves_a_hidden_renderable_lights_as_they_were() {
        use paragon_core::rendering::light_group::Fade;
        let mut app = level();
        let seen = mesh(&mut app, ViewVisibility::VISIBLE);
        let never = mesh(&mut app, ViewVisibility::HIDDEN);
        frame(&mut app, 0.0);
        let before = held(&app, seen).expect("chosen");
        assert_eq!(before[0].weight(), 1.0);
        assert!(held(&app, never).is_none());
        // The lamp goes out of reach while the mesh is hidden: nothing chooses for it, so it still holds the lamp in full.
        app.world_mut().resource_mut::<LevelLights>().fills[0].at = Vec3::new(1000.0, 0.0, 0.0);
        *app.world_mut().get_mut::<ViewVisibility>(seen).unwrap() = ViewVisibility::HIDDEN;
        frame(&mut app, 0.1);
        frame(&mut app, 0.1);
        assert_eq!(held(&app, seen).unwrap(), before);
        assert!(held(&app, never).is_none());
        // Seen again, it chooses again: the lamp starts its fade out only now.
        *app.world_mut().get_mut::<ViewVisibility>(seen).unwrap() = ViewVisibility::VISIBLE;
        frame(&mut app, 0.1 / FADE_RATE);
        let after = held(&app, seen).unwrap();
        assert_eq!(after[0].fade, Fade::Out);
        assert!(after[0].weight() > 0.0);
    }

    /// The choice follows the camera's set (0x0045BE3D) and comes before the draw (0x0045BE8E): a renderable that comes
    /// into the visible list is chosen for in that very frame, at once in full (its state's first choice).
    #[test]
    fn draw_visible_0x0045bdb0_chooses_in_the_frame_a_renderable_becomes_visible() {
        let mut app = level();
        let mesh = mesh(&mut app, ViewVisibility::HIDDEN);
        frame(&mut app, 0.1);
        assert!(held(&app, mesh).is_none());
        *app.world_mut().get_mut::<ViewVisibility>(mesh).unwrap() = ViewVisibility::VISIBLE;
        frame(&mut app, 0.1);
        let slots = held(&app, mesh).expect("chosen");
        assert_eq!((slots[0].id, slots[0].weight()), (0, 1.0));
    }

    /// 0x0045BE57-0x0045BE5B: with an empty visible list the loop is passed over and nothing is chosen for.
    #[test]
    fn draw_visible_0x0045bdb0_an_empty_visible_list_chooses_nothing() {
        let mut app = level();
        let meshes = [
            mesh(&mut app, ViewVisibility::HIDDEN),
            mesh(&mut app, ViewVisibility::HIDDEN),
        ];
        frame(&mut app, 0.1);
        for mesh in meshes {
            assert!(held(&app, mesh).is_none());
        }
    }

    use crate::render::material::{character::DaoCharacterParams, static_mesh::PointLight};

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
