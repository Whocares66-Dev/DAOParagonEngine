//! The remote control's conversations, cutscenes and movies.

use crate::conversation::cutscene::{Cutscenes, Playing};
use crate::conversation::dialogue::{
    DialogueInput, StartConversation,
    lines::select_reply,
    open_conversation::{Dialogue, OpenAt, RepliesHeld},
    rules_host::InstallFiles,
    talks::{Talks, dialog_tags},
};
use crate::remote::{bad, object_by_tag, param, param_bool, param_str, param_u64};
use crate::scripting::rules as seam;
use crate::ui::video::Movies;
use crate::world::level::Install;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::audio::ducking::ON_MOVIE;
use paragon_core::conversation::dialogue_mode::SelectReplyError;
use paragon_core::conversation::text::plain_line;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::{GameMode, Interface, sound::SoundRequest};
use paragon_core::world::ActiveModule;
use paragon_core::world::module::TagIndex;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;
use serde_json::{Value, json};

/// Opens a creature's conversation (its own, or `file`).
/// Nothing opens when no starting line's condition holds at the plot's state (Duncan's `bhm300_duncan`
/// holds none before the tower's escort, #110), and an ambient starting line is a bark, not a conversation.
/// With `line` the earlier lines' actions are not run, so what they would switch (the Fade's Mouse, whose
/// MOUSE_TURNS_HUMAN line makes `bhm600cr_mouse_human` the speaker, #109) is not: the speaker falls back to
/// the owner, as the engine's inactive-speaker rule has it.
pub(super) fn talk(
    In(params): In<Option<Value>>,
    module: Res<ActiveModule>,
    tags: Res<TagIndex>,
    table: Res<Objects>,
    objects: Query<&Object>,
    mut open_at: ResMut<OpenAt>,
    mut start: MessageWriter<StartConversation>,
) -> BrpResult {
    let tag = param_str(params.as_ref(), "tag").ok_or_else(|| bad("talk wants a tag"))?;
    let object = object_by_tag(module.0, &tags, tag)?;
    let file = match param_str(params.as_ref(), "file") {
        Some(f) => f.to_owned(),
        None => table
            .entity(object)
            .and_then(|entity| objects.get(entity).ok())
            .filter(|o| o.dialog.is_set())
            .map(|o| o.dialog.conversation.clone())
            .ok_or_else(|| bad(format!("{tag} has no conversation")))?,
    };
    // With `line`, the conversation opens at that line, its conditions not asked.
    if let Some(at) = param_u64(params.as_ref(), "line") {
        open_at.0 = Some(at as u32);
    }
    start.write(StartConversation {
        owner: object,
        other: paragon_core::scripting::value::OBJECT_INVALID,
        tag: tag.to_owned(),
        file,
        forced: false,
    });
    Ok(json!({ "owner": object }))
}

/// The conversation playing: who speaks, the line, and the replies offered (numbered from 1), their text as the screen
/// shows it: the designer tags replaced and the hero's names put in (`plain_line`, as the dialogue's own text has it).
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn dialogue(
    In(_): In<Option<Value>>,
    world: &World,
    dialogue: Res<Dialogue>,
    talks: Res<Talks>,
    install: Res<Install>,
) -> BrpResult {
    // Reading a worksheet already takes Index::kept. Holding it around dialog_tags deadlocks.
    let tags = dialog_tags(&install.0);
    let rules = seam::has_rules(world).then(|| seam::rules(world));
    let shown = |text: String| rules.map_or_else(|| text.clone(), |w| plain_line(&tags, w, &text));
    Ok(match dialogue.view(&talks) {
        Some((speaker, line, replies)) => {
            let replies: Vec<String> = replies.into_iter().map(&shown).collect();
            json!({ "speaker": speaker, "line": shown(line), "replies": replies,
                "lineId": dialogue.mode.shown_line(), "file": dialogue.mode.file().map(|f| &f.name) })
        }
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
    if !world.resource::<Dialogue>().is_playing() {
        return Err(bad("no conversation is playing"));
    }
    let Some(value) = param(params.as_ref(), "reply").filter(|value| !value.is_null()) else {
        world.resource_mut::<DialogueInput>().0 = Some(0);
        return Ok(json!({ "chosen": null }));
    };
    let reply = value
        .as_u64()
        .and_then(|r| usize::try_from(r).ok())
        .filter(|&r| r > 0)
        .ok_or_else(|| bad("reply must be a whole number from 1"))?;
    // Write the current line's queue before acknowledging the reply (#258).
    world
        .resource_scope(|world, mut dialogue: Mut<Dialogue>| {
            if world.get_resource::<RepliesHeld>().is_some_and(|held| held.0) {
                return Err(SelectReplyError::NotOffered);
            }
            let runs_on = world
                .get_resource::<Cutscenes>()
                .and_then(|cuts| cuts.playing.as_ref())
                .is_some_and(Playing::runs_on_past_voice);
            let files = InstallFiles {
                install: &world.resource::<Install>().0,
                talks: world.resource::<Talks>(),
            };
            select_reply(world, &mut dialogue.mode, &files, runs_on, reply - 1)
        })
        .map_err(|error| {
            bad(match error {
                SelectReplyError::NoConversation => "no conversation is playing",
                SelectReplyError::NotOffered => "the line is still playing: no reply is offered yet",
                SelectReplyError::LockedOut => {
                    "a continue was just taken: no reply is taken until its lockout has run out (a second)"
                }
                SelectReplyError::OutOfRange => "reply is outside the offered range",
                SelectReplyError::AutomaticContinue => "this continue advances automatically",
            })
        })?;
    Ok(json!({ "chosen": reply }))
}

/// The cutscene playing: its name, time, run time, whether it is a line's and has ended. With
/// `name`, that cutscene is loaded as a script's LoadCutscene loads one (no replacements), and refused where it does
/// not load; with `skip` true, it is skipped as Space skips it.
pub(super) fn cutscene(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    if let Some(name) = param_str(params.as_ref(), "name") {
        let install = world.resource::<crate::world::level::Install>().0.clone();
        let data = crate::scripting::install_data::InstallData::new(&install, None);
        let rules = crate::scripting::rules::rules_mut(world);
        if !rules.load_script_cutscene(&data, name.to_owned(), Vec::new()) {
            return Err(bad(format!("cutscene {name}: not loaded")));
        }
        return Ok(json!({ "loading": name }));
    }
    let held = world.get_resource::<RepliesHeld>().is_some_and(|h| h.0);
    let mut cutscenes = world.resource_mut::<Cutscenes>();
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
pub(super) fn movie(
    In(params): In<Option<Value>>,
    mut interface: ResMut<Interface>,
    mut modes: ResMut<GameModeController>,
    mut sounds: MessageWriter<SoundRequest>,
    mut movies: ResMut<Movies>,
) -> BrpResult {
    if let Some(name) = param_str(params.as_ref(), "name")
        && !interface.movie.disabled
    {
        // Queued and filed as PlayMovie does it (ForScript_PlayMovie 0x006DC680).
        if !name.is_empty() {
            interface.movies.push(name.to_owned());
        }
        modes.set_game_mode(GameMode::Movie, false, None);
        sounds.write(SoundRequest::Engine(ON_MOVIE));
        interface.movie.active = true;
    }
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

/// `held` is whether the line's cut holds the conversation's replies.
pub(super) fn cutscene_status(cutscenes: &Cutscenes, held: bool) -> Value {
    match &cutscenes.playing {
        Some(p) => {
            json!({ "name": p.name, "seconds": p.player.time(), "runTime": p.player.run_time(), "line": p.is_line_cut(),
            "ended": p.player.clock().has_ended(), "holdingReplies": p.is_line_cut() && held })
        }
        None => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::dialogue::rules_host::Installed;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::conversation::Files;
    use paragon_core::conversation::ambient::AmbientDialogs;
    use paragon_core::conversation::file::{ConversationFile, FileLine};
    use paragon_core::conversation::walk::Talk;
    use paragon_core::gui::ConversationRequest;
    use paragon_core::scripting::value::OBJECT_INVALID;
    use paragon_core::world::state::object::ObjectType;
    use std::path::Path;
    use std::sync::Arc;

    struct DialogueFile(Arc<ConversationFile>);

    impl Files for DialogueFile {
        fn open(&self, name: &str) -> Option<Arc<ConversationFile>> {
            (name == self.0.name).then(|| self.0.clone())
        }

        fn text_empty(&self, _: u32) -> bool {
            false
        }
    }

    #[test]
    fn remote_choose_acknowledges_only_a_reply_queued_for_the_current_line() {
        let mut world = World::new();
        let empty = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty-install");
        let install = Arc::new(paragon_assets::Index::build(&empty, None, None).unwrap());
        let talks = Talks::default();
        world.insert_resource(Install(install.clone()));
        world.insert_resource(talks.clone());
        world.init_resource::<DialogueInput>();
        world.init_resource::<RepliesHeld>();

        let mut rules = paragon_core::world::World::default();
        let area = rules.add(ObjectType::Area, "area", "area", rules.module(), Default::default());
        let owner = rules.add(ObjectType::Creature, "owner", "owner", area, Default::default());
        rules.put_in_area(rules.hero(), area);
        let mut cache = crate::scripting::ScriptCache::default();
        let mut scripts = Installed {
            install: &install,
            cache: &mut cache,
            talks: Some(&talks),
        };
        let npc = |text, no_vo_in_game, children| {
            Some(FileLine {
                text,
                no_vo_in_game,
                children,
                ..FileLine::default()
            })
        };
        let reply = |text, next| {
            Some(FileLine {
                text,
                player: true,
                children: vec![next],
                ..FileLine::default()
            })
        };
        let files = DialogueFile(Arc::new(ConversationFile {
            name: "talk".into(),
            starts: vec![0],
            lines: vec![
                npc(10, false, vec![1]),
                reply(u32::MAX, 2),
                npc(12, true, vec![3]),
                reply(13, 4),
                npc(14, true, vec![5]),
                Some(FileLine {
                    text: 15,
                    player: true,
                    ..FileLine::default()
                }),
            ],
            ..ConversationFile::default()
        }));
        let mut talk = Talk {
            world: &mut rules,
            scripts: &mut scripts,
            files: &files,
        };
        let mut barks = AmbientDialogs::default();
        let mut dialogue = Dialogue::default();
        assert!(dialogue.mode.accept(
            &mut talk,
            &mut barks,
            ConversationRequest {
                owner,
                other: OBJECT_INVALID,
                file: "talk".into(),
                tag: "owner".into(),
                forced: false,
            },
            None,
        ));
        dialogue.mode.enter(&mut talk, &mut barks);
        dialogue
            .mode
            .line_voiced(&mut talk, Some(owner), true, Some(2.0), false, 0.0);
        dialogue.mode.voice_began(0.0, 2.0);
        world.insert_resource(dialogue);

        let request = |world: &mut World, reply| {
            world
                .run_system_once_with(choose, Some(json!({ "reply": reply })))
                .unwrap()
        };
        let mut update = |world: &mut World, talk: &mut Talk<'_>, dt, now| {
            world
                .resource_mut::<Dialogue>()
                .mode
                .update(talk, &mut barks, dt, now, Default::default(), false);
        };
        let shown_line = |world: &World| world.resource::<Dialogue>().mode.shown_line();

        assert!(request(&mut world, 1).unwrap_err().message.contains("offered yet"));
        update(&mut world, &mut talk, 1.8, 1.8);
        assert!(request(&mut world, 1).unwrap_err().message.contains("automatically"));
        assert!(request(&mut world, 2).unwrap_err().message.contains("offered range"));
        assert!(request(&mut world, 0).unwrap_err().message.contains("from 1"));
        assert_eq!(world.resource::<DialogueInput>().0, None);
        update(&mut world, &mut talk, 0.1, 1.9);
        assert_eq!(shown_line(&world), Some(0));

        update(&mut world, &mut talk, 0.2, 2.1);
        update(&mut world, &mut talk, 0.0, 2.1);
        assert_eq!(shown_line(&world), Some(2));
        world
            .resource_mut::<Dialogue>()
            .mode
            .line_voiced(&mut talk, Some(owner), false, Some(0.0), false, 0.0);
        assert!(request(&mut world, 1).unwrap_err().message.contains("lockout"));

        update(&mut world, &mut talk, 1.0, 3.1);
        let view = world.run_system_once_with(super::dialogue, None).unwrap().unwrap();
        assert_eq!(view["file"], "talk");
        assert_eq!(view["lineId"], 2);
        world.resource_mut::<RepliesHeld>().0 = true;
        assert!(request(&mut world, 1).unwrap_err().message.contains("offered yet"));
        world.resource_mut::<RepliesHeld>().0 = false;
        assert_eq!(request(&mut world, 1).unwrap(), json!({ "chosen": 1 }));
        assert!(request(&mut world, 2).unwrap_err().message.contains("offered range"));
        assert_eq!(world.resource::<DialogueInput>().0, None);
        assert_eq!(shown_line(&world), Some(2));
        update(&mut world, &mut talk, 0.0, 3.1);
        assert_eq!(shown_line(&world), Some(4));
        world
            .resource_mut::<Dialogue>()
            .mode
            .line_voiced(&mut talk, Some(owner), false, Some(0.0), false, 0.0);
        update(&mut world, &mut talk, 0.0, 3.1);
        assert_eq!(shown_line(&world), Some(4));
        let skip = world.run_system_once_with(choose, None).unwrap().unwrap();
        assert_eq!(skip, json!({ "chosen": null }));
        assert_eq!(world.resource::<DialogueInput>().0, Some(0));
    }

    #[test]
    fn remote_movie_respects_disabled_movies_and_queues_mode_and_sound() {
        let mut world = World::new();
        paragon_core::world::World::install(&mut world);
        world.init_resource::<Movies>();
        world.resource_mut::<Messages<SoundRequest>>().clear();
        world.resource_mut::<Interface>().movie.disabled = true;
        world
            .run_system_once_with(movie, Some(json!({ "name": "disabled", "skip": true })))
            .unwrap()
            .unwrap();
        assert!(world.resource::<Movies>().skip);
        assert!(!world.resource::<Interface>().movie.active);
        assert!(world.resource::<GameModeController>().requests().is_empty());
        assert!(world.resource::<Messages<SoundRequest>>().is_empty());

        world.resource_mut::<Interface>().movie.disabled = false;
        for name in ["", "intro"] {
            world
                .run_system_once_with(movie, Some(json!({ "name": name })))
                .unwrap()
                .unwrap();
        }
        let interface = world.resource::<Interface>();
        assert!(interface.movie.active);
        assert_eq!(interface.movies, ["intro"]);
        let mode = world.resource::<GameModeController>();
        assert_eq!(mode.requests().len(), 2);
        assert!(
            mode.requests()
                .iter()
                .all(|request| request.mode == GameMode::Movie && !request.force)
        );
        let sounds = world.resource::<Messages<SoundRequest>>();
        assert_eq!(sounds.len(), 2);
        assert!(
            sounds
                .iter_current_update_messages()
                .all(|sound| matches!(sound, SoundRequest::Engine(ON_MOVIE)))
        );
    }
}
