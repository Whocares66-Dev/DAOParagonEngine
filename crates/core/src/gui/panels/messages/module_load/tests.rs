use super::*;

/// `load_module` with the add-in's answer fixed, and the names it was asked about.
fn load(movie: &str, module: &str, enabled: bool) -> (LoadModuleStep, Vec<String>) {
    let mut asked = Vec::new();
    let step = load_module(movie, module, |name| {
        asked.push(name.to_owned());
        enabled
    });
    (step, asked)
}

/// `GuiFSCommand::LoadModule` 0x0051B8D0, a row each of (movie, module, add-in enabled, step, whether the add-in is
/// asked).
#[test]
fn load_module_0x0051b8d0() {
    let push = LoadModuleStep::PushGuiScreen(NEW_GAME_SCREEN);
    let loads = |module: &str| LoadModuleStep::Load(module.to_owned());
    let mut rows = vec![
        // The start menu's movie asking for the base campaign while the add-in is enabled sends the push of the
        // NewGame screen (0x0051BA27) and loads nothing (0x0051BA78).
        (START_MENU_MOVIE, SINGLE_PLAYER_MODULE, true, push.clone(), true),
        // With the add-in not enabled (0x0051B9C1 to 0x0051B9C7) the base campaign is loaded as named.
        (
            START_MENU_MOVIE,
            SINGLE_PLAYER_MODULE,
            false,
            loads(SINGLE_PLAYER_MODULE),
            true,
        ),
        // Both names are compared without case (`EqualsNoCase` 0x0051B970 and 0x0051B989), and a module that is
        // loaded keeps the case it was named with.
        ("StartMenu2", "Single Player", true, push, true),
        ("STARTMENU2", "SINGLE PLAYER", false, loads("SINGLE PLAYER"), true),
    ];
    // The start menu's movie asking for another module loads it as named, the add-in not asked about (0x0051B990
    // passes the call at 0x0051B9BA).
    for module in ["my module", "single player 2", "single", ""] {
        rows.push((START_MENU_MOVIE, module, true, loads(module), false));
    }
    // Another movie's command loads the module as named, the base campaign included, the add-in not asked about
    // (0x0051B977 to 0x0051BA7D).
    for movie in ["newgame", "startmenu", "startmenu22", "chargen", ""] {
        rows.push((movie, SINGLE_PLAYER_MODULE, true, loads(SINGLE_PLAYER_MODULE), false));
    }
    for (movie, module, enabled, step, asks) in rows {
        let (got, asked) = load(movie, module, enabled);
        assert_eq!(got, step, "{movie} {module}");
        let expected: Vec<&str> = if asks { vec![CAMPAIGN_ADD_IN] } else { vec![] };
        assert_eq!(asked, expected, "{movie} {module}");
    }
    assert_eq!(NEW_GAME_SCREEN, "NewGame");
    assert_eq!(START_MENU_MOVIE, "startmenu2");
    assert_eq!(SINGLE_PLAYER_MODULE, "single player");
    assert_eq!(CAMPAIGN_ADD_IN, "DAO_PRC_EP_1");
}
