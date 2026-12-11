//! Figure framing and the portrait lighting rig.

use super::Aim;
use crate::render::frame_space::srgb_to_linear_rgb;
use crate::render::material::{character::DaoCharacterParams, static_mesh::PointLight};
use crate::transforms::head_transform;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::Install;
use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;
use paragon_core::gui::portrait::{PORTRAIT_LIGHT_PROBE, PORTRAIT_LIGHT_RIG, Pose};

/// The portrait camera and its light, which follow the figure's head.
#[derive(Component)]
pub(crate) struct Rig;

/// `PlaceCamera` (0x007F3130) for the studio's figure `sitter` in its scene `scene`: the head read as
/// `CCCreature::HeadTransform` (0x006A1EF0) reads it, after the clone's pose and turn are set (`RefreshClone`'s clip
/// time, then `SetOrientation` at 0x007F35CD), its transforms brought up to date ([`head_transform`]). The studio runs
/// before the frame's propagation: the sitter's nodes, drawn earlier in the frame (`draw_sitters`), and the pose
/// expression clip has just written are not in their `GlobalTransform`s yet. None where the scene is gone.
pub(super) fn shoot(
    sitter: Entity,
    scene: Entity,
    pose: &Pose,
    rig: &PortraitRig,
    children: &Query<&Children>,
    names: &Query<&Name>,
    transforms: &TransformHelper,
) -> Option<Shot> {
    let scene = crate::transforms::world_transform(transforms, scene)?;
    let head = head_transform(sitter, children, names, transforms);
    Some(place_camera(&scene, head, pose, rig))
}

/// Where PlaceCamera (0x007F3130) puts the camera and the rig for a figure whose `head` node is at `head` (Bevy's
/// space; none for a figure with no such node), in a scene whose root is `scene` (the game's axes, the figure at its
/// origin).
pub(super) struct Shot {
    pub(super) camera: Transform,
    /// The rig's figure lights: place (Bevy's space), radius, colour.
    pub(super) lights: [(Vec3, f32, Vec3); 3],
}

fn place_camera(scene: &GlobalTransform, head: Option<Vec3>, pose: &Pose, rig: &PortraitRig) -> Shot {
    let (_, turn, _) = scene.to_scale_rotation_translation();
    let to_scene = scene.affine().inverse();
    let head = head.map(|head| to_scene.transform_point3(head).core());
    // The camera's place and turn in the scene's frame; the camera is handed the conjugate of its turn, whose -Z it
    // looks along and whose +Y is up, as Bevy's camera.
    let place = paragon_core::gui::portrait::place_camera(pose, head);
    // The rig at (LightX, LightY, LightZ) in the scene's frame, each figure light at its own place from it.
    let lights = rig
        .lights
        .map(|(colour, radius, local)| (scene.transform_point(pose.light.glam() + local), radius, colour));
    Shot {
        camera: Transform::from_translation(scene.transform_point(place.eye.glam()))
            .with_rotation(turn * place.view.conjugate().glam()),
        lights,
    }
}

/// The portrait's lights on a character material, as the engine has them (lib-agent-2, the rig el_lr_new_day2.mmh and
/// the row's LightX/Y/Z as the rig's place in the portrait scene): three static point lights in the material's three
/// slots, no ambient (the probe el_lp_outside_day has none), no sun, no lamps of the room.
pub(crate) fn light(params: &mut DaoCharacterParams, lights: &[(Vec3, f32, Vec3); 3]) {
    params.ambient = Vec4::new(0.0, 0.0, 0.0, params.ambient.w);
    params.sun_color = Vec4::ZERO;
    params.irradiance = [Vec4::ZERO; 12];
    params.set_lights(&lights.map(|(position, reach, colour)| PointLight {
        position,
        reach,
        colour,
    }));
    // No fog in the portrait's scene: `Setup` (0x007F3E20) calls no fog setter on it, so its fog list is the
    // constructor's empty one, which `ISceneInstance::GetFogParameters` (0x00539810) answers as no data.
    params.fog_scene = crate::render::material::scene_fog::FogScene::None.uniform();
    params.dynamic_light = [Vec4::ZERO; 2];
}

/// The portrait scene's rig and probe, read from the files its Setup (0x007F3E20) loads them from: `portrait_lightrig`
/// from el_lr_new_day2.mmh, whose figure lights (affect domain 1, three) light the figure, each at its place in the
/// rig's frame (colour, radius, place); `portrait_lightprobe` from el_lp_outside_day.mmh, whose reflection cube gives
/// the specular (its irradiance is zero: no ambient).
#[derive(Resource, Clone, Default)]
pub(crate) struct PortraitRig {
    pub(crate) lights: [(Vec3, f32, Vec3); 3],
    pub(crate) cube: String,
}

/// The rig read once the install is there.
pub(crate) fn read_rig(mut commands: Commands, install: Option<Res<Install>>, rig: Option<Res<PortraitRig>>) {
    let (None, Some(install)) = (rig, install) else {
        return;
    };
    let layout = |file: &str| {
        install
            .0
            .read(file)
            .and_then(|b| paragon_assets::Layout::parse(&b))
            .map_err(|e| warn!("portrait: {file}: {e}"))
            .ok()
    };
    let mut lights = [(Vec3::ZERO, 0.0, Vec3::ZERO); 3];
    if let Some(rig) = layout(&format!("{PORTRAIT_LIGHT_RIG}.mmh")) {
        for (slot, lamp) in lights.iter_mut().zip(rig.lamps.iter().filter(|l| l.affect_domain == 1)) {
            let colour = srgb_to_linear_rgb(Vec3::from_array(lamp.colour));
            *slot = (colour, lamp.radius, Vec3::from_array(lamp.at));
        }
    }
    let cube = layout(&format!("{PORTRAIT_LIGHT_PROBE}.mmh"))
        .and_then(|probe| probe.probes.first().map(|p| p.cube.clone()))
        .unwrap_or_default();
    info!("portrait: the rig's figure lights {lights:?}, the probe's cube {cube:?}");
    commands.insert_resource(PortraitRig { lights, cube });
}

pub(crate) fn aim(
    root: Entity,
    pose: &Pose,
    rig: &PortraitRig,
    children: &Query<&Children>,
    named: &Query<(&Name, &GlobalTransform)>,
    transforms: &Query<&GlobalTransform>,
) -> Option<Aim> {
    // A node of the figure by its name, in any case.
    let node = |name: &str| {
        children.iter_descendants(root).find_map(|d| {
            named
                .get(d)
                .ok()
                .filter(|(n, _)| n.as_str().eq_ignore_ascii_case(name))
                .map(|(_, t)| *t)
        })
    };
    let head = node("head")?;
    // The figure's axes (the game's: +z up), in the world; its front is where its eyes look (the "eyeLookAt" node is
    // before the face), else its body's +y.
    let rotation = transforms.get(root).ok()?.rotation();
    let up = rotation * Vec3::Z;
    let eyes = node("eyeLookAt").map(|t| t.translation());
    let flat = |v: Vec3| (v - up * v.dot(up)).try_normalize();
    let forward = eyes
        .and_then(|e| flat(e - head.translation()))
        .or_else(|| flat(rotation * Vec3::Y))?;
    // The figure faces as its body does: its pelvis node's own +Z (the nodes' axes are the loader's; the pelvis turns
    // with the body in an animation, which the walker's own turn does not show), else the creature's +y. (PlaceCamera
    // reads only the head node's place; the clone it turns is in the pose of its own.)
    let pelvis = node("pelvis").map(|t| t.rotation());
    let face = pelvis.and_then(|r| flat(r * Vec3::Z)).unwrap_or(forward);
    let right = face.cross(up).normalize_or_zero();
    // The engine's camera (PlaceCamera, as DAOTurnBased read it in the exe): 10 degrees of view, so three times the
    // table's distance from the head node; the clone is turned by the rotation (the camera goes round it the other way)
    // and the camera pitched; the Z and X adjusts move the camera and its aim together, in metres, up and right.
    let origin = transforms.get(root).map_or(Vec3::ZERO, GlobalTransform::translation);
    let turn = Quat::from_axis_angle(up, pose.rotation.to_radians());
    let direction = turn * Quat::from_axis_angle(right, pose.pitch.to_radians()) * face;
    Some(Aim {
        direction,
        up,
        // The scene's frame has +Y the way the clone faces and the camera sits, X to the clone's right, Z up, its
        // origin where the clone stands; the camera goes round the figure here instead of the figure round, so the
        // lights go with it.
        lights: rig.lights.map(|(colour, radius, at)| {
            let scene = pose.light.glam() + at;
            (
                origin + turn * (face * scene.y + right * scene.x + up * scene.z),
                radius,
                colour,
            )
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::super::studio::SCENE_AT;
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// Fixture: the head node's height over the sitter's feet, metres, as two nodes give it.
    const NECK: f32 = 1.5;
    const HEAD_OVER_NECK: f32 = 0.2;

    /// `PlaceCamera` (0x007F3130) frames the clone from its head as `CCCreature::HeadTransform` (0x006A1EF0) reads it,
    /// the node's transforms brought up to date: a sitter drawn this frame, nothing of it propagated, is framed from
    /// its head where it stands in the portrait's scene, not from the origin.
    #[test]
    fn a_sitter_drawn_this_frame_is_framed_from_where_its_head_stands() {
        let mut world = World::new();
        // The scene in the game's axes, as the studio turns it: the game's z up under Bevy's y up.
        let scene_at =
            Transform::from_translation(SCENE_AT).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
        let scene = world.spawn(scene_at).id();
        let sitter = world.spawn((Transform::IDENTITY, ChildOf(scene))).id();
        let neck = world
            .spawn((Name::new("neck"), Transform::from_xyz(0.0, 0.0, NECK), ChildOf(sitter)))
            .id();
        let head = world
            .spawn((
                Name::new("head"),
                Transform::from_xyz(0.0, 0.0, HEAD_OVER_NECK),
                ChildOf(neck),
            ))
            .id();
        // Nothing has propagated: the head's and the scene's GlobalTransforms are still at the origin.
        assert_eq!(world.get::<GlobalTransform>(head).unwrap().translation(), Vec3::ZERO);
        assert_eq!(world.get::<GlobalTransform>(scene).unwrap().translation(), Vec3::ZERO);
        let shot = world
            .run_system_once(
                move |children: Query<&Children>, names: Query<&Name>, transforms: TransformHelper| {
                    shoot(
                        sitter,
                        scene,
                        &Pose::DEFAULT,
                        &PortraitRig::default(),
                        &children,
                        &names,
                        &transforms,
                    )
                },
            )
            .unwrap()
            .unwrap();
        let rig = PortraitRig::default();
        // The head stands its height up the scene's z, Bevy's y.
        let head_at = SCENE_AT + Vec3::Y * (NECK + HEAD_OVER_NECK);
        let expected = place_camera(&GlobalTransform::from(scene_at), Some(head_at), &Pose::DEFAULT, &rig);
        assert!(
            shot.camera.translation.distance(expected.camera.translation) < 1e-3,
            "{:?} against {:?}",
            shot.camera.translation,
            expected.camera.translation
        );
    }
}
