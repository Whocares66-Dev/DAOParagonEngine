use super::super::{
    CHARGEN_GO_BACK_METHOD, CHARGEN_GO_BACK_OBJECT, CHARGEN_MOVIE, CONVERSATION_MOVIE, Invoke,
    NPC_LINE_FINISHED_METHOD, NPC_LINE_FINISHED_OBJECT, PLAY_OUTRO_METHOD, PLAY_OUTRO_OBJECT, PLAY_OUTRO_SCENE,
    handle_message_char_gen_go_back_message, handle_message_stop_movie_message,
    invoke_conversation_on_npc_line_finished, play_outro,
};

/// InvokeCallback 0x0060ED40: the call is `object.method` of the path on the movie named, its argument the rest of
/// the line trimmed of spaces and tabs (0x0060ED69), always one string (0x0060EDC1).
#[test]
fn invoke_callback_0x0060ed40_calls_the_path_with_the_trimmed_rest() {
    let call = Invoke::invoke_callback("PopupLayer.swf _root.DialogBoxCallback0 \t yes no \t").unwrap();
    assert_eq!(call.movie, "popuplayer");
    assert_eq!(
        (call.object.as_str(), call.method.as_str()),
        ("_root", "DialogBoxCallback0")
    );
    assert_eq!(call.argument.as_deref(), Some("yes no"), "only the ends are cut");
}

/// InvokeCallback 0x0060ED40: with no argument, or one of only spaces and tabs, the call still passes one string,
/// empty; a path with no dot is `_root`'s; a text with no path is no call.
#[test]
fn invoke_callback_0x0060ed40_passes_an_empty_string_and_roots_a_bare_name() {
    let call = Invoke::invoke_callback("quickbar Quickbar.SwitchWeaponSet").unwrap();
    assert_eq!(
        (call.object.as_str(), call.method.as_str()),
        ("Quickbar", "SwitchWeaponSet")
    );
    assert_eq!(call.argument.as_deref(), Some(""));
    let call = Invoke::invoke_callback("map Refresh  \t ").unwrap();
    assert_eq!((call.object.as_str(), call.method.as_str()), ("_root", "Refresh"));
    assert_eq!(call.argument.as_deref(), Some(""));
    assert_eq!(Invoke::invoke_callback("map"), None);
}

/// PlayOutro 0x005119F0 with no movie of the name (FindMovie 0x00511730 gives null, the JZ at 0x00511A02): no call
/// is made, and there is no outro byte to set.
#[test]
fn play_outro_0x005119f0_does_nothing_with_no_movie_of_the_name() {
    assert_eq!(play_outro("load_town", None), None);
}

/// For a movie found, the one call is `_root.PlayScene` (0x00AF5510) into that movie with the one string argument
/// "Outro" (0x00AF5504, the count 1 pushed at 0x00511A04).
#[test]
fn play_outro_0x005119f0_calls_root_play_scene_with_outro_on_the_movie_found() {
    let mut played = false;
    let call = play_outro("savescreen", Some(&mut played)).expect("a movie found is called");
    assert_eq!(call.movie, "savescreen");
    assert_eq!(call.object, PLAY_OUTRO_OBJECT);
    assert_eq!(call.method, PLAY_OUTRO_METHOD);
    assert_eq!(call.argument.as_deref(), Some(PLAY_OUTRO_SCENE));
    // The strings themselves, as the exe holds them.
    assert_eq!(format!("{}.{}", call.object, call.method), "_root.PlayScene");
    assert_eq!(call.argument.as_deref(), Some("Outro"));
}

/// The movie's outro byte (+0x101) is set to 1 (0x00511A34) with no test of what it was: a movie whose outro was
/// played is called again and its byte stays set.
#[test]
fn play_outro_0x005119f0_sets_the_outro_byte_whatever_it_was() {
    let mut played = false;
    assert!(play_outro("load_light", Some(&mut played)).is_some());
    assert!(played);
    let again = play_outro("load_light", Some(&mut played));
    assert!(played);
    assert_eq!(again, play_outro("load_light", Some(&mut false)));
    assert!(again.is_some());
}

/// InvokeConversationOnNPCLineFinished 0x0068CC60 with the conversation movie loaded: the one call is
/// `Conversation.OnNPCLineFinished` (0x00B0E070) into it, with no arguments (0x0068CCC1, 0x0068CCC3).
#[test]
fn invoke_conversation_on_npc_line_finished_0x0068cc60_tells_the_movie_found() {
    let call =
        invoke_conversation_on_npc_line_finished(&["minimap", CONVERSATION_MOVIE]).expect("the movie found is called");
    assert_eq!(call.movie, CONVERSATION_MOVIE);
    assert_eq!(call.object, NPC_LINE_FINISHED_OBJECT);
    assert_eq!(call.method, NPC_LINE_FINISHED_METHOD);
    assert_eq!(call.argument, None, "no arguments");
    // The strings themselves, as the exe holds them.
    assert_eq!(call.movie, "conversation");
    assert_eq!(
        format!("{}.{}", call.object, call.method),
        "Conversation.OnNPCLineFinished"
    );
    // An engine call, not a posted stop or a callback with its string.
    assert!(!call.is_stop_movie());
}

/// With no movie named "conversation" (FindMovie 0x00511730 null, the JZ at 0x0068CCBF) nothing is called: with no
/// movies at all, and with only other movies.
#[test]
fn invoke_conversation_on_npc_line_finished_0x0068cc60_does_nothing_without_the_movie() {
    assert_eq!(invoke_conversation_on_npc_line_finished(&[]), None);
    assert_eq!(
        invoke_conversation_on_npc_line_finished(&["minimap", "floatylayer"]),
        None
    );
}

/// The movie is found by its exact name (the string at 0x00B0E090, FindMovie's equality at 0x00511785): another
/// case, an extension or a longer or shorter name is not it, and it is found wherever it stands among the others.
#[test]
fn invoke_conversation_on_npc_line_finished_0x0068cc60_finds_the_movie_by_its_exact_name() {
    assert_eq!(CONVERSATION_MOVIE, "conversation");
    for near in [
        "Conversation",
        "CONVERSATION",
        "conversation.gfx",
        "conversations",
        "conversatio",
        "",
    ] {
        assert_eq!(invoke_conversation_on_npc_line_finished(&[near]), None, "{near:?}");
    }
    for loaded in [
        &["conversation", "minimap"][..],
        &["minimap", "conversation"][..],
        &["minimap", "conversation", "tooltips"][..],
    ] {
        let call = invoke_conversation_on_npc_line_finished(loaded).expect("found among the others");
        assert_eq!(call.movie, "conversation");
    }
}

/// The function keeps no state: each call that finds the movie makes the same call again.
#[test]
fn invoke_conversation_on_npc_line_finished_0x0068cc60_calls_again_each_time() {
    let loaded = [CONVERSATION_MOVIE];
    let first = invoke_conversation_on_npc_line_finished(&loaded);
    assert!(first.is_some());
    assert_eq!(invoke_conversation_on_npc_line_finished(&loaded), first);
    assert_eq!(invoke_conversation_on_npc_line_finished(&loaded), first);
}

/// `HandleMessage_CharGenGoBackMessage` 0x007192A0 with creation's movie loaded: the one call is `CharGen.GoBack`
/// (0x00B1744C) into it, with no arguments (the count 0 and null array at 0x007192B7, 0x007192B9).
#[test]
fn handle_message_char_gen_go_back_message_0x007192a0_tells_the_movie_found() {
    let (call, _) = handle_message_char_gen_go_back_message(true);
    let call = call.expect("the movie found is called");
    assert_eq!(call.movie, CHARGEN_MOVIE);
    assert_eq!(call.object, CHARGEN_GO_BACK_OBJECT);
    assert_eq!(call.method, CHARGEN_GO_BACK_METHOD);
    assert_eq!(call.argument, None, "no arguments");
    assert_eq!(format!("{}.{}", call.object, call.method), "CharGen.GoBack");
}

/// With creation's movie not loaded (FindMovie 0x00511730 null, the JZ at 0x007192B5) nothing is called.
#[test]
fn handle_message_char_gen_go_back_message_0x007192a0_does_nothing_without_the_movie() {
    assert_eq!(handle_message_char_gen_go_back_message(false).0, None);
}

/// The handler answers handled either way (AL 1 at 0x007192D4).
#[test]
fn handle_message_char_gen_go_back_message_0x007192a0_is_always_handled() {
    assert!(handle_message_char_gen_go_back_message(true).1);
    assert!(handle_message_char_gen_go_back_message(false).1);
}

/// The handler keeps no state: each message that finds the movie makes the same call again.
#[test]
fn handle_message_char_gen_go_back_message_0x007192a0_calls_again_each_time() {
    let first = handle_message_char_gen_go_back_message(true);
    assert!(first.0.is_some());
    assert_eq!(handle_message_char_gen_go_back_message(true), first);
    assert_eq!(handle_message_char_gen_go_back_message(true), first);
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
