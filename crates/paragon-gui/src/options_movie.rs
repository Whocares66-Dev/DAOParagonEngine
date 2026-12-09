//! Native `optionsmenu.swf` patching for mod option sections and custom key bindings.
//!
//! Injects native Dragon Age gold section headings, checkboxes, stepped sliders, dropdowns, action buttons, and
//! `Key Bindings` rows directly into `optionsmenu`'s own sprites and ActionScript 2 setup code so mod settings match
//! the game's built-in controls pixel-for-pixel (tooltips, click sounds, scrollbars, and layout included).

use crate::patch::{self, Call, Instance, MemberSet, Op, Placement, Value};

const ROW_PITCH: i32 = 35;
const CONTROL_HEIGHT: i32 = 30;
const DROPDOWN_PITCH: i32 = 2 * ROW_PITCH;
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
const HEADING_TEXT: &str = "txt_Game";
const SLIDER_INSTANCE: &str = "OptTextureQuality_mc";
const PICKER_INSTANCE: &str = "OptDifficulty_mc";
const BUTTON_INSTANCE: &str = "RestoreDefaults_mc";
const SET_MESSAGE: &str = "ClientOptions.SetClientOptionMessage ";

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
    Online,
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

const ONLINE_TAB: [ColumnLayout; 2] = [
    ColumnLayout {
        last: "OptAutoDLOldEntitlements_mc",
        last_row: 381,
        bar_left: 17,
        slider_right: 40,
        dropdown_right: 4,
    },
    ColumnLayout {
        last: "OptAutoUploadProfile_mc",
        last_row: 381,
        bar_left: 14,
        slider_right: 40,
        dropdown_right: 4,
    },
];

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
        Tab::Online => &ONLINE_TAB,
    }
}

/// Instance name for a mod option control placed in `optionsmenu`.
pub fn control_instance(option: &str) -> String {
    format!("Opt{option}_mc")
}

/// Instance name for a section heading text clip.
pub fn heading_instance(slot: Slot, tab: Tab) -> String {
    let prefix = match tab {
        Tab::Game => "DAOLibSectionAt",
        Tab::Video => "DAOLibVideoSectionAt",
        Tab::Online => "DAOLibOnlineSectionAt",
    };
    format!("{prefix}{}x{}_mc", slot.x, slot.y)
}

/// Number of vertical grid rows a section occupies.
pub fn rows_of(section: &Section) -> usize {
    let mut under = section.buttons.len() as i32 * BUTTON_PITCH;
    for choice in &section.choices {
        under += if choice.dropdown { DROPDOWN_PITCH } else { SLIDER_PITCH };
    }
    HEADING_ROWS + section.toggles.len() + ((under + ROW_PITCH - 1) / ROW_PITCH) as usize
}

/// Free vertical slots available on `tab` of `movie`.
pub fn free_slots(movie: &[u8], tab: Tab) -> Option<Vec<Slot>> {
    let laid = if tab == Tab::Video {
        Some(layout_video(movie)?)
    } else {
        None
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

    let needs_video = sections.iter().any(|s| s.tab == Tab::Video);
    let laid = if needs_video { layout_video(movie) } else { None };
    let base = laid.as_deref().unwrap_or(movie);

    let mut additions = Additions::default();
    for tab in [Tab::Game, Tab::Video, Tab::Online] {
        place_tab(base, tab, sections, &symbols, &mut additions, &mut shown);
    }
    if additions.clips.is_empty() {
        return None;
    }

    let mut patched = base.to_vec();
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

fn slider_setup(choice: &Choice) -> Vec<u8> {
    patch::join(&[
        patch::push(&[
            Value::Register(SETUP_REGISTER),
            Value::text(format!("{}_init", control_instance(&choice.option))),
        ]),
        values_array(choice),
        patch::push(&[
            Value::text(choice.tooltip.clone()),
            Value::text(choice.label.clone()),
            Value::text(choice.option.clone()),
            Value::Integer(4),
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

fn columns_of(movie: &[u8], tab: Tab) -> Option<[Instance; 2]> {
    if tab == Tab::Video {
        return video_columns(movie);
    }
    let layout = layout_of(tab);
    let left = patch::find_instance(movie, layout[0].last)?;
    let right = patch::find_instance(movie, layout[1].last)?;
    Some([left, right])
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
        for (i, toggle) in section.toggles.iter().enumerate() {
            let row = rows[HEADING_ROWS + i];
            placements.push(Placement {
                name: control_instance(&toggle.option),
                character: columns[side].character,
                depth: 0,
                x: row.x,
                y: row.y,
            });
        }
        let mut y = top.y + (HEADING_ROWS + section.toggles.len()) as i32 * ROW_PITCH;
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
            placements.push(Placement {
                name: control_instance(&choice.option),
                character: symbol,
                depth: 0,
                x: top.x + right,
                y,
            });
            y += if choice.dropdown { DROPDOWN_PITCH } else { SLIDER_PITCH };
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
            additions.push_setup(&slider_setup(choice));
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
        assert!(with_keys.len() > patched.len());
    }
}
