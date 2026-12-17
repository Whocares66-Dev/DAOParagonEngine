use super::super::{
    Invoke, handle_message_char_gen_go_back_message, handle_message_stop_movie_message,
    invoke_conversation_on_npc_line_finished, play_outro,
};

/// InvokeCallback 0x0060ED40 passes the trimmed argument as one string, even if empty.
/// The host normalizes the movie name and roots a bare function at _root.
#[test]
fn invoke_callback_preserves_the_path_and_trims_the_argument() {
    for (text, movie, object, method, argument) in [
        (
            "PopupLayer.swf _root.DialogBoxCallback0 \t yes no \t",
            "popuplayer",
            "_root",
            "DialogBoxCallback0",
            "yes no",
        ),
        (
            "quickbar Quickbar.SwitchWeaponSet",
            "quickbar",
            "Quickbar",
            "SwitchWeaponSet",
            "",
        ),
        ("map Refresh  \t ", "map", "_root", "Refresh", ""),
    ] {
        let call = Invoke::invoke_callback(text).unwrap();
        assert_eq!(call.movie, movie);
        assert_eq!(call.object, object);
        assert_eq!(call.method, method);
        assert_eq!(call.argument.as_deref(), Some(argument));
    }
    assert_eq!(Invoke::invoke_callback("map"), None);
}

/// PlayOutro 0x005119F0 calls _root.PlayScene("Outro") and sets the flag each time a movie is found.
#[test]
fn play_outro_calls_a_loaded_movie_even_if_already_played() {
    assert_eq!(play_outro("load_town", None), None);
    for name in ["savescreen", "load_light"] {
        let mut played = false;
        for _ in 0..2 {
            let call = play_outro(name, Some(&mut played)).expect("a movie found is called");
            assert!(played);
            assert_eq!(call.movie, name);
            assert_eq!(call.object, "_root");
            assert_eq!(call.method, "PlayScene");
            assert_eq!(call.argument.as_deref(), Some("Outro"));
        }
    }
}

/// InvokeConversationOnNPCLineFinished 0x0068CC60 uses FindMovie 0x00511730 and passes no arguments.
#[test]
fn npc_line_finished_calls_only_the_exact_conversation_movie() {
    for loaded in [
        &[][..],
        &["minimap", "floatylayer"],
        &["Conversation"],
        &["CONVERSATION"],
        &["conversation.gfx"],
        &["conversations"],
        &["conversatio"],
        &[""],
    ] {
        assert_eq!(invoke_conversation_on_npc_line_finished(loaded), None, "{loaded:?}");
    }
    for loaded in [
        &["conversation"][..],
        &["conversation", "minimap"],
        &["minimap", "conversation"],
        &["minimap", "conversation", "tooltips"],
    ] {
        for _ in 0..3 {
            let call = invoke_conversation_on_npc_line_finished(loaded).expect("movie found");
            assert_eq!(call.movie, "conversation");
            assert_eq!(call.object, "Conversation");
            assert_eq!(call.method, "OnNPCLineFinished");
            assert_eq!(call.argument, None);
            assert!(!call.is_stop_movie());
        }
    }
}

/// CharGenGoBackMessage 0x007192A0 always returns handled, calling CharGen.GoBack only if loaded.
#[test]
fn chargen_go_back_is_handled_with_or_without_the_movie() {
    for loaded in [false, true, true, true] {
        let (call, handled) = handle_message_char_gen_go_back_message(loaded);
        assert!(handled);
        if loaded {
            let call = call.expect("movie found");
            assert_eq!(call.movie, "chargen");
            assert_eq!(call.object, "CharGen");
            assert_eq!(call.method, "GoBack");
            assert_eq!(call.argument, None);
        } else {
            assert_eq!(call, None);
        }
    }
}

/// `HandleMessage_StopMovieMessage` 0x00511A50 gives the message's name to `StopMovie` (0x00511A54-0x00511A58): the
/// loaded movie of that name is the one stopped, through `FindMovie` 0x00511730 the first in the manager's order
/// whose name is equal (0x0051178C), and the compare is exact (0x00511785): another case, a prefix or an added
/// extension finds none. With no loaded movie of the name `StopMovie` 0x00511940 does nothing (the branch at
/// 0x00511952). The message is handled (AL 1 at 0x00511A5D) whether a movie was found or not.
#[test]
fn handle_message_stop_movie_message_stops_the_first_movie_of_the_exact_name() {
    // (case, the message's name, the movies loaded, the one stopped)
    for (case, name, loaded, stopped) in [
        (
            "the middle",
            "load_town",
            &["tooltips", "load_town", "quickbar"][..],
            Some(1),
        ),
        (
            "the last",
            "quickbar",
            &["tooltips", "load_town", "quickbar"][..],
            Some(2),
        ),
        (
            "the first",
            "tooltips",
            &["tooltips", "load_town", "quickbar"][..],
            Some(0),
        ),
        (
            "the first of two",
            "load_town",
            &["load_town", "load_light", "load_town"][..],
            Some(0),
        ),
        (
            "another case",
            "Load_Town",
            &["load_town", "load_light", "load_town"][..],
            None,
        ),
        ("a prefix", "load", &["load_town", "load_light", "load_town"][..], None),
        (
            "an extension",
            "load_town.gfx",
            &["load_town", "load_light", "load_town"][..],
            None,
        ),
        (
            "a trailing space",
            "load_town ",
            &["load_town", "load_light", "load_town"][..],
            None,
        ),
        ("an empty name", "", &["load_town", "load_light", "load_town"][..], None),
        ("other movies loaded", "load_town", &["tooltips", "quickbar"][..], None),
        ("no movies loaded", "load_town", &[][..], None),
    ] {
        let (found, handled) = handle_message_stop_movie_message(name, loaded);
        assert_eq!(found, stopped, "{case}");
        assert!(handled, "{case}");
    }
}

/// The posted stop 0x00511A50 takes is the call `StopMovie` 0x00511940 ends in, `_root.FinishSceneFromGame` with no
/// argument: an `InvokeCallbackMessage`'s call (one string argument, 0x0060EDC1) or another method is not a stop.
#[test]
fn handle_message_stop_movie_message_takes_only_posted_stops() {
    assert!(Invoke::new("load_town", "_root", "FinishSceneFromGame").is_stop_movie());
    assert!(!Invoke::new("load_town", "_root", "PlayOutro").is_stop_movie());
    assert!(!Invoke::new("load_town", "Map", "FinishSceneFromGame").is_stop_movie());
    let mut callback = Invoke::new("load_town", "_root", "FinishSceneFromGame");
    callback.argument = Some("1".into());
    assert!(!callback.is_stop_movie());
}
