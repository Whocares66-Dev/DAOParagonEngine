//! Flash-HTML formatting helpers for the **Detailed stats** tooltip breakdowns.

use paragon_types::constants::{class, property};

use crate::i18n;
use crate::tables::properties;
use crate::world::game::Data;

use super::breakdown::{ContributionKind, StatBreakdown};
use super::props::EPSILON;
pub(crate) use super::props::{PROP_ATTACK_SPEED, PROP_FATIGUE, PROP_RANGED_AIM_SPEED};

/// Exact 11pt `Dragon Text` (`nogard_text.ttf`) horizontal advance in pixels for numeric and unit characters, used to
/// compute per-row decimal/ones-digit aligned `<textformat tabstops='...'>` positions.
fn numeric_glyph_px(ch: char) -> f32 {
    match ch {
        ' ' => 3.5,
        '1' => 4.05,
        '3' | '5' | '7' | '8' | '-' => 5.05,
        '0' | '2' | '4' | '6' | '9' | '+' => 6.05,
        '.' => 3.05,
        '%' => 7.05,
        's' | '°' | '/' => 4.5,
        'm' => 8.5,
        _ => 5.5,
    }
}

/// Splits a formatted numeric value (e.g. `"41.5"`, `"30"`, `"2.5m"`, `"35°"`, `"17.54/s"`, `"53.76 / 4s"`,
/// `"58.88 / 4.05s"`, `"+25"`, `"-10%"`, `"10s"`) into its `(integer_part, suffix_part)` around the decimal point
/// (or before any trailing unit/period suffix `%`/`s`/`m`/`°`/`/s`/` / Ns`), so all rows in a section align cleanly
/// on their decimal point / ones digit.
fn split_numeric_value(plain: &str) -> Option<(&str, &str)> {
    let num_end = if let Some(idx) = plain.find(" / ") {
        let body = plain[idx + 3..].strip_suffix('s')?;
        if body.is_empty() || !body.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return None;
        }
        idx
    } else if plain.ends_with("/s") {
        plain.len() - 2
    } else if plain.ends_with('°') {
        plain.len() - '°'.len_utf8()
    } else if plain.ends_with(['%', 's', 'm']) {
        plain.len() - 1
    } else {
        plain.len()
    };
    let num_part = &plain[..num_end];
    let mut has_digit = false;
    let mut seen_dot = false;
    for (idx, ch) in num_part.char_indices() {
        if ch.is_ascii_digit() {
            has_digit = true;
        } else if matches!(ch, '+' | '-') && idx == 0 {
            continue;
        } else if ch == '.' && !seen_dot {
            seen_dot = true;
        } else {
            return None;
        }
    }
    if !has_digit {
        return None;
    }
    if let Some(dot) = num_part.find('.') {
        Some((&plain[..dot], &plain[dot..]))
    } else {
        Some((num_part, &plain[num_part.len()..]))
    }
}

/// Measured 11pt `Dragon Text` (`nogard_text.ttf`) horizontal advance for a digit immediately preceding `'.'` when
/// Flash kerning is enabled (`kerning="1"` in `tooltips.gfx`; `abilities.gfx` uses `kerning="0"` so it uses unkerned
/// `numeric_glyph_px`).
fn digit_before_dot_px(ch: char) -> f32 {
    match ch {
        '1' => 4.00,
        '5' | '9' => 4.05,
        '3' | '6' | '8' => 5.05,
        '7' => 3.00,
        '0' | '2' | '4' => 6.05,
        other => numeric_glyph_px(other),
    }
}

/// Pixel width of `int_part` using measured 11pt `Dragon Text` (`nogard_text.ttf`) glyph advances, applying
/// digit-period kerning only on movies with `kerning="1"` (`Dark` / `DarkWide` `tooltips.gfx`).
fn numeric_prefix_px(int_part: &str, before_dot: bool, use_kerning: bool) -> f32 {
    if !before_dot || !use_kerning {
        return int_part.chars().map(numeric_glyph_px).sum();
    }
    let mut chars = int_part.chars().peekable();
    let mut sum = 0.0_f32;
    while let Some(ch) = chars.next() {
        sum += if chars.peek().is_none() {
            digit_before_dot_px(ch)
        } else {
            numeric_glyph_px(ch)
        };
    }
    sum
}

/// Estimates pixel width of an HTML label (ignoring `<...>` tags) for `theme`'s font size (`~6.4px/unit` on 11pt
/// `tooltips.gfx`; `~7.6px/unit` on the larger font used in `abilities.gfx` / `levelup.gfx`).
fn estimate_label_px(label_html: &str, theme: TooltipTheme) -> f32 {
    let mut in_tag = false;
    let mut units = 0.0_f32;
    for ch in label_html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => units += char_width_units(ch),
            _ => {}
        }
    }
    units * theme.px_per_unit()
}

/// Computes the tab stop (pixels) that places a formatted numeric string so its decimal point (or units right edge for
/// integer-only columns) aligns vertically across every row of a stat breakdown.
fn decimal_aligned_tab_stop(plain_value: &str, decimals: usize, percent: bool, theme: TooltipTheme) -> f32 {
    let right_edge_px = theme.right_edge_px();
    let num_scale = theme.num_scale();
    let suffix_px = if decimals > 0 {
        // Reserve room for `.` + `decimals` wide digits (`6.05` each) + optional `%`.
        (3.05 + (decimals as f32) * 6.05 + if percent { 7.05 } else { 0.0 }) * num_scale
    } else if percent {
        7.05 * num_scale
    } else {
        0.0
    };
    let anchor_x = right_edge_px - suffix_px;
    let use_kerning = matches!(theme, TooltipTheme::Dark);
    let prefix_px: f32 = if let Some((before_dot, _)) = plain_value.split_once('.') {
        numeric_prefix_px(before_dot, true, use_kerning) * num_scale
    } else {
        numeric_prefix_px(plain_value.trim_end_matches('%'), false, use_kerning) * num_scale
    };
    (anchor_x - prefix_px).max(theme.min_value_stop_px())
}

/// Background theme and column width budget:
/// - `Dark`: DAO's `200px` `FloatingTooltip` (`quickbar.gfx`, `portraits.gfx`, `characterrecord.gfx`, `inventory.gfx`)
///   with bright green/red deltas and `#CEB874` warm gold text.
/// - `Parchment`: light parchment panels (`abilities.gfx` `351px`, `levelup.gfx` `347px`, `chargen.gfx` `250px`) with
///   DAO's unmet-requirement crimson (`#990000`), matching deep forest green (`#1E6B24`), and a wider label column so
///   longer stat names like `Combat Stamina Regen` display in full without ellipses.
/// - `ConsolePanel`: dark console cards (`gp_abilities.gfx`, `gp_levelup.gfx`, `gp_chargen.gfx`, `335px`) authored at
///   `18pt` (`1.5×` PC's `12pt` parchment body font) with `#CEB874` warm gold text, bright green/red deltas,
///   `<font size='20'>` section headers, and the console's own `img://abilities_IB2` header divider.
/// - `ConsolePopup`: the same look in `gp_popuplayer.gfx`'s details box (`582px`, `16pt`), which the character record and
///   the radial menu open, so names that a card has no room for show in full.
/// - `ConsoleItem`: the same look in `gp_popuplayer.gfx`'s item box (`321px`, `16pt`), for Inspect and Compare.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TooltipTheme {
    #[default]
    Dark,
    Parchment,
    ConsolePanel,
    ConsolePopup,
    ConsoleItem,
}

impl TooltipTheme {
    /// The theme of the text a console movie asks for: that of the box it is shown in.
    pub fn of_console_movie(movie: &str) -> Self {
        match movie.to_ascii_lowercase().as_str() {
            "tooltips" => Self::Dark,
            "characterrecord" | "radialquickbar" | "battlemenu" => Self::ConsolePopup,
            "popuplayer" => Self::ConsoleItem,
            _ => Self::ConsolePanel,
        }
    }

    /// Whether the text is on one of the console's dark screens.
    pub(crate) const fn is_console(self) -> bool {
        matches!(self, Self::ConsolePanel | Self::ConsolePopup | Self::ConsoleItem)
    }

    /// Pixels to a unit of `char_width_units` at the body font's size.
    const fn px_per_unit(self) -> f32 {
        match self {
            Self::Dark => 6.4,
            Self::Parchment => 7.6,
            Self::ConsolePanel => 11.4,
            Self::ConsolePopup | Self::ConsoleItem => 11.4 * 16.0 / 18.0,
        }
    }

    /// The body font's size against `Dark`'s, which the digits' widths are measured at.
    const fn num_scale(self) -> f32 {
        self.px_per_unit() / Self::Dark.px_per_unit()
    }

    /// The point size of a console section's header: the item box's own is 18pt, the others' 20pt and up.
    const fn console_header_size(self) -> u8 {
        if matches!(self, Self::ConsoleItem) { 18 } else { 20 }
    }

    const fn good_color(self) -> &'static str {
        match self {
            Self::Dark | Self::ConsolePanel | Self::ConsolePopup | Self::ConsoleItem => "#6BE06B",
            Self::Parchment => "#1E6B24",
        }
    }

    const fn bad_color(self) -> &'static str {
        match self {
            Self::Dark | Self::ConsolePanel | Self::ConsolePopup | Self::ConsoleItem => "#E05555",
            Self::Parchment => "#990000",
        }
    }

    /// Explicit base text color for dark floating tooltips and dark console cards (`#CEB874`, matching `tooltips.gfx`
    /// and `gp_abilities.gfx`'s native `DefineEditText` color) so appended sections never inherit green `<font>`
    /// styling from inventory `"Use: ..."` descriptions.
    const fn base_text_color(self) -> Option<&'static str> {
        match self {
            Self::Dark | Self::ConsolePanel | Self::ConsolePopup | Self::ConsoleItem => Some("#CEB874"),
            Self::Parchment => None,
        }
    }

    const fn right_edge_px(self) -> f32 {
        match self {
            Self::Dark => 186.0,
            Self::Parchment | Self::ConsolePanel => 315.0,
            Self::ConsolePopup => 560.0,
            Self::ConsoleItem => 300.0,
        }
    }

    const fn min_value_stop_px(self) -> f32 {
        match self {
            Self::Dark => 136.0,
            Self::Parchment => 255.0,
            Self::ConsolePanel | Self::ConsolePopup | Self::ConsoleItem => 220.0,
        }
    }

    const fn default_tab_stop_px(self) -> f32 {
        match self {
            Self::Dark => 150.0,
            Self::Parchment => 270.0,
            Self::ConsolePanel => 250.0,
            Self::ConsolePopup => 440.0,
            Self::ConsoleItem => 230.0,
        }
    }

    const fn max_label_units(self) -> f32 {
        match self {
            Self::Dark => 20.5,
            Self::Parchment => 36.0,
            Self::ConsolePanel => 21.5,
            Self::ConsolePopup => 41.0,
            Self::ConsoleItem => 22.5,
        }
    }
}

/// Escapes HTML tag brackets in dynamic item, ability, and property names.
///
/// Ampersands are intentionally left unescaped: DAO's `abilities.gfx` escapes `&` -> `&amp;` itself before assigning
/// `TextField.htmlText` (so pre-escaping `&` would double-escape to literal `&amp;`), while Ruffle's HTML parser keeps
/// bare `&` intact (`allow_dangling_amp = true`) on dark tooltips.
pub(crate) fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Estimates proportional display width in average-glyph units for 11pt `Dragon Text`.
fn char_width_units(ch: char) -> f32 {
    match ch {
        'i' | 'l' | 'I' | 'j' | 't' | 'f' | 'r' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' | ' ' | '(' | ')' => 0.55,
        'M' | 'W' | 'm' | 'w' | 'G' | 'O' | 'Q' | 'D' | 'H' | 'N' => 1.3,
        'A'..='Z' => 1.1,
        _ => 0.95,
    }
}

/// Truncates a plain-text label with `"..."` if its estimated width would cross `TAB_STOP_PX`.
pub(crate) fn truncate_label(text: &str, max_units: f32) -> String {
    let total: f32 = text.chars().map(char_width_units).sum();
    if total <= max_units {
        return text.to_owned();
    }
    let budget = (max_units - 1.7).max(4.0);
    let mut width = 0.0_f32;
    let mut cut = 0;
    for (idx, ch) in text.char_indices() {
        let w = char_width_units(ch);
        if width + w > budget {
            break;
        }
        width += w;
        cut = idx + ch.len_utf8();
    }
    let trimmed = text[..cut].trim_end();
    format!("{trimmed}...")
}

/// Formats a float cleanly with up to two fractional digits, stripping trailing zeroes and `-0`.
pub(crate) fn format_num(value: f32) -> String {
    let clean = if value.abs() < 0.005 { 0.0 } else { value };
    let rounded = (clean * 100.0).round() / 100.0;
    if (rounded.fract()).abs() < 0.005 {
        format!("{}", rounded.round() as i64)
    } else if ((rounded * 10.0).fract()).abs() < 0.05 {
        format!("{rounded:.1}")
    } else {
        format!("{rounded:.2}")
    }
}

/// Formats a float with a fixed number of fractional digits (`0`, `1`, or `2`) for aligned table columns.
fn format_num_fixed(value: f32, decimals: usize) -> String {
    let clean = if value.abs() < 0.005 { 0.0 } else { value };
    match decimals {
        0 => format!("{}", clean.round() as i64),
        1 => format!("{clean:.1}"),
        _ => format!("{clean:.2}"),
    }
}

/// Formats a signed delta (`+16.5`, `-5`, `+10%`, `-20%`).
pub(crate) fn format_signed(value: f32, percent: bool) -> String {
    let clean = if value.abs() < 0.005 { 0.0 } else { value };
    let sign = if clean >= 0.0 { "+" } else { "-" };
    let mag = format_num(clean.abs());
    if percent {
        format!("{sign}{mag}%")
    } else {
        format!("{sign}{mag}")
    }
}

/// Formats a signed delta with fixed decimal precision (`+13.12`, `+2.00`, `-5`).
fn format_signed_fixed(value: f32, percent: bool, decimals: usize) -> String {
    let clean = if value.abs() < 0.005 { 0.0 } else { value };
    let sign = if clean >= 0.0 { "+" } else { "-" };
    let mag = format_num_fixed(clean.abs(), decimals);
    if percent {
        format!("{sign}{mag}%")
    } else {
        format!("{sign}{mag}")
    }
}

/// Formats an unsigned or plain total with fixed decimal precision (`34.60`, `27.5%`).
fn format_total_fixed(value: f32, percent: bool, decimals: usize) -> String {
    let num = format_num_fixed(value, decimals);
    if percent { format!("{num}%") } else { num }
}

/// Minimum decimal precision (`0`, `1`, or `2`) needed to represent all values in a breakdown without rounding loss.
fn breakdown_decimals(breakdown: &StatBreakdown) -> usize {
    let scale = |v: f32| {
        if breakdown.property == PROP_ATTACK_SPEED {
            attack_speed_pct(v)
        } else {
            v
        }
    };
    let mut vals = Vec::with_capacity(breakdown.contributions.len() * 2 + 3);
    if breakdown.base.abs() >= 0.005 {
        vals.push(scale(breakdown.base));
    }
    for c in &breakdown.contributions {
        vals.push(scale(c.amount));
        if let Some(b) = c.bonus {
            vals.push(scale(b));
        }
    }
    vals.push(scale(breakdown.total));
    if let Some(raw) = breakdown.clamped_from {
        vals.push(scale(raw));
    }
    let mut decimals = 0usize;
    for v in vals {
        let rounded = (v * 100.0).round() / 100.0;
        if rounded.fract().abs() >= 0.005 {
            if (rounded * 10.0).fract().abs() >= 0.05 {
                return 2;
            }
            decimals = decimals.max(1);
        }
    }
    decimals
}

/// Whether `property` is displayed as a percentage value.
pub(crate) fn is_percent_property(property: i32) -> bool {
    matches!(property, 16 | 21 | 23 | 31 | 41 | 42..=46 | 48 | 51 | 52 | 54..=59)
}

/// Whether a positive change to `property` is detrimental (e.g. Fatigue, Ranged Aim Speed delay).
pub(crate) fn positive_is_bad(property: i32) -> bool {
    matches!(property, PROP_FATIGUE | PROP_RANGED_AIM_SPEED)
}

/// Resolves the localized display name of `property` for a specific creature, mapping DAO's shared Mana/Stamina
/// properties (`8`, `29`, `30`) to `"Mana"` for Mages (`class == 2`) and `"Stamina"` for Warriors/Rogues/other.
pub(crate) fn property_name_for_creature(
    world: &crate::world::World,
    tables: &dyn Data,
    creature: Option<u32>,
    property: i32,
) -> String {
    let is_mage = creature
        .map(|c| {
            world
                .property(c, property::CURRENT_CLASS, crate::world::properties::TOTAL)
                .round() as i32
        })
        .filter(|&cls| cls > 0)
        .map(|cls| cls == class::WIZARD);
    match (property, is_mage) {
        (8, Some(true)) => return i18n::tr("Mana").into_owned(),
        (8, Some(false)) => return i18n::tr("Stamina").into_owned(),
        (8, None) => return i18n::tr("Mana / Stamina").into_owned(),
        (29, Some(true)) => return i18n::tr("Mana regen").into_owned(),
        (29, Some(false)) => return i18n::tr("Stamina regen").into_owned(),
        (30, Some(true)) => return i18n::tr("Combat mana regen").into_owned(),
        (30, Some(false)) => return i18n::tr("Combat stamina regen").into_owned(),
        _ => {}
    }
    property_name(tables, property)
}

/// Resolves the localized display name of `property`, stripping `<percent/>` placeholders, normalizing `Regeneration`
/// properties to sentence-case `regen` (see `dev/DETAILED_STATS.md`), and falling back to `properties.gda`'s `Stat`
/// column.
pub(crate) fn property_name(tables: &dyn Data, property: i32) -> String {
    if property == PROP_ATTACK_SPEED {
        return i18n::tr("Attack speed").into_owned();
    }
    if property == 8 {
        return i18n::tr("Mana / Stamina").into_owned();
    }
    if property == 14 {
        return i18n::tr("Health regen").into_owned();
    }
    if property == 28 {
        return i18n::tr("Combat health regen").into_owned();
    }
    if property == 29 {
        return i18n::tr("Stamina regen").into_owned();
    }
    if property == 30 {
        return i18n::tr("Combat stamina regen").into_owned();
    }
    if property == super::props::PROP_THREAT_DECREASE_RATE {
        return i18n::tr("Threat decrease rate").into_owned();
    }
    if property == 51 {
        return i18n::tr("Healing received").into_owned();
    }
    if property == 54 {
        return i18n::tr("Critical damage").into_owned();
    }
    let str_id = properties::name_str_id(tables, property);
    if str_id > 0
        && let Some(raw) = tables.string(str_id)
    {
        let cleaned = raw
            .replace(": <percent/>", "")
            .replace("<percent/>", "")
            .replace(" Regeneration", " regen")
            .replace(" regeneration", " regen")
            .replace("Regeneration", "Regen")
            .replace("regeneration", "regen");
        let cleaned = cleaned.trim();
        let cleaned = if matches!(property, 32 | 33) {
            cleaned.strip_suffix(" check").unwrap_or(cleaned)
        } else {
            cleaned
        };
        if !cleaned.is_empty() {
            return cleaned.to_owned();
        }
    }
    let stat = properties::stat(tables, property);
    if !stat.is_empty() {
        return stat.replace('_', " ");
    }
    let id_str = property.to_string();
    i18n::trf("Property #{0}", &[&id_str])
}

/// Converts DAO's fractional attack-duration modifier (`AttackSpeedModifier`, property 31, where swing duration scales
/// by `1 + raw_delta`, clamped at `0.5`) into true attack-speed percentage change (`1 / (1 + raw_delta) - 1`), rounded
/// to one decimal place (e.g. Haste `-0.25` -> `0.75x` swing time -> `+33.3%` attack speed; Precise Striking `+0.10` ->
/// `-9.1%`).
fn attack_speed_pct(raw_delta: f32) -> f32 {
    let duration_mult = (1.0 + raw_delta).max(0.5);
    (((1.0 / duration_mult) - 1.0) * 1000.0).round() / 10.0
}

/// Converts a raw `(property, delta)` modifier into `(display_value, is_good)` handling `AttackSpeedModifier`'s
/// attack-duration convention (`-0.25` -> `+33.3%`, `+0.10` -> `-9.1%`) and `Ranged Aim Speed`'s seconds unit
/// (`+0.8s`, `-1s`).
pub(crate) fn format_property_delta(property: i32, raw_delta: f32) -> (String, bool) {
    if property == PROP_ATTACK_SPEED {
        let pct = attack_speed_pct(raw_delta);
        return (format_signed(pct, true), pct >= 0.0);
    }
    if property == PROP_RANGED_AIM_SPEED {
        return (format!("{}s", format_signed(raw_delta, false)), raw_delta <= 0.0);
    }
    let percent = is_percent_property(property);
    let good = if positive_is_bad(property) {
        raw_delta <= 0.0
    } else {
        raw_delta >= 0.0
    };
    (format_signed(raw_delta, percent), good)
}

/// Fixed-precision variant of [`format_property_delta`] for aligned stat breakdowns.
fn format_property_delta_fixed(property: i32, raw_delta: f32, decimals: usize) -> (String, bool) {
    if property == PROP_ATTACK_SPEED {
        let pct = attack_speed_pct(raw_delta);
        return (format_signed_fixed(pct, true, decimals), pct >= 0.0);
    }
    if property == PROP_RANGED_AIM_SPEED {
        return (
            format!("{}s", format_signed_fixed(raw_delta, false, decimals)),
            raw_delta <= 0.0,
        );
    }
    let percent = is_percent_property(property);
    let good = if positive_is_bad(property) {
        raw_delta <= 0.0
    } else {
        raw_delta >= 0.0
    };
    (format_signed_fixed(raw_delta, percent, decimals), good)
}

/// Wraps a formatted delta string in green (beneficial) or red (detrimental) HTML font tags tuned for `theme`.
pub(crate) fn colored_delta(text: &str, good: bool, theme: TooltipTheme) -> String {
    let color = if good { theme.good_color() } else { theme.bad_color() };
    format!("<font color='{color}'>{text}</font>")
}

/// Formats a label + optional parenthetical tag in the movie's default text color, truncating the label if needed so
/// the combined text fits cleanly to the left of `theme`'s value column without colliding with the value.
pub(crate) fn format_row_label(label: &str, detail: Option<&str>, theme: TooltipTheme) -> String {
    let max_units = theme.max_label_units();
    match detail {
        Some(tag) if !tag.is_empty() => {
            let suffix_units: f32 = tag.chars().map(char_width_units).sum::<f32>() + 1.8;
            let name_budget = (max_units - suffix_units).max(8.0);
            let name = truncate_label(label, name_budget);
            format!("{} ({})", escape_html(&name), escape_html(tag))
        }
        _ => escape_html(&truncate_label(label, max_units)),
    }
}

struct SectionColumns {
    num_scale: f32,
    use_kerning: bool,
    min_gap: f32,
    anchor_x: f32,
    text_stop: f32,
}

impl SectionColumns {
    fn measure<'a>(rows: impl Iterator<Item = &'a (String, String, String)>, theme: TooltipTheme) -> Self {
        let num_scale = theme.num_scale();
        let use_kerning = matches!(theme, TooltipTheme::Dark);
        let min_gap = match theme {
            TooltipTheme::Dark => 10.0,
            TooltipTheme::Parchment => 18.0,
            _ => 20.0,
        };
        let mut max_label_px = 0.0_f32;
        let mut max_int_px = 0.0_f32;
        let mut max_suffix_px = 0.0_f32;
        let mut max_text_val_px = 0.0_f32;
        for (label, value_html, plain) in rows {
            if value_html.is_empty() {
                continue;
            }
            max_label_px = max_label_px.max(estimate_label_px(label, theme));
            if let Some((int_part, suffix)) = split_numeric_value(plain) {
                max_int_px =
                    max_int_px.max(numeric_prefix_px(int_part, suffix.starts_with('.'), use_kerning) * num_scale);
                let suf_px: f32 = suffix.chars().map(numeric_glyph_px).sum::<f32>() * num_scale;
                max_suffix_px = max_suffix_px.max(suf_px);
            } else {
                max_text_val_px = max_text_val_px.max(estimate_label_px(plain, theme));
            }
        }

        let max_anchor = theme.right_edge_px() - max_suffix_px;
        let anchor_x = match theme {
            TooltipTheme::Dark => {
                let content_anchor = (max_label_px + 20.0 + max_int_px).max(100.0);
                content_anchor.min(max_anchor)
            }
            TooltipTheme::Parchment => {
                let content_anchor = (max_label_px + 30.0 + max_int_px).max(110.0);
                content_anchor.min(max_anchor)
            }
            _ => {
                let content_anchor = (max_label_px + 30.0 + max_int_px).max(150.0);
                content_anchor.min(max_anchor)
            }
        };
        let text_stop = (anchor_x - max_text_val_px.min(max_int_px))
            .max(
                max_label_px
                    + match theme {
                        TooltipTheme::Dark => 16.0,
                        TooltipTheme::Parchment => 24.0,
                        _ => 20.0,
                    },
            )
            .min(theme.default_tab_stop_px());

        Self {
            num_scale,
            use_kerning,
            min_gap,
            anchor_x,
            text_stop,
        }
    }
}

/// Renders a two-column Flash-HTML section (`<textformat tabstops='...'>`) with a divider rule beneath the title,
/// content-fitted column spacing, and decimal / ones-digit alignment across every numeric row.
///
/// Each row is `(label_html, value_html, plain_value)`. Group-header rows (empty `value_html`) render full-width.
pub(crate) fn format_section_html(title: &str, rows: &[(String, String, String)], theme: TooltipTheme) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let cols = SectionColumns::measure(rows.iter(), theme);
    format_section_with_columns(title, rows, &cols, theme)
}

/// Renders multiple titled two-column sections sharing one common column alignment so numbers and text values line up
/// vertically across `Effects (Self)`, `Effects (Target)`, `Effects (Other Enemies)`, etc.
pub(crate) fn format_sections_html(
    sections: &[(String, Vec<(String, String, String)>)],
    theme: TooltipTheme,
) -> String {
    if sections.iter().all(|(_, rows)| rows.is_empty()) {
        return String::new();
    }
    let cols = SectionColumns::measure(sections.iter().flat_map(|(_, rows)| rows.iter()), theme);
    let mut out = String::new();
    for (title, rows) in sections {
        if !rows.is_empty() {
            out.push_str(&format_section_with_columns(title, rows, &cols, theme));
        }
    }
    out
}

fn format_section_with_columns(
    title: &str,
    rows: &[(String, String, String)],
    cols: &SectionColumns,
    theme: TooltipTheme,
) -> String {
    let localized_title = i18n::tr(title);
    let base_color = theme.base_text_color();
    let mut out = match (theme, base_color) {
        (TooltipTheme::Dark, Some(color)) => format!(
            "<br><br><font size='12' color='{color}'>{}</font><br><img src='tooltip_linebreak' align='baseline' vspace='8'/><br>",
            escape_html(&localized_title)
        ),
        (TooltipTheme::Dark, None) => format!(
            "<br><br><font size='12'>{}</font><br><img src='tooltip_linebreak' align='baseline' vspace='8'/><br>",
            escape_html(&localized_title)
        ),
        (TooltipTheme::Parchment, _) => format!(
            "<br><br><font size='14'>{}</font><br><img src='parchment_linebreak' align='baseline' vspace='5'/><br>",
            escape_html(&localized_title)
        ),
        (console, _) => format!(
            "<br><br><font size='{}' color='#CEB874'>{}</font><br><img src='img://abilities_IB2' align='baseline' vspace='5'/><br>",
            console.console_header_size(),
            escape_html(&localized_title)
        ),
    };
    for (idx, (label, value_html, plain)) in rows.iter().enumerate() {
        if idx > 0 {
            out.push_str("<br>");
        }
        if value_html.is_empty() {
            if label.is_empty() {
                // Blank spacer line (the `<br>` separator above + next row's `<br>` produce one empty line).
            } else if let Some(color) = base_color {
                out.push_str(&format!("<font color='{color}'>{label}</font>"));
            } else {
                out.push_str(label);
            }
        } else {
            let label_px = estimate_label_px(label, theme);
            let stop = if let Some((int_part, suffix)) = split_numeric_value(plain) {
                let int_px = numeric_prefix_px(int_part, suffix.starts_with('.'), cols.use_kerning) * cols.num_scale;
                let suf_px: f32 = suffix.chars().map(numeric_glyph_px).sum::<f32>() * cols.num_scale;
                let max_stop = (theme.right_edge_px() - int_px - suf_px).max(label_px + cols.min_gap);
                (cols.anchor_x - int_px).min(max_stop).max(label_px + cols.min_gap)
            } else {
                let val_px = estimate_label_px(plain, theme);
                let max_stop = (theme.right_edge_px() - val_px).max(label_px + cols.min_gap);
                cols.text_stop.min(max_stop).max(label_px + cols.min_gap)
            };
            if let Some(color) = base_color {
                out.push_str(&format!(
                    "<textformat tabstops='{stop:.1}'><font color='{color}'>{label}\t{value_html}</font></textformat>"
                ));
            } else {
                out.push_str(&format!(
                    "<textformat tabstops='{stop:.1}'>{label}\t{value_html}</textformat>"
                ));
            }
        }
    }
    out
}

/// Renders a live [`StatBreakdown`] as a clean, sorted, decimal-aligned two-column HTML breakdown titled `"Breakdown"`
/// for dark tooltips, or an empty string when there are no modifiers beyond `Base`.
pub fn format_stat_breakdown_html(breakdown: &StatBreakdown) -> String {
    format_stat_breakdown_titled_html("Breakdown", breakdown, TooltipTheme::Dark)
}

/// Computes the display string for a [`StatBreakdown`]'s total and whether it is boosted above (`Some(true)`),
/// penalized below (`Some(false)`), or unchanged (`None`) relative to its unboosted baseline (`base` plus any
/// neutral `Base` / `EquipmentBase` entries; for penalty stats like Fatigue where higher is worse, armor's
/// `EquipmentBase` is itself a penalty rather than a neutral baseline).
pub(crate) fn breakdown_header_total(breakdown: &StatBreakdown) -> (String, Option<bool>) {
    let text = if breakdown.property == PROP_ATTACK_SPEED {
        format!("{}%", format_num(attack_speed_pct(breakdown.total)))
    } else if breakdown.is_percent {
        format!("{}%", format_num(breakdown.total))
    } else {
        format_num(breakdown.total)
    };
    let lower_is_better = breakdown.property == PROP_ATTACK_SPEED || positive_is_bad(breakdown.property);
    let baseline = breakdown.base
        + breakdown
            .contributions
            .iter()
            .filter(|c| {
                c.amount >= 0.0
                    && (c.kind == ContributionKind::Base
                        || (!lower_is_better && c.kind == ContributionKind::EquipmentBase))
            })
            .map(|c| c.amount)
            .sum::<f32>();
    let delta = breakdown.total - baseline;
    let tone = if delta.abs() < 0.005 {
        None
    } else if lower_is_better {
        Some(delta < 0.0)
    } else {
        Some(delta > 0.0)
    };
    (text, tone)
}

/// Renders a live [`StatBreakdown`]'s decimal-aligned rows without a section header, returning
/// `Some(rows_html)` when there are modifiers beyond `Base` (or whenever `include_base_only` is `true` and at least
/// one row exists).
pub(crate) fn format_stat_breakdown_inline_html(breakdown: &StatBreakdown, theme: TooltipTheme) -> Option<String> {
    format_stat_breakdown_rows_html(breakdown, theme, false)
}

fn format_stat_breakdown_rows_html(
    breakdown: &StatBreakdown,
    theme: TooltipTheme,
    include_base_only: bool,
) -> Option<String> {
    if !include_base_only && !breakdown.has_modifiers() {
        return None;
    }

    let percent = breakdown.is_percent;
    let decimals = breakdown_decimals(breakdown);
    let fmt_total = |v: f32| {
        if breakdown.property == PROP_ATTACK_SPEED {
            format_total_fixed(attack_speed_pct(v), true, decimals)
        } else {
            format_total_fixed(v, percent, decimals)
        }
    };
    let mut body_rows: Vec<(String, String, String)> = Vec::with_capacity(breakdown.contributions.len() * 2 + 1);

    if breakdown.base.abs() >= EPSILON {
        let base_display = fmt_total(breakdown.base);
        body_rows.push((i18n::tr("Base").into_owned(), base_display.clone(), base_display));
    }

    for entry in &breakdown.contributions {
        let label = format_row_label(&entry.label, entry.detail.as_deref(), theme);
        if matches!(entry.kind, ContributionKind::Base | ContributionKind::EquipmentBase) && entry.amount >= 0.0 {
            let val = fmt_total(entry.amount);
            body_rows.push((label, val.clone(), val));
        } else {
            let (val, good) = format_property_delta_fixed(breakdown.property, entry.amount, decimals);
            body_rows.push((label, colored_delta(&val, good, theme), val));
        }
        if let Some(bonus) = entry.bonus {
            let (bval, bgood) = format_property_delta_fixed(breakdown.property, bonus, decimals);
            let bonus_lbl = format!("  {}", i18n::tr("Bonus"));
            body_rows.push((bonus_lbl, colored_delta(&bval, bgood, theme), bval));
        }
    }

    if body_rows.is_empty() && breakdown.clamped_from.is_none() {
        return None;
    }

    if let Some(raw) = breakdown.clamped_from {
        let raw_text = fmt_total(raw);
        body_rows.push((i18n::tr("Uncapped").into_owned(), raw_text.clone(), raw_text));
    }

    let console_cols = theme
        .is_console()
        .then(|| SectionColumns::measure(body_rows.iter(), theme));
    let append_row = |out: &mut String, label: &str, value_html: &str, plain: &str| {
        let stop = if let Some(cols) = &console_cols {
            let label_px = estimate_label_px(label, theme);
            if let Some((int_part, suffix)) = split_numeric_value(plain) {
                let int_px = numeric_prefix_px(int_part, suffix.starts_with('.'), cols.use_kerning) * cols.num_scale;
                let suf_px: f32 = suffix.chars().map(numeric_glyph_px).sum::<f32>() * cols.num_scale;
                let max_stop = (theme.right_edge_px() - int_px - suf_px).max(label_px + cols.min_gap);
                (cols.anchor_x - int_px).min(max_stop).max(label_px + cols.min_gap)
            } else {
                let val_px = estimate_label_px(plain, theme);
                let max_stop = (theme.right_edge_px() - val_px).max(label_px + cols.min_gap);
                cols.text_stop.min(max_stop).max(label_px + cols.min_gap)
            }
        } else {
            decimal_aligned_tab_stop(plain, decimals, percent, theme)
        };
        out.push_str(&format!(
            "<textformat tabstops='{stop:.1}'>{label}\t{value_html}</textformat>"
        ));
    };

    let mut rows_html = String::new();
    for (idx, (label, val_html, plain)) in body_rows.iter().enumerate() {
        if idx > 0 {
            rows_html.push_str("<br>");
        }
        append_row(&mut rows_html, label, val_html, plain);
    }
    Some(rows_html)
}

/// Renders a live [`StatBreakdown`] with a custom title (e.g. `"Breakdown"`, `"Melee critical chance"`,
/// `"Armor penetration"`), matching DAO's tooltip header style (`<font size='12'>` + `tooltip_linebreak` divider
/// below the title) and decimal-aligned values.
///
/// Returns an empty string when `breakdown` has nothing beyond `Base` (`!breakdown.has_modifiers()`).
pub fn format_stat_breakdown_titled_html(title: &str, breakdown: &StatBreakdown, theme: TooltipTheme) -> String {
    format_stat_breakdown_section_html(title, breakdown, theme, false)
}

/// Like [`format_stat_breakdown_titled_html`], but also renders when only `Base` / `EquipmentBase` rows exist
/// (e.g. `Missile deflection (52)` -> `Defense 52` under the Defense tooltip).
pub(crate) fn format_stat_breakdown_titled_always_html(
    title: &str,
    breakdown: &StatBreakdown,
    theme: TooltipTheme,
) -> String {
    format_stat_breakdown_section_html(title, breakdown, theme, true)
}

/// Formats a stat breakdown header's trailing ` (total)` unit so Ruffle lays out the parentheses and value as one
/// indivisible span across all locales (never leaving an orphaned `(` on the previous line or splitting after a
/// leading minus sign).
///
/// Placing the separating space inside the `<font color='...'>` tag prevents a trailing space on the preceding title
/// span from advancing Ruffle's layout cursor past `max_bounds`, which would otherwise force the first character (`(`)
/// of the next span onto the overflowing line before wrapping.
fn format_header_total_suffix(total_escaped: &str, tone: Option<bool>, theme: TooltipTheme) -> String {
    // Ruffle breaks after ASCII `'-'` in SWF >= 8 (`find_allowed_breaks`); use en-dash `–` (present in every DAO
    // localized `Dragon Text`/`Nogard` font library and `tooltips.gfx`) so negative totals like `(–21%)` stay intact.
    let unbroken = if let Some(rest) = total_escaped.strip_prefix('-') {
        format!("\u{2013}{rest}")
    } else {
        total_escaped.to_owned()
    };
    let unit = format!(" ({unbroken})");
    match tone {
        Some(good) => colored_delta(&unit, good, theme),
        None => unit,
    }
}

fn format_stat_breakdown_section_html(
    title: &str,
    breakdown: &StatBreakdown,
    theme: TooltipTheme,
    include_base_only: bool,
) -> String {
    let Some(rows_html) = format_stat_breakdown_rows_html(breakdown, theme, include_base_only) else {
        return String::new();
    };
    let (header_total, tone) = breakdown_header_total(breakdown);
    let total_suffix = format_header_total_suffix(&escape_html(&header_total), tone, theme);
    let localized_title = i18n::tr(title);
    let escaped_title = escape_html(localized_title.trim_end());
    let base_color = theme.base_text_color();
    match (theme, base_color) {
        (console, _) if console.is_console() => format!(
            "<br><br><font size='20' color='#CEB874'>{escaped_title}{total_suffix}</font><br><img src='img://abilities_IB2' align='baseline' vspace='5'/><br>{rows_html}",
        ),
        (_, Some(color)) => format!(
            "<br><br><font size='14' color='{color}'>{escaped_title}{total_suffix}</font><br><img src='tooltip_linebreak' align='baseline' vspace='8'/><br>{rows_html}",
        ),
        (_, None) => format!(
            "<br><br><font size='14'>{escaped_title}{total_suffix}</font><br><img src='tooltip_linebreak' align='baseline' vspace='8'/><br>{rows_html}",
        ),
    }
}

/// Strips HTML tags from a string for plain-text inspection.
fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Strips a trailing DAO numeric math parenthetical such as ` (46 + 6)` or ` (46 <font color='...'>+ 6</font>)` from
/// inside `<header>...</header>`, while preserving non-numeric qualifiers like `(main hand)` or `(offhand)`.
fn strip_header_math_parens(hdr_body: &str) -> &str {
    let trimmed = hdr_body.trim_end();
    if trimmed.ends_with(')')
        && let Some((prefix, inside_with_close)) = trimmed.rsplit_once(" (")
    {
        let inside = &inside_with_close[..inside_with_close.len() - 1];
        let plain = strip_html_tags(inside);
        let first = plain.trim().chars().next();
        if first.is_some_and(|c| c.is_ascii_digit() || matches!(c, '+' | '-')) {
            return prefix.trim_end();
        }
    }
    hdr_body
}

/// Returns `true` when `before_tag` (after stripping HTML tags) is empty or contains only a raw numeric/math summary
/// such as `characterrecord.gfx`'s attribute `14 + 2` header prefix.
fn is_empty_or_numeric_prefix(before_tag: &str) -> bool {
    let plain = strip_html_tags(before_tag);
    plain
        .trim()
        .chars()
        .all(|c| c.is_ascii_digit() || c.is_whitespace() || matches!(c, '+' | '-' | '.' | '%' | '(' | ')' | '/'))
}

/// Collapses `gp_characterrecord.gfx`'s wide multi-space separator (`"Mana    (45 / 146)"`) to a single space
/// (`"Mana (45 / 146)"`).
pub fn normalize_console_examine_header(header: &str) -> String {
    if let Some((prefix, rest)) = header.rsplit_once("  (") {
        format!("{} ({rest}", prefix.trim_end())
    } else {
        header.to_owned()
    }
}

/// Returns `true` when `header` already carries a current/max ratio parenthetical like `"Mana (45 / 146)"`.
fn header_has_ratio_parens(header: &str) -> bool {
    let trimmed = header.trim_end();
    if trimmed.ends_with(')')
        && let Some((_, inside_with_close)) = trimmed.rsplit_once(" (")
    {
        let inside = &inside_with_close[..inside_with_close.len() - 1];
        return strip_html_tags(inside).contains('/');
    }
    false
}

/// Finalizes `GUIPopupLayer.ExamineHeader` and `GUIPopupLayer.ExamineText` for console Character Record / inspect
/// popups (`gp_popuplayer.gfx`), mirroring [`deduplicate_breakdown_summary_lines`] for PC `tooltips.gfx`:
/// - Collapses `gp_characterrecord.gfx`'s 4-space `"    ("` header gap to a single space.
/// - Hoists `<paragon-total title='...' value='...' tone='...'/>` into `ExamineHeader` as `Stat (total)` (stripping
///   `(base + bonus)` math while preserving `(current / max)` ratios like `Mana (45 / 146)`).
/// - Strips redundant leading numeric prefixes (`14 + 2`) and leading blank lines from `ExamineText`, plus any
///   duplicate trailing `StatName: value` summary lines.
pub fn finalize_console_examine(header: Option<&str>, text: &str) -> (Option<String>, String) {
    const TOTAL_OPEN: &str = "<paragon-total ";
    const TOTAL_CLOSE: &str = "/>";

    let mut updated_header = header.map(normalize_console_examine_header);
    let cleaned_text = if let Some(start) = text.find(TOTAL_OPEN)
        && let Some(rel_end) = text[start + TOTAL_OPEN.len()..].find(TOTAL_CLOSE)
    {
        let attrs = &text[start + TOTAL_OPEN.len()..start + TOTAL_OPEN.len() + rel_end];
        let after_tag = &text[start + TOTAL_OPEN.len() + rel_end + TOTAL_CLOSE.len()..];
        let before_tag = &text[..start];
        let attr = |key: &str| -> Option<&str> {
            let pat = format!("{key}='");
            let s = attrs.find(&pat)? + pat.len();
            let e = attrs[s..].find('\'')?;
            Some(&attrs[s..s + e])
        };
        if let Some(total) = attr("value") {
            let tone = match attr("tone") {
                Some("good") => Some(true),
                Some("bad") => Some(false),
                _ => None,
            };
            let total_suffix = format_header_total_suffix(total, tone, TooltipTheme::ConsolePopup);
            if let Some(hdr) = updated_header.as_deref()
                && !hdr.is_empty()
                && !header_has_ratio_parens(hdr)
            {
                updated_header = Some(
                    if attr("replace-header") == Some("1")
                        && let Some(title) = attr("title")
                        && !title.is_empty()
                    {
                        format!("{}{total_suffix}", title.trim_end())
                    } else {
                        let hdr_clean = strip_header_math_parens(hdr).trim_end();
                        format!("{hdr_clean}{total_suffix}")
                    },
                );
            }
        }
        if is_empty_or_numeric_prefix(before_tag) {
            let mut rest = after_tag;
            loop {
                let trimmed = rest.trim_start();
                if let Some(after_br) = trimmed
                    .strip_prefix("<br>")
                    .or_else(|| trimmed.strip_prefix("<BR>"))
                    .or_else(|| trimmed.strip_prefix("<br/>"))
                {
                    rest = after_br;
                } else {
                    break;
                }
            }
            rest.trim_start().to_owned()
        } else {
            format!("{before_tag}{after_tag}")
        }
    } else {
        text.to_owned()
    };

    let deduped = deduplicate_breakdown_summary_lines(&cleaned_text);
    (updated_header, deduped)
}

/// Finalizes a `FloatingTooltip` HTML string before sending it to `tooltips.gfx`:
/// 1. Hoists any inline `<paragon-total title='...' value='...' tone='good'|'bad'/>` marker emitted by a primary
///    stat tooltip into `<header>Stat (total)</header>` — stripping DAO's `(base + bonus)` math from existing headers
///    (e.g. `Defense (46 + 6)` -> `Defense (52)`) and synthesizing a native `<header>` for attributes (`14 + 2`) and
///    resistances that ship without one.
/// 2. Strips redundant trailing `StatName: value` summary lines appended by `characterrecord.gfx` (e.g.
///    `Melee critical chance: 11.20%`, `Armor penetration: 8`, `Missile deflection: 52`) when the tooltip already
///    contains a full breakdown section titled `StatName (...)`.
pub fn deduplicate_breakdown_summary_lines(tooltip: &str) -> String {
    const TOTAL_OPEN: &str = "<paragon-total ";
    const TOTAL_CLOSE: &str = "/>";
    const TITLE_CLOSES: &[&str] = &[
        "</font><br><img src='tooltip_linebreak'",
        "</font><br><img src='img://abilities_IB2'",
    ];
    const ROW_CLOSE: &str = "</textformat>";

    let owned;
    let working = if let Some(start) = tooltip.find(TOTAL_OPEN)
        && let Some(rel_end) = tooltip[start + TOTAL_OPEN.len()..].find(TOTAL_CLOSE)
    {
        let attrs = &tooltip[start + TOTAL_OPEN.len()..start + TOTAL_OPEN.len() + rel_end];
        let after_tag = &tooltip[start + TOTAL_OPEN.len() + rel_end + TOTAL_CLOSE.len()..];
        let before_tag = &tooltip[..start];
        let attr = |key: &str| -> Option<&str> {
            let pat = format!("{key}='");
            let s = attrs.find(&pat)? + pat.len();
            let e = attrs[s..].find('\'')?;
            Some(&attrs[s..s + e])
        };
        if let Some(total) = attr("value") {
            let tone = match attr("tone") {
                Some("good") => Some(true),
                Some("bad") => Some(false),
                _ => None,
            };
            let total_suffix = format_header_total_suffix(total, tone, TooltipTheme::Dark);
            if let Some(hdr_close) = before_tag.rfind("</header>") {
                if attr("replace-header") == Some("1")
                    && let Some(title) = attr("title")
                    && !title.is_empty()
                    && let Some(hdr_open) = before_tag[..hdr_close].rfind("<header>")
                {
                    owned = format!(
                        "{}<header>{}{total_suffix}{}{after_tag}",
                        &before_tag[..hdr_open],
                        title.trim_end(),
                        &before_tag[hdr_close..]
                    );
                } else {
                    let hdr_clean = strip_header_math_parens(&before_tag[..hdr_close]).trim_end();
                    owned = format!("{hdr_clean}{total_suffix}{}{after_tag}", &before_tag[hdr_close..]);
                }
            } else if let Some(title) = attr("title")
                && !title.is_empty()
                && is_empty_or_numeric_prefix(before_tag)
            {
                owned = format!("<header>{}{total_suffix}</header>{after_tag}", title.trim_end());
            } else {
                owned = format!("{before_tag}{after_tag}");
            }
        } else {
            owned = format!("{before_tag}{after_tag}");
        }
        owned.as_str()
    } else {
        tooltip
    };

    let mut titles: Vec<String> = Vec::new();
    for &title_close in TITLE_CLOSES {
        let mut scan = working;
        while let Some(close) = scan.find(title_close) {
            let before_close = &scan[..close];
            if let Some(font_start) = before_close.rfind("<font size='")
                && let Some(rel_gt) = before_close[font_start..].find('>')
            {
                let inner = &before_close[font_start + rel_gt + 1..];
                // Strip any inner `<font color='...'>...</font>` wrapping the parenthesized total.
                let mut stripped = String::with_capacity(inner.len());
                let mut in_tag = false;
                for ch in inner.chars() {
                    match ch {
                        '<' => in_tag = true,
                        '>' => in_tag = false,
                        _ if !in_tag => stripped.push(ch),
                        _ => {}
                    }
                }
                let raw_title = stripped.trim();
                // Breakdown headers include the total in parens (`Melee critical chance (11.2%)`); strip that trailing
                // parenthetical total so we match `characterrecord.gfx`'s `Melee critical chance: 11.20%` summary line.
                let title = if raw_title.ends_with(')')
                    && let Some((base, _)) = raw_title.rsplit_once(" (")
                {
                    base.trim()
                } else {
                    raw_title
                };
                let breakdown_localized = i18n::tr("Breakdown");
                if !title.is_empty()
                    && !title.eq_ignore_ascii_case("Breakdown")
                    && title.to_lowercase() != breakdown_localized.to_lowercase()
                {
                    titles.push(title.to_owned());
                }
            }
            scan = &scan[close + title_close.len()..];
        }
    }
    if titles.is_empty() {
        return working.to_owned();
    }

    let Some(last_row_end) = working.rfind(ROW_CLOSE) else {
        return working.to_owned();
    };
    let tail_start = last_row_end + ROW_CLOSE.len();
    let tail = &working[tail_start..];
    if tail.trim().is_empty() {
        return working.to_owned();
    }

    // Split trailing summary lines across `\r\n`, `\n`, or `<br>` separators.
    let normalized = tail.replace("\r\n", "\n").replace("<br>", "\n").replace("<BR>", "\n");
    let mut kept: Vec<&str> = Vec::new();
    let mut removed_any = false;
    for raw_line in normalized.split('\n') {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let trimmed_lower = trimmed.to_lowercase();
        let is_duplicate = titles.iter().any(|title| {
            let title_lower = title.to_lowercase();
            trimmed_lower
                .strip_prefix(&title_lower)
                .is_some_and(|rest| rest.trim_start().starts_with(':'))
        });
        if is_duplicate {
            removed_any = true;
        } else {
            kept.push(trimmed);
        }
    }

    if !removed_any {
        return working.to_owned();
    }
    let head = &working[..tail_start];
    if kept.is_empty() {
        head.to_owned()
    } else {
        format!("{head}<br><br>{}", kept.join("<br>"))
    }
}
