//! `SoundDuck` and `SoundManager::UpdateDucking`: the duck orders, their envelopes and the ducks running.

use crate::audio::categories::ALL_CATEGORIES;
use crate::audio::categories::set_category;
use crate::audio::categories::set_paused_categories;
use crate::audio::event_properties::decibels_to_gain;
use crate::audio::mixer::DUCK_PREFIX;
use crate::audio::mixer::order_rest;
use crate::audio::mixer::past_comma;
use crate::audio::mixer::without_spaces;
use crate::audio::music_ducks::MusicDucks;
use crate::gui::GameMode;

// --- The ducking (SoundDuck 0x005B6270, SoundManager::UpdateDucking 0x005BD220, MusicController::UpdateDucks 0x005BCCD0) ---
//
// A duck is an order in an event's parameter names, `#duck:<category>,<attack ms>,<hold ms>,<release ms>,<dB>`, taken
// as the event's instance is made; while the event plays its category's gain goes down to 10^(dB/20) over the attack
// (1 - (1 - G)·t/A), holds there while the event plays and for the hold after it stops, then comes back over the
// release (G + (1 - G)·t/R); starting the event again (`SoundDuck::OnStart` 0x005B6240) goes back to the attack from 0
// only from the release or the end: in the attack it goes on, in the hold it holds on from 0. Of several ducks on a
// category the smallest gain wins (0x005C3A80). The host says which sources play (the engine's events by the mode and the
// pause, the music's, the voices'); [`Ducking`] keeps their envelopes by the host's key.

/// One `#duck:` order.
#[derive(Clone, Debug, PartialEq)]
pub struct DuckOrder {
    pub category: String,
    pub attack: f32,
    pub hold: f32,
    pub release: f32,
    pub gain: f32,
}

/// A `#duck:` order of an event's parameter name (`SoundEventInstance::ParseEventParameters` 0x005B9750). The order's rest
/// ([`order_rest`]) before its first comma, its spaces removed (0x005B98BB, 0x005B9922), is the category (the whole rest where
/// it has no comma: `Left` with `Find`'s -1, which `ECString::Left` 0x004C30F0 clamps to the length). Each of the attack, hold and release
/// (+0x24, +0x28, +0x2C) is then the number the rest past the next comma starts with (`ForScript_StringToFloat` 0x004C09D0,
/// [`crate::scripting::strings::wcstod_f32`]) times 0.001 to seconds, and the dB after them (+0x1C) a gain by `Audio::DecibelsToGain`
/// (0x005B6110, [`decibels_to_gain`]); where a comma is missing the rest is kept and read again (`past_comma`), so the last
/// number present stands for those after it. An order with a negative release, hold or attack, or a gain outside 0 to 1, is
/// dropped, not kept on the instance (the tests at 0x005B9B24..0x005B9B50, the record deleted and the project's name logged
/// instead of the `push_back` into +0x78).
///
/// The optional sixth field, the duck's pitch (+0x20, which `SoundDuck::Update` 0x005B6270 ramps and `SetCategory` 0x005C3A80
/// keeps the largest of), is not kept: of the game's events only `audio_categories/CustomDucking/TestDuck` has one, and nothing
/// in the exe plays it (DAOLib dev/AUDIO.md, "What each does"), so no duck the game makes moves a pitch.
pub fn parse_duck_order(name: &str) -> Option<DuckOrder> {
    let rest = order_rest(name, DUCK_PREFIX)?;
    let category = without_spaces(rest.find(',').map_or(rest, |cut| &rest[..cut]));
    let attack_field = past_comma(rest);
    let hold_field = past_comma(attack_field);
    let release_field = past_comma(hold_field);
    let db_field = past_comma(release_field);
    let order = DuckOrder {
        category: category.to_ascii_lowercase(), // empty: every category (0x005C3A90)
        attack: crate::scripting::strings::wcstod_f32(attack_field) * MS_TO_SECONDS,
        hold: crate::scripting::strings::wcstod_f32(hold_field) * MS_TO_SECONDS,
        release: crate::scripting::strings::wcstod_f32(release_field) * MS_TO_SECONDS,
        gain: decibels_to_gain(crate::scripting::strings::wcstod_f32(db_field)),
    };
    let refused = order.release < 0.0 || order.hold < 0.0 || order.attack < 0.0 || order.gain > 1.0 || order.gain < 0.0;
    (!refused).then_some(order)
}

/// The float 0.001 the parse multiplies a duck's attack, hold and release by, milliseconds to seconds: the exe's is the
/// double at 0x00AE7118 (`FMUL` at 0x005B997B, 0x005B99E1 and 0x005B9A47; the music delay's at 0x005B9FD9), which holds
/// this float widened, and the product of two floats is exact in a double, so the float product rounds to the same float.
pub(super) const MS_TO_SECONDS: f32 = 0.001;

/// A duck's stage (+0x40; the exe's idle stage 0 is not kept: a duck is made and started at once).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DuckStage {
    Attack,
    /// Held at the gain; the hold is counted only once the event has stopped.
    Hold,
    Release,
    /// Released (the exe's stage 4): over until the event starts again.
    Finished,
}

/// An order's envelope (0x005B6270).
#[derive(Clone, Debug)]
pub struct DuckEnvelope {
    pub order: DuckOrder,
    pub stage: DuckStage,
    /// The stage's timer (+0x34).
    t: f32,
    /// The event has stopped (+0x44): set by `SoundDuck::OnStop` (0x005B6230, called from `SoundEventInstance::OnStop`
    /// at 0x005B9295), cleared by `OnStart`.
    stopped: bool,
    /// The gain it gives now (+0x38).
    gain: f32,
}

impl DuckEnvelope {
    pub fn new(order: DuckOrder) -> Self {
        Self {
            order,
            stage: DuckStage::Attack,
            t: 0.0,
            stopped: false,
            gain: 1.0,
        }
    }

    /// `SoundDuck::OnStart` (0x005B6240): the stopped flag is cleared and the timer zeroed unless it is attacking (0x005B624A); a
    /// release or a finished duck goes to the attack (0x005B6254, 0x005B6258, 0x005B625D), a hold stays a hold.
    pub fn on_start(&mut self) {
        self.stopped = false;
        if self.stage != DuckStage::Attack {
            self.t = 0.0;
        }
        self.stage = match self.stage {
            DuckStage::Attack | DuckStage::Release | DuckStage::Finished => DuckStage::Attack,
            DuckStage::Hold => DuckStage::Hold,
        };
    }

    /// Steps it by dt with the event playing or not (not playing: `SoundDuck::OnStop` 0x005B6230 has set the stopped
    /// flag); its gain now, or none once released.
    pub fn step(&mut self, dt: f32, playing: bool) -> Option<f32> {
        if !playing {
            self.stopped = true;
        }
        self.update(dt);
        (self.stage != DuckStage::Finished).then_some(self.gain)
    }

    /// `SoundDuck::Update` (0x005B6270): one step of the stage's timer, at most one change of stage, the timer zeroed by
    /// each; true as the release ends.
    /// - the attack (0x005B6327): gain 1 - (1 - G)·t/A; past the attack (t > A, 0x005B6363) it holds at G from 0;
    /// - the hold (0x005B62EE): its timer runs only once the event has stopped; at the hold (t >= H, 0x005B6311) the
    ///   release begins from 0, the gain still G;
    /// - the release (0x005B628A): gain G + (1 - G)·t/R; past the release (t > R, 0x005B62CF) it is over at gain 1
    ///   (0x005B62D8);
    /// - over: nothing.
    pub fn update(&mut self, dt: f32) -> bool {
        let o = &self.order;
        match self.stage {
            DuckStage::Attack => {
                self.t += dt;
                self.gain = 1.0 - self.t * (1.0 - o.gain) / o.attack;
                if o.attack < self.t {
                    self.stage = DuckStage::Hold;
                    self.gain = o.gain;
                    self.t = 0.0;
                }
                false
            }
            DuckStage::Hold => {
                if self.stopped {
                    self.t += dt;
                    if o.hold <= self.t {
                        self.stage = DuckStage::Release;
                        self.t = 0.0;
                    }
                }
                false
            }
            DuckStage::Release => {
                self.t += dt;
                self.gain = o.gain + self.t * (1.0 - o.gain) / o.release;
                if o.release < self.t {
                    self.stage = DuckStage::Finished;
                    self.gain = 1.0;
                    return true;
                }
                false
            }
            DuckStage::Finished => false,
        }
    }
}

/// The event played through the death mode (the string at 0x00AFEFB0).
pub const ON_DEATH: &str = "audio_categories/ducking/OnDeath";
/// The event played through a conversation and a cutscene, one for both (the string at 0x00AFEFF8).
pub const ON_CUTSCENE: &str = "audio_categories/ducking/OnCutscene";
/// The event played through a load (the string at 0x00AFEF60).
pub const ON_GAME_LOADING: &str = "audio_categories/ducking/OnGameLoading";
/// The pause's ducking event (`CClientExoApp::SetPaused` 0x005D6740, the string at 0x00B004E0; [`Ducking::set_paused`]).
pub const ON_GAME_PAUSE: &str = "audio_categories/ducking/OnGamePause";
/// The event a movie plays as it is asked for (the string at 0x00B11538, `ForScript_PlayMovie` 0x006DC680's PUSH at 0x006DC6D5).
pub const ON_MOVIE: &str = "audio_categories/ducking/OnMovie";

/// The marker in an `audio_categories` event's path naming the category it ducks for (the string
/// `LoadCategoryDuckingEvents` 0x005BCF60 finds in each path).
const CATEGORY_DUCKING: &str = "/CategoryDucking/";

/// The category ducking events (the sound manager's map at +0xF4): one event a category, played while one or more
/// sounds of that category are started; what it ducks are its own `#duck:` orders.
///
/// What happens, in order: the events are found once, as the manager starts (`LoadCategoryDuckingEvents` 0x005BCF60);
/// each sound's start raises its category's count (`SoundEventInstance::Start` 0x005BAE7E, once the event plays) and each
/// stop lowers it (`SoundEventInstance::Stop` 0x005B93D0, whether the sound still played or not, the destructor's stop
/// too); each frame (`SoundManager::UpdateDucking` 0x005BD486..0x005BD52C) an event whose count is 1 or more is started
/// and one whose count is below 1 stopped.
///
/// The count is the exe's: a sound stopped by a script and then deleted by the manager is stopped twice and lowers it
/// twice, so the count can fall below 0 and a later sound of the category then plays without its ducking.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CategoryDucking {
    events: Vec<CategoryDuckingEvent>,
}

/// One category's event and its count of started sounds (the map's value, +0x4 of the pair).
#[derive(Clone, Debug, PartialEq)]
struct CategoryDuckingEvent {
    category: String,
    path: String,
    count: i32,
}

impl CategoryDucking {
    /// `LoadCategoryDuckingEvents` (0x005BCF60) over the event paths of the `audio_categories` project: each path holding
    /// [`CATEGORY_DUCKING`] past its first character is the event of the category that follows it, as the project spells
    /// it. A category named twice keeps its first event (`std::map::insert` leaves a key it holds).
    pub fn load<'a>(paths: impl IntoIterator<Item = &'a str>) -> Self {
        let mut events: Vec<CategoryDuckingEvent> = Vec::new();
        for path in paths {
            let Some(at) = path.find(CATEGORY_DUCKING).filter(|&at| at > 0) else {
                continue;
            };
            let category = &path[at + CATEGORY_DUCKING.len()..];
            if events.iter().any(|e| e.category == category) {
                continue;
            }
            events.push(CategoryDuckingEvent {
                category: category.to_owned(),
                path: path.to_owned(),
                count: 0,
            });
        }
        Self { events }
    }

    /// A sound of `category` (as its project spells it) started and playing (0x005BAE7E).
    pub fn started(&mut self, category: &str) {
        if let Some(event) = self.events.iter_mut().find(|e| e.category == category) {
            event.count += 1;
        }
    }

    /// A sound of `category` stopped (0x005B93D0).
    pub fn stopped(&mut self, category: &str) {
        if let Some(event) = self.events.iter_mut().find(|e| e.category == category) {
            event.count -= 1;
        }
    }

    /// The events that play this frame: each whose category has 1 or more sounds started (0x005BD4A0).
    pub fn sounding(&self) -> impl Iterator<Item = &str> {
        self.events.iter().filter(|e| e.count >= 1).map(|e| e.path.as_str())
    }
}

/// The ducks running, by their source (the host's key: an instance of the manager's ducking events by its number, a
/// voice), each with its envelopes.
#[derive(Debug)]
pub struct Ducking<K> {
    running: std::collections::HashMap<K, (bool, Vec<DuckEnvelope>)>,
    pub music: MusicDucks,
    /// The mode `update_ducking` last ran with (+0x60, the manager's mode before this frame's: 0x005BD8C5); before any, the
    /// mode the mixer's own starts at.
    last_mode: GameMode,
    /// The game's pause flag (`CClientExoApp` +0xD8) as [`Ducking::set_paused`] last saw it: the host's world keeps the flag
    /// itself, and its change is what the sounds are made at.
    game_paused: bool,
}

impl<K> Default for Ducking<K> {
    fn default() -> Self {
        Self {
            running: std::collections::HashMap::new(),
            music: MusicDucks::default(),
            last_mode: GameMode::default(),
            game_paused: false,
        }
    }
}

impl<K: Eq + std::hash::Hash + Clone> Ducking<K> {
    /// `SoundManager::UpdateDucking` (0x005BD220), with the frame's mode (+0x5C), the music's track sounding and its options
    /// gain. Only as the mode changes from the last frame's (+0x60, 0x005BD265):
    /// - the mode entered plays its event (the table at 0x005BD618): `OnDeath` for death (2, 0x005BD30D), `OnCutscene` for a
    ///   conversation (4) unless it comes from a cutscene (0x005BD286) and for a cutscene (5) unless it comes from a
    ///   conversation (0x005BD2CB), `OnGameLoading` for a load (9, 0x005BD33E); no other mode has one;
    /// - then the mode left stops its own (the table at 0x005BD638): `OnDeath` (0x005BD3FF), `OnCutscene` unless the other
    ///   of the two is entered (0x005BD39C, 0x005BD3CF), `OnGameLoading` (0x005BD433).
    ///
    /// A play is a new instance with its own ducks (`ForScript_PlaySound` 0x005BC7F0), a stop ends every instance of the
    /// event (`ForScript_StopSound` 0x005BA100), whose ducks then hold and release on their own. Then, every frame, the
    /// music's ducks ([`MusicDucks::update_ducks`], 0x005BD481). The rest of the frame is [`Ducking::step`].
    ///
    /// Then the category ducking events (0x005BD486..0x005BD52C) are the host's to play while [`CategoryDucking::sounding`]
    /// names them, as the sources it hands [`Ducking::step`].
    pub fn update_ducking(&mut self, mode: GameMode, track: Option<&str>, music_gain: f32) {
        let last = std::mem::replace(&mut self.last_mode, mode);
        if last != mode {
            let entered = match mode {
                GameMode::Dead => Some(ON_DEATH),
                GameMode::Dialog if last != GameMode::Cutscene => Some(ON_CUTSCENE),
                GameMode::Cutscene if last != GameMode::Dialog => Some(ON_CUTSCENE),
                GameMode::Loading => Some(ON_GAME_LOADING),
                _ => None,
            };
            if let Some(path) = entered {
                self.music.play_sound(path);
            }
            let left = match last {
                GameMode::Dead => Some(ON_DEATH),
                GameMode::Dialog if mode != GameMode::Cutscene => Some(ON_CUTSCENE),
                GameMode::Cutscene if mode != GameMode::Dialog => Some(ON_CUTSCENE),
                GameMode::Loading => Some(ON_GAME_LOADING),
                _ => None,
            };
            if let Some(path) = left {
                self.music.stop_sound(path);
            }
        }
        self.music.update_ducks(track, music_gain);
    }

    /// `CClientExoApp::SetPaused` (0x005D6740), what it does to the sound once the pause is let (the flag itself, the
    /// training mode's refusal and the clocks are [`crate::world::World::set_paused`]'s): given the game's flag and the mode it is
    /// in, nothing where the flag is as it was (0x005D677A). The sounds are made at the change, not held by the state:
    /// - a pause in explore, combat, death, a conversation or a cutscene (modes 0, 1, 2, 4, 5: 0x005D67FC..0x005D6812) plays
    ///   `OnGamePause` (`ForScript_PlaySound` at 0x005D683C: a new instance with its own ducks, as the modes' events are
    ///   played by [`Ducking::update_ducking`]), and in the GUI mode (3, 0x005D684E) holds the speech categories; in any
    ///   other mode it does neither;
    /// - an unpause, whatever the mode then is, stops every instance of `OnGamePause` (`ForScript_StopSound` at
    ///   0x005D691D) and lets the speech go.
    ///
    /// So a pause held into another mode (a screen opened over the player's pause, whose own `SetPaused(1)` changes
    /// nothing) keeps its duck until the unpause, and one begun in a screen starts none on the way back. The answer is the
    /// categories and the flag for the host to give `SoundManager::SetCategoryPaused` ([`set_paused_categories`]).
    ///
    /// Left: the `UserPaused` attribute (+0xE8, set to byPlayer at 0x005D69FA), which only a binding reads, and the
    /// paused ticks (+0xF8 and +0xFC, 0x005D6A07 and 0x005D6A1D), which only the shutdown telemetry (0x005D5640) reads.
    pub fn set_paused(&mut self, paused: bool, mode: GameMode) -> Option<(&'static [&'static str], bool)> {
        if self.game_paused == paused {
            return None;
        }
        self.game_paused = paused;
        if !paused {
            self.music.stop_sound(ON_GAME_PAUSE);
        } else if matches!(
            mode,
            GameMode::Explore | GameMode::Combat | GameMode::Dead | GameMode::Dialog | GameMode::Cutscene
        ) {
            self.music.play_sound(ON_GAME_PAUSE);
        }
        set_paused_categories(paused, mode)
    }

    /// Whether the source has ducks (playing, or released and kept for its next start).
    pub fn is_running(&self, source: &K) -> bool {
        self.running.contains_key(source)
    }

    /// Whether the source's event was playing at the last step.
    pub fn is_playing(&self, source: &K) -> bool {
        self.running.get(source).is_some_and(|(playing, _)| *playing)
    }

    /// A source started (again): its orders from its event, the attack from 0 (0x005B9170 → 0x005B6240). A duck the event
    /// already made is restarted by `OnStart`; else the orders are made as the instance is (`orders`, asked only then).
    /// How many envelopes it has.
    pub fn start(&mut self, source: K, orders: impl FnOnce() -> Vec<DuckOrder>) -> usize {
        let envelopes: Vec<DuckEnvelope> = match self.running.remove(&source) {
            Some((_, mut old)) if !old.is_empty() => {
                old.iter_mut().for_each(DuckEnvelope::on_start);
                old
            }
            _ => orders().into_iter().map(DuckEnvelope::new).collect(),
        };
        let count = envelopes.len();
        self.running.insert(source, (true, envelopes));
        count
    }

    /// The end of `SoundManager::UpdateDucking` (0x005BD52E..0x005BD5D2): every category's duck back to 1 (`SetCategory` of
    /// the empty name with gain 1, 0x005BD56C), then each instance's ducks updated by dt
    /// (`SoundEventInstance::UpdateDucks` 0x005B90E0, called at 0x005BD5C8), the sources in `on` playing and the others
    /// stopped; each duck's gain stored by [`set_category`] (0x005C3A80): of several ducks on a category the smallest gain
    /// wins. The frame's gains by category.
    ///
    /// `SoundEventInstance::UpdateDucks` (0x005B90E0, daodecomp SoundManager.cpp) stores every duck of every live instance
    /// each frame, a finished one too (its gain 1 and pitch 0 from the release's end, `SoundDuck::Update` 0x005B6270), the
    /// instances in the manager's order (+0xAC, appended at their start). Here the sources are walked in no kept order and a
    /// finished duck stores nothing: the same frame, as a named category keeps the smaller gain whatever the order and a
    /// stored 1 lowers nothing. They would differ only for a duck with no category name, which writes over every category;
    /// none of the install's 7,880 `#duck:` orders has an empty category (a census of every `.fev`).
    pub fn step(&mut self, on: &[K], dt: f32) -> std::collections::HashMap<String, f32> {
        let mut gains: std::collections::HashMap<String, f32> = std::collections::HashMap::new();
        set_category(&mut gains, ALL_CATEGORIES, 1.0); // 0x005BD56C
        self.running.retain(|source, (playing, envelopes)| {
            *playing = on.contains(source);
            let still = *playing;
            // A released duck stays (its stage 4) for the event's next start to revive.
            for e in envelopes.iter_mut() {
                if let Some(g) = e.step(dt, still) {
                    set_category(&mut gains, &e.order.category, g);
                }
            }
            still || envelopes.iter().any(|e| e.stage != DuckStage::Finished)
        });
        gains
    }
}

#[cfg(test)]
mod ducking_tests {
    use super::*;
    use crate::audio::music_ducks::stop_sound_matches;
    use crate::audio::tests_support::Source;
    use crate::audio::tests_support::ducking_after;

    #[test]
    fn an_order_reads_as_the_engine_parses_it() {
        let o = parse_duck_order("#duck:music, 1000,0,2000,-6").unwrap();
        assert_eq!(o.category, "music");
        assert!((o.attack - 1.0).abs() < 1e-6 && o.hold == 0.0 && (o.release - 2.0).abs() < 1e-6);
        assert!((o.gain - 0.501_187).abs() < 1e-4);
        assert_eq!(parse_duck_order("#duck:ambient,500,0,1000,-60").unwrap().gain, 0.0);
        assert_eq!(parse_duck_order("#duck:ambient,500,0,1000,0").unwrap().gain, 1.0);
        // A positive dB is capped at 1 by DecibelsToGain (0x005B6110): a duck never boosts.
        assert_eq!(parse_duck_order("#duck:ambient,500,0,1000,6").unwrap().gain, 1.0);
        assert!(parse_duck_order("#music:bhm_mage_end").is_none());
        // 0x005B9AB8: the field after the release is a dB, given as a gain by `DecibelsToGain`; junk after the number is
        // ignored.
        let gain = |order: &str| parse_duck_order(order).unwrap().gain;
        assert_eq!(gain("#duck:music,1,1,1,-12 x"), decibels_to_gain(-12.0));
        assert_eq!(gain("#duck:music,1,1,1,"), decibels_to_gain(0.0));
    }

    /// `ParseEventParameters` 0x005B9750: a negative release (0x005B9B26), hold (0x005B9B30) or attack (0x005B9B3A) drops the
    /// order instead of keeping it on the instance; zero is kept. The optional sixth field (the pitch) changes nothing kept.
    #[test]
    fn an_order_with_a_negative_time_is_dropped() {
        assert!(parse_duck_order("#duck:music,500,0,-1,-6").is_none(), "release");
        assert!(parse_duck_order("#duck:music,500,-1,500,-6").is_none(), "hold");
        assert!(parse_duck_order("#duck:music,-1,0,500,-6").is_none(), "attack");
        assert!(parse_duck_order("#duck:music,0,0,0,-6").is_some());
        assert_eq!(
            parse_duck_order("#duck:footsteps,1,1,1,-20,-0.2"),
            parse_duck_order("#duck:footsteps,1,1,1,-20")
        );
    }

    /// 0x005B98A4..0x005B9922: the category is the rest before the first comma with its spaces removed; other blanks stay.
    #[test]
    fn a_duck_category_is_the_rest_before_the_first_comma_without_spaces() {
        assert_eq!(parse_duck_order("#duck: mu sic ,1,1,1,-6").unwrap().category, "music");
        assert_eq!(parse_duck_order("#duck:\tmusic,1,1,1,-6").unwrap().category, "\tmusic");
        assert_eq!(parse_duck_order("#duck:,1,1,1,-6").unwrap().category, ALL_CATEGORIES);
        assert_eq!(parse_duck_order("x#duck:music,1,1,1,-6").unwrap().category, ":music");
    }

    /// 0x005B997B, 0x005B99E1, 0x005B9A47: each time is the number its field starts with (`wcstod`: blanks skipped, junk
    /// after it ignored, 0 for none) times 0.001 (0x00AE7118).
    #[test]
    fn a_duck_time_is_the_number_its_field_starts_with_in_thousandths() {
        let o = parse_duck_order("#duck:music,  500ms,x,1e3 ,-6").unwrap();
        assert_eq!(o.attack, 500.0 * MS_TO_SECONDS);
        assert_eq!(o.hold, 0.0);
        assert_eq!(o.release, 1000.0 * MS_TO_SECONDS);
    }

    /// 0x005B9994: a missing comma keeps the rest, which is read again: the last number present fills the fields after it.
    #[test]
    fn a_missing_duck_field_reads_the_last_number_again() {
        let o = parse_duck_order("#duck:music,500,250").unwrap();
        assert_eq!(o.attack, 500.0 * MS_TO_SECONDS);
        assert_eq!(o.hold, 250.0 * MS_TO_SECONDS);
        assert_eq!(o.release, 250.0 * MS_TO_SECONDS);
        assert_eq!(o.gain, decibels_to_gain(250.0));
        // No comma at all: the category is the whole rest and every field reads it, which starts with no number.
        let bare = parse_duck_order("#duck:music").unwrap();
        assert_eq!(bare.category, "music");
        assert_eq!((bare.attack, bare.hold, bare.release), (0.0, 0.0, 0.0));
        assert_eq!(bare.gain, decibels_to_gain(0.0));
        // A negative number repeated into the later fields drops the order (0x005B9B26).
        assert!(parse_duck_order("#duck:music,-5").is_none());
    }

    /// An envelope of attack A, hold H, release R (seconds) down to gain G.
    fn envelope(attack: f32, hold: f32, release: f32, gain: f32) -> DuckEnvelope {
        DuckEnvelope::new(DuckOrder {
            category: "music".into(),
            attack,
            hold,
            release,
            gain,
        })
    }

    /// An envelope taken to its release's start (timer 0) by its own updates.
    fn released(attack: f32, hold: f32, release: f32, gain: f32) -> DuckEnvelope {
        let mut e = envelope(attack, hold, release, gain);
        e.step(attack + 1.0, false);
        e.step(hold + 1.0, false);
        assert_eq!((e.stage, e.t), (DuckStage::Release, 0.0));
        e
    }

    // 0x005B6327..0x005B634D: t += dt, gain = 1 - t·(1 - G)/A.
    #[test]
    fn the_attack_lowers_the_gain_from_1_by_its_timer() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(0.25, true), Some(0.875));
        assert_eq!(e.step(0.25, true), Some(0.75));
        assert_eq!((e.stage, e.t), (DuckStage::Attack, 0.5));
    }

    // 0x005B635F..0x005B6366: the attack ends only when the timer is strictly past it.
    #[test]
    fn the_attack_ends_only_strictly_past_its_length() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(1.0, true), Some(0.5));
        assert_eq!((e.stage, e.t), (DuckStage::Attack, 1.0));
        e.step(0.25, true);
        assert_eq!(e.stage, DuckStage::Hold);
    }

    // 0x005B6368..0x005B6380: into the hold at exactly G, the timer zeroed, nothing carried over, no further stage.
    #[test]
    fn the_attack_ends_into_the_hold_at_the_gain_from_0() {
        let mut e = envelope(1.0, 0.0, 2.0, 0.5);
        e.stopped = true;
        // Far past the attack and a zero hold: still only the hold on this update.
        assert!(!e.update(5.0));
        assert_eq!((e.stage, e.t, e.gain), (DuckStage::Hold, 0.0, 0.5));
    }

    // 0x005B62EE..0x005B62F2: with the stopped flag clear the hold does nothing.
    #[test]
    fn the_hold_waits_while_the_event_plays() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(2.0, true);
        for _ in 0..4 {
            assert_eq!(e.step(10.0, true), Some(0.5));
        }
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
    }

    // 0x005B62F8..0x005B6322: stopped, the hold counts; at t >= H (equality too) the release begins from 0, gain still G.
    #[test]
    fn the_hold_counts_once_stopped_and_releases_at_its_length() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(2.0, true);
        assert_eq!(e.step(0.25, false), Some(0.5));
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.25));
        assert_eq!(e.step(0.25, false), Some(0.5));
        assert_eq!((e.stage, e.t), (DuckStage::Release, 0.0));
    }

    // 0x005B6327 reads no stopped flag: a stop in the attack lets it end, then the hold counts from 0.
    #[test]
    fn a_stop_in_the_attack_does_not_cut_it_short() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(0.5, false), Some(0.75));
        assert_eq!(e.stage, DuckStage::Attack);
        assert_eq!(e.step(0.75, false), Some(0.5));
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
        e.step(0.25, false);
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.25));
        e.step(0.25, false);
        assert_eq!(e.stage, DuckStage::Release);
    }

    // 0x005B628A..0x005B62B5: t += dt, gain = G + t·(1 - G)/R.
    #[test]
    fn the_release_raises_the_gain_from_g_by_its_timer() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert_eq!(e.step(0.5, false), Some(0.625));
        assert_eq!(e.step(1.0, false), Some(0.875));
        assert_eq!((e.stage, e.t), (DuckStage::Release, 1.5));
    }

    // 0x005B62C5..0x005B62EB: over only strictly past the release, at gain 1, and that update alone returns true.
    #[test]
    fn the_release_ends_strictly_past_its_length_at_gain_1_returning_true() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert!(!e.update(2.0));
        assert_eq!((e.stage, e.gain), (DuckStage::Release, 1.0));
        assert!(e.update(0.25));
        assert_eq!((e.stage, e.gain), (DuckStage::Finished, 1.0));
        assert_eq!(e.step(0.0, false), None);
    }

    // 0x005B6322, 0x005B6380: the attack's and the hold's ends, and every other update, return false.
    #[test]
    fn only_the_release_end_returns_true() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.stopped = true;
        assert!(!e.update(0.5));
        assert!(!e.update(1.0)); // into the hold
        assert_eq!(e.stage, DuckStage::Hold);
        assert!(!e.update(0.25));
        assert!(!e.update(0.25)); // into the release
        assert_eq!(e.stage, DuckStage::Release);
        assert!(!e.update(1.0));
        assert!(e.update(1.5));
    }

    // 0x005B6284 → 0x005B6380: a finished duck does nothing.
    #[test]
    fn a_finished_duck_does_nothing() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert!(e.update(3.0));
        let t = e.t;
        for _ in 0..3 {
            assert!(!e.update(5.0));
            assert_eq!((e.stage, e.t, e.gain), (DuckStage::Finished, t, 1.0));
            assert_eq!(e.step(5.0, false), None);
        }
    }

    // 0x005B6363 (t > A), 0x005B6311 (t >= H), 0x005B62CF (t > R) with zero lengths.
    #[test]
    fn zero_lengths_pass_on_the_next_update() {
        let mut e = envelope(0.0, 0.0, 0.0, 0.5);
        assert_eq!(e.step(0.01, true), Some(0.5));
        assert_eq!(e.stage, DuckStage::Hold);
        // A zero hold: the stopped update with dt 0 starts the release.
        assert_eq!(e.step(0.0, false), Some(0.5));
        assert_eq!(e.stage, DuckStage::Release);
        assert!(e.update(0.01));
        assert_eq!(e.stage, DuckStage::Finished);
    }

    // OnStart 0x005B6240 then Update: from the release or the end the attack runs again from 0.
    #[test]
    fn a_restart_from_the_release_attacks_again_from_1() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(1.0, false);
        e.on_start();
        assert_eq!(e.step(0.5, true), Some(0.75));
        assert_eq!((e.stage, e.t, e.stopped), (DuckStage::Attack, 0.5, false));
        // Finished, then started: the same.
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(3.0, false);
        assert_eq!(e.stage, DuckStage::Finished);
        e.on_start();
        assert_eq!(e.step(0.5, true), Some(0.75));
    }

    // SoundDuck::OnStart 0x005B6246: the stopped flag is cleared in every stage.
    #[test]
    fn a_start_clears_the_stopped_flag_in_every_stage() {
        // Attack.
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(0.25, false);
        assert!(e.stage == DuckStage::Attack && e.stopped);
        e.on_start();
        assert!(!e.stopped);
        // Hold.
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(2.0, false);
        assert!(e.stage == DuckStage::Hold && e.stopped);
        e.on_start();
        assert!(!e.stopped);
        // Release.
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        assert!(e.stopped);
        e.on_start();
        assert!(!e.stopped);
        // Finished.
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(3.0, false);
        assert!(e.stage == DuckStage::Finished && e.stopped);
        e.on_start();
        assert!(!e.stopped);
    }

    // SoundDuck::OnStart 0x005B624A: in the attack the timer is kept and the stage stays the attack.
    #[test]
    fn a_start_in_the_attack_keeps_its_timer_and_goes_on() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(0.5, true);
        e.on_start();
        assert_eq!((e.stage, e.t), (DuckStage::Attack, 0.5));
        assert_eq!(e.step(0.25, true), Some(0.625));
    }

    // SoundDuck::OnStart 0x005B624C, 0x005B6251..0x005B625D: in the hold the timer is zeroed and it stays held.
    #[test]
    fn a_start_in_the_hold_zeroes_its_timer_and_holds() {
        let mut e = envelope(1.0, 0.5, 2.0, 0.5);
        e.step(2.0, true);
        e.step(0.25, false);
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.25));
        e.on_start();
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
        // Held at the gain while the event plays, the stopped flag cleared.
        assert_eq!(e.step(10.0, true), Some(0.5));
        assert_eq!((e.stage, e.t), (DuckStage::Hold, 0.0));
    }

    // SoundDuck::OnStart 0x005B624C, 0x005B6254 → 0x005B625F: a release is zeroed and goes to the attack.
    #[test]
    fn a_start_in_the_release_zeroes_its_timer_and_attacks() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(1.0, false);
        assert_eq!((e.stage, e.t), (DuckStage::Release, 1.0));
        e.on_start();
        assert_eq!((e.stage, e.t), (DuckStage::Attack, 0.0));
    }

    // SoundDuck::OnStart 0x005B624C, 0x005B625D → 0x005B625F: a finished duck is zeroed and goes to the attack.
    #[test]
    fn a_start_when_finished_zeroes_its_timer_and_attacks() {
        let mut e = released(1.0, 0.5, 2.0, 0.5);
        e.step(3.0, false);
        assert_eq!(e.stage, DuckStage::Finished);
        assert_ne!(e.t, 0.0);
        e.on_start();
        assert_eq!((e.stage, e.t), (DuckStage::Attack, 0.0));
    }

    // 0x005BA1A9 and 0x005BA1B0: `std::operator==`, the same characters case and all.
    #[test]
    fn stop_sound_matches_a_name_exactly_and_not_another_case() {
        assert!(stop_sound_matches(ON_DEATH, ON_DEATH));
        assert!(!stop_sound_matches(ON_DEATH, &ON_DEATH.to_ascii_lowercase()));
        assert!(!stop_sound_matches(ON_DEATH, &ON_DEATH.replace('/', "\\")));
        assert!(!stop_sound_matches(ON_DEATH, ON_CUTSCENE));
        let mut m = MusicDucks::default();
        m.play_sound(ON_DEATH);
        m.stop_sound(&ON_DEATH.to_ascii_uppercase());
        assert_eq!(m.playing(), vec![ON_DEATH], "a name in another case stops nothing");
    }

    // 0x005BD30D plays OnDeath entering mode 2, 0x005BD3FF stops it leaving.
    #[test]
    fn death_plays_on_death_and_leaving_it_stops_it() {
        let mut d = ducking_after(&[GameMode::Combat, GameMode::Dead]);
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
        d.update_ducking(GameMode::Explore, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // 0x005BD286, 0x005BD2CB play OnCutscene entering 4 or 5; 0x005BD39C, 0x005BD3CF stop it leaving them.
    #[test]
    fn a_conversation_or_a_cutscene_plays_on_cutscene_and_leaving_stops_it() {
        for mode in [GameMode::Dialog, GameMode::Cutscene] {
            let mut d = ducking_after(&[mode]);
            assert_eq!(d.music.playing(), vec![ON_CUTSCENE], "{mode:?}");
            d.update_ducking(GameMode::Explore, None, 1.0);
            assert!(d.music.playing().is_empty(), "{mode:?}");
        }
    }

    // 0x005BD288, 0x005BD2CD, 0x005BD39F, 0x005BD3D2: between a conversation and a cutscene OnCutscene is neither played nor
    // stopped: the same instance runs on, either way.
    #[test]
    fn on_cutscene_runs_on_between_a_conversation_and_a_cutscene() {
        let mut d = ducking_after(&[GameMode::Dialog]);
        let first = d.music.instances.clone();
        d.update_ducking(GameMode::Cutscene, None, 1.0);
        assert_eq!(d.music.instances, first);
        d.update_ducking(GameMode::Dialog, None, 1.0);
        assert_eq!(d.music.instances, first);
        d.update_ducking(GameMode::Combat, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // 0x005BD33E plays OnGameLoading entering 9, 0x005BD433 stops it leaving.
    #[test]
    fn loading_plays_on_game_loading_and_leaving_it_stops_it() {
        let mut d = ducking_after(&[GameMode::Loading]);
        assert_eq!(d.music.playing(), vec![ON_GAME_LOADING]);
        d.update_ducking(GameMode::Explore, None, 1.0);
        assert!(d.music.playing().is_empty());
    }

    // The jump tables at 0x005BD618 and 0x005BD638, and 0x005BD279, 0x005BD38F for modes outside 2..9: no other mode has one.
    #[test]
    fn no_other_mode_has_a_ducking_event() {
        let others = [
            GameMode::Invalid,
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Gui,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ];
        let mut d: Ducking<Source> = Ducking::default();
        for mode in others.into_iter().chain(others.into_iter().rev()) {
            d.update_ducking(mode, None, 1.0);
            assert!(d.music.playing().is_empty(), "{mode:?}");
        }
    }

    // 0x005BD27F then 0x005BD395 in the one call: the mode entered plays its own and the mode left stops its own.
    #[test]
    fn a_change_between_two_modes_with_events_plays_one_and_stops_the_other() {
        let d = ducking_after(&[GameMode::Dead, GameMode::Loading]);
        assert_eq!(d.music.playing(), vec![ON_GAME_LOADING]);
        let d = ducking_after(&[GameMode::Loading, GameMode::Cutscene]);
        assert_eq!(d.music.playing(), vec![ON_CUTSCENE]);
        let d = ducking_after(&[GameMode::Dialog, GameMode::Dead]);
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
    }

    // ForScript_PlaySound 0x005BC7F0 makes a new instance at each entry, its ducks its own: the earlier instance's, stopped
    // by ForScript_StopSound 0x005BA100, release on beside the new one's attack, not restarted by it.
    #[test]
    fn a_mode_entered_again_plays_a_new_instance_beside_the_old_ones_release() {
        let mut d = ducking_after(&[GameMode::Dead]);
        let (first, path) = d.music.instances[0];
        d.update_ducking(GameMode::Explore, None, 1.0);
        d.update_ducking(GameMode::Dead, None, 1.0);
        assert_eq!(d.music.playing(), vec![ON_DEATH]);
        let (second, _) = d.music.instances[0];
        assert_ne!(second, first);
        // The old instance's duck in its release, the new one's fresh.
        let (old, new) = ((first, path), (second, path));
        d.running.insert(old, (false, vec![released(1.0, 0.0, 2.0, 0.5)]));
        d.running.insert(new, (true, vec![envelope(1.0, 0.0, 2.0, 0.0)]));
        // Release 0.5 + 0.5·0.5/2 = 0.625; attack 1 - 0.5·1/1 = 0.5: each on its own timer, the smaller heard.
        let gains = d.step(std::slice::from_ref(&new), 0.5);
        assert_eq!(gains.get("music"), Some(&0.5));
        // 0.75 s on: the release at 0.5 + 1.25·0.5/2 = 0.8125, still running; the attack is over, held at 0.
        let gains = d.step(&[new], 0.75);
        assert_eq!(gains.get("music"), Some(&0.0));
        assert_eq!(d.running.len(), 2);
    }

    // 0x005BD52E..0x005BD5D2: every category back to 1, then each instance's ducks updated by dt, the smallest winning; a
    // category whose ducks are all over has none, so it is back at 1.
    #[test]
    fn each_frame_the_gains_come_only_from_the_ducks_stepped() {
        let mut d: Ducking<Source> = Ducking::default();
        let (a, b) = ((0, ON_DEATH), (1, ON_CUTSCENE));
        d.running.insert(a, (true, vec![envelope(1.0, 0.0, 1.0, 0.5)]));
        d.running.insert(b, (true, vec![envelope(1.0, 0.0, 1.0, 0.0)]));
        let gains = d.step(&[a, b], 0.5);
        assert_eq!(gains.get("music"), Some(&0.5), "the smaller of 0.75 and 0.5");
        // Both stopped: past the attack, through the hold, into the release, past it.
        d.step(&[], 1.0);
        d.step(&[], 0.0);
        d.step(&[], 0.0);
        let gains = d.step(&[], 2.0);
        assert_eq!(gains.get("music"), None);
        assert!(d.running.is_empty());
    }

    // 0x005B9170 → 0x005B6240: a source started again revives its own ducks by OnStart; a new one takes its event's orders.
    #[test]
    fn a_start_revives_the_ducks_kept_and_makes_new_ones_from_the_orders() {
        let mut d: Ducking<Source> = Ducking::default();
        let orders = || vec![parse_duck_order("#duck:music,1000,0,1000,-60").unwrap()];
        assert_eq!(d.start((0, ON_DEATH), orders), 1);
        assert!(d.is_running(&(0, ON_DEATH)) && d.is_playing(&(0, ON_DEATH)));
        d.step(&[], 1.5);
        assert!(d.is_running(&(0, ON_DEATH)) && !d.is_playing(&(0, ON_DEATH)));
        // Revived in its hold: it holds on at its gain, the orders not asked again.
        assert_eq!(d.start((0, ON_DEATH), || panic!("asked")), 1);
        assert_eq!(d.step(&[(0, ON_DEATH)], 0.5).get("music"), Some(&0.0));
    }

    /// What `SetPaused` gives `SoundManager::SetCategoryPaused`: the speech, in the exe's order.
    const SPEECH: [&str; 3] = ["VOambient", "VOconversation", "VOnarration"];

    /// `CClientExoApp::SetPaused` 0x005D6740: a pause in explore, combat, death, a conversation or a cutscene (modes 0, 1,
    /// 2, 4, 5: 0x005D67FC..0x005D6812) plays one instance of OnGamePause (0x005D683C) and pauses no category.
    #[test]
    fn set_paused_0x005d6740_a_pause_in_the_ducking_modes_plays_on_game_pause() {
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Dialog,
            GameMode::Cutscene,
        ] {
            let mut d: Ducking<Source> = Ducking::default();
            assert_eq!(d.set_paused(true, mode), None, "{mode:?}");
            assert_eq!(d.music.playing(), ["audio_categories/ducking/OnGamePause"], "{mode:?}");
        }
    }

    /// 0x005D684E..0x005D68E3: a pause in the GUI mode (3) plays no duck and pauses the three speech categories.
    #[test]
    fn set_paused_0x005d6740_a_gui_pause_holds_the_speech_and_plays_no_duck() {
        let mut d: Ducking<Source> = Ducking::default();
        assert_eq!(d.set_paused(true, GameMode::Gui), Some((&SPEECH[..], true)));
        assert!(d.music.playing().is_empty());
    }

    /// A pause in any other mode plays nothing and pauses nothing (only 0, 1, 2, 4, 5 reach 0x005D6814 and only 3 passes
    /// 0x005D6851), yet the pause is made: the unpause after it is a change.
    #[test]
    fn set_paused_0x005d6740_a_pause_in_another_mode_does_nothing_to_the_sound() {
        for mode in [
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Loading,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ] {
            let mut d: Ducking<Source> = Ducking::default();
            assert_eq!(d.set_paused(true, mode), None, "{mode:?}");
            assert!(d.music.playing().is_empty(), "{mode:?}");
            assert_eq!(d.set_paused(false, mode), Some((&SPEECH[..], false)), "{mode:?}");
        }
    }

    /// Every unpause stops OnGamePause (0x005D691D) and releases the speech (0x005D6956, 0x005D698C, 0x005D69C2), whatever
    /// the mode the pause began in or the mode now.
    #[test]
    fn set_paused_0x005d6740_every_unpause_stops_the_duck_and_releases_the_speech() {
        for (from, to) in [
            (GameMode::Explore, GameMode::Explore),
            (GameMode::Gui, GameMode::Gui),
            (GameMode::Combat, GameMode::Loading),
            (GameMode::Dialog, GameMode::Gui),
            (GameMode::Loading, GameMode::Explore),
        ] {
            let mut d: Ducking<Source> = Ducking::default();
            d.set_paused(true, from);
            assert_eq!(d.set_paused(false, to), Some((&SPEECH[..], false)), "{from:?} {to:?}");
            assert!(d.music.playing().is_empty(), "{from:?} {to:?}");
        }
    }

    /// The duck is the change's: a pause begun in explore keeps OnGamePause, the same instance, through a screen opened
    /// over it (whose own SetPaused(1) changes nothing, 0x005D677A) and back, until the unpause; a pause begun in the GUI
    /// mode starts none when the mode is explore again.
    #[test]
    fn set_paused_0x005d6740_the_duck_lasts_from_its_pause_to_the_unpause() {
        let mut d: Ducking<Source> = Ducking::default();
        d.set_paused(true, GameMode::Explore);
        let instances = d.music.instances.clone();
        assert_eq!(
            d.set_paused(true, GameMode::Gui),
            None,
            "the speech is not held: no change"
        );
        d.update_ducking(GameMode::Gui, None, 1.0);
        assert_eq!(d.set_paused(true, GameMode::Explore), None);
        d.update_ducking(GameMode::Explore, None, 1.0);
        assert_eq!(d.music.instances, instances);
        d.set_paused(false, GameMode::Gui);
        assert!(d.music.playing().is_empty());

        let mut d: Ducking<Source> = Ducking::default();
        d.set_paused(true, GameMode::Gui);
        assert_eq!(d.set_paused(true, GameMode::Explore), None);
        assert!(d.music.playing().is_empty());
    }

    /// 0x005D677A: asking for the pause as it is touches no sound: an unpause of a running game releases nothing and
    /// stops nothing, a second pause plays no second instance and holds the speech no second time.
    #[test]
    fn set_paused_0x005d6740_no_change_touches_no_sound() {
        let mut d: Ducking<Source> = Ducking::default();
        assert_eq!(d.set_paused(false, GameMode::Gui), None);
        assert!(d.music.playing().is_empty());
        d.set_paused(true, GameMode::Explore);
        assert_eq!(d.set_paused(true, GameMode::Explore), None);
        assert_eq!(d.music.playing().len(), 1);

        let mut d: Ducking<Source> = Ducking::default();
        d.set_paused(true, GameMode::Gui);
        assert_eq!(d.set_paused(true, GameMode::Gui), None);
    }

    /// ForScript_PlaySound (0x005BC7F0, called at 0x005D683C) makes a new instance at each pause, with its own ducks: the
    /// pause after an unpause is not the instance the unpause stopped.
    #[test]
    fn set_paused_0x005d6740_each_pause_plays_a_new_instance() {
        let mut d: Ducking<Source> = Ducking::default();
        d.set_paused(true, GameMode::Combat);
        let first = d.music.instances.clone();
        d.set_paused(false, GameMode::Combat);
        d.set_paused(true, GameMode::Combat);
        assert_eq!(d.music.playing(), [ON_GAME_PAUSE]);
        assert_ne!(d.music.instances, first);
    }

    /// ForScript_StopSound (0x005BA100, called at 0x005D691D) is asked for OnGamePause alone: the modes' own events
    /// (`UpdateDucking` 0x005BD220) play on through the unpause, and a mode's change stops no OnGamePause.
    #[test]
    fn set_paused_0x005d6740_the_unpause_stops_only_on_game_pause() {
        let mut d: Ducking<Source> = Ducking::default();
        d.set_paused(true, GameMode::Explore);
        d.update_ducking(GameMode::Dead, None, 1.0);
        assert_eq!(d.music.playing(), [ON_GAME_PAUSE, ON_DEATH]);
        d.update_ducking(GameMode::Loading, None, 1.0);
        assert_eq!(d.music.playing(), [ON_GAME_PAUSE, ON_GAME_LOADING]);
        d.set_paused(false, GameMode::Loading);
        assert_eq!(d.music.playing(), [ON_GAME_LOADING]);
    }
}

#[cfg(test)]
mod tests {
    use crate::audio::reverb_groups::blend_int;

    // The start is rounded to a float before the blend (0x005BFC04): 2^24 + 1 enters as 2^24, even at progress 0.
    #[test]
    fn blend_int_rounds_the_start_to_a_float_first() {
        let start = (1 << 24) + 1;
        assert_eq!(blend_int(start, start, 0.0), 1 << 24);
    }
}

/// The sound manager's contracts, through core's public API only (DAOLib dev/AUDIO.md; the exe's addresses in each name).
/// A refactor that breaks one of these changes what is heard, so the test names the exe function it holds.
#[cfg(test)]
mod audio_tests {
    use crate::math::Vec3;

    /// SetSoundSet 0x006BD0E0 at 0x006BD1EB: a project with `Disable2DAProbabilities` at 1 raises the creature's flag (+0x969),
    /// and nothing lowers it, though its set is changed; a thing that is not a creature has none.
    #[test]
    fn set_sound_set_disable_2da_probabilities_flag_is_raised_and_stays() {
        use crate::world::World;
        use crate::world::creature::set_sound_set::ignores_2da_probabilities;
        use crate::world::creature::set_sound_set::set_ignores_2da_probabilities;
        use crate::world::creature::set_sound_set::set_sound_set;
        let mut world = World::default();
        let hero = world.hero();
        assert!(!ignores_2da_probabilities(&world, hero));
        set_sound_set(&mut world, hero, "ss_pc_mhuman_wise", false);
        set_ignores_2da_probabilities(&mut world, hero);
        assert!(ignores_2da_probabilities(&world, hero));
        set_sound_set(&mut world, hero, "ss_pc_default", false);
        assert!(ignores_2da_probabilities(&world, hero));
        assert!(!ignores_2da_probabilities(&world, 999_999));
    }

    /// The vegetation rustle's trigger (`PlayVegetationSound`): the squared 3-D distance from the last rustle is compared with the
    /// threshold (0x006A55C9: taken, a return, unless the threshold is below the squared distance), so a climb counts, and a creature
    /// that goes away and comes back to the place rustles nowhere. The callers pass no position (0x006A557D: the creature's own).
    #[test]
    fn vegetation_rustle_is_due_by_the_squared_3d_distance_0x006a55c9() {
        use crate::game::creature_update::Rustle;
        let mut r = Rustle::default();
        r.rustled(Vec3::ZERO, 50); // threshold 0.8 + 0.004 * 50 = 1.0
        assert!((r.threshold - 1.0).abs() < 1e-6);
        // 0.9 m along the ground: squared 0.81, not past 1.0; the same by the horizontal distance a path would have summed to 1.2.
        assert!(!r.due(Vec3::new(0.9, 0.0, 0.0), 3));
        // 0.9 m horizontally and 0.5 m up: squared 1.06, past it (the 2-D distance would not have been).
        assert!(r.due(Vec3::new(0.9, 0.0, 0.5), 3));
        // Equal is not past it (the compare takes the return when the threshold is not below the squared distance).
        assert!(!r.due(Vec3::new(1.0, 0.0, 0.0), 3));
        // Away and back: the place is what counts, not the path.
        assert!(!r.due(Vec3::ZERO, 3));
    }

    /// A vegetation row of 0 or less ends the call before anything is renewed (0x006A55DA): the place and the threshold stay, so the
    /// first step onto vegetation after bare ground rustles at once, with the table present (0x006A55E7, 0x006A55FE: the install always
    /// has sound_vegetation_type.gda). Past the checks the call renews both whether or not the table has a sound for the row
    /// (0x006A562D), the threshold as `0.8 + 0.004 * (rand() % 100)` of the C runtime's 15-bit generator (0x006A5655); the movement
    /// sound's own gate (0x006A5557) is asked by the caller before any of it.
    #[test]
    fn vegetation_rustle_renews_only_in_vegetation_0x006a55da() {
        use crate::game::creature_update::Rustle;
        let mut r = Rustle::default();
        assert!(
            !r.due(Vec3::new(5.0, 0.0, 0.0), 0),
            "bare ground: no rustle, nothing renewed"
        );
        assert_eq!(r, Rustle::default());
        assert!(r.due(Vec3::new(5.0, 0.0, 0.0), 2), "the first step in vegetation");
        r.rustled(Vec3::new(5.0, 0.0, 0.0), 32767 + 7); // 32774 % 100 = 74
        assert_eq!(r.last, Vec3::new(5.0, 0.0, 0.0));
        assert!((r.threshold - (0.8 + 0.004 * 74.0)).abs() < 1e-6);
    }
}
