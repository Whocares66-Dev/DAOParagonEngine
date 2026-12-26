//! Native `optionsmenu.swf` patching for mod option sections and custom key bindings.
//!
//! Injects native Dragon Age gold section headings, checkboxes, stepped sliders, dropdowns, action buttons, and
//! `Key Bindings` rows directly into `optionsmenu`'s own sprites and ActionScript 2 setup code so mod settings match
//! the game's built-in controls pixel-for-pixel (tooltips, click sounds, scrollbars, and layout included).

mod console;

pub use console::patch_console_options;

use crate::patch::{self, Call, Instance, MemberSet, Op, Placement, Value};

const ROW_PITCH: i32 = 35;
const CONTROL_HEIGHT: i32 = 30;
const DROPDOWN_PITCH: i32 = 2 * ROW_PITCH;
/// Vertical origin offset so a native picker (`OptDifficulty_mc`) label aligns with the same gap below a checkbox or
/// heading as a native slider (`OptTextureQuality_mc`).
const DROPDOWN_DOWN: i32 = 9;
const SLIDER_PITCH: i32 = 41;
const DROPDOWN_HEIGHT: i32 = DROPDOWN_PITCH - (ROW_PITCH - CONTROL_HEIGHT);
const BUTTON_PITCH: i32 = 52;
const DEPTH_STEP: u16 = 6;
const SETUP_REGISTER: u8 = 2;

const HEADING_ROWS: usize = 2;
const BAR_HEIGHT: i32 = 48;
const BAR_DOWN: i32 = 6;
const TEXT_RIGHT: i32 = 24;
const TEXT_DOWN: i32 = 13;
const COLUMN_REACH: i32 = 45;

const FIRST_SETUP: &str = "OptAutoPause_mc_init";
const ONLINE_TAB_SETUP: &str = "OnlineTab_mc_init";
const LOGIN_WIDGET_CONTAINER: &str = "LoginWidgetContainer_mc";
const DEBUG_TAB_SETUP: &str = "Debug_mc_init";
const PARAGON_FRAME_LABEL: &str = "Online";
const PARAGON_TAB_LABEL: &str = "Paragon";
/// Aligned `OptionTabsGroup_mc` horizontal origin and scale: vanilla places it at `x = 39` (dark tab span `41..989`)
/// over a `32..985` Options panel, leaving a 9 px flat gap on the left of `Game` and a 4 px overhang on the right of
/// `Paragon`. Placing it at `x = 30` with `_xscale = 953 / 948 * 100` makes both ends sit flush (`32..985`) while
/// keeping every tab seam intact.
const ALIGNED_TAB_STRIP_X: i32 = 30;
const ALIGNED_TAB_STRIP_XSCALE: f32 = 100.5274;
const CHECKBOX_EXPORT: &str = "checkbox_mc";
const HEADING_TEXT: &str = "txt_Game";
const SLIDER_INSTANCE: &str = "OptTextureQuality_mc";
const PICKER_INSTANCE: &str = "OptDifficulty_mc";
const BUTTON_INSTANCE: &str = "RestoreDefaults_mc";
const SET_MESSAGE: &str = "ClientOptions.SetClientOptionMessage ";

/// Vanilla Online tab control instance names stripped when replacing the Online tab with Paragon.
const VANILLA_ONLINE_CONTROLS: &[&str] = &[
    "OptSendTelemetry_mc",
    "OptEnableOnlineTelemetry_mc",
    "OptAutoDLOldEntitlements_mc",
    "OptAutoScreenshot_mc",
    "OptAutoScreenshots_mc",
    "OptAutoScreenshotNotification_mc",
    "OptAutoScreenshotsNotification_mc",
    "OptUploadScreen_mc",
    "OptAutoUploadScreenshot_mc",
    "OptAutoUploadProfile_mc",
    "OptEnableOnlineFeatures_mc",
    "OptAutoDownloadOffers_mc",
];

/// Preferred column for an options section (`None` lets the layout choose the first column that fits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Left,
    Right,
}

/// Which tab of `optionsmenu` a section appears on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Game,
    Video,
    Paragon,
}

/// A native checkbox row in `optionsmenu`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toggle {
    pub option: String,
    pub label: String,
    pub tooltip: String,
}

/// A native stepped slider or dropdown choice in `optionsmenu`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub option: String,
    pub label: String,
    pub tooltip: String,
    pub values: Vec<String>,
    pub dropdown: bool,
}

/// A native action button in `optionsmenu` (styled like Restore Defaults).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub option: String,
    pub label: String,
    pub tooltip: String,
}

/// A titled section of mod controls placed on a tab of `optionsmenu`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    pub title: String,
    pub tab: Tab,
    pub column: Option<Column>,
    pub toggles: Vec<Toggle>,
    pub choices: Vec<Choice>,
    pub buttons: Vec<Button>,
}

/// A group of custom key-binding rows appended to the Controls tab's scrollable `Key Bindings` list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeySection {
    pub title: String,
    pub actions: Vec<String>,
}

/// One free row slot inside an options tab column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub x: i32,
    pub y: i32,
    pub column: usize,
}

#[derive(Clone, Copy)]
struct ColumnLayout {
    last: &'static str,
    last_row: i32,
    bar_left: i32,
    slider_right: i32,
    dropdown_right: i32,
}

const GAME_TAB: [ColumnLayout; 2] = [
    ColumnLayout {
        last: "OptLootShimmer_mc",
        last_row: 438,
        bar_left: 15,
        slider_right: 40,
        dropdown_right: 4,
    },
    ColumnLayout {
        last: "OptShowTutorials_mc",
        last_row: 403,
        bar_left: 37,
        slider_right: 40,
        dropdown_right: 4,
    },
];

const VIDEO_TAB: [ColumnLayout; 2] = [
    ColumnLayout {
        last: "OptFBFX_mc",
        last_row: 0,
        bar_left: 15,
        slider_right: 41,
        dropdown_right: 6,
    },
    ColumnLayout {
        last: "",
        last_row: 448,
        bar_left: 38,
        slider_right: 37,
        dropdown_right: 4,
    },
];

const PARAGON_TAB: [ColumnLayout; 2] = [
    ColumnLayout {
        last: "",
        last_row: 420,
        bar_left: 15,
        slider_right: 40,
        dropdown_right: 4,
    },
    ColumnLayout {
        last: "",
        last_row: 420,
        bar_left: 37,
        slider_right: 40,
        dropdown_right: 4,
    },
];

/// Paragon tab column origins relative to the two Online frame column sprites at `(87, 222)` and `(538, 222)`:
/// places heading bars at `(70, 131)` and `(524, 131)` and controls at `x = 85` / `561`, matching Game and Video tabs.
const PARAGON_LEFT_X: i32 = -2;
const PARAGON_RIGHT_X: i32 = 23;
const PARAGON_TOP: i32 = -97;
const PARAGON_COLUMN_MIN_Y: i32 = 200;

const VIDEO_RIGHT_X: i32 = 35;
const VIDEO_RIGHT_TOP: i32 = -30;
const VIDEO_LEFT_X: i32 = 82;
const VIDEO_LEFT_Y: i32 = 205;
const BAR_UNDER: i32 = ROW_PITCH + 1;
const DETAIL_TEXT: &str = "txt_Detail";

#[derive(Clone, Copy)]
struct Moved {
    name: &'static str,
    x: i32,
    y: i32,
}

const VIDEO_SCREEN: [Moved; 4] = [
    Moved {
        name: "OptResolution_mc",
        x: 9,
        y: -5,
    },
    Moved {
        name: "OptFullscreen_mc",
        x: 3,
        y: 58,
    },
    Moved {
        name: "OptGamma_mc",
        x: 44,
        y: 91,
    },
    Moved {
        name: "OptVSync_mc",
        x: 3,
        y: 184,
    },
];

const VIDEO_DETAIL: [Moved; 4] = [
    Moved {
        name: "OptGraphicsDetail_mc",
        x: 44,
        y: 280,
    },
    Moved {
        name: "OptAntialiasing_mc",
        x: 44,
        y: 321,
    },
    Moved {
        name: "OptTextureQuality_mc",
        x: 44,
        y: 362,
    },
    Moved {
        name: "OptFBFX_mc",
        x: 3,
        y: 398,
    },
];

fn layout_of(tab: Tab) -> &'static [ColumnLayout; 2] {
    match tab {
        Tab::Game => &GAME_TAB,
        Tab::Video => &VIDEO_TAB,
        Tab::Paragon => &PARAGON_TAB,
    }
}

/// Instance name for a mod or client option control placed in `optionsmenu`.
/// Dots (e.g. `Movies.DisableIntroMovies`) are replaced with underscores so the clip name is a valid ActionScript
/// identifier.
pub fn control_instance(option: &str) -> String {
    format!("Opt{}_mc", option.replace('.', "_"))
}

/// Instance name for a section heading text clip.
pub fn heading_instance(slot: Slot, tab: Tab) -> String {
    let prefix = match tab {
        Tab::Game => "DAOLibSectionAt",
        Tab::Video => "DAOLibVideoSectionAt",
        Tab::Paragon => "DAOLibParagonSectionAt",
    };
    format!("{prefix}{}x{}_mc", slot.x, slot.y)
}

// Fit the optional eighth slider above Restore Defaults on the full RT tab.
fn compact_graphics(section: &Section) -> bool {
    section.tab == Tab::Paragon && section.toggles.iter().any(|t| t.option == "DisableBakedLighting")
}

// Measure and place controls with the same spacing. On the full RT panel
// Lens Flare takes one extra checkbox, so reclaim its height below the title.
fn heading_pitch(section: &Section) -> i32 {
    let normal = HEADING_ROWS as i32 * ROW_PITCH;
    if compact_graphics(section) && section.toggles.len() >= 7 {
        normal - CONTROL_HEIGHT
    } else {
        normal
    }
}

fn toggle_pitch(section: &Section) -> i32 {
    if compact_graphics(section) {
        CONTROL_HEIGHT
    } else {
        ROW_PITCH
    }
}

fn slider_pitch(section: &Section) -> i32 {
    if compact_graphics(section) {
        return if section.choices.len() >= 8 || section.toggles.len() >= 7 {
            CONTROL_HEIGHT
        } else {
            ROW_PITCH
        };
    }
    if section.tab == Tab::Paragon
        && section.choices.len() >= 7
        && section.choices.iter().any(|c| c.option == "RayTracedGi")
    {
        36
    } else {
        SLIDER_PITCH
    }
}

/// Number of vertical grid rows a section occupies.
pub fn rows_of(section: &Section) -> usize {
    let mut under = section.buttons.len() as i32 * BUTTON_PITCH;
    for choice in &section.choices {
        under += if choice.dropdown {
            DROPDOWN_PITCH
        } else {
            slider_pitch(section)
        };
    }
    let height = heading_pitch(section) + section.toggles.len() as i32 * toggle_pitch(section) + under;
    ((height + ROW_PITCH - 1) / ROW_PITCH) as usize
}

/// Replaces the dead vanilla `Online` tab in `optionsmenu` with a clean two-column `Paragon` tab:
/// renames the tab button label to `"Paragon"`, strips the vanilla Online headings, controls, and dead
/// `"Logged Out"` login widget, and aligns `OptionTabsGroup_mc` flush with both edges of the Options panel.
///
/// Idempotent: calling this on an already-prepared movie returns a copy unchanged.
pub fn prepare_paragon_tab(movie: &[u8]) -> Option<Vec<u8>> {
    let placements = patch::frame_placements(movie, PARAGON_FRAME_LABEL);
    let headings: Vec<u16> = placements
        .iter()
        .filter(|p| p.y < PARAGON_COLUMN_MIN_Y)
        .map(|p| p.character)
        .collect();
    let columns: Vec<u16> = placements
        .iter()
        .filter(|p| p.y >= PARAGON_COLUMN_MIN_Y)
        .map(|p| p.character)
        .collect();
    if columns.len() < 2 {
        return None;
    }

    let has_vanilla_headings = headings.iter().any(|&s| !patch::instances_of(movie, s).is_empty());
    let has_vanilla_controls = columns.iter().any(|&s| {
        patch::instances_of(movie, s)
            .iter()
            .any(|inst| VANILLA_ONLINE_CONTROLS.contains(&inst.name.as_str()))
    });

    let mut out = movie.to_vec();
    if has_vanilla_headings || has_vanilla_controls {
        for sprite in headings.into_iter().chain(columns) {
            for inst in patch::instances_of(&out, sprite) {
                out = patch::remove_placed(&out, sprite, inst.depth)?;
            }
        }
        out = patch::insert_before(
            &out,
            &MemberSet {
                reg: SETUP_REGISTER,
                member: DEBUG_TAB_SETUP.to_owned(),
            },
            &paragon_tab_button_setup(),
        )?;
    }

    // Remove the dead bottom-left "Logged Out" login bar (no BioWare online service exists).
    if let Some(stripped) = patch::remove_timeline_instance(&out, LOGIN_WIDGET_CONTAINER) {
        out = stripped;
    }

    Some(out)
}

/// Free vertical slots available on `tab` of `movie`.
pub fn free_slots(movie: &[u8], tab: Tab) -> Option<Vec<Slot>> {
    let laid = match tab {
        Tab::Video => Some(layout_video(movie)?),
        Tab::Paragon => Some(prepare_paragon_tab(movie)?),
        Tab::Game => None,
    };
    let bytes = laid.as_deref().unwrap_or(movie);
    let columns = columns_of(bytes, tab)?;
    let symbols = symbols_of(bytes);
    let mut slots = Vec::new();
    for (col_idx, last) in columns.iter().enumerate() {
        let placed = patch::instances_of(bytes, last.sprite);
        let mut y = last.y + ROW_PITCH;
        while y <= layout_of(tab)[col_idx].last_row {
            if !taken(&placed, &symbols, last.x, y) {
                slots.push(Slot {
                    x: last.x,
                    y,
                    column: col_idx,
                });
            }
            y += ROW_PITCH;
        }
    }
    Some(slots)
}

/// Patches `optionsmenu` (`FWS` or `GFX` uncompressed bytes) with `sections`, returning `(patched_bytes, placed_flags)`.
pub fn add_sections(movie: &[u8], sections: &[Section]) -> Option<(Vec<u8>, Vec<bool>)> {
    let mut shown = vec![false; sections.len()];
    let symbols = symbols_of(movie);
    symbols.heading?;

    let mut working = movie.to_vec();
    if sections.iter().any(|s| s.tab == Tab::Video)
        && let Some(laid) = layout_video(&working)
    {
        working = laid;
    }
    if sections.iter().any(|s| s.tab == Tab::Paragon)
        && let Some(prepared) = prepare_paragon_tab(&working)
    {
        working = prepared;
    }

    let mut additions = Additions::default();
    for tab in [Tab::Game, Tab::Video, Tab::Paragon] {
        place_tab(&working, tab, sections, &symbols, &mut additions, &mut shown);
    }
    if additions.clips.is_empty() {
        return None;
    }

    let mut patched = working;
    for clip in &mut additions.clips {
        give_depths(&mut clip.placements, clip.deepest, symbols.picker);
        patched = patch::place_in_sprite(&patched, clip.sprite, &clip.placements)?;
    }
    patched = patch::insert_before(
        &patched,
        &MemberSet {
            reg: SETUP_REGISTER,
            member: FIRST_SETUP.to_owned(),
        },
        &additions.setups,
    )?;
    Some((patched, shown))
}

/// Injects a single native stepped slider or dropdown directly beneath `OptVSync_mc` on the Video tab's
/// `Screen` column (preserving the vanilla two-column Video layout).
///
/// If a mod has already compacted `Detail` into the left column (`layout_video`), falls back to the first
/// open slot in the Video tab's right column so nothing overlaps. Idempotent if the control already exists.
pub fn add_video_screen_choice(movie: &[u8], choice: &Choice) -> Option<Vec<u8>> {
    let instance_name = control_instance(&choice.option);
    if patch::find_instance(movie, &instance_name).is_some() {
        return Some(movie.to_vec());
    }
    let symbols = symbols_of(movie);
    let symbol = if choice.dropdown {
        symbols.picker?
    } else {
        symbols.slider?
    };
    let vsync = patch::find_instance(movie, VIDEO_SCREEN[3].name)?;
    let fbfx = patch::find_instance(movie, VIDEO_DETAIL[3].name)?;

    let (sprite, deepest, x, y) = if fbfx.sprite == vsync.sprite {
        let columns = video_columns(movie)?;
        let slots = free_slots(movie, Tab::Video)?;
        let first = first_run_in(&slots, 2, Some(1))?;
        let slot = slots[first];
        let layout = VIDEO_TAB[1];
        let right = if choice.dropdown {
            layout.dropdown_right
        } else {
            layout.slider_right
        };
        let down = if choice.dropdown { DROPDOWN_DOWN } else { 0 };
        (columns[1].sprite, columns[1].deepest, slot.x + right, slot.y + down)
    } else {
        let layout = VIDEO_TAB[0];
        let right = if choice.dropdown {
            layout.dropdown_right
        } else {
            layout.slider_right
        };
        let down = if choice.dropdown { DROPDOWN_DOWN } else { 0 };
        (vsync.sprite, vsync.deepest, vsync.x + right, vsync.y + ROW_PITCH + down)
    };

    let slider_depth = deepest.wrapping_add(DEPTH_STEP);
    let mut placements = vec![Placement {
        name: instance_name,
        character: symbol,
        depth: slider_depth,
        x,
        y,
    }];
    // Keep `OptResolution_mc` above our newly added control so its dropdown popup never renders behind FPS Limit.
    let mut working = movie.to_vec();
    if let Some(res) = patch::find_instance(&working, VIDEO_SCREEN[0].name)
        && res.sprite == sprite
        && res.depth < slider_depth
    {
        working = patch::remove_placed(&working, res.sprite, res.depth)?;
        placements.push(Placement {
            name: res.name,
            character: res.character,
            depth: slider_depth.wrapping_add(DEPTH_STEP),
            x: res.x,
            y: res.y,
        });
    }
    let setup = if choice.dropdown {
        dropdown_setup(choice)
    } else {
        slider_setup(choice, false)
    };
    let patched = patch::place_in_sprite(&working, sprite, &placements)?;
    patch::insert_before(
        &patched,
        &MemberSet {
            reg: SETUP_REGISTER,
            member: FIRST_SETUP.to_owned(),
        },
        &setup,
    )
}

/// Patches `optionsmenu` (`FWS` or `GFX` uncompressed bytes) to list `sections` in the Controls tab's `Key Bindings`.
pub fn list_keys(movie: &[u8], sections: &[KeySection]) -> Option<Vec<u8>> {
    let mut current = movie.to_vec();
    let mut fresh = Vec::new();
    let mut changed = false;

    for section in sections {
        let rows: Vec<Call> = section
            .actions
            .iter()
            .map(|action| Call::new("AddKeyBinding", action.clone()))
            .collect();
        if rows.is_empty() {
            continue;
        }
        if let Some(under) = patch::insert_after(
            &current,
            &Call::new("AddHeader", section.title.clone()),
            &patch::statements(&rows),
        ) {
            current = under;
            changed = true;
            continue;
        }
        fresh.push(Call::new("AddHeader", section.title.clone()));
        fresh.extend(rows);
    }

    if !fresh.is_empty() {
        current = patch::insert_after(
            &current,
            &Call::new("AddKeyBinding", "HideMainInterface"),
            &patch::statements(&fresh),
        )?;
        changed = true;
    }

    changed.then_some(current)
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Heading {
    bar: u16,
    text: u16,
}

struct Symbols {
    heading: Option<Heading>,
    slider: Option<u16>,
    picker: Option<u16>,
    button: Option<u16>,
}

fn find_heading(movie: &[u8]) -> Option<Heading> {
    let text = patch::exported_character(movie, HEADING_TEXT)?;
    let clip = patch::sprite_placing(movie, text)?;
    for instance in patch::instances_of(movie, clip) {
        if instance.character != text {
            return Some(Heading {
                bar: instance.character,
                text,
            });
        }
    }
    None
}

fn symbol_of(movie: &[u8], instance: &str) -> Option<u16> {
    patch::find_instance(movie, instance).map(|i| i.character)
}

fn symbols_of(movie: &[u8]) -> Symbols {
    Symbols {
        heading: find_heading(movie),
        slider: symbol_of(movie, SLIDER_INSTANCE),
        picker: symbol_of(movie, PICKER_INSTANCE),
        button: symbol_of(movie, BUTTON_INSTANCE),
    }
}

fn toggle_setup(toggle: &Toggle) -> Vec<u8> {
    patch::join(&[
        patch::push(&[
            Value::Register(SETUP_REGISTER),
            Value::text(format!("{}_init", control_instance(&toggle.option))),
            Value::text(toggle.tooltip.clone()),
            Value::text(toggle.label.clone()),
            Value::text(toggle.option.clone()),
            Value::Integer(3),
            Value::text("OptionsUtils"),
        ]),
        patch::do_op(Op::GetVariable),
        patch::push(&[Value::text("MakeOptionToggleInit")]),
        patch::do_op(Op::CallMethod),
        patch::do_op(Op::SetMember),
    ])
}

fn values_array(choice: &Choice) -> Vec<u8> {
    let mut values: Vec<Value> = choice.values.iter().rev().cloned().map(Value::Text).collect();
    values.push(Value::Integer(choice.values.len() as i32));
    patch::join(&[patch::push(&values), patch::do_op(Op::InitArray)])
}

fn slider_setup(choice: &Choice, has_ray_toggle: bool) -> Vec<u8> {
    // MakeSliderPickerInit accepts a controlling client option and its required state.
    // The native observer handles dimming and disables the thumb and arrow buttons.
    let tied = has_ray_toggle
        && matches!(
            choice.option.as_str(),
            "EnhancedAo" | "RayTracedAoQuality" | "RayTracedGi" | "RayDenoiser"
        );
    patch::join(&[
        patch::push(&[
            Value::Register(SETUP_REGISTER),
            Value::text(format!("{}_init", control_instance(&choice.option))),
        ]),
        if tied {
            patch::push(&[Value::Bool(choice.option != "EnhancedAo"), Value::text("RayTracedAo")])
        } else {
            Vec::new()
        },
        values_array(choice),
        patch::push(&[
            Value::text(choice.tooltip.clone()),
            Value::text(choice.label.clone()),
            Value::text(choice.option.clone()),
            Value::Integer(if tied { 6 } else { 4 }),
            Value::text("OptionsUtils"),
        ]),
        patch::do_op(Op::GetVariable),
        patch::push(&[Value::text("MakeSliderPickerInit")]),
        patch::do_op(Op::CallMethod),
        patch::do_op(Op::SetMember),
    ])
}

fn dropdown_setup(choice: &Choice) -> Vec<u8> {
    patch::join(&[
        patch::push(&[
            Value::Register(SETUP_REGISTER),
            Value::text(format!("{}_init", control_instance(&choice.option))),
            Value::text("OptionsMenu"),
        ]),
        patch::do_op(Op::GetVariable),
        patch::push(&[Value::text("PickEntryCallBack")]),
        patch::do_op(Op::GetMember),
        patch::push(&[Value::Null]),
        values_array(choice),
        patch::push(&[
            Value::text(choice.tooltip.clone()),
            Value::text(choice.label.clone()),
            Value::text(choice.option.clone()),
            Value::Integer(6),
            Value::text("OptionsUtils"),
        ]),
        patch::do_op(Op::GetVariable),
        patch::push(&[Value::text("MakePickerInit")]),
        patch::do_op(Op::CallMethod),
        patch::do_op(Op::SetMember),
    ])
}

fn paragon_tab_button_setup() -> Vec<u8> {
    let set_label = patch::join(&[
        patch::push(&[
            Value::text(PARAGON_TAB_LABEL),
            Value::Integer(1),
            Value::Register(1),
            Value::text("SetText"),
        ]),
        patch::do_op(Op::CallMethod),
        patch::do_op(Op::Pop),
    ]);
    let init_tab = patch::join(&[
        patch::push(&[
            Value::Register(1),
            Value::text("m_nSoundType"),
            Value::text("SoundEvents"),
        ]),
        patch::do_op(Op::GetVariable),
        patch::push(&[Value::text("ST_OPTIONS_STICKYBUTTON_CLICK")]),
        patch::do_op(Op::GetMember),
        patch::do_op(Op::SetMember),
        patch::push(&[
            Value::Register(1),
            Value::text("OnButtonAction"),
            Value::text(PARAGON_FRAME_LABEL),
            Value::Integer(1),
            Value::text("OptionsMenu"),
        ]),
        patch::do_op(Op::GetVariable),
        patch::push(&[Value::text("OptionTabAction")]),
        patch::do_op(Op::CallMethod),
        patch::do_op(Op::SetMember),
        patch::push(&[Value::Register(1), Value::text("ButtonText_MC_init")]),
        patch::function(&set_label),
        patch::do_op(Op::SetMember),
        // Align `OptionTabsGroup_mc` (`this._parent`) flush with both edges of the Options panel.
        patch::push(&[Value::Register(1), Value::text("_parent")]),
        patch::do_op(Op::GetMember),
        patch::push(&[Value::text("_x"), Value::Integer(ALIGNED_TAB_STRIP_X)]),
        patch::do_op(Op::SetMember),
        patch::push(&[Value::Register(1), Value::text("_parent")]),
        patch::do_op(Op::GetMember),
        patch::push(&[Value::text("_xscale"), Value::Float(ALIGNED_TAB_STRIP_XSCALE)]),
        patch::do_op(Op::SetMember),
    ]);
    patch::join(&[
        patch::push(&[Value::Register(SETUP_REGISTER), Value::text(ONLINE_TAB_SETUP)]),
        patch::function(&init_tab),
        patch::do_op(Op::SetMember),
    ])
}

fn heading_setup(instance: &str, title: &str) -> Vec<u8> {
    let set_text = patch::join(&[
        patch::push(&[
            Value::text(title),
            Value::Integer(1),
            Value::Register(1),
            Value::text("SetText"),
        ]),
        patch::do_op(Op::CallMethod),
        patch::do_op(Op::Pop),
    ]);
    patch::join(&[
        patch::push(&[Value::Register(SETUP_REGISTER), Value::text(format!("{instance}_init"))]),
        patch::function(&set_text),
        patch::do_op(Op::SetMember),
    ])
}

fn button_setup(button: &Button) -> Vec<u8> {
    let message = format!("{SET_MESSAGE}{} 1", button.option);
    let click = patch::join(&[
        patch::push(&[Value::text(message), Value::Integer(1), Value::text("ExternalCommands")]),
        patch::do_op(Op::GetVariable),
        patch::push(&[Value::text("SendMessage")]),
        patch::do_op(Op::CallMethod),
        patch::do_op(Op::Pop),
    ]);
    let body = patch::join(&[
        patch::push(&[
            Value::Register(1),
            Value::text("m_nSoundType"),
            Value::text("SoundEvents"),
        ]),
        patch::do_op(Op::GetVariable),
        patch::push(&[Value::text("ST_OPTIONS_BUTTON_CLICK")]),
        patch::do_op(Op::GetMember),
        patch::do_op(Op::SetMember),
        patch::push(&[
            Value::text(button.label.clone()),
            Value::Integer(1),
            Value::Register(1),
            Value::text("SetText"),
        ]),
        patch::do_op(Op::CallMethod),
        patch::do_op(Op::Pop),
        patch::function(&click),
        patch::push(&[Value::Integer(1), Value::Register(1), Value::text("SetButtonAction")]),
        patch::do_op(Op::CallMethod),
        patch::do_op(Op::Pop),
        patch::push(&[
            Value::text(button.tooltip.clone()),
            Value::Register(1),
            Value::Integer(2),
            Value::text("OptionsUtils"),
        ]),
        patch::do_op(Op::GetVariable),
        patch::push(&[Value::text("AddTooltip")]),
        patch::do_op(Op::CallMethod),
        patch::do_op(Op::Pop),
    ]);
    patch::join(&[
        patch::push(&[
            Value::Register(SETUP_REGISTER),
            Value::text(format!("{}_init", control_instance(&button.option))),
        ]),
        patch::function(&body),
        patch::do_op(Op::SetMember),
    ])
}

#[derive(Default)]
struct VideoMoves {
    placements: Vec<Placement>,
    taken: Vec<(u16, u16)>,
    used: Vec<u16>,
}

fn layout_video(movie: &[u8]) -> Option<Vec<u8>> {
    let gamma_target = VIDEO_SCREEN[2];
    let vsync_target = VIDEO_SCREEN[3];
    let vsync = patch::find_instance(movie, vsync_target.name)?;
    let gamma = patch::find_instance(movie, gamma_target.name)?;
    let fbfx = patch::find_instance(movie, VIDEO_DETAIL[3].name)?;
    let text = patch::exported_character(movie, DETAIL_TEXT)?;
    let bar = patch::sprite_placing(movie, text)?;
    if fbfx.sprite == vsync.sprite {
        return Some(movie.to_vec());
    }
    let mut moves = VideoMoves::default();
    let gamma_up = gamma.y - gamma_target.y;
    for one in patch::instances_of(movie, vsync.sprite) {
        moves.used.push(one.depth);
        let to = VIDEO_SCREEN.iter().find(|m| m.name == one.name);
        let picture = one.name.is_empty() && one.x == 0 && one.y == 0;
        if let Some(to) = to {
            moves.placements.push(Placement {
                name: one.name,
                character: one.character,
                depth: one.depth,
                x: to.x,
                y: to.y,
            });
            moves.taken.push((one.sprite, one.depth));
        } else if picture {
            moves.placements.push(Placement {
                name: one.name,
                character: one.character,
                depth: one.depth,
                x: one.x,
                y: one.y - gamma_up,
            });
            moves.taken.push((one.sprite, one.depth));
        }
    }
    let mut depth = 1u16;
    for one in patch::instances_of(movie, fbfx.sprite) {
        let Some(to) = VIDEO_DETAIL.iter().find(|m| m.name == one.name) else {
            continue;
        };
        while moves.used.contains(&depth) {
            depth += 1;
        }
        moves.used.push(depth);
        moves.taken.push((one.sprite, one.depth));
        moves.placements.push(Placement {
            name: one.name,
            character: one.character,
            depth,
            x: to.x,
            y: to.y,
        });
    }
    let named = moves.placements.iter().filter(|p| !p.name.is_empty()).count();
    if named != VIDEO_SCREEN.len() + VIDEO_DETAIL.len() {
        return None;
    }
    let mut out = movie.to_vec();
    for (clip, at) in moves.taken {
        out = patch::remove_placed(&out, clip, at)?;
    }
    out = patch::place_in_sprite(&out, vsync.sprite, &moves.placements)?;
    patch::move_on_timeline(
        &out,
        bar,
        VIDEO_LEFT_X + vsync_target.x - VIDEO_TAB[0].bar_left,
        VIDEO_LEFT_Y + vsync_target.y + BAR_UNDER,
    )
}

fn video_columns(movie: &[u8]) -> Option<[Instance; 2]> {
    let left = patch::find_instance(movie, VIDEO_TAB[0].last)?;
    let vsync = patch::find_instance(movie, VIDEO_SCREEN[3].name)?;
    if left.sprite != vsync.sprite {
        return None;
    }
    let tab = patch::sprite_placing(movie, left.sprite)?;
    for clip in patch::instances_of(movie, tab) {
        if clip.character == left.sprite {
            continue;
        }
        let mut right = left.clone();
        right.name.clear();
        right.sprite = clip.character;
        right.x = VIDEO_RIGHT_X;
        right.y = VIDEO_RIGHT_TOP - ROW_PITCH;
        right.deepest = patch::instances_of(movie, right.sprite).last().map_or(0, |i| i.deepest);
        return Some([left, right]);
    }
    None
}

fn paragon_columns(movie: &[u8]) -> Option<[Instance; 2]> {
    let checkbox = patch::exported_character(movie, CHECKBOX_EXPORT)?;
    let mut containers: Vec<Instance> = patch::frame_placements(movie, PARAGON_FRAME_LABEL)
        .into_iter()
        .filter(|p| p.y >= PARAGON_COLUMN_MIN_Y)
        .collect();
    containers.sort_by_key(|p| p.x);
    if containers.len() < 2 {
        return None;
    }
    let make = |sprite: u16, x: i32| Instance {
        name: String::new(),
        sprite,
        character: checkbox,
        depth: 0,
        deepest: patch::instances_of(movie, sprite).last().map_or(0, |i| i.deepest),
        x,
        y: PARAGON_TOP - ROW_PITCH,
    };
    Some([
        make(containers[0].character, PARAGON_LEFT_X),
        make(containers[1].character, PARAGON_RIGHT_X),
    ])
}

fn columns_of(movie: &[u8], tab: Tab) -> Option<[Instance; 2]> {
    match tab {
        Tab::Video => video_columns(movie),
        Tab::Paragon => paragon_columns(movie),
        Tab::Game => {
            let layout = layout_of(tab);
            let left = patch::find_instance(movie, layout[0].last)?;
            let right = patch::find_instance(movie, layout[1].last)?;
            Some([left, right])
        }
    }
}

fn taken(placed: &[Instance], symbols: &Symbols, x: i32, y: i32) -> bool {
    placed.iter().any(|instance| {
        let height = if symbols.heading.is_some_and(|h| instance.character == h.bar) {
            BAR_HEIGHT
        } else if symbols.slider == Some(instance.character) {
            SLIDER_PITCH
        } else if symbols.picker == Some(instance.character) {
            DROPDOWN_HEIGHT
        } else if symbols.button == Some(instance.character) {
            BUTTON_PITCH
        } else {
            CONTROL_HEIGHT
        };
        instance.x >= x - COLUMN_REACH
            && instance.x <= x + COLUMN_REACH
            && instance.y < y + ROW_PITCH
            && instance.y + height > y
    })
}

fn first_run_in(slots: &[Slot], rows: usize, column: Option<usize>) -> Option<usize> {
    if rows == 0 || slots.len() < rows {
        return None;
    }
    for i in 0..=slots.len() - rows {
        if let Some(wanted) = column
            && slots[i].column != wanted
        {
            continue;
        }
        let together = (1..rows).all(|j| {
            let above = slots[i + j - 1];
            let below = slots[i + j];
            below.column == above.column && below.y == above.y + ROW_PITCH
        });
        if together {
            return Some(i);
        }
    }
    None
}

fn first_run(slots: &[Slot], rows: usize, column: Option<Column>) -> Option<usize> {
    let wanted = column.map(|c| match c {
        Column::Left => 0,
        Column::Right => 1,
    });
    first_run_in(slots, rows, wanted).or_else(|| first_run_in(slots, rows, None))
}

fn give_depths(placements: &mut [Placement], mut deepest: u16, picker: Option<u16>) {
    let mut non_pickers = Vec::new();
    let mut pickers = Vec::new();
    for p in placements.iter().cloned() {
        if picker == Some(p.character) {
            pickers.push(p);
        } else {
            non_pickers.push(p);
        }
    }
    pickers.reverse();
    for (idx, p) in non_pickers.into_iter().chain(pickers).enumerate() {
        deepest = deepest.wrapping_add(DEPTH_STEP);
        placements[idx] = Placement { depth: deepest, ..p };
    }
}

struct ClipPlacements {
    sprite: u16,
    deepest: u16,
    placements: Vec<Placement>,
}

#[derive(Default)]
struct Additions {
    clips: Vec<ClipPlacements>,
    setups: Vec<u8>,
}

impl Additions {
    fn in_column(&mut self, column: &Instance) -> &mut Vec<Placement> {
        if let Some(pos) = self.clips.iter().position(|c| c.sprite == column.sprite) {
            return &mut self.clips[pos].placements;
        }
        self.clips.push(ClipPlacements {
            sprite: column.sprite,
            deepest: column.deepest,
            placements: Vec::new(),
        });
        &mut self.clips.last_mut().expect("just pushed").placements
    }

    fn push_setup(&mut self, code: &[u8]) {
        self.setups.extend_from_slice(code);
    }
}

fn place_section(
    section: &Section,
    rows: &[Slot],
    columns: &[Instance; 2],
    symbols: &Symbols,
    additions: &mut Additions,
) {
    let Some(game_heading) = symbols.heading else {
        return;
    };
    let top = rows[0];
    let side = top.column;
    let layout = layout_of(section.tab)[side];
    let bar_x = top.x - layout.bar_left;
    let bar_y = top.y + BAR_DOWN;
    let heading = heading_instance(top, section.tab);

    {
        let placements = additions.in_column(&columns[side]);
        placements.push(Placement {
            name: String::new(),
            character: game_heading.bar,
            depth: 0,
            x: bar_x,
            y: bar_y,
        });
        placements.push(Placement {
            name: heading.clone(),
            character: game_heading.text,
            depth: 0,
            x: bar_x + TEXT_RIGHT,
            y: bar_y + TEXT_DOWN,
        });
        let mut y = top.y + heading_pitch(section);
        for toggle in &section.toggles {
            placements.push(Placement {
                name: control_instance(&toggle.option),
                character: columns[side].character,
                depth: 0,
                x: top.x,
                y,
            });
            y += toggle_pitch(section);
        }
        for choice in &section.choices {
            let right = if choice.dropdown {
                layout.dropdown_right
            } else {
                layout.slider_right
            };
            let symbol = if choice.dropdown {
                symbols.picker.unwrap_or(0)
            } else {
                symbols.slider.unwrap_or(0)
            };
            let down = if choice.dropdown { DROPDOWN_DOWN } else { 0 };
            placements.push(Placement {
                name: control_instance(&choice.option),
                character: symbol,
                depth: 0,
                x: top.x + right,
                y: y + down,
            });
            y += if choice.dropdown {
                DROPDOWN_PITCH
            } else {
                slider_pitch(section)
            };
        }
        for button in &section.buttons {
            placements.push(Placement {
                name: control_instance(&button.option),
                character: symbols.button.unwrap_or(0),
                depth: 0,
                x: top.x,
                y,
            });
            y += BUTTON_PITCH;
        }
    }

    additions.push_setup(&heading_setup(&heading, &section.title));
    for toggle in &section.toggles {
        additions.push_setup(&toggle_setup(toggle));
    }
    for choice in &section.choices {
        if choice.dropdown {
            additions.push_setup(&dropdown_setup(choice));
        } else {
            additions.push_setup(&slider_setup(
                choice,
                section.toggles.iter().any(|t| t.option == "RayTracedAo"),
            ));
        }
    }
    for button in &section.buttons {
        additions.push_setup(&button_setup(button));
    }
}

fn place_tab(
    movie: &[u8],
    tab: Tab,
    sections: &[Section],
    symbols: &Symbols,
    additions: &mut Additions,
    shown: &mut [bool],
) {
    let Some(columns) = columns_of(movie, tab) else {
        return;
    };
    let Some(mut slots) = free_slots(movie, tab) else {
        return;
    };
    // Use the spare top margin on a full RT tab. Move both columns as a
    // unit so all 16 controls retain their hit areas above Restore Defaults.
    if tab == Tab::Paragon
        && sections
            .iter()
            .any(|s| compact_graphics(s) && s.toggles.len() + s.choices.len() >= 16)
    {
        for slot in &mut slots {
            slot.y -= 24;
        }
    }
    for (i, section) in sections.iter().enumerate() {
        if section.tab != tab {
            continue;
        }
        let rows = rows_of(section);
        let symbols_fit = (section.buttons.is_empty() || symbols.button.is_some())
            && section
                .choices
                .iter()
                .all(|c| if c.dropdown { symbols.picker } else { symbols.slider }.is_some());
        let empty = section.toggles.is_empty() && section.choices.is_empty() && section.buttons.is_empty();
        let Some(first) = first_run(&slots, rows, section.column) else {
            return;
        };
        if empty || !symbols_fit {
            return;
        }
        place_section(section, &slots[first..first + rows], &columns, symbols, additions);
        slots.drain(first..first + rows);
        shown[i] = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragon_tab_fits_gameplay_debug_left_and_graphics_right_without_overlap() {
        let gameplay = Section {
            title: "Gameplay".to_owned(),
            tab: Tab::Paragon,
            column: Some(Column::Left),
            toggles: vec![Toggle {
                option: "ControlledCharacterTactics".to_owned(),
                label: "Controlled character tactics".to_owned(),
                tooltip: String::new(),
            }],
            choices: Vec::new(),
            buttons: Vec::new(),
        };
        let debug = Section {
            title: "Debug".to_owned(),
            tab: Tab::Paragon,
            column: Some(Column::Left),
            toggles: vec![Toggle {
                option: "ShowStats".to_owned(),
                label: "Show stats".to_owned(),
                tooltip: String::new(),
            }],
            choices: Vec::new(),
            buttons: Vec::new(),
        };
        let slider = |opt: &str| Choice {
            option: opt.to_owned(),
            label: opt.to_owned(),
            tooltip: String::new(),
            values: vec!["A".to_owned(), "B".to_owned()],
            dropdown: false,
        };
        let graphics = Section {
            title: "Graphics".to_owned(),
            tab: Tab::Paragon,
            column: Some(Column::Right),
            toggles: vec![Toggle {
                option: "EnhancedSmaa".to_owned(),
                label: "SMAA anti-aliasing".to_owned(),
                tooltip: String::new(),
            }],
            choices: vec![slider("LodDistance"), slider("EnhancedAo"), slider("EnhancedBloom")],
            buttons: Vec::new(),
        };

        // The two columns in optionsmenu.gfx have room for fourteen rows at the
        // Game tab's 35px pitch. The second left section starts below the first.
        let mut slots = Vec::new();
        for (column, x) in [(0, -2), (1, 23)] {
            for row in 0..14 {
                slots.push(Slot {
                    x,
                    y: -97 + row * 35,
                    column,
                });
            }
        }
        for (section, expected_rows, expected_top) in
            [(gameplay, 3, (0, -97)), (debug, 3, (0, 8)), (graphics, 7, (1, -97))]
        {
            let rows = rows_of(&section);
            assert_eq!(rows, expected_rows, "{}", section.title);
            let first = first_run(&slots, rows, section.column).expect("section fits");
            assert_eq!((slots[first].column, slots[first].y), expected_top, "{}", section.title);
            slots.drain(first..first + rows);
        }
    }

    #[test]
    fn patches_real_optionsmenu_when_game_install_is_available() {
        let Ok(game_dir) = std::env::var("PARAGON_GAME") else {
            return;
        };
        let index = paragon_assets::Index::build(std::path::Path::new(&game_dir), None, None).expect("open install");
        let raw = index.read("optionsmenu.gfx").expect("read optionsmenu.gfx");
        let swf = patch::unpack(&raw).expect("unpack optionsmenu.gfx");

        let section = Section {
            title: "Turn-based".to_owned(),
            tab: Tab::Game,
            column: None,
            toggles: vec![Toggle {
                option: "TurnBasedCombat".to_owned(),
                label: "Turn-based combat".to_owned(),
                tooltip: "Play fights in turns".to_owned(),
            }],
            choices: vec![
                Choice {
                    option: "TurnBasedDamageScale".to_owned(),
                    label: "Damage scaling".to_owned(),
                    tooltip: "Damage to your party and enemies during turn-based fights".to_owned(),
                    values: ["1x", "1.25x", "1.5x", "2x", "3x"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                    dropdown: false,
                },
                Choice {
                    option: "TurnBasedSpeed".to_owned(),
                    label: "Fight speed".to_owned(),
                    tooltip: "How fast a turn-based fight runs".to_owned(),
                    values: ["0.5x", "1x", "1.5x", "2x", "3x"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                    dropdown: false,
                },
            ],
            buttons: Vec::new(),
        };
        let (patched, shown) = add_sections(&swf, &[section]).expect("patch Game tab");
        assert_eq!(shown, vec![true]);
        assert!(patch::find_instance(&patched, "OptTurnBasedCombat_mc").is_some());
        assert!(patch::find_instance(&patched, "OptTurnBasedDamageScale_mc").is_some());
        assert!(patch::find_instance(&patched, "OptTurnBasedSpeed_mc").is_some());

        let with_keys = list_keys(
            &patched,
            &[KeySection {
                title: "Turn-based".to_owned(),
                actions: vec![
                    "TurnBasedToggle".to_owned(),
                    "TurnBasedDelay".to_owned(),
                    "TurnBasedEndTurn".to_owned(),
                ],
            }],
        )
        .expect("patch Key Bindings");
        // Each new binding must be a callable ActionScript statement in the menu.
        for action in ["TurnBasedToggle", "TurnBasedDelay", "TurnBasedEndTurn"] {
            assert!(
                patch::insert_after(&with_keys, &Call::new("AddKeyBinding", action), &[]).is_some(),
                "{action}"
            );
        }
    }

    #[test]
    fn prepares_and_patches_paragon_tab_on_real_optionsmenu() {
        let Ok(game_dir) = std::env::var("PARAGON_GAME") else {
            return;
        };
        let index = paragon_assets::Index::build(std::path::Path::new(&game_dir), None, None).expect("open install");
        let raw = index.read("optionsmenu.gfx").expect("read optionsmenu.gfx");
        let swf = patch::unpack(&raw).expect("unpack optionsmenu.gfx");

        let prepared = prepare_paragon_tab(&swf).expect("prepare Paragon tab");
        // Idempotent when called again.
        assert_eq!(
            prepare_paragon_tab(&prepared).expect("idempotent prepare"),
            prepared,
            "prepare_paragon_tab must be idempotent"
        );

        // Dead vanilla Online controls and headings are stripped.
        for dead in VANILLA_ONLINE_CONTROLS {
            assert!(
                patch::find_instance(&prepared, dead).is_none(),
                "dead Online control {dead} must be stripped"
            );
        }
        let online_frame = patch::frame_placements(&prepared, PARAGON_FRAME_LABEL);
        assert_eq!(online_frame.len(), 4);
        for p in &online_frame {
            assert!(
                patch::instances_of(&prepared, p.character).is_empty(),
                "Online frame sprite {} must be empty after prepare_paragon_tab",
                p.character
            );
        }

        // Free slots start at the top of both columns matching Game/Video top alignment.
        let slots = free_slots(&prepared, Tab::Paragon).expect("free slots on Paragon tab");
        for (column, x) in [(0, -2), (1, 23)] {
            let available: Vec<_> = slots.iter().filter(|s| s.column == column).collect();
            assert_eq!(available.len(), 15);
            for (row, slot) in available.iter().enumerate() {
                assert_eq!((slot.x, slot.y), (x, -97 + 35 * row as i32));
            }
        }

        // Place Gameplay -> Controlled character tactics and Interface -> Skip intro movies + UI Scale in the left column.
        let gameplay = Section {
            title: "Gameplay".to_owned(),
            tab: Tab::Paragon,
            column: Some(Column::Left),
            toggles: vec![Toggle {
                option: "ControlledCharacterTactics".to_owned(),
                label: "Controlled character tactics".to_owned(),
                tooltip: "Automatically execute party tactics for the currently controlled character during combat."
                    .to_owned(),
            }],
            choices: Vec::new(),
            buttons: Vec::new(),
        };
        let interface = Section {
            title: "Interface".to_owned(),
            tab: Tab::Paragon,
            column: Some(Column::Left),
            toggles: vec![Toggle {
                option: "Movies.DisableIntroMovies".to_owned(),
                label: "Skip intro movies".to_owned(),
                tooltip: "Skip the EA and BioWare logo movies before the Start Menu.".to_owned(),
            }],
            choices: vec![Choice {
                option: "ui_scale".to_owned(),
                label: "UI Scale".to_owned(),
                tooltip: "Keep the interface the same visual size regardless of game resolution.".to_owned(),
                values: vec!["Auto (100%)".to_owned(), "Original (1:1)".to_owned()],
                dropdown: true,
            }],
            buttons: Vec::new(),
        };
        let (patched, shown) = add_sections(&prepared, &[gameplay, interface]).expect("patch Paragon tab");
        assert_eq!(shown, vec![true, true]);
        let skip_intro = patch::find_instance(&patched, "OptMovies_DisableIntroMovies_mc")
            .expect("Skip intro movies placed in Interface");
        let ui_scale = patch::find_instance(&patched, "Optui_scale_mc").expect("UI Scale placed in Interface");
        assert_eq!(
            ui_scale.y - skip_intro.y,
            ROW_PITCH + DROPDOWN_DOWN,
            "UI Scale dropdown must sit ROW_PITCH + DROPDOWN_DOWN below Skip intro movies to match slider label spacing"
        );

        let toggle = patch::find_instance(&patched, "OptControlledCharacterTactics_mc").expect("toggle placed");
        // The Online frame's left column starts at (87, 222), so the checkbox
        // and heading text land at stage points (85, 195) and (94, 144).
        assert_eq!((toggle.x, toggle.y), (-2, -27));
        let text = patch::exported_character(&swf, "txt_Game").expect("native heading text");
        let heading = patch::instances_of(&patched, toggle.sprite)
            .into_iter()
            .find(|p| p.character == text)
            .expect("Gameplay heading in the same column");
        assert_eq!((heading.x, heading.y), (7, -78));
        // The movie calls the initializer by the placed instance's name.
        let init = MemberSet {
            reg: 2,
            member: format!("{}_init", heading.name),
        };
        assert!(patch::insert_before(&patched, &init, &[]).is_some());
    }

    #[cfg(feature = "ruffle")]
    #[test]
    fn ruffle_runs_patched_paragon_tab_and_toggles_controlled_tactics() {
        use crate::player::{ExternalValue, Gui, Host, Reply};
        use paragon_core::gui::tree::observer::Walk;
        use std::sync::{Arc, Mutex};

        struct RecordingHost(Arc<Mutex<Vec<(String, String)>>>);
        impl Host for RecordingHost {
            fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
                self.0.lock().unwrap().push((name.to_owned(), args.to_owned()));
                match name {
                    "ReplaceDesignerTags" => Some(ExternalValue::String(args.to_owned()).into()),
                    "GetTlkString" => Some(ExternalValue::String(format!("TLK_{args}")).into()),
                    _ => None,
                }
            }
            fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
                let joined = args
                    .iter()
                    .map(|v| match v {
                        ExternalValue::String(s) => s.clone(),
                        ExternalValue::Number(n) => n.to_string(),
                        ExternalValue::Bool(b) => b.to_string(),
                        _ => String::new(),
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                self.0.lock().unwrap().push((name.to_owned(), joined));
                match name {
                    "ReplaceDesignerTags" => args
                        .first()
                        .cloned()
                        .unwrap_or_else(|| ExternalValue::String(String::new())),
                    _ => ExternalValue::Undefined,
                }
            }
        }

        let Ok(game_dir) = std::env::var("PARAGON_GAME") else {
            return;
        };
        let index = paragon_assets::Index::build(std::path::Path::new(&game_dir), None, None).expect("open install");
        let raw = index.read("optionsmenu.gfx").expect("read optionsmenu.gfx");
        let (swf, _) = crate::gfx::to_swf(&raw, &mut |_| None).expect("convert optionsmenu.gfx to SWF");

        let prepared = prepare_paragon_tab(&swf).expect("prepare Paragon tab");
        let gameplay = Section {
            title: "Gameplay".to_owned(),
            tab: Tab::Paragon,
            column: Some(Column::Left),
            toggles: vec![Toggle {
                option: "ControlledCharacterTactics".to_owned(),
                label: "Controlled character tactics".to_owned(),
                tooltip: "Automatically execute party tactics for the currently controlled character during combat."
                    .to_owned(),
            }],
            choices: Vec::new(),
            buttons: Vec::new(),
        };
        let interface = Section {
            title: "Interface".to_owned(),
            tab: Tab::Paragon,
            column: Some(Column::Left),
            toggles: vec![Toggle {
                option: "Movies.DisableIntroMovies".to_owned(),
                label: "Skip intro movies".to_owned(),
                tooltip: "Skip the EA and BioWare logo movies before the Start Menu.".to_owned(),
            }],
            choices: vec![Choice {
                option: "ui_scale".to_owned(),
                label: "UI Scale".to_owned(),
                tooltip: "Keep the interface the same visual size regardless of game resolution.".to_owned(),
                values: vec!["Auto (100%)".to_owned(), "Original (1:1)".to_owned()],
                dropdown: true,
            }],
            buttons: Vec::new(),
        };
        let graphics = Section {
            title: "Graphics".into(),
            tab: Tab::Paragon,
            column: Some(Column::Right),
            toggles: [
                "EnhancedSmaa",
                "HdrOutput",
                "LensFlare",
                "RealtimeShadows",
                "DistantFog",
                "PathTracedIndirect",
                "RayTracedAo",
                "DisableBakedLighting",
            ]
            .map(|key| Toggle {
                option: key.into(),
                label: key.into(),
                tooltip: key.into(),
            })
            .to_vec(),
            choices: [
                "LodDistance",
                "EnhancedAo",
                "RayTracedAoQuality",
                "RayTracedGi",
                "RayDenoiser",
                "EnhancedBloom",
                "EnhancedSharpening",
                "Upscaling",
            ]
            .map(|key| Choice {
                option: key.into(),
                label: key.into(),
                tooltip: key.into(),
                values: vec!["Low".into(), "Medium".into(), "High".into()],
                dropdown: false,
            })
            .to_vec(),
            buttons: Vec::new(),
        };
        let (patched, shown) = add_sections(&prepared, &[gameplay, interface, graphics]).expect("add Paragon sections");
        assert_eq!(shown, vec![true, true, true]);
        let flare = patch::find_instance(&patched, "OptLensFlare_mc").expect("Lens Flare checkbox");
        let last = patch::find_instance(&patched, "OptUpscaling_mc").expect("upscaling slider");
        assert_eq!(flare.sprite, last.sprite);
        // The column starts at stage y=222 and Restore Defaults starts at 628.
        assert!(222 + last.y + CONTROL_HEIGHT <= 628);

        let messages = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let files: crate::player::Files = Box::new(move |url| {
            let file = url.rsplit('/').next().unwrap_or(url);
            let gfx_name = file.strip_suffix(".swf").map(|s| format!("{s}.gfx"));
            let bytes = index
                .read(file)
                .ok()
                .or_else(|| gfx_name.as_deref().and_then(|g| index.read(g).ok()))?;
            crate::gfx::to_swf(&bytes, &mut |_| None)
                .ok()
                .map(|(swf, _)| Arc::from(swf))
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
            "optionsmenu",
            view,
            files,
            Some(Box::new(RecordingHost(messages.clone()))),
            &[],
        )
        .expect("start optionsmenu in Ruffle");

        let token_value = Arc::new(Mutex::new("0".to_owned()));
        let ray_active = std::cell::Cell::new("0");
        let seen_tokens = Arc::new(Mutex::new(Vec::<String>::new()));
        let pump = |gui: &mut Gui| {
            let tv = token_value.clone();
            let st = seen_tokens.clone();
            gui.process_observer_batches();
            gui.pump_tokens(
                0.033,
                || (),
                |(), path| {
                    st.lock().unwrap().push(path.to_owned());
                    let text = if path == "ClientOptions.ControlledCharacterTactics" {
                        Some(tv.lock().unwrap().clone())
                    } else if path == "ClientOptions.RayTracedAo" {
                        Some(ray_active.get().to_owned())
                    } else {
                        Some("0".to_owned())
                    };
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
        assert!(gui.is_ready(), "optionsmenu must finish preloading in Ruffle");
        gui.invoke("_root", "StartSceneFromGame", &[]);
        gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
        for _ in 0..8 {
            gui.tick(33.0);
            pump(&mut gui);
        }

        // Verify the renamed tab button displays "Paragon" on both normal and rollover states.
        let down_label = gui.invoke(
            "_root.OptionTabsGroup_mc.OnlineTab_mc.Down_mc.ButtonText_MC",
            "GetText",
            &[],
        );
        let over_label = gui.invoke(
            "_root.OptionTabsGroup_mc.OnlineTab_mc.RollOver_mc.ButtonText_MC",
            "GetText",
            &[],
        );
        assert_eq!(
            down_label,
            ExternalValue::String("Paragon".to_owned()),
            "expected OnlineTab_mc normal label to be \"Paragon\""
        );
        assert_eq!(
            over_label,
            ExternalValue::String("Paragon".to_owned()),
            "expected OnlineTab_mc rollover label to be \"Paragon\""
        );

        // Switch to the Paragon tab (scene "Online", tab index 1) and run frames so its controls initialize.
        gui.invoke("_root.OptionTabsGroup_mc.OnlineTab_mc", "OnButtonAction", &[]);
        for _ in 0..12 {
            gui.tick(33.0);
            pump(&mut gui);
        }

        for state in ["0", "1", "0"] {
            ray_active.set(state);
            for _ in 0..4 {
                pump(&mut gui);
                gui.tick(33.0);
            }
            for (clip, enabled) in [
                ("OptEnhancedAo_mc", state == "0"),
                ("OptRayTracedAoQuality_mc", state == "1"),
                ("OptRayTracedGi_mc", state == "1"),
                ("OptRayDenoiser_mc", state == "1"),
            ] {
                let path = gui.find_clip_path(clip).unwrap();
                assert_eq!(
                    gui.get_variable(&format!("{path}.Slider_mc._alpha")),
                    ExternalValue::Number(if enabled { 100.0 } else { 50.0 })
                );
                for arrow in ["UpArrow_mc", "DownArrow_mc"] {
                    assert_eq!(
                        gui.get_variable(&format!("{path}.{arrow}.enabled")),
                        ExternalValue::Bool(enabled)
                    );
                }
            }
        }
        let current_tab = gui.get_variable("OptionsMenu.ms_nCurrentTab");
        assert_eq!(current_tab, ExternalValue::Number(1.0), "Paragon tab keeps tab index 1");
        assert_eq!(
            gui.get_variable("LoginWidgetContainer_mc._visible"),
            ExternalValue::Undefined,
            "dead Logged Out login widget must be stripped from optionsmenu"
        );
        assert_eq!(
            gui.get_variable("OptionTabsGroup_mc._x"),
            ExternalValue::Number(30.0),
            "OptionTabsGroup_mc must align flush with the Options panel left border"
        );
        match gui.get_variable("OptionTabsGroup_mc._xscale") {
            ExternalValue::Number(scale) => assert!(
                (scale - 100.5274).abs() < 0.05,
                "OptionTabsGroup_mc._xscale must align the right border: got {scale}"
            ),
            other => panic!("expected numeric OptionTabsGroup_mc._xscale, got {other:?}"),
        }

        // Verify no dead OnlineOptions token observers were registered when opening the Paragon tab.
        let tokens = seen_tokens.lock().unwrap().clone();
        assert!(
            !tokens.iter().any(|t| t.starts_with("ClientOptions.OnlineOptions.")),
            "dead OnlineOptions token observers must not register: {tokens:?}"
        );
        assert!(
            tokens.iter().any(|t| t == "ClientOptions.ControlledCharacterTactics"),
            "ControlledCharacterTactics token observer must register: {tokens:?}"
        );
        assert!(
            tokens.iter().any(|t| t == "ClientOptions.Movies.DisableIntroMovies"),
            "Movies.DisableIntroMovies token observer must register: {tokens:?}"
        );

        // Click the Gameplay -> Controlled character tactics checkbox at its stage position (85 + 20, 171 + 15)
        // and verify it sends `ClientOptions.SetClientOptionMessage ControlledCharacterTactics 1`, then back to `0`.
        messages.lock().unwrap().clear();
        gui.mouse_move(105.0, 186.0);
        gui.tick(33.0);
        gui.mouse_button(105.0, 186.0, 0, true);
        gui.tick(33.0);
        gui.mouse_button(105.0, 186.0, 0, false);
        gui.tick(33.0);
        let toggle_on = messages.lock().unwrap().clone();
        assert!(
            toggle_on
                .iter()
                .any(|(_, args)| args == "ClientOptions.SetClientOptionMessage ControlledCharacterTactics 1"),
            "clicking OptControlledCharacterTactics_mc must send SetClientOptionMessage 1: {toggle_on:?}"
        );

        *token_value.lock().unwrap() = "1".to_owned();
        pump(&mut gui);
        messages.lock().unwrap().clear();
        gui.mouse_button(105.0, 186.0, 0, true);
        gui.tick(33.0);
        gui.mouse_button(105.0, 186.0, 0, false);
        gui.tick(33.0);
        let toggle_off = messages.lock().unwrap().clone();
        assert!(
            toggle_off
                .iter()
                .any(|(_, args)| args == "ClientOptions.SetClientOptionMessage ControlledCharacterTactics 0"),
            "clicking OptControlledCharacterTactics_mc again must send SetClientOptionMessage 0: {toggle_off:?}"
        );

        // Click Interface -> Skip intro movies (3 rows for Gameplay + 2 heading rows for Interface = 5 * 35 below top:
        // y = 186 + 3 * 35 = 291) and verify dotted client option key.
        messages.lock().unwrap().clear();
        gui.mouse_move(105.0, 291.0);
        gui.tick(33.0);
        gui.mouse_button(105.0, 291.0, 0, true);
        gui.tick(33.0);
        gui.mouse_button(105.0, 291.0, 0, false);
        gui.tick(33.0);
        let skip_intro = messages.lock().unwrap().clone();
        assert!(
            skip_intro
                .iter()
                .any(|(_, args)| args == "ClientOptions.SetClientOptionMessage Movies.DisableIntroMovies 1"),
            "clicking OptMovies_DisableIntroMovies_mc must send SetClientOptionMessage 1: {skip_intro:?}"
        );

        // Click Restore Defaults (`(558, 628)`) on tab 1 and verify it sends `ClientOptions.RestoreDefaults 1`.
        messages.lock().unwrap().clear();
        gui.mouse_move(600.0, 645.0);
        gui.tick(33.0);
        gui.mouse_button(600.0, 645.0, 0, true);
        gui.tick(33.0);
        gui.mouse_button(600.0, 645.0, 0, false);
        gui.tick(33.0);
        let sent = messages.lock().unwrap().clone();
        assert!(
            sent.iter().any(|(_, args)| args == "ClientOptions.RestoreDefaults 1"),
            "RestoreDefaults on Paragon tab must send group 1: {sent:?}"
        );
    }

    #[cfg(feature = "ruffle")]
    #[test]
    fn ruffle_runs_fps_limit_slider_below_vsync_on_video_tab() {
        use crate::player::{ExternalValue, Gui, Host, Reply};
        use paragon_core::gui::tree::observer::Walk;
        use std::sync::{Arc, Mutex};

        struct RecordingHost(Arc<Mutex<Vec<(String, String)>>>);
        impl Host for RecordingHost {
            fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
                self.0.lock().unwrap().push((name.to_owned(), args.to_owned()));
                match name {
                    "ReplaceDesignerTags" => Some(ExternalValue::String(args.to_owned()).into()),
                    "GetTlkString" => Some(ExternalValue::String(format!("TLK_{args}")).into()),
                    _ => None,
                }
            }
            fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
                let joined = args
                    .iter()
                    .map(|v| match v {
                        ExternalValue::String(s) => s.clone(),
                        ExternalValue::Number(n) => n.to_string(),
                        ExternalValue::Bool(b) => b.to_string(),
                        _ => String::new(),
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                self.0.lock().unwrap().push((name.to_owned(), joined));
                ExternalValue::Undefined
            }
        }

        let Ok(game_dir) = std::env::var("PARAGON_GAME") else {
            return;
        };
        let index = paragon_assets::Index::build(std::path::Path::new(&game_dir), None, None).expect("open install");
        let raw = index.read("optionsmenu.gfx").expect("read optionsmenu.gfx");
        let (swf, _) = crate::gfx::to_swf(&raw, &mut |_| None).expect("convert optionsmenu.gfx to SWF");

        let vsync = patch::find_instance(&swf, "OptVSync_mc").expect("OptVSync_mc");
        let gamma = patch::find_instance(&swf, "OptGamma_mc").expect("OptGamma_mc");
        let fps_choice = Choice {
            option: "FpsLimit".to_owned(),
            label: "FPS Limit".to_owned(),
            tooltip: "Cap frame rate without relying on V-Sync (30–120 FPS).".to_owned(),
            values: [
                "Off", "30 FPS", "40 FPS", "45 FPS", "60 FPS", "72 FPS", "75 FPS", "90 FPS", "120 FPS",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            dropdown: false,
        };
        let patched = add_video_screen_choice(&swf, &fps_choice).expect("add FPS Limit slider below V-Sync");
        assert_eq!(
            add_video_screen_choice(&patched, &fps_choice).expect("idempotent add"),
            patched,
            "add_video_screen_choice must be idempotent"
        );
        let placed = patch::find_instance(&patched, "OptFpsLimit_mc").expect("OptFpsLimit_mc placed");
        assert_eq!(placed.sprite, vsync.sprite, "OptFpsLimit_mc must share V-Sync column");
        assert_eq!(
            placed.x, gamma.x,
            "OptFpsLimit_mc must align horizontally with OptGamma_mc"
        );
        assert_eq!(
            placed.y,
            vsync.y + ROW_PITCH,
            "OptFpsLimit_mc must sit ROW_PITCH below OptVSync_mc"
        );

        let messages = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let files: crate::player::Files = Box::new(move |url| {
            let file = url.rsplit('/').next().unwrap_or(url);
            let gfx_name = file.strip_suffix(".swf").map(|s| format!("{s}.gfx"));
            let bytes = index
                .read(file)
                .ok()
                .or_else(|| gfx_name.as_deref().and_then(|g| index.read(g).ok()))?;
            crate::gfx::to_swf(&bytes, &mut |_| None)
                .ok()
                .map(|(swf, _)| Arc::from(swf))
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
            "optionsmenu",
            view,
            files,
            Some(Box::new(RecordingHost(messages))),
            &[],
        )
        .expect("start optionsmenu in Ruffle");

        let seen_tokens = Arc::new(Mutex::new(Vec::<String>::new()));
        let pump = |gui: &mut Gui| {
            let st = seen_tokens.clone();
            gui.process_observer_batches();
            gui.pump_tokens(
                0.033,
                || (),
                |(), path| {
                    st.lock().unwrap().push(path.to_owned());
                    let text = if path == "ClientOptions.FpsLimit" {
                        Some("4".to_owned())
                    } else {
                        Some("0".to_owned())
                    };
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
        assert!(gui.is_ready(), "optionsmenu must finish preloading in Ruffle");
        gui.invoke("_root", "StartSceneFromGame", &[]);
        gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
        for _ in 0..8 {
            gui.tick(33.0);
            pump(&mut gui);
        }

        // Switch to the Video tab (tab index 4) and verify OptFpsLimit_mc registers its ClientOptions token.
        gui.invoke("_root.OptionTabsGroup_mc.VideoTab_mc", "OnButtonAction", &[]);
        for _ in 0..12 {
            gui.tick(33.0);
            pump(&mut gui);
        }
        assert_eq!(
            gui.get_variable("OptionsMenu.ms_nCurrentTab"),
            ExternalValue::Number(4.0),
            "Video tab must be active"
        );
        let tokens = seen_tokens.lock().unwrap().clone();
        assert!(
            tokens.iter().any(|t| t == "ClientOptions.FpsLimit"),
            "ClientOptions.FpsLimit token observer must register on Video tab: {tokens:?}"
        );
    }
}
