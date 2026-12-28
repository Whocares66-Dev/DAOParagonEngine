//! Native `gp_optionsmenu.gfx` (Console / Ferelden on the Couch) patching for the `Paragon` options tab.
//!
//! Adds a 5th `Paragon` tab directly beneath `Video` in `OptionTabsGroup` (`OptionTab` sprite), strips the dead
//! console `OnlineControls_grp` telemetry/EULA placeholders, and populates `OnlineControls_grp_mc` from the exact
//! same [`Section`] list that drives PC `optionsmenu.gfx`. Every toggle, picker, and action button reads/writes the
//! same `ClientOptions.*` tokens and `ClientOptions.SetClientOptionMessage` / `RestoreDefaults 1` messages as PC so
//! both UIs share one source of truth and never drift out of sync.

use super::{Choice, Section, Tab, Toggle, VideoControls, control_instance};
use crate::patch::{self, Op, Placement, Value};

const TABS_GROUP_EXPORT: &str = "OptionTabsGroup";
const TAB_SYMBOL_EXPORT: &str = "OptionTab";
const ONLINE_GROUP_EXPORT: &str = "OnlineControls_grp";
const ONLINE_TAB_INSTANCE: &str = "OnlineTab_mc";
const PARAGON_TAB_INSTANCE: &str = "ParagonTab_mc";
const PARAGON_TAB_LABEL: &str = "Paragon";
const PARAGON_HEADER_EXPORT: &str = "ParagonSectionHeader";
const PARAGON_HEADER_LABEL_CHILD: &str = "LabelConnection_mc";
const PARAGON_TAB_INDEX: i32 = 4;
const TAB_SPACING_Y: i32 = 34;

const CHECKBOX_X: i32 = 53;
const HEADER_X: i32 = 32;
const PICKER_LABEL_X: i32 = 81;
const PICKER_X: f32 = 55.9;
const PICKER_Y_OFFSET: f32 = 19.45;
const BUTTON_X: i32 = 52;

const START_Y: i32 = 0;
const SECTION_GAP_Y: i32 = 8;
const HEADER_PITCH_Y: i32 = 55;
const TOGGLE_PITCH_Y: i32 = 35;
const PICKER_PITCH_Y: i32 = 70;
const BUTTON_PITCH_Y: i32 = 46;

const VIDEO_VSYNC: &str = "GPOptVSync_mc";
/// `GPOptVSync_mc`'s own `_y` on `gp_optionsmenu.gfx`'s Video tab, right beneath the full-screen checkbox: the added
/// toggle takes it and V-Sync moves down by the checkbox pitch.
const VIDEO_UNDER_FULL_SCREEN_Y: i32 = 113;
/// Index in `OptionsMenu.m_aVideoOptions` right after the full-screen checkbox (0: Resolution, 1: Fullscreen).
const VIDEO_UNDER_FULL_SCREEN_INDEX: i32 = 2;
/// Vertical origin of the added choice, right beneath V-Sync.
const VIDEO_UNDER_VSYNC_Y: i32 = VIDEO_UNDER_FULL_SCREEN_Y + 2 * TOGGLE_PITCH_Y;
/// Index in `OptionsMenu.m_aVideoOptions` right after V-Sync, once the toggle is in.
const VIDEO_UNDER_VSYNC_INDEX: i32 = 4;
/// Child clips inside `VideoControls_grp_mc` below `GPOptVSync_mc`, moved down by both added controls.
const VIDEO_CLIPS_BELOW_VSYNC: &[&str] = &[
    "GPOptGamma_mc",
    "GPOptTexture_mcLabel",
    "GPOptTexture_mc",
    "GPOptDetail_mcLabel",
    "GPOptDetail_mc",
    "GPOptAntialias_mcLabel",
    "GPOptAntialias_mc",
    "GPOptFBFX_mc",
];

/// Patches an uncompressed `gp_optionsmenu.gfx` SWF stream to add a native `Paragon` tab backed by `sections`,
/// and optionally inserts [`VideoControls`] on the Console `Video` tab.
///
/// Idempotent: returns `Some(copy)` unchanged if `ParagonTab_mc` is already placed, or `None` if `movie` is not
/// `gp_optionsmenu.gfx`.
pub fn patch_console_options(movie: &[u8], sections: &[Section], video: Option<&VideoControls>) -> Option<Vec<u8>> {
    let tabs_sprite = patch::exported_character(movie, TABS_GROUP_EXPORT)?;
    let tab_instances = patch::instances_of(movie, tabs_sprite);
    if tab_instances.iter().any(|i| i.name == PARAGON_TAB_INSTANCE) {
        return Some(movie.to_vec());
    }
    let online_tab = tab_instances.iter().find(|i| i.name == ONLINE_TAB_INSTANCE)?;
    let tab_char = patch::exported_character(movie, TAB_SYMBOL_EXPORT)?;
    let online_group = patch::exported_character(movie, ONLINE_GROUP_EXPORT)?;

    // Place `ParagonTab_mc` right below the 4th tab (`OnlineTab_mc`, relabeled "Video" by Ferelden on the Couch).
    let max_depth = tab_instances.iter().map(|i| i.depth).max().unwrap_or(online_tab.depth);
    let mut out = patch::place_in_sprite(
        movie,
        tabs_sprite,
        &[Placement {
            name: PARAGON_TAB_INSTANCE.to_owned(),
            character: tab_char,
            depth: max_depth.saturating_add(2),
            x: online_tab.x,
            y: online_tab.y + TAB_SPACING_Y,
        }],
    )?;

    // Find `OnlineControls_grp`'s native 437x48 gold-gradient section header sprite (matching `Game` and `Audio`
    // section bars at `x = 32, y = 0`) and export it before stripping the dead Online children.
    let online_children = patch::instances_of(&out, online_group);
    let native_header_char = online_children
        .iter()
        .find(|c| c.name.is_empty() && c.y == 0)
        .or_else(|| online_children.iter().find(|c| c.name.is_empty()))
        .map(|c| c.character)?;
    out = patch::export_character(&out, native_header_char, PARAGON_HEADER_EXPORT)?;

    // Strip the dead Xbox/PS3 Online telemetry, profile, EULA, and storage widgets from `OnlineControls_grp`.
    for child in online_children {
        if let Some(stripped) = patch::remove_placed(&out, online_group, child.depth) {
            out = stripped;
        }
    }

    // Order `Tab::Paragon` sections first, followed by any mod sections targeting other tabs so no registered option
    // is ever unreachable on controller.
    let ordered: Vec<&Section> = sections
        .iter()
        .filter(|s| s.tab == Tab::Paragon)
        .chain(sections.iter().filter(|s| s.tab != Tab::Paragon))
        .filter(|s| !s.toggles.is_empty() || !s.choices.is_empty() || !s.buttons.is_empty())
        .collect();

    let code = build_options_patch(&ordered, video);
    patch::append_do_action(&out, &code)
}

fn get_path(root: &str, members: &[&str]) -> Vec<u8> {
    let mut pieces = Vec::with_capacity(2 + members.len() * 2);
    pieces.push(patch::push(&[Value::text(root)]));
    pieces.push(patch::do_op(Op::GetVariable));
    for &member in members {
        pieces.push(patch::push(&[Value::text(member)]));
        pieces.push(patch::do_op(Op::GetMember));
    }
    patch::join(&pieces)
}

fn get_dyn_member(object_expr: Vec<u8>, key_expr: Vec<u8>) -> Vec<u8> {
    patch::join(&[object_expr, key_expr, patch::do_op(Op::GetMember)])
}

fn set_member(object_expr: Vec<u8>, member: &str, value_expr: Vec<u8>) -> Vec<u8> {
    patch::join(&[
        object_expr,
        patch::push(&[Value::text(member)]),
        value_expr,
        patch::do_op(Op::SetMember),
    ])
}

fn set_dyn_member(object_expr: Vec<u8>, key_expr: Vec<u8>, value_expr: Vec<u8>) -> Vec<u8> {
    patch::join(&[object_expr, key_expr, value_expr, patch::do_op(Op::SetMember)])
}

fn add2(lhs: Vec<u8>, rhs: Vec<u8>) -> Vec<u8> {
    patch::join(&[lhs, rhs, patch::do_op(Op::Add2)])
}

fn call_method(object_expr: Vec<u8>, method: &str, args: Vec<Vec<u8>>, pop_result: bool) -> Vec<u8> {
    let arg_count = args.len() as i32;
    let mut pieces = Vec::with_capacity(args.len() + 5);
    for arg in args.into_iter().rev() {
        pieces.push(arg);
    }
    pieces.push(patch::push(&[Value::Integer(arg_count)]));
    pieces.push(object_expr);
    pieces.push(patch::push(&[Value::text(method)]));
    pieces.push(patch::do_op(Op::CallMethod));
    if pop_result {
        pieces.push(patch::do_op(Op::Pop));
    }
    patch::join(&pieces)
}

fn if_then(cond: Vec<u8>, then_body: Vec<u8>) -> Vec<u8> {
    let skip = i16::try_from(then_body.len()).expect("AS2 branch fits in i16");
    patch::join(&[cond, patch::do_op(Op::Not), patch::branch_if(skip), then_body])
}

fn if_then_else(cond: Vec<u8>, then_body: Vec<u8>, else_body: Vec<u8>) -> Vec<u8> {
    let jump_over_else = patch::jump(i16::try_from(else_body.len()).expect("AS2 jump fits in i16"));
    let skip_then = i16::try_from(then_body.len() + jump_over_else.len()).expect("AS2 branch fits in i16");
    patch::join(&[
        cond,
        patch::do_op(Op::Not),
        patch::branch_if(skip_then),
        then_body,
        jump_over_else,
        else_body,
    ])
}

fn make_array(items: Vec<Vec<u8>>) -> Vec<u8> {
    let len = items.len() as i32;
    let mut pieces = Vec::with_capacity(items.len() + 2);
    for item in items.into_iter().rev() {
        pieces.push(item);
    }
    pieces.push(patch::push(&[Value::Integer(len)]));
    pieces.push(patch::do_op(Op::InitArray));
    patch::join(&pieces)
}

fn empty_array() -> Vec<u8> {
    make_array(Vec::new())
}

/// `OptionsMenu._paragonHeader(grp=r2, name=r3, title=r4, y=r5)`:
/// Attaches the native `437x48` gold-gradient section header bar (identical to `Game` and `Audio` tabs) at `x = 32`
/// and overrides its `LabelConnection_mc_init` to display `title`.
fn build_header_helper() -> Vec<u8> {
    let grp = || patch::push(&[Value::Register(2)]);
    let name = || patch::push(&[Value::Register(3)]);
    let title = || patch::push(&[Value::Register(4)]);
    let y = || patch::push(&[Value::Register(5)]);
    let child = || get_dyn_member(grp(), name());

    // Inner init reads `this._parent._paragonTitle` so no outer register capture is needed and overrides
    // `_root.LabelConnection_mc_init` via `MovieClip.prototype.GetInitFunction`.
    let label_init = patch::function(&call_method(
        patch::push(&[Value::Register(1)]),
        "SetText",
        vec![get_dyn_member(
            get_dyn_member(
                patch::push(&[Value::Register(1)]),
                patch::push(&[Value::text("_parent")]),
            ),
            patch::push(&[Value::text("_paragonTitle")]),
        )],
        true,
    ));

    patch::function_with_params(
        &["grp", "name", "title", "y"],
        &patch::join(&[
            call_method(
                grp(),
                "attachMovie",
                vec![
                    patch::push(&[Value::text(PARAGON_HEADER_EXPORT)]),
                    name(),
                    call_method(grp(), "getNextHighestDepth", vec![], false),
                ],
                true,
            ),
            set_member(child(), "_x", patch::push(&[Value::Integer(HEADER_X)])),
            set_member(child(), "_y", y()),
            set_member(child(), "_paragonTitle", title()),
            set_member(child(), &format!("{PARAGON_HEADER_LABEL_CHILD}_init"), label_init),
            call_method(
                get_dyn_member(child(), patch::push(&[Value::text(PARAGON_HEADER_LABEL_CHILD)])),
                "SetText",
                vec![title()],
                true,
            ),
        ]),
    )
}

/// `OptionsMenu._paragonToggle(grp=r2, name=r3, opt=r4, label=r5, tip=r6, y=r7)`:
/// Registers `OptionsUtils.MakeOptionToggleInit` and attaches a native `checkbox_mc`.
fn build_toggle_helper() -> Vec<u8> {
    let grp = || patch::push(&[Value::Register(2)]);
    let name = || patch::push(&[Value::Register(3)]);
    let opt = || patch::push(&[Value::Register(4)]);
    let label = || patch::push(&[Value::Register(5)]);
    let tip = || patch::push(&[Value::Register(6)]);
    let y = || patch::push(&[Value::Register(7)]);
    let child = || get_dyn_member(grp(), name());

    let init_fn = call_method(
        get_path("OptionsUtils", &[]),
        "MakeOptionToggleInit",
        vec![opt(), label(), tip()],
        false,
    );

    patch::function_with_params(
        &["grp", "name", "opt", "label", "tip", "y"],
        &patch::join(&[
            set_dyn_member(
                get_path("_root", &[]),
                add2(name(), patch::push(&[Value::text("_init")])),
                init_fn,
            ),
            call_method(
                grp(),
                "attachMovie",
                vec![
                    patch::push(&[Value::text("checkbox_mc")]),
                    name(),
                    call_method(grp(), "getNextHighestDepth", vec![], false),
                ],
                true,
            ),
            set_member(child(), "_x", patch::push(&[Value::Integer(CHECKBOX_X)])),
            set_member(child(), "_y", y()),
            child(),
            patch::do_op(Op::Return),
        ]),
    )
}

/// `OptionsMenu._paragonPicker(grp=r2, name=r3, opt=r4, label=r5, tip=r6, values=r7, y=r8)`:
/// Registers `OptionsUtils.MakePickerInit` and attaches a native `txt_PotionOption` label + `Picker`
/// at the exact same coordinates as `OptionsMenu.GPPicker`.
fn build_picker_helper() -> Vec<u8> {
    let grp = || patch::push(&[Value::Register(2)]);
    let name = || patch::push(&[Value::Register(3)]);
    let opt = || patch::push(&[Value::Register(4)]);
    let label = || patch::push(&[Value::Register(5)]);
    let tip = || patch::push(&[Value::Register(6)]);
    let values = || patch::push(&[Value::Register(7)]);
    let y = || patch::push(&[Value::Register(8)]);
    let label_name = || add2(name(), patch::push(&[Value::text("Label")]));
    let label_mc = || get_dyn_member(grp(), label_name());
    let picker_mc = || get_dyn_member(grp(), name());

    let init_fn = call_method(
        get_path("OptionsUtils", &[]),
        "MakePickerInit",
        vec![
            opt(),
            label(),
            tip(),
            values(),
            patch::push(&[Value::Null]),
            get_path("OptionsMenu", &["PickEntryCallBack"]),
        ],
        false,
    );

    patch::function_with_params(
        &["grp", "name", "opt", "label", "tip", "values", "y"],
        &patch::join(&[
            set_dyn_member(
                get_path("_root", &[]),
                add2(name(), patch::push(&[Value::text("_init")])),
                init_fn,
            ),
            call_method(
                grp(),
                "attachMovie",
                vec![
                    patch::push(&[Value::text("txt_PotionOption")]),
                    label_name(),
                    call_method(grp(), "getNextHighestDepth", vec![], false),
                ],
                true,
            ),
            set_member(label_mc(), "_x", patch::push(&[Value::Integer(PICKER_LABEL_X)])),
            set_member(label_mc(), "_y", y()),
            call_method(label_mc(), "SetText", vec![label()], true),
            call_method(
                grp(),
                "attachMovie",
                vec![
                    patch::push(&[Value::text("Picker")]),
                    name(),
                    call_method(grp(), "getNextHighestDepth", vec![], false),
                ],
                true,
            ),
            set_member(picker_mc(), "_x", patch::push(&[Value::Float(PICKER_X)])),
            set_member(
                picker_mc(),
                "_y",
                add2(y(), patch::push(&[Value::Float(PICKER_Y_OFFSET)])),
            ),
            picker_mc(),
            patch::do_op(Op::Return),
        ]),
    )
}

/// `OptionsMenu._paragonButton(grp=r2, name=r3, opt=r4, label=r5, y=r6)`:
/// Attaches a native console `Btn_StorageDev` push button wired to `ClientOptions.SetClientOptionMessage <opt> 1`.
fn build_button_helper() -> Vec<u8> {
    let grp = || patch::push(&[Value::Register(2)]);
    let name = || patch::push(&[Value::Register(3)]);
    let opt = || patch::push(&[Value::Register(4)]);
    let label = || patch::push(&[Value::Register(5)]);
    let y = || patch::push(&[Value::Register(6)]);
    let child = || get_dyn_member(grp(), name());

    let on_press = patch::function(&call_method(
        get_path("ExternalCommands", &[]),
        "SendMessage",
        vec![get_dyn_member(
            patch::push(&[Value::Register(1)]),
            patch::push(&[Value::text("_paragonCmd")]),
        )],
        true,
    ));
    let label_prop = || {
        get_dyn_member(
            patch::push(&[Value::Register(1)]),
            patch::push(&[Value::text("_paragonLabel")]),
        )
    };
    let btn_init = patch::function(&patch::join(&[
        call_method(patch::push(&[Value::Register(1)]), "SetText", vec![label_prop()], true),
        call_method(
            get_dyn_member(
                get_dyn_member(
                    patch::push(&[Value::Register(1)]),
                    patch::push(&[Value::text("RollOver_mc")]),
                ),
                patch::push(&[Value::text("ButtonText_MC")]),
            ),
            "SetText",
            vec![label_prop()],
            true,
        ),
        call_method(
            get_dyn_member(
                get_dyn_member(
                    patch::push(&[Value::Register(1)]),
                    patch::push(&[Value::text("Disable_mc")]),
                ),
                patch::push(&[Value::text("ButtonText_MC")]),
            ),
            "SetText",
            vec![label_prop()],
            true,
        ),
        set_member(patch::push(&[Value::Register(1)]), "OnButtonAction", on_press),
    ]));

    let cmd_str = add2(
        add2(
            patch::push(&[Value::text("ClientOptions.SetClientOptionMessage ")]),
            opt(),
        ),
        patch::push(&[Value::text(" 1")]),
    );

    patch::function_with_params(
        &["grp", "name", "opt", "label", "y"],
        &patch::join(&[
            set_dyn_member(
                get_path("_root", &[]),
                add2(name(), patch::push(&[Value::text("_init")])),
                btn_init,
            ),
            call_method(
                grp(),
                "attachMovie",
                vec![
                    patch::push(&[Value::text("Btn_StorageDev")]),
                    name(),
                    call_method(grp(), "getNextHighestDepth", vec![], false),
                ],
                true,
            ),
            set_member(child(), "_x", patch::push(&[Value::Integer(BUTTON_X)])),
            set_member(child(), "_y", y()),
            set_member(child(), "_paragonLabel", label()),
            set_member(child(), "_paragonCmd", cmd_str),
            call_method(
                get_path("OptionsMenu", &["m_aOnlineOptions"]),
                "push",
                vec![child()],
                true,
            ),
        ]),
    )
}

/// Calls `OptionsMenu._paragonToggle` to place `toggle` in `grp` at `y`, leaving the made clip on the stack.
fn place_toggle(grp: Vec<u8>, toggle: &Toggle, y: i32) -> Vec<u8> {
    call_method(
        get_path("OptionsMenu", &[]),
        "_paragonToggle",
        vec![
            grp,
            patch::push(&[Value::text(control_instance(&toggle.option))]),
            patch::push(&[Value::text(toggle.option.clone())]),
            patch::push(&[Value::text(toggle.label.clone())]),
            patch::push(&[Value::text(toggle.tooltip.clone())]),
            patch::push(&[Value::Integer(y)]),
        ],
        false,
    )
}

/// Calls `OptionsMenu._paragonPicker` to place `choice` in `grp` at `y`, leaving the made clip on the stack.
fn place_picker(grp: Vec<u8>, choice: &Choice, y: i32) -> Vec<u8> {
    let values = choice.values.iter().map(|v| patch::push(&[Value::text(v.clone())]));
    call_method(
        get_path("OptionsMenu", &[]),
        "_paragonPicker",
        vec![
            grp,
            patch::push(&[Value::text(control_instance(&choice.option))]),
            patch::push(&[Value::text(choice.option.clone())]),
            patch::push(&[Value::text(choice.label.clone())]),
            patch::push(&[Value::text(choice.tooltip.clone())]),
            make_array(values.collect()),
            patch::push(&[Value::Integer(y)]),
        ],
        false,
    )
}

/// Builds the `OptionsMenu.GPBuildVideo` wrapper that inserts `controls`' toggle right beneath the full-screen checkbox
/// and its choice right beneath V-Sync, moving the controls below each down.
fn build_video_wrapper(controls: &VideoControls) -> Vec<u8> {
    let grp = || get_path("OptionsMenu", &["m_mcVideoOptions"]);
    let mut body = vec![call_method(
        get_path("OptionsMenu", &["_paragonOrigBuildVideo"]),
        "call",
        vec![get_path("OptionsMenu", &[]), patch::push(&[Value::Register(2)])],
        true,
    )];

    // Shift V-Sync down by the toggle's row, and every control & label below it by the choice's too.
    let below = VIDEO_CLIPS_BELOW_VSYNC
        .iter()
        .map(|&clip| (clip, TOGGLE_PITCH_Y + PICKER_PITCH_Y));
    for (clip_name, down) in std::iter::once((VIDEO_VSYNC, TOGGLE_PITCH_Y)).chain(below) {
        let clip = || get_dyn_member(grp(), patch::push(&[Value::text(clip_name)]));
        let shift = set_member(
            clip(),
            "_y",
            add2(
                get_dyn_member(clip(), patch::push(&[Value::text("_y")])),
                patch::push(&[Value::Integer(down)]),
            ),
        );
        body.push(if_then(clip(), shift));
    }

    for (index, control) in [
        (
            VIDEO_UNDER_FULL_SCREEN_INDEX,
            place_toggle(grp(), &controls.under_full_screen, VIDEO_UNDER_FULL_SCREEN_Y),
        ),
        (
            VIDEO_UNDER_VSYNC_INDEX,
            place_picker(grp(), &controls.under_vsync, VIDEO_UNDER_VSYNC_Y),
        ),
    ] {
        body.push(call_method(
            get_path("OptionsMenu", &["m_aVideoOptions"]),
            "splice",
            vec![
                patch::push(&[Value::Integer(index)]),
                patch::push(&[Value::Integer(0)]),
                control,
            ],
            true,
        ));
    }
    body.push(call_method(
        get_path("OptionsMenu", &["m_mcScrollingWindow", "Scrollable_mc"]),
        "UpdateScrollValues",
        vec![],
        true,
    ));

    patch::function_with_params(&["scroll"], &patch::join(&body))
}

/// Builds the standalone Frame 1 `DoAction` patch that wraps `OptionsMenu` after its `DoInitAction` defines it.
fn build_options_patch(sections: &[&Section], video: Option<&VideoControls>) -> Vec<u8> {
    let om = || get_path("OptionsMenu", &[]);

    // 1. Wrap `OptionTabsGroup_mc_init` (installed on `_root` by `OptionsMenu.StartScene`) to push `this.ParagonTab_mc`
    //    into `OptionsMenu.OptionGroups` (index 4).
    let tabs_wrapper = patch::function(&patch::join(&[
        call_method(
            get_path("_root", &["_paragonOrigTabsInit"]),
            "call",
            vec![patch::push(&[Value::Register(1)])],
            true,
        ),
        call_method(
            get_path("OptionsMenu", &["OptionGroups"]),
            "push",
            vec![get_dyn_member(
                patch::push(&[Value::Register(1)]),
                patch::push(&[Value::text(PARAGON_TAB_INSTANCE)]),
            )],
            true,
        ),
    ]));

    // 2. Define `ParagonTab_mc_init` matching `ControlsTab_mc_init` / `OnlineTab_mc_init`, wired to `OptionTabAction("Online")`.
    let tab_text_init = patch::function(&call_method(
        patch::push(&[Value::Register(1)]),
        "SetText",
        vec![patch::push(&[Value::text(PARAGON_TAB_LABEL)])],
        true,
    ));
    let paragon_tab_init = patch::function(&patch::join(&[
        set_member(
            patch::push(&[Value::Register(1)]),
            "m_nSoundType",
            patch::push(&[Value::Integer(126)]),
        ),
        set_member(
            patch::push(&[Value::Register(1)]),
            "OnButtonAction",
            call_method(
                get_path("OptionsMenu", &[]),
                "OptionTabAction",
                vec![patch::push(&[Value::text("Online")])],
                false,
            ),
        ),
        set_member(patch::push(&[Value::Register(1)]), "ButtonText_MC_init", tab_text_init),
    ]));

    // 3. Replace `OnlineControls_grp_mc_init` to populate all Paragon sections dynamically inside `OnlineControls_grp_mc`.
    let mut grp_stmts = vec![
        set_member(
            get_path("OptionsMenu", &[]),
            "m_mcOnlineOptions",
            patch::push(&[Value::Register(1)]),
        ),
        set_member(
            get_path("OptionsMenu", &[]),
            "m_mcCurrentGroupContainer",
            patch::push(&[Value::Register(1)]),
        ),
        set_member(get_path("OptionsMenu", &[]), "m_aOnlineOptions", empty_array()),
    ];

    let list_online = |control| {
        call_method(
            get_path("OptionsMenu", &["m_aOnlineOptions"]),
            "push",
            vec![control],
            true,
        )
    };
    let mut y = START_Y;
    for (idx, section) in sections.iter().enumerate() {
        if !section.title.is_empty() {
            if y > START_Y {
                y += SECTION_GAP_Y;
            }
            grp_stmts.push(call_method(
                get_path("OptionsMenu", &[]),
                "_paragonHeader",
                vec![
                    patch::push(&[Value::Register(1)]),
                    patch::push(&[Value::text(format!("ParagonSec{idx}_mc"))]),
                    patch::push(&[Value::text(section.title.clone())]),
                    patch::push(&[Value::Integer(y)]),
                ],
                true,
            ));
            y += HEADER_PITCH_Y;
        }
        for toggle in &section.toggles {
            grp_stmts.push(list_online(place_toggle(patch::push(&[Value::Register(1)]), toggle, y)));
            y += TOGGLE_PITCH_Y;
        }
        for choice in &section.choices {
            grp_stmts.push(list_online(place_picker(patch::push(&[Value::Register(1)]), choice, y)));
            y += PICKER_PITCH_Y;
        }
        for button in &section.buttons {
            grp_stmts.push(call_method(
                get_path("OptionsMenu", &[]),
                "_paragonButton",
                vec![
                    patch::push(&[Value::Register(1)]),
                    patch::push(&[Value::text(control_instance(&button.option))]),
                    patch::push(&[Value::text(button.option.clone())]),
                    patch::push(&[Value::text(button.label.clone())]),
                    patch::push(&[Value::Integer(y)]),
                ],
                true,
            ));
            y += BUTTON_PITCH_Y;
        }
    }

    grp_stmts.push(call_method(
        get_path("OptionsMenu", &["m_mcScrollingWindow", "Scrollable_mc"]),
        "UpdateScrollValues",
        vec![],
        true,
    ));
    grp_stmts.push(call_method(
        get_path("OptionsMenu", &["m_mcScrollingWindow"]),
        "SetScrollPercentage",
        vec![patch::push(&[Value::Integer(0)])],
        true,
    ));
    let online_grp_init = patch::function(&patch::join(&grp_stmts));

    // 4. Wrap `SetCurrentSubOptions` so `SelectedGroup == 4` selects `m_aOnlineOptions` / `m_mcOnlineOptions`.
    let set_sub_wrapper = patch::function(&if_then_else(
        patch::join(&[
            get_path("OptionsMenu", &["SelectedGroup"]),
            patch::push(&[Value::Integer(PARAGON_TAB_INDEX)]),
            patch::do_op(Op::Equals2),
        ]),
        patch::join(&[
            set_member(
                get_path("OptionsMenu", &[]),
                "m_aCurrentSubOptions",
                get_path("OptionsMenu", &["m_aOnlineOptions"]),
            ),
            set_member(
                get_path("OptionsMenu", &[]),
                "m_mcCurrentGroupContainer",
                get_path("OptionsMenu", &["m_mcOnlineOptions"]),
            ),
        ]),
        call_method(get_path("OptionsMenu", &[]), "_paragonOrigSetSub", vec![], true),
    ));

    // 5. Wrap `OptionsMenu.StartScene` (which preloads `_root` into r1) so our `_root.*_mc_init` hooks override the
    //    ones `StartScene` assigns onto `_root` before Frame 1 elements finish initializing.
    let start_scene_wrapper = patch::function(&patch::join(&[
        call_method(
            get_path("OptionsMenu", &["_paragonOrigStartScene"]),
            "call",
            vec![patch::push(&[Value::Register(1)])],
            true,
        ),
        set_member(
            get_path("_root", &[]),
            "_paragonOrigTabsInit",
            get_path("_root", &["OptionTabsGroup_mc_init"]),
        ),
        set_member(
            get_path("_root", &[]),
            "OptionTabsGroup_mc_init",
            get_path("OptionsMenu", &["_paragonTabsInit"]),
        ),
        set_member(
            get_path("_root", &[]),
            "ParagonTab_mc_init",
            get_path("OptionsMenu", &["_paragonTabInit"]),
        ),
        set_member(
            get_path("_root", &[]),
            "OnlineControls_grp_mc_init",
            get_path("OptionsMenu", &["_paragonOnlineGrpInit"]),
        ),
    ]));

    let mut install_stmts = vec![
        set_member(om(), "_paragonPatched", patch::push(&[Value::Integer(1)])),
        set_member(om(), "_paragonHeader", build_header_helper()),
        set_member(om(), "_paragonToggle", build_toggle_helper()),
        set_member(om(), "_paragonPicker", build_picker_helper()),
        set_member(om(), "_paragonButton", build_button_helper()),
        set_member(om(), "_paragonTabsInit", tabs_wrapper),
        set_member(om(), "_paragonTabInit", paragon_tab_init),
        set_member(om(), "_paragonOnlineGrpInit", online_grp_init),
        set_member(om(), "_paragonOrigStartScene", get_path("OptionsMenu", &["StartScene"])),
        set_member(om(), "StartScene", start_scene_wrapper),
        set_member(
            om(),
            "_paragonOrigSetSub",
            get_path("OptionsMenu", &["SetCurrentSubOptions"]),
        ),
        set_member(om(), "SetCurrentSubOptions", set_sub_wrapper),
    ];
    if let Some(controls) = video {
        install_stmts.push(set_member(
            om(),
            "_paragonOrigBuildVideo",
            get_path("OptionsMenu", &["GPBuildVideo"]),
        ));
        install_stmts.push(set_member(om(), "GPBuildVideo", build_video_wrapper(controls)));
    }
    let install = patch::join(&install_stmts);
    if_then(
        patch::join(&[get_path("OptionsMenu", &["_paragonPatched"]), patch::do_op(Op::Not)]),
        install,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_console_options_returns_none() {
        assert!(patch_console_options(b"not a swf", &[], None).is_none());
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
        if !patch::is_ferelden_on_the_couch(&swf) {
            eprintln!(
                "skipped: the installed gp_optionsmenu.gfx is not Ferelden on the Couch's, which the patch is for"
            );
            return;
        }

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

        let fps_choice = Choice {
            option: "FpsLimit".into(),
            label: "FPS Limit".into(),
            tooltip: "Cap frame rate without relying on V-Sync (30–120 FPS).".into(),
            values: [
                "Off", "30 FPS", "40 FPS", "45 FPS", "60 FPS", "72 FPS", "75 FPS", "90 FPS", "120 FPS",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            dropdown: false,
        };

        let controls = VideoControls {
            under_full_screen: Toggle {
                option: "BorderlessFullScreen".into(),
                label: "Borderless Full Screen".into(),
                tooltip: "Cover the display with a borderless window.".into(),
            },
            under_vsync: fps_choice,
        };

        let patched = patch_console_options(&swf, &sections, Some(&controls)).expect("patch gp_optionsmenu.gfx");
        // Idempotent second call returns identical bytes.
        assert_eq!(
            patch_console_options(&patched, &sections, Some(&controls)).as_deref(),
            Some(patched.as_slice())
        );

        let tabs_sprite = patch::exported_character(&patched, TABS_GROUP_EXPORT).unwrap();
        let tab_names: Vec<String> = patch::instances_of(&patched, tabs_sprite)
            .into_iter()
            .map(|i| i.name)
            .collect();
        assert!(
            tab_names.contains(&PARAGON_TAB_INSTANCE.to_owned()),
            "tabs: {tab_names:?}"
        );

        let online_group = patch::exported_character(&patched, ONLINE_GROUP_EXPORT).unwrap();
        assert!(
            patch::instances_of(&patched, online_group).is_empty(),
            "dead online controls must be stripped"
        );

        let values = Arc::new(Mutex::new(HashMap::from([
            ("Movies.DisableIntroMovies".to_owned(), "1".to_owned()),
            ("ui_scale".to_owned(), "1".to_owned()),
            ("font_size".to_owned(), "2".to_owned()),
            ("show_stats".to_owned(), "0".to_owned()),
            ("FpsLimit".to_owned(), "4".to_owned()),
            ("BorderlessFullScreen".to_owned(), "1".to_owned()),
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
            ExternalValue::Number(5.0),
            "OptionGroups must include the 5th Paragon tab"
        );

        // Navigate down 3 steps from Game (0) -> Controls (1) -> Audio (2) -> Video (3).
        for _ in 0..3 {
            gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(2.0)]);
            for _ in 0..4 {
                gui.tick(33.0);
                pump(&mut gui, &values);
            }
        }
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.SelectedGroup"),
            ExternalValue::Number(3.0)
        );
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.ms_nCurrentTab"),
            ExternalValue::Number(4.0),
            "Video tab must map to tab 4"
        );
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.m_aVideoOptions.length"),
            ExternalValue::Number(10.0),
            "Video tab must contain all 8 vanilla controls + the two added ones"
        );
        for (index, name) in [
            (2, "OptBorderlessFullScreen_mc"),
            (3, "GPOptVSync_mc"),
            (4, "OptFpsLimit_mc"),
            (5, "GPOptGamma_mc"),
        ] {
            assert_eq!(
                gui.get_variable(&format!("_global.OptionsMenu.m_aVideoOptions.{index}._name")),
                ExternalValue::String(name.to_owned())
            );
        }
        for (name, y) in [
            ("OptBorderlessFullScreen_mc", VIDEO_UNDER_FULL_SCREEN_Y),
            ("GPOptVSync_mc", VIDEO_UNDER_FULL_SCREEN_Y + TOGGLE_PITCH_Y),
        ] {
            assert_eq!(
                gui.get_variable(&format!("_global.OptionsMenu.m_mcVideoOptions.{name}._y")),
                ExternalValue::Number(f64::from(y)),
                "{name}"
            );
        }
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.m_mcVideoOptions.OptFpsLimit_mcLabel._y"),
            ExternalValue::Number(VIDEO_UNDER_VSYNC_Y as f64)
        );
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.m_mcVideoOptions.GPOptGamma_mc._y"),
            ExternalValue::Number((160 + TOGGLE_PITCH_Y + PICKER_PITCH_Y) as f64)
        );
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.m_mcVideoOptions.GPOptFBFX_mc._y"),
            ExternalValue::Number((430 + TOGGLE_PITCH_Y + PICKER_PITCH_Y) as f64)
        );
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.m_mcVideoOptions.OptFpsLimit_mc.PickedEntry"),
            ExternalValue::Number(4.0)
        );
        assert_eq!(
            gui.invoke(
                "_global.OptionsMenu.m_mcVideoOptions.OptFpsLimit_mc.PickerButton_mc",
                "GetButtonText",
                &[],
            ),
            ExternalValue::String("60 FPS".to_owned())
        );

        // Enter Video sub-options, step down to the borderless toggle (index 2) and turn it off, then on to FPS Limit
        // (index 4) and press Right -> 72 FPS (index 5).
        gui.invoke("_global.OptionsMenu", "ConfirmAction", &[]);
        for _ in 0..4 {
            gui.tick(33.0);
        }
        for _ in 0..2 {
            gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(2.0)]);
            gui.tick(33.0);
        }
        gui.invoke("_global.OptionsMenu", "ConfirmAction", &[]);
        for _ in 0..4 {
            gui.tick(33.0);
        }
        assert_eq!(
            values.lock().unwrap().get("BorderlessFullScreen").map(String::as_str),
            Some("0"),
            "confirming the borderless toggle must send its option (msgs: {:?})",
            messages.lock().unwrap()
        );
        for _ in 0..2 {
            gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(2.0)]);
            gui.tick(33.0);
        }
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.SelectedOption"),
            ExternalValue::Number(4.0)
        );
        gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(4.0)]);
        gui.tick(33.0);
        assert_eq!(
            values.lock().unwrap().get("FpsLimit").map(String::as_str),
            Some("5"),
            "Pressing Right on Video FPS Limit picker must send ClientOptions.SetClientOptionMessage FpsLimit 5 (msgs: {:?})",
            messages.lock().unwrap()
        );
        // Leave Video sub-options back to the tab column (`CancelAction`), then step down to Paragon (4).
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
            gui.get_variable("_global.OptionsMenu.SelectedGroup"),
            ExternalValue::Number(4.0)
        );
        assert_eq!(
            gui.get_variable("_global.OptionsMenu.ms_nCurrentTab"),
            ExternalValue::Number(1.0),
            "Paragon tab must map to OPTION_GROUP_ONLINE (1) so Restore Defaults resets Tab::Paragon"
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
