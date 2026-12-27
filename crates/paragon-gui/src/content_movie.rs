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

use crate::as2::{
    self, add, call, get_value, if_then, if_then_else, int, member, param, path, run, send, set_member, talk, text,
    this,
};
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
const LOC_STATUS_TLK: i32 = 378_294;
const LOC_ENABLED_TLK: i32 = 381_983;
const LOC_DISABLED_TLK: i32 = 381_984;
const LOC_SELECT_TLK: i32 = 336_203;
/// The width and height the console's details give an entry's picture (`DLCImageIsDone`, PRCContentManager.as).
const CONSOLE_PICTURE_SIZE: i32 = 128;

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

/// Wraps `PRCContentManager.FinishScene` (to reset the active tab to `Installed`) and
/// `PRCContentManager.RefreshStatusDetailsWindow` (to hide `StatusIcon_mc` when a mod has no `image`).
fn wrap_content_manager_hooks() -> Vec<u8> {
    let finish_wrapper = patch::function(&patch::join(&[
        send(text("PRCContentManager.SelectTab Installed")),
        run(path("PRCContentManager", &[]), "_origFinishScene", vec![]),
    ]));

    // `id` arrives in register 2 (`function_with_params(&["id"], ...)`).
    let hide_empty_icon = if_then(
        patch::join(&[
            path("PRCContentManager", &["CurrentDetailImg"]),
            text(""),
            patch::do_op(Op::Equals2),
        ]),
        set_member(
            path("PRCContentManager", &["StatusDetailsList", "StatusIcon_mc"]),
            "_alpha",
            int(0),
        ),
    );
    let refresh_wrapper = patch::function_with_params(
        &["id"],
        &patch::join(&[
            run(path("PRCContentManager", &[]), "_origRefreshStatus", vec![param(0)]),
            hide_empty_icon,
        ]),
    );

    let body = patch::join(&[
        set_member(path("PRCContentManager", &[]), "_paragonWrapped", int(1)),
        set_member(
            path("PRCContentManager", &[]),
            "_origFinishScene",
            path("PRCContentManager", &["FinishScene"]),
        ),
        set_member(path("PRCContentManager", &[]), "FinishScene", finish_wrapper),
        set_member(
            path("PRCContentManager", &[]),
            "_origRefreshStatus",
            path("PRCContentManager", &["RefreshStatusDetailsWindow"]),
        ),
        set_member(
            path("PRCContentManager", &[]),
            "RefreshStatusDetailsWindow",
            refresh_wrapper,
        ),
    ]);

    if_then(
        patch::join(&[path("PRCContentManager", &["_paragonWrapped"]), patch::do_op(Op::Not)]),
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
        text(labels.version)
    } else {
        path("Localization", &["Strings", "LOC_PRC_RELEASE_DATE"])
    };
    let game_ver_label_expr = if paragon_mods {
        text(labels.link)
    } else {
        path("Localization", &["Strings", "LOC_PRC_REQUIRED_GAME_VERSION"])
    };
    let (link_x, link_w) = if paragon_mods {
        (PARAGON_LINK_X, PARAGON_LINK_WIDTH)
    } else {
        (VANILLA_GAME_VERSION_X, VANILLA_GAME_VERSION_WIDTH)
    };

    let already_on_status = patch::join(&[
        path("PRCContentManager", &["nCurrentTab"]),
        path("PRCContentManager", &["PRC_GROUP_CONTENTSTATUS"]),
        patch::do_op(Op::Equals2),
    ]);

    let swap_in_place = patch::join(&[
        set_member(path("PRCContentManager", &[]), "CurrentDetailImg", text("")),
        set_member(path("PRCContentManager", &[]), "nCurrentStatusUniqueId", int(-1)),
        run(
            path("PRCContentManager", &["StatusDetailsList", "ReleaseDateLabel_mc"]),
            "SetText",
            vec![release_label_expr],
        ),
        run(
            path("PRCContentManager", &["StatusDetailsList", "GameVersionLabel_mc"]),
            "SetText",
            vec![game_ver_label_expr],
        ),
        set_member(
            path(
                "PRCContentManager",
                &["StatusDetailsList", "GameVersion_mc", "TextField"],
            ),
            "_x",
            int(link_x),
        ),
        set_member(
            path(
                "PRCContentManager",
                &["StatusDetailsList", "GameVersion_mc", "TextField"],
            ),
            "_width",
            int(link_w),
        ),
        run(
            path("PRCContentManager", &[]),
            "RefreshStatusDetailsWindow",
            vec![int(-1)],
        ),
        // Pump `StatusList.BatchUpdate` immediately so switching tabs updates on the very same frame.
        run(
            path("PRCContentManager", &["ContentGroupList"]),
            "BatchUpdate",
            vec![call(
                path("ExternalCommands", &[]),
                "GetValue",
                vec![text("ContentManager.DirtyStatusCount")],
            )],
        ),
    ]);

    let enter_status_scene = patch::join(&[
        set_member(
            path("PRCContentManager", &[]),
            "_tabFn",
            call(
                path("PRCContentManager", &[]),
                "OptionTabAction",
                vec![text("ContentStatus")],
            ),
        ),
        run(path("PRCContentManager", &[]), "_tabFn", vec![]),
    ]);

    patch::function(&patch::join(&[
        send(text(select_msg)),
        if_then_else(already_on_status, swap_in_place, enter_status_scene),
    ]))
}

/// Emits replacement `r2.AvailableTab_mc_init` (Installed Content, active by default) and
/// `r2.DownloadingTab_mc_init` (Paragon Mods), plus the `FinishScene`/`RefreshStatusDetailsWindow` wrappers.
fn build_start_scene_patch(labels: ContentLabels<'_>) -> Vec<u8> {
    let available_tab_init = patch::function(&patch::join(&[
        set_member(this(), "OnButtonAction", build_tab_click_handler(false, labels)),
        run(this(), "SimulateButtonPush", vec![]),
        run(
            this(),
            "SetText",
            vec![path("Localization", &["Strings", "LOC_PRC_CONTENT_STATUS"])],
        ),
    ]));

    let paragon_tab_init = patch::function(&patch::join(&[
        set_member(this(), "OnButtonAction", build_tab_click_handler(true, labels)),
        run(this(), "SetText", vec![text(labels.paragon_tab)]),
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

/// Patches the console's `gp_prccontentmanager.gfx`: the store it was becomes the list of what is installed.
///
/// The store's list reads `EmbeddedContentManager.ContentList`, which the data tree answers with the add-ins or the
/// Paragon mods, whichever are shown, and `EmbeddedContentManager.PurchasePRC` turns the one chosen on or off
/// (`paragon_core::gui::panels::content`). Here the movie is given:
/// - `Y`, `LB` and `RB` for changing between `Installed Content` and `Paragon Mods`, where `Y` redeemed a code;
/// - the installed state in each row and in the details, where the price and `Purchased` were;
/// - the entry's own picture, where the store sent one;
/// - names for the list, the details' state and `A`.
///
/// Returns `movie` unchanged where it is patched already, and `None` where it is not that movie.
pub fn patch_console_content_manager(movie: &[u8], labels: ContentLabels<'_>) -> Option<Vec<u8>> {
    patch::exported_character(movie, "__Packages.PRCContentManager")?;
    patch::find_instance(movie, "BtnTopAction_mc")?;
    patch::find_instance(movie, "offerSubListHeader_mc")?;
    if as2::holds_name(movie, CONSOLE_PATCH_MARKER) {
        return Some(movie.to_vec());
    }
    patch::append_do_action(movie, &console_content_manager_script(labels))
}

fn console_content_manager_script(labels: ContentLabels<'_>) -> Vec<u8> {
    let screen = |members: &[&str]| path("PRCContentManager", members);
    let mods_shown = || screen(&["_paragonModsShown"]);
    // `EmbeddedContentManager.ContentList.<the entry's index>.<field>`, the entry given by its `UniqueId`.
    let entry_value = |id: Vec<u8>, field: &str| {
        let index = call(screen(&["OfferGroupList"]), "GetIndexOfUniqueId", vec![id]);
        let entry = add(text("EmbeddedContentManager.ContentList."), index);
        get_value(add(entry, text(format!(".{field}"))))
    };
    // The entry's state: `Enabled` or `Disabled`.
    let state = |id: Vec<u8>| {
        if_then_else(
            as2::equals(entry_value(id, "Status"), text("1")),
            talk(LOC_ENABLED_TLK),
            talk(LOC_DISABLED_TLK),
        )
    };

    // Names the list and `Y` by what is shown and what `Y` shows next.
    let name_lists = patch::function(&patch::join(&[
        run(
            screen(&["_paragonHeader"]),
            "SetText",
            vec![if_then_else(
                mods_shown(),
                text(labels.paragon_tab),
                talk(LOC_INSTALLED_CONTENT_TLK),
            )],
        ),
        run(
            screen(&["m_mcTopButton"]),
            "SetText",
            vec![if_then_else(
                mods_shown(),
                talk(LOC_INSTALLED_CONTENT_TLK),
                text(labels.paragon_tab),
            )],
        ),
    ]));
    let change_list = patch::function(&patch::join(&[
        set_member(screen(&[]), "_paragonModsShown", as2::not(mods_shown())),
        send(if_then_else(
            mods_shown(),
            text("PRCContentManager.SelectTab ParagonMods"),
            text("PRCContentManager.SelectTab Installed"),
        )),
        run(screen(&[]), "_paragonNameLists", vec![]),
        set_member(screen(&[]), "m_Selectables", as2::null()),
        set_member(screen(&[]), "m_nCurrentSelectable", int(0)),
        run(screen(&["s_ScrollingWindow"]), "SetScrollPercentage", vec![int(0)]),
        run(screen(&[]), "ContentListChanged", vec![]),
        run(screen(&[]), "UpdateButtons", vec![]),
    ]));

    // The clips' setup functions, which `StartScene` makes.
    let header_init = patch::function(&patch::join(&[
        set_member(screen(&[]), "_paragonHeader", this()),
        run(this(), "SetText", vec![talk(LOC_INSTALLED_CONTENT_TLK)]),
    ]));
    let top_button_init = patch::function(&patch::join(&[
        set_member(screen(&[]), "m_mcTopButton", this()),
        run(this(), "SetText", vec![text(labels.paragon_tab)]),
        run(this(), "SetButtonAction", vec![screen(&["_paragonChangeList"])]),
    ]));
    let bottom_button_init = patch::function(&patch::join(&[
        run(path("_root", &["_paragonBottomInit"]), "call", vec![this()]),
        run(this(), "SetText", vec![talk(LOC_SELECT_TLK)]),
    ]));
    let start_scene = patch::function(&patch::join(&[
        run(screen(&["_paragonStartScene"]), "call", vec![this()]),
        set_member(
            path("_root", &[]),
            "offerSubListHeader_mc_init",
            screen(&["_paragonHeaderInit"]),
        ),
        set_member(path("_root", &[]), "BtnTopAction_mc_init", screen(&["_paragonTopInit"])),
        set_member(
            path("_root", &[]),
            "_paragonBottomInit",
            path("_root", &["BtnBottomAction_mc_init"]),
        ),
        set_member(
            path("_root", &[]),
            "BtnBottomAction_mc_init",
            screen(&["_paragonBottomButtonInit"]),
        ),
    ]));
    // The journal reads the same lists, and expects the add-ins.
    let finish_scene = patch::function(&patch::join(&[
        send(text("PRCContentManager.SelectTab Installed")),
        run(screen(&[]), "_paragonFinishScene", vec![]),
    ]));

    // `RefreshOfferDetailsWindow(id)`: the state where the price was, and the entry's own picture or none.
    let details = |clips: &[&str]| path("PRCContentManager", &[&["OfferDetailsList"], clips].concat());
    let refresh_details = patch::function_with_params(
        &["id"],
        &patch::join(&[
            run(screen(&[]), "_paragonRefreshDetails", vec![param(0)]),
            run(details(&["PriceLabel_mc"]), "SetText", vec![talk(LOC_STATUS_TLK)]),
            run(details(&["Price_mc"]), "SetText", vec![state(param(0))]),
            if_then_else(
                entry_value(param(0), "Image"),
                run(
                    path("MovieUtils", &[]),
                    "LoadImageFixedSize",
                    vec![
                        details(&["StatusIcon_mc", "IconContainer_mc"]),
                        entry_value(param(0), "Image"),
                        int(CONSOLE_PICTURE_SIZE),
                        int(CONSOLE_PICTURE_SIZE),
                        as2::null(),
                    ],
                ),
                set_member(details(&["StatusIcon_mc"]), "_alpha", int(0)),
            ),
        ]),
    );

    // A row's text clip is set up by the function its row's `FinalizeInstance` makes; the state is written after it.
    let row_init = patch::function(&patch::join(&[
        run(
            member(member(this(), "_parent"), "_paragonRowInit"),
            "call",
            vec![this()],
        ),
        run(
            member(this(), "OfferInstalled_mc"),
            "SetText",
            vec![state(member(member(this(), "_parent"), "nUniqueId"))],
        ),
    ]));
    let finalize_row = patch::function(&patch::join(&[
        run(this(), "_paragonFinalize", vec![]),
        set_member(this(), "_paragonRowInit", member(this(), "OfferListContentUp_mc_init")),
        set_member(this(), "OfferListContentUp_mc_init", screen(&["_paragonStateRowInit"])),
    ]));
    let row = || path("OfferListEntry", &["prototype"]);

    // `DoAction(button, pressed, repeated)`: the shoulders change the list as `Y` does.
    let shoulder = |name: &str| {
        if_then(
            as2::equals(param(0), path("Gamepad", &[name])),
            run(screen(&[]), "_paragonChangeList", vec![]),
        )
    };
    let do_action = patch::function_with_params(
        &["button", "pressed", "repeated"],
        &patch::join(&[
            if_then(
                param(1),
                if_then(
                    as2::not(param(2)),
                    patch::join(&[shoulder("LeftShoulder"), shoulder("RightShoulder")]),
                ),
            ),
            run(screen(&[]), "_paragonDoAction", vec![param(0), param(1), param(2)]),
        ]),
    );

    let kept = |name: &str, own: &str, wrapper: Vec<u8>| {
        patch::join(&[
            set_member(screen(&[]), name, screen(&[own])),
            set_member(screen(&[]), own, wrapper),
        ])
    };
    if_then(
        as2::not(screen(&[CONSOLE_PATCH_MARKER])),
        patch::join(&[
            set_member(screen(&[]), CONSOLE_PATCH_MARKER, int(1)),
            set_member(screen(&[]), "_paragonModsShown", as2::boolean(false)),
            set_member(screen(&[]), "_paragonNameLists", name_lists),
            set_member(screen(&[]), "_paragonChangeList", change_list),
            set_member(screen(&[]), "_paragonHeaderInit", header_init),
            set_member(screen(&[]), "_paragonTopInit", top_button_init),
            set_member(screen(&[]), "_paragonBottomButtonInit", bottom_button_init),
            set_member(screen(&[]), "_paragonStateRowInit", row_init),
            // The store's own picture, by the offer's number: there is no store to send one.
            set_member(screen(&[]), "RefreshImage", patch::function(&[])),
            kept("_paragonStartScene", "StartScene", start_scene),
            kept("_paragonFinishScene", "FinishScene", finish_scene),
            kept("_paragonRefreshDetails", "RefreshOfferDetailsWindow", refresh_details),
            kept("_paragonDoAction", "DoAction", do_action),
            set_member(row(), "_paragonFinalize", member(row(), "FinalizeInstance")),
            set_member(row(), "FinalizeInstance", finalize_row),
        ]),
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
        assert!(patch_console_content_manager(b"not a swf", ContentLabels::default()).is_none());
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
                } else if let Some(offer) = msg.strip_prefix("EmbeddedContentManager.PurchasePRC ") {
                    let mut cm = self.cm.lock().unwrap();
                    let (index, enabled) = cm.console_choice(offer).expect("an entry of the list shown");
                    if cm.active_tab() == ContentTab::ParagonMods {
                        cm.set_paragon_mod_enabled(index, enabled);
                    } else {
                        cm.set_add_in_enabled(index, enabled);
                    }
                }
            }

            fn read(&self, path: &str) -> Option<String> {
                let parts: Vec<&str> = path.split('.').collect();
                let cm = self.cm.lock().unwrap();
                match parts.split_first()? {
                    (&"ContentManager", rest) => cm.get(rest),
                    (&"EmbeddedContentManager", rest) => cm.get_embedded(rest),
                    _ => None,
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
                        let val = self.read(args).unwrap_or_default();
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
                        if let Some(val) = self.read(path) {
                            return if name == "GetNumber" {
                                ExternalValue::Number(val.parse().unwrap_or(0.0))
                            } else {
                                ExternalValue::String(val)
                            };
                        }
                        if name == "GetNumber" {
                            ExternalValue::Number(0.0)
                        } else {
                            ExternalValue::String(String::new())
                        }
                    }
                    "GetBool" => {
                        let path = first_str().unwrap_or("");
                        let val = self
                            .read(path)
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
        let patched =
            patch_console_content_manager(&swf, ContentLabels::default()).expect("patch gp_prccontentmanager.gfx");
        assert_eq!(
            patch_console_content_manager(&patched, ContentLabels::default()).as_deref(),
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
            gui.invoke("_global.PRCContentManager._paragonHeader", "GetText", &[]),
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
