//! Barks: conversations played as floating text and voice over their speaker while the game goes on.
//!
//! The exe's `CAmbientDialogManager` (a singleton, 0x006FEF20) keeps one `AmbientDialogEntry` per owner (0x006FE200),
//! each owning its [`Conversation`]. [`AmbientDialogs`] is that manager, [`BarkEntry`] an entry. A bark is born two
//! ways: a conversation whose start line is ambient, or a dialogue reaching an ambient line, is handed over
//! (`StartAmbient` 0x006FF9E0); and a bark read from a save is made again.
//!
//! What happens, in order:
//! 1. **Birth** ([`AmbientDialogs::start_ambient`]): the owner's earlier barks ended, an entry made and stamped with
//!    the game's clock, then the line the conversation reached played ([`Conversation::play_ambient_line`]).
//! 2. **A line asked for** ([`AmbientDialogs::request_line`], `RequestLine` 0x006FFAA0 -> `Arm` 0x006FF190): refused
//!    while its speaker is in the running dialogue, or when a newer bark involves that speaker (an older one is ended);
//!    armed only when the speaker is in the controlled creature's area within [`BARK_RANGE`]; an armed line plays at
//!    once (its resources are read synchronously): 7 seconds, or 2 and then the voice's end once a voice starts, its
//!    floating text, its gesture, the speaker and listener turned to each other (`PlayLine` 0x006FE4A0). The host plays
//!    it ([`BarkEvent::Play`]).
//! 3. **Each frame** ([`AmbientDialogs::update`], `Update` 0x006FF570, from every mode's base update): only while the
//!    game is not paused and the mode is explore or combat; a playing entry's timer runs down, and at 0, its voice
//!    done, the walk takes the first available reply by itself and plays its first available NPC child; a walk that
//!    ends ends the entry. Then the barks read from a save are made again.
//! 4. **The end** ([`AmbientDialogs::end_entry`], `EndEntry` 0x006FF020): text and voice stopped, look-ats cleared, the
//!    entry taken out, its conversation deleted, so its end action runs then ([`Conversation::end`]). `Clear`
//!    (0x006FF8E0) ends the entries of an object, or all.
//! 5. **Save and load** ([`AmbientDialogs::write_to_save`], [`AmbientDialogs::read_from_save`]): each entry's owner,
//!    speaker, conversation name and current line's text strref; made again at the line with that text.

mod entry;
mod rules;

pub use entry::{
    BARK_SECONDS, BarkEntry, BarkEvent, BarkPlay, BarkSave, BarkTick, VOICED_BARK_SECONDS, bark_tick,
    end_entry_look_ats, play_line_look_ats, restore_order,
};
pub use rules::{
    ActiveBark, BARK_RANGE, BarkBuckets, BarkClear, Request, arm_ambient_dialog, bark_of, near_hero,
    speaker_in_dialogue,
};

use super::file::FileLine;
use super::walk::{Conversation, Played, Talk};
use crate::game::combat::is_creature;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// The bark manager (`CAmbientDialogManager`).
#[derive(Default)]
pub struct AmbientDialogs {
    entries: Vec<BarkEntry>,
    /// The buckets of the map of entries, which give the order `Clear`, `Arm`, the update and the save walk it in.
    buckets: BarkBuckets,
    /// The gate was shut at the last update (+0).
    gate_was_shut: bool,
    /// Barks read from a save, waiting to be made again (+0x34), in the order they are taken.
    saved: Vec<BarkSave>,
    /// What the host is to do, in order.
    events: Vec<BarkEvent>,
    /// Reusable scratch buffer for map-ordered owner iteration during per-frame updates.
    order_buf: Vec<u32>,
}

impl AmbientDialogs {
    /// The entries under way, in the order they were made.
    pub fn entries(&self) -> &[BarkEntry] {
        &self.entries
    }

    /// Whether any bark events are queued for the host to drain.
    pub fn has_events(&self) -> bool {
        !self.events.is_empty()
    }

    pub fn entry(&self, owner: u32) -> Option<&BarkEntry> {
        self.entries.iter().find(|e| e.owner == owner)
    }

    fn entry_mut(&mut self, owner: u32) -> Option<&mut BarkEntry> {
        self.entries.iter_mut().find(|e| e.owner == owner)
    }

    /// What the host is to do since the last call.
    pub fn take_events(&mut self) -> Vec<BarkEvent> {
        std::mem::take(&mut self.events)
    }

    /// The line's voice started (`PlayVoice` succeeded, 0x006FE72E): the line stays 2 seconds and then its voice's
    /// length.
    pub fn voice_started(&mut self, owner: u32) {
        if let Some(e) = self.entry_mut(owner) {
            e.timer = VOICED_BARK_SECONDS;
            e.voiced = true;
        }
    }

    /// `StartAmbient` (0x006FF9E0) for a conversation that has become a bark at `line`: the owner's barks ended
    /// (`Clear(owner, 0, 0)`), a new entry made at the game's clock and put in the map, then the rest of the line
    /// played (`PlayLine` from 0x007F206E). Its answer is not the entry's: a line refused leaves the entry, which the
    /// next running update advances. The sound project's flag (+0x2D) is not held: Paragon reads a line's voice
    /// synchronously.
    ///
    /// The clears the world asked for before ([`Self::clear_asked`]) are done first: each is synchronous in the exe
    /// (`ClearAmbientDialogs` 0x006510F0, `BindParticipant`'s at 0x007F1EBA), so none reaches an entry made after it,
    /// as a dialogue's line action clearing the barks before the walk turns the dialogue into one.
    pub fn start_ambient(&mut self, talk: &mut Talk<'_>, mut conversation: Conversation, line: u32) {
        self.clear_asked(talk);
        let owner = conversation.owner();
        self.clear(talk, BarkClear::of(owner, false));
        self.buckets.insert(self.entries.len());
        self.entries
            .push(BarkEntry::ambient_dialog_entry(owner, talk.world.clock().now));
        conversation.play_ambient_line(talk, line, self);
        self.put_back(talk, conversation);
    }

    /// A conversation given back to its entry after one of its lines was played; one whose entry ended meanwhile is
    /// deleted.
    fn put_back(&mut self, talk: &mut Talk<'_>, conversation: Conversation) {
        match self
            .entries
            .iter_mut()
            .find(|e| e.owner == conversation.owner() && e.conversation.is_none())
        {
            Some(e) => e.conversation = Some(conversation),
            None => conversation.end(talk),
        }
    }

    /// `RequestLine` (0x006FFAA0): the owner's entry asked for the line `line` of `file`, said by `speaker` to
    /// `listener`. No entry, or `Arm` (0x006FF190, [`arm_ambient_dialog`]) refusing it, answers false; the entries
    /// `Arm` ended on the way stay ended (`EndEntry(other, 1)` at 0x006FF32A). Armed, the line plays now
    /// ([`Self::play_armed`]); armed or not, true.
    pub(super) fn request_line(
        &mut self,
        talk: &mut Talk<'_>,
        owner: u32,
        speaker: u32,
        listener: u32,
        line: u32,
        l: &FileLine,
        voice_bank: &str,
    ) -> bool {
        let Some(started) = self.entry(owner).map(|e| e.started) else {
            return false;
        };
        if speaker_in_dialogue(talk.world, speaker) {
            return false;
        }
        let near = if self.entries.len() == 1 {
            near_hero(talk.world, speaker)
        } else {
            let mut others: Vec<(u32, usize)> = self
                .entries
                .iter()
                .enumerate()
                .filter_map(|(i, e)| (e.owner != owner).then_some((e.owner, i)))
                .collect();
            if others.len() > 1 {
                others.sort_by_key(|&(other_owner, _)| (self.buckets.bucket(other_owner), other_owner));
            }
            let mut stopped = Vec::new();
            let mut refused = false;
            for (other_owner, idx) in others {
                let other = &self.entries[idx];
                if !other.involves(speaker) {
                    continue;
                }
                if other.started >= started {
                    refused = true;
                    break;
                }
                stopped.push(other_owner);
            }
            let near = (!refused).then(|| near_hero(talk.world, speaker));
            for other_owner in stopped {
                self.end_entry(talk, other_owner, true);
            }
            match near {
                Some(near) => near,
                None => return false,
            }
        };
        if !near {
            return true;
        }
        if let Some(e) = self.entry_mut(owner) {
            e.speaker = speaker;
            e.listener = listener;
            e.line = Some(line);
        }
        self.play_armed(talk.world, owner, l, voice_bank);
        true
    }

    /// `CAmbientDialogManager::PlayLine` (0x006FE4A0), the entry ready: its timer 7 seconds (0x006FE501), the line's
    /// RevertAnim kept (+0x24, 0x006FE7C8), the host told to play the voice, the text and the gesture, and the speaker
    /// and listener turned to each other.
    fn play_armed(&mut self, world: &mut World, owner: u32, l: &FileLine, voice_bank: &str) {
        let Some(e) = self.entry_mut(owner) else { return };
        e.timer = BARK_SECONDS;
        e.voiced = false;
        e.revert_animation = l.revert_animation;
        let (speaker, listener) = (e.speaker, e.listener);
        let speaks = is_creature(world, speaker);
        self.events.push(BarkEvent::Play(BarkPlay {
            owner,
            speaker,
            speaks,
            text: l.text,
            voice_bank: voice_bank.to_owned(),
            no_vo_in_game: l.no_vo_in_game,
            animation: l.animation,
        }));
        play_line_look_ats(world, speaker, listener);
    }

    /// `EndEntry(owner, cancelFade)` (0x006FF020): the floating text and the voice stopped (the host's), the look-ats
    /// of the owner and its conversation's other party cleared, the entry taken out of the map, then its conversation
    /// deleted, so its end action runs.
    pub fn end_entry(&mut self, talk: &mut Talk<'_>, owner: u32, cancel_fade: bool) {
        let Some(at) = self.entries.iter().position(|e| e.owner == owner) else {
            return;
        };
        let entry = self.entries.remove(at);
        self.events.push(BarkEvent::Ended { owner, cancel_fade });
        let other = entry.conversation.as_ref().map_or(OBJECT_INVALID, Conversation::other);
        end_entry_look_ats(talk.world, owner, other);
        if let Some(conversation) = entry.conversation {
            conversation.end(talk);
        }
    }

    /// `Clear(id, all, cancelFade)` (0x006FF8E0): the entries it takes ([`BarkClear::ended`]) ended in the map's order.
    pub fn clear(&mut self, talk: &mut Talk<'_>, clear: BarkClear) {
        if self.entries.is_empty() {
            return;
        }
        let of = clear.of;
        if self.entries.len() == 1 {
            let e = &self.entries[0];
            if of.is_none_or(|id| e.involves(id)) {
                let owner = e.owner;
                self.end_entry(talk, owner, clear.cancel_fade);
            }
            return;
        }
        let mut owners: Vec<u32> = self
            .entries
            .iter()
            .filter(|e| of.is_none_or(|id| e.involves(id)))
            .map(|e| e.owner)
            .collect();
        if owners.len() > 1 {
            owners.sort_by_key(|&owner| (self.buckets.bucket(owner), owner));
        }
        for owner in owners {
            self.end_entry(talk, owner, clear.cancel_fade);
        }
    }

    /// The clears the world asked for (`BarkClears`: ClearAmbientDialogs, an object destroyed, a creature taken
    /// out of its area, a cut's first bind of a participant), each in turn, paused or not: `Clear` is its callers', not
    /// the update's.
    pub fn clear_asked(&mut self, talk: &mut Talk<'_>) {
        if talk.world.bark_clears_mut().0.is_empty() {
            return;
        }
        for clear in std::mem::take(&mut talk.world.bark_clears_mut().0) {
            self.clear(talk, clear);
        }
    }

    /// `CAmbientDialogManager::Update` (0x006FF570). The gate is "not paused, and a mode whose barks run" (explore and
    /// combat: their slot 21). Shut, the first such update zeroes every entry's timer (`ResetEntryTimers` 0x006FE8A0)
    /// and nothing runs. Open, each entry still present, in the map's order, has its frame ([`bark_tick`]); a line over
    /// is told to the host, then `Advance(-1)` takes the first available reply and its first available NPC child is
    /// played; a walk that ends ends the entry (`EndEntry(owner, 0)`). Then the barks read from a save are made again.
    /// `voice_done` answers, for an entry's owner, whether its line's voice has finished (none for a line without one).
    pub fn update(&mut self, talk: &mut Talk<'_>, dt: f32, voice_done: &dyn Fn(u32) -> Option<bool>) {
        let running = !talk.world.paused() && talk.world.game_mode_controller().mode().ambient_barks();
        if !running {
            if !std::mem::replace(&mut self.gate_was_shut, true) {
                self.entries.iter_mut().for_each(|e| e.timer = 0.0);
            }
            return;
        }
        self.gate_was_shut = false;
        match self.entries.len() {
            0 => {}
            1 => {
                let owner = self.entries[0].owner;
                self.tick_owner(talk, owner, dt, voice_done);
            }
            _ => {
                let mut order = std::mem::take(&mut self.order_buf);
                order.clear();
                order.extend(self.entries.iter().map(|e| e.owner));
                order.sort_by_key(|&owner| (self.buckets.bucket(owner), owner));
                for &owner in &order {
                    self.tick_owner(talk, owner, dt, voice_done);
                }
                order.clear();
                self.order_buf = order;
            }
        }
        self.remake_saved(talk);
    }

    /// Run one frame for a single bark owner during [`Self::update`].
    fn tick_owner(&mut self, talk: &mut Talk<'_>, owner: u32, dt: f32, voice_done: &dyn Fn(u32) -> Option<bool>) {
        let voice = voice_done(owner);
        let Some(e) = self.entry_mut(owner) else { return };
        let revert = match bark_tick(e, dt, voice) {
            BarkTick::Advance { revert } => revert,
            BarkTick::Wait => return,
        };
        let speaker = e.speaker;
        let Some(mut conversation) = e.conversation.take() else {
            return;
        };
        self.events.push(BarkEvent::LineOver {
            owner,
            revert: revert.then_some(speaker),
        });
        let played = match conversation.advance(talk, None) {
            Some(next) => conversation.play(talk, next, None, self),
            None => Played::Ends,
        };
        self.put_back(talk, conversation);
        if played == Played::Ends {
            self.end_entry(talk, owner, false);
        }
        // What this entry's actions asked to clear, done before the next entry runs, as the exe's synchronous
        // `Clear`.
        self.clear_asked(talk);
    }

    /// The barks read from a save made again (`Update` 0x006FF570, its tail): each conversation opened for the saved
    /// owner with the saved speaker as its other party (`Open(owner, speaker, name)` 0x006FF865), started at the line
    /// of the saved text (+0x40), and its start line played, which makes it a bark. Waits while an owner is not in the
    /// world yet.
    fn remake_saved(&mut self, talk: &mut Talk<'_>) {
        if self.saved.is_empty() || self.saved.iter().any(|b| talk.world.get(b.owner).is_none()) {
            return;
        }
        for saved in std::mem::take(&mut self.saved) {
            let Some(file) = talk.files.open(&saved.conversation) else {
                continue;
            };
            let mut conversation = Conversation::open(file, saved.owner, saved.speaker);
            conversation.start_at_text(saved.line_text);
            if let Played::BecameBark { line } = conversation.play_start_line(talk, None, self) {
                self.start_ambient(talk, conversation, line);
            }
        }
    }

    /// `WriteToSave` (0x006FE900): each entry, in the map's order, as its owner, speaker, conversation name and current
    /// line's text strref (list 16530).
    pub fn write_to_save(&self) -> Vec<BarkSave> {
        let mut entries: Vec<&BarkEntry> = self.entries.iter().collect();
        if entries.len() > 1 {
            entries.sort_by_key(|e| (self.buckets.bucket(e.owner), e.owner));
        }
        entries
            .into_iter()
            .map(|e| BarkSave {
                owner: e.owner,
                speaker: e.speaker,
                conversation: e
                    .conversation
                    .as_ref()
                    .map_or_else(String::new, |c| c.file().name.clone()),
                line_text: e.line_text(),
            })
            .collect()
    }

    /// `ReadFromSave` (0x006FED90): the barks of the save queued to be made again, in the order the update takes them
    /// ([`restore_order`]). The barks under way are let go with the world they ran in, their end actions not run (the
    /// load's `Clear`, `ResetWorldForLoad` 0x006C5E40, runs them on the world being replaced, which Paragon no longer
    /// holds).
    pub fn read_from_save(&mut self, saved: &[BarkSave]) {
        for e in std::mem::take(&mut self.entries) {
            self.events.push(BarkEvent::Ended {
                owner: e.owner,
                cancel_fade: false,
            });
        }
        self.saved = restore_order(saved.len())
            .into_iter()
            .map(|i| saved[i].clone())
            .collect();
    }
}
