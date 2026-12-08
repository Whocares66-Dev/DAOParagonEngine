//! The remote control's conversations, cutscenes and movies.

use crate::conversation::dialogue::{DialogueInput, StartConversation, open_conversation::Dialogue, talks::Talks};
use crate::remote::inspection::object_component;
use crate::remote::{bad, object_of, param_bool, param_str, param_u64};
use crate::scripting::rules;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::{game_modes::game_mode_controller::CutscenesAsked, world::state::object::Object};
use serde_json::{Value, json};

/// Opens a creature's conversation (its own, or `file`).
/// Nothing opens when no starting line's condition holds at the plot's state (Duncan's `bhm300_duncan`
/// holds none before the tower's escort, #110), and an ambient starting line is a bark, not a conversation.
/// With `line` the earlier lines' actions are not run, so what they would switch (the Fade's Mouse, whose
/// MOUSE_TURNS_HUMAN line makes `bhm600cr_mouse_human` the speaker, #109) is not: the speaker falls back to
/// the owner, as the engine's inactive-speaker rule has it.
pub(super) fn talk(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param_str(params.as_ref(), "tag").ok_or_else(|| bad("talk wants a tag"))?;
    let object = object_of(world, tag)?;
    let file = match param_str(params.as_ref(), "file") {
        Some(f) => f.to_owned(),
        None => object_component::<Object>(world, object)
            .filter(|o| o.dialog.is_set())
            .map(|o| o.dialog.conversation.clone())
            .ok_or_else(|| bad(format!("{tag} has no conversation")))?,
    };
    // With `line`, the conversation opens at that line, its conditions not asked.
    if let Some(at) = param_u64(params.as_ref(), "line") {
        world
            .resource_mut::<crate::conversation::dialogue::open_conversation::OpenAt>()
            .0 = Some(at as u32);
    }
    world.write_message(StartConversation {
        owner: object,
        other: paragon_core::scripting::value::OBJECT_INVALID,
        tag: tag.to_owned(),
        file,
        forced: false,
    });
    Ok(json!({ "owner": object }))
}

/// The conversation playing: who speaks, the line, and the replies offered (numbered from 1).
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn dialogue(In(_): In<Option<Value>>, world: &mut World) -> BrpResult {
    let view = world.resource::<Dialogue>().view(world.resource::<Talks>());
    Ok(match view {
        Some((speaker, line, replies)) => json!({ "speaker": speaker, "line": line, "replies": replies }),
        None => Value::Null,
    })
}

/// Chooses reply `reply` (from 1), or with none goes on past a line that offers no reply.
pub(super) fn choose(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    // The parameter is `reply`; a driver that sent another name (`index`, `choice`) got `chosen: null` and the line was
    // gone past as with no reply, so any other name is refused.
    if let Some(Value::Object(map)) = &params
        && let Some(other) = map.keys().find(|k| k.as_str() != "reply")
    {
        return Err(bad(format!(
            "unknown parameter `{other}`: the reply to choose is `reply`, from 1"
        )));
    }
    let reply = param_u64(params.as_ref(), "reply").map(|r| r as usize);
    if !world.resource::<Dialogue>().is_playing() {
        return Err(bad("no conversation is playing"));
    }
    // A reply is refused, not kept, unless the next update takes it as this line's (#258): while none is on offer (the
    // line still playing, its cut holding them) the game shows none to choose, and in the lockout after a continue was
    // taken it ignores a reply (0x0068D0A6). A choice answered as chosen and then dropped made a driver send it again,
    // onto the next line. Going on (no reply) is always taken.
    let held = replies_held(world);
    if reply.is_some() {
        let dialogue = world.resource::<Dialogue>();
        if !dialogue.offering(held) {
            return Err(bad("the line is still playing: no reply is offered yet"));
        }
        if !dialogue.accepts_reply(held) {
            return Err(bad(
                "a continue was just taken: no reply is taken until its lockout has run out (a second)",
            ));
        }
    }
    world.resource_mut::<DialogueInput>().0 = Some(reply.map_or(0, |r| r.max(1)));
    Ok(json!({ "chosen": reply }))
}

/// The cutscene playing: its name, time, run time, whether it is a line's and has ended. With
/// `name`, that cutscene is loaded as a script's LoadCutscene loads one (no replacements); with
/// `skip` true, it is skipped as Space skips it.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn cutscene(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    if let Some(name) = param_str(params.as_ref(), "name") {
        world
            .resource_mut::<CutscenesAsked>()
            .0
            .push((name.to_owned(), Vec::new()));
        return Ok(json!({ "loading": name }));
    }
    let held = replies_held(world);
    let mut cutscenes = world.resource_mut::<crate::conversation::cutscene::Cutscenes>();
    if param_bool(params.as_ref(), "skip") == Some(true) {
        cutscenes.skip = true;
    }
    let mut status = cutscene_status(&cutscenes, held);
    // With `actors` true, each actor's place as of the time shown, and the camera's actor.
    if param_bool(params.as_ref(), "actors") == Some(true)
        && let Some(playing) = &cutscenes.playing
        && let Value::Object(map) = &mut status
    {
        let (places, camera) = playing.actor_places();
        let actors: Vec<Value> = places
            .into_iter()
            .map(|(name, object, at, yaw)| json!({ "name": name, "object": object, "position": at, "yaw": yaw }))
            .collect();
        map.insert("actors".into(), Value::Array(actors));
        map.insert("camera".into(), json!(camera));
    }
    Ok(status)
}

/// The movie playing (issue #94): its name, the seconds into it, its length and the queue behind it. With `name`, that
/// movie is played as the script command PlayMovie plays one; with `skip` true, it is skipped as Space skips it.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn movie(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    if let Some(name) = param_str(params.as_ref(), "name") {
        let script = rules::rules_mut(world);
        // Queued and filed as PlayMovie does it (ForScript_PlayMovie 0x006DC680).
        script.play_movie(name);
    }
    let mut movies = world.resource_mut::<crate::ui::video::Movies>();
    if param_bool(params.as_ref(), "skip") == Some(true) {
        movies.skip = true;
    }
    Ok(match movies.status() {
        Some((name, seconds, length, queued)) => {
            json!({ "name": name, "seconds": seconds, "length": length, "queued": queued })
        }
        None => json!({ "playing": false, "last": movies.last }),
    })
}

/// Whether the line's cut holds the conversation's replies (`RepliesHeld`).
pub(super) fn replies_held(world: &World) -> bool {
    world
        .get_resource::<crate::conversation::dialogue::open_conversation::RepliesHeld>()
        .is_some_and(|h| h.0)
}

/// `held` is whether the line's cut holds the conversation's replies ([`replies_held`]).
pub(super) fn cutscene_status(cutscenes: &crate::conversation::cutscene::Cutscenes, held: bool) -> Value {
    match &cutscenes.playing {
        Some(p) => {
            json!({ "name": p.name, "seconds": p.player.time(), "runTime": p.player.run_time(), "line": p.is_line_cut(),
            "ended": p.player.clock().has_ended(), "holdingReplies": p.is_line_cut() && held })
        }
        None => Value::Null,
    }
}
