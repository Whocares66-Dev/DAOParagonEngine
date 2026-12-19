use super::{Acted, playing::StepBuffers};
use bevy::prelude::*;
use paragon_core::conversation::cutscene::cutscene_player::CutscenePlayer;
use paragon_core::conversation::cutscene::{self as rules, step};
use paragon_formats::cutscene::Cutscene;

/// A cutscene's sound action (ACSP) started, the cut's sounds stopped by a seek's reset, or the cut let go
/// (gamesound.rs plays them).
#[derive(Message, Clone, Debug, PartialEq)]
pub enum CutsceneSound {
    /// The event's path and the index of its actor, whose emitter (`Playing::emitter_position`) the instance is
    /// attached to (`ActionSound::ActionSound` 0x007DA670 calls `AttachInstance` at 0x007DA7C1); it starts at the
    /// event's beginning (`ActionSound::Update` 0x007D3100 sets a position only in the player's state 5, never
    /// entered).
    Play { path: String, actor: usize, action: usize },
    Curves {
        actor: usize,
        action: usize,
        values: Vec<(usize, f32)>,
    },
    /// A seek's `ResetActions` (each `ActionSound::Stop` 0x007CD2D0): every sound of the cut cut short.
    StopAll,
    /// The cut let go: each sound action's destructor (0x007D91A0) stops its instance where the player's +0x1B4 byte is
    /// set (0x007D9209 taken: `~SoundEventInstance` 0x005BA350), and otherwise pins its project so it plays out
    /// (0x005BAF30).
    Release { stop: bool },
    /// An engine event an action plays as a script's sound is played (`ForScript_PlaySound(path, 0, 0, 0)` 0x005BC7F0):
    /// no place, no owner, played to its end; its `#duck:` orders duck as it plays.
    Engine { path: &'static str },
}

/// The cutscene playing, if one is; and a skip asked for from outside (the remote control).
#[derive(Resource, Default)]
pub struct Cutscenes {
    pub playing: Option<Playing>,
    /// A script's cut at its end, held until the controller's next update leaves the cutscene mode, whose leave tears
    /// it down and runs its end script (`GameModeCutscene::Leave` 0x00692450:
    /// [`crate::conversation::mode_host::ModeHost`]).
    pub(crate) finished: Option<Playing>,
    pub skip: bool,
    /// True during a frame when [`crate::conversation::cutscene::frame_update::skip`] handled a line-cut
    /// `SkipDialog`, preventing [`crate::conversation::dialogue::lines::choose`] from double-skipping a new
    /// ordinary line on the same frame. Each of the two reads the frame's keys with its own reader, and `skip` is the
    /// first by the sets' order (`CutsceneStepSet` before `DialogueUpdate`, the cutscene plugin's `configure_sets`):
    /// it clears the flag at its head and sets it before `choose` reads it.
    pub(crate) dialog_skip_handled: bool,
}

/// A spoken line whose first run the step reached (`ActionSpeakLine::Update` 0x007CF840): its text, for the cutscene
/// mode's subtitle, its facial animation layer (field 5564), whether its action suppresses voice/face (field 5565),
/// and, where it asks for a voice, its bank and its speaker.
pub(crate) struct LineStart {
    pub(super) text: Option<u32>,
    pub(super) inline_text: Option<String>,
    pub(super) voice: Option<(String, u32, Option<u32>)>,
    pub(super) face_level: i32,
    pub(super) no_vo_in_game: bool,
    pub(super) actor: usize,
}

/// What the cut's drivers keep of the objects they drove, from one frame to the next: the creatures a SetGore action
/// drove, whose gore its `Reset` clears at the cut's end (`ActionSetGore::Reset` 0x007CFD00), and the weapons a
/// DrawWeapon action hung, by creature, with the drawing and the ask. A session's end (a load, a return to the menu:
/// `end_session`) drops it with the cut: the objects it names are gone with their world, and another world's objects
/// of the same ids are not the cut's (the exe's are destroyed, each action with its actor, before the load's world is
/// made).
#[derive(Resource, Default)]
pub(crate) struct CutsceneDrives {
    pub(super) gore: bevy::platform::collections::HashSet<u32>,
    pub(super) weapons: bevy::platform::collections::HashMap<u32, (Entity, (bool, bool))>,
}

/// A session's cuts let go: the cut playing, the line followed, what the drivers kept, and any stale dialogue input,
/// as a load or a return to the menu ends the world they played in.
pub(crate) fn end_session(world: &mut World) {
    if let Some(mut cutscenes) = world.get_resource_mut::<Cutscenes>() {
        *cutscenes = Default::default();
    }
    if let Some(mut followed) = world.get_resource_mut::<FollowedLine>() {
        *followed = Default::default();
    }
    if let Some(mut drives) = world.get_resource_mut::<CutsceneDrives>() {
        *drives = Default::default();
    }
    if let Some(mut input) = world.get_resource_mut::<crate::conversation::dialogue::DialogueInput>()
        && input.0.is_some()
    {
        input.0 = None;
    }
}

/// The last presentation staged by either follow pass. The mode owns the load outcome.
#[derive(Resource, Default, PartialEq, Eq)]
pub(crate) struct FollowedLine(pub(super) Option<LineKey>);

pub(super) type LineKey = paragon_core::conversation::dialogue_mode::LinePresentation;

/// A cut as played: core's player, the file it plays, and what draws and sounds its actors.
pub struct Playing {
    pub name: String,
    /// The player: its state, clock, skip markers, stage and bind records (core's `CutscenePlayer`).
    pub player: CutscenePlayer,
    pub(super) cut: Cutscene,
    /// The actors' indices in the order they are bound and the order they are stepped (core's `bind_order`,
    /// `step_order`).
    pub(super) bind_order: Vec<usize>,
    pub(super) step_order: Vec<usize>,
    /// The cut's stage file (CutsceneStageResRef's .stg): the places and cameras its JumpToPlace
    /// and JumpToCamera actions name.
    pub(super) stage_file: Option<paragon_formats::stage::Stage>,
    /// The line it plays for; None for a script's cutscene.
    pub(super) line: Option<LineKey>,
    /// A line cut's finish told to the conversation, once (`Dialogue::cut_finished`).
    pub(super) continued: bool,
    pub(super) actors: Vec<Acted>,
    /// Original parent and current attachment node, shared by both step passes and teardown.
    pub(super) links: std::collections::HashMap<Entity, (Option<Entity>, Entity)>,
    /// The creatures it held from their update that were not held already.
    pub(super) froze: Vec<u32>,
    /// The actor bound to the creature tagged the cut's CutsceneHenchmanTag, which a stage camera's
    /// henchman lookup follows (camera_tag).
    pub(super) henchman: Option<usize>,
    /// The party's members its `HENCHMAN` actors took, and the objects its tags resolved to ([`bound_object`]).
    pub(super) henchmen: rules::player::Henchmen,
    /// What LoadCutscene's pairs left on each actor as the cut loaded
    /// ([`rules::player::bind_object_id_to_actor_by_tag`]), by the actor's place in the cut; empty for a line's cut,
    /// which has no pairs.
    pub(super) paired: Vec<rules::player::Paired>,
    /// The camera as of t: where, turned how (the game's frame), and its field of view in degrees
    /// as the cut gives it.
    pub(crate) camera: Option<(Vec3, Quat, f32)>,
    /// The AFBE actions live at t, their parameters sampled (0x007D4500): every one its own instance of its effect.
    pub(super) frame_effects: Vec<paragon_core::rendering::frame_effects::cut_actions::CutEffect>,
    /// The conversation's offset (+0x80) the cut began with (the player's +0x180, which `MakeLineCutscene` copies from
    /// it, 0x007F0B19), and as it stands: handed back to the conversation when the cut is let go. Zero for a script's
    /// cut.
    pub(super) incoming: Vec3,
    pub(super) offset: Vec3,
    /// The time the actions were last stepped to; none before the first step.
    pub(super) stepped: f32,
    /// The actor the last MakeActiveCamera named (the player's +0x1D8).
    pub(super) camera_id: Option<u32>,
    /// The SetFog action (actor, action) whose fog the latest SetFog (46) put on the atmosphere's global override, as
    /// the step keeps it ([`Playing::fog`]).
    pub(super) fog_action: Option<(usize, usize)>,
    /// The actors and actions as core's step reads them. None until the first step and after its actions are changed.
    pub(super) plain: Option<Vec<step::Actor>>,
    /// The movies (APBM) and spoken lines (ASLN) started, by actor and action, and those started since the
    /// host took them: a movie's request, a line's voice bank and string reference.
    pub(super) started: std::collections::HashSet<(usize, usize)>,
    pub(super) movie_requests: Vec<crate::ui::video::Request>,
    /// What the movie actions' Stop (`ActionPlayMovie::Stop` 0x007CE880,
    /// [`paragon_core::conversation::cutscene::actions::action_play_movie_stop`]) asked of the sounds since the host
    /// looked, one for each Stop run: with any here the host stops its movie player and hands them on.
    pub(super) movie_stops: Vec<paragon_core::gui::sound::SoundRequest>,
    /// The engine's own sound events the actions played since the host looked (the movie's OnMovie ducking,
    /// 0x007CE7F3).
    pub(super) engine_sounds: Vec<&'static str>,
    /// The spoken lines started since the host took them.
    pub(super) line_starts: Vec<LineStart>,
    /// The owning DLG line's `NoVOIngame` flag, read by `GameModeDialog::ShowLine` (0x0068E5BE) to clamp a
    /// `PlayUntilVo` line cut's `lineTimer` to 1.0 s. `ActionSpeakLine` reads only its own field 5565
    /// (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0 at 0x007DC2A7).
    pub(super) no_voice: bool,
    /// The line (a string reference) whose voice was found and started last, and that voice seen sounding (its
    /// `Speaking` entity, spawned the frame after the request): its end clears the line's subtitle.
    pub(super) voiced: Option<u32>,
    pub(super) voice_heard: bool,
    /// The sound actions (ACSP) started since the host took them: the event's path and its actor's index, whose sound
    /// emitter the instance is attached to.
    pub(super) sound_requests: Vec<CutsceneSound>,
    /// The face actions (actor, action) whose first run fell in this frame's runs and that have not yet begun
    /// (`ActionAnimateFace::Update` 0x007CE9A0's first-run window); the drive begins the latest of each actor.
    pub(super) face_requests: Vec<(usize, usize)>,
    /// The party leader's height less 1.75 (slot 0x1B0 with 0, read at 0x007DD14B), for AutoAdjustHeight; 0 with no
    /// leader.
    pub(super) auto_lift: Option<f32>,
    pub(super) step_buffers: StepBuffers,
}
