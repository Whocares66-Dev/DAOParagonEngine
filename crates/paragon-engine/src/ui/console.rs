//! Dragon Age–styled in-game developer console overlay (`~` / backquote) gated by
//! **Paragon → Debug → Enable console commands**.
//!
//! Executes game commands through the single canonical [`paragon_core::gui::console_command`] path
//! (`runscript <name> [args]`, `addrecipe <id>`, `refreshmoduleresources`, and nested `[command]`
//! expansion), supports `clear` to wipe the console log, shell-style inline autocomplete + `Tab`
//! completion over built-in commands and installed `.ncs` scripts, clipboard copy/cut/paste,
//! a clickable Wiki reference link, a vertical Maximize/Restore toggle, and a top-right `X` close
//! button. Blocks gameplay bindings via [`paragon_core::input::Group::Console`] and suppresses
//! Scaleform keyboard/IME events while open (and across open/close transition frames).
//!
//! Improvement over vanilla (`-enabledeveloperconsole`): toggled live in-game from the Debug
//! options section without a launch flag, with a visible translucent Dragon Age parchment-gold
//! overlay positioned below the top HUD icon bar, output log, Up/Down command history, shell-style
//! autocomplete, clipboard support, and Wiki/Maximize/Close controls instead of vanilla's invisible
//! input line.

use std::collections::VecDeque;

use bevy::input::keyboard::KeyboardInput;
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::text::{FontSize, FontSource, LineHeight};
use bevy::window::PrimaryWindow;
use paragon_core::input::InputState;
use paragon_core::input::tables::Group;
use paragon_plugin::ui::{BlocksWorldPointer, ModInteractive};

use super::stats_overlay::{
    BASE_BODY_SIZE, BASE_DIVIDER_BOTTOM, BASE_DIVIDER_TOP, BASE_PAD_X, BASE_PAD_Y, BASE_RADIUS, BASE_TITLE_SIZE,
    CARD_BG, CARD_BORDER, DIVIDER_COLOR, FONT_FILE, OVERLAY_CAMERA_ORDER, OVERLAY_Z_INDEX, TEXT_GOLD,
    compute_overlay_scale,
};
use crate::input::{InputSet, KeyMessage};
use crate::world::level::Install;

/// Wiki reference for Dragon Age: Origins console commands.
pub const CONSOLE_WIKI_URL: &str = "https://dragonage.fandom.com/wiki/Console_(Origins)#Console_commands";

/// Sorted list of built-in console commands (`(name, appends_space_on_tab)`).
const BUILTIN_COMMANDS: &[(&str, bool)] = &[
    ("addrecipe", true),
    ("clear", false),
    ("refreshmoduleresources", false),
    ("runscript", true),
];

/// Maximum number of command history entries retained for Up/Down recall.
const MAX_HISTORY: usize = 64;
/// Maximum number of log lines retained in the backing ring buffer (revealed when maximized).
const MAX_LOG_BUFFER: usize = 128;
/// Number of log lines shown in compact (non-maximized) mode.
const COMPACT_LOG_LINES: usize = 10;
/// Maximum input buffer length in characters.
const MAX_INPUT_CHARS: usize = 256;
/// Maximum number of ambiguous Tab-completion candidates printed at once.
const MAX_TAB_OPTIONS_SHOWN: usize = 60;
/// Soft character width used to wrap multi-column Tab-completion listings.
const TAB_WRAP_WIDTH: usize = 84;

/// Strictly above the performance stats overlay (`OVERLAY_CAMERA_ORDER = 100`, `OVERLAY_Z_INDEX = 20_000`)
/// and above Scaleform HUD/menus (`1000..2000`).
const CONSOLE_CAMERA_ORDER: isize = OVERLAY_CAMERA_ORDER + 1;
const CONSOLE_Z_INDEX: i32 = OVERLAY_Z_INDEX + 1;

const TEXT_GHOST: Color = Color::srgba(0.875, 0.808, 0.608, 0.36);
const TEXT_PROMPT: Color = Color::srgb(0.96, 0.91, 0.74);
const TEXT_LINK: Color = Color::srgb(0.92, 0.78, 0.44);
const TEXT_LINK_HOVER: Color = Color::srgb(1.0, 0.91, 0.65);
const BTN_BG: Color = Color::srgba(0.14, 0.11, 0.08, 0.45);
const BTN_BG_HOVER: Color = Color::srgba(0.28, 0.21, 0.13, 0.78);
const BTN_BG_PRESS: Color = Color::srgba(0.36, 0.26, 0.15, 0.92);
const BTN_BORDER: Color = Color::srgba(0.71, 0.61, 0.39, 0.35);
const BTN_BORDER_HOVER: Color = Color::srgba(0.92, 0.78, 0.44, 0.75);

const BASE_MARGIN_X: f32 = 24.0;
/// Clears the top-center Dragon Age HUD icon tray (`Inventory`, `Skills`, `Options`, etc.).
const BASE_MARGIN_TOP: f32 = 64.0;
/// Stops cleanly above the bottom quickbar when maximized.
const BASE_MARGIN_BOTTOM_MAX: f32 = 122.0;
const BASE_MAX_WIDTH: f32 = 860.0;
const BASE_BODY_LINE_HEIGHT: f32 = 1.35;
const BASE_PROMPT_SIZE: f32 = 15.0;
const BASE_CURSOR_WIDTH: f32 = 8.0;
const BASE_CURSOR_HEIGHT: f32 = 15.0;
const BASE_PROMPT_TOP: f32 = 6.0;
const BASE_BTN_SIZE: f32 = 13.0;
const BASE_BTN_PAD_X: f32 = 8.0;
const BASE_BTN_PAD_Y: f32 = 2.0;
const BASE_BTN_RADIUS: f32 = 4.0;

/// Controls whether the in-game developer console (`~`) can be opened.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeveloperConsoleConfig {
    pub enabled: bool,
}

/// Live state of the interactive developer console overlay.
#[derive(Resource, Default)]
pub struct DeveloperConsoleState {
    open: bool,
    maximized: bool,
    suppress_gui_keys: bool,
    input: String,
    history: Vec<String>,
    history_index: Option<usize>,
    draft: String,
    log: VecDeque<String>,
    pending_command: Option<String>,
    /// Sorted, lowercase `.ncs` script stems lazily populated from [`Install`] for `runscript` autocomplete.
    script_names: Vec<String>,
    scripts_indexed: bool,
    /// In-memory clipboard fallback (and isolated test clipboard).
    clipboard: String,
    #[cfg(test)]
    opened_urls: Vec<String>,
    font: Option<Handle<Font>>,
    font_loaded: bool,
    camera: Option<Entity>,
    root: Option<Entity>,
    card: Option<Entity>,
    title: Option<Entity>,
    wiki_button: Option<Entity>,
    wiki_text: Option<Entity>,
    max_button: Option<Entity>,
    max_text: Option<Entity>,
    close_button: Option<Entity>,
    close_text: Option<Entity>,
    divider: Option<Entity>,
    log_text: Option<Entity>,
    prompt_row: Option<Entity>,
    prompt_text: Option<Entity>,
    cursor: Option<Entity>,
    ghost_text: Option<Entity>,
    applied_scale: f32,
    applied_maximized: bool,
}

impl DeveloperConsoleState {
    /// Returns `true` when the developer console is currently open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Returns `true` when the developer console is expanded vertically.
    pub fn is_maximized(&self) -> bool {
        self.maximized
    }

    /// Returns `true` when Scaleform movies should ignore this frame's keyboard and IME input
    /// (while open, and on the exact frame the console opens or closes so the toggle/Esc key
    /// never leaks into menus or text fields).
    pub fn suppresses_gui_keys(&self) -> bool {
        self.suppress_gui_keys
    }

    fn load_font_once(&mut self, install: Option<&Install>, fonts: Option<&mut Assets<Font>>) -> Option<Handle<Font>> {
        if !self.font_loaded {
            self.font_loaded = true;
            if let (Some(install), Some(fonts)) = (install, fonts)
                && let Ok(bytes) = install.0.read(FONT_FILE)
            {
                self.font = Some(fonts.add(Font::from_bytes(bytes)));
            }
        }
        self.font.clone()
    }

    fn ensure_scripts_indexed(&mut self, install: Option<&Install>, install_changed: bool) {
        if self.scripts_indexed && !install_changed {
            return;
        }
        let Some(install) = install else {
            return;
        };
        self.script_names = install
            .0
            .names()
            .filter_map(|name| name.strip_suffix(".ncs").map(str::to_owned))
            .collect();
        self.scripts_indexed = true;
    }

    fn push_log(&mut self, line: impl Into<String>) {
        if self.log.len() >= MAX_LOG_BUFFER {
            self.log.pop_front();
        }
        self.log.push_back(line.into());
    }

    fn record_history(&mut self, line: &str) {
        if self.history.last().map(String::as_str) != Some(line) {
            if self.history.len() >= MAX_HISTORY {
                self.history.remove(0);
            }
            self.history.push(line.to_owned());
        }
        self.history_index = None;
        self.draft.clear();
    }

    fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let next = match self.history_index {
            None => {
                self.draft = self.input.clone();
                self.history.len() - 1
            }
            Some(0) => 0,
            Some(i) => i - 1,
        };
        self.history_index = Some(next);
        self.input = self.history[next].clone();
    }

    fn history_down(&mut self) {
        let Some(idx) = self.history_index else {
            return;
        };
        if idx + 1 >= self.history.len() {
            self.history_index = None;
            self.input = std::mem::take(&mut self.draft);
        } else {
            let next = idx + 1;
            self.history_index = Some(next);
            self.input = self.history[next].clone();
        }
    }

    fn copy_to_clipboard(&mut self, text: &str) {
        self.clipboard = text.to_owned();
        clipboard::set(text);
    }

    fn paste_from_clipboard(&mut self) {
        let text = clipboard::get().unwrap_or_else(|| self.clipboard.clone());
        append_sanitized(&mut self.input, &text);
        self.history_index = None;
    }

    /// Computes the inline ghost suffix shown in faint text after the cursor for the current input.
    fn ghost_suffix(&self) -> String {
        let Some(plan) = analyze_completion(&self.input, &self.script_names) else {
            return String::new();
        };
        if plan.prefix.is_empty() {
            return String::new();
        }
        let Some(&first) = plan.matches.first() else {
            return String::new();
        };
        let suffix = first.get(plan.prefix.len()..).unwrap_or("");
        if suffix.is_empty() {
            if plan.matches.len() == 1 && plan.trailing_space {
                return " ".to_owned();
            }
            return String::new();
        }
        if plan.matches.len() == 1 && plan.trailing_space {
            format!("{suffix} ")
        } else {
            suffix.to_owned()
        }
    }

    /// Accepts the currently displayed inline ghost suggestion (`ArrowRight`).
    fn accept_ghost(&mut self) {
        let suffix = self.ghost_suffix();
        if !suffix.is_empty() {
            append_sanitized(&mut self.input, &suffix);
            self.history_index = None;
        }
    }

    /// Performs shell-style `Tab` completion: completes a unique match, or extends to the longest
    /// common prefix and prints all matching options into the console log when ambiguous.
    fn tab_complete(&mut self) {
        let Some(plan) = analyze_completion(&self.input, &self.script_names) else {
            return;
        };
        match plan.matches.len() {
            0 => {}
            1 => {
                let chosen = plan.matches[0].to_owned();
                let mut completed = String::with_capacity(plan.token_start + chosen.len() + 1);
                completed.push_str(&self.input[..plan.token_start]);
                completed.push_str(&chosen);
                if plan.trailing_space {
                    completed.push(' ');
                }
                self.input = completed;
                self.history_index = None;
            }
            count => {
                let lcp = longest_common_prefix(&plan.matches);
                if lcp.len() > plan.prefix.len() {
                    let mut extended = String::with_capacity(plan.token_start + lcp.len());
                    extended.push_str(&self.input[..plan.token_start]);
                    extended.push_str(&lcp);
                    self.input = extended;
                    self.history_index = None;
                }
                let lines = format_completion_options(&plan.matches, MAX_TAB_OPTIONS_SHOWN, TAB_WRAP_WIDTH);
                for line in lines {
                    self.push_log(line);
                }
                if count > MAX_TAB_OPTIONS_SHOWN {
                    self.push_log(format!(
                        "... and {} more ({count} total)",
                        count - MAX_TAB_OPTIONS_SHOWN
                    ));
                }
            }
        }
    }

    #[cfg(test)]
    fn open_external_url(&mut self, url: &str) {
        self.opened_urls.push(url.to_owned());
    }

    #[cfg(not(test))]
    #[expect(clippy::unused_self, reason = "test build records opened URLs on self")]
    fn open_external_url(&self, url: &str) {
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(url).spawn();

        #[cfg(target_os = "windows")]
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();

        #[cfg(all(unix, not(target_os = "macos")))]
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

struct CompletionPlan<'a> {
    token_start: usize,
    prefix: String,
    matches: Vec<&'a str>,
    trailing_space: bool,
}

fn analyze_completion<'a>(input: &str, script_names: &'a [String]) -> Option<CompletionPlan<'a>> {
    let lead_ws = input.len() - input.trim_start_matches([' ', '\t']).len();
    let trimmed = &input[lead_ws..];
    if trimmed.is_empty() {
        return None;
    }

    if let Some(space_rel) = trimmed.find([' ', '\t']) {
        let cmd = &trimmed[..space_rel];
        if !cmd.eq_ignore_ascii_case("runscript") {
            return None;
        }
        let after_cmd = &trimmed[space_rel..];
        let arg_ws = after_cmd.len() - after_cmd.trim_start_matches([' ', '\t']).len();
        let arg_start = lead_ws + space_rel + arg_ws;
        let arg_rest = &input[arg_start..];
        // Once a space follows the script name, the user is typing script arguments.
        if arg_rest.contains([' ', '\t']) {
            return None;
        }
        let prefix = arg_rest.to_ascii_lowercase();
        let start = script_names.partition_point(|s| s.as_str() < prefix.as_str());
        let matches: Vec<&'a str> = script_names[start..]
            .iter()
            .take_while(|s| s.starts_with(&prefix))
            .map(String::as_str)
            .collect();
        return Some(CompletionPlan {
            token_start: arg_start,
            prefix,
            matches,
            trailing_space: false,
        });
    }

    let prefix = trimmed.to_ascii_lowercase();
    let mut matches = Vec::new();
    let mut trailing_space = false;
    for &(name, wants_space) in BUILTIN_COMMANDS {
        if name.starts_with(&prefix) {
            matches.push(name);
            trailing_space = wants_space;
        }
    }
    Some(CompletionPlan {
        token_start: lead_ws,
        prefix,
        matches,
        trailing_space,
    })
}

fn longest_common_prefix(items: &[&str]) -> String {
    let Some(&first) = items.first() else {
        return String::new();
    };
    let mut end = first.len();
    for &item in &items[1..] {
        end = first
            .char_indices()
            .zip(item.chars())
            .take_while(|&((idx, a), b)| idx < end && a == b)
            .last()
            .map_or(0, |((idx, a), _)| idx + a.len_utf8());
        if end == 0 {
            break;
        }
    }
    first[..end].to_owned()
}

fn format_completion_options(items: &[&str], limit: usize, max_width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for &item in items.iter().take(limit) {
        if current.is_empty() {
            current.push_str(item);
        } else if current.len() + 2 + item.len() <= max_width {
            current.push_str("  ");
            current.push_str(item);
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(item);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Appends printable text to `dst`, collapsing line breaks into single spaces and stripping
/// control characters while respecting [`MAX_INPUT_CHARS`].
fn append_sanitized(dst: &mut String, text: &str) {
    let text = text.trim_end_matches(['\r', '\n']);
    let mut count = dst.chars().count();
    let mut prev_was_break = false;
    for ch in text.chars() {
        if count >= MAX_INPUT_CHARS {
            break;
        }
        if ch == '\r' || ch == '\n' {
            if !prev_was_break && !dst.is_empty() && !dst.ends_with(' ') {
                dst.push(' ');
                count += 1;
            }
            prev_was_break = true;
            continue;
        }
        prev_was_break = false;
        if !ch.is_control() {
            dst.push(ch);
            count += 1;
        }
    }
}

/// Installs the interactive developer console overlay and input handler.
pub struct DeveloperConsolePlugin;

impl Plugin for DeveloperConsolePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DeveloperConsoleConfig>()
            .init_resource::<DeveloperConsoleState>()
            .add_systems(PreUpdate, handle_console_input.after(InputSet::Read))
            .add_systems(
                Update,
                (
                    handle_console_buttons.before(paragon_plugin::ModStage::FrameStep),
                    execute_pending_commands.before(paragon_plugin::ModStage::FrameStep),
                    update_console_overlay.after(paragon_plugin::ModStage::FrameStep),
                ),
            );
    }
}

#[derive(Component)]
struct ConsoleOverlayCamera;

#[derive(Component)]
struct ConsoleOverlayRoot;

#[derive(Component)]
struct ConsoleOverlayCard;

#[derive(Component)]
struct ConsoleOverlayTitle;

#[derive(Component)]
struct ConsoleOverlayWikiButton;

#[derive(Component)]
struct ConsoleOverlayWikiText;

#[derive(Component)]
struct ConsoleOverlayMaxButton;

#[derive(Component)]
struct ConsoleOverlayMaxText;

#[derive(Component)]
struct ConsoleOverlayCloseButton;

#[derive(Component)]
struct ConsoleOverlayCloseText;

#[derive(Component)]
struct ConsoleOverlayDivider;

#[derive(Component)]
struct ConsoleOverlayLog;

#[derive(Component)]
struct ConsoleOverlayPrompt;

#[derive(Component)]
struct ConsoleOverlayCursor;

#[derive(Component)]
struct ConsoleOverlayGhost;

fn open_console(state: &mut DeveloperConsoleState, input_state: Option<&mut InputState>) {
    state.open = true;
    state.suppress_gui_keys = true;
    state.history_index = None;
    state.draft.clear();
    if let Some(input_state) = input_state {
        input_state.modes.push(Group::Console);
    }
}

fn close_console(state: &mut DeveloperConsoleState, input_state: Option<&mut InputState>, suppress_frame: bool) {
    state.open = false;
    state.suppress_gui_keys = suppress_frame;
    state.history_index = None;
    state.draft.clear();
    if let Some(input_state) = input_state {
        input_state.modes.pop(Group::Console);
    }
}

fn handle_console_input(
    config: Res<DeveloperConsoleConfig>,
    mut state: ResMut<DeveloperConsoleState>,
    install: Option<Res<Install>>,
    mut input_state: Option<ResMut<InputState>>,
    keyboard: Option<Res<ButtonInput<KeyCode>>>,
    mut key_messages: Option<MessageReader<KeyMessage>>,
    mut keyboard_events: Option<MessageReader<KeyboardInput>>,
) {
    let open_requested = key_messages
        .as_mut()
        .is_some_and(|reader| reader.read().any(|m| *m == KeyMessage::OpenConsole));

    if !config.enabled {
        if let Some(events) = keyboard_events.as_mut() {
            for _ in events.read() {}
        }
        if state.open {
            close_console(&mut state, input_state.as_deref_mut(), false);
        } else {
            state.suppress_gui_keys = false;
        }
        return;
    }

    if !state.open {
        if let Some(events) = keyboard_events.as_mut() {
            for _ in events.read() {}
        }
        if open_requested {
            let install_changed = install.as_ref().is_some_and(DetectChanges::is_changed);
            state.ensure_scripts_indexed(install.as_deref(), install_changed);
            open_console(&mut state, input_state.as_deref_mut());
        } else {
            state.suppress_gui_keys = false;
        }
        return;
    }

    let install_changed = install.as_ref().is_some_and(DetectChanges::is_changed);
    state.ensure_scripts_indexed(install.as_deref(), install_changed);

    // Console is open: suppress Scaleform keyboard input for the frame and handle editing/submit/close.
    state.suppress_gui_keys = true;
    let shortcut_held = keyboard.as_ref().is_some_and(|kb| {
        kb.any_pressed([
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::SuperLeft,
            KeyCode::SuperRight,
        ])
    });

    let Some(events) = keyboard_events.as_mut() else {
        return;
    };

    for event in events.read() {
        if !event.state.is_pressed() {
            continue;
        }
        match event.key_code {
            KeyCode::Escape => {
                close_console(&mut state, input_state.as_deref_mut(), true);
                break;
            }
            KeyCode::Backquote if !event.repeat && !shortcut_held => {
                close_console(&mut state, input_state.as_deref_mut(), true);
                break;
            }
            KeyCode::Tab if !shortcut_held => {
                state.tab_complete();
            }
            KeyCode::ArrowRight if !shortcut_held => {
                state.accept_ghost();
            }
            KeyCode::KeyC if shortcut_held && !event.repeat => {
                let text = if state.input.is_empty() {
                    state.history.last().cloned()
                } else {
                    Some(state.input.clone())
                };
                if let Some(text) = text {
                    state.copy_to_clipboard(&text);
                }
            }
            KeyCode::KeyX if shortcut_held && !event.repeat => {
                if !state.input.is_empty() {
                    let cut = std::mem::take(&mut state.input);
                    state.copy_to_clipboard(&cut);
                    state.history_index = None;
                }
            }
            KeyCode::KeyV if shortcut_held => {
                state.paste_from_clipboard();
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                let line = std::mem::take(&mut state.input);
                if !line.trim().is_empty() {
                    state.pending_command = Some(line);
                }
                state.history_index = None;
                state.draft.clear();
            }
            KeyCode::Backspace => {
                state.input.pop();
                state.history_index = None;
            }
            KeyCode::ArrowUp => state.history_up(),
            KeyCode::ArrowDown => state.history_down(),
            _ if shortcut_held => {}
            _ => {
                if let Some(text) = &event.text {
                    append_sanitized(&mut state.input, text);
                    state.history_index = None;
                }
            }
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct HeaderButtons<'w, 's> {
    wiki: Query<
        'w,
        's,
        (
            &'static ModInteractive,
            &'static mut BackgroundColor,
            &'static mut BorderColor,
        ),
        (
            With<ConsoleOverlayWikiButton>,
            Without<ConsoleOverlayMaxButton>,
            Without<ConsoleOverlayCloseButton>,
        ),
    >,
    max: Query<
        'w,
        's,
        (
            &'static ModInteractive,
            &'static mut BackgroundColor,
            &'static mut BorderColor,
        ),
        (
            With<ConsoleOverlayMaxButton>,
            Without<ConsoleOverlayWikiButton>,
            Without<ConsoleOverlayCloseButton>,
        ),
    >,
    close: Query<
        'w,
        's,
        (
            &'static ModInteractive,
            &'static mut BackgroundColor,
            &'static mut BorderColor,
        ),
        (
            With<ConsoleOverlayCloseButton>,
            Without<ConsoleOverlayWikiButton>,
            Without<ConsoleOverlayMaxButton>,
        ),
    >,
    wiki_texts: Query<
        'w,
        's,
        &'static mut TextColor,
        (
            With<ConsoleOverlayWikiText>,
            Without<ConsoleOverlayMaxText>,
            Without<ConsoleOverlayCloseText>,
        ),
    >,
    max_texts: Query<
        'w,
        's,
        (&'static mut Text, &'static mut TextColor),
        (
            With<ConsoleOverlayMaxText>,
            Without<ConsoleOverlayWikiText>,
            Without<ConsoleOverlayCloseText>,
        ),
    >,
    close_texts: Query<
        'w,
        's,
        &'static mut TextColor,
        (
            With<ConsoleOverlayCloseText>,
            Without<ConsoleOverlayWikiText>,
            Without<ConsoleOverlayMaxText>,
        ),
    >,
}

fn style_header_button(
    inter: ModInteractive,
    bg: &mut BackgroundColor,
    border: &mut BorderColor,
    idle_text: Color,
    hover_text: Color,
) -> Color {
    let (target_bg, target_border, target_text) = if inter.pressed {
        (BTN_BG_PRESS, BTN_BORDER_HOVER, hover_text)
    } else if inter.hovered {
        (BTN_BG_HOVER, BTN_BORDER_HOVER, hover_text)
    } else {
        (BTN_BG, BTN_BORDER, idle_text)
    };
    if bg.0 != target_bg {
        bg.0 = target_bg;
    }
    let wanted_border = BorderColor::all(target_border);
    if *border != wanted_border {
        *border = wanted_border;
    }
    target_text
}

/// Handles hover feedback and clicks on the header's `Wiki`, `Max`/`Min`, and `X` buttons
/// via Paragon's canonical [`ModInteractive`] pointer hit-testing (`mods::ui_guard`).
fn handle_console_buttons(
    mut state: ResMut<DeveloperConsoleState>,
    mut input_state: Option<ResMut<InputState>>,
    mut buttons: HeaderButtons,
) {
    if !state.open {
        return;
    }

    for (inter, mut bg, mut border) in &mut buttons.wiki {
        if inter.just_clicked {
            state.open_external_url(CONSOLE_WIKI_URL);
        }
        let color = style_header_button(*inter, &mut bg, &mut border, TEXT_LINK, TEXT_LINK_HOVER);
        for mut tc in &mut buttons.wiki_texts {
            if tc.0 != color {
                tc.0 = color;
            }
        }
    }

    for (inter, mut bg, mut border) in &mut buttons.max {
        if inter.just_clicked {
            state.maximized = !state.maximized;
        }
        let color = style_header_button(*inter, &mut bg, &mut border, TEXT_GOLD, TEXT_PROMPT);
        let label = if state.maximized { "Min" } else { "Max" };
        for (mut text, mut tc) in &mut buttons.max_texts {
            if text.0 != label {
                text.0 = label.to_owned();
            }
            if tc.0 != color {
                tc.0 = color;
            }
        }
    }

    for (inter, mut bg, mut border) in &mut buttons.close {
        if inter.just_clicked {
            bg.0 = BTN_BG;
            *border = BorderColor::all(BTN_BORDER);
            for mut tc in &mut buttons.close_texts {
                tc.0 = TEXT_GOLD;
            }
            close_console(&mut state, input_state.as_deref_mut(), true);
            return;
        }
        let color = style_header_button(*inter, &mut bg, &mut border, TEXT_GOLD, TEXT_PROMPT);
        for mut tc in &mut buttons.close_texts {
            if tc.0 != color {
                tc.0 = color;
            }
        }
    }
}

/// Runs a queued console line through [`paragon_core::gui::console_command`] on the live rules world.
fn execute_pending_commands(world: &mut World) {
    let Some(raw) = world
        .get_resource_mut::<DeveloperConsoleState>()
        .and_then(|mut s| s.pending_command.take())
    else {
        return;
    };

    let line = raw.trim().to_owned();
    if line.is_empty() {
        return;
    }

    if line.eq_ignore_ascii_case("clear") {
        if let Some(mut state) = world.get_resource_mut::<DeveloperConsoleState>() {
            state.log.clear();
        }
        return;
    }

    if let Some(mut state) = world.get_resource_mut::<DeveloperConsoleState>() {
        state.record_history(&line);
        state.push_log(format!("> {line}"));
    }

    let execution = crate::scripting::rules::with_game(world, |functions| {
        let result = paragon_core::gui::console_command(&mut functions.game, &line);
        let printed = functions.game.take_printed();
        (result, printed)
    });

    let Some(mut state) = world.get_resource_mut::<DeveloperConsoleState>() else {
        return;
    };

    match execution {
        None => {
            let msg = "No active game session (load or start a game first).";
            info!("console: {line} -> {msg}");
            state.push_log(msg);
        }
        Some((result, printed)) => {
            // Forward any script PrintToLog / PrintString lines emitted during execution,
            // skipping console_execute's own `"console: {line}: {answer}"` echo.
            let echo_prefix = format!("console: {line}: ");
            for printed_line in printed {
                if !printed_line.starts_with(&echo_prefix) {
                    debug!("script: {printed_line}");
                    state.push_log(printed_line);
                }
            }
            match result {
                Ok(answer) => {
                    info!("console: {line} -> {answer}");
                    if !answer.is_empty() {
                        state.push_log(answer);
                    }
                }
                Err(err) => {
                    warn!("console: {line} -> {err}");
                    state.push_log(format!("Error: {err}"));
                }
            }
        }
    }
}

struct SpawnedConsole {
    camera: Entity,
    root: Entity,
    card: Entity,
    title: Entity,
    wiki_button: Entity,
    wiki_text: Entity,
    max_button: Entity,
    max_text: Entity,
    close_button: Entity,
    close_text: Entity,
    divider: Entity,
    log_text: Entity,
    prompt_row: Entity,
    prompt_text: Entity,
    cursor: Entity,
    ghost_text: Entity,
}

fn spawn_console_overlay(
    commands: &mut Commands,
    font: Option<Handle<Font>>,
    scale: f32,
    maximized: bool,
) -> SpawnedConsole {
    let font_source = font.map_or_else(FontSource::default, FontSource::Handle);
    let mut card_entity = Entity::PLACEHOLDER;
    let mut title_entity = Entity::PLACEHOLDER;
    let mut wiki_button_entity = Entity::PLACEHOLDER;
    let mut wiki_text_entity = Entity::PLACEHOLDER;
    let mut max_button_entity = Entity::PLACEHOLDER;
    let mut max_text_entity = Entity::PLACEHOLDER;
    let mut close_button_entity = Entity::PLACEHOLDER;
    let mut close_text_entity = Entity::PLACEHOLDER;
    let mut divider_entity = Entity::PLACEHOLDER;
    let mut log_entity = Entity::PLACEHOLDER;
    let mut prompt_row_entity = Entity::PLACEHOLDER;
    let mut prompt_entity = Entity::PLACEHOLDER;
    let mut cursor_entity = Entity::PLACEHOLDER;
    let mut ghost_entity = Entity::PLACEHOLDER;

    let camera = commands
        .spawn((
            ConsoleOverlayCamera,
            Camera2d,
            bevy::render::view::Msaa::Off,
            Camera {
                order: CONSOLE_CAMERA_ORDER,
                clear_color: ClearColorConfig::None,
                ..default()
            },
        ))
        .id();

    let root = commands
        .spawn((
            ConsoleOverlayRoot,
            bevy::ui::UiTargetCamera(camera),
            GlobalZIndex(CONSOLE_Z_INDEX),
            Pickable::IGNORE,
            root_node(scale, true, maximized),
            Visibility::Inherited,
        ))
        .with_children(|container| {
            card_entity = container
                .spawn((
                    ConsoleOverlayCard,
                    BlocksWorldPointer,
                    card_node(scale, maximized),
                    BackgroundColor(CARD_BG),
                    BorderColor::all(CARD_BORDER),
                ))
                .with_children(|card| {
                    card.spawn((
                        Pickable::IGNORE,
                        Node {
                            display: Display::Flex,
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            width: Val::Percent(100.0),
                            column_gap: Val::Px((12.0 * scale).round()),
                            ..default()
                        },
                    ))
                    .with_children(|header| {
                        title_entity = header
                            .spawn((
                                ConsoleOverlayTitle,
                                Pickable::IGNORE,
                                Text::new("Developer Console"),
                                TextFont {
                                    font: font_source.clone(),
                                    font_size: FontSize::Px((BASE_TITLE_SIZE * scale).round()),
                                    ..default()
                                },
                                TextColor(TEXT_GOLD),
                            ))
                            .id();

                        header
                            .spawn((
                                Pickable::IGNORE,
                                Node {
                                    display: Display::Flex,
                                    flex_direction: FlexDirection::Row,
                                    align_items: AlignItems::Center,
                                    column_gap: Val::Px((8.0 * scale).round()),
                                    ..default()
                                },
                            ))
                            .with_children(|actions| {
                                wiki_button_entity = actions
                                    .spawn((
                                        ConsoleOverlayWikiButton,
                                        GlobalZIndex(CONSOLE_Z_INDEX),
                                        ModInteractive::default(),
                                        header_button_node(scale),
                                        BackgroundColor(BTN_BG),
                                        BorderColor::all(BTN_BORDER),
                                    ))
                                    .with_children(|btn| {
                                        wiki_text_entity = btn
                                            .spawn((
                                                ConsoleOverlayWikiText,
                                                Pickable::IGNORE,
                                                Text::new("Wiki"),
                                                TextFont {
                                                    font: font_source.clone(),
                                                    font_size: FontSize::Px((BASE_BTN_SIZE * scale).round()),
                                                    ..default()
                                                },
                                                TextColor(TEXT_LINK),
                                            ))
                                            .id();
                                    })
                                    .id();

                                max_button_entity = actions
                                    .spawn((
                                        ConsoleOverlayMaxButton,
                                        GlobalZIndex(CONSOLE_Z_INDEX),
                                        ModInteractive::default(),
                                        header_button_node(scale),
                                        BackgroundColor(BTN_BG),
                                        BorderColor::all(BTN_BORDER),
                                    ))
                                    .with_children(|btn| {
                                        max_text_entity = btn
                                            .spawn((
                                                ConsoleOverlayMaxText,
                                                Pickable::IGNORE,
                                                Text::new(if maximized { "Min" } else { "Max" }),
                                                TextFont {
                                                    font: font_source.clone(),
                                                    font_size: FontSize::Px((BASE_BTN_SIZE * scale).round()),
                                                    ..default()
                                                },
                                                TextColor(TEXT_GOLD),
                                            ))
                                            .id();
                                    })
                                    .id();

                                close_button_entity = actions
                                    .spawn((
                                        ConsoleOverlayCloseButton,
                                        GlobalZIndex(CONSOLE_Z_INDEX),
                                        ModInteractive::default(),
                                        header_button_node(scale),
                                        BackgroundColor(BTN_BG),
                                        BorderColor::all(BTN_BORDER),
                                    ))
                                    .with_children(|btn| {
                                        close_text_entity = btn
                                            .spawn((
                                                ConsoleOverlayCloseText,
                                                Pickable::IGNORE,
                                                Text::new("X"),
                                                TextFont {
                                                    font: font_source.clone(),
                                                    font_size: FontSize::Px((BASE_BTN_SIZE * scale).round()),
                                                    ..default()
                                                },
                                                TextColor(TEXT_GOLD),
                                            ))
                                            .id();
                                    })
                                    .id();
                            });
                    });

                    divider_entity = card
                        .spawn((
                            ConsoleOverlayDivider,
                            Pickable::IGNORE,
                            divider_node(scale),
                            BackgroundColor(DIVIDER_COLOR),
                        ))
                        .id();

                    log_entity = card
                        .spawn((
                            ConsoleOverlayLog,
                            Pickable::IGNORE,
                            log_node(maximized),
                            Text::new(""),
                            TextFont {
                                font: font_source.clone(),
                                font_size: FontSize::Px((BASE_BODY_SIZE * scale).round()),
                                ..default()
                            },
                            LineHeight::RelativeToFont(BASE_BODY_LINE_HEIGHT),
                            TextColor(TEXT_GOLD),
                        ))
                        .id();

                    prompt_row_entity = card
                        .spawn((Pickable::IGNORE, prompt_row_node(scale)))
                        .with_children(|row| {
                            prompt_entity = row
                                .spawn((
                                    ConsoleOverlayPrompt,
                                    Pickable::IGNORE,
                                    Text::new("> "),
                                    TextFont {
                                        font: font_source.clone(),
                                        font_size: FontSize::Px((BASE_PROMPT_SIZE * scale).round()),
                                        ..default()
                                    },
                                    LineHeight::RelativeToFont(BASE_BODY_LINE_HEIGHT),
                                    TextColor(TEXT_PROMPT),
                                ))
                                .id();
                            cursor_entity = row
                                .spawn((
                                    ConsoleOverlayCursor,
                                    Pickable::IGNORE,
                                    cursor_node(scale),
                                    BackgroundColor(TEXT_PROMPT),
                                ))
                                .id();
                            ghost_entity = row
                                .spawn((
                                    ConsoleOverlayGhost,
                                    Pickable::IGNORE,
                                    Text::new(""),
                                    TextFont {
                                        font: font_source,
                                        font_size: FontSize::Px((BASE_PROMPT_SIZE * scale).round()),
                                        ..default()
                                    },
                                    LineHeight::RelativeToFont(BASE_BODY_LINE_HEIGHT),
                                    TextColor(TEXT_GHOST),
                                ))
                                .id();
                        })
                        .id();
                })
                .id();
        })
        .id();

    SpawnedConsole {
        camera,
        root,
        card: card_entity,
        title: title_entity,
        wiki_button: wiki_button_entity,
        wiki_text: wiki_text_entity,
        max_button: max_button_entity,
        max_text: max_text_entity,
        close_button: close_button_entity,
        close_text: close_text_entity,
        divider: divider_entity,
        log_text: log_entity,
        prompt_row: prompt_row_entity,
        prompt_text: prompt_entity,
        cursor: cursor_entity,
        ghost_text: ghost_entity,
    }
}

fn root_node(scale: f32, visible: bool, maximized: bool) -> Node {
    Node {
        display: if visible { Display::Flex } else { Display::None },
        position_type: PositionType::Absolute,
        left: Val::Px(0.0),
        right: Val::Px(0.0),
        top: Val::Px(0.0),
        bottom: if maximized { Val::Px(0.0) } else { Val::Auto },
        justify_content: JustifyContent::Center,
        align_items: if maximized {
            AlignItems::Stretch
        } else {
            AlignItems::FlexStart
        },
        padding: UiRect {
            left: Val::Px((BASE_MARGIN_X * scale).round()),
            right: Val::Px((BASE_MARGIN_X * scale).round()),
            top: Val::Px((BASE_MARGIN_TOP * scale).round()),
            bottom: Val::Px(if maximized {
                (BASE_MARGIN_BOTTOM_MAX * scale).round()
            } else {
                0.0
            }),
        },
        ..default()
    }
}

fn card_node(scale: f32, maximized: bool) -> Node {
    Node {
        display: Display::Flex,
        width: Val::Percent(100.0),
        max_width: Val::Px((BASE_MAX_WIDTH * scale).round()),
        height: if maximized { Val::Percent(100.0) } else { Val::Auto },
        flex_direction: FlexDirection::Column,
        padding: UiRect::axes(
            Val::Px((BASE_PAD_X * scale).round()),
            Val::Px((BASE_PAD_Y * scale).round()),
        ),
        border: UiRect::all(Val::Px(1.0)),
        border_radius: BorderRadius::all(Val::Px((BASE_RADIUS * scale).round())),
        ..default()
    }
}

fn log_node(maximized: bool) -> Node {
    Node {
        flex_grow: if maximized { 1.0 } else { 0.0 },
        overflow: Overflow::clip_y(),
        ..default()
    }
}

fn header_button_node(scale: f32) -> Node {
    Node {
        display: Display::Flex,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        padding: UiRect::axes(
            Val::Px((BASE_BTN_PAD_X * scale).round()),
            Val::Px((BASE_BTN_PAD_Y * scale).round()),
        ),
        border: UiRect::all(Val::Px(1.0)),
        border_radius: BorderRadius::all(Val::Px((BASE_BTN_RADIUS * scale).round())),
        ..default()
    }
}

fn divider_node(scale: f32) -> Node {
    Node {
        width: Val::Percent(100.0),
        height: Val::Px(1.0),
        margin: UiRect {
            top: Val::Px((BASE_DIVIDER_TOP * scale).round()),
            bottom: Val::Px((BASE_DIVIDER_BOTTOM * scale).round()),
            ..default()
        },
        ..default()
    }
}

fn prompt_row_node(scale: f32) -> Node {
    Node {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        margin: UiRect::top(Val::Px((BASE_PROMPT_TOP * scale).round())),
        ..default()
    }
}

fn cursor_node(scale: f32) -> Node {
    Node {
        width: Val::Px((BASE_CURSOR_WIDTH * scale).round().max(2.0)),
        height: Val::Px((BASE_CURSOR_HEIGHT * scale).round().max(4.0)),
        margin: UiRect::left(Val::Px((2.0 * scale).round().max(1.0))),
        ..default()
    }
}

/// Computes how many log lines fit cleanly in the console log area for the current window and mode.
fn visible_log_capacity(window: Option<&Window>, scale: f32, maximized: bool) -> usize {
    if !maximized {
        return COMPACT_LOG_LINES;
    }
    let Some(window) = window else {
        return 28;
    };
    let logical_h = window.height();
    let reserved = (BASE_MARGIN_TOP + BASE_MARGIN_BOTTOM_MAX + BASE_PAD_Y * 2.0 + 72.0) * scale;
    let avail = (logical_h - reserved).max(100.0);
    let line_px = (BASE_BODY_SIZE * scale).round() * BASE_BODY_LINE_HEIGHT;
    ((avail / line_px).floor() as usize).clamp(COMPACT_LOG_LINES, MAX_LOG_BUFFER)
}

#[derive(bevy::ecs::system::SystemParam)]
struct ConsoleNodes<'w, 's> {
    cameras: Query<'w, 's, &'static mut Camera, With<ConsoleOverlayCamera>>,
    roots: Query<
        'w,
        's,
        (&'static mut Node, &'static mut Visibility),
        (
            With<ConsoleOverlayRoot>,
            Without<ConsoleOverlayCard>,
            Without<ConsoleOverlayDivider>,
            Without<ConsoleOverlayPrompt>,
            Without<ConsoleOverlayLog>,
            Without<ConsoleOverlayWikiButton>,
            Without<ConsoleOverlayMaxButton>,
            Without<ConsoleOverlayCloseButton>,
        ),
    >,
    layout_nodes: Query<
        'w,
        's,
        &'static mut Node,
        (
            Without<ConsoleOverlayRoot>,
            Without<ConsoleOverlayPrompt>,
            Without<ConsoleOverlayLog>,
        ),
    >,
    fonts: Query<
        'w,
        's,
        &'static mut TextFont,
        (
            Without<ConsoleOverlayLog>,
            Without<ConsoleOverlayPrompt>,
            Without<ConsoleOverlayGhost>,
        ),
    >,
    log_query: Query<
        'w,
        's,
        (&'static mut Text, &'static mut TextFont, &'static mut Node),
        (
            With<ConsoleOverlayLog>,
            Without<ConsoleOverlayPrompt>,
            Without<ConsoleOverlayGhost>,
            Without<ConsoleOverlayRoot>,
        ),
    >,
    prompt_query: Query<
        'w,
        's,
        (&'static mut Text, &'static mut TextFont),
        (
            With<ConsoleOverlayPrompt>,
            Without<ConsoleOverlayLog>,
            Without<ConsoleOverlayGhost>,
        ),
    >,
    ghost_query: Query<
        'w,
        's,
        (&'static mut Text, &'static mut TextFont),
        (
            With<ConsoleOverlayGhost>,
            Without<ConsoleOverlayLog>,
            Without<ConsoleOverlayPrompt>,
        ),
    >,
}

fn update_console_overlay(
    mut commands: Commands,
    mut state: ResMut<DeveloperConsoleState>,
    install: Option<Res<Install>>,
    mut fonts: Option<ResMut<Assets<Font>>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Option<Res<paragon_plugin::gui::UiScale>>,
    mut nodes: ConsoleNodes,
) {
    if !state.open {
        if let Some(camera_entity) = state.camera
            && let Ok(mut camera) = nodes.cameras.get_mut(camera_entity)
        {
            camera.is_active = false;
        }
        if let Some(root_entity) = state.root
            && let Ok((mut node, mut vis)) = nodes.roots.get_mut(root_entity)
        {
            node.display = Display::None;
            *vis = Visibility::Hidden;
        }
        return;
    }

    let window = windows.iter().next();
    let scale = compute_overlay_scale(window, ui_scale.as_deref());
    let maximized = state.maximized;

    if state.root.is_none() {
        let font = state.load_font_once(install.as_deref(), fonts.as_deref_mut());
        let spawned = spawn_console_overlay(&mut commands, font, scale, maximized);
        state.camera = Some(spawned.camera);
        state.root = Some(spawned.root);
        state.card = Some(spawned.card);
        state.title = Some(spawned.title);
        state.wiki_button = Some(spawned.wiki_button);
        state.wiki_text = Some(spawned.wiki_text);
        state.max_button = Some(spawned.max_button);
        state.max_text = Some(spawned.max_text);
        state.close_button = Some(spawned.close_button);
        state.close_text = Some(spawned.close_text);
        state.divider = Some(spawned.divider);
        state.log_text = Some(spawned.log_text);
        state.prompt_row = Some(spawned.prompt_row);
        state.prompt_text = Some(spawned.prompt_text);
        state.cursor = Some(spawned.cursor);
        state.ghost_text = Some(spawned.ghost_text);
        state.applied_scale = scale;
        state.applied_maximized = maximized;
        return;
    }

    if let Some(camera_entity) = state.camera
        && let Ok(mut camera) = nodes.cameras.get_mut(camera_entity)
    {
        camera.is_active = true;
    }
    if let Some(root_entity) = state.root
        && let Ok((mut node, mut vis)) = nodes.roots.get_mut(root_entity)
    {
        let layout_dirty = (state.applied_scale - scale).abs() > 1e-3 || state.applied_maximized != maximized;
        if layout_dirty {
            *node = root_node(scale, true, maximized);
            if let Some(e) = state.card
                && let Ok(mut card) = nodes.layout_nodes.get_mut(e)
            {
                *card = card_node(scale, maximized);
            }
            if let Some(e) = state.divider
                && let Ok(mut divider) = nodes.layout_nodes.get_mut(e)
            {
                *divider = divider_node(scale);
            }
            for e in [state.wiki_button, state.max_button, state.close_button]
                .into_iter()
                .flatten()
            {
                if let Ok(mut btn) = nodes.layout_nodes.get_mut(e) {
                    *btn = header_button_node(scale);
                }
            }
            if let Some(e) = state.title
                && let Ok(mut font) = nodes.fonts.get_mut(e)
            {
                font.font_size = FontSize::Px((BASE_TITLE_SIZE * scale).round());
            }
            for e in [state.wiki_text, state.max_text, state.close_text]
                .into_iter()
                .flatten()
            {
                if let Ok(mut font) = nodes.fonts.get_mut(e) {
                    font.font_size = FontSize::Px((BASE_BTN_SIZE * scale).round());
                }
            }
            if let Some(log_entity) = state.log_text
                && let Ok((_, mut font, mut lnode)) = nodes.log_query.get_mut(log_entity)
            {
                font.font_size = FontSize::Px((BASE_BODY_SIZE * scale).round());
                *lnode = log_node(maximized);
            }
            if let Some(e) = state.prompt_row
                && let Ok(mut row) = nodes.layout_nodes.get_mut(e)
            {
                *row = prompt_row_node(scale);
            }
            if let Some(e) = state.cursor
                && let Ok(mut cursor) = nodes.layout_nodes.get_mut(e)
            {
                *cursor = cursor_node(scale);
            }
            if let Some(prompt_entity) = state.prompt_text
                && let Ok((_, mut font)) = nodes.prompt_query.get_mut(prompt_entity)
            {
                font.font_size = FontSize::Px((BASE_PROMPT_SIZE * scale).round());
            }
            if let Some(ghost_entity) = state.ghost_text
                && let Ok((_, mut font)) = nodes.ghost_query.get_mut(ghost_entity)
            {
                font.font_size = FontSize::Px((BASE_PROMPT_SIZE * scale).round());
            }
            state.applied_scale = scale;
            state.applied_maximized = maximized;
        } else {
            node.display = Display::Flex;
        }
        *vis = Visibility::Inherited;
    }

    let capacity = visible_log_capacity(window, scale, maximized);
    if let Some(log_entity) = state.log_text
        && let Ok((mut text, _, _)) = nodes.log_query.get_mut(log_entity)
    {
        let skip = state.log.len().saturating_sub(capacity);
        let joined = state.log.iter().skip(skip).cloned().collect::<Vec<_>>().join("\n");
        if text.0 != joined {
            text.0 = joined;
        }
    }

    if let Some(prompt_entity) = state.prompt_text
        && let Ok((mut text, _)) = nodes.prompt_query.get_mut(prompt_entity)
    {
        let prompt = format!("> {}", state.input);
        if text.0 != prompt {
            text.0 = prompt;
        }
    }

    if let Some(ghost_entity) = state.ghost_text
        && let Ok((mut text, _)) = nodes.ghost_query.get_mut(ghost_entity)
    {
        let ghost = state.ghost_suffix();
        if text.0 != ghost {
            text.0 = ghost;
        }
    }
}

/// Minimal cross-platform system clipboard helpers (no-op in tests so unit tests stay isolated).
mod clipboard {
    #[cfg(test)]
    pub(super) fn get() -> Option<String> {
        None
    }

    #[cfg(test)]
    pub(super) fn set(_text: &str) {}

    #[cfg(all(target_os = "macos", not(test)))]
    pub(super) fn get() -> Option<String> {
        let output = std::process::Command::new("pbpaste").output().ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    }

    #[cfg(all(target_os = "macos", not(test)))]
    pub(super) fn set(text: &str) {
        use std::io::Write;
        if let Ok(mut child) = std::process::Command::new("pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }

    #[cfg(all(unix, not(target_os = "macos"), not(test)))]
    pub(super) fn get() -> Option<String> {
        for (cmd, args) in [
            ("wl-paste", &["--no-newline"][..]),
            ("xclip", &["-o", "-selection", "clipboard"][..]),
            ("xsel", &["--clipboard", "--output"][..]),
        ] {
            if let Ok(output) = std::process::Command::new(cmd).args(args).output()
                && output.status.success()
            {
                return Some(String::from_utf8_lossy(&output.stdout).into_owned());
            }
        }
        None
    }

    #[cfg(all(unix, not(target_os = "macos"), not(test)))]
    pub(super) fn set(text: &str) {
        use std::io::Write;
        for (cmd, args) in [
            ("wl-copy", &[][..]),
            ("xclip", &["-selection", "clipboard"][..]),
            ("xsel", &["--clipboard", "--input"][..]),
        ] {
            if let Ok(mut child) = std::process::Command::new(cmd)
                .args(args)
                .stdin(std::process::Stdio::piped())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                if child.wait().is_ok_and(|s| s.success()) {
                    return;
                }
            }
        }
    }

    #[cfg(all(windows, not(test)))]
    pub(super) fn get() -> Option<String> {
        use std::ffi::c_void;
        use std::ptr::null_mut;

        const CF_UNICODETEXT: u32 = 13;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn OpenClipboard(hwnd: *mut c_void) -> i32;
            fn CloseClipboard() -> i32;
            fn GetClipboardData(format: u32) -> *mut c_void;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalLock(mem: *mut c_void) -> *mut c_void;
            fn GlobalUnlock(mem: *mut c_void) -> i32;
            fn GlobalSize(mem: *mut c_void) -> usize;
        }

        // SAFETY: standard Win32 clipboard read; lock/unlock and CloseClipboard are always paired.
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return None;
            }
            let result = (|| {
                let handle = GetClipboardData(CF_UNICODETEXT);
                if handle.is_null() {
                    return None;
                }
                let max_units = GlobalSize(handle) / size_of::<u16>();
                if max_units == 0 {
                    return Some(String::new());
                }
                let ptr = GlobalLock(handle).cast::<u16>();
                if ptr.is_null() {
                    return None;
                }
                let units = std::slice::from_raw_parts(ptr, max_units);
                let len = units.iter().position(|&u| u == 0).unwrap_or(max_units);
                let text = String::from_utf16_lossy(&units[..len]);
                GlobalUnlock(handle);
                Some(text)
            })();
            CloseClipboard();
            result
        }
    }

    #[cfg(all(windows, not(test)))]
    pub(super) fn set(text: &str) {
        use std::ffi::c_void;
        use std::ptr::null_mut;

        const CF_UNICODETEXT: u32 = 13;
        const GMEM_MOVEABLE: u32 = 0x0002;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn OpenClipboard(hwnd: *mut c_void) -> i32;
            fn CloseClipboard() -> i32;
            fn EmptyClipboard() -> i32;
            fn SetClipboardData(format: u32, mem: *mut c_void) -> *mut c_void;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
            fn GlobalFree(mem: *mut c_void) -> *mut c_void;
            fn GlobalLock(mem: *mut c_void) -> *mut c_void;
            fn GlobalUnlock(mem: *mut c_void) -> i32;
        }

        let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = units.len() * size_of::<u16>();
        // SAFETY: standard Win32 clipboard write; GlobalFree runs only if Windows rejects ownership.
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return;
            }
            if EmptyClipboard() != 0 {
                let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
                if !handle.is_null() {
                    let ptr = GlobalLock(handle).cast::<u16>();
                    if ptr.is_null() {
                        GlobalFree(handle);
                    } else {
                        std::ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len());
                        GlobalUnlock(handle);
                        if SetClipboardData(CF_UNICODETEXT, handle).is_null() {
                            GlobalFree(handle);
                        }
                    }
                }
            }
            CloseClipboard();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::ButtonState;
    use bevy::input::keyboard::Key;

    fn key_press(key_code: KeyCode, text: Option<&str>) -> KeyboardInput {
        KeyboardInput {
            key_code,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state: ButtonState::Pressed,
            text: text.map(Into::into),
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }

    fn console_app() -> App {
        let mut app = App::new();
        app.init_resource::<InputState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<KeyMessage>()
            .add_message::<KeyboardInput>()
            .add_plugins(DeveloperConsolePlugin);
        app
    }

    #[test]
    fn open_console_ignored_when_disabled_and_opens_with_input_gate_when_enabled() {
        let mut app = console_app();

        // Disabled by default: OpenConsole does nothing and spawns nothing.
        app.world_mut().write_message(KeyMessage::OpenConsole);
        app.update();
        assert!(!app.world().resource::<DeveloperConsoleState>().is_open());
        assert!(!app.world().resource::<DeveloperConsoleState>().suppresses_gui_keys());
        assert!(!app.world().resource::<InputState>().modes.is_pushed(Group::Console));

        // Enable console and send OpenConsole alongside the raw Backquote KeyboardInput.
        app.world_mut().resource_mut::<DeveloperConsoleConfig>().enabled = true;
        app.world_mut().write_message(KeyMessage::OpenConsole);
        app.world_mut().write_message(key_press(KeyCode::Backquote, Some("`")));
        app.update();

        let state = app.world().resource::<DeveloperConsoleState>();
        assert!(state.is_open());
        assert!(state.suppresses_gui_keys());
        assert_eq!(state.input, "", "opening tilde must not leak into input buffer");
        assert!(app.world().resource::<InputState>().modes.is_pushed(Group::Console));

        // Pressing Backquote again closes console and suppresses GUI keys for the closing frame.
        app.world_mut().write_message(key_press(KeyCode::Backquote, Some("`")));
        app.update();
        assert!(!app.world().resource::<DeveloperConsoleState>().is_open());
        assert!(app.world().resource::<DeveloperConsoleState>().suppresses_gui_keys());
        assert!(!app.world().resource::<InputState>().modes.is_pushed(Group::Console));

        // Next idle frame clears GUI key suppression.
        app.update();
        assert!(!app.world().resource::<DeveloperConsoleState>().suppresses_gui_keys());
    }

    #[test]
    fn typing_history_clear_and_escape_close_work_cleanly() {
        let mut app = console_app();
        app.world_mut().resource_mut::<DeveloperConsoleConfig>().enabled = true;
        app.world_mut().write_message(KeyMessage::OpenConsole);
        app.update();

        // Type "addrecipe 12", backspace '2', type '7', submit with Enter.
        for ch in "addrecipe 12".chars() {
            app.world_mut()
                .write_message(key_press(KeyCode::KeyA, Some(&ch.to_string())));
        }
        app.world_mut().write_message(key_press(KeyCode::Backspace, None));
        app.world_mut().write_message(key_press(KeyCode::Digit7, Some("7")));
        app.world_mut().write_message(key_press(KeyCode::Enter, None));
        app.update();

        let state = app.world().resource::<DeveloperConsoleState>();
        assert_eq!(state.input, "");
        assert_eq!(state.history, vec!["addrecipe 17"]);
        assert!(
            state.log.iter().any(|l| l == "> addrecipe 17"),
            "submitted line should appear in log: {:?}",
            state.log
        );
        assert!(
            state.log.iter().any(|l| l.contains("No active game session")),
            "missing rules world should report cleanly: {:?}",
            state.log
        );

        // "CLEAR" (case-insensitive) empties the visible log without adding an entry.
        for ch in "CLEAR".chars() {
            app.world_mut()
                .write_message(key_press(KeyCode::KeyA, Some(&ch.to_string())));
        }
        app.world_mut().write_message(key_press(KeyCode::Enter, None));
        app.update();
        assert!(app.world().resource::<DeveloperConsoleState>().log.is_empty());

        // ArrowUp recalls previous command; ArrowDown returns to empty draft.
        app.world_mut().write_message(key_press(KeyCode::ArrowUp, None));
        app.update();
        assert_eq!(app.world().resource::<DeveloperConsoleState>().input, "addrecipe 17");
        app.world_mut().write_message(key_press(KeyCode::ArrowDown, None));
        app.update();
        assert_eq!(app.world().resource::<DeveloperConsoleState>().input, "");

        // Escape closes console.
        app.world_mut().write_message(key_press(KeyCode::Escape, None));
        app.update();
        assert!(!app.world().resource::<DeveloperConsoleState>().is_open());
        assert!(!app.world().resource::<InputState>().modes.is_pushed(Group::Console));
    }

    #[test]
    fn shell_autocomplete_ghost_and_tab_completion_work_for_commands_and_scripts() {
        let mut app = console_app();
        app.world_mut().resource_mut::<DeveloperConsoleConfig>().enabled = true;
        {
            let mut state = app.world_mut().resource_mut::<DeveloperConsoleState>();
            state.script_names = vec![
                "killallhostiles".to_owned(),
                "pc_immortal".to_owned(),
                "zz_addapproval".to_owned(),
                "zz_addparty".to_owned(),
                "zz_addxp".to_owned(),
                "zz_money".to_owned(),
            ];
            state.scripts_indexed = true;
        }
        app.world_mut().write_message(KeyMessage::OpenConsole);
        app.update();

        // Command-word ghost + Tab completion: "run" -> ghost "script " -> Tab -> "runscript ".
        app.world_mut().resource_mut::<DeveloperConsoleState>().input = "run".to_owned();
        assert_eq!(
            app.world().resource::<DeveloperConsoleState>().ghost_suffix(),
            "script "
        );
        app.world_mut().write_message(key_press(KeyCode::Tab, None));
        app.update();
        assert_eq!(app.world().resource::<DeveloperConsoleState>().input, "runscript ");

        // Ambiguous script prefix: "runscript zz" shows faint suffix "_addapproval";
        // Tab extends to longest common prefix "runscript zz_" and lists all matching options.
        app.world_mut().resource_mut::<DeveloperConsoleState>().input = "runscript zz".to_owned();
        assert_eq!(
            app.world().resource::<DeveloperConsoleState>().ghost_suffix(),
            "_addapproval"
        );
        app.world_mut().write_message(key_press(KeyCode::Tab, None));
        app.update();
        let state = app.world().resource::<DeveloperConsoleState>();
        assert_eq!(state.input, "runscript zz_");
        let joined = state.log.iter().cloned().collect::<Vec<_>>().join(" ");
        for expected in ["zz_addapproval", "zz_addparty", "zz_addxp", "zz_money"] {
            assert!(joined.contains(expected), "missing {expected} in {joined:?}");
        }

        // ArrowRight accepts the faint ghost suggestion directly.
        app.world_mut().write_message(key_press(KeyCode::ArrowRight, None));
        app.update();
        assert_eq!(
            app.world().resource::<DeveloperConsoleState>().input,
            "runscript zz_addapproval"
        );

        // Unique script match: "runscript kill" -> Tab -> "runscript killallhostiles".
        app.world_mut().resource_mut::<DeveloperConsoleState>().input = "runscript kill".to_owned();
        assert_eq!(
            app.world().resource::<DeveloperConsoleState>().ghost_suffix(),
            "allhostiles"
        );
        app.world_mut().write_message(key_press(KeyCode::Tab, None));
        app.update();
        assert_eq!(
            app.world().resource::<DeveloperConsoleState>().input,
            "runscript killallhostiles"
        );
    }

    #[test]
    fn copy_cut_and_paste_shortcuts_handle_clipboard_and_newlines() {
        let mut app = console_app();
        app.world_mut().resource_mut::<DeveloperConsoleConfig>().enabled = true;
        app.world_mut().write_message(KeyMessage::OpenConsole);
        app.update();

        // Seed clipboard with multi-line text and paste via Cmd+V / Ctrl+V.
        app.world_mut().resource_mut::<DeveloperConsoleState>().clipboard = "runscript zz_money\n10000\r\n".to_owned();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::SuperLeft);
        app.world_mut().write_message(key_press(KeyCode::KeyV, Some("v")));
        app.update();
        assert_eq!(
            app.world().resource::<DeveloperConsoleState>().input,
            "runscript zz_money 10000"
        );

        // Cut via Cmd+X copies to clipboard and clears input.
        app.world_mut().write_message(key_press(KeyCode::KeyX, Some("x")));
        app.update();
        assert_eq!(app.world().resource::<DeveloperConsoleState>().input, "");
        assert_eq!(
            app.world().resource::<DeveloperConsoleState>().clipboard,
            "runscript zz_money 10000"
        );

        // Paste back via Ctrl+V.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::SuperLeft);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ControlLeft);
        app.world_mut().write_message(key_press(KeyCode::KeyV, Some("v")));
        app.update();
        assert_eq!(
            app.world().resource::<DeveloperConsoleState>().input,
            "runscript zz_money 10000"
        );

        // Copy via Ctrl+C updates clipboard without modifying input.
        app.world_mut().resource_mut::<DeveloperConsoleState>().input = "runscript pc_immortal".to_owned();
        app.world_mut().write_message(key_press(KeyCode::KeyC, Some("c")));
        app.update();
        assert_eq!(
            app.world().resource::<DeveloperConsoleState>().clipboard,
            "runscript pc_immortal"
        );
    }

    #[test]
    fn wiki_maximize_and_close_buttons_work_cleanly() {
        let mut app = console_app();
        app.world_mut().resource_mut::<DeveloperConsoleConfig>().enabled = true;
        app.world_mut().write_message(KeyMessage::OpenConsole);
        app.update();

        let (wiki_btn, max_btn, close_btn, log_text) = {
            let state = app.world().resource::<DeveloperConsoleState>();
            (
                state.wiki_button.expect("Wiki button spawned"),
                state.max_button.expect("Max button spawned"),
                state.close_button.expect("Close button spawned"),
                state.log_text.expect("Log text spawned"),
            )
        };

        // Seed 20 log lines so compact mode displays 10 and maximized mode reveals all 20.
        {
            let mut state = app.world_mut().resource_mut::<DeveloperConsoleState>();
            for i in 1..=20 {
                state.push_log(format!("line {i}"));
            }
        }
        app.update();
        assert_eq!(app.world().get::<Text>(log_text).unwrap().0.lines().count(), 10);

        // Click Wiki button -> opens wiki URL, keeps console open.
        app.world_mut()
            .get_mut::<ModInteractive>(wiki_btn)
            .unwrap()
            .just_clicked = true;
        app.update();
        app.world_mut()
            .get_mut::<ModInteractive>(wiki_btn)
            .unwrap()
            .just_clicked = false;
        assert_eq!(
            app.world().resource::<DeveloperConsoleState>().opened_urls,
            vec![CONSOLE_WIKI_URL]
        );
        assert!(app.world().resource::<DeveloperConsoleState>().is_open());

        // Click Max button -> expands vertically and reveals buffered log lines.
        app.world_mut().get_mut::<ModInteractive>(max_btn).unwrap().just_clicked = true;
        app.update();
        app.world_mut().get_mut::<ModInteractive>(max_btn).unwrap().just_clicked = false;
        assert!(app.world().resource::<DeveloperConsoleState>().is_maximized());
        assert_eq!(app.world().get::<Text>(log_text).unwrap().0.lines().count(), 20);

        // Click X close button -> closes console and pops Group::Console.
        app.world_mut()
            .get_mut::<ModInteractive>(close_btn)
            .unwrap()
            .just_clicked = true;
        app.update();
        assert!(!app.world().resource::<DeveloperConsoleState>().is_open());
        assert!(!app.world().resource::<InputState>().modes.is_pushed(Group::Console));
    }

    #[test]
    fn disabling_console_while_open_closes_and_pops_input_mode() {
        let mut app = console_app();
        app.world_mut().resource_mut::<DeveloperConsoleConfig>().enabled = true;
        app.world_mut().write_message(KeyMessage::OpenConsole);
        app.update();
        assert!(app.world().resource::<DeveloperConsoleState>().is_open());

        app.world_mut().resource_mut::<DeveloperConsoleConfig>().enabled = false;
        app.update();
        assert!(!app.world().resource::<DeveloperConsoleState>().is_open());
        assert!(!app.world().resource::<DeveloperConsoleState>().suppresses_gui_keys());
        assert!(!app.world().resource::<InputState>().modes.is_pushed(Group::Console));
    }

    #[test]
    fn console_executes_addrecipe_and_runscript_against_live_rules_world() {
        use paragon_core::scripting::machine::{Op, Script};
        use paragon_core::scripting::value::Value;
        use std::sync::Arc;

        let mut app = console_app();
        let rules = paragon_core::world::World::default();
        crate::scripting::rules::rules_into(app.world_mut(), rules);
        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon_console_test"), None, None).unwrap();
        app.insert_resource(Install(Arc::new(install)));

        let script = Script::assemble(
            "zz_test_ping",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::String("hello from script".into())),
                Op::Action {
                    command: paragon_core::scripting::commands::names::PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        app.insert_resource(crate::scripting::ScriptCache::holding(script));

        app.world_mut().resource_mut::<DeveloperConsoleConfig>().enabled = true;
        app.world_mut().write_message(KeyMessage::OpenConsole);
        app.update();

        // Execute addrecipe 42
        for ch in "addrecipe 42".chars() {
            app.world_mut()
                .write_message(key_press(KeyCode::KeyA, Some(&ch.to_string())));
        }
        app.world_mut().write_message(key_press(KeyCode::Enter, None));
        app.update();

        {
            let state = app.world().resource::<DeveloperConsoleState>();
            assert!(
                state.log.iter().any(|l| l == "Added recipe 42"),
                "expected Added recipe 42 in {:?}",
                state.log
            );
            let rules = crate::scripting::rules::rules(app.world());
            assert!(rules.party_recipes().contains(&42));
        }

        // Execute runscript zz_test_ping
        for ch in "runscript zz_test_ping".chars() {
            app.world_mut()
                .write_message(key_press(KeyCode::KeyA, Some(&ch.to_string())));
        }
        app.world_mut().write_message(key_press(KeyCode::Enter, None));
        app.update();

        let state = app.world().resource::<DeveloperConsoleState>();
        assert!(
            state.log.iter().any(|l| l == "hello from script"),
            "expected script print output in {:?}",
            state.log
        );
        assert!(
            state.log.iter().any(|l| l == "Success"),
            "expected Success in {:?}",
            state.log
        );
    }
}
