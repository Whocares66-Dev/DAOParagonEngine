//! Engine ducking event paths and per-category ducking event reference counts.

/// The event played through the death mode (the string at 0x00AFEFB0).
pub const ON_DEATH: &str = "audio_categories/ducking/OnDeath";
/// The event played through a conversation and a cutscene, one for both (the string at 0x00AFEFF8).
pub const ON_CUTSCENE: &str = "audio_categories/ducking/OnCutscene";
/// The event played through a load (the string at 0x00AFEF60).
pub const ON_GAME_LOADING: &str = "audio_categories/ducking/OnGameLoading";
/// The pause's ducking event (`CClientExoApp::SetPaused` 0x005D6740, the string at 0x00B004E0;
/// [`super::Ducking::pause_changed`]).
pub const ON_GAME_PAUSE: &str = "audio_categories/ducking/OnGamePause";
/// The event a movie plays as it is asked for (the string at 0x00B11538, `ForScript_PlayMovie` 0x006DC680's PUSH at
/// 0x006DC6D5).
pub const ON_MOVIE: &str = "audio_categories/ducking/OnMovie";

/// The marker in an `audio_categories` event's path naming the category it ducks for (the string
/// `LoadCategoryDuckingEvents` 0x005BCF60 finds in each path).
const CATEGORY_DUCKING: &str = "/CategoryDucking/";

/// The category ducking events (the sound manager's map at +0xF4): one event a category, played while one or more
/// sounds of that category are started; what it ducks are its own `#duck:` orders.
///
/// What happens, in order: the events are found once, as the manager starts (`LoadCategoryDuckingEvents` 0x005BCF60);
/// each sound's start raises its category's count (`SoundEventInstance::Start` 0x005BAE7E, once the event plays) and
/// each stop lowers it (`SoundEventInstance::Stop` 0x005B93D0, whether the sound still played or not, the destructor's
/// stop too); each frame (`SoundManager::UpdateDucking` 0x005BD486..0x005BD52C) an event whose count is 1 or more is
/// started and one whose count is below 1 stopped.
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
    /// `LoadCategoryDuckingEvents` (0x005BCF60) over the event paths of the `audio_categories` project: each path
    /// holding [`CATEGORY_DUCKING`] past its first character is the event of the category that follows it, as the
    /// project spells it. A category named twice keeps its first event (`std::map::insert` leaves a key it holds).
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
