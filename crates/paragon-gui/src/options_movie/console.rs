//! The console's options screen, `gp_optionsmenu.gfx`: its `Online` tab becomes `Paragon`, and its `Audio/Video` tab,
//! whose only picture setting is the gamma, gets the PC's.
//!
//! The Paragon tab is made from the [`Section`]s the PC's `optionsmenu.gfx` is. Every control reads and writes the same
//! `ClientOptions` values as the PC's, by the movie's own `OptionsUtils`.

use super::{Choice, Section, Tab, control_instance};
use crate::as2::{
    self, add, call, call_global, dyn_member, float, get_value, give, if_then, if_then_else, int, member, null, param,
    path, run, send, set_dyn_member, set_member, talk, text, this,
};
use crate::patch::{self, Op};

const ONLINE_GROUP_EXPORT: &str = "OnlineControls_grp";
const PARAGON_TAB_LABEL: &str = "Paragon";
const PARAGON_HEADER_EXPORT: &str = "ParagonSectionHeader";
/// The text clip of the header bar taken from the `Online` tab (`Connection`).
const HEADER_LABEL: &str = "LabelConnection_mc";
const PATCH_MARKER: &str = "_paragonPatched";

// Where the screen's own groups place a control of each kind (`GameControls_grp`), and the heights they give them.
const CHECKBOX_X: i32 = 53;
const HEADER_X: i32 = 32;
const PICKER_LABEL_X: i32 = 81;
const PICKER_X: f32 = 55.9;
const PICKER_Y_OFFSET: f32 = 19.45;
const BUTTON_X: i32 = 52;
const SECTION_GAP: i32 = 8;
const HEADER_PITCH: i32 = 55;
const TOGGLE_PITCH: i32 = 35;
const PICKER_PITCH: i32 = 70;
const BUTTON_PITCH: i32 = 46;

/// Where the PC's picture settings start in `AudioControls_grp`: below the gamma's grey bars, which end at 442, with room
/// for the first picker's label, which stands above its place.
const VIDEO_START_Y: i32 = 485;

const TAB_CLICK_SOUND: i32 = 126;
/// The seconds the new screen mode is shown before it is put back, as in the PC's `CommitOptions`.
const KEEP_MODE_SECONDS: i32 = 15;

// The PC options screen's strings (Localization.as).
const LOC_LOW: i32 = 325_487;
const LOC_MEDIUM: i32 = 325_490;
const LOC_HIGH: i32 = 325_486;
const LOC_VERY_HIGH: i32 = 325_485;
const LOC_OFF: i32 = 325_617;
const LOC_ANTIALIASING_ENTRY: i32 = 398_797;
const LOC_SCREEN_SETTINGS_CHANGED: i32 = 371_234;
const LOC_KEEP_SETTINGS: i32 = 371_236;
const LOC_REVERT: i32 = 371_237;

/// Patches the console's options screen with the Paragon tab's `sections` and the frame rate limit, which stands beneath
/// the vertical sync as on the PC.
///
/// Returns `movie` unchanged where it is patched already, and `None` where it is not that movie.
pub fn patch_console_options(movie: &[u8], sections: &[Section], fps_limit: &Choice) -> Option<Vec<u8>> {
    let online_group = patch::exported_character(movie, ONLINE_GROUP_EXPORT)?;
    if as2::holds_name(movie, PATCH_MARKER) {
        return Some(movie.to_vec());
    }

    // The group's first header bar heads the Paragon sections; everything placed in the group goes.
    let online_children = patch::instances_of(movie, online_group);
    let header = online_children.iter().find(|c| c.name.is_empty() && c.y == 0)?;
    let mut out = patch::export_character(movie, header.character, PARAGON_HEADER_EXPORT)?;
    for child in online_children {
        out = patch::remove_placed(&out, online_group, child.depth)?;
    }

    // The Paragon tab's own sections first, then those the PC's other tabs have room for: the console's do not.
    let ordered: Vec<&Section> = sections
        .iter()
        .filter(|s| s.tab == Tab::Paragon)
        .chain(sections.iter().filter(|s| s.tab != Tab::Paragon))
        .filter(|s| !s.toggles.is_empty() || !s.choices.is_empty() || !s.buttons.is_empty())
        .collect();
    patch::append_do_action(&out, &options_script(&ordered, fps_limit))
}

/// `OptionsMenu.member.member...`.
fn menu(members: &[&str]) -> Vec<u8> {
    path("OptionsMenu", members)
}

/// Controls being placed one below the other in a group's setup function, where `this` is the group.
struct Column {
    /// The `OptionsMenu` list the pad steps through.
    list: &'static str,
    y: i32,
    statements: Vec<Vec<u8>>,
}

impl Column {
    fn new(list: &'static str, y: i32) -> Self {
        Self {
            list,
            y,
            statements: Vec::new(),
        }
    }

    fn header(&mut self, title: &str) {
        if !self.statements.is_empty() {
            self.y += SECTION_GAP;
        }
        let name = format!("ParagonSec{}_mc", self.statements.len());
        let args = vec![this(), text(name), text(title), int(self.y)];
        self.statements.push(run(menu(&[]), "_paragonHeader", args));
        self.y += HEADER_PITCH;
    }

    fn control(&mut self, helper: &str, option: &str, texts: Vec<Vec<u8>>, pitch: i32) {
        let mut args = vec![
            this(),
            menu(&[self.list]),
            text(control_instance(option)),
            int(self.y),
            text(option),
        ];
        args.extend(texts);
        self.statements.push(run(menu(&[]), helper, args));
        self.y += pitch;
    }

    fn toggle(&mut self, option: &str, label: Vec<u8>, tooltip: Vec<u8>) {
        self.control("_paragonToggle", option, vec![label, tooltip], TOGGLE_PITCH);
    }

    fn picker(&mut self, option: &str, label: Vec<u8>, tooltip: Vec<u8>, values: Vec<u8>) {
        self.control("_paragonPicker", option, vec![label, tooltip, values], PICKER_PITCH);
    }

    fn choice(&mut self, choice: &Choice) {
        let values = as2::array(choice.values.iter().map(text).collect());
        self.picker(&choice.option, text(&choice.label), text(&choice.tooltip), values);
    }

    fn button(&mut self, option: &str, label: &str) {
        self.control("_paragonButton", option, vec![text(label)], BUTTON_PITCH);
    }

    /// The controls placed, then the scrolling window told of their height.
    fn finish(mut self) -> Vec<u8> {
        let window = menu(&["m_mcScrollingWindow", "Scrollable_mc"]);
        self.statements.push(run(window, "UpdateScrollValues", vec![]));
        patch::join(&self.statements)
    }
}

/// `group.attachMovie(symbol, name, group.getNextHighestDepth());`, then its place.
fn attach(group: Vec<u8>, symbol: &str, name: Vec<u8>, x: Vec<u8>, y: Vec<u8>) -> Vec<u8> {
    let depth = call(group.clone(), "getNextHighestDepth", vec![]);
    let clip = dyn_member(group.clone(), name.clone());
    patch::join(&[
        run(group, "attachMovie", vec![text(symbol), name, depth]),
        set_member(clip.clone(), "_x", x),
        set_member(clip, "_y", y),
    ])
}

/// `_root[name + "_init"] = setup;`: the function `GUI.Element` sets the clip of that name up with.
fn set_up(name: Vec<u8>, setup: Vec<u8>) -> Vec<u8> {
    set_dyn_member(path("_root", &[]), add(name, text("_init")), setup)
}

/// `_paragonHeader(group, name, title, y)`: a section's header bar.
fn header_helper() -> Vec<u8> {
    let (group, name, title, y) = (param(0), param(1), param(2), param(3));
    let clip = dyn_member(group.clone(), name.clone());
    let label_setup = patch::function(&run(
        this(),
        "SetText",
        vec![member(member(this(), "_parent"), "_paragonTitle")],
    ));
    patch::function_with_params(
        &["group", "name", "title", "y"],
        &patch::join(&[
            attach(group, PARAGON_HEADER_EXPORT, name, int(HEADER_X), y),
            set_member(clip.clone(), "_paragonTitle", title.clone()),
            set_member(clip.clone(), &format!("{HEADER_LABEL}_init"), label_setup),
            run(member(clip, HEADER_LABEL), "SetText", vec![title]),
        ]),
    )
}

/// `_paragonToggle(group, list, name, y, option, label, tooltip)`: a checkbox.
fn toggle_helper() -> Vec<u8> {
    let (group, list, name, y) = (param(0), param(1), param(2), param(3));
    let setup = call(
        path("OptionsUtils", &[]),
        "MakeOptionToggleInit",
        vec![param(4), param(5), param(6)],
    );
    patch::function_with_params(
        &["group", "list", "name", "y", "option", "label", "tooltip"],
        &patch::join(&[
            set_up(name.clone(), setup),
            attach(group.clone(), "checkbox_mc", name.clone(), int(CHECKBOX_X), y),
            run(list, "push", vec![dyn_member(group, name)]),
        ]),
    )
}

/// `_paragonPicker(group, list, name, y, option, label, tooltip, values)`: a list of values with its label above.
fn picker_helper() -> Vec<u8> {
    let (group, list, name, y, label) = (param(0), param(1), param(2), param(3), param(5));
    let label_name = add(name.clone(), text("Label"));
    let setup = call(
        path("OptionsUtils", &[]),
        "MakePickerInit",
        vec![
            param(4),
            param(5),
            param(6),
            param(7),
            null(),
            menu(&["PickEntryCallBack"]),
        ],
    );
    patch::function_with_params(
        &["group", "list", "name", "y", "option", "label", "tooltip", "values"],
        &patch::join(&[
            set_up(name.clone(), setup),
            attach(
                group.clone(),
                "txt_PotionOption",
                label_name.clone(),
                int(PICKER_LABEL_X),
                y.clone(),
            ),
            run(dyn_member(group.clone(), label_name), "SetText", vec![label]),
            attach(
                group.clone(),
                "Picker",
                name.clone(),
                float(PICKER_X),
                add(y, float(PICKER_Y_OFFSET)),
            ),
            run(list, "push", vec![dyn_member(group, name)]),
        ]),
    )
}

/// `_paragonButton(group, list, name, y, option, label)`: a button that sets its option to 1.
fn button_helper() -> Vec<u8> {
    let (group, list, name, y, option, label) = (param(0), param(1), param(2), param(3), param(4), param(5));
    let clip = dyn_member(group.clone(), name.clone());
    let own_label = member(this(), "_paragonLabel");
    let state_label = |state: &str| {
        run(
            member(member(this(), state), "ButtonText_MC"),
            "SetText",
            vec![own_label.clone()],
        )
    };
    let setup = patch::function(&patch::join(&[
        run(this(), "SetText", vec![own_label.clone()]),
        state_label("RollOver_mc"),
        state_label("Disable_mc"),
        set_member(
            this(),
            "OnButtonAction",
            patch::function(&send(member(this(), "_paragonMessage"))),
        ),
    ]));
    let message = add(add(text(super::SET_MESSAGE), option), text(" 1"));
    patch::function_with_params(
        &["group", "list", "name", "y", "option", "label"],
        &patch::join(&[
            set_up(name.clone(), setup),
            attach(group, "Btn_StorageDev", name, int(BUTTON_X), y),
            set_member(clip.clone(), "_paragonLabel", label),
            set_member(clip.clone(), "_paragonMessage", message),
            run(list, "push", vec![clip]),
        ]),
    )
}

/// `_paragonValues(attribute, entry, list, n)`: `list` with the texts of the values `ClientOptions.<attribute>` lists,
/// from the `n`th on. Given an `entry`, each is written into it, and 0 is `Off`
/// (`OptionsUtils.SliderPickerLabelsChanged`).
fn values_helper() -> Vec<u8> {
    let (attribute, entry, list, n) = (param(0), param(1), param(2), param(3));
    let listed = add(text("ClientOptions."), attribute.clone());
    let value = get_value(add(add(listed.clone(), text(".")), n.clone()));
    let written = if_then_else(
        as2::equals(value.clone(), int(0)),
        talk(LOC_OFF),
        call(
            path("StringUtils", &[]),
            "ReplaceArgs",
            vec![entry.clone(), value.clone()],
        ),
    );
    let count = call(path("ExternalCommands", &[]), "GetNumMembers", vec![listed]);
    let more = patch::join(&[count, n.clone(), patch::do_op(Op::Greater)]);
    let next = call(
        menu(&[]),
        "_paragonValues",
        vec![attribute, entry.clone(), list.clone(), add(n, int(1))],
    );
    patch::function_with_params(
        &["attribute", "entry", "list", "n"],
        &patch::join(&[
            if_then(
                more,
                patch::join(&[
                    run(list.clone(), "push", vec![if_then_else(entry, written, value)]),
                    give(next),
                ]),
            ),
            give(list),
        ]),
    )
}

/// The PC's picture settings, in the order of its `Video` tab (`SetupOptionsMenuInitFunctions`, optionsmenu.gfx).
fn video_controls(fps_limit: &Choice) -> Vec<u8> {
    let listed = |attribute: &str, entry: Vec<u8>| {
        let args = vec![text(attribute), entry, as2::array(vec![]), int(0)];
        call(menu(&[]), "_paragonValues", args)
    };
    let levels = |ids: &[i32]| as2::array(ids.iter().map(|&id| talk(id)).collect());
    let mut column = Column::new("m_aAudioOptions", VIDEO_START_Y);
    column.picker(
        "ScreenResIndex",
        talk(325_600),
        talk(394_687),
        listed("ScreenResList", null()),
    );
    column.toggle("VideoOptions.FullScreen", talk(325_599), talk(394_688));
    column.toggle("VideoOptions.UseVSync", talk(325_602), talk(394_690));
    column.choice(fps_limit);
    column.picker(
        "VideoOptions.TexturePack",
        talk(376_831),
        talk(394_692),
        levels(&[LOC_LOW, LOC_MEDIUM, LOC_HIGH]),
    );
    column.picker(
        "VideoOptions.GraphicsDetailLevel",
        talk(376_830),
        talk(394_691),
        levels(&[LOC_LOW, LOC_MEDIUM, LOC_HIGH, LOC_VERY_HIGH]),
    );
    column.picker(
        "AntialiasIndex",
        talk(325_616),
        talk(395_034),
        listed("AntialiasList", talk(LOC_ANTIALIASING_ENTRY)),
    );
    column.toggle("VideoOptions.EnableFrameBufferEffects", talk(325_611), talk(395_035));
    column.finish()
}

/// The Paragon tab's controls.
fn paragon_controls(sections: &[&Section]) -> Vec<u8> {
    let mut column = Column::new("m_aOnlineOptions", 0);
    for section in sections {
        if !section.title.is_empty() {
            column.header(&section.title);
        }
        for toggle in &section.toggles {
            column.toggle(&toggle.option, text(&toggle.label), text(&toggle.tooltip));
        }
        for choice in &section.choices {
            column.choice(choice);
        }
        for button in &section.buttons {
            column.button(&button.option, &button.label);
        }
    }
    column.finish()
}

fn screen_resolution() -> Vec<u8> {
    get_value(text("ClientOptions.ScreenResIndex"))
}

fn full_screen() -> Vec<u8> {
    get_value(text("ClientOptions.VideoOptions.FullScreen"))
}

/// The PC's `CommitOptions` (optionsmenu.gfx): a changed resolution or screen mode is applied, then kept only if the
/// player says so in time. The console's has the countdown and the way back (`UpdateCountDown`, `SettingsFallback`)
/// without the question.
fn commit_script() -> Vec<u8> {
    let stop_countdown = || {
        patch::join(&[
            call_global("clearInterval", vec![menu(&["ms_nTimerID"])]),
            patch::do_op(Op::Pop),
        ])
    };
    let external = |args: &[&str]| {
        run(
            path("ExternalCommands", &[]),
            "SendMessageArgs",
            args.iter().map(|&arg| text(arg)).collect(),
        )
    };
    let keep = patch::function(&patch::join(&[
        external(&["GUI.DialogBoxClosed"]),
        stop_countdown(),
        external(&["GameModeController.HideGUIScreen", "Options"]),
    ]));
    let revert = patch::function(&patch::join(&[
        external(&["GUI.DialogBoxClosed"]),
        run(menu(&[]), "SettingsFallback", vec![]),
    ]));
    let unchanged = |old: &str, now: Vec<u8>| as2::equals(menu(&[old]), now);
    let ask = patch::join(&[
        send(text("ClientOptions.CommitOptions")),
        run(
            path("Popups", &[]),
            "ShowDialogBox",
            vec![
                add(talk(LOC_SCREEN_SETTINGS_CHANGED), text("\n\n ")),
                talk(LOC_KEEP_SETTINGS),
                keep,
                talk(LOC_REVERT),
                revert,
            ],
        ),
        stop_countdown(),
        set_member(menu(&[]), "ms_nCount", int(KEEP_MODE_SECONDS)),
        set_member(
            menu(&[]),
            "ms_nTimerID",
            call_global("setInterval", vec![menu(&["UpdateCountDown"]), int(1000)]),
        ),
    ]);
    let commit = patch::function(&if_then_else(
        unchanged("ms_nOldResIndex", screen_resolution()),
        if_then_else(
            unchanged("ms_nOldScreenState", full_screen()),
            run(menu(&[]), "_paragonCommit", vec![]),
            ask.clone(),
        ),
        ask,
    ));
    // The screen stays open after it, and takes the pad again.
    let fallback = patch::function(&patch::join(&[
        run(menu(&[]), "_paragonFallback", vec![]),
        set_member(menu(&[]), "bWaitingToExit", as2::boolean(false)),
    ]));
    patch::join(&[
        set_member(menu(&[]), "_paragonCommit", menu(&["CommitOptions"])),
        set_member(menu(&[]), "CommitOptions", commit),
        set_member(menu(&[]), "_paragonFallback", menu(&["SettingsFallback"])),
        set_member(menu(&[]), "SettingsFallback", fallback),
    ])
}

/// The script added to the first frame, after `OptionsMenu` is defined: it wraps `StartScene`, which makes the clips'
/// setup functions, to put Paragon's in their place.
fn options_script(sections: &[&Section], fps_limit: &Choice) -> Vec<u8> {
    let tab_setup = patch::function(&patch::join(&[
        set_member(this(), "m_nSoundType", int(TAB_CLICK_SOUND)),
        set_member(
            this(),
            "OnButtonAction",
            call(menu(&[]), "OptionTabAction", vec![text("Online")]),
        ),
        set_member(
            this(),
            "ButtonText_MC_init",
            patch::function(&run(this(), "SetText", vec![text(PARAGON_TAB_LABEL)])),
        ),
    ]));
    let paragon_setup = patch::function(&patch::join(&[
        set_member(menu(&[]), "m_mcOnlineOptions", this()),
        set_member(menu(&[]), "m_aOnlineOptions", as2::array(vec![])),
        paragon_controls(sections),
    ]));
    let audio_setup = patch::function(&patch::join(&[
        run(path("_root", &["_paragonAudioSetup"]), "call", vec![this()]),
        video_controls(fps_limit),
    ]));
    let root = || path("_root", &[]);
    let start_scene = patch::function(&patch::join(&[
        run(menu(&["_paragonStartScene"]), "call", vec![this()]),
        set_member(root(), "OnlineTab_mc_init", menu(&["_paragonTabSetup"])),
        set_member(root(), "OnlineControls_grp_mc_init", menu(&["_paragonGroupSetup"])),
        set_member(
            root(),
            "_paragonAudioSetup",
            path("_root", &["AudioControls_grp_mc_init"]),
        ),
        set_member(root(), "AudioControls_grp_mc_init", menu(&["_paragonAudioVideoSetup"])),
        set_member(menu(&[]), "ms_nOldResIndex", screen_resolution()),
        set_member(menu(&[]), "ms_nOldScreenState", full_screen()),
    ]));
    if_then(
        as2::not(menu(&[PATCH_MARKER])),
        patch::join(&[
            set_member(menu(&[]), PATCH_MARKER, int(1)),
            set_member(menu(&[]), "_paragonHeader", header_helper()),
            set_member(menu(&[]), "_paragonToggle", toggle_helper()),
            set_member(menu(&[]), "_paragonPicker", picker_helper()),
            set_member(menu(&[]), "_paragonButton", button_helper()),
            set_member(menu(&[]), "_paragonValues", values_helper()),
            set_member(menu(&[]), "_paragonTabSetup", tab_setup),
            set_member(menu(&[]), "_paragonGroupSetup", paragon_setup),
            set_member(menu(&[]), "_paragonAudioVideoSetup", audio_setup),
            set_member(menu(&[]), "_paragonStartScene", menu(&["StartScene"])),
            set_member(menu(&[]), "StartScene", start_scene),
            commit_script(),
        ]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "ruffle")]
    use crate::options_movie::Toggle;

    fn fps_limit() -> Choice {
        Choice {
            option: "FpsLimit".into(),
            label: "FPS Limit".into(),
            tooltip: "Cap frame rate without relying on V-Sync (30–120 FPS).".into(),
            values: [
                "Off", "30 FPS", "40 FPS", "45 FPS", "60 FPS", "72 FPS", "75 FPS", "90 FPS", "120 FPS",
            ]
            .map(str::to_owned)
            .to_vec(),
            dropdown: false,
        }
    }

    #[test]
    fn non_console_options_returns_none() {
        assert!(patch_console_options(b"not a swf", &[], &fps_limit()).is_none());
    }

    #[cfg(feature = "ruffle")]
    #[test]
    fn ruffle_runs_console_options_paragon_tab_with_shared_client_options() {
        use crate::gfx;
        use crate::player::{ExternalValue, Gui, Host, Reply};
        use paragon_core::gui::tree::observer::Walk;
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};

        struct MockHost {
            values: Arc<Mutex<HashMap<String, String>>>,
            messages: Arc<Mutex<Vec<String>>>,
        }

        impl MockHost {
            fn handle_msg(&self, msg: &str) {
                self.messages.lock().unwrap().push(msg.to_owned());
                if let Some(rest) = msg.strip_prefix("ClientOptions.SetClientOptionMessage ") {
                    let mut parts = rest.split_whitespace();
                    if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                        self.values.lock().unwrap().insert(k.to_owned(), v.to_owned());
                    }
                }
            }
        }

        impl Host for MockHost {
            fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
                match name {
                    "SendMessage" => {
                        self.handle_msg(args);
                        None
                    }
                    "GetValue" => {
                        let key = args.strip_prefix("ClientOptions.").unwrap_or(args);
                        let v = self.values.lock().unwrap().get(key).cloned().unwrap_or_default();
                        Some(Reply(ExternalValue::String(v), None))
                    }
                    "GetNumMembers" => {
                        let listed = format!("{}.", args.strip_prefix("ClientOptions.").unwrap_or(args));
                        let values = self.values.lock().unwrap();
                        let count = values.keys().filter(|k| k.starts_with(&listed)).count();
                        Some(Reply(ExternalValue::Number(count as f64), None))
                    }
                    _ => None,
                }
            }

            fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
                match name {
                    "GetValue" | "GetString" | "GetNumber" => {
                        let path = match args.first() {
                            Some(ExternalValue::String(s)) => s.as_str(),
                            _ => "",
                        };
                        let key = path.strip_prefix("ClientOptions.").unwrap_or(path);
                        let val = self.values.lock().unwrap().get(key).cloned().unwrap_or_default();
                        if name == "GetNumber" {
                            ExternalValue::Number(val.parse().unwrap_or(0.0))
                        } else {
                            ExternalValue::String(val)
                        }
                    }
                    "GetBool" => {
                        let path = match args.first() {
                            Some(ExternalValue::String(s)) => s.as_str(),
                            _ => "",
                        };
                        let key = path.strip_prefix("ClientOptions.").unwrap_or(path);
                        let on = self
                            .values
                            .lock()
                            .unwrap()
                            .get(key)
                            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                        ExternalValue::Bool(on)
                    }
                    "SendMessage" | "SendMessageArgs" => {
                        let msg = args
                            .iter()
                            .filter_map(|v| match v {
                                ExternalValue::String(s) => Some(s.clone()),
                                ExternalValue::Number(n) => Some(format!("{}", *n as i64)),
                                ExternalValue::Bool(b) => Some(if *b { "1".into() } else { "0".into() }),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        self.handle_msg(&msg);
                        ExternalValue::Undefined
                    }
                    "GetStringById" => ExternalValue::String("LOC".into()),
                    _ => ExternalValue::Undefined,
                }
            }
        }

        let Some(game_dir) = std::env::var_os("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .or_else(paragon_assets::detect_install)
        else {
            return;
        };
        let profile = paragon_assets::profile_folder();
        let Ok(index) = paragon_assets::Index::build(&game_dir, profile.as_deref(), None) else {
            return;
        };
        let index = Arc::new(index);
        let Ok(raw) = index.read("gp_optionsmenu.gfx") else {
            return;
        };
        let (swf, _) = gfx::to_swf(&raw, &mut |_| None).expect("convert gp_optionsmenu.gfx");

        let sections = vec![
            Section {
                title: "Interface".into(),
                tab: Tab::Paragon,
                column: None,
                toggles: vec![Toggle {
                    option: "Movies.DisableIntroMovies".into(),
                    label: "Disable intro movies".into(),
                    tooltip: "Skip startup logos.".into(),
                }],
                choices: vec![
                    Choice {
                        option: "ui_scale".into(),
                        label: "UI Scale".into(),
                        tooltip: "Scale the UI.".into(),
                        values: vec!["Auto (100%)".into(), "Large (115%)".into(), "Max (125%)".into()],
                        dropdown: true,
                    },
                    Choice {
                        option: "font_size".into(),
                        label: "Font Size".into(),
                        tooltip: "Adjust text size.".into(),
                        values: (10..=16).map(|n| n.to_string()).collect(),
                        dropdown: false,
                    },
                ],
                buttons: vec![],
            },
            Section {
                title: "Debug".into(),
                tab: Tab::Paragon,
                column: None,
                toggles: vec![Toggle {
                    option: "show_stats".into(),
                    label: "Show stats".into(),
                    tooltip: "Toggle FPS overlay.".into(),
                }],
                choices: vec![],
                buttons: vec![],
            },
        ];

        let patched = patch_console_options(&swf, &sections, &fps_limit()).expect("patch gp_optionsmenu.gfx");
        // Idempotent second call returns identical bytes.
        assert_eq!(
            patch_console_options(&patched, &sections, &fps_limit()).as_deref(),
            Some(patched.as_slice())
        );

        let online_group = patch::exported_character(&patched, ONLINE_GROUP_EXPORT).unwrap();
        assert!(
            patch::instances_of(&patched, online_group).is_empty(),
            "dead online controls must be stripped"
        );

        let values = Arc::new(Mutex::new(HashMap::from([
            ("GUI.SignedIn".to_owned(), "1".to_owned()),
            ("Movies.DisableIntroMovies".to_owned(), "1".to_owned()),
            ("ui_scale".to_owned(), "1".to_owned()),
            ("font_size".to_owned(), "2".to_owned()),
            ("show_stats".to_owned(), "0".to_owned()),
            ("FpsLimit".to_owned(), "4".to_owned()),
            ("ScreenResIndex".to_owned(), "1".to_owned()),
            ("ScreenResList.0".to_owned(), "1280 x 720".to_owned()),
            ("ScreenResList.1".to_owned(), "1920 x 1080".to_owned()),
            ("AntialiasIndex".to_owned(), "1".to_owned()),
            ("AntialiasList.0".to_owned(), "0".to_owned()),
            ("AntialiasList.1".to_owned(), "4".to_owned()),
            ("VideoOptions.FullScreen".to_owned(), "0".to_owned()),
        ])));
        let messages = Arc::new(Mutex::new(Vec::new()));

        let files_index = Arc::clone(&index);
        let files: crate::player::Files = Box::new(move |url| {
            let file = url.rsplit('/').next().unwrap_or(url);
            let gfx_name = file.strip_suffix(".swf").map(|s| format!("{s}.gfx"));
            let bytes = files_index
                .read(file)
                .ok()
                .or_else(|| gfx_name.as_deref().and_then(|g| files_index.read(g).ok()))?;
            gfx::to_swf(&bytes, &mut |_| None).ok().map(|(swf, _)| Arc::from(swf))
        });
        let view = (1280, 720);
        let renderer = ruffle_render::backend::null::NullRenderer::new(ruffle_core::ViewportDimensions {
            width: view.0,
            height: view.1,
            scale_factor: 1.0,
        });
        let mut gui = Gui::new(
            Box::new(renderer),
            &patched,
            "gp_optionsmenu",
            view,
            files,
            Some(Box::new(MockHost {
                values: Arc::clone(&values),
                messages: Arc::clone(&messages),
            })),
            &[],
        )
        .expect("start gp_optionsmenu in Ruffle");

        let pump = |gui: &mut Gui, values: &Arc<Mutex<HashMap<String, String>>>| {
            gui.process_observer_batches();
            gui.pump_tokens(
                0.033,
                || (),
                |(), path| {
                    let text = path
                        .strip_prefix("ClientOptions.")
                        .and_then(|key| values.lock().unwrap().get(key).cloned());
                    Walk { trail: 0, text }
                },
            );
        };

        for _ in 0..32 {
            gui.tick(0.0);
            if gui.is_ready() {
                break;
            }
        }
        assert!(gui.is_ready(), "gp_optionsmenu must preload");
        gui.invoke("_root", "StartSceneFromGame", &[]);
        for _ in 0..8 {
            gui.tick(33.0);
            pump(&mut gui, &values);
        }

        assert_eq!(
            gui.get_variable("_global.OptionsMenu.OptionGroups.length"),
            ExternalValue::Number(4.0),
            "Game, Controls, Audio/Video, Paragon"
        );

        // Down from Game (0) to Controls (1) and Audio/Video (2).
        for _ in 0..2 {
            gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(2.0)]);
            for _ in 0..4 {
                gui.tick(33.0);
                pump(&mut gui, &values);
            }
        }
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.ms_nCurrentTab"),
            ExternalValue::Number(3.0)
        );
        // The console's own five, then the PC's picture settings.
        let names: Vec<ExternalValue> = (0..13)
            .map(|n| gui.get_variable(&format!("_global.OptionsMenu.m_aAudioOptions.{n}._name")))
            .collect();
        assert_eq!(
            names,
            [
                "OptSoundFXVolume_mc",
                "OptMusicVolume_mc",
                "OptDialogVolume_mc",
                "OptSubtitles_mc",
                "OptGamma_mc",
                "OptScreenResIndex_mc",
                "OptVideoOptions_FullScreen_mc",
                "OptVideoOptions_UseVSync_mc",
                "OptFpsLimit_mc",
                "OptVideoOptions_TexturePack_mc",
                "OptVideoOptions_GraphicsDetailLevel_mc",
                "OptAntialiasIndex_mc",
                "OptVideoOptions_EnableFrameBufferEffects_mc",
            ]
            .map(|name| ExternalValue::String(name.to_owned()))
        );
        let shown = |gui: &mut Gui, clip: &str| {
            gui.invoke(
                &format!("_global.OptionsMenu.m_mcAudioOptions.{clip}.PickerButton_mc"),
                "GetButtonText",
                &[],
            )
        };
        assert_eq!(
            shown(&mut gui, "OptFpsLimit_mc"),
            ExternalValue::String("60 FPS".to_owned())
        );
        assert_eq!(
            shown(&mut gui, "OptScreenResIndex_mc"),
            ExternalValue::String("1920 x 1080".to_owned())
        );

        // Into the tab, down to the FPS limit, then right: 60 to 72 FPS.
        gui.invoke("_global.OptionsMenu", "ConfirmAction", &[]);
        for _ in 0..4 {
            gui.tick(33.0);
        }
        for _ in 0..8 {
            gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(2.0)]);
            gui.tick(33.0);
        }
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.SelectedOption"),
            ExternalValue::Number(8.0)
        );
        gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(4.0)]);
        gui.tick(33.0);
        assert_eq!(
            values.lock().unwrap().get("FpsLimit").map(String::as_str),
            Some("5"),
            "right on the FPS limit sets it (msgs: {:?})",
            messages.lock().unwrap()
        );

        // Up to the resolution and left: the change asks before the screen closes, and going back restores it.
        for _ in 0..3 {
            gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(1.0)]);
            gui.tick(33.0);
        }
        gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(3.0)]);
        gui.tick(33.0);
        let resolution = || values.lock().unwrap().get("ScreenResIndex").cloned();
        assert_eq!(resolution().as_deref(), Some("0"));
        gui.invoke("_global.OptionsMenu", "CommitOptions", &[]);
        gui.tick(33.0);
        assert!(
            !messages
                .lock()
                .unwrap()
                .iter()
                .any(|m| m == "GameModeController.HideGUIScreen Options"),
            "a new resolution is asked about before the screen closes"
        );
        gui.invoke("_global.OptionsMenu", "SettingsFallback", &[]);
        gui.tick(33.0);
        assert_eq!(resolution().as_deref(), Some("1"));

        // Back to the tabs, then down to Paragon.
        gui.invoke("_global.OptionsMenu", "CancelAction", &[]);
        for _ in 0..4 {
            gui.tick(33.0);
        }
        gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(2.0)]);
        for _ in 0..4 {
            gui.tick(33.0);
            pump(&mut gui, &values);
        }
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.ms_nCurrentTab"),
            ExternalValue::Number(1.0),
            "the Paragon tab is the Online group, whose defaults are Tab::Paragon's"
        );
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.m_aOnlineOptions.length"),
            ExternalValue::Number(4.0),
            "All 4 Paragon controls (2 toggles + 2 pickers) must be registered for gamepad navigation"
        );

        // Enter the Paragon sub-options (`ConfirmAction`) and verify `SetCurrentSubOptions` binds `m_aOnlineOptions`.
        gui.invoke("_global.OptionsMenu", "ConfirmAction", &[]);
        for _ in 0..4 {
            gui.tick(33.0);
        }
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.m_aCurrentSubOptions.length"),
            ExternalValue::Number(4.0)
        );
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.SelectedOption"),
            ExternalValue::Number(0.0)
        );
        // Verify native gold section header bar (`ParagonSec0_mc`) renders the section title (`"Interface"`).
        assert_eq!(
            gui.invoke(
                "_global.OptionsMenu.m_mcOnlineOptions.ParagonSec0_mc.LabelConnection_mc",
                "GetText",
                &[],
            ),
            ExternalValue::String("Interface".to_owned())
        );
        // Verify Picker picked up the saved `ClientOptions.ui_scale = 1` ("Large (115%)").
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.m_mcOnlineOptions.Optui_scale_mc.PickedEntry"),
            ExternalValue::Number(1.0)
        );
        assert_eq!(
            gui.invoke(
                "_global.OptionsMenu.m_mcOnlineOptions.Optui_scale_mc.PickerButton_mc",
                "GetButtonText",
                &[],
            ),
            ExternalValue::String("Large (115%)".to_owned())
        );

        // Toggle option 0 (`Movies.DisableIntroMovies`, currently 1 -> 0) via `ConfirmAction` (A button).
        gui.invoke("_global.OptionsMenu", "ConfirmAction", &[]);
        gui.tick(33.0);
        assert_eq!(
            values
                .lock()
                .unwrap()
                .get("Movies.DisableIntroMovies")
                .map(String::as_str),
            Some("0"),
            "Pressing A on first Paragon toggle must send ClientOptions.SetClientOptionMessage (msgs: {:?})",
            messages.lock().unwrap()
        );

        // Move down to `Optui_scale_mc` (option 1) and press Right (direction 4) -> cycles `ui_scale` 1 -> 2.
        gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(2.0)]);
        gui.tick(33.0);
        gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(4.0)]);
        gui.tick(33.0);
        assert_eq!(
            values.lock().unwrap().get("ui_scale").map(String::as_str),
            Some("2"),
            "Pressing Right on UI Scale picker must send ClientOptions.SetClientOptionMessage ui_scale 2 (msgs: {:?})",
            messages.lock().unwrap()
        );
    }
}
