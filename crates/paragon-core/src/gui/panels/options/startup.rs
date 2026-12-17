use super::{LOCALE, Options, SUBTITLES_LEVEL, VO_LANGUAGE, ini::UNASSIGNED};

/// The subtitles' level `SetUpFileAliases` sets when the two languages started unset and settle apart (`PUSH 0x1` at
/// 0x0040F96F, given to the option's setter, its vtable +0x54).
const SUBTITLES_FOR_ANOTHER_VOICE: &str = "1";

impl Options {
    /// `[Movies] FirstRun` (`ClientOptions` +0x540): set unless the file says 0, for `CClientOptions::CClientOptions`
    /// writes 1 there before the ini is read (0x005EC1A1). While it is set a movie's skip is refused
    /// (`GameModeMovie::HandleMessage_SkipMovieMessage` 0x006DC130, at 0x006DC139).
    pub fn first_run(&self) -> bool {
        self.values
            .get("Movies.FirstRun")
            .is_none_or(|v| v.trim().parse::<i32>().ok().is_none_or(|n| n != 0))
    }

    /// `[DebugOptions] DisableMovies` (ClientOptions +0x6C4): registered false (`DebugOptions::DebugOptions`
    /// 0x006F8A80), read from the file at the start by `DebugOptions::LoadFromDragonAgeIni` (0x006F9F60, from
    /// `CClientOptions::LoadFromDragonAgeIni` 0x005E6600), its key found whatever its case, its text taken as the bool
    /// attribute takes it (`SetFromText` 0x00489C40, a stream's `>> bool`): 0 clears it, 1 sets it, and any other text
    /// leaves the registered false. INFERRED: that a text beginning with a number and going on past it (`1x`) leaves
    /// the false, as a whole-text match would (the stream's own `>> bool` is an inference listed on #169).
    pub fn disable_movies(&self) -> bool {
        const KEY: &str = "DebugOptions.DisableMovies";
        const REGISTERED: bool = false;
        let text = self
            .values
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(KEY))
            .map(|(_, v)| v.trim());
        match text.and_then(|t| t.parse::<i64>().ok()) {
            Some(0) => false,
            Some(1) => true,
            _ => REGISTERED,
        }
    }

    /// Part of `GameModePregame::Enter` (0x0064CB50, at 0x0064CCE2): a FirstRun still set is cleared (slot 0x54 with 0)
    /// and the options saved (`CClientOptions::SaveToDragonAgeIni`; here Paragon's own file, the caller's `commit`).
    /// Whether it was set.
    pub fn end_first_run(&mut self) -> bool {
        if !self.first_run() {
            return false;
        }
        self.values.insert("Movies.FirstRun".to_owned(), "0".to_owned());
        true
    }

    /// The start-up list (`GameModeMovie::PlayStartupMovies` 0x006DC730, each name by `CClientOptions::GetStartupMovie`
    /// 0x006DBFE0): `[Movies] 0` to `9` as given, a name that is empty or `(UNASSIGNED)` left out, none at all where
    /// `DisableIntroMovies` is set (the byte at +0x530).
    pub fn startup_movies(&self) -> Vec<String> {
        let value = |key: &str| self.get(&["Movies", key]);
        if value("DisableIntroMovies").is_some_and(|v| v.trim() != "0") {
            return Vec::new();
        }
        (0..10)
            .filter_map(|n| value(&n.to_string()))
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty() && v != UNASSIGNED)
            .collect()
    }

    /// The text's language (`LOCALE`) as read: empty where the file gives none, as the constructor starts it.
    pub fn locale(&self) -> &str {
        self.text(LOCALE).unwrap_or_default()
    }

    /// The voice's language (`VO_LANGUAGE`) as read: empty where the file gives none.
    pub fn vo_language(&self) -> &str {
        self.text(VO_LANGUAGE).unwrap_or_default()
    }

    /// `EclipseGame::SetUpFileAliases` (0x0040F000) with the languages the install settles on (`locale`, `voice`:
    /// DAOLib's `install::SettledLanguages`, which checks each against the install's files with
    /// `ECFileAccess::FindLanguageEntry` 0x00409EA0): each is set to what it settled on (0x0040F593 for the voice,
    /// 0x0040F8C0 for the locale, each followed by `SaveToDragonAgeIni` 0x005E6280 where it changed). Where both
    /// started empty (the tests at 0x0040F39F and 0x0040F3C0 against the empty constant 0x00ADEF14) and they settle on
    /// different languages (0x0040F957, `std::wstring::compare` through 0x004C0E50: case counts), the subtitles are
    /// turned on (0x0040F96F): a text-only translation, whose voice is another language's, starts with its lines shown.
    /// Answers whether an option changed, for the caller to save. The voice is settled only where the command line gave
    /// no voice override (`EclipseGame` +0x218, `GetVOLanguageOverride` 0x005DD7D0, compared with "" at 0x0040F433);
    /// Paragon has no command line, so it always is.
    pub fn settle_languages(&mut self, locale: &str, voice: &str) -> bool {
        let unset = self.locale().is_empty() && self.vo_language().is_empty();
        let before = self.values.clone();
        self.values.insert(VO_LANGUAGE.to_owned(), voice.to_owned());
        self.values.insert(LOCALE.to_owned(), locale.to_owned());
        if unset && locale != voice {
            self.values
                .insert(SUBTITLES_LEVEL.to_owned(), SUBTITLES_FOR_ANOTHER_VOICE.to_owned());
        }
        self.values != before
    }

    pub fn subtitles(&self) -> i32 {
        self.number(SUBTITLES_LEVEL) as i32
    }
}
