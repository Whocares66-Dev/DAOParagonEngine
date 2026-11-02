//! The explore camera's two fades (#151), read in the exe (GOG 1.05) for this.
//!
//! What touches the camera fades (SceneCameraManager's 0x006C4130, each update after the camera is placed): every
//! object it has faded is first given a target of 1 (0x006C3C80(1, -1)); then, unless the game mode is a
//! conversation, a cutscene or the fly camera (4, 5, 6), the scene's OverlapSphere (0x00648C00 over PhysicsScene slot
//! 12, 0x0082E980) is asked for the shapes within 0.25 m of the camera's place (+0x70) under mask 2, the .phy's
//! Creatures flag a creature's body capsules carry (DAOLib dev/COLLISION.md section 1, dev/COMBAT.md), and each
//! shape's object is given a target of 0.05 (0x00C038E8). Each object's alpha (its +0x194, the last given its model)
//! then moves toward its target at 5 a second (0x00C038EC) and is written to the object (+0x190, 0x00695060), whose
//! model takes it as its opacity (0x00695080 -> the model's slot 8); an object back at 1 leaves the list. Inferred: the
//! step is the manager's (at most 0.15 s, as the pull-in's), and only creatures are met (a placeable's .phy shapes
//! carry the Placeables flag, not Creatures). Drawn as the corpse's fade is (scripting/death.rs's `fade_part`):
//! mml_fOpacityMultiplier on the character materials, blended.
//!
//! The roofs (the cutoff system; DAOLib dev/CAMERA.md called it the roof fade): the explore controller's update
//! (0x0076F5A0) asks whether the camera is more than the area's cutoff height above the orbit's focus (slot 14, +0x38,
//! 0x0076F6E0: the scene camera's z less the focus's), the height being 3, 4 or 5.5 m (0x00B1D91C) by the level's
//! EnvAreaCutoffHeight (3129, the ChunkManager's +0x78) in a level of rooms (ChunkManager +0x7C = 2, the controller's
//! +0x9D, 0x0067B860), else 5.5 m (0x0076FD30). As the answer changes, the game-mode controller's fade (0x00640250,
//! +0xB0) runs to 0 (above) or 1 over 0.2 s (0x00C0E040), at once when the view is reset behind the leader
//! (0x00770FF0), its value start + (end - start)(1 + sin(pi t - pi/2)) / 2 (0x005CC4D0, 0x005CBC90). The area's
//! update (0x0068AF30) hands it to its world's cutoff (0x00538060 -> 0x004670C0), which holds it at 1 unless the
//! system is on (its +0x4C, the level's EnvAreaCutoffSystemEnabled, 3134, read into ChunkManager +0x74 and defaulting to
//! a level of rooms, copied at 0x005C9788) and gives it to every mesh node of the scene the cut-away test passes
//! (0x00466F40 -> 0x00466930): its material's opacity set to it (Graphics::SetMaterialOpacity; a material without the
//! parameter is switched to a blended one), and the node hidden at 0. The test is the mesh's +0x1C9 (its slot +0x8C,
//! 0x0055B460), which the mesh takes from its blueprint's +0x1A8 (slot 0xA8, 0x0055B972), where the mesh loader keeps
//! MMHMeshCutAway (6193, 0x00595058-0x00595069; the cut-away meshes are named MshFade_), core's MeshRef::cutAway here.
//! A conversation or a cutscene shows the roofs while it lasts (0x006403F0).
//!
//! The cutoff's value reaches more than the roofs. 0x004670C0 stores it in the global 0x00BF73FC before it looks at its
//! own switch, so the SpeedTree draws see the roofs' fade in every level ([`SceneCutoff`]): below 1 the first forest's
//! draw (0x005333D0) skips its trees' branches, fronds and leaves, a tree with collision objects being put in that
//! forest (0x005CBDE0 at 0x005CC00B), so the tactical view in Lothering shows the tree's shadows and not the tree
//! (trees.rs). Not ported: the trees it hides are collected (0x00536200, the list 0x00C316F8) and drawn by
//! Renderer::SOSMRenderFadedSpeedTrees (0x0046F590 -> 0x00534CF0) with g_fAlphaMultiplier max(value, 0.12) and the
//! render class transparent (0x0052CC60); inferred from the class's name, into the shadow map, which Paragon's trees
//! (no sun shadows of their own yet) have no counterpart of. Nor the emitters: the visitor (0x00466F40) writes the
//! value into the opacity (+0x4E0) of the emitter nodes (kinds 6 and 7 the sprite emitters, 0x13 the mesh emitter,
//! 0x14 inferred another, 0x16 the emitter group, which gives it to each of its emitters, 0x0053D790) of an object
//! whose flags have bit 8, which a room's placed model gets from its EnvModelCutAwayOverride (3109) of 2 (0x0053A510
//! -> Object slot 0x148, 0x00546650, which also sets every mesh of it cut away; 1 clears them all): the candles,
//! fires, torches and sun beams placed in rooms. Core's room reader does not give the field yet.

use crate::creature::body_shapes::{BodyShapes, body_shapes};
use crate::render::material_fade::{CameraFaded, FadeAssets};
use crate::render::render_path::PathMaterials;
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::sync::Arc;

/// The near fade's sphere about the camera, its alpha and its speed a second (its mask is the bodies', body_shapes.rs).
const NEAR_RADIUS: f32 = 0.25;
const NEAR_ALPHA: f32 = 0.05;
const NEAR_SPEED: f32 = 5.0;
/// The scene camera manager's longest step (0x00C038F4).
const MANAGER_STEP: f32 = 0.15;
/// The cutoff heights by EnvAreaCutoffHeight (0x00B1D91C), the height otherwise (0x00B1D924), and the roofs' fade's
/// length (0x00C0E040).
const CUTOFF_HEIGHTS: [f32; 3] = [3.0, 4.0, 5.5];
const CUTOFF_DEFAULT: f32 = 5.5;
const ROOF_FADE: f32 = 0.2;

pub struct CameraFadePlugin;

impl Plugin for CameraFadePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cutoff>()
            .init_resource::<RoofFade>()
            .init_resource::<SceneCutoff>()
            .init_resource::<NearFade>()
            .add_systems(
                PostUpdate,
                (fade_near, fade_roofs, crate::world::doors::fade_doors)
                    .in_set(CameraFadeSystems)
                    .after(TransformSystems::Propagate),
            );
    }
}

/// The fades' systems, which what reads [`SceneCutoff`] runs after.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraFadeSystems;

/// The value the cutoff was last given (0x004670C0 stores it in the global 0x00BF73FC before its own switch, +0x4C, is
/// looked at): the roofs' fade whether or not the level's cutoff system is on, 1 in a conversation or a cutscene. The
/// SpeedTree draws read it (trees.rs).
#[derive(Resource)]
pub struct SceneCutoff(pub f32);

impl Default for SceneCutoff {
    fn default() -> Self {
        Self(1.0)
    }
}

/// A mesh node marked MMHMeshCutAway (level.rs): a roof or upper floor the cutoff fades.
#[derive(Component)]
pub struct CutAway;

/// The area's cutoff: whether the system is on, and the height above the focus past which the roofs fade.
#[derive(Resource)]
pub struct Cutoff {
    enabled: bool,
    height: f32,
}

/// Off, at 0x0076FD30's default height.
impl Default for Cutoff {
    fn default() -> Self {
        Self {
            enabled: false,
            height: CUTOFF_DEFAULT,
        }
    }
}

impl Cutoff {
    /// The explore controller's slot 0x38 (0x0076F6E0), the test the cutoff's fade follows: whether the camera is more
    /// than the cutoff height above the orbit's focus. True with no explore camera on (the cursor's pick, controls.rs,
    /// takes a null controller as true).
    pub fn camera_above(&self, camera: &crate::camera::GameCamera) -> bool {
        camera
            .eye_and_focus()
            .is_none_or(|(eye, focus)| eye.z - focus.z > self.height)
    }

    /// The level's, from its layout (none: off).
    pub fn of(layout: Option<&daolib_sys::LevelLayout>) -> Self {
        let Some(layout) = layout else { return Self::default() };
        let rooms = !layout.chunked;
        let height = layout
            .cutoff_height
            .and_then(|h| usize::try_from(h).ok())
            .and_then(|h| CUTOFF_HEIGHTS.get(h))
            .filter(|_| rooms)
            .copied()
            .unwrap_or(CUTOFF_DEFAULT);
        Self {
            enabled: layout.cutoff_enabled.unwrap_or(rooms),
            height,
        }
    }
}

/// The game-mode controller's fade (+0xB0) and the controller's state of it (+0x9C), and the value last given the
/// cut-away meshes.
#[derive(Resource)]
struct RoofFade {
    above: bool,
    value: f32,
    from: f32,
    to: f32,
    length: f32,
    time: f32,
    shown: f32,
}

impl Default for RoofFade {
    fn default() -> Self {
        Self {
            above: false,
            value: 1.0,
            from: 1.0,
            to: 1.0,
            length: 0.0,
            time: 0.0,
            shown: 1.0,
        }
    }
}

impl RoofFade {
    /// 0x00640250: toward 0 (`above`) or 1 over `length`, at once for none.
    fn start(&mut self, above: bool, length: f32) {
        self.from = self.value;
        self.to = if above { 0.0 } else { 1.0 };
        self.length = length;
        self.time = 0.0;
        if length <= 0.0 {
            self.value = self.to;
        }
    }

    /// 0x005CC4D0: the step, eased by 0x005CBC90.
    fn step(&mut self, dt: f32) {
        if self.length > 0.0 && self.time < self.length {
            self.time = (self.time + dt).min(self.length);
            let t = self.time / self.length;
            let s = (std::f32::consts::PI * t - std::f32::consts::FRAC_PI_2).sin();
            self.value = self.from + (self.to - self.from) * (s + 1.0) * 0.5;
        }
    }
}

/// The objects the near fade holds: each creature's alpha and target, by its entity.
#[derive(Resource, Default)]
struct NearFade {
    alphas: HashMap<Entity, (f32, f32)>,
}

/// The script world and what says whether a conversation or a cutscene is on.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Scene<'w> {
    pub(crate) world: Res<'w, crate::scripting::ScriptWorld>,
    dialogue: Res<'w, crate::conversation::dialogue::Dialogue>,
    cutscenes: Res<'w, crate::conversation::cutscene::Cutscenes>,
}

impl Scene<'_> {
    /// Whether the game is in a mode the near fade skips or the roofs show in: a conversation or a cutscene.
    pub(crate) fn on(&self) -> bool {
        self.cutscenes.playing.is_some() || self.dialogue.speaker(&self.world).is_some()
    }
}

/// Whether a posed body overlaps the camera sphere (0x006C4130 over 0x0082E980), through CPU PhysX (#306).
/// The body pose supplied by DAOLib uses the old SDK's local-y capsule convention.
fn within(shape: &daolib_sys::PhysicsShape, at: Affine3A, point: Vec3, reach: f32) -> bool {
    let scale = at.matrix3.y_axis.length();
    let geometry = match shape.kind {
        daolib_sys::ShapeKind::Capsule => {
            let a = at.transform_point3(Vec3::new(0.0, -shape.height * 0.5, 0.0));
            let b = at.transform_point3(Vec3::new(0.0, shape.height * 0.5, 0.0));
            daolib_sys::Geometry::Capsule {
                a: a.to_array(),
                b: b.to_array(),
                radius: shape.radius * scale,
            }
        }
        daolib_sys::ShapeKind::Sphere => daolib_sys::Geometry::Sphere {
            centre: Vec3::from(at.translation).to_array(),
            radius: shape.radius * scale,
        },
        daolib_sys::ShapeKind::Box => {
            let (scale, rotation, centre) = at.to_scale_rotation_translation();
            daolib_sys::Geometry::Box {
                centre: centre.to_array(),
                rotation: rotation.to_array(),
                half_extents: (Vec3::from_array(shape.dimensions) * scale.abs()).to_array(),
            }
        }
        daolib_sys::ShapeKind::Other => return false,
    };
    geometry.overlaps_sphere(point.to_array(), reach)
}

/// 0x006C4130: the creatures within 0.25 m of the camera faded to 0.05, the rest back to 1, at 5 a second.
#[allow(clippy::too_many_arguments)]
fn fade_near(
    mut commands: Commands,
    time: Res<Time>,
    game: Res<crate::camera::GameCamera>,
    install: Res<crate::world::level::Install>,
    scene: Scene,
    mut near: ResMut<NearFade>,
    mut read: Local<HashMap<String, Arc<Vec<daolib_sys::PhysicsShape>>>>,
    objects: Query<&crate::scripting::ScriptObject>,
    figures: Query<(Entity, &crate::creature::figure::FigureOf, Option<&BodyShapes>)>,
    roots: Query<&GlobalTransform, With<crate::world::level::LevelRoot>>,
    globals: Query<&GlobalTransform>,
    children: Query<&Children>,
    parts: Query<&crate::render::vfx::PhysicsPart>,
    names: Query<&Name>,
    mut meshes: Query<(&mut PathMaterials, Option<&CameraFaded>)>,
    mut assets: FadeAssets,
) {
    for target in near.alphas.values_mut() {
        target.1 = 1.0;
    }
    let eye = game.eye_and_focus().map(|(eye, _)| eye);
    if let Some(eye) = eye
        && !scene.on()
        && let Ok(root) = roots.single()
    {
        let to_level = root.affine().inverse();
        for (figure, of, shapes) in &figures {
            let entity = of.0;
            if !objects.contains(entity) {
                continue;
            }
            let Some(shapes) = shapes else {
                // A figure with no parts is given none, so it is not looked at again.
                let bound = body_shapes(&install.0, &mut read, figure, &children, &parts, &names).unwrap_or_default();
                commands.entity(figure).try_insert(BodyShapes(bound));
                continue;
            };
            let touched = shapes.0.iter().any(|(node, local, shape)| {
                globals
                    .get(*node)
                    .is_ok_and(|g| within(shape, to_level * g.affine() * *local, eye, NEAR_RADIUS))
            });
            if touched {
                near.alphas.entry(entity).or_insert((1.0, 1.0)).1 = NEAR_ALPHA;
            }
        }
    }
    let step = NEAR_SPEED * time.delta_secs().min(MANAGER_STEP);
    let mut done = Vec::new();
    for (&entity, (alpha, target)) in near.alphas.iter_mut() {
        // A corpse's own fade (scripting/death.rs's `fade_corpses`) takes its materials: the camera's lets go of them.
        let decaying = objects
            .get(entity)
            .ok()
            .and_then(|o| scene.world.0.get(o.0))
            .is_none_or(|o| o.creature.decay.fade.is_some());
        if decaying {
            for part in children.iter_descendants(entity) {
                if meshes.get(part).is_ok_and(|(_, f)| f.is_some()) {
                    commands.entity(part).try_remove::<CameraFaded>();
                }
            }
            done.push(entity);
            continue;
        }
        let was = *alpha;
        *alpha = if *alpha < *target {
            (*alpha + step).min(*target)
        } else {
            (*alpha - step).max(*target)
        };
        if *alpha != was || *alpha >= 1.0 {
            for part in children.iter_descendants(entity) {
                if let Ok((mut materials, faded)) = meshes.get_mut(part) {
                    assets.set(&mut commands, part, &mut materials, faded, *alpha);
                }
            }
        }
        if *alpha >= 1.0 {
            done.push(entity);
        }
    }
    for entity in done {
        near.alphas.remove(&entity);
    }
}

/// The cutoff: the explore controller's test and the game-mode controller's fade, given to the cut-away meshes. The fade
/// runs on the real clock: `FrameUpdate` 0x005D75BA gives the game-mode controller's `Update` its timer (EclipseGame +0xB4),
/// not the world timer.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn fade_roofs(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut game: ResMut<crate::camera::GameCamera>,
    cutoff: Res<Cutoff>,
    scene: Scene,
    mut fade: ResMut<RoofFade>,
    mut scene_cutoff: ResMut<SceneCutoff>,
    mut meshes: Query<(Entity, &mut PathMaterials, Option<&CameraFaded>, &mut Visibility), With<CutAway>>,
    added: Query<(), Added<CutAway>>,
    mut assets: FadeAssets,
) {
    let reset = std::mem::take(&mut game.reset);
    match game.eye_and_focus() {
        Some((eye, focus)) => {
            // 0x0076F5A0: the fade started as the test's answer changes, at once on a reset.
            let above = eye.z - focus.z > cutoff.height;
            if above && (!fade.above || reset) {
                fade.start(true, if reset { 0.0 } else { ROOF_FADE });
                fade.above = true;
            } else if !above && (fade.above || reset) {
                fade.start(false, if reset { 0.0 } else { ROOF_FADE });
                fade.above = false;
            }
            fade.step(time.delta_secs());
        }
        // Another camera: the fade let go, the meshes shown again below.
        None => {
            *fade = RoofFade {
                shown: fade.shown,
                ..default()
            }
        }
    }
    let given = if scene.on() { 1.0 } else { fade.value };
    if scene_cutoff.0 != given {
        scene_cutoff.0 = given;
    }
    let shown = if cutoff.enabled { given } else { 1.0 };
    if shown == fade.shown && added.is_empty() {
        return;
    }
    fade.shown = shown;
    for (entity, mut materials, faded, mut visibility) in &mut meshes {
        assets.set(&mut commands, entity, &mut materials, faded, shown);
        let wanted = if shown <= 0.0 {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
}

#[cfg(test)]
mod geometry_tests {
    use super::*;
    use crate::creature::body_shapes::BODY_MASK;

    fn shape(kind: daolib_sys::ShapeKind) -> daolib_sys::PhysicsShape {
        daolib_sys::PhysicsShape {
            node: "Chest".into(),
            kind,
            position: [0.0; 3],
            rotation: Quat::IDENTITY.to_array(),
            dimensions: [1.0, 0.5, 0.25],
            radius: 0.4,
            height: 2.0,
            allow_emitter_spawn: false,
            volume: 0.0,
            mask: BODY_MASK,
        }
    }

    #[test]
    fn camera_overlap_follows_a_scaled_and_turned_body_capsule() {
        let capsule = shape(daolib_sys::ShapeKind::Capsule);
        let at = Affine3A::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            Vec3::new(3.0, 2.0, 1.0),
        );
        assert!(within(&capsule, at, Vec3::new(5.0, 3.0, 1.0), NEAR_RADIUS));
        assert!(!within(&capsule, at, Vec3::new(5.0, 3.1, 1.0), NEAR_RADIUS));
        assert!(within(&capsule, at, Vec3::new(6.0, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(&capsule, at, Vec3::new(6.1, 2.0, 1.0), NEAR_RADIUS));
    }

    #[test]
    fn camera_overlap_uses_scaled_box_and_sphere_solids() {
        let at = Affine3A::from_scale_rotation_translation(
            Vec3::new(2.0, 1.0, 0.5),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            Vec3::new(3.0, 2.0, 1.0),
        );
        let box_shape = shape(daolib_sys::ShapeKind::Box);
        assert!(within(&box_shape, at, Vec3::new(3.7, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(&box_shape, at, Vec3::new(3.8, 2.0, 1.0), NEAR_RADIUS));
        assert!(within(&box_shape, at, Vec3::new(3.0, 2.0, 1.0), NEAR_RADIUS));
        let sphere = shape(daolib_sys::ShapeKind::Sphere);
        assert!(within(&sphere, at, Vec3::new(3.6, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(&sphere, at, Vec3::new(3.7, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(
            &shape(daolib_sys::ShapeKind::Other),
            at,
            Vec3::new(3.0, 2.0, 1.0),
            NEAR_RADIUS
        ));
    }
}
