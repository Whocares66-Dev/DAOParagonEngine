use super::action::*;
use super::curve::*;

use super::*;
use crate::gff4::{GENERIC, LIST, REFERENCE, STRUCT, Type};
use crate::plot::LocalisedString;
use crate::plot::tests::{At, Builder, GENERIC_REFS, S32, STRING, STRUCT_REFS, TLK, U8, U32};

const F32: u16 = Type::F32 as u16;
const S8: u16 = Type::S8 as u16;
const VECTOR3: u16 = Type::Vector3 as u16;
const QUATERNION: u16 = Type::Quaternion as u16;

// The templates of the full test file, numbered in the order they are added: the top's and the actor's fields
// name the curve's and the actor's, the curve's the vertex's and the transition's.
const CURVE_T: u16 = 1;
const VERTEX_T: u16 = 2;
const TRANSITION_T: u16 = 3;
const ACTOR_T: u16 = 4;
const PARAMETER_T: u16 = 5;

/// The type the full test file's unknown action has: a number `CreateAction`'s switch has no case of.
const UNKNOWN_TYPE: u8 = 99;

/// An action's template: the base fields every action has (`Action::Action` 0x007DA530), then its own.
fn action_template(b: &mut Builder, label: [u8; 4], own: &[(u32, u16, u16)]) -> u16 {
    let mut fields = vec![
        (ACTION_TYPE, U8, 0),
        (ACTION_START, F32, 0),
        (ACTION_STOP, F32, 0),
        (ACTION_CURVES, CURVE_T, STRUCT_REFS),
        (ACTION_CATEGORY, U8, 0),
    ];
    fields.extend_from_slice(own);
    b.template(label, &fields)
}

/// An action of a template with its base fields set, no curves.
fn action(b: &mut Builder, template: u16, kind: u8, start: f32, stop: f32) -> At {
    let at = b.add(template);
    b.u8(at, ACTION_TYPE, kind);
    b.floats(at, ACTION_START, &[start]);
    b.floats(at, ACTION_STOP, &[stop]);
    b.list(at, ACTION_CURVES, &[]);
    b.u8(at, ACTION_CATEGORY, 2);
    at
}

/// A vertex of the test file.
fn vertex(b: &mut Builder, time: f32, value: f32) -> At {
    let at = b.add(VERTEX_T);
    b.floats(at, VERTEX_TIME, &[time]);
    b.floats(at, VERTEX_VALUE, &[value]);
    at
}

/// A cutscene with every top field, a LOD curve, the henchman's spoken line, and two actors: the first with an
/// animation, a link, a frame effect, a fog, a look, a snap and an action of a type the exe makes nothing of; the
/// second of id -1.
fn full() -> Vec<u8> {
    let mut b = Builder::new(*b"CUT ", *b"V1.0");
    let top = b.template(
        *b"CUT ",
        &[
            (AREA, STRING, 0),
            (RUN_TIME, F32, 0),
            (END_SCRIPT, STRING, 0),
            (BLEND_TREE, STRING, 0),
            (MOVIE, STRING, 0),
            (LOD_CURVES, CURVE_T, STRUCT_REFS),
            (CLIP_EVENTS, U8, 0),
            (ENABLE_LEVEL_FBES, U8, 0),
            (LOD_ORIGIN_POSITION, VECTOR3, 0),
            (LOD_ORIGIN_ORIENTATION, QUATERNION, 0),
            (FPS, U32, 0),
            (STAGE, STRING, 0),
            (PLAY_UNTIL_VO_COMPLETES, U8, 0),
            (AREA_REQUIRED, U8, 0),
            (SHADOW_RADIUS, F32, 0),
            (LIGHT_OCCLUSION, U8, 0),
            (HENCHMAN_TAG, STRING, 0),
            (HENCHMAN_ACTIONS, GENERIC, GENERIC_REFS),
            (RESOURCES, STRING, LIST),
            (ACTORS, ACTOR_T, STRUCT_REFS),
        ],
    );
    let curve = b.template(
        *b"CURV",
        &[
            (CURVE_BASE, F32, 0),
            (CURVE_VERTICES, VERTEX_T, STRUCT_REFS),
            (CURVE_TRANSITIONS, TRANSITION_T, STRUCT_REFS),
        ],
    );
    let vertex_t = b.template(*b"VERT", &[(VERTEX_TIME, F32, 0), (VERTEX_VALUE, F32, 0)]);
    let transition = b.template(
        *b"TRAN",
        &[
            (TRANSITION_KIND, U8, 0),
            (TRANSITION_CONTROL1, VERTEX_T, STRUCT | REFERENCE),
            (TRANSITION_CONTROL2, VERTEX_T, STRUCT | REFERENCE),
        ],
    );
    let actor = b.template(
        *b"ACTR",
        &[
            (NAME, STRING, 0),
            (ACTOR_ID, U32, 0),
            (ACTOR_MODEL, STRING, 0),
            (ACTOR_ACTIONS, GENERIC, GENERIC_REFS),
            (ACTOR_CREATURE, STRING, 0),
            (ACTOR_CAMERA_TARGET, S32, 0),
            (ACTOR_POSE, S32, 0),
            (ACTOR_POSE_SPEED, F32, 0),
            (ACTOR_POSE_HUMANOID, U8, 0),
            (ACTOR_ORIGIN_POSITION, VECTOR3, 0),
            (ACTOR_ORIGIN_ORIENTATION, QUATERNION, 0),
            (ACTOR_MAPPING_TAG, STRING, 0),
            (ACTOR_INVENTORY, U8, 0),
            (ACTOR_TRANSITION_DELAY, F32, 0),
            (ACTOR_PREVIOUS_POSE, S32, 0),
            (ACTOR_MAPPING_REQUIRED, U8, 0),
            (ACTOR_FINAL_POSITION, VECTOR3, 0),
            (ACTOR_FINAL_ORIENTATION, QUATERNION, 0),
            (ACTOR_MASTER, U8, 0),
            (ACTOR_LOD, S32, 0),
            (ACTOR_AMBIENT_ANIM, S32, 0),
            (ACTOR_SCALE, F32, 0),
            (ACTOR_CRUST_TARGET, S32, 0),
        ],
    );
    let parameter = b.template(
        *b"FBEP",
        &[
            (PARAMETER_NAME, STRING, 0),
            (PARAMETER_VALUE, F32, 0),
            (PARAMETER_CURVE, S8, 0),
            (PARAMETER_ELEMENT, S8, 0),
        ],
    );
    assert_eq!(
        (top, curve, vertex_t, transition, actor, parameter),
        (0, CURVE_T, VERTEX_T, TRANSITION_T, ACTOR_T, PARAMETER_T)
    );
    let animation_t = action_template(
        &mut b,
        *b"AANI",
        &[
            (ANIMATION, STRING, 0),
            (ANIMATION_SPEED, F32, 0),
            (ANIMATION_START_OFFSET, F32, 0),
            (ANIMATION_PLAY_GAD, U8, 0),
            (ANIMATION_LINK_TO_MOVEMENT, F32, 0),
            (ANIMATION_GAD_KEYS_POS, F32, LIST),
            (ANIMATION_GAD_KEYS_ORI, F32, LIST),
            (ANIMATION_BLEND_GAD, U8, 0),
            (ANIMATION_EXTEND_GAD, U8, 0),
            (ANIMATION_LINK_TO_MOVE_DIST, F32, LIST),
            (ANIMATION_APPLY_FUTURE_GADS, U8, 0),
        ],
    );
    let line_t = action_template(
        &mut b,
        *b"ASLN",
        &[
            (TEXT, TLK, 0),
            (LINE_LIPSYNC, STRING, 0),
            (LINE_VO_BANK, STRING, 0),
            (LINE_FACE_LEVEL, U8, 0),
            (LINE_NO_VO_IN_GAME, U8, 0),
        ],
    );
    let link_t = action_template(
        &mut b,
        *b"ALNK",
        &[
            (LINK_TARGET, S32, 0),
            (LINK_NODE, S32, 0),
            (LINK_IS_TARGET_CRUST, U8, 0),
            (LINK_USE_OFFSET, U8, 0),
        ],
    );
    let effect_t = action_template(
        &mut b,
        *b"AFBE",
        &[(EFFECT_NAME, STRING, 0), (EFFECT_PARAMETERS, PARAMETER_T, STRUCT_REFS)],
    );
    let fog_t = action_template(
        &mut b,
        *b"AFOG",
        &[
            (FOG_ENABLED, U8, 0),
            (FOG_COLOR, VECTOR3, 0),
            (FOG_INTENSITY, F32, 0),
            (FOG_CAP, F32, 0),
            (FOG_ZENITH, F32, 0),
        ],
    );
    let look_t = action_template(
        &mut b,
        *b"ACHT",
        &[
            (HEADTRACK_TARGET, U32, 0),
            (HEADTRACK_SPEED, F32, 0),
            (HEADTRACK_REALIGN_START, U8, 0),
            (HEADTRACK_REALIGN_CONTINUE, U8, 0),
        ],
    );
    let plain_t = action_template(&mut b, *b"ACTN", &[]);

    let root = b.add(top);
    b.string(root, AREA, "bhm500ar_tower_harrowing");
    b.floats(root, RUN_TIME, &[12.5]);
    b.string(root, END_SCRIPT, "gen00cs_cutscene_end");
    b.string(root, BLEND_TREE, "bhmcs_intro.cub");
    b.string(root, MOVIE, "bhm_intro");
    b.u8(root, CLIP_EVENTS, 0);
    b.u8(root, ENABLE_LEVEL_FBES, 0);
    b.floats(root, LOD_ORIGIN_POSITION, &[1.0, 2.0, 3.0]);
    b.floats(root, LOD_ORIGIN_ORIENTATION, &[0.0, 0.0, 0.6, 0.8]);
    b.u32(root, FPS, 100);
    b.string(root, STAGE, "jowan_attack");
    b.u8(root, PLAY_UNTIL_VO_COMPLETES, 255);
    b.u8(root, AREA_REQUIRED, 0);
    b.floats(root, SHADOW_RADIUS, &[12.0]);
    b.u8(root, LIGHT_OCCLUSION, 1);
    b.string(root, HENCHMAN_TAG, "gen00fl_alistair");
    let resources = [b.text("bhmcs_intro.cub"), b.text("da_dof.ffx.xml")];
    b.list(root, RESOURCES, &resources);

    // A curve from (0, 0) to (1, 100), straight, with controls a Bezier would use.
    let weight = b.add(curve);
    b.floats(weight, CURVE_BASE, &[5.0]);
    let (v0, v1) = (vertex(&mut b, 0.0, 0.0), vertex(&mut b, 1.0, 100.0));
    b.list(weight, CURVE_VERTICES, &[v0.offset, v1.offset]);
    let segment = b.add(transition);
    b.u8(segment, TRANSITION_KIND, LINEAR);
    let (c1, c2) = (vertex(&mut b, 0.25, 10.0), vertex(&mut b, 0.75, 90.0));
    b.u32(segment, TRANSITION_CONTROL1, c1.offset);
    b.u32(segment, TRANSITION_CONTROL2, c2.offset);
    b.list(weight, CURVE_TRANSITIONS, &[segment.offset]);
    b.list(root, LOD_CURVES, &[weight.offset]);

    let line = action(&mut b, line_t, SPEAK_LINE, 1.0, 4.0);
    b.tlk(line, TEXT, 390_762);
    b.string(line, LINE_LIPSYNC, "");
    b.string(line, LINE_VO_BANK, "bhm100_jowan");
    b.u8(line, LINE_FACE_LEVEL, 1);
    b.u8(line, LINE_NO_VO_IN_GAME, 0);
    b.generic_list(root, HENCHMAN_ACTIONS, &[line]);

    let animation = action(&mut b, animation_t, PLAY_ANIMATION, 0.0, 2.0);
    b.list(animation, ACTION_CURVES, &[weight.offset]);
    b.string(animation, ANIMATION, "bhm_cs_jowan");
    b.floats(animation, ANIMATION_SPEED, &[1.0]);
    b.floats(animation, ANIMATION_START_OFFSET, &[0.25]);
    b.u8(animation, ANIMATION_PLAY_GAD, 1);
    b.floats(animation, ANIMATION_LINK_TO_MOVEMENT, &[0.5]);
    // Two whole position keys and one float of a third; two whole orientation keys.
    let positions = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 2.0, 3.0, 9.0].map(f32::to_bits);
    b.list(animation, ANIMATION_GAD_KEYS_POS, &positions);
    let orientations = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.6, 0.8].map(f32::to_bits);
    b.list(animation, ANIMATION_GAD_KEYS_ORI, &orientations);
    b.u8(animation, ANIMATION_BLEND_GAD, 0);
    b.u8(animation, ANIMATION_EXTEND_GAD, 1);
    b.list(animation, ANIMATION_LINK_TO_MOVE_DIST, &[0.0f32, 0.1].map(f32::to_bits));
    b.u8(animation, ANIMATION_APPLY_FUTURE_GADS, 1);

    let link = action(&mut b, link_t, LINK_TO_ACTOR, 0.5, 1.5);
    b.u32(link, LINK_TARGET, 3);
    b.u32(link, LINK_NODE, 12);
    b.u8(link, LINK_IS_TARGET_CRUST, 1);
    b.u8(link, LINK_USE_OFFSET, 0);

    let effect = action(&mut b, effect_t, FRAME_BUFFER_EFFECT, 0.0, 1e10);
    b.string(effect, EFFECT_NAME, "da_dof");
    let focus = b.add(parameter);
    b.string(focus, PARAMETER_NAME, "FocalDistance");
    b.floats(focus, PARAMETER_VALUE, &[4.0]);
    b.u8(focus, PARAMETER_CURVE, 0);
    b.u8(focus, PARAMETER_ELEMENT, 0xFF);
    b.list(effect, EFFECT_PARAMETERS, &[focus.offset]);

    let fog = action(&mut b, fog_t, SET_FOG, 3.0, 3.0);
    b.u8(fog, FOG_ENABLED, 1);
    b.floats(fog, FOG_COLOR, &[0.25, 0.5, 0.75]);
    b.floats(fog, FOG_INTENSITY, &[0.5]);
    b.floats(fog, FOG_CAP, &[0.75]);
    b.floats(fog, FOG_ZENITH, &[0.125]);

    let look = action(&mut b, look_t, HEADTRACKING, 0.0, 5.0);
    b.u32(look, HEADTRACK_TARGET, NO_ACTOR);
    b.floats(look, HEADTRACK_SPEED, &[2.0]);
    b.u8(look, HEADTRACK_REALIGN_START, 1);
    b.u8(look, HEADTRACK_REALIGN_CONTINUE, 0);

    let snap = action(&mut b, plain_t, SNAP_TO_WALKMESH, 6.0, 6.0);
    let unknown = action(&mut b, plain_t, UNKNOWN_TYPE, 7.0, 7.0);

    let camera = b.add(actor);
    b.string(camera, NAME, "Camera 4");
    b.u32(camera, ACTOR_ID, 7);
    b.string(camera, ACTOR_MODEL, "tools_null");
    b.generic_list(
        camera,
        ACTOR_ACTIONS,
        &[animation, link, effect, fog, look, snap, unknown],
    );
    b.string(camera, ACTOR_CREATURE, "bhm100cr_jowan");
    b.u32(camera, ACTOR_CAMERA_TARGET, NO_ACTOR);
    b.u32(camera, ACTOR_POSE, 3);
    b.floats(camera, ACTOR_POSE_SPEED, &[0.5]);
    b.u8(camera, ACTOR_POSE_HUMANOID, 0);
    b.floats(camera, ACTOR_ORIGIN_POSITION, &[4.0, 5.0, 6.0]);
    b.floats(camera, ACTOR_ORIGIN_ORIENTATION, &[0.0, 0.0, 0.0, 1.0]);
    b.string(camera, ACTOR_MAPPING_TAG, "jowan");
    b.u8(camera, ACTOR_INVENTORY, 0x0F);
    b.floats(camera, ACTOR_TRANSITION_DELAY, &[1.5]);
    b.u32(camera, ACTOR_PREVIOUS_POSE, 2);
    b.u8(camera, ACTOR_MAPPING_REQUIRED, 255);
    b.floats(camera, ACTOR_FINAL_POSITION, &[7.0, 8.0, 9.0]);
    b.floats(camera, ACTOR_FINAL_ORIENTATION, &[0.0, 0.0, 0.6, 0.8]);
    b.u8(camera, ACTOR_MASTER, 255);
    b.u32(camera, ACTOR_LOD, NO_ACTOR);
    b.u32(camera, ACTOR_AMBIENT_ANIM, 5);
    b.floats(camera, ACTOR_SCALE, &[1.25]);
    b.u32(camera, ACTOR_CRUST_TARGET, NO_ACTOR);

    let nobody = b.add(actor);
    b.u32(nobody, ACTOR_ID, NO_ACTOR);
    for label in [NAME, ACTOR_MODEL, ACTOR_CREATURE, ACTOR_MAPPING_TAG, ACTOR_ACTIONS] {
        b.u32(nobody, label, gff4::NULL);
    }
    b.list(root, ACTORS, &[camera.offset, nobody.offset]);
    b.bytes()
}

fn read(bytes: &[u8]) -> Cutscene {
    Cutscene::parse(bytes).expect("a cutscene")
}

/// A cutscene's top struct shall give each field as the file holds it: its area, length, end script, blend tree,
/// movie, frames a second, stage, flags, shadow radius, LOD curves and their frame, the henchman's tag and actions,
/// and the resources it preloads in the file's order.
#[test]
fn the_top_struct_gives_each_field_as_written() {
    let c = read(&full());
    assert_eq!(
        (
            c.area.as_str(),
            c.run_time,
            c.end_script.as_str(),
            c.blend_tree.as_str(),
            c.movie.as_str()
        ),
        (
            "bhm500ar_tower_harrowing",
            12.5,
            "gen00cs_cutscene_end",
            "bhmcs_intro.cub",
            "bhm_intro"
        )
    );
    assert_eq!((c.fps, c.stage.as_str(), c.shadow_radius), (100, "jowan_attack", 12.0));
    assert_eq!(
        (
            c.area_required,
            c.play_until_vo_completes,
            c.clip_events,
            c.enable_level_fbes,
            c.light_occlusion
        ),
        (false, true, false, false, true)
    );
    assert_eq!(
        (c.lod_curves.len(), c.lod_origin_position, c.lod_origin_orientation),
        (1, [1.0, 2.0, 3.0], [0.0, 0.0, 0.6, 0.8])
    );
    assert_eq!(c.henchman_tag, "gen00fl_alistair");
    assert_eq!(c.resources, ["bhmcs_intro.cub", "da_dof.ffx.xml"]);
    let [line] = c.henchman_actions.as_slice() else {
        panic!("one henchman action: {:?}", c.henchman_actions)
    };
    assert_eq!(
        (line.template.as_str(), line.start, line.stop, line.category),
        ("ASLN", 1.0, 4.0, 2)
    );
    assert_eq!(
        line.kind,
        Kind::SpeakLine(SpeakLine {
            text: Some(LocalisedString {
                strref: 390_762,
                text: String::new()
            }),
            lipsync: String::new(),
            vo_bank: "bhm100_jowan".into(),
            face_level: 1,
            no_vo_in_game: false,
        })
    );
}

/// A curve shall give its base, its vertices in order and the transition from each vertex to the next, a
/// transition's controls as vertices (`Curve::Curve` 0x007D2350, `Curve::ValueAt` 0x007D2440).
#[test]
fn a_curve_gives_its_base_vertices_and_transitions() {
    let c = read(&full());
    assert_eq!(
        c.lod_curves[0],
        Curve {
            base: 5.0,
            vertices: vec![
                Vertex { time: 0.0, value: 0.0 },
                Vertex {
                    time: 1.0,
                    value: 100.0
                }
            ],
            transitions: vec![Transition {
                kind: LINEAR,
                control1: Vertex {
                    time: 0.25,
                    value: 10.0
                },
                control2: Vertex {
                    time: 0.75,
                    value: 90.0
                },
            }],
        }
    );
}

/// An actor shall give its fields as written; one whose id is -1 shall be left out, as `CutscenePlayer::AddActor`
/// (0x007E0D20) deletes it; its camera target, crust target and pose of -1 shall be none.
#[test]
fn an_actor_gives_its_fields_and_one_of_no_id_is_left_out() {
    let c = read(&full());
    let [a] = c.actors.as_slice() else {
        panic!("the actor of id -1 left out: {:?}", c.actors)
    };
    assert_eq!(
        (
            a.name.as_str(),
            a.id,
            a.model.as_str(),
            a.creature.as_str(),
            a.mapping_tag.as_str()
        ),
        ("Camera 4", 7, "tools_null", "bhm100cr_jowan", "jowan")
    );
    assert_eq!((a.master, a.mapping_required, a.pose_humanoid), (true, true, false));
    assert_eq!((a.camera_target, a.crust_target), (None, None));
    assert_eq!(
        (a.pose, a.previous_pose, a.ambient_anim, a.lod),
        (Some(3), Some(2), 5, -1)
    );
    assert_eq!(
        (a.pose_speed, a.transition_delay, a.scale, a.inventory),
        (0.5, 1.5, 1.25, 0x0F)
    );
    assert_eq!(
        (
            a.origin_position,
            a.origin_orientation,
            a.final_position,
            a.final_orientation
        ),
        ([4.0, 5.0, 6.0], IDENTITY, [7.0, 8.0, 9.0], [0.0, 0.0, 0.6, 0.8])
    );
}

/// An actor's actions shall be given in the file's order, each with its type's own fields; an action of a type
/// `CreateAction` (0x007DDAA0) makes nothing of shall be left out.
#[test]
fn actions_give_their_types_fields_and_an_unknown_type_is_left_out() {
    let c = read(&full());
    let actions = &c.actors[0].actions;
    let numbers: Vec<u8> = actions.iter().map(|a| a.kind.number()).collect();
    assert_eq!(
        numbers,
        [
            PLAY_ANIMATION,
            LINK_TO_ACTOR,
            FRAME_BUFFER_EFFECT,
            SET_FOG,
            HEADTRACKING,
            SNAP_TO_WALKMESH
        ]
    );
    assert_eq!(
        actions[1].kind,
        Kind::LinkToActor(LinkToActor {
            target: 3,
            node: 12,
            target_is_crust: true,
            use_offset: false
        })
    );
    assert_eq!(
        actions[2].kind,
        Kind::FrameBufferEffect(FrameBufferEffect {
            effect: "da_dof".into(),
            parameters: vec![EffectParameter {
                name: "FocalDistance".into(),
                value: 4.0,
                curve: 0,
                element: -1
            }],
        })
    );
    assert_eq!(
        actions[3].kind,
        Kind::SetFog(Fog {
            enabled: true,
            color: [0.25, 0.5, 0.75],
            intensity: 0.5,
            cap: 0.75,
            zenith: 0.125
        })
    );
    assert_eq!(
        actions[4].kind,
        Kind::Headtracking(Headtracking {
            target: -1,
            speed: 2.0,
            realign_start: true,
            realign_continue: false
        })
    );
    assert_eq!(
        (actions[5].kind.clone(), actions[5].template.as_str()),
        (Kind::SnapToWalkmesh, "ACTN")
    );
}

/// An animation shall give its clip, scale, offset and travel flags; its link to movement shall be 0 where its
/// travel is played (`ActionPlayAnimation` 0x007DAD20, 0x007DB058); its travel's keys shall be whole keys, a part
/// key at the end left out, and its curves read.
#[test]
fn an_animation_keeps_whole_keys_and_no_link_under_its_travel() {
    let c = read(&full());
    let animation = &c.actors[0].actions[0];
    assert_eq!(animation.curves, c.lod_curves);
    let Kind::PlayAnimation(a) = &animation.kind else {
        panic!("an animation: {animation:?}")
    };
    assert_eq!(
        (a.animation.as_str(), a.speed, a.start_offset, a.link_to_movement),
        ("bhm_cs_jowan", 1.0, 0.25, 0.0)
    );
    assert_eq!(
        (a.play_gad, a.blend_gad, a.extend_gad, a.apply_future_gads),
        (true, false, true, true)
    );
    assert_eq!(a.link_distances, [0.0, 0.1]);
    assert_eq!(
        a.gad_positions,
        [
            PositionKey {
                time: 0.0,
                position: [0.0; 3]
            },
            PositionKey {
                time: 1.0,
                position: [1.0, 2.0, 3.0]
            }
        ]
    );
    assert_eq!(
        a.gad_orientations,
        [
            OrientationKey {
                time: 0.0,
                orientation: IDENTITY
            },
            OrientationKey {
                time: 1.0,
                orientation: [0.0, 0.0, 0.6, 0.8]
            }
        ]
    );
}

/// `CutscenePlayer::Load` (0x007E1910) reads field 5012's byte with `SETNZ` (0x007E20DB): any byte but 0 shall fire
/// the clips' events, not 1 alone, and a byte of 0 shall clear the flag the constructor set (0x007E20D0).
#[test]
fn the_clip_events_byte_fires_for_any_byte_but_0() {
    for (byte, fires) in [(0, false), (1, true), (2, true), (255, true)] {
        let mut b = Builder::new(*b"CUT ", *b"V1.0");
        let top = b.template(*b"CUT ", &[(CLIP_EVENTS, U8, 0)]);
        let root = b.add(top);
        b.u8(root, CLIP_EVENTS, byte);
        assert_eq!(read(&b.bytes()).clip_events, fires, "byte {byte}");
    }
}

/// A field the file lacks shall be what the exe's constructors take: 30 frames a second and a shadow radius of 30,
/// an area required, clip events and the area's effects on (`CutscenePlayer::Load` 0x007E1910); an actor's pose,
/// previous pose, camera and crust targets none, its ambient pattern -1, pose speed and scale 1, humanoid set,
/// every inventory slot kept and its orientations the identity (`Actor::Actor` 0x007DFC60); an action's category
/// 0xFF (`Action::Action` 0x007DA530) and a look's speed 1 (`ActionHeadtracking` 0x007DA820).
#[test]
fn a_field_the_file_lacks_is_the_constructors_default() {
    let mut b = Builder::new(*b"CUT ", *b"V1.0");
    let top = b.template(*b"CUT ", &[(ACTORS, 1, STRUCT_REFS)]);
    let actor = b.template(*b"ACTR", &[(ACTOR_ID, U32, 0), (ACTOR_ACTIONS, GENERIC, GENERIC_REFS)]);
    let look = b.template(*b"ACHT", &[(ACTION_TYPE, U8, 0)]);
    let root = b.add(top);
    let a = b.add(actor);
    b.u32(a, ACTOR_ID, 0);
    let l = b.add(look);
    b.u8(l, ACTION_TYPE, HEADTRACKING);
    b.generic_list(a, ACTOR_ACTIONS, &[l]);
    b.list(root, ACTORS, &[a.offset]);
    let c = read(&b.bytes());

    assert_eq!(
        (c.area.as_str(), c.run_time, c.fps, c.shadow_radius),
        ("", 0.0, DEFAULT_FPS, DEFAULT_SHADOW_RADIUS)
    );
    assert_eq!(
        (
            c.area_required,
            c.clip_events,
            c.enable_level_fbes,
            c.play_until_vo_completes,
            c.light_occlusion
        ),
        (true, true, true, false, false)
    );
    assert_eq!((c.lod_origin_position, c.lod_origin_orientation), ([0.0; 3], IDENTITY));
    assert!(c.lod_curves.is_empty() && c.henchman_actions.is_empty() && c.resources.is_empty());
    let a = &c.actors[0];
    assert_eq!(
        (a.id, a.name.as_str(), a.master, a.mapping_required),
        (0, "", false, false)
    );
    assert_eq!(
        (
            a.pose,
            a.previous_pose,
            a.camera_target,
            a.crust_target,
            a.ambient_anim,
            a.lod
        ),
        (None, None, None, None, -1, 0)
    );
    assert_eq!(
        (a.pose_speed, a.scale, a.pose_humanoid, a.inventory),
        (1.0, 1.0, true, EVERY_SLOT)
    );
    assert_eq!((a.origin_orientation, a.final_orientation), (IDENTITY, IDENTITY));
    let action = &a.actions[0];
    assert_eq!(
        (action.start, action.stop, action.category, action.curves.len()),
        (0.0, 0.0, NO_CATEGORY, 0)
    );
    assert_eq!(
        action.kind,
        Kind::Headtracking(Headtracking {
            target: -1,
            speed: 1.0,
            realign_start: false,
            realign_continue: false
        })
    );
}

/// An actor with no id field shall be left out, and an action with no type field (the type 0 no constructor
/// takes).
#[test]
fn an_actor_with_no_id_and_an_action_with_no_type_are_left_out() {
    let mut b = Builder::new(*b"CUT ", *b"V1.0");
    let top = b.template(
        *b"CUT ",
        &[(ACTORS, 1, STRUCT_REFS), (HENCHMAN_ACTIONS, GENERIC, GENERIC_REFS)],
    );
    let actor = b.template(*b"ACTR", &[(NAME, STRING, 0)]);
    let plain = b.template(*b"ACTN", &[(ACTION_START, F32, 0)]);
    let root = b.add(top);
    let a = b.add(actor);
    b.string(a, NAME, "nobody");
    let p = b.add(plain);
    b.list(root, ACTORS, &[a.offset]);
    b.generic_list(root, HENCHMAN_ACTIONS, &[p]);
    let c = read(&b.bytes());
    assert!(c.actors.is_empty() && c.henchman_actions.is_empty());
}

/// The cutscene a conversation's line holds shall read as a `.cut`'s top struct does; a line whose cut is no `CUT`,
/// and a line past the last, shall have none.
#[test]
fn a_lines_own_cut_reads_as_a_files() {
    /// ConversationLineList and ConversationLineCut ([`crate::conversation`]).
    const LINE_LIST: u32 = 12002;
    const LINE_CUT: u32 = 12211;
    let mut b = Builder::new(*b"CONV", *b"V0.1");
    let top = b.template(*b"CONV", &[(LINE_LIST, GENERIC, GENERIC_REFS)]);
    let line = b.template(*b"NTRY", &[(LINE_CUT, GENERIC, REFERENCE)]);
    let cut = b.template(*b"CUT ", &[(RUN_TIME, F32, 0), (FPS, U32, 0)]);
    let named = b.template(*b"CUTR", &[(RUN_TIME, F32, 0)]);
    let root = b.add(top);
    let (first, second) = (b.add(line), b.add(line));
    let own = b.add(cut);
    b.floats(own, RUN_TIME, &[3.5]);
    b.u32(own, FPS, 0);
    b.generic(first, LINE_CUT, own);
    let other = b.add(named);
    b.floats(other, RUN_TIME, &[1.0]);
    b.generic(second, LINE_CUT, other);
    b.generic_list(root, LINE_LIST, &[first, second]);
    let bytes = b.bytes();
    let file = gff4::File::parse(&bytes).expect("a GFF4");
    let c = Cutscene::of_line(&file, 0).expect("line 0's cut");
    assert_eq!((c.run_time, c.fps, c.shadow_radius), (3.5, 0, DEFAULT_SHADOW_RADIUS));
    assert!(Cutscene::of_line(&file, 1).is_none() && Cutscene::of_line(&file, 2).is_none());
}

/// A GFF of another version than `V4.0` shall be refused, as the exe refuses it; a file cut short anywhere shall be
/// refused or read without panicking.
#[test]
fn another_version_is_refused_and_a_file_cut_short_does_not_panic() {
    let good = full();
    let mut other = good.clone();
    other[4..8].copy_from_slice(b"V4.1");
    assert!(Cutscene::parse(&other).is_err());
    for cut in 0..good.len() {
        let _ = Cutscene::parse(&good[..cut]);
    }
}
