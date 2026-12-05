//! What the cutscene's tests share.

use crate::conversation::cutscene::SKIP_MARKER;
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::prelude::*;
use paragon_core::conversation::cutscene::actions::ActionKind;
use paragon_core::conversation::cutscene::step;
use paragon_formats::cutscene::{
    Action, Actor, AnimateFace, Curve, Cutscene, Fog, FrameBufferEffect, Headtracking, JumpToCamera, JumpToPlace, Kind,
    LinkToActor, OrientationKey, PlayAnimation, PositionKey, Shake, SpeakLine, Transition, Vertex,
};
use paragon_formats::plot::LocalisedString;

/// A main-hand (slot 3) weapon with a sheathed node and, where `drawn_node`, a drawn one, in a world of its own.
pub(super) fn wielded_world(slot: i32, drawn_node: bool) -> (World, crate::world::level::Wielded) {
    let mut world = World::new();
    let holder = world.spawn_empty().id();
    let sheathed = world.spawn_empty().id();
    let drawn = drawn_node.then(|| (world.spawn_empty().id(), Transform::from_xyz(0.0, 1.0, 0.0)));
    let w = crate::world::level::Wielded {
        holder,
        slot,
        sheathed: (sheathed, Transform::from_xyz(0.0, 2.0, 0.0)),
        drawn,
    };
    (world, w)
}

/// `step::snap_to_walkmesh` over the app's vectors and the ground's own trace (a place as three floats).
pub(super) fn snap_to_walkmesh(place: Vec3, trace: impl Fn([f32; 3], f32) -> Option<f32>) -> Option<Vec3> {
    step::snap_to_walkmesh(place.core(), |p, range| trace(p.to_array(), range)).glam()
}

/// Fixture: a curve's vertex as the tests write one, with the transition from it to the next and that transition's
/// controls (absolute (time, value) points).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Key {
    pub time: f32,
    pub value: f32,
    pub transition: u8,
    pub control1: [f32; 2],
    pub control2: [f32; 2],
}

/// Fixture: a vertex with its transition, its controls at the origin.
pub(super) fn vertex(time: f32, value: f32, transition: u8) -> Key {
    Key {
        time,
        value,
        transition,
        ..Default::default()
    }
}

/// Fixture: a curve of a base and keys, each key's transition the one from it to the next (the last's kept too, as a file
/// may hold one for each vertex).
pub(super) fn curve(base: f32, keys: Vec<Key>) -> Curve {
    Curve {
        base,
        vertices: keys
            .iter()
            .map(|k| Vertex {
                time: k.time,
                value: k.value,
            })
            .collect(),
        transitions: keys
            .iter()
            .map(|k| Transition {
                kind: k.transition,
                control1: Vertex {
                    time: k.control1[0],
                    value: k.control1[1],
                },
                control2: Vertex {
                    time: k.control2[0],
                    value: k.control2[1],
                },
            })
            .collect(),
    }
}

/// Fixture: a curve of a base alone, no vertices.
pub(super) fn base(base: f32) -> Curve {
    Curve {
        base,
        ..Default::default()
    }
}

/// Fixture: a cut with nothing in it: no actors, every number 0, every flag clear, every name empty, its LOD frame's turn
/// all 0, and its clips' events fired (the reader's default).
pub(super) fn blank_cut() -> Cutscene {
    Cutscene {
        area: String::new(),
        run_time: 0.0,
        end_script: String::new(),
        blend_tree: String::new(),
        movie: String::new(),
        fps: 0,
        stage: String::new(),
        area_required: false,
        play_until_vo_completes: false,
        clip_events: true,
        enable_level_fbes: false,
        shadow_radius: 0.0,
        light_occlusion: false,
        lod_curves: Vec::new(),
        lod_origin_position: [0.0; 3],
        lod_origin_orientation: [0.0; 4],
        henchman_tag: String::new(),
        henchman_actions: Vec::new(),
        resources: Vec::new(),
        actors: Vec::new(),
    }
}

/// Fixture: an actor of id 0 with nothing set: no actions, no pose, no mapping, every number 0 (its scale and its pose's
/// speed too), every turn all 0, every flag clear.
pub(super) fn blank_actor() -> Actor {
    Actor {
        name: String::new(),
        id: 0,
        master: false,
        model: String::new(),
        creature: String::new(),
        mapping_tag: String::new(),
        mapping_required: false,
        origin_position: [0.0; 3],
        origin_orientation: [0.0; 4],
        final_position: [0.0; 3],
        final_orientation: [0.0; 4],
        camera_target: None,
        inventory: 0,
        pose: None,
        pose_speed: 0.0,
        pose_humanoid: false,
        transition_delay: 0.0,
        previous_pose: None,
        ambient_anim: 0,
        crust_target: None,
        lod: 0,
        scale: 0.0,
        actions: Vec::new(),
    }
}

/// Fixture: an action of a kind from 0 to 0, category 0, no curves.
pub(super) fn blank_action(kind: Kind) -> Action {
    Action {
        template: String::new(),
        start: 0.0,
        stop: 0.0,
        category: 0,
        curves: Vec::new(),
        kind,
    }
}

/// Fixture: an action of a type's number with its type's fields blank ([`blank_kind`]), from 0 to 0, category 0.
pub(super) fn action_of(number: u8) -> Action {
    blank_action(blank_kind(number))
}

/// Fixture: an animation with every field blank: no clip, speed and offset 0, no travel, no link.
pub(super) fn blank_animation() -> PlayAnimation {
    PlayAnimation {
        animation: String::new(),
        speed: 0.0,
        start_offset: 0.0,
        play_gad: false,
        blend_gad: false,
        extend_gad: false,
        apply_future_gads: false,
        link_to_movement: 0.0,
        link_distances: Vec::new(),
        gad_positions: Vec::new(),
        gad_orientations: Vec::new(),
    }
}

/// Fixture: a head tracking of a target (an actor's id, none for a negative one) with every other field blank.
pub(super) fn look_at(target: i32) -> Headtracking {
    Headtracking {
        target: u32::try_from(target).ok(),
        speed: 0.0,
        realign_start: false,
        realign_continue: false,
    }
}

/// Fixture: a stage camera jump to a tag, neither flag set.
pub(super) fn jump_to_camera(tag: &str) -> Kind {
    Kind::JumpToCamera(JumpToCamera {
        tag: tag.into(),
        place_default: false,
        henchman: false,
    })
}

/// Fixture: a stage place jump to a tag, looking at no place.
pub(super) fn jump_to_place(tag: &str) -> Kind {
    Kind::JumpToPlace(JumpToPlace {
        tag: tag.into(),
        look_at: String::new(),
    })
}

/// Fixture: a line of string id 0 with no text of its own.
fn line_zero() -> Option<LocalisedString> {
    Some(LocalisedString {
        strref: 0,
        text: String::new(),
    })
}

/// Fixture: the kind of a type's number with every field blank: 0, empty, clear; an actor's id 0, a line's string id 0
/// (the blank the tests fill). Panics for a number no constructor takes.
pub(super) fn blank_kind(number: u8) -> Kind {
    let kind = ActionKind::from_number(number).unwrap_or_else(|| panic!("no action of type {number}"));
    match kind {
        ActionKind::PlayAnimation => Kind::PlayAnimation(blank_animation()),
        ActionKind::MakeActiveCamera => Kind::MakeActiveCamera { camera: Some(0) },
        ActionKind::CameraFov => Kind::CameraFov,
        ActionKind::MoveSpline => Kind::MoveSpline,
        ActionKind::Rotate => Kind::Rotate,
        ActionKind::FrameBufferEffect => Kind::FrameBufferEffect(FrameBufferEffect {
            effect: String::new(),
            parameters: Vec::new(),
        }),
        ActionKind::Shake => Kind::Shake(Shake {
            kind: 0,
            seed: 0,
            frequency: 0.0,
            noise: 0,
            correlated: false,
            roughness: 0.0,
            ramp_in: 0.0,
            ramp_out: 0.0,
        }),
        ActionKind::SpeakLine => Kind::SpeakLine(SpeakLine {
            text: line_zero(),
            lipsync: String::new(),
            vo_bank: String::new(),
            face_level: 0,
            no_vo_in_game: false,
        }),
        ActionKind::JumpToCamera => jump_to_camera(""),
        ActionKind::JumpToPlace => jump_to_place(""),
        ActionKind::LinkToActor => Kind::LinkToActor(LinkToActor {
            target: 0,
            node: 0,
            target_is_crust: false,
            use_offset: false,
        }),
        ActionKind::Headtracking => Kind::Headtracking(look_at(0)),
        ActionKind::Sound => Kind::Sound { event: String::new() },
        ActionKind::ChangeVisibility => Kind::ChangeVisibility { visible: false },
        ActionKind::LightRadius => Kind::LightRadius,
        ActionKind::LightIntensity => Kind::LightIntensity,
        ActionKind::LightColor => Kind::LightColor,
        ActionKind::TogglePhysics => Kind::TogglePhysics { cloth_physics: false },
        ActionKind::SnapToWalkmesh => Kind::SnapToWalkmesh,
        ActionKind::OrientationFollowsCurve => Kind::OrientationFollowsCurve,
        ActionKind::DrawWeapon => Kind::DrawWeapon {
            main: false,
            off: false,
        },
        ActionKind::PlayMovie => Kind::PlayMovie { movie: String::new() },
        ActionKind::AutoAdjustHeight => Kind::AutoAdjustHeight,
        ActionKind::AnimateFace => Kind::AnimateFace(AnimateFace {
            text: line_zero(),
            face_level: 0,
        }),
        ActionKind::SetGore => Kind::SetGore { gore: 0.0 },
        ActionKind::SetFog => Kind::SetFog(Fog {
            enabled: false,
            color: [0.0; 3],
            intensity: 0.0,
            cap: 0.0,
            zenith: 0.0,
        }),
        ActionKind::SkipMarker => Kind::SkipMarker,
    }
}

/// Fixture: a clip's travel keys from flat floats, (time, x, y, z) a key.
pub(super) fn position_keys(flat: &[f32]) -> Vec<PositionKey> {
    flat.as_chunks::<4>()
        .0
        .iter()
        .map(|&[time, x, y, z]| PositionKey {
            time,
            position: [x, y, z],
        })
        .collect()
}

/// Fixture: a clip's turn keys from flat floats, (time, x, y, z, w) a key.
pub(super) fn orientation_keys(flat: &[f32]) -> Vec<OrientationKey> {
    flat.as_chunks::<5>()
        .0
        .iter()
        .map(|&[time, x, y, z, w]| OrientationKey {
            time,
            orientation: [x, y, z, w],
        })
        .collect()
}

/// Fixture: a follower pose's start, the actor's transition delay.
pub(super) const POSE_START: f32 = 1.5;

/// Fixture: the length of the actor's pose clip.
pub(super) const POSE_LENGTH: f32 = 2.0;

/// Fixture: the pose test's action start.
pub(super) const ACTION_START: f32 = 0.0;

/// Fixture: the pose test's action stop.
pub(super) const ACTION_STOP: f32 = 0.5;

/// Fixture: the pose test's cut length.
pub(super) const CUT_RUN_TIME: f32 = 10.0;

/// Fixture: the end of the pose test's step.
pub(super) const STEP_END: f32 = 4.0;

/// A cut of one SetFog action (46) live from 0 to 10 s, its fog on, and a skip marker at 5 s.
pub(super) fn fog_cut() -> Cutscene {
    let fog = Kind::SetFog(Fog {
        enabled: true,
        color: [0.0; 3],
        intensity: 0.5,
        cap: 0.0,
        zenith: 0.0,
    });
    Cutscene {
        run_time: 10.0,
        actors: vec![Actor {
            actions: vec![
                Action {
                    stop: 10.0,
                    ..blank_action(fog)
                },
                Action {
                    start: 5.0,
                    ..action_of(SKIP_MARKER)
                },
            ],
            ..blank_actor()
        }],
        ..blank_cut()
    }
}
