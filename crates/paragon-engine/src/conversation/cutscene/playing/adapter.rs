use super::media::line_text;
use crate::conversation::cutscene::{Acted, kind_number};
use paragon_core::conversation::cutscene::{self as rules, step};
use paragon_core::math::Quat as CoreQuat;
use paragon_formats::cutscene::{Action, Actor, Curve, Cutscene, Kind};

/// The id that names no actor, as the step reads an action's actor: the -1 the exe compares against.
const NO_ACTOR: i32 = -1;
/// The node of an action that is no link: none, the -1 the step's link takes for the target's default node.
const NO_NODE: i32 = -1;

/// An action's actor id as the step reads it: the id, or [`NO_ACTOR`] for none.
fn actor_id(id: Option<u32>) -> i32 {
    id.map_or(NO_ACTOR, u32::cast_signed)
}

/// A curve's keyed vertices as the step reads them.
pub(super) fn plain_curve(curve: &Curve) -> Vec<rules::curve::Vertex> {
    curve
        .vertices
        .iter()
        .enumerate()
        .map(|(k, v)| {
            let t = curve.transitions.get(k).copied().unwrap_or_default();
            rules::curve::Vertex {
                time: v.time,
                value: v.value,
                transition: t.kind,
                control1: [t.control1.time, t.control1.value],
                control2: [t.control2.time, t.control2.value],
            }
        })
        .collect()
}

/// An action as the step reads it (core's `step::Action`): its type (`kind_type`, the follower pose rule's `STRIPPED`
/// where it took the action off), its times, category and curves, and the fields its type's update uses, those of
/// another type none: an empty tag, no line, [`NO_ACTOR`] and [`NO_NODE`], every flag clear.
fn plain_action(x: &Action, kind_type: u8) -> step::Action {
    let mut action = step::Action {
        kind_type,
        category: x.category,
        start: x.start,
        stop: x.stop,
        curves: x.curves.iter().map(plain_curve).collect(),
        text: line_text(x),
        actor: NO_ACTOR,
        node: NO_NODE,
        ..Default::default()
    };
    match &x.kind {
        Kind::PlayAnimation(animation) => {
            action.play_gad = animation.play_gad;
            action.blend_gad = animation.blend_gad;
            action.extend_gad = animation.extend_gad;
            action.apply_future_gads = animation.apply_future_gads;
        }
        Kind::JumpToCamera(jump) => action.tag.clone_from(&jump.tag),
        Kind::JumpToPlace(jump) => {
            action.tag.clone_from(&jump.tag);
            action.look_at.clone_from(&jump.look_at);
        }
        Kind::MakeActiveCamera { camera } => action.actor = actor_id(*camera),
        Kind::Headtracking(look) => {
            action.actor = look.target;
            action.realign_start = look.realign_start;
            action.realign_continue = look.realign_continue;
        }
        Kind::LinkToActor(link) => {
            action.actor = link.target.cast_signed();
            action.node = link.node;
            action.link_is_target_crust = link.target_is_crust;
            action.link_use_offset = link.use_offset;
        }
        Kind::DrawWeapon { main, off } => {
            action.draw_main = *main;
            action.draw_off = *off;
        }
        Kind::ChangeVisibility { visible } => action.visible = *visible,
        Kind::Shake(shake) => action.shake_type = shake.kind,
        Kind::TogglePhysics { cloth_physics } => action.cloth_physics = *cloth_physics,
        Kind::SetGore { gore } => action.gore = *gore,
        Kind::SetFog(fog) => action.fog = fog.enabled,
        _ => {}
    }
    action
}
/// The times a step advances through (`CutscenePlayer::CollectStepTimes` 0x007DA0F0,
/// `paragon_core::conversation::cutscene::actor_list::step_times`): every action's start and stop in [before, t],
/// ascending, once each, and t where none is within 1e-4 below it. `before` is the time less the step's seconds
/// (0x007DA145..0x007DA154): the cut's first step is by none, so its window is its time alone. Each follower pose's end
/// is among them (`Actor::CollectStepTimes` 0x007D8B00 adds +0x4D8 + +0x4D0 at 0x007D8D0B, once per action the actor
/// has, so only an actor with one): the transition's start as the bind left it plus the transition clip's length once
/// the actor's update has taken it ([`paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer`]), `acted`
/// being the actors as played, in the cut's order.
pub(in super::super) fn step_times(cut: &Cutscene, acted: &[Acted], before: f32, t: f32) -> Vec<f32> {
    let intervals = cut.actors.iter().flat_map(|a| &a.actions).map(|x| (x.start, x.stop));
    let pose_ends = cut.actors.iter().zip(acted).filter_map(|(actor, acted)| {
        let end = paragon_core::conversation::cutscene::actor::follower_pose_end(
            actor.pose.is_some(),
            acted.state.pose.length,
            acted.state.pose.start,
        );
        end.filter(|_| !actor.actions.is_empty())
    });
    paragon_core::conversation::cutscene::actor_list::step_times(intervals, pose_ends, before, t)
}
/// The cut as the step reads it (core's `cutscene::step`): each actor's origin, pose and actions with the fields their
/// updates use ([`plain_action`]), made from the file's where the cut is loaded and again where its actions are
/// changed. `acted` is the actors as played, in the cut's order, whose follower pose rule may have stripped actions
/// (none for an actor it does not reach).
pub(super) fn plain_actors(cut: &Cutscene, acted: &[Acted]) -> Vec<step::Actor> {
    cut.actors
        .iter()
        .enumerate()
        .map(|(a, actor)| plain_actor(actor, acted.get(a)))
        .collect()
}

/// One actor converted without cloning its file data or constructing a temporary cut.
pub(super) fn plain_actor(actor: &Actor, acted: Option<&Acted>) -> step::Actor {
    step::Actor {
        id: actor.id,
        origin_position: paragon_core::math::Vec3::from_array(actor.origin_position),
        origin_orientation: CoreQuat::from_array(actor.origin_orientation).normalize(),
        pose: actor.pose,
        previous_pose: actor.previous_pose,
        camera_target: actor.camera_target,
        actions: actor
            .actions
            .iter()
            .enumerate()
            .map(|(n, x)| plain_action(x, kind_number(x, acted, n)))
            .collect(),
    }
}
