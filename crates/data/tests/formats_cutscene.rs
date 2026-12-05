//! The oracle for paragon-formats' cutscene and stage readers: every `.cut`, every cutscene a conversation's line holds
//! and every `.stg` of the install read both ways, by DAOLib (through daolib-sys) and by `paragon_formats::cutscene` and
//! `paragon_formats::stage`, and every value daolib-sys gives compared, floats by their bits. Skipped where there is no
//! install (PARAGON_GAME names another).
//!
//! The new readers keep what the exe's constructors keep, with their defaults where a file has no such field; on the
//! game's files every field is there, so the defaults where DAOLib and the exe differ cannot show (an actor's humanoid
//! byte, 1 in the exe and 0 in DAOLib; an action's category, 0xFF and 0; a frame effect's parameter's curve and element,
//! 0 and -1; an orientation, the identity and all 0). Where the exe's rule differs from DAOLib's by design the test
//! states the exe's and counts where it shows instead of failing:
//!
//! - an actor whose id is -1 is deleted by `CutscenePlayer::AddActor` (0x007E0D20); DAOLib keeps it;
//! - an action of a type `Actor::CreateAction` (0x007DDAA0) has no case of makes nothing; DAOLib keeps it.
//!
//! What daolib-sys does not give is not compared: the resources a cutscene preloads, an actor's mapping requirement, a
//! spoken line's face set, a line's own text beside its string id; a camera's places in shot, which the exe never
//! reads, the new reader does not give.

use std::collections::BTreeSet;
use std::path::PathBuf;

use daolib_sys::{
    Cutscene as TheirCut, CutsceneAction as TheirAction, CutsceneActor as TheirActor, CutsceneCurve as TheirCurve,
    Index, Stage as TheirStage,
};
use paragon_formats::cutscene::{Action, Actor, Curve, Cutscene, Kind, NO_ACTOR, Transition};
use paragon_formats::gff4::{self, NULL};
use paragon_formats::stage::Stage;

/// ConversationLineList, the list a line's index is into (`Conversation::GetLine` 0x0068D840).
const LINE_LIST: u32 = 12002;

/// The types `Actor::CreateAction` (0x007DDAA0) makes an action of, by its switch.
const MADE_TYPES: [u8; 27] = [
    4, 11, 13, 17, 18, 19, 20, 23, 24, 25, 27, 28, 31, 32, 33, 34, 35, 36, 38, 39, 41, 42, 43, 44, 45, 46, 47,
];

fn install() -> Option<Index> {
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

fn names(index: &Index, extension: &str) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
        })
        .collect()
}

/// What a comparison counted.
#[derive(Default)]
struct Tally {
    cuts: usize,
    actors: usize,
    actions: usize,
    /// Actors of id -1 DAOLib keeps and the exe deletes.
    actors_of_no_id: usize,
    /// Actions of a type the exe makes nothing of, which DAOLib keeps.
    actions_of_no_type: usize,
}

fn check(same: bool, what: &str) -> Result<(), String> {
    if same { Ok(()) } else { Err(format!("{what} differs")) }
}

fn same_f32(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits()
}

fn same_floats(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_f32(*x, *y))
}

/// A curve: daolib-sys gives each vertex with the transition from it to the next, none after the last.
fn same_curve(theirs: &TheirCurve, ours: &Curve) -> Result<(), String> {
    check(same_f32(theirs.base, ours.base), "a curve's base")?;
    check(theirs.vertices.len() == ours.vertices.len(), "a curve's vertex count")?;
    let none = Transition::default();
    for (k, (t, v)) in theirs.vertices.iter().zip(&ours.vertices).enumerate() {
        let tr = ours.transitions.get(k).unwrap_or(&none);
        let same = same_f32(t.time, v.time)
            && same_f32(t.value, v.value)
            && t.transition == tr.kind
            && same_floats(&t.control1, &[tr.control1.time, tr.control1.value])
            && same_floats(&t.control2, &[tr.control2.time, tr.control2.value]);
        check(same, &format!("a curve's vertex {k}"))?;
    }
    Ok(())
}

fn same_curves(theirs: &[TheirCurve], ours: &[Curve]) -> Result<(), String> {
    check(theirs.len() == ours.len(), "the curve count")?;
    theirs.iter().zip(ours).try_for_each(|(t, o)| same_curve(t, o))
}

/// One action, daolib-sys's flat fields against the new reader's kind: a field of another kind than the action's is
/// DAOLib's default for it.
fn same_action(theirs: &TheirAction, ours: &Action) -> Result<(), String> {
    let kind = &ours.kind;
    check(theirs.kind == ours.template, "the template")?;
    check(theirs.kind_type == kind.number(), "the type")?;
    check(
        same_f32(theirs.start, ours.start) && same_f32(theirs.stop, ours.stop),
        "the start or stop",
    )?;
    check(theirs.category == ours.category, "the category")?;
    same_curves(&theirs.curves, &ours.curves)?;

    let animation = match kind {
        Kind::PlayAnimation(a) => Some(a),
        _ => None,
    };
    check(
        theirs.animation == animation.map_or("", |a| a.animation.as_str()),
        "the animation",
    )?;
    check(
        same_f32(theirs.speed, animation.map_or(0.0, |a| a.speed))
            && same_f32(theirs.start_offset, animation.map_or(0.0, |a| a.start_offset)),
        "the animation's speed or offset",
    )?;
    let travel = animation.map(|a| (a.play_gad, a.blend_gad, a.extend_gad, a.apply_future_gads));
    check(
        (
            theirs.play_gad,
            theirs.blend_gad,
            theirs.extend_gad,
            theirs.apply_future_gads,
        ) == travel.unwrap_or((false, false, false, false)),
        "a travel flag",
    )?;
    check(
        same_f32(theirs.link_to_movement, animation.map_or(0.0, |a| a.link_to_movement))
            && same_floats(
                &theirs.link_distances,
                animation.map_or(&[][..], |a| a.link_distances.as_slice()),
            ),
        "the link to movement",
    )?;
    let positions: Vec<f32> = animation
        .map_or(&[][..], |a| a.gad_positions.as_slice())
        .iter()
        .flat_map(|k| {
            let [x, y, z] = k.position;
            [k.time, x, y, z]
        })
        .collect();
    let orientations: Vec<f32> = animation
        .map_or(&[][..], |a| a.gad_orientations.as_slice())
        .iter()
        .flat_map(|k| {
            let [x, y, z, w] = k.orientation;
            [k.time, x, y, z, w]
        })
        .collect();
    check(
        same_floats(&theirs.gad_positions, &positions) && same_floats(&theirs.gad_orientations, &orientations),
        "the travel's keys",
    )?;

    let (text, face_level, bank, no_vo) = match kind {
        Kind::SpeakLine(l) => (l.text.as_ref(), l.face_level, l.vo_bank.as_str(), l.no_vo_in_game),
        Kind::AnimateFace(f) => (f.text.as_ref(), f.face_level, "", false),
        _ => (None, 0, "", false),
    };
    check(theirs.text == text.map_or(NULL, |t| t.strref), "the line's text")?;
    check(theirs.fa_head_move == (face_level != 0), "the face's level")?;
    check(
        theirs.vo_bank == bank && theirs.no_vo_in_game == no_vo,
        "the line's voice",
    )?;

    let sound = match kind {
        Kind::Sound { event } => event.as_str(),
        _ => "",
    };
    check(theirs.sound == sound, "the sound")?;
    let (actor, node) = match kind {
        Kind::MakeActiveCamera { camera } => (camera.map_or(-1, |c| c as i32), -1),
        Kind::Headtracking(h) => (h.target.map_or(-1, |t| t as i32), -1),
        Kind::LinkToActor(l) => (l.target as i32, l.node),
        _ => (-1, -1),
    };
    check(theirs.actor == actor && theirs.node == node, "the other actor or node")?;
    let (tag, look_at, place_default, henchman) = match kind {
        Kind::JumpToCamera(j) => (j.tag.as_str(), "", j.place_default, j.henchman),
        Kind::JumpToPlace(j) => (j.tag.as_str(), j.look_at.as_str(), false, false),
        _ => ("", "", false, false),
    };
    check(
        theirs.tag == tag && theirs.look_at == look_at,
        "the stage's tag or look-at",
    )?;
    check(
        theirs.stage_camera_default == place_default && theirs.stage_camera_henchman == henchman,
        "a stage camera's flags",
    )?;
    check(
        theirs.visible == matches!(kind, Kind::ChangeVisibility { visible: true }),
        "the visibility",
    )?;
    let (main, off) = match kind {
        Kind::DrawWeapon { main, off } => (*main, *off),
        _ => (false, false),
    };
    check(theirs.draw_main == main && theirs.draw_off == off, "a drawn weapon")?;
    let movie = match kind {
        Kind::PlayMovie { movie } => movie.as_str(),
        _ => "",
    };
    check(theirs.movie == movie, "the movie")?;
    let look = match kind {
        Kind::Headtracking(h) => (h.speed, h.realign_start, h.realign_continue),
        _ => (1.0, false, false),
    };
    check(
        same_f32(theirs.look_speed, look.0) && (theirs.realign_start, theirs.realign_continue) == (look.1, look.2),
        "the look's speed or realignment",
    )?;
    match kind {
        Kind::Shake(s) => check(
            (
                theirs.shake_type,
                theirs.shake_seed,
                theirs.shake_noise_type,
                theirs.shake_correlated,
            ) == (s.kind, s.seed, s.noise, s.correlated)
                && same_floats(
                    &[
                        theirs.shake_frequency,
                        theirs.shake_roughness,
                        theirs.shake_ramp_in,
                        theirs.shake_ramp_out,
                    ],
                    &[s.frequency, s.roughness, s.ramp_in, s.ramp_out],
                ),
            "the shake",
        )?,
        _ => check(
            theirs.shake_type == 0 && theirs.shake_seed == 0 && same_f32(theirs.shake_frequency, 0.0),
            "a shake of another kind",
        )?,
    }
    let (crust, offset) = match kind {
        Kind::LinkToActor(l) => (l.target_is_crust, l.use_offset),
        _ => (false, false),
    };
    check(
        theirs.link_is_target_crust == crust && theirs.link_use_offset == offset,
        "the link's flags",
    )?;
    check(
        theirs.cloth_physics == matches!(kind, Kind::TogglePhysics { cloth_physics: true }),
        "the cloth switch",
    )?;
    let gore = match kind {
        Kind::SetGore { gore } => *gore,
        _ => 0.0,
    };
    check(same_f32(theirs.gore, gore), "the gore")?;
    match (kind, &theirs.fog) {
        (Kind::SetFog(f), Some(t)) => check(
            t.enabled == f.enabled
                && same_floats(&t.color, &f.color)
                && same_floats(&[t.intensity, t.cap, t.zenith], &[f.intensity, f.cap, f.zenith]),
            "the fog",
        )?,
        (Kind::SetFog(_), None) => return Err("the fog is missing".into()),
        (_, Some(_)) => return Err("a fog on another kind".into()),
        (_, None) => {}
    }
    let (effect, parameters) = match kind {
        Kind::FrameBufferEffect(e) => (e.effect.as_str(), e.parameters.as_slice()),
        _ => ("", &[][..]),
    };
    check(theirs.effect == effect, "the frame effect")?;
    check(
        theirs.parameters.len() == parameters.len(),
        "the effect's parameter count",
    )?;
    for (t, o) in theirs.parameters.iter().zip(parameters) {
        check(
            t.name == o.name
                && same_f32(t.value, o.value)
                && t.curve == usize::try_from(o.curve).ok()
                && t.vector == usize::try_from(o.element).ok(),
            "an effect's parameter",
        )?;
    }
    Ok(())
}

/// A list of actions: DAOLib's, those of a type the exe makes nothing of left out, against the new reader's.
fn same_actions(theirs: &[TheirAction], ours: &[Action], tally: &mut Tally) -> Result<(), String> {
    let made: Vec<&TheirAction> = theirs.iter().filter(|a| MADE_TYPES.contains(&a.kind_type)).collect();
    tally.actions_of_no_type += theirs.len() - made.len();
    tally.actions += ours.len();
    check(made.len() == ours.len(), "the action count")?;
    for (i, (t, o)) in made.iter().zip(ours).enumerate() {
        same_action(t, o).map_err(|e| format!("action {i} ({}): {e}", o.template))?;
    }
    Ok(())
}

fn same_actor(theirs: &TheirActor, ours: &Actor, tally: &mut Tally) -> Result<(), String> {
    check(
        (
            theirs.name.as_str(),
            theirs.model.as_str(),
            theirs.creature.as_str(),
            theirs.mapping_tag.as_str(),
        ) == (
            ours.name.as_str(),
            ours.model.as_str(),
            ours.creature.as_str(),
            ours.mapping_tag.as_str(),
        ),
        "a name, model, creature or mapping tag",
    )?;
    check(theirs.id == ours.id, "the id")?;
    // daolib-sys takes a negative target or pose as none; the exe tests for -1 alone.
    check(
        theirs.camera_target == ours.camera_target.filter(|&t| i32::try_from(t).is_ok()),
        "the camera's target",
    )?;
    check(theirs.pose == ours.pose.filter(|&p| p >= 0), "the pose")?;
    check(theirs.previous_pose == ours.previous_pose, "the previous pose")?;
    check(
        theirs.crust_parent == ours.crust_target.map(|t| t as i32),
        "the crust's target",
    )?;
    check(
        (theirs.ambient_anim, theirs.lod, theirs.inventory) == (ours.ambient_anim, ours.lod, ours.inventory),
        "the ambient pattern, level or inventory",
    )?;
    check(
        (theirs.master, theirs.pose_humanoid) == (ours.master, ours.pose_humanoid),
        "the master or humanoid flag",
    )?;
    check(
        same_floats(
            &[theirs.pose_speed, theirs.transition_delay, theirs.scale],
            &[ours.pose_speed, ours.transition_delay, ours.scale],
        ),
        "the pose's speed, the delay or the scale",
    )?;
    check(
        same_floats(&theirs.origin_position, &ours.origin_position)
            && same_floats(&theirs.origin_orientation, &ours.origin_orientation)
            && same_floats(&theirs.final_position, &ours.final_position)
            && same_floats(&theirs.final_orientation, &ours.final_orientation),
        "the origin or final placement",
    )?;
    same_actions(&theirs.actions, &ours.actions, tally)
}

/// One cutscene read both ways; the error names the first field that differs.
fn same_cut(theirs: &TheirCut, ours: &Cutscene, tally: &mut Tally) -> Result<(), String> {
    tally.cuts += 1;
    check(
        (
            theirs.end_script.as_str(),
            theirs.area.as_str(),
            theirs.blend_tree.as_str(),
            theirs.stage.as_str(),
        ) == (
            ours.end_script.as_str(),
            ours.area.as_str(),
            ours.blend_tree.as_str(),
            ours.stage.as_str(),
        ),
        "the end script, area, blend tree or stage",
    )?;
    check(theirs.movie == ours.movie, "the movie")?;
    check(theirs.henchman_tag == ours.henchman_tag, "the henchman's tag")?;
    check(
        same_f32(theirs.run_time, ours.run_time) && same_f32(theirs.shadow_radius, ours.shadow_radius),
        "the run time or shadow radius",
    )?;
    check(theirs.fps == ours.fps, "the frames a second")?;
    check(
        (
            theirs.area_required,
            theirs.play_until_vo,
            theirs.enable_level_fbes,
            theirs.light_occlusion,
        ) == (
            ours.area_required,
            ours.play_until_vo_completes,
            ours.enable_level_fbes,
            ours.light_occlusion,
        ),
        "a flag",
    )?;
    // daolib-sys gives the byte as the file has it; `CutscenePlayer::Load` takes 1 for none.
    check(
        theirs.clip_events.is_none_or(|b| b != 0) == ours.clip_events,
        "the clip events' flag",
    )?;
    same_curves(&theirs.lod_curves, &ours.lod_curves).map_err(|e| format!("the LOD curves: {e}"))?;
    check(
        same_floats(&theirs.lod_origin_position, &ours.lod_origin_position)
            && same_floats(&theirs.lod_origin_orientation, &ours.lod_origin_orientation),
        "the LOD curves' frame",
    )?;
    same_actions(&theirs.henchman_actions, &ours.henchman_actions, tally)
        .map_err(|e| format!("the henchman's actions: {e}"))?;
    let kept: Vec<&TheirActor> = theirs.actors.iter().filter(|a| a.id != NO_ACTOR).collect();
    tally.actors_of_no_id += theirs.actors.len() - kept.len();
    tally.actors += ours.actors.len();
    check(kept.len() == ours.actors.len(), "the actor count")?;
    for (i, (t, o)) in kept.iter().zip(&ours.actors).enumerate() {
        same_actor(t, o, tally).map_err(|e| format!("actor {i} ({}): {e}", o.name))?;
    }
    Ok(())
}

fn report(what: &str, wrong: &[String]) {
    assert!(
        wrong.is_empty(),
        "{} {what} differ, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
}

/// Every `.cut` of the install shall read the same both ways, but where the exe's rule differs by design.
#[test]
fn every_cut_reads_as_daolib_reads_it() {
    let Some(index) = install() else { return };
    let mut tally = Tally::default();
    let (mut refused, mut wrong) = (0usize, Vec::new());
    for name in names(&index, "cut") {
        let Ok(bytes) = index.read(&name) else { continue };
        match (TheirCut::parse(&bytes), Cutscene::parse(&bytes)) {
            (Ok(t), Ok(o)) => {
                if let Err(e) = same_cut(&t, &o, &mut tally) {
                    wrong.push(format!("{name}: {e}"));
                }
            }
            (Err(_), Err(_)) => refused += 1,
            (t, o) => wrong.push(format!(
                "{name}: DAOLib read it {}, paragon-formats {}",
                t.is_ok(),
                o.is_ok()
            )),
        }
    }
    println!(
        "{} cutscenes, {} actors, {} actions; {refused} refused both ways; the exe's rule left out {} actors of no id \
         and {} actions of no type",
        tally.cuts, tally.actors, tally.actions, tally.actors_of_no_id, tally.actions_of_no_type
    );
    report("cutscenes", &wrong);
    assert!(tally.cuts > 0, "the install has cutscenes");
}

/// Every cutscene a conversation's line holds shall read the same both ways. The new reader finds a line's cut where
/// its cut struct is a `CUT`, as DAOLib's `ConversationFile::LineCutscene` does; each is read by DAOLib from the line's
/// index.
#[test]
fn every_lines_own_cut_reads_as_daolib_reads_it() {
    let Some(index) = install() else { return };
    let mut tally = Tally::default();
    let mut wrong = Vec::new();
    for name in names(&index, "dlg") {
        let Ok(bytes) = index.read(&name) else { continue };
        let Ok(file) = gff4::File::parse(&bytes) else { continue };
        let lines = file.root().and_then(|r| r.list(LINE_LIST)).map_or(0, |l| l.len());
        for line in 0..lines {
            let Some(ours) = Cutscene::of_line(&file, line) else {
                continue;
            };
            let at = u32::try_from(line).expect("a line's index");
            match TheirCut::of_line(&bytes, at) {
                Ok(theirs) => {
                    if let Err(e) = same_cut(&theirs, &ours, &mut tally) {
                        wrong.push(format!("{name} line {line}: {e}"));
                    }
                }
                Err(e) => wrong.push(format!("{name} line {line}: DAOLib finds no cut ({e})")),
            }
        }
    }
    println!(
        "{} cutscenes in lines, {} actors, {} actions; the exe's rule left out {} actors of no id and {} actions of no \
         type",
        tally.cuts, tally.actors, tally.actions, tally.actors_of_no_id, tally.actions_of_no_type
    );
    report("lines' cutscenes", &wrong);
    assert!(tally.cuts > 0, "the install's conversations hold cutscenes");
}

/// Every `.stg` of the install shall read the same both ways: each place's and camera's tag, pose and fields, in order.
#[test]
fn every_stage_reads_as_daolib_reads_it() {
    let Some(index) = install() else { return };
    let (mut stages, mut places, mut cameras, mut refused) = (0usize, 0usize, 0usize, 0usize);
    let mut wrong = Vec::new();
    for name in names(&index, "stg") {
        let Ok(bytes) = index.read(&name) else { continue };
        let (theirs, ours) = match (TheirStage::parse(&bytes), Stage::parse(&bytes)) {
            (Ok(t), Ok(o)) => (t, o),
            (Err(_), Err(_)) => {
                refused += 1;
                continue;
            }
            (t, o) => {
                wrong.push(format!(
                    "{name}: DAOLib read it {}, paragon-formats {}",
                    t.is_ok(),
                    o.is_ok()
                ));
                continue;
            }
        };
        stages += 1;
        places += ours.places.len();
        cameras += ours.cameras.len();
        if theirs.places.len() != ours.places.len() || theirs.cameras.len() != ours.cameras.len() {
            wrong.push(format!("{name}: the count of places or cameras"));
            continue;
        }
        if let Some(i) = theirs.places.iter().zip(&ours.places).position(|(t, o)| {
            t.tag != o.tag
                || t.default_camera != o.default_camera
                || !same_floats(&t.position, &o.position)
                || !same_floats(&t.orientation, &o.orientation)
        }) {
            wrong.push(format!("{name}: place {i}"));
            continue;
        }
        if let Some(i) = theirs.cameras.iter().zip(&ours.cameras).position(|(t, o)| {
            t.tag != o.tag
                || !same_floats(&t.position, &o.position)
                || !same_floats(&t.orientation, &o.orientation)
                || !same_f32(t.fov, o.fov)
                || t.looking_from != o.looking_from
                || t.looking_at != o.looking_at_primary
                || t.looking_at_second != o.looking_at_secondary
                || t.looking_at_type != o.looking_at_type
        }) {
            wrong.push(format!("{name}: camera {i}"));
        }
    }
    println!("{stages} stages, {places} places, {cameras} cameras; {refused} refused both ways");
    report("stages", &wrong);
    assert!(stages > 0, "the install has stages");
}
