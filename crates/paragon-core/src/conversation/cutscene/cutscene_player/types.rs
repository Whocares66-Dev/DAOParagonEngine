//! Cutscene player header, state, update outcomes, and loading/skip-marker rules.

use crate::conversation::cutscene::clock::ClockStep;

/// The bytes a `.cut` resource must exceed to be read (`CutscenePlayer::CutscenePlayer` 0x007E26E0, `CMP EBP, 0x1C;
/// JBE` at 0x007E2A1C): the GFF4 header.
const CUT_HEADER_BYTES: usize = 0x1C;

/// Whether `GameModeCutsceneData::Create` (0x00692150) makes a player of a `.cut` resource: found (`Resources::Find`,
/// 0x007E29ED), longer than its header and headed `GFF V4.0` (0x007E2A1E, 0x007E2A26), and, where the file requires an
/// area (`CutsceneAreaRequired`, field 5019, 1 where unwritten), with an area current (`CutscenePlayer::Load`
/// 0x007E1910, 0x007E1A14). `area_required` is asked only of a file that passed the header. A cut that fails asks for
/// no mode and fires no event.
pub fn loads(resource: Option<&[u8]>, area_required: impl FnOnce() -> bool, area_current: bool) -> bool {
    let headed =
        resource.is_some_and(|data| data.len() > CUT_HEADER_BYTES && &data[0..4] == b"GFF " && &data[4..8] == b"V4.0");
    headed && (area_current || !area_required())
}

/// Who holds the player, which decides how it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    /// A script's cutscene, held by game mode 5: over at its last frame (+0x110 clear), its objects put back, its end
    /// script run.
    Script,
    /// A conversation line's cut, held by the dialogue mode (`Conversation::MakeLineCutscene` 0x007F0960 sets +0x23C
    /// and +0x110): held at its last frame until the conversation goes on. `stage_at_speaker` is the line's
    /// `ConversationStageAtCurrentLocation` (+0x11D), under which the party leader is put back.
    Line { stage_at_speaker: bool },
}

/// The player's state (+0x94). The numbers the exe holds: 2 bound, 3 playing, 7 over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerState {
    /// Its actors bound, waiting for `Start` (state 2, the running bit +0x99 bit 1 clear).
    Bound,
    /// `Start` asked (state 2 with the running bit): the next update plays, or hands the cut's own movie over.
    Started,
    /// Playing (state 3).
    Playing,
    /// Over (state 7): every update answers false.
    Over,
}

/// What the file's header gives the player (`CutscenePlayer::Load` 0x007E1910).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutHeader {
    /// `CutsceneFPS` (5016); 0 where the file has none, which plays at [`crate::conversation::cutscene::DEFAULT_FPS`].
    pub fps: u32,
    /// `CutsceneRunTime` (5000), seconds.
    pub run_time: f32,
    /// `CutsceneEndScript` (5001).
    pub end_script: String,
    /// `CutsceneAnimatic` (5008): a movie played in the cut's place; empty for none.
    pub animatic: String,
    /// `CutscenePlayUntilVoCompletes` (5018): a line's cut is finished only once no line still speaks.
    pub play_until_voice: bool,
    /// CutsceneShadowRadius (5020), in metres.
    pub shadow_radius: f32,
    /// CutsceneEnableLevelFBEs (5013).
    pub enable_level_fbes: bool,
}

/// What one update of the player answers (`CutscenePlayer::Update` 0x007E3D30).
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerUpdate {
    /// Not started: nothing to do.
    Waiting,
    /// The cut's own movie was handed to the movie mode in its place (state 2 to 7, 0x007E4243); the update answers
    /// true and every later one answers [`PlayerUpdate::Over`].
    Movie,
    /// The clock moved: the actors go through `step`. `over` is the update's false answer: a script's cut reached its
    /// last frame and skipped itself (0x007E440B-0x007E441C).
    Step { step: ClockStep, over: bool },
    /// Over: the update answers false (0x007E458F).
    Over,
}

/// Whether a skip marker's constructor puts its start among the player's (`ActionSkipMarker::ActionSkipMarker`
/// 0x007DCC60): in a cut whose run time is 0 (`FLDZ; FCOMP [player+8]`, taken on equal alone, 0x007DCC9A..0x007DCCB8)
/// every marker is kept, and otherwise only one whose start is before the run time (`FLD` the run time, `FLD` the
/// start, `FCOMPP; TEST AH, 5; JP` at 0x007DCCBA..0x007DCCC7: kept on "below" alone, so a marker at the run time, past
/// it, or with either not a number is not). `Load` (0x007E1910) reads the run time (field 5000) before it makes the
/// actors, so the constructors see it.
pub fn keeps_skip_marker(run_time: f32, start: f32) -> bool {
    run_time == 0.0 || start < run_time
}
