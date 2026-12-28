//! Native `prccontentmanager.gfx` patching for Downloadable Content:
//!
//! - Removes the defunct EA online store (`Available Content`), download progress (`Download Progress`),
//!   `Online Profile` button, and online status badges.
//! - Keeps two cleanly positioned tabs:
//!   1. `Installed Content` (left tab, selected by default — native DAO DLCs from `AddIns.xml`).
//!   2. `Paragon Mods` (second tab — external `modinfo.json` / WASM mods with toggle checkboxes & details).
//! - Reuses `prccontentmanager.gfx`'s native `ContentStatus` frame (`StatusList` + `StatusDetails_mc`) for both tabs,
//!   relabeling `Release date:` -> `Version:` and `Required game version:` -> `Link:` (and widening the link field)
//!   while on the `Paragon Mods` tab, hiding `StatusIcon_mc` when a mod provides no preview image, and resetting
//!   the active tab to `Installed` on `FinishScene` so `journal.gfx` always sees vanilla add-ins.

use crate::patch::{self, MemberSet, Op, Value};

const TABS_SPRITE_EXPORT: &str = "CommunityFeaturesTabs";
const THIRD_TAB_INSTANCE: &str = "InstalledTab_mc";
const SETUP_REGISTER: u8 = 2;
const SETUP_ANCHOR: &str = "GoToStoreButton_mc_init";

const PARAGON_TAB_LABEL: &str = "Paragon Mods";
const PARAGON_VERSION_LABEL: &str = "Version:";
const PARAGON_LINK_LABEL: &str = "Link:";
const LOC_INSTALLED_CONTENT_TLK: i32 = 378_296;
const CONSOLE_PATCH_MARKER: &str = "_paragonConsolePatched";

/// Localized labels injected into PC `prccontentmanager.gfx` and Console `gp_prccontentmanager.gfx`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentLabels<'a> {
    pub paragon_tab: &'a str,
    pub version: &'a str,
    pub link: &'a str,
}

impl Default for ContentLabels<'static> {
    fn default() -> Self {
        Self {
            paragon_tab: PARAGON_TAB_LABEL,
            version: PARAGON_VERSION_LABEL,
            link: PARAGON_LINK_LABEL,
        }
    }
}

/// Original `StatusDetailsList.GameVersion_mc.TextField` horizontal origin and width (`177..367`).
const VANILLA_GAME_VERSION_X: i32 = 177;
const VANILLA_GAME_VERSION_WIDTH: i32 = 190;

/// Widened `GameVersion_mc.TextField` bounds (`54..367`) used while relabeled as `Link:` on the `Paragon Mods` tab.
const PARAGON_LINK_X: i32 = 54;
const PARAGON_LINK_WIDTH: i32 = 313;

/// Dead EA online chrome stripped from the root timeline of `prccontentmanager.gfx`.
const DEAD_ONLINE_INSTANCES: &[&str] = &[
    "OnlineProfile_mc",
    "OfferDownloading_mc",
    "ProgressDownloading_mc",
    "StatusDownloading_mc",
    "ProgressError_mc",
    "StatusNewContent_mc",
    "LoginWidget_mc",
];

/// Patches an uncompressed `prccontentmanager` SWF/GFX stream to show only `Installed Content` and `Paragon Mods`.
///
/// Idempotent: returns `Some(copy)` unchanged if already patched, or `None` if `movie` is not `prccontentmanager`.
pub fn patch_content_manager(movie: &[u8]) -> Option<Vec<u8>> {
    patch_content_manager_with_labels(movie, ContentLabels::default())
}

/// Patches an uncompressed `prccontentmanager` SWF/GFX stream with localized [`ContentLabels`].
pub fn patch_content_manager_with_labels(movie: &[u8], labels: ContentLabels<'_>) -> Option<Vec<u8>> {
    let tabs_sprite = patch::exported_character(movie, TABS_SPRITE_EXPORT)?;
    let tab_instances = patch::instances_of(movie, tabs_sprite);
    let Some(third_tab) = tab_instances.iter().find(|inst| inst.name == THIRD_TAB_INSTANCE) else {
        // Already patched (3rd tab already stripped).
        return Some(movie.to_vec());
    };

    let mut out = patch::remove_placed(movie, tabs_sprite, third_tab.depth)?;
    for name in DEAD_ONLINE_INSTANCES {
        if let Some(stripped) = patch::remove_timeline_instance(&out, name) {
            out = stripped;
        }
    }

    let setup_code = build_start_scene_patch(labels);
    out = patch::insert_before(
        &out,
        &MemberSet {
            reg: SETUP_REGISTER,
            member: SETUP_ANCHOR.to_owned(),
        },
        &setup_code,
    )?;

    Some(out)
}

/// Emits `root.m1.m2...` leaving the final value on the stack.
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

/// Emits `object_expr.member = value_expr;`.
fn set_member(object_expr: Vec<u8>, member: &str, value_expr: Vec<u8>) -> Vec<u8> {
    patch::join(&[
        object_expr,
        patch::push(&[Value::text(member)]),
        value_expr,
        patch::do_op(Op::SetMember),
    ])
}

/// Emits `object_expr.method(arg0, ...)` and pops the return value when `pop_result` is true.
fn call_method(object_expr: Vec<u8>, method: &str, args: Vec<Vec<u8>>, pop_result: bool) -> Vec<u8> {
    let arg_count = args.len() as i32;
    let mut pieces = Vec::with_capacity(args.len() + 5);
    // AS2 pushes arguments in reverse order (last arg pushed first, arg0 on top before num_args).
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

/// Emits `ExternalCommands.SendMessage(message);`.
fn send_message(message: &str) -> Vec<u8> {
    call_method(
        get_path("ExternalCommands", &[]),
        "SendMessage",
        vec![patch::push(&[Value::text(message)])],
        true,
    )
}

/// Emits `if (cond) { then_body }`.
fn if_then(cond: Vec<u8>, then_body: Vec<u8>) -> Vec<u8> {
    let skip = i16::try_from(then_body.len()).expect("AS2 branch fits in i16");
    patch::join(&[cond, patch::do_op(Op::Not), patch::branch_if(skip), then_body])
}

/// Emits `if (cond) { then_body } else { else_body }`.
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

/// Wraps `PRCContentManager.FinishScene` (to reset the active tab to `Installed`) and
/// `PRCContentManager.RefreshStatusDetailsWindow` (to hide `StatusIcon_mc` when a mod has no `image`).
fn wrap_content_manager_hooks() -> Vec<u8> {
    let finish_wrapper = patch::function(&patch::join(&[
        send_message("PRCContentManager.SelectTab Installed"),
        call_method(get_path("PRCContentManager", &[]), "_origFinishScene", vec![], true),
    ]));

    // `id` arrives in register 2 (`function_with_params(&["id"], ...)`).
    let hide_empty_icon = if_then(
        patch::join(&[
            get_path("PRCContentManager", &["CurrentDetailImg"]),
            patch::push(&[Value::text("")]),
            patch::do_op(Op::Equals2),
        ]),
        set_member(
            get_path("PRCContentManager", &["StatusDetailsList", "StatusIcon_mc"]),
            "_alpha",
            patch::push(&[Value::Integer(0)]),
        ),
    );
    let refresh_wrapper = patch::function_with_params(
        &["id"],
        &patch::join(&[
            call_method(
                get_path("PRCContentManager", &[]),
                "_origRefreshStatus",
                vec![patch::push(&[Value::Register(2)])],
                true,
            ),
            hide_empty_icon,
        ]),
    );

    let body = patch::join(&[
        set_member(
            get_path("PRCContentManager", &[]),
            "_paragonWrapped",
            patch::push(&[Value::Integer(1)]),
        ),
        set_member(
            get_path("PRCContentManager", &[]),
            "_origFinishScene",
            get_path("PRCContentManager", &["FinishScene"]),
        ),
        set_member(get_path("PRCContentManager", &[]), "FinishScene", finish_wrapper),
        set_member(
            get_path("PRCContentManager", &[]),
            "_origRefreshStatus",
            get_path("PRCContentManager", &["RefreshStatusDetailsWindow"]),
        ),
        set_member(
            get_path("PRCContentManager", &[]),
            "RefreshStatusDetailsWindow",
            refresh_wrapper,
        ),
    ]);

    if_then(
        patch::join(&[
            get_path("PRCContentManager", &["_paragonWrapped"]),
            patch::do_op(Op::Not),
        ]),
        body,
    )
}

/// Builds the `OnButtonAction` callback for either the `Installed Content` or `Paragon Mods` tab.
fn build_tab_click_handler(paragon_mods: bool, labels: ContentLabels<'_>) -> Vec<u8> {
    let select_msg = if paragon_mods {
        "PRCContentManager.SelectTab ParagonMods"
    } else {
        "PRCContentManager.SelectTab Installed"
    };
    let release_label_expr = if paragon_mods {
        patch::push(&[Value::text(labels.version)])
    } else {
        get_path("Localization", &["Strings", "LOC_PRC_RELEASE_DATE"])
    };
    let game_ver_label_expr = if paragon_mods {
        patch::push(&[Value::text(labels.link)])
    } else {
        get_path("Localization", &["Strings", "LOC_PRC_REQUIRED_GAME_VERSION"])
    };
    let (link_x, link_w) = if paragon_mods {
        (PARAGON_LINK_X, PARAGON_LINK_WIDTH)
    } else {
        (VANILLA_GAME_VERSION_X, VANILLA_GAME_VERSION_WIDTH)
    };

    let already_on_status = patch::join(&[
        get_path("PRCContentManager", &["nCurrentTab"]),
        get_path("PRCContentManager", &["PRC_GROUP_CONTENTSTATUS"]),
        patch::do_op(Op::Equals2),
    ]);

    let swap_in_place = patch::join(&[
        set_member(
            get_path("PRCContentManager", &[]),
            "CurrentDetailImg",
            patch::push(&[Value::text("")]),
        ),
        set_member(
            get_path("PRCContentManager", &[]),
            "nCurrentStatusUniqueId",
            patch::push(&[Value::Integer(-1)]),
        ),
        call_method(
            get_path("PRCContentManager", &["StatusDetailsList", "ReleaseDateLabel_mc"]),
            "SetText",
            vec![release_label_expr],
            true,
        ),
        call_method(
            get_path("PRCContentManager", &["StatusDetailsList", "GameVersionLabel_mc"]),
            "SetText",
            vec![game_ver_label_expr],
            true,
        ),
        set_member(
            get_path(
                "PRCContentManager",
                &["StatusDetailsList", "GameVersion_mc", "TextField"],
            ),
            "_x",
            patch::push(&[Value::Integer(link_x)]),
        ),
        set_member(
            get_path(
                "PRCContentManager",
                &["StatusDetailsList", "GameVersion_mc", "TextField"],
            ),
            "_width",
            patch::push(&[Value::Integer(link_w)]),
        ),
        call_method(
            get_path("PRCContentManager", &[]),
            "RefreshStatusDetailsWindow",
            vec![patch::push(&[Value::Integer(-1)])],
            true,
        ),
        // Pump `StatusList.BatchUpdate` immediately so switching tabs updates on the very same frame.
        call_method(
            get_path("PRCContentManager", &["ContentGroupList"]),
            "BatchUpdate",
            vec![call_method(
                get_path("ExternalCommands", &[]),
                "GetValue",
                vec![patch::push(&[Value::text("ContentManager.DirtyStatusCount")])],
                false,
            )],
            true,
        ),
    ]);

    let enter_status_scene = patch::join(&[
        set_member(
            get_path("PRCContentManager", &[]),
            "_tabFn",
            call_method(
                get_path("PRCContentManager", &[]),
                "OptionTabAction",
                vec![patch::push(&[Value::text("ContentStatus")])],
                false,
            ),
        ),
        call_method(get_path("PRCContentManager", &[]), "_tabFn", vec![], true),
    ]);

    patch::function(&patch::join(&[
        send_message(select_msg),
        if_then_else(already_on_status, swap_in_place, enter_status_scene),
    ]))
}

/// Emits replacement `r2.AvailableTab_mc_init` (Installed Content, active by default) and
/// `r2.DownloadingTab_mc_init` (Paragon Mods), plus the `FinishScene`/`RefreshStatusDetailsWindow` wrappers.
fn build_start_scene_patch(labels: ContentLabels<'_>) -> Vec<u8> {
    let available_tab_init = patch::function(&patch::join(&[
        set_member(
            patch::push(&[Value::Register(1)]),
            "OnButtonAction",
            build_tab_click_handler(false, labels),
        ),
        call_method(patch::push(&[Value::Register(1)]), "SimulateButtonPush", vec![], true),
        call_method(
            patch::push(&[Value::Register(1)]),
            "SetText",
            vec![get_path("Localization", &["Strings", "LOC_PRC_CONTENT_STATUS"])],
            true,
        ),
    ]));

    let paragon_tab_init = patch::function(&patch::join(&[
        set_member(
            patch::push(&[Value::Register(1)]),
            "OnButtonAction",
            build_tab_click_handler(true, labels),
        ),
        call_method(
            patch::push(&[Value::Register(1)]),
            "SetText",
            vec![patch::push(&[Value::text(labels.paragon_tab)])],
            true,
        ),
    ]));

    patch::join(&[
        wrap_content_manager_hooks(),
        set_member(
            patch::push(&[Value::Register(SETUP_REGISTER)]),
            "AvailableTab_mc_init",
            available_tab_init,
        ),
        set_member(
            patch::push(&[Value::Register(SETUP_REGISTER)]),
            "DownloadingTab_mc_init",
            paragon_tab_init,
        ),
    ])
}

/// Patches an uncompressed `gp_prccontentmanager.gfx` (Console / Ferelden on the Couch) SWF stream so the Downloadable
/// Content screen exposes `Paragon Mods` alongside `Installed Content`, backed by the exact same `ContentManager`
/// `SelectTab` / `AddInEnable` / `AddInDisable` host messages as PC `prccontentmanager.gfx`.
///
/// Repurposes the hidden `(Y)` button (`BtnTopAction_mc`) plus `LB`/`RB` to toggle between `Installed Content` and
/// `Paragon Mods`, updates the list header (`offerSubListHeader_mc`), hides `StatusIcon_mc` when a mod provides no
/// preview image, and resets the active tab back to `Installed` on `FinishScene`.
///
/// Idempotent: returns `Some(copy)` unchanged if already patched, or `None` if `movie` is not `gp_prccontentmanager`.
pub fn patch_console_content_manager(movie: &[u8]) -> Option<Vec<u8>> {
    patch_console_content_manager_with_labels(movie, ContentLabels::default())
}

/// Patches an uncompressed `gp_prccontentmanager.gfx` SWF stream with localized [`ContentLabels`].
pub fn patch_console_content_manager_with_labels(movie: &[u8], labels: ContentLabels<'_>) -> Option<Vec<u8>> {
    patch::exported_character(movie, "__Packages.PRCContentManager")?;
    patch::find_instance(movie, "BtnTopAction_mc")?;
    patch::find_instance(movie, "offerSubListHeader_mc")?;
    if movie.windows(CONSOLE_PATCH_MARKER.len() + 1).any(|w| {
        w[..CONSOLE_PATCH_MARKER.len()] == *CONSOLE_PATCH_MARKER.as_bytes() && w[CONSOLE_PATCH_MARKER.len()] == 0
    }) {
        return Some(movie.to_vec());
    }
    let code = build_console_content_manager_patch(labels);
    patch::append_do_action(movie, &code)
}

fn build_console_content_manager_patch(labels: ContentLabels<'_>) -> Vec<u8> {
    let prc = || get_path("PRCContentManager", &[]);
    let loc_installed = || {
        call_method(
            get_path("Localization", &[]),
            "GetString",
            vec![patch::push(&[Value::Integer(LOC_INSTALLED_CONTENT_TLK)])],
            false,
        )
    };

    // 1. Capture `offerSubListHeader_mc` (installed on `_root` by `StartScene`) so we can switch its title.
    let header_init = patch::function(&patch::join(&[
        set_member(prc(), "m_mcConsoleHeader", patch::push(&[Value::Register(1)])),
        call_method(
            get_path("_root", &["_origHeaderInit"]),
            "call",
            vec![patch::push(&[Value::Register(1)])],
            true,
        ),
    ]));

    // 2. Unhide `BtnTopAction_mc` (`(Y)`) (installed on `_root` by `StartScene`) and wire it to `ToggleParagonModsTab`.
    let top_btn_init = patch::function(&patch::join(&[
        call_method(
            get_path("_root", &["_origTopBtnInit"]),
            "call",
            vec![patch::push(&[Value::Register(1)])],
            true,
        ),
        set_member(
            patch::push(&[Value::Register(1)]),
            "_visible",
            patch::push(&[Value::Bool(true)]),
        ),
        call_method(
            patch::push(&[Value::Register(1)]),
            "SetText",
            vec![patch::push(&[Value::text(labels.paragon_tab)])],
            true,
        ),
        call_method(
            patch::push(&[Value::Register(1)]),
            "SetButtonAction",
            vec![get_path("PRCContentManager", &["ToggleParagonModsTab"])],
            true,
        ),
    ]));

    // 3. `PRCContentManager.ToggleParagonModsTab()`: flips tab, notifies host, updates labels, and rebuilds `OfferGroupList`.
    let switch_to_paragon = patch::join(&[
        send_message("PRCContentManager.SelectTab ParagonMods"),
        call_method(
            get_path("PRCContentManager", &["m_mcConsoleHeader"]),
            "SetText",
            vec![patch::push(&[Value::text(labels.paragon_tab)])],
            true,
        ),
        call_method(
            get_path("PRCContentManager", &["m_mcTopButton"]),
            "SetText",
            vec![loc_installed()],
            true,
        ),
    ]);
    let switch_to_installed = patch::join(&[
        send_message("PRCContentManager.SelectTab Installed"),
        call_method(
            get_path("PRCContentManager", &["m_mcConsoleHeader"]),
            "SetText",
            vec![loc_installed()],
            true,
        ),
        call_method(
            get_path("PRCContentManager", &["m_mcTopButton"]),
            "SetText",
            vec![patch::push(&[Value::text(labels.paragon_tab)])],
            true,
        ),
    ]);
    let disable_when_empty = if_then(
        patch::join(&[
            call_method(
                get_path("ExternalCommands", &[]),
                "GetNumMembers",
                vec![patch::push(&[Value::text("ContentManager.PRCInstalledContentList")])],
                false,
            ),
            patch::push(&[Value::Integer(0)]),
            patch::do_op(Op::Equals2),
        ]),
        call_method(
            get_path("PRCContentManager", &["m_mcBottomButton"]),
            "Disable",
            vec![],
            true,
        ),
    );
    let toggle_fn = patch::function(&patch::join(&[
        set_member(
            prc(),
            "m_bParagonModsTab",
            patch::join(&[
                get_path("PRCContentManager", &["m_bParagonModsTab"]),
                patch::do_op(Op::Not),
            ]),
        ),
        if_then_else(
            get_path("PRCContentManager", &["m_bParagonModsTab"]),
            switch_to_paragon,
            switch_to_installed,
        ),
        set_member(prc(), "m_Selectables", patch::push(&[Value::Null])),
        set_member(prc(), "m_nCurrentSelectable", patch::push(&[Value::Integer(0)])),
        set_member(prc(), "nCurrentOfferUniqueId", patch::push(&[Value::Integer(-1)])),
        set_member(prc(), "CurrentDetailImg", patch::push(&[Value::text("")])),
        call_method(
            get_path("PRCContentManager", &["s_ScrollingWindow"]),
            "SetScrollPercentage",
            vec![patch::push(&[Value::Integer(0)])],
            true,
        ),
        call_method(get_path("OfferList", &[]), "ClearList", vec![], true),
        set_member(
            get_path("PRCContentManager", &["OfferGroupList"]),
            "nDirtyCount",
            patch::push(&[Value::Integer(-1)]),
        ),
        call_method(
            get_path("PRCContentManager", &["OfferGroupList"]),
            "BatchUpdate",
            vec![call_method(
                get_path("ExternalCommands", &[]),
                "GetValue",
                vec![patch::push(&[Value::text("ContentManager.DirtyOfferCount")])],
                false,
            )],
            true,
        ),
        disable_when_empty,
    ]));

    // 4. Hide `StatusIcon_mc` when a Paragon mod has no preview image (`CurrentDetailImg == ""`).
    let refresh_offer_wrapper = patch::function_with_params(
        &["id"],
        &patch::join(&[
            call_method(
                prc(),
                "_origRefreshOffer",
                vec![patch::push(&[Value::Register(2)])],
                true,
            ),
            if_then(
                patch::join(&[
                    get_path("PRCContentManager", &["CurrentDetailImg"]),
                    patch::push(&[Value::text("")]),
                    patch::do_op(Op::Equals2),
                ]),
                set_member(
                    get_path("PRCContentManager", &["OfferDetailsList", "StatusIcon_mc"]),
                    "_alpha",
                    patch::push(&[Value::Integer(0)]),
                ),
            ),
        ]),
    );

    // 5. Intercept `(Y)` / `LB` / `RB` in `DoAction(btn=r2, pressed=r3, repeat=r4)` to switch tabs, and ignore `(A)`
    //    when the active list is empty.
    let return_undef = patch::join(&[patch::push(&[Value::Undefined]), patch::do_op(Op::Return)]);
    let do_toggle_and_return = patch::join(&[
        call_method(
            get_path("PRCContentManager", &["m_mcTopButton"]),
            "PlayFeedback",
            vec![],
            true,
        ),
        call_method(prc(), "ToggleParagonModsTab", vec![], true),
        return_undef.clone(),
    ]);
    let check_button = |gamepad_member: &str| {
        if_then(
            patch::join(&[
                patch::push(&[Value::Register(2)]),
                get_path("Gamepad", &[gamepad_member]),
                patch::do_op(Op::Equals2),
            ]),
            do_toggle_and_return.clone(),
        )
    };
    let guard_empty_activate = if_then(
        patch::join(&[
            patch::push(&[Value::Register(2)]),
            get_path("Gamepad", &["BottomAction"]),
            patch::do_op(Op::Equals2),
        ]),
        patch::join(&[
            if_then(
                patch::join(&[get_path("PRCContentManager", &["m_Selectables"]), patch::do_op(Op::Not)]),
                return_undef.clone(),
            ),
            if_then(
                patch::join(&[
                    get_path("PRCContentManager", &["m_Selectables", "length"]),
                    patch::push(&[Value::Integer(0)]),
                    patch::do_op(Op::Equals2),
                ]),
                return_undef,
            ),
        ]),
    );
    let on_fresh_press = if_then(
        patch::push(&[Value::Register(3)]),
        if_then(
            patch::join(&[patch::push(&[Value::Register(4)]), patch::do_op(Op::Not)]),
            patch::join(&[
                check_button("TopAction"),
                check_button("LeftShoulder"),
                check_button("RightShoulder"),
                guard_empty_activate,
            ]),
        ),
    );
    let do_action_wrapper = patch::function_with_params(
        &["btn", "pressed", "repeat"],
        &patch::join(&[
            on_fresh_press,
            call_method(
                prc(),
                "_origDoAction",
                vec![
                    patch::push(&[Value::Register(2)]),
                    patch::push(&[Value::Register(3)]),
                    patch::push(&[Value::Register(4)]),
                ],
                true,
            ),
        ]),
    );

    // 6. Reset active tab back to `Installed` on `FinishScene` so `journal.gfx` always sees vanilla add-ins.
    let finish_wrapper = patch::function(&patch::join(&[
        send_message("PRCContentManager.SelectTab Installed"),
        call_method(prc(), "_origFinishScene", vec![], true),
    ]));

    // 7. Wrap `PRCContentManager.StartScene` (which preloads `_root` into r1) so our `_root.*_mc_init` wrappers
    //    override the functions `StartScene` assigns onto `_root`.
    let start_scene_wrapper = patch::function(&patch::join(&[
        call_method(
            get_path("PRCContentManager", &["_origStartScene"]),
            "call",
            vec![patch::push(&[Value::Register(1)])],
            true,
        ),
        set_member(
            get_path("_root", &[]),
            "_origHeaderInit",
            get_path("_root", &["offerSubListHeader_mc_init"]),
        ),
        set_member(
            get_path("_root", &[]),
            "offerSubListHeader_mc_init",
            get_path("PRCContentManager", &["_paragonHeaderInit"]),
        ),
        set_member(
            get_path("_root", &[]),
            "_origTopBtnInit",
            get_path("_root", &["BtnTopAction_mc_init"]),
        ),
        set_member(
            get_path("_root", &[]),
            "BtnTopAction_mc_init",
            get_path("PRCContentManager", &["_paragonTopBtnInit"]),
        ),
    ]));

    let install = patch::join(&[
        set_member(prc(), CONSOLE_PATCH_MARKER, patch::push(&[Value::Integer(1)])),
        set_member(prc(), "m_bParagonModsTab", patch::push(&[Value::Bool(false)])),
        set_member(prc(), "_paragonHeaderInit", header_init),
        set_member(prc(), "_paragonTopBtnInit", top_btn_init),
        set_member(prc(), "_origStartScene", get_path("PRCContentManager", &["StartScene"])),
        set_member(prc(), "StartScene", start_scene_wrapper),
        set_member(prc(), "ToggleParagonModsTab", toggle_fn),
        set_member(
            prc(),
            "_origRefreshOffer",
            get_path("PRCContentManager", &["RefreshOfferDetailsWindow"]),
        ),
        set_member(prc(), "RefreshOfferDetailsWindow", refresh_offer_wrapper),
        set_member(prc(), "_origDoAction", get_path("PRCContentManager", &["DoAction"])),
        set_member(prc(), "DoAction", do_action_wrapper),
        set_member(
            prc(),
            "_origFinishScene",
            get_path("PRCContentManager", &["FinishScene"]),
        ),
        set_member(prc(), "FinishScene", finish_wrapper),
    ]);

    if_then(
        patch::join(&[
            get_path("PRCContentManager", &[CONSOLE_PATCH_MARKER]),
            patch::do_op(Op::Not),
        ]),
        install,
    )
}

/// Strips the defunct EA/BioWare Points balance footer (`BioWare points balance --`, refresh button, `Add Points`,
/// `Buy Content`, and Premium Content quest purchase wallet bar) from `journal.gfx`'s Downloadable Content tab.
///
/// Idempotent: returns `Some(copy)` unchanged if already stripped, or `None` if `movie` is not `journal.gfx`.
pub fn strip_journal_bioware_points(movie: &[u8]) -> Option<Vec<u8>> {
    // Identify `journal.gfx` by its `ContentPRC_mc` / `ScrollingPRCWindow_mc` Downloadable Content tab.
    patch::frame_placements(movie, "PRC_intro")
        .into_iter()
        .find(|p| p.name == "ContentPRC_mc")?;

    let mut out = movie.to_vec();

    // 1. Strip `Wallet_Label_mc` and `WalletBalance_mc` from `ContentPRC_mc` (`OfferDetails_mc` stays intact).
    for name in ["Wallet_Label_mc", "WalletBalance_mc"] {
        if let Some(inst) = patch::find_instance(&out, name)
            && let Some(stripped) = patch::remove_placed(&out, inst.sprite, inst.depth)
        {
            out = stripped;
        }
    }

    // 2. Strip `DAStore_mc` ("Add Points") and `BuyContent_mc` ("Buy Content") from the PRC store button pair.
    if let Some(store_btn) = patch::find_instance(&out, "DAStore_mc") {
        let store_sprite = store_btn.sprite;
        for child in patch::instances_of(&out, store_sprite) {
            if let Some(stripped) = patch::remove_placed(&out, store_sprite, child.depth) {
                out = stripped;
            }
        }
    }

    // 3. Empty `RefreshGroup_mc`'s sprite (the wallet balance refresh arrow) without disturbing root tween depths.
    if let Some(refresh_place) = patch::frame_placements(&out, "PRC_intro")
        .into_iter()
        .chain(patch::frame_placements(&out, "PRC"))
        .find(|p| p.name == "RefreshGroup_mc")
    {
        for child in patch::instances_of(&out, refresh_place.character) {
            if let Some(stripped) = patch::remove_placed(&out, refresh_place.character, child.depth) {
                out = stripped;
            }
        }
    } else if let Some(stripped) = patch::remove_timeline_instance(&out, "RefreshGroup_mc") {
        out = stripped;
    }

    // 4. Strip `QstWalletLabel_mc`, `QstWalletBalance_mc`, `MoreInfo_mc`, and `BuyContent_mc` from the Premium
    //    Content quest offer footer sprite.
    for name in [
        "QstWalletLabel_mc",
        "QstWalletBalance_mc",
        "MoreInfo_mc",
        "BuyContent_mc",
    ] {
        if let Some(inst) = patch::find_instance(&out, name)
            && let Some(stripped) = patch::remove_placed(&out, inst.sprite, inst.depth)
        {
            out = stripped;
        }
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_content_manager_movie_returns_none() {
        assert!(patch_content_manager(b"not a swf").is_none());
    }

    #[cfg(feature = "ruffle")]
    #[test]
    fn ruffle_runs_patched_content_manager_tabs_and_switches_between_installed_and_paragon_mods() {
        use crate::gfx;
        use crate::player::{ExternalValue, Gui, Host, Reply};
        use paragon_core::gui::panels::content::{ContentManager, ContentTab, ParagonModEntry};
        use paragon_core::gui::tree::observer::Walk;
        use paragon_formats::addins::AddInRecord;
        use std::sync::{Arc, Mutex};

        struct MockHost {
            cm: Arc<Mutex<ContentManager>>,
            messages: Arc<Mutex<Vec<String>>>,
        }

        impl Host for MockHost {
            fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
                match name {
                    "SendMessage" => {
                        self.messages.lock().unwrap().push(args.to_owned());
                        if let Some(tab) = args.strip_prefix("PRCContentManager.SelectTab ") {
                            let mut cm = self.cm.lock().unwrap();
                            match tab.trim() {
                                "ParagonMods" => cm.select_tab(ContentTab::ParagonMods),
                                _ => cm.select_tab(ContentTab::Installed),
                            }
                        }
                        None
                    }
                    "GetValue" => {
                        let val = args
                            .strip_prefix("ContentManager.")
                            .and_then(|rest| {
                                let parts: Vec<&str> = rest.split('.').collect();
                                self.cm.lock().unwrap().get(&parts)
                            })
                            .unwrap_or_default();
                        Some(Reply(ExternalValue::String(val), None))
                    }
                    "GetNumMembers" => {
                        let n = self.cm.lock().unwrap().count(args).unwrap_or(0);
                        Some(Reply(ExternalValue::Number(n as f64), None))
                    }
                    "GetTlkString" => {
                        let id = args.split_whitespace().next().and_then(|s| s.parse::<i32>().ok());
                        let text = if id == Some(LOC_INSTALLED_CONTENT_TLK) {
                            "Installed Content"
                        } else {
                            "LOC"
                        };
                        Some(Reply(ExternalValue::String(text.into()), None))
                    }
                    _ => None,
                }
            }

            fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
                let first_str = || match args.first() {
                    Some(ExternalValue::String(s)) => Some(s.as_str()),
                    _ => None,
                };
                match name {
                    "GetValue" | "GetString" | "GetNumber" => {
                        let path = first_str().unwrap_or("");
                        if let Some(rest) = path.strip_prefix("ContentManager.") {
                            let parts: Vec<&str> = rest.split('.').collect();
                            if let Some(val) = self.cm.lock().unwrap().get(&parts) {
                                return if name == "GetNumber" {
                                    ExternalValue::Number(val.parse().unwrap_or(0.0))
                                } else {
                                    ExternalValue::String(val)
                                };
                            }
                        }
                        if name == "GetNumber" {
                            ExternalValue::Number(0.0)
                        } else {
                            ExternalValue::String(String::new())
                        }
                    }
                    "GetNumMembers" => {
                        let path = first_str().unwrap_or("");
                        let n = self.cm.lock().unwrap().count(path).unwrap_or(0);
                        ExternalValue::Number(n as f64)
                    }
                    "GetStringById" => ExternalValue::String(format!("LOC_{:?}", args.first())),
                    "SendMessage" | "SendMessageArgs" => {
                        let msg = args
                            .iter()
                            .filter_map(|v| match v {
                                ExternalValue::String(s) => Some(s.as_str()),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        self.messages.lock().unwrap().push(msg.clone());
                        if let Some(tab) = msg.strip_prefix("PRCContentManager.SelectTab ") {
                            let mut cm = self.cm.lock().unwrap();
                            match tab.trim() {
                                "ParagonMods" => cm.select_tab(ContentTab::ParagonMods),
                                _ => cm.select_tab(ContentTab::Installed),
                            }
                        }
                        ExternalValue::Undefined
                    }
                    _ => ExternalValue::Undefined,
                }
            }
        }

        let Ok(game_dir) = std::env::var("PARAGON_GAME") else {
            return;
        };
        let Ok(index) = paragon_assets::Index::build(std::path::Path::new(&game_dir), None, None) else {
            return;
        };
        let index = Arc::new(index);
        let Ok(raw) = index.read("prccontentmanager.gfx") else {
            return;
        };
        let mut atlases = paragon_assets::atlas::Atlases::new(Arc::clone(&index));
        let (swf, _) = gfx::to_swf(&raw, &mut |n| atlases.image(n)).expect("convert prccontentmanager.gfx");
        let patched = patch_content_manager(&swf).expect("patch prccontentmanager");
        // Idempotent second call succeeds and returns identical bytes.
        assert_eq!(patch_content_manager(&patched).as_deref(), Some(patched.as_slice()));

        let tabs_sprite = patch::exported_character(&patched, TABS_SPRITE_EXPORT).unwrap();
        let tab_names: Vec<String> = patch::instances_of(&patched, tabs_sprite)
            .into_iter()
            .map(|i| i.name)
            .collect();
        assert_eq!(tab_names, ["AvailableTab_mc", "DownloadingTab_mc"]);

        let mut cm = ContentManager::default();
        cm.update_installed_content_list(&[AddInRecord {
            uid: "DAO_PRC_CP_1".into(),
            title: "The Stone Prisoner".into(),
            enabled: true,
            publisher: "BioWare".into(),
            release_date: "11/3/2009".into(),
            game_version: "1.0".into(),
            description: "Shale companion DLC.".into(),
            meets_requirements: true,
            ..AddInRecord::default()
        }]);
        cm.update_paragon_mods_list(&[ParagonModEntry {
            id: "photocam".into(),
            name: "Photo Cam".into(),
            version: "0.1.0".into(),
            author: "Whocares66-Dev".into(),
            link: "https://github.com/Whocares66-Dev/DAOPhotoCam".into(),
            image: String::new(),
            description: "Free-fly photo camera.".into(),
            enabled: true,
            faulted: None,
        }]);
        let cm = Arc::new(Mutex::new(cm));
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

        let view = (1024, 768);
        let renderer = ruffle_render::backend::null::NullRenderer::new(ruffle_core::ViewportDimensions {
            width: view.0,
            height: view.1,
            scale_factor: 1.0,
        });
        let mut gui = Gui::new(
            Box::new(renderer),
            &patched,
            "prccontentmanager",
            view,
            files,
            Some(Box::new(MockHost {
                cm: Arc::clone(&cm),
                messages: Arc::clone(&messages),
            })),
            &[],
        )
        .expect("start prccontentmanager in Ruffle");

        let pump = |gui: &mut Gui, cm: &Arc<Mutex<ContentManager>>| {
            gui.process_observer_batches();
            gui.pump_tokens(
                0.033,
                || (),
                |(), path| {
                    let text = path.strip_prefix("ContentManager.").and_then(|rest| {
                        let parts: Vec<&str> = rest.split('.').collect();
                        cm.lock().unwrap().get(&parts)
                    });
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
        assert!(gui.is_ready(), "prccontentmanager must finish preloading in Ruffle");
        gui.invoke("_root", "StartSceneFromGame", &[]);
        gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
        for _ in 0..10 {
            gui.tick(33.0);
            pump(&mut gui, &cm);
        }

        // Starts directly on ContentStatus with Installed Content selected (never OfferList).
        assert_eq!(cm.lock().unwrap().active_tab(), ContentTab::Installed);
        assert_eq!(
            gui.get_variable("_global.PRCContentManager._paragonWrapped"),
            ExternalValue::Number(1.0)
        );
        assert_eq!(
            gui.get_variable("_global.PRCContentManager.nCurrentTab"),
            gui.get_variable("_global.PRCContentManager.PRC_GROUP_CONTENTSTATUS")
        );

        // Click the second tab ("Paragon Mods") at stage coordinates `(33 + 320 + 150, 63 + 12) = (503, 75)`.
        gui.mouse_move(503.0, 75.0);
        gui.tick(33.0);
        gui.mouse_button(503.0, 75.0, 0, true);
        gui.tick(33.0);
        gui.mouse_button(503.0, 75.0, 0, false);
        for _ in 0..6 {
            gui.tick(33.0);
            pump(&mut gui, &cm);
        }

        assert_eq!(
            cm.lock().unwrap().active_tab(),
            ContentTab::ParagonMods,
            "clicking second tab must switch to ParagonMods (messages: {:?}, tabs_x: {:?})",
            messages.lock().unwrap(),
            gui.get_variable("_root.instance113.DownloadingTab_mc._x")
        );
        assert_eq!(
            gui.invoke(
                "_global.PRCContentManager.StatusDetailsList.ReleaseDateLabel_mc",
                "GetText",
                &[],
            ),
            ExternalValue::String("Version:".to_owned())
        );
        assert_eq!(
            gui.invoke(
                "_global.PRCContentManager.StatusDetailsList.GameVersionLabel_mc",
                "GetText",
                &[],
            ),
            ExternalValue::String("Link:".to_owned())
        );
        assert_eq!(
            gui.get_variable("_global.PRCContentManager.StatusDetailsList.GameVersion_mc.TextField._width"),
            ExternalValue::Number(PARAGON_LINK_WIDTH as f64)
        );

        // Select the first Paragon mod (Photo Cam, empty image) and verify Details pane populates & hides empty icon.
        let mod_uid = cm.lock().unwrap().paragon_mods[0].unique_id;
        gui.invoke(
            "_global.PRCContentManager",
            "RefreshStatusDetailsWindow",
            &[ExternalValue::Number(mod_uid as f64)],
        );
        gui.tick(33.0);
        assert_eq!(
            gui.invoke(
                "_global.PRCContentManager.StatusDetailsList.ContentStatusLabel_mc",
                "GetText",
                &[],
            ),
            ExternalValue::String("Photo Cam".to_owned())
        );
        assert_eq!(
            gui.invoke(
                "_global.PRCContentManager.StatusDetailsList.ReleaseDate_mc",
                "GetText",
                &[],
            ),
            ExternalValue::String("0.1.0".to_owned())
        );
        assert_eq!(
            gui.invoke(
                "_global.PRCContentManager.StatusDetailsList.GameVersion_mc",
                "GetText",
                &[],
            ),
            ExternalValue::String("github.com/Whocares66-Dev/DAOPhotoCam".to_owned())
        );
        assert_eq!(
            gui.get_variable("_global.PRCContentManager.StatusDetailsList.StatusIcon_mc._alpha"),
            ExternalValue::Number(0.0),
            "mods without an image must hide StatusIcon_mc"
        );

        // Click back to the first tab ("Installed Content") at `(33 + 2 + 150, 63 + 12) = (185, 75)`.
        gui.mouse_move(185.0, 75.0);
        gui.tick(33.0);
        gui.mouse_button(185.0, 75.0, 0, true);
        gui.tick(33.0);
        gui.mouse_button(185.0, 75.0, 0, false);
        for _ in 0..6 {
            gui.tick(33.0);
            pump(&mut gui, &cm);
        }

        assert_eq!(cm.lock().unwrap().active_tab(), ContentTab::Installed);
        assert_eq!(
            gui.get_variable("_global.PRCContentManager.StatusDetailsList.GameVersion_mc.TextField._width"),
            ExternalValue::Number(VANILLA_GAME_VERSION_WIDTH as f64)
        );

        // Switch back to ParagonMods, then invoke FinishScene -> resets active_tab to Installed.
        gui.mouse_move(503.0, 75.0);
        gui.tick(33.0);
        gui.mouse_button(503.0, 75.0, 0, true);
        gui.tick(33.0);
        gui.mouse_button(503.0, 75.0, 0, false);
        gui.tick(33.0);
        assert_eq!(cm.lock().unwrap().active_tab(), ContentTab::ParagonMods);

        gui.invoke("_global.PRCContentManager", "FinishScene", &[]);
        gui.tick(33.0);
        assert_eq!(
            cm.lock().unwrap().active_tab(),
            ContentTab::Installed,
            "closing prccontentmanager must reset active tab to Installed for journal.gfx"
        );
    }

    #[test]
    fn non_console_content_manager_returns_none() {
        assert!(patch_console_content_manager(b"not a swf").is_none());
        assert!(strip_journal_bioware_points(b"not a swf").is_none());
    }

    #[cfg(feature = "ruffle")]
    #[test]
    fn strip_journal_bioware_points_removes_wallet_and_store_controls_idempotently() {
        let Some(game_dir) = std::env::var_os("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .or_else(paragon_assets::detect_install)
        else {
            return;
        };
        let Ok(index) = paragon_assets::Index::build(&game_dir, None, None) else {
            return;
        };
        let Ok(raw) = index.read("journal.gfx") else {
            return;
        };
        let (swf, _) = crate::gfx::to_swf(&raw, &mut |_| None).expect("convert journal.gfx");
        let stripped = strip_journal_bioware_points(&swf).expect("strip BioWare points from journal.gfx");
        assert_eq!(
            strip_journal_bioware_points(&stripped).as_deref(),
            Some(stripped.as_slice()),
            "strip_journal_bioware_points must be idempotent"
        );
        for removed in [
            "Wallet_Label_mc",
            "WalletBalance_mc",
            "DAStore_mc",
            "BuyContent_mc",
            "QstWalletLabel_mc",
            "QstWalletBalance_mc",
            "MoreInfo_mc",
        ] {
            assert!(
                patch::find_instance(&stripped, removed).is_none(),
                "{removed} must be stripped from journal.gfx"
            );
        }
        assert!(
            patch::find_instance(&stripped, "OfferDetails_mc").is_some(),
            "OfferDetails_mc must stay intact"
        );
    }

    #[cfg(feature = "ruffle")]
    #[test]
    fn ruffle_runs_console_content_manager_and_toggles_paragon_mods() {
        use crate::gfx;
        use crate::player::{ExternalValue, Gui, Host, Reply};
        use paragon_core::gui::panels::content::{ContentManager, ContentTab, ParagonModEntry};
        use paragon_core::gui::tree::observer::Walk;
        use paragon_formats::addins::AddInRecord;
        use std::sync::{Arc, Mutex};

        struct MockHost {
            cm: Arc<Mutex<ContentManager>>,
            messages: Arc<Mutex<Vec<String>>>,
        }

        impl MockHost {
            fn handle_msg(&self, msg: &str) {
                self.messages.lock().unwrap().push(msg.to_owned());
                if let Some(tab) = msg.strip_prefix("PRCContentManager.SelectTab ") {
                    let mut cm = self.cm.lock().unwrap();
                    match tab.trim() {
                        "ParagonMods" => cm.select_tab(ContentTab::ParagonMods),
                        _ => cm.select_tab(ContentTab::Installed),
                    }
                } else if let Some(rest) = msg.strip_prefix("PRCContentManager.AddInDisable ") {
                    if let Ok(idx) = rest.trim().parse::<usize>() {
                        let mut cm = self.cm.lock().unwrap();
                        if cm.active_tab() == ContentTab::ParagonMods {
                            cm.set_paragon_mod_enabled(idx, false);
                        } else {
                            cm.set_add_in_enabled(idx, false);
                        }
                    }
                } else if let Some(rest) = msg.strip_prefix("PRCContentManager.AddInEnable ")
                    && let Ok(idx) = rest.trim().parse::<usize>()
                {
                    let mut cm = self.cm.lock().unwrap();
                    if cm.active_tab() == ContentTab::ParagonMods {
                        cm.set_paragon_mod_enabled(idx, true);
                    } else {
                        cm.set_add_in_enabled(idx, true);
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
                        let val = args
                            .strip_prefix("ContentManager.")
                            .and_then(|rest| {
                                let parts: Vec<&str> = rest.split('.').collect();
                                self.cm.lock().unwrap().get(&parts)
                            })
                            .unwrap_or_default();
                        Some(Reply(ExternalValue::String(val), None))
                    }
                    "GetNumMembers" => {
                        let n = self.cm.lock().unwrap().count(args).unwrap_or(0);
                        Some(Reply(ExternalValue::Number(n as f64), None))
                    }
                    "GetTlkString" => {
                        let id = args.split_whitespace().next().and_then(|s| s.parse::<i32>().ok());
                        let text = if id == Some(LOC_INSTALLED_CONTENT_TLK) {
                            "Installed Content"
                        } else {
                            "LOC"
                        };
                        Some(Reply(ExternalValue::String(text.into()), None))
                    }
                    _ => None,
                }
            }

            fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
                let first_str = || match args.first() {
                    Some(ExternalValue::String(s)) => Some(s.as_str()),
                    _ => None,
                };
                match name {
                    "GetValue" | "GetString" | "GetNumber" => {
                        let path = first_str().unwrap_or("");
                        if let Some(rest) = path.strip_prefix("ContentManager.") {
                            let parts: Vec<&str> = rest.split('.').collect();
                            if let Some(val) = self.cm.lock().unwrap().get(&parts) {
                                return if name == "GetNumber" {
                                    ExternalValue::Number(val.parse().unwrap_or(0.0))
                                } else {
                                    ExternalValue::String(val)
                                };
                            }
                        }
                        if name == "GetNumber" {
                            ExternalValue::Number(0.0)
                        } else {
                            ExternalValue::String(String::new())
                        }
                    }
                    "GetBool" => {
                        let path = first_str().unwrap_or("");
                        let val = path
                            .strip_prefix("ContentManager.")
                            .and_then(|rest| {
                                let parts: Vec<&str> = rest.split('.').collect();
                                self.cm.lock().unwrap().get(&parts)
                            })
                            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                        ExternalValue::Bool(val)
                    }
                    "GetNumMembers" => {
                        let path = first_str().unwrap_or("");
                        let n = self.cm.lock().unwrap().count(path).unwrap_or(0);
                        ExternalValue::Number(n as f64)
                    }
                    "GetStringById" | "GetTlkString" => match args.first() {
                        Some(ExternalValue::Number(n)) if *n as i32 == LOC_INSTALLED_CONTENT_TLK => {
                            ExternalValue::String("Installed Content".into())
                        }
                        _ => ExternalValue::String("LOC".into()),
                    },
                    "SendMessage" | "SendMessageArgs" => {
                        let msg = args
                            .iter()
                            .filter_map(|v| match v {
                                ExternalValue::String(s) => Some(s.clone()),
                                ExternalValue::Number(n) => Some(format!("{}", *n as i64)),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        self.handle_msg(&msg);
                        ExternalValue::Undefined
                    }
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
        let Ok(raw) = index.read("gp_prccontentmanager.gfx") else {
            return;
        };
        let (swf, _) = gfx::to_swf(&raw, &mut |_| None).expect("convert gp_prccontentmanager.gfx");
        if !patch::is_ferelden_on_the_couch(&swf) {
            eprintln!(
                "skipped: the installed gp_prccontentmanager.gfx is not Ferelden on the Couch's, which the patch is for"
            );
            return;
        }
        let patched = patch_console_content_manager(&swf).expect("patch gp_prccontentmanager.gfx");
        assert_eq!(
            patch_console_content_manager(&patched).as_deref(),
            Some(patched.as_slice()),
            "console patch must be idempotent"
        );

        let mut cm = ContentManager::default();
        cm.update_installed_content_list(&[AddInRecord {
            uid: "DAO_PRC_CP_1".into(),
            title: "The Stone Prisoner".into(),
            enabled: true,
            publisher: "BioWare".into(),
            description: "Shale companion DLC.".into(),
            meets_requirements: true,
            ..AddInRecord::default()
        }]);
        cm.update_paragon_mods_list(&[ParagonModEntry {
            id: "example_overhaul".into(),
            name: "Example Overhaul".into(),
            version: "0.2.0".into(),
            author: "Example Author".into(),
            link: String::new(),
            image: String::new(),
            description: "Asset overhaul mod.".into(),
            enabled: true,
            faulted: None,
        }]);
        let cm = Arc::new(Mutex::new(cm));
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
            "gp_prccontentmanager",
            view,
            files,
            Some(Box::new(MockHost {
                cm: Arc::clone(&cm),
                messages: Arc::clone(&messages),
            })),
            &[],
        )
        .expect("start gp_prccontentmanager in Ruffle");

        let pump = |gui: &mut Gui, cm: &Arc<Mutex<ContentManager>>| {
            gui.process_observer_batches();
            gui.pump_tokens(
                0.033,
                || (),
                |(), path| {
                    let text = path.strip_prefix("ContentManager.").and_then(|rest| {
                        let parts: Vec<&str> = rest.split('.').collect();
                        cm.lock().unwrap().get(&parts)
                    });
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
        assert!(gui.is_ready(), "gp_prccontentmanager must preload");
        gui.invoke("_root", "StartSceneFromGame", &[]);
        for _ in 0..10 {
            gui.tick(33.0);
            pump(&mut gui, &cm);
        }

        // Starts on Installed Content with `(Y) Paragon Mods` button visible.
        assert_eq!(cm.lock().unwrap().active_tab(), ContentTab::Installed);
        assert_eq!(
            gui.get_variable("_global.PRCContentManager.m_mcTopButton._visible"),
            ExternalValue::Bool(true)
        );
        assert_eq!(
            gui.invoke("_global.PRCContentManager.m_mcTopButton", "GetButtonText", &[]),
            ExternalValue::String("Paragon Mods".into())
        );

        // Press `(Y)` (TopAction) via `DoAction` -> switches to Paragon Mods!
        let top_btn = gui.get_variable("_global.Gamepad.TopAction");
        gui.invoke(
            "_global.PRCContentManager",
            "DoAction",
            &[top_btn, ExternalValue::Bool(true), ExternalValue::Bool(false)],
        );
        for _ in 0..8 {
            gui.tick(33.0);
            pump(&mut gui, &cm);
        }

        assert_eq!(cm.lock().unwrap().active_tab(), ContentTab::ParagonMods);
        assert_eq!(
            gui.invoke("_global.PRCContentManager.m_mcConsoleHeader", "GetText", &[]),
            ExternalValue::String("Paragon Mods".into())
        );
        assert_eq!(
            gui.invoke("_global.PRCContentManager.m_mcTopButton", "GetButtonText", &[]),
            ExternalValue::String("Installed Content".into())
        );
        assert_eq!(
            gui.get_variable("_global.PRCContentManager.m_Selectables.length"),
            ExternalValue::Number(1.0)
        );
        assert_eq!(
            gui.invoke(
                "_global.PRCContentManager.OfferDetailsList.OfferDetailsLabel_mc",
                "GetText",
                &[],
            ),
            ExternalValue::String("Example Overhaul".into())
        );
        assert_eq!(
            gui.get_variable("_global.PRCContentManager.OfferDetailsList.StatusIcon_mc._alpha"),
            ExternalValue::Number(0.0),
            "Paragon mod without image must hide StatusIcon_mc"
        );

        // Press `(A)` (BottomAction) -> disables the Paragon mod (`AddInDisable 0`)!
        let bottom_btn = gui.get_variable("_global.Gamepad.BottomAction");
        gui.invoke(
            "_global.PRCContentManager",
            "DoAction",
            &[bottom_btn, ExternalValue::Bool(true), ExternalValue::Bool(false)],
        );
        for _ in 0..4 {
            gui.tick(33.0);
            pump(&mut gui, &cm);
        }
        assert!(
            !cm.lock().unwrap().paragon_mods[0].status,
            "pressing A on Paragon Mods entry must toggle mod off (messages: {:?})",
            messages.lock().unwrap()
        );

        // Closing the screen resets active tab back to `Installed`.
        gui.invoke("_global.PRCContentManager", "FinishScene", &[]);
        gui.tick(33.0);
        assert_eq!(cm.lock().unwrap().active_tab(), ContentTab::Installed);
    }
}
