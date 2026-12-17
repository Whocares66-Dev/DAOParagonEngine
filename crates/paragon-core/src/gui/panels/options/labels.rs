/// The options Paragon does not act on, with their label's and their tooltip's string in the talk table (the movie's
/// `Localization.Strings.LOC_*`, whose ids the movie asks `GetTlkString` for): the screen shows the game's value and
/// the option does nothing, and says so: a `*` after the label and a line in the tooltip ([`annotate`]). They are the
/// stereo switch (the mixer has no speaker mode yet: `EclipseGame::InitializeSound` 0x00404260 forces FMOD's stereo
/// speaker mode with it, else the driver's; its mark goes when the audio's speaker mode is ported) and the Online
/// tab's. Improvement over the exe for the Online tab's: the online services are gone, and their functionality is off
/// (A43); the screen says the options do nothing rather than offering them as the exe does (`GetTlkString` 0x0051EAE0
/// answers the text unchanged to every movie). Pinned by the engine's
/// `proof_bridge_get_tlk_string_marks_only_the_options_screens_online_labels`. Every other option the screen shows is read
/// somewhere: the game tab's by the scripts' getters and the rules (the plot assist, the gore, the tutorials, the pause
/// at a fight's start, the autosave, the loot's shimmer, the floaties), the controls' by the camera and the clicks, and
/// the video tab's by the window and the renderer (the vsync and the gamma, the texture quality, the graphics detail,
/// the frame effects, the multisampling).
const NOT_USED: &[(&str, u32, u32)] = &[
    ("AudioOptions.UseStereoSound", 400511, 400512),
    ("OnlineOptions.EnableOnlineTelemetry", 376834, 395675),
    ("OnlineOptions.AutoDownloadOldEntitlements", 376837, 395680),
    ("OnlineOptions.AutoScreenshots", 377347, 395681),
    ("OnlineOptions.AutoScreenshotsNotification", 398680, 398681),
    ("OnlineOptions.AutoUploadScreenshot", 376838, 395682),
    ("OnlineOptions.AutoUploadProfile", 376840, 395684),
];

/// A string of the talk table as the options movie reads it: the label or tooltip of an option Paragon does not act on
/// says so.
pub fn annotate(id: u32, text: String) -> String {
    if NOT_USED.iter().any(|(_, label, _)| *label == id) {
        format!("{text} *")
    } else if NOT_USED.iter().any(|(_, _, tooltip)| *tooltip == id) {
        format!(
            "{text}

* Paragon does not use this setting yet: it shows the game's value and changes nothing."
        )
    } else {
        text
    }
}
