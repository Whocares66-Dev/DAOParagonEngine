//! The open conversation: its state, the line playing, the replies held, its close.

use crate::conversation::dialogue::StartConversation;
use crate::conversation::dialogue::lines::line;
use crate::conversation::dialogue::rules_host::{CheckRef, Installed, LineRef, Runner};
use crate::conversation::dialogue::talks::{Talks, lines_of};
use crate::scripting::{ScriptCache, ScriptWorld};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::prelude::*;
use daolib_sys::{Conversation, ConversationLine, PlotCheck};
use paragon_core::conversation as rules;
use paragon_core::conversation::participants::{Participants, Released};
use std::collections::HashSet;

/// The conversation being played, if one is, and the dialogue mode's cancel-fade flag (`GameModeDialog` +0x2C9, `CancelFade`), which
/// lives with the mode, not the conversation: a stop of the voice after the conversation's last reply takes it too.
#[derive(Resource, Default)]
pub struct Dialogue(
    pub(super) Option<Playing>,
    pub(super) paragon_core::game_modes::staging::CancelFade,
);

// Read by the remote control alone (remote.rs).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
impl Dialogue {
    /// Ends the conversation playing without its end (an area transition takes the party away, a load or the start menu
    /// replaces the world): its participants unfrozen, the game mode it came from back. Its end action is not run
    /// (inferred, #169: the engine deletes the conversation, so runs it, but where in the transition or the load is not
    /// read; a load's world is replaced, and with it what the action would have set).
    pub fn stop(&mut self, world: &mut World) {
        let Some(mut playing) = self.0.take() else { return };
        let install = world.resource::<crate::world::level::Install>().0.clone();
        let end = |world: &mut World, talks: Option<&Talks>, playing: &mut Playing| {
            world.resource_scope(|world, mut cache: Mut<ScriptCache>| {
                let mut scripts = Installed {
                    install: &install,
                    cache: &mut cache,
                    talks,
                };
                playing
                    .state
                    .finish(&mut world.resource_mut::<ScriptWorld>().0, &mut scripts);
            });
        };
        if world.contains_resource::<Talks>() {
            world.resource_scope(|world, talks: Mut<Talks>| end(world, Some(&talks), &mut playing));
        } else {
            end(world, None, &mut playing);
        }
    }

    pub fn is_playing(&self) -> bool {
        self.0.is_some()
    }

    /// The conversation's dialogue mode begun (+0x34, `BeginOnce` 0x007EED30, `BeginConversation` 0x006913E0 run).
    pub fn begun(&self) -> bool {
        self.0.as_ref().is_some_and(|p| p.begun)
    }

    /// The slideshow's picture for the line shown (`Conversation.Picture`): its line's texture
    /// (`ConversationLineSlideShowTexture`, 12218), empty for none (the movie keeps the one before).
    #[cfg(feature = "gui")]
    pub fn picture(&self) -> String {
        self.0
            .as_ref()
            .and_then(|p| line(&p.conversation, p.line))
            .map(|l| l.slideshow.clone())
            .unwrap_or_default()
    }

    /// The object speaking the line shown, as resolved (an inactive speaker's line is the owner's).
    pub fn speaker(&self, world: &ScriptWorld) -> Option<u32> {
        let playing = self.0.as_ref()?;
        let l = line(&playing.conversation, playing.line)?;
        Some(rules::speaker_of(&world.0, playing.owner, &l.speaker))
    }

    /// The conversation's owner (dialog +0x170, the conversation's +0x28).
    pub fn owner(&self) -> Option<u32> {
        self.0.as_ref().map(|p| p.owner)
    }

    /// A Skip while a line's cut plays (cutscene.rs, whose player `seek` asks for its next skip marker;
    /// `HandleMessage_SkipDialogMessage` 0x0068DC10, core's `Playing::handle_message_skip_dialog_message`, which offers the
    /// replies with `offer`'s world). None without a conversation.
    pub fn cut_skipped(
        &mut self,
        offer: &mut ReplyWorld<'_>,
        seek: &mut dyn FnMut() -> bool,
    ) -> Option<rules::playing::SkipDialog> {
        let playing = self.0.as_mut()?;
        let fade = &mut self.1;
        offer.with(playing, |state, run, lines| {
            state.handle_message_skip_dialog_message(run, lines, fade, Some(seek))
        })
    }

    /// Whether the line's cut holds its replies back (core's `Playing::cut_holds_replies`).
    pub fn cut_holds_replies(&self) -> bool {
        self.0.as_ref().is_some_and(|p| {
            let shown = line(&p.conversation, p.line).map(LineRef::new);
            p.state.cut_holds_replies(shown.as_ref())
        })
    }

    /// The line `file` `line`'s cut was made (core's `Playing::cut_line_shown`). The cut is made the pass after the line is
    /// shown (cutscene.rs `follow_dialogue`), where the exe makes it inside `ShowLine`.
    pub fn cut_line_shown(&mut self, file: &str, line: u32, length: f32) {
        if let Some(p) = self.0.as_mut().filter(|p| p.file == file && p.line == line) {
            p.state.cut_line_shown(length);
        }
    }

    /// Whether a voice stopped now has its speaker's face reset at once (`StopVoice`'s cancelFade, 0x00A5D360).
    pub fn resets_face(&self) -> bool {
        self.1.resets_face()
    }

    /// Whether the conversation's line has a voice playing at `now` (core's `Playing::voice_speaking`).
    pub fn voice_speaking(&self, now: f32) -> bool {
        self.0.as_ref().is_some_and(|p| p.state.voice_speaking(now))
    }

    /// The line's cut has finished (`CutscenePlayer::IsFinished` 0x007CD290), as `GameModeDialog::Update` sees it (core's
    /// `Playing::cut_finished`, which offers the replies with `offer`'s world).
    pub fn cut_finished(&mut self, offer: &mut ReplyWorld<'_>, shows_continue: bool) {
        if let Some(p) = self.0.as_mut() {
            offer.with(p, |state, run, lines| state.cut_finished(run, lines, shows_continue));
        }
    }

    /// A line cut's voice started, for the line `file` `line`: it ends then. The movie's OnNPCLineFinished comes at that end
    /// (ActionSpeakLine's update, 0x007CFC69), and where the replies have not come by then (the line's timer, RunTime - 0.3 s,
    /// ShowResponses 0x00690B70) the movie never shows the line (Conversation.as, OnNPCLineFinished, HasResponses).
    pub fn cut_voice_until(&mut self, file: &str, line: u32, until: f32) {
        if let Some(p) = self.0.as_mut().filter(|p| p.file == file && p.line == line) {
            p.voice_until = Some(until);
        }
    }

    /// The conversation's voice began, `seconds` long, at `now` (core's `Playing::voice_began`; pending by
    /// [`Self::cut_voice_until`] or a line's own).
    pub fn voice_began(&mut self, now: f32, seconds: f32) {
        if let Some(p) = self.0.as_mut() {
            p.state.voice_began(now, seconds);
        }
    }

    /// A line cut with no voice of its own (core's `Playing::cut_is_silent`), for the line `file` `line`.
    pub fn cut_is_silent(&mut self, file: &str, line: u32, now: f32) {
        if let Some(p) = self.0.as_mut().filter(|p| p.file == file && p.line == line) {
            p.state.cut_is_silent(now);
        }
    }

    /// The conversation's camera offset (+0x80): what the last line's cut left, which the next one begins with
    /// (`MakeLineCutscene` 0x007F0B19) and fades away over its first 3 s.
    pub fn camera_offset(&self) -> Vec3 {
        self.0.as_ref().map_or(Vec3::ZERO, |p| p.camera_offset.glam())
    }

    pub fn set_camera_offset(&mut self, offset: Vec3) {
        if let Some(p) = self.0.as_mut() {
            p.camera_offset = offset.core();
        }
    }

    /// The creatures its line cuts have bound now.
    pub fn bound_objects(&self) -> Vec<u32> {
        self.0.as_ref().map_or_else(Vec::new, |p| p.participants.bound_ids())
    }

    /// `Conversation::MakeLineCutscene`'s release for a line's cut that was built (0x007F0960, core's
    /// `Playing::make_line_cutscene`); no one where no conversation plays.
    pub fn make_line_cutscene(&mut self, stage_at_current_location: bool, speaker: u32) -> Vec<Released> {
        self.0.as_mut().map_or_else(Vec::new, |p| {
            p.state.make_line_cutscene(stage_at_current_location, speaker)
        })
    }

    /// The participants its line cuts bind and let go (cutscene.rs).
    pub fn participants_mut(&mut self) -> Option<&mut Participants> {
        self.0.as_mut().map(|p| &mut p.state.participants)
    }

    /// The NPC line shown: the conversation's file, the line's index, the line, and the owner.
    pub fn current_line(&self) -> Option<(String, u32, ConversationLine, u32)> {
        let playing = self.0.as_ref()?;
        let l = line(&playing.conversation, playing.line)?.clone();
        Some((playing.file.clone(), playing.line, l, playing.owner))
    }

    /// Whether the line shown is staged (core's `Playing::stages_line`): not a slideshow's.
    pub fn stages_line(&self) -> bool {
        self.0.as_ref().is_some_and(|p| p.state.stages_line())
    }

    /// Whether the line shown sets its speaker's and the camera partner's look-ats (core's `Playing::sets_look_ats`).
    pub fn sets_look_ats(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|p| line(&p.conversation, p.line).is_some_and(|l| p.state.sets_look_ats(&LineRef::new(l))))
    }

    /// What the conversation movie shows (`gui::tree::ConversationView`): the NPC line's text, the replies offered with their
    /// icons, whether they are offered yet (not while the line's cut holds them back). `cut_runs_on` is a line cut that
    /// does not wait on its voice (PlayUntilVo 0): it takes away an empty reply's "(Continue.)" (ShowResponses 0x00690B70
    /// clears +0x1B4).
    #[cfg(feature = "gui")]
    pub fn shown(
        &self,
        talks: &Talks,
        held: bool,
        cut_runs_on: bool,
        _now: f32,
    ) -> Option<paragon_core::gui::tree::ConversationView> {
        let playing = self.0.as_ref()?;
        let npc = line(&playing.conversation, playing.line)?;
        let offered = playing.timer.offered() && !held;
        // OfferReplies (0x007F1E19) passes the NPC line's NoVOIngame as +0x1B4.
        let continue_text = rules::show_responses_continue(npc.no_vo_in_game, cut_runs_on.then_some(false));
        Some(paragon_core::gui::tree::ConversationView {
            line: talks.text(npc.text),
            responses: playing
                .replies
                .iter()
                .filter(|_| offered)
                .filter_map(|r| {
                    if *r == rules::NO_REPLY {
                        // The vector's -1: an empty response (`ShowResponses` 0x00690B70's second loop).
                        Some(talks.empty_reply(continue_text))
                    } else {
                        line(&playing.conversation, *r).map(|l| talks.reply(l, continue_text))
                    }
                })
                .collect(),
            ready: offered,
            has_voice: playing.spoken,
            voice_over: playing.voice_over,
            picture: if playing.slideshow {
                self.picture()
            } else {
                String::new()
            },
            slideshow: playing.slideshow,
        })
    }

    /// Whether the line's replies are on offer: past the line's offer time, not held back by its cut. In the game they are
    /// not shown before, so there is nothing to choose.
    pub fn offering(&self, held: bool) -> bool {
        self.0.as_ref().is_some_and(|p| p.state.offering(held))
    }

    /// Whether a reply chosen now is taken by the next update (core's `Playing::accepts_reply`): on offer, and the lockout
    /// after a continue taken not running (0x0068D0A6).
    pub fn accepts_reply(&self, held: bool) -> bool {
        self.0.as_ref().is_some_and(|p| p.state.accepts_reply(held))
    }

    /// Who speaks, the line, and the replies offered, as shown.
    pub fn view(&self, talks: &mut Talks) -> Option<(String, String, Vec<String>)> {
        let playing = self.0.as_ref()?;
        let npc = line(&playing.conversation, playing.line)?;
        let speaker = if npc.speaker.is_empty() || npc.speaker.eq_ignore_ascii_case("OWNER") {
            playing.owner_tag.clone()
        } else {
            npc.speaker.clone()
        };
        let replies = playing
            .replies
            .iter()
            .map(|r| {
                let words = talks.text(line(&playing.conversation, *r).map_or(u32::MAX, |l| l.text));
                if words.is_empty() {
                    "[Continue]".to_owned()
                } else {
                    words
                }
            })
            .collect();
        Some((speaker, talks.text(npc.text), replies))
    }
}

/// Whether a line's cut holds the replies back (cutscene.rs): until its timer, the line's cut's run
/// time less 0.3 s, or until it is skipped past its last marker (0x0068DC10).
#[derive(Resource, Default)]
pub struct RepliesHeld(pub bool);

/// A line the next conversation opened opens at, its conditions not asked (the remote control's
/// `talk` with a `line`: for trying a line deep in a conversation, a line's cut).
#[derive(Resource, Default)]
pub struct OpenAt(pub Option<u32>);

/// The conversations asked and not yet started (waiting on the game-mode controller's stack with the cuts', DAOLib
/// CUTSCENES.md "Who takes it"), let go with the world they were asked in (a load, the start menu: #245), or a request
/// asked in the world left (Jowan's wake-up, asked in the mage origin's tower while the opening cutscene played) is
/// taken in the world loaded, its owner's id another object's there.
/// That the engine's load drops the controller's waiting requests is inferred (#169): a request's owner is an object of
/// the module the load replaces.
pub fn let_go_requests(world: &mut World) {
    world.resource_mut::<ScriptWorld>().0.drop_conversations();
    world.resource_mut::<Messages<StartConversation>>().clear();
    world.resource_mut::<OpenAt>().0 = None;
}

pub(super) struct Playing {
    /// What the conversation's rules keep of it (core's `conversation::playing::Playing`): the line shown and its replies,
    /// the line's timer, the voice's end, the participants.
    pub(super) state: rules::playing::Playing,
    pub(super) conversation: Conversation,
    /// Its end action (ConversationEnd, 12003), run as it goes (`close`).
    pub(super) end: PlotCheck,
}

impl std::ops::Deref for Playing {
    type Target = rules::playing::Playing;
    fn deref(&self) -> &rules::playing::Playing {
        &self.state
    }
}

impl std::ops::DerefMut for Playing {
    fn deref_mut(&mut self) -> &mut rules::playing::Playing {
        &mut self.state
    }
}

impl Playing {
    /// A conversation taken by the mode (`GameModeDialog::AcceptData` 0x0068FDA0), at its opening line, before its enter plays
    /// it.
    pub(super) fn new(
        owner: u32,
        owner_tag: &str,
        file: &str,
        conversation: Conversation,
        line: u32,
        once: HashSet<u32>,
        slideshow: bool,
        end: PlotCheck,
    ) -> Self {
        Self {
            state: rules::playing::Playing::new(owner, owner_tag, file, line, once, slideshow),
            conversation,
            end,
        }
    }

    /// Whether the first reply offered is the empty "continue", by the talk tables (core's `Playing::first_reply_empty`).
    pub(super) fn first_reply_empty(&self, talks: &Talks) -> bool {
        self.state
            .first_reply_empty(&lines_of(&self.conversation), &|id| talks.text(id).is_empty())
    }
}

/// The conversation's end action (ConversationEnd, 12003): ConversationFile's EndScript (0x007EF010), EndScriptParameter
/// (0x007EF290), EndPlotGuid (0x007EEF90), EndPlotFlag (0x007EF190) and EndPlotTest (0x007EF210), the five fields a line's
/// action has, so run as one (`run_action`). With no 12003 struct: no script, no plot, flag 0, the test true, the
/// parameter 0 (0x007EF001, 0x007EF081, 0x007EF27F); a missing script is taken as empty (the engine reads a null there,
/// 0x007EF05B). Core's `ConversationFile::End()` (DAOLib #288) gives them with those defaults, through the shim.
pub(super) fn end_action(conversation: &Conversation) -> PlotCheck {
    conversation.end.clone()
}

/// The app's runner as the core's rules take it (`paragon_core::conversation::playing::Run`): the talk tables say whether a
/// string is empty, and the count of lines passed over comes back.
pub(super) fn with_run<R>(run: &mut Runner<'_>, rule: impl FnOnce(&mut rules::playing::Run<'_>) -> R) -> R {
    let talks = run.talks;
    let text_empty = |id: u32| talks.text(id).is_empty();
    let mut core = rules::playing::Run {
        world: &mut run.world.0,
        scripts: &mut *run.scripts,
        text_empty: &text_empty,
        owner: run.owner,
        passed: run.passed,
    };
    let answer = rule(&mut core);
    run.passed = core.passed;
    answer
}

/// The world an offer of the replies reads (`OfferReplies` 0x007F1A40 asks each reply's `IsLineAvailable`, whose conditions
/// run scripts and read plots), for the systems outside this module that offer them (cutscene.rs: a line cut's Skip and its
/// finish).
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ReplyWorld<'w> {
    install: Option<Res<'w, crate::world::level::Install>>,
    world: Option<ResMut<'w, ScriptWorld>>,
    cache: Option<ResMut<'w, ScriptCache>>,
    talks: Option<Res<'w, Talks>>,
}

impl ReplyWorld<'_> {
    /// `rule` run on the conversation's rules with its lines and this world; none where a resource is missing (an app with no
    /// install, which plays no conversation).
    fn with<R>(
        &mut self,
        playing: &mut Playing,
        rule: impl FnOnce(&mut rules::playing::Playing, &mut rules::playing::Run<'_>, &[Option<LineRef<'_>>]) -> R,
    ) -> Option<R> {
        let (Some(install), Some(world), Some(cache), Some(talks)) = (
            self.install.as_deref(),
            self.world.as_deref_mut(),
            self.cache.as_deref_mut(),
            self.talks.as_deref(),
        ) else {
            return None;
        };
        let mut scripts = Installed {
            install: &install.0,
            cache,
            talks: Some(talks),
        };
        let mut run = Runner {
            world,
            scripts: &mut scripts,
            talks,
            owner: playing.state.owner,
            passed: playing.state.passed,
        };
        let lines = lines_of(&playing.conversation);
        let state = &mut playing.state;
        Some(with_run(&mut run, |run| rule(state, run, &lines)))
    }
}

/// A dialogue gone (core's `Playing::close`: the mode's leave deletes the conversation, `~Conversation` 0x007F0F50): its end
/// action run, its participants released, dialogue mode left.
pub(super) fn close(run: &mut Runner<'_>, playing: &mut Playing) {
    let end = CheckRef(&playing.end);
    let state = &mut playing.state;
    with_run(run, |run| state.close(run, &end));
}

#[cfg(test)]
mod tests {

    use super::*;

    /// #245: a request waiting behind a cutscene (Jowan's wake-up, behind the tower's opening cutscene) is let go with the
    /// world it was asked in, not taken in the world a save brings.
    #[test]
    fn a_load_lets_the_waiting_conversations_go() {
        let mut world = World::new();
        world.insert_resource(ScriptWorld(paragon_core::world::World::default()));
        world.init_resource::<Messages<StartConversation>>();
        world.init_resource::<OpenAt>();
        let jowan = || StartConversation {
            owner: 221,
            other: paragon_core::scripting::value::OBJECT_INVALID,
            tag: "bhm100cr_jowan".into(),
            file: "bhm100_jowan".into(),
            forced: false,
        };
        let mut script = world.resource_mut::<ScriptWorld>();
        script.0.load_cutscene("cut".to_owned(), Vec::new());
        script.0.switch_mode_now();
        script.0.ask_conversation(paragon_core::gui::ConversationRequest {
            owner: 221,
            other: paragon_core::scripting::value::OBJECT_INVALID,
            tag: "bhm100cr_jowan".into(),
            file: "bhm100_jowan".into(),
            forced: false,
        });
        world.write_message(jowan());
        world.resource_mut::<OpenAt>().0 = Some(183);
        let_go_requests(&mut world);
        assert!(
            world
                .resource::<ScriptWorld>()
                .0
                .game_mode_controller
                .requests()
                .is_empty()
        );
        assert!(world.resource::<Messages<StartConversation>>().is_empty());
        assert_eq!(world.resource::<OpenAt>().0, None);
    }
}
