//! Movie callbacks, stop messages, and the conversation view.

/// The conversation shown, as the movie reads it (`Conversation.*`): the NPC line, the replies with their icons,
/// whether the replies are offered yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversationView {
    pub line: String,
    /// Each reply's text (empty for a lone "continue") and icon (0 none).
    pub responses: Vec<(String, i32)>,
    pub ready: bool,
    pub has_voice: bool,
    /// The line's voice has played out (`Conversation.OnNPCLineFinished` is the movie's to be told).
    pub voice_over: bool,
    /// A slideshow's: the line's picture (`Conversation.Picture`, a texture's name), empty for none; and whether the
    /// conversation is one, its scene the Slideshow (0x30) in place of the Conversation.
    pub picture: String,
    pub slideshow: bool,
}

/// A call the engine makes into a movie: `object.method` on the movie named, with its arguments. The scripts' calls are
/// told to the host ([`crate::world::World::tell`]).
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct Invoke {
    pub movie: String,
    pub object: String,
    pub method: String,
    /// A string argument: InvokeCallbackMessage always passes one (0x0060EDC1); the engine's own calls none.
    pub argument: Option<String>,
}

impl Invoke {
    pub fn new(movie: &str, object: &str, method: &str) -> Self {
        Self {
            movie: movie.into(),
            object: object.into(),
            method: method.into(),
            argument: None,
        }
    }

    /// Whether the call is a stop of its movie: a posted `StopMovieMessage` (`GuiFSCommand::StopMovie` 0x0051CBF0),
    /// which carries the movie's name alone and waits here as `_root.FinishSceneFromGame` with no argument, the call
    /// `StopMovie` 0x00511940 ends in.
    pub fn is_stop_movie(&self) -> bool {
        self.object == "_root" && self.method == "FinishSceneFromGame" && self.argument.is_none()
    }

    /// `GUI::DragonAgeGUISystem::HandleMessage_InvokeCallbackMessage` (0x0060ED40), the call it makes, from the
    /// message's text `<movie> <function path> [<argument>]`: `object.method` of the path (`_root` where the path has
    /// no dot) on the movie named (its `.swf` or `.gfx` dropped and lowercased, as the host names its movies). The
    /// argument is the rest of the line, the message's +0x3C trimmed of spaces and tabs (`ECString::Trim` 0x004C3310
    /// with " \t", 0x0060ED69), and is always passed as one string argument (type 5, 0x0060EDC1; the count 1 at
    /// 0x0060EDF8): empty where there is none, or where it is only spaces and tabs (the exe's `substr` throws there).
    /// None for a text with no path.
    ///
    /// Left to the host: the call is made only on a movie that is loaded (`ScaleformManager::FindMovie` 0x00511730, the
    /// test at 0x0060ED60): a call for a movie that is not is dropped where the host plays its invokes.
    pub fn invoke_callback(text: &str) -> Option<Self> {
        let (movie, rest) = text.trim_start().split_once(' ')?;
        let movie = movie
            .trim_end_matches(".swf")
            .trim_end_matches(".gfx")
            .to_ascii_lowercase();
        let rest = rest.trim_start();
        let (path, argument) = rest.split_once(' ').unwrap_or((rest, ""));
        let (object, method) = path.rsplit_once('.').unwrap_or(("_root", path));
        let argument = crate::trim(argument, &crate::SPACE_AND_TAB).unwrap_or_default();
        Some(Self {
            movie,
            object: object.into(),
            method: method.into(),
            argument: Some(argument.to_owned()),
        })
    }
}

/// `GUI::ScaleformManager::HandleMessage_StopMovieMessage` 0x00511A50: the message's name (its +4) is given to
/// `StopMovie` 0x00511940 (the call at 0x00511A58), and the message is answered handled (AL 1 at 0x00511A5D) whether or
/// not a movie was stopped.
///
/// `loaded` is the names of the manager's movies, hidden ones too, in its order. The answer's first part is the place
/// in it of the movie to stop: the first whose name is the message's exactly (`FindMovie` 0x00511730, the compare at
/// 0x00511785), none when no loaded movie has the name, and then the stop is dropped: it does not wait for a movie of
/// that name to be loaded (0x00511952). The second part is the handler's answer.
///
/// Not here: the message pointer on the stack and `RET 0x4` (0x00511A5F) are the message registry's calling convention.
/// Paragon's posted stop is an entry of the tree's `invokes` ([`Invoke::is_stop_movie`]) that carries the name itself,
/// so there is no `+4` to add (0x00511A54).
pub fn handle_message_stop_movie_message(name: &str, loaded: &[&str]) -> (Option<usize>, bool) {
    (loaded.iter().position(|movie| *movie == name), true)
}

/// The object of PlayOutro's call into a movie: the `_root` of the path `_root.PlayScene` (the ASCII string at
/// 0x00AF5510, pushed at 0x00511A10).
pub const PLAY_OUTRO_OBJECT: &str = "_root";
/// The method of PlayOutro's call: the `PlayScene` of the same path (0x00AF5510).
pub const PLAY_OUTRO_METHOD: &str = "PlayScene";
/// The call's one argument, the scene's label: the wide string at 0x00AF5504, stored at 0x00511A27.
pub const PLAY_OUTRO_SCENE: &str = "Outro";

/// `GUI::ScaleformManager::PlayOutro` 0x005119F0: the movie named is told to play its outro. `outro_played` is what
/// `FindMovie` (0x00511730) gave for `name`: the found movie's outro byte (+0x101), or None with no movie of that name
/// among those the manager plays, where nothing is done (the JZ at 0x00511A02). For a movie found, the answer is the
/// call to make into it now, `_root.PlayScene("Outro")` with that one string argument (0x00511A2F), and the byte is set
/// (0x00511A34), whatever it was: from then `MovieRecord::Step` (0x0051AE72) reads the movie's
/// `_root.WaitingToBeStopped` each frame and closes the scene it names.
///
/// Left: the call's result slot, zeroed at 0x00511A17, is never read. `GuiMovie::Invoke` (0x00518850) is a jump to the
/// view's slot 0x48, Scaleform's own, which the host's player stands in for. The byte is written after the call returns
/// and read only by a later step, so the order of the two is not kept apart here.
pub fn play_outro(name: &str, outro_played: Option<&mut bool>) -> Option<Invoke> {
    let outro_played = outro_played?;
    *outro_played = true;
    Some(Invoke {
        argument: Some(PLAY_OUTRO_SCENE.into()),
        ..Invoke::new(name, PLAY_OUTRO_OBJECT, PLAY_OUTRO_METHOD)
    })
}

/// The conversation's movie, as `FindMovie` is asked for it: the ASCII string at 0x00B0E090, pushed at 0x0068CC84.
pub const CONVERSATION_MOVIE: &str = "conversation";
/// The object of the line-finished call: the `Conversation` of the path `Conversation.OnNPCLineFinished` (0x00B0E070).
pub const NPC_LINE_FINISHED_OBJECT: &str = "Conversation";
/// The method of the line-finished call: the `OnNPCLineFinished` of the same path (0x00B0E070, pushed at 0x0068CCCA).
pub const NPC_LINE_FINISHED_METHOD: &str = "OnNPCLineFinished";

/// `GUI::InvokeConversationOnNPCLineFinished` 0x0068CC60: the conversation movie is told a line's voice has finished.
/// `loaded` is the names of the manager's movies; with none named [`CONVERSATION_MOVIE`] (`FindMovie` 0x00511730 null,
/// the JZ at 0x0068CCBF) nothing is done. Otherwise the answer is the call to make into it now,
/// `Conversation.OnNPCLineFinished` with no arguments (the count 0 and null array at 0x0068CCC1). It keeps nothing:
/// every call that finds the movie makes the call again, the movie's own `m_bDoCallback` being what lets only the first
/// do its work.
///
/// Left: the result slot zeroed at 0x0068CCD1 is never read; `GuiMovie::Invoke` (0x00518850) is the view's slot 0x48,
/// Scaleform's own, which the host's player stands in for.
pub fn invoke_conversation_on_npc_line_finished(loaded: &[&str]) -> Option<Invoke> {
    loaded
        .contains(&CONVERSATION_MOVIE)
        .then(|| Invoke::new(CONVERSATION_MOVIE, NPC_LINE_FINISHED_OBJECT, NPC_LINE_FINISHED_METHOD))
}

/// Character creation's movie, as `FindMovie` is asked for it by the go-back handler (`s_charGenScreenName`,
/// 0x00C36490, pushed at 0x007192A9): the creation scene's movie, chargen.gfx.
pub const CHARGEN_MOVIE: &str = "chargen";
/// The object of the go-back call: the `CharGen` of the path `CharGen.GoBack` (the ASCII string at 0x00B1744C, pushed
/// at 0x007192C0).
pub const CHARGEN_GO_BACK_OBJECT: &str = "CharGen";
/// The method of the go-back call: the `GoBack` of the same path (0x00B1744C).
pub const CHARGEN_GO_BACK_METHOD: &str = "GoBack";

/// `GameModeCharGen::HandleMessage_CharGenGoBackMessage` 0x007192A0: the creation movie is told to go back a page.
/// `chargen_up` is whether `FindMovie` (0x00511730) finds [`CHARGEN_MOVIE`] among the loaded movies; with none (the JZ
/// at 0x007192B5) nothing is done. Otherwise the answer's first part is the call to make into it now, `CharGen.GoBack`
/// with no arguments (the count 0 and the null array pushed at 0x007192B7, 0x007192B9). The second part is the
/// handler's answer: handled (AL 1 at 0x007192D4) whether or not the movie was found. The handler reads no field of the
/// message and keeps no state.
///
/// Left: the result slot zeroed at 0x007192C7 is never read; `GuiMovie::Invoke` (0x00518850) is the view's slot 0x48,
/// Scaleform's own, which the host's player stands in for.
pub fn handle_message_char_gen_go_back_message(chargen_up: bool) -> (Option<Invoke>, bool) {
    let invoke = chargen_up.then(|| Invoke::new(CHARGEN_MOVIE, CHARGEN_GO_BACK_OBJECT, CHARGEN_GO_BACK_METHOD));
    (invoke, true)
}
