//! Flash-HTML formatting helpers for the **Detailed stats** tooltip breakdowns.

use paragon_types::constants::{class, property};

use crate::i18n;
use crate::tables::properties;
use crate::world::game::Data;

use super::breakdown::{ContributionKind, StatBreakdown};
use super::props::{
    EPSILON, PROP_ATTACK_SPEED, PROP_COMBAT_HEALTH_REGEN, PROP_COMBAT_STAMINA_REGEN, PROP_CRIT_DAMAGE,
    PROP_DAMAGE_BONUS_ELECTRICITY, PROP_DAMAGE_TAKEN, PROP_DISPLACEMENT, PROP_FATIGUE, PROP_HEALTH_REGEN,
    PROP_MENTAL_RESISTANCE, PROP_PHYSICAL_RESISTANCE, PROP_RANGED_AIM_SPEED, PROP_RES_FIRE, PROP_RES_SPIRIT,
    PROP_SPELL_RESISTANCE, PROP_STAMINA_REGEN, PROP_THREAT_DECREASE_RATE,
};

/// `properties.gda` row 48 (`Ranged_Critical_Chance` / flanking/dodge pct) & 51 (`Healing_Effect_Received`).
const PROP_HEALING_RECEIVED: i32 = 51;
const PROP_STUN_KNOCKDOWN_DODGE: i32 = 48;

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

/// Parses a leading `[+-]?\d+(?:\.\d+)?` from `s`, returning `(int_end, num_end)` byte offsets.
fn parse_leading_number(s: &str, allow_sign: bool) -> Option<(usize, usize)> {
    let bytes = s.as_bytes();
    let mut i = if allow_sign && bytes.first().is_some_and(|&b| matches!(b, b'+' | b'-')) {
        1
    } else {
        0
    };
    let digit_start = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if i == digit_start {
        return None;
    }
    let int_end = i;
    if bytes.get(i) == Some(&b'.') {
        let frac_start = i + 1;
        let mut j = frac_start;
        while bytes.get(j).is_some_and(u8::is_ascii_digit) {
            j += 1;
        }
        if j == frac_start {
            return None;
        }
        i = j;
    }
    Some((int_end, i))
}

/// Strips one optional trailing unit (`"/s"`, `'°'`, `'%'`, `'s'`, `'m'`, `'x'`) immediately following a number.
fn strip_numeric_unit(s: &str) -> (&str, bool) {
    if let Some(rest) = s.strip_prefix("/s") {
        (rest, true)
    } else if let Some(rest) = s.strip_prefix('°') {
        (rest, true)
    } else if let Some(rest) = s.strip_prefix(['%', 's', 'm', 'x']) {
        (rest, true)
    } else {
        (s, false)
    }
}

/// Splits a formatted numeric value (e.g. `"41.5"`, `"30"`, `"2.5m"`, `"35°"`, `"17.54/s"`, `"53.76 / 4s"`,
/// `"58.88 / 4.05s"`, `"+25"`, `"-10%"`, `"10s"`, `"+5m (15m)"`, `"+2 (+10 Spellpower)"`, `"0.3x (up from 0.2x)"`,
/// `"+5-10"`, `"1.5-4s"`, `"50% / 25%"`) into its `(integer_part, suffix_part)` around the decimal point (or before
/// any trailing unit/period/range/parenthetical suffix), so all numeric rows in a section align cleanly on their
/// decimal point / ones digit while prose values (`"2x critical hit"`, `"50% weapon damage"`) stay text-aligned.
pub(crate) fn split_numeric_value(plain: &str) -> Option<(&str, &str)> {
    let (int_end, num_end) = parse_leading_number(plain, true)?;
    let unit_slice = &plain[num_end..];
    let (after_unit, had_unit) = strip_numeric_unit(unit_slice);

    let valid_tail = if after_unit.is_empty() {
        true
    } else if let Some(rhs) = after_unit.strip_prefix(" / ") {
        // Periodic interval (`58.88 / 4.05s`, `+5 / 4s`) or paired numeric ratio (`50% / 25%`).
        !unit_slice.starts_with("/s")
            && parse_leading_number(rhs, false).is_some_and(|(_, end)| {
                let (rem, rhs_unit) = strip_numeric_unit(&rhs[end..]);
                rem.is_empty() && rhs_unit
            })
    } else if let Some(rhs) = after_unit.strip_prefix('-') {
        // Numeric range (`+5-10`, `1.5-4s`): unsigned upper bound + optional unit.
        !had_unit
            && parse_leading_number(rhs, false).is_some_and(|(_, end)| strip_numeric_unit(&rhs[end..]).0.is_empty())
    } else if let Some(inner) = after_unit.strip_prefix(" (").and_then(|s| s.strip_suffix(')')) {
        // Trailing parenthetical qualifier (`+5m (15m)`, `+2 (+10 Spellpower)`, `0.3x (up from 0.2x)`).
        !inner.is_empty() && !inner.contains(['(', ')'])
    } else {
        false
    };

    if !valid_tail {
        return None;
    }
    Some((&plain[..int_end], &plain[int_end..]))
}

/// Measures a numeric suffix (`".5"`, `"%"`, `"m (15m)"`, `" (+10 Spellpower)"`) using measured 11pt `Dragon Text`
/// advances for digits/units and proportional glyph widths for letters/parentheses.
fn suffix_width_px(suffix: &str, theme: TooltipTheme) -> f32 {
    let num_scale = theme.num_scale();
    let px_per_unit = theme.px_per_unit();
    suffix
        .chars()
        .map(|ch| match ch {
            ' ' | '0'..='9' | '+' | '-' | '.' | '%' | 's' | '°' | '/' | 'm' => numeric_glyph_px(ch) * num_scale,
            _ => char_width_units(ch) * px_per_unit,
        })
        .sum()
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
/// digit-period kerning only on movies with `kerning="1"` (`Dark` `tooltips.gfx`).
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

/// Estimates pixel width of an HTML label (ignoring `<...>` tags) for `theme`'s font size.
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
/// integer-only columns) aligns vertically across every row of a stat breakdown, enforcing a minimum gap after `label`.
fn decimal_aligned_tab_stop(
    label_html: &str,
    plain_value: &str,
    decimals: usize,
    unit_suffix: Option<char>,
    theme: TooltipTheme,
) -> f32 {
    let right_edge_px = theme.right_edge_px();
    let num_scale = theme.num_scale();
    let unit_px = unit_suffix.map_or(0.0, numeric_glyph_px);
    let suffix_px = if decimals > 0 {
        // Reserve room for `.` + `decimals` wide digits (`6.05` each) + optional unit suffix (`%` or `s`).
        (3.05 + (decimals as f32) * 6.05 + unit_px) * num_scale
    } else {
        unit_px * num_scale
    };
    let anchor_x = right_edge_px - suffix_px;
    let use_kerning = theme.use_kerning();
    let prefix_px: f32 = if let Some((before_dot, _)) = plain_value.split_once('.') {
        numeric_prefix_px(before_dot, true, use_kerning) * num_scale
    } else {
        let trimmed = unit_suffix.map_or(plain_value, |u| plain_value.trim_end_matches(u));
        numeric_prefix_px(trimmed, false, use_kerning) * num_scale
    };
    let label_floor = estimate_label_px(label_html, theme) + theme.min_gap_px();
    (anchor_x - prefix_px).max(theme.min_value_stop_px()).max(label_floor)
}

/// Background theme and column width budget:
/// - `Dark`: DAO's `200px` `FloatingTooltip` (`quickbar.gfx`, `portraits.gfx`, `characterrecord.gfx`, `inventory.gfx`)
///   with bright green/red deltas and `#CEB874` warm gold text.
/// - `Parchment`: light parchment panels (`abilities.gfx` `351px`, `levelup.gfx` `347px`, `chargen.gfx` `250px`) with
///   DAO's unmet-requirement crimson (`#990000`), matching deep forest green (`#1E6B24`), and a wider label column so
///   longer stat names like `Combat Stamina Regen` display in full without ellipses.
/// - `ItemExamine`: PC `itemexamine.gfx` (`ItemExamineText_mc`, `320.55px` wide, `14pt` `Dragon Text`, `kerning="0"`)
///   with `#CEB874` warm gold text, bright green/red deltas, `<font size='16'>` section headers, and an injected
///   `itemexamine_linebreak` divider.
/// - `ConsolePanel`: dark console cards (`gp_abilities.gfx`, `gp_levelup.gfx`, `gp_chargen.gfx`, `gp_popuplayer.gfx`)
///   authored at `18pt` (`1.5×` PC's `12pt` parchment body font) with `#CEB874` warm gold text, bright green/red
///   deltas, `<font size='20'>` section headers, and the console's own `img://daogp_abilities_IB2` header divider.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TooltipTheme {
    #[default]
    Dark,
    Parchment,
    ItemExamine,
    ConsolePanel,
}

impl TooltipTheme {
    const fn good_color(self) -> &'static str {
        match self {
            Self::Dark | Self::ItemExamine | Self::ConsolePanel => "#6BE06B",
            Self::Parchment => "#1E6B24",
        }
    }

    const fn bad_color(self) -> &'static str {
        match self {
            Self::Dark | Self::ItemExamine | Self::ConsolePanel => "#E05555",
            Self::Parchment => "#990000",
        }
    }

    /// Explicit base text color for dark floating tooltips, item examine panels, and dark console cards (`#CEB874`,
    /// matching `tooltips.gfx`, `itemexamine.gfx`, and `gp_abilities.gfx`'s native `DefineEditText` color) so appended
    /// sections never inherit green `<font>` styling from inventory `"Use: ..."` descriptions.
    const fn base_text_color(self) -> Option<&'static str> {
        match self {
            Self::Dark | Self::ItemExamine | Self::ConsolePanel => Some("#CEB874"),
            Self::Parchment => None,
        }
    }

    const fn right_edge_px(self) -> f32 {
        match self {
            Self::Dark => 186.0,
            Self::ItemExamine => 300.0,
            Self::Parchment | Self::ConsolePanel => 315.0,
        }
    }

    const fn min_value_stop_px(self) -> f32 {
        match self {
            Self::Dark => 136.0,
            Self::ItemExamine => 210.0,
            Self::Parchment => 255.0,
            Self::ConsolePanel => 220.0,
        }
    }

    const fn default_tab_stop_px(self) -> f32 {
        match self {
            Self::Dark => 150.0,
            Self::ItemExamine => 240.0,
            Self::Parchment => 270.0,
            Self::ConsolePanel => 250.0,
        }
    }

    const fn max_label_units(self) -> f32 {
        match self {
            Self::Dark => 20.5,
            Self::ItemExamine => 28.0,
            Self::Parchment => 36.0,
            Self::ConsolePanel => 21.5,
        }
    }

    const fn px_per_unit(self) -> f32 {
        match self {
            Self::Dark => 6.4,
            Self::Parchment => 7.6,
            Self::ItemExamine => 8.9,
            Self::ConsolePanel => 11.4,
        }
    }

    const fn num_scale(self) -> f32 {
        match self {
            Self::Dark => 1.0,
            Self::Parchment => 7.6 / 6.4,
            Self::ItemExamine => 14.0 / 11.0,
            Self::ConsolePanel => 11.4 / 6.4,
        }
    }

    const fn use_kerning(self) -> bool {
        matches!(self, Self::Dark)
    }

    const fn min_gap_px(self) -> f32 {
        match self {
            Self::Dark => 10.0,
            Self::Parchment => 18.0,
            Self::ItemExamine | Self::ConsolePanel => 20.0,
        }
    }

    const fn section_header_size(self, is_stat_breakdown: bool) -> u8 {
        match self {
            Self::Dark => {
                if is_stat_breakdown {
                    14
                } else {
                    12
                }
            }
            Self::Parchment => 14,
            Self::ItemExamine => 16,
            Self::ConsolePanel => 20,
        }
    }

    const fn divider_src(self) -> &'static str {
        match self {
            Self::Dark => "tooltip_linebreak",
            Self::Parchment => "parchment_linebreak",
            Self::ItemExamine => "itemexamine_linebreak",
            Self::ConsolePanel => "img://daogp_abilities_IB2",
        }
    }

    const fn divider_vspace(self) -> u8 {
        match self {
            Self::Dark | Self::ItemExamine => 8,
            Self::Parchment | Self::ConsolePanel => 5,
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

/// Truncates a plain-text label with `"..."` if its estimated width exceeds `max_units`.
fn truncate_label(text: &str, max_units: f32) -> String {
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

/// Zero-clamping threshold for fixed-decimal formatting so `-0` and `-0.0` never appear.
fn zero_threshold(decimals: Option<usize>) -> f32 {
    match decimals {
        Some(0) => 0.5,
        Some(1) => 0.05,
        _ => EPSILON,
    }
}

/// Formats a float cleanly with up to two fractional digits, stripping trailing zeroes and `-0`.
pub(crate) fn format_num(value: f32) -> String {
    let clean = if value.abs() < EPSILON { 0.0 } else { value };
    let rounded = (clean * 100.0).round() / 100.0;
    if rounded.fract().abs() < EPSILON {
        format!("{}", rounded.round() as i64)
    } else if (rounded * 10.0).fract().abs() < 0.05 {
        format!("{rounded:.1}")
    } else {
        format!("{rounded:.2}")
    }
}

/// Formats a float with a fixed number of fractional digits (`0`, `1`, or `2`) for aligned table columns.
fn format_num_fixed(value: f32, decimals: usize) -> String {
    let clean = if value.abs() < zero_threshold(Some(decimals)) {
        0.0
    } else {
        value
    };
    match decimals {
        0 => format!("{}", clean.round() as i64),
        1 => format!("{clean:.1}"),
        _ => format!("{clean:.2}"),
    }
}

fn format_signed_opt(value: f32, percent: bool, decimals: Option<usize>) -> String {
    let clean = if value.abs() < zero_threshold(decimals) {
        0.0
    } else {
        value
    };
    let sign = if clean >= 0.0 { "+" } else { "-" };
    let mag = match decimals {
        Some(d) => format_num_fixed(clean.abs(), d),
        None => format_num(clean.abs()),
    };
    if percent {
        format!("{sign}{mag}%")
    } else {
        format!("{sign}{mag}")
    }
}

/// Formats a signed delta (`+16.5`, `-5`, `+10%`, `-20%`).
pub(crate) fn format_signed(value: f32, percent: bool) -> String {
    format_signed_opt(value, percent, None)
}

/// Formats an unsigned or plain total with fixed decimal precision (`34.60`, `27.5%`, `1.0s`).
fn format_total_fixed(value: f32, unit: Option<char>, decimals: usize) -> String {
    let num = format_num_fixed(value, decimals);
    match unit {
        Some(u) => format!("{num}{u}"),
        None => num,
    }
}

/// Minimum decimal precision (`0`, `1`, or `2`) needed to represent all values in a breakdown without rounding loss.
fn breakdown_decimals(breakdown: &StatBreakdown) -> usize {
    let scale = |v: f32| {
        if breakdown.property == PROP_ATTACK_SPEED {
            attack_speed_pct(v)
        } else if breakdown.property == PROP_DAMAGE_TAKEN {
            v * 100.0
        } else {
            v
        }
    };
    let mut vals = Vec::with_capacity(breakdown.contributions.len() * 2 + 3);
    if breakdown.base.abs() >= EPSILON {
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
        if rounded.fract().abs() >= EPSILON {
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
    matches!(
        property,
        PROP_DAMAGE_TAKEN
            | PROP_DISPLACEMENT
            | property::MELEE_CRIT_CHANCE
            | property::RANGED_CRIT_CHANCE
            | PROP_ATTACK_SPEED
            | PROP_FATIGUE
            | PROP_RES_FIRE..=PROP_RES_SPIRIT
            | PROP_STUN_KNOCKDOWN_DODGE
            | PROP_HEALING_RECEIVED
            | PROP_SPELL_RESISTANCE
            | PROP_CRIT_DAMAGE..=PROP_DAMAGE_BONUS_ELECTRICITY
    )
}

/// Whether a positive change to `property` is detrimental (e.g. Fatigue, Damage taken, Ranged Aim Speed delay).
pub(crate) fn positive_is_bad(property: i32) -> bool {
    matches!(property, PROP_FATIGUE | PROP_RANGED_AIM_SPEED | PROP_DAMAGE_TAKEN)
}

/// Class-aware resource label (`Mana`, `Stamina`, or `Mana / Stamina`) for a DAO class ID.
pub(crate) fn resource_label_for_class(class_id: i32) -> &'static str {
    match class_id {
        class::WIZARD => "Mana",
        class::WARRIOR | class::ROGUE => "Stamina",
        _ => "Mana / Stamina",
    }
}

/// Localized `"<Element> damage"` (or `"Damage"`) label for a `damage_type` ID (`1..=6`).
pub(crate) fn format_damage_label(damage_type: i32) -> String {
    let dtype = super::probe::damage_type_label(damage_type);
    if dtype.is_empty() {
        i18n::tr("Damage").into_owned()
    } else {
        let dt = i18n::tr(dtype);
        i18n::trf("{0} damage", &[&dt])
    }
}

/// Compares two optional durations (`secs`) with a `0.05s` rounding tolerance.
pub(crate) fn same_duration(a: Option<f32>, b: Option<f32>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => (x - y).abs() < 0.05,
        _ => false,
    }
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
        (property::MANA_STAMINA, Some(true)) => return i18n::tr("Mana").into_owned(),
        (property::MANA_STAMINA, Some(false)) => return i18n::tr("Stamina").into_owned(),
        (property::MANA_STAMINA, None) => return i18n::tr("Mana / Stamina").into_owned(),
        (PROP_STAMINA_REGEN, Some(true)) => return i18n::tr("Mana regen").into_owned(),
        (PROP_STAMINA_REGEN, Some(false)) => return i18n::tr("Stamina regen").into_owned(),
        (PROP_COMBAT_STAMINA_REGEN, Some(true)) => return i18n::tr("Combat mana regen").into_owned(),
        (PROP_COMBAT_STAMINA_REGEN, Some(false)) => return i18n::tr("Combat stamina regen").into_owned(),
        _ => {}
    }
    property_name(tables, property)
}

/// Resolves the localized display name of `property`, stripping `<percent/>` placeholders, normalizing `Regeneration`
/// properties to sentence-case `regen` (see `dev/DETAILED_STATS.md`), and falling back to `properties.gda`'s `Stat`
/// column.
pub(crate) fn property_name(tables: &dyn Data, property: i32) -> String {
    match property {
        PROP_ATTACK_SPEED => return i18n::tr("Attack speed").into_owned(),
        PROP_DAMAGE_TAKEN => return i18n::tr("Damage taken").into_owned(),
        property::MANA_STAMINA => return i18n::tr("Mana / Stamina").into_owned(),
        PROP_HEALTH_REGEN => return i18n::tr("Health regen").into_owned(),
        PROP_COMBAT_HEALTH_REGEN => return i18n::tr("Combat health regen").into_owned(),
        PROP_STAMINA_REGEN => return i18n::tr("Stamina regen").into_owned(),
        PROP_COMBAT_STAMINA_REGEN => return i18n::tr("Combat stamina regen").into_owned(),
        PROP_THREAT_DECREASE_RATE => return i18n::tr("Threat decrease rate").into_owned(),
        PROP_HEALING_RECEIVED => return i18n::tr("Healing received").into_owned(),
        PROP_CRIT_DAMAGE => return i18n::tr("Critical damage").into_owned(),
        _ => {}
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
        let cleaned = if matches!(property, PROP_MENTAL_RESISTANCE | PROP_PHYSICAL_RESISTANCE) {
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

/// Explains how DAO's `AttackSpeedModifier` duration delta (`-0.3` -> `0.7x` swing duration -> `+42.9%` speed, clamped
/// at `0.5x`) converts into the displayed true attack-speed percentage.
pub(crate) fn attack_speed_formula(raw_delta: f32, display: &str) -> String {
    let raw_mult = 1.0 + raw_delta;
    let clamped = raw_mult < 0.5;
    let mult = raw_mult.max(0.5);
    let dur_pct = format_signed(raw_delta * 100.0, true);
    let mult_s = format_num(mult);
    if clamped {
        format!("Attack duration {dur_pct} ({mult_s}x, Min: 0.5x)\n\n1 / {mult_s} - 1 = {display}")
    } else {
        format!("Attack duration {dur_pct} ({mult_s}x)\n\n1 / {mult_s} - 1 = {display}")
    }
}

fn format_property_delta_opt(property: i32, raw_delta: f32, decimals: Option<usize>) -> (String, bool) {
    if property == PROP_ATTACK_SPEED {
        let pct = attack_speed_pct(raw_delta);
        return (format_signed_opt(pct, true, decimals), pct >= 0.0);
    }
    if property == PROP_RANGED_AIM_SPEED {
        return (
            format!("{}s", format_signed_opt(raw_delta, false, decimals)),
            raw_delta <= 0.0,
        );
    }
    if property == PROP_DAMAGE_TAKEN {
        let pct = raw_delta * 100.0;
        return (format_signed_opt(pct, true, decimals), raw_delta <= 0.0);
    }
    let percent = is_percent_property(property);
    let good = if positive_is_bad(property) {
        raw_delta <= 0.0
    } else {
        raw_delta >= 0.0
    };
    (format_signed_opt(raw_delta, percent, decimals), good)
}

/// Converts a raw `(property, delta)` modifier into `(display_value, is_good)` handling `AttackSpeedModifier`'s
/// attack-duration convention (`-0.25` -> `+33.3%`, `+0.10` -> `-9.1%`), `Damage taken`'s fractional percentage
/// (`+0.2` -> `+20%` red), and `Ranged Aim Speed`'s seconds unit (`+0.8s`, `-1s`).
pub(crate) fn format_property_delta(property: i32, raw_delta: f32) -> (String, bool) {
    format_property_delta_opt(property, raw_delta, None)
}

/// Formats one `(label_html, value_html, plain_value)` property-modifier row using creature-aware property naming,
/// canonical delta scaling/polarity, and theme coloring.
pub(crate) fn format_property_row(
    world: Option<&crate::world::World>,
    tables: &dyn Data,
    creature: Option<u32>,
    property: i32,
    delta: f32,
    detail: Option<&str>,
    theme: TooltipTheme,
) -> (String, String, String) {
    let name = match world {
        Some(w) => property_name_for_creature(w, tables, creature, property),
        None => property_name(tables, property),
    };
    let (plain, good) = format_property_delta(property, delta);
    (
        format_row_label(&name, detail, theme),
        colored_delta(&plain, good, theme),
        plain,
    )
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
        let use_kerning = theme.use_kerning();
        let min_gap = theme.min_gap_px();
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
                max_suffix_px = max_suffix_px.max(suffix_width_px(suffix, theme));
            } else {
                max_text_val_px = max_text_val_px.max(estimate_label_px(plain, theme));
            }
        }

        let min_anchor = max_label_px + min_gap + max_int_px;
        let max_anchor = (theme.right_edge_px() - max_suffix_px).max(min_anchor);
        let anchor_x = match theme {
            TooltipTheme::Dark => (max_label_px + 20.0 + max_int_px).max(100.0).min(max_anchor),
            TooltipTheme::Parchment => (max_label_px + 30.0 + max_int_px).max(110.0).min(max_anchor),
            TooltipTheme::ItemExamine => (max_label_px + 28.0 + max_int_px).max(150.0).min(max_anchor),
            TooltipTheme::ConsolePanel => (max_label_px + 30.0 + max_int_px).max(150.0).min(max_anchor),
        };
        let text_stop = (anchor_x - max_text_val_px.min(max_int_px))
            .max(
                max_label_px
                    + match theme {
                        TooltipTheme::Dark => 16.0,
                        TooltipTheme::Parchment => 24.0,
                        TooltipTheme::ItemExamine | TooltipTheme::ConsolePanel => 20.0,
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

    fn tab_stop_for(&self, label: &str, plain: &str, theme: TooltipTheme) -> f32 {
        let label_px = estimate_label_px(label, theme);
        if let Some((int_part, suffix)) = split_numeric_value(plain) {
            let int_px = numeric_prefix_px(int_part, suffix.starts_with('.'), self.use_kerning) * self.num_scale;
            let suf_px = suffix_width_px(suffix, theme);
            let max_stop = (theme.right_edge_px() - int_px - suf_px).max(label_px + self.min_gap);
            (self.anchor_x - int_px).min(max_stop).max(label_px + self.min_gap)
        } else {
            let val_px = estimate_label_px(plain, theme);
            let max_stop = (theme.right_edge_px() - val_px).max(label_px + self.min_gap);
            self.text_stop.min(max_stop).max(label_px + self.min_gap)
        }
    }
}

/// Shared Flash-HTML section header + divider template for both ability `Effects` sections and stat breakdowns.
fn format_section_header_html(title_html: &str, theme: TooltipTheme, is_stat_breakdown: bool) -> String {
    let size = theme.section_header_size(is_stat_breakdown);
    let divider = theme.divider_src();
    let vspace = theme.divider_vspace();
    match theme.base_text_color() {
        Some(color) => format!(
            "<br><br><font size='{size}' color='{color}'>{title_html}</font><br><img src='{divider}' align='baseline' vspace='{vspace}'/><br>"
        ),
        None => format!(
            "<br><br><font size='{size}'>{title_html}</font><br><img src='{divider}' align='baseline' vspace='{vspace}'/><br>"
        ),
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
    let mut out = format_section_header_html(&escape_html(&localized_title), theme, false);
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
            let stop = cols.tab_stop_for(label, plain, theme);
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

fn breakdown_unit_suffix(breakdown: &StatBreakdown) -> Option<char> {
    if breakdown.property == PROP_RANGED_AIM_SPEED {
        Some('s')
    } else if breakdown.property == PROP_ATTACK_SPEED || breakdown.is_percent {
        Some('%')
    } else {
        None
    }
}

/// Computes the display string for a [`StatBreakdown`]'s total and whether it is boosted above (`Some(true)`),
/// penalized below (`Some(false)`), or unchanged (`None`) relative to its unboosted baseline (`base` plus any
/// neutral `Base` / `EquipmentBase` entries; for penalty stats like Fatigue where higher is worse, armor's
/// `EquipmentBase` is itself a penalty rather than a neutral baseline).
pub(crate) fn breakdown_header_total(breakdown: &StatBreakdown) -> (String, Option<bool>) {
    let val = if breakdown.property == PROP_ATTACK_SPEED {
        attack_speed_pct(breakdown.total)
    } else if breakdown.property == PROP_DAMAGE_TAKEN {
        breakdown.total * 100.0
    } else {
        breakdown.total
    };
    let text = match breakdown_unit_suffix(breakdown) {
        Some(u) => format!("{}{u}", format_num(val)),
        None => format_num(val),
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
    let tone = if delta.abs() < EPSILON {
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

    let unit = breakdown_unit_suffix(breakdown);
    let decimals = breakdown_decimals(breakdown);
    let lower_is_better = breakdown.property == PROP_ATTACK_SPEED || positive_is_bad(breakdown.property);
    let fmt_total = |v: f32| {
        let scaled = if breakdown.property == PROP_ATTACK_SPEED {
            attack_speed_pct(v)
        } else if breakdown.property == PROP_DAMAGE_TAKEN {
            v * 100.0
        } else {
            v
        };
        format_total_fixed(scaled, unit, decimals)
    };
    let mut body_rows: Vec<(String, String, String)> = Vec::with_capacity(breakdown.contributions.len() * 2 + 1);

    if breakdown.base.abs() >= EPSILON {
        let base_display = fmt_total(breakdown.base);
        body_rows.push((i18n::tr("Base").into_owned(), base_display.clone(), base_display));
    }

    for entry in &breakdown.contributions {
        let label = format_row_label(&entry.label, entry.detail.as_deref(), theme);
        let is_neutral_base = entry.amount >= 0.0
            && (entry.kind == ContributionKind::Base
                || (!lower_is_better && entry.kind == ContributionKind::EquipmentBase));
        if is_neutral_base {
            let val = fmt_total(entry.amount);
            body_rows.push((label, val.clone(), val));
        } else {
            let (val, good) = format_property_delta_opt(breakdown.property, entry.amount, Some(decimals));
            body_rows.push((label, colored_delta(&val, good, theme), val));
        }
        if let Some(bonus) = entry.bonus {
            let (bval, bgood) = format_property_delta_opt(breakdown.property, bonus, Some(decimals));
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

    let console_cols = (theme == TooltipTheme::ConsolePanel).then(|| SectionColumns::measure(body_rows.iter(), theme));
    let mut rows_html = String::new();
    for (idx, (label, val_html, plain)) in body_rows.iter().enumerate() {
        if idx > 0 {
            rows_html.push_str("<br>");
        }
        let stop = if let Some(cols) = &console_cols {
            cols.tab_stop_for(label, plain, theme)
        } else {
            decimal_aligned_tab_stop(label, plain, decimals, unit, theme)
        };
        rows_html.push_str(&format!(
            "<textformat tabstops='{stop:.1}'>{label}\t{val_html}</textformat>"
        ));
    }
    Some(rows_html)
}

/// Renders a live [`StatBreakdown`] with a custom title (e.g. `"Breakdown"`, `"Melee critical chance"`,
/// `"Armor penetration"`), matching DAO's tooltip header style and decimal-aligned values.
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
    let title_html = format!("{}{total_suffix}", escape_html(localized_title.trim_end()));
    format!("{}{rows_html}", format_section_header_html(&title_html, theme, true))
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

/// Splits a trailing ` (...)` parenthetical off `text`, returning `(prefix, inner_without_parens)`.
fn split_trailing_parens(text: &str) -> Option<(&str, &str)> {
    let trimmed = text.trim_end();
    let (prefix, inside_with_close) = trimmed.strip_suffix(')')?.rsplit_once(" (")?;
    Some((prefix.trim_end(), inside_with_close))
}

/// Strips a trailing DAO numeric math parenthetical such as ` (46 + 6)`, `(–21%)`, or
/// ` (46 <font color='...'>+ 6</font>)` from inside a header, while preserving non-numeric qualifiers like
/// `(main hand)` or `(offhand)`.
fn strip_header_math_parens(hdr_body: &str) -> &str {
    if let Some((prefix, inside)) = split_trailing_parens(hdr_body) {
        let plain = strip_html_tags(inside);
        let first = plain.trim().chars().next();
        if first.is_some_and(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '\u{2013}')) {
            return prefix;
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
    split_trailing_parens(header).is_some_and(|(_, inside)| strip_html_tags(inside).contains('/'))
}

/// Strips leading HTML line breaks (`<br>`, `<br/>`, `<BR>`, `<BR/>`) and whitespace.
fn strip_leading_br(mut text: &str) -> &str {
    loop {
        let trimmed = text.trim_start();
        if let Some(rest) = trimmed
            .strip_prefix("<br>")
            .or_else(|| trimmed.strip_prefix("<br/>"))
            .or_else(|| trimmed.strip_prefix("<BR>"))
            .or_else(|| trimmed.strip_prefix("<BR/>"))
        {
            text = rest;
        } else {
            return trimmed;
        }
    }
}

/// Escapes single quotes inside single-quoted `<paragon-total .../>` marker attributes so localized stat names with
/// apostrophes (e.g. `"Résistance à l'électricité"`) parse cleanly.
pub(crate) fn escape_marker_attr(text: &str) -> String {
    escape_html(text).replace('\'', "&apos;")
}

struct ParsedTotalMarker<'a> {
    before: &'a str,
    after: &'a str,
    title: Option<String>,
    value: Option<String>,
    tone: Option<bool>,
    replace_header: bool,
}

fn parse_paragon_total(text: &str) -> Option<ParsedTotalMarker<'_>> {
    const TOTAL_OPEN: &str = "<paragon-total ";
    const TOTAL_CLOSE: &str = "/>";

    let start = text.find(TOTAL_OPEN)?;
    let rel_end = text[start + TOTAL_OPEN.len()..].find(TOTAL_CLOSE)?;
    let attrs = &text[start + TOTAL_OPEN.len()..start + TOTAL_OPEN.len() + rel_end];
    let after = &text[start + TOTAL_OPEN.len() + rel_end + TOTAL_CLOSE.len()..];
    let before = &text[..start];
    let attr = |key: &str| -> Option<String> {
        let pat = format!("{key}='");
        let s = attrs.find(&pat)? + pat.len();
        let e = attrs[s..].find('\'')?;
        Some(attrs[s..s + e].replace("&apos;", "'"))
    };
    let tone = match attr("tone").as_deref() {
        Some("good") => Some(true),
        Some("bad") => Some(false),
        _ => None,
    };
    Some(ParsedTotalMarker {
        before,
        after,
        title: attr("title"),
        value: attr("value"),
        tone,
        replace_header: attr("replace-header").as_deref() == Some("1"),
    })
}

/// Finalizes `GUIPopupLayer.ExamineHeader` and `GUIPopupLayer.ExamineText` for console Character Record / inspect
/// popups (`gp_popuplayer.gfx`), mirroring [`deduplicate_breakdown_summary_lines`] for PC `tooltips.gfx`:
/// - Collapses `gp_characterrecord.gfx`'s 4-space `"    ("` header gap to a single space.
/// - Hoists `<paragon-total title='...' value='...' tone='...'/>` into `ExamineHeader` as `Stat (total)` (stripping
///   `(base + bonus)` math while preserving `(current / max)` ratios like `Mana (45 / 146)`).
/// - Strips redundant leading numeric prefixes (`14 + 2`) and leading blank lines from `ExamineText`, plus any
///   duplicate trailing `StatName: value` summary lines.
pub fn finalize_console_examine(header: Option<&str>, text: &str) -> (Option<String>, String) {
    let mut updated_header = header.map(normalize_console_examine_header);
    let cleaned_text = if let Some(marker) = parse_paragon_total(text) {
        if let Some(total) = marker.value.as_deref() {
            let total_suffix = format_header_total_suffix(total, marker.tone, TooltipTheme::ConsolePanel);
            if let Some(hdr) = updated_header.as_deref()
                && !hdr.is_empty()
                && !header_has_ratio_parens(hdr)
            {
                updated_header = Some(
                    if marker.replace_header
                        && let Some(title) = marker.title.as_deref()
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
        if is_empty_or_numeric_prefix(marker.before) {
            strip_leading_br(marker.after).to_owned()
        } else {
            format!("{}{}", marker.before, marker.after)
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
    const TITLE_CLOSES: &[&str] = &[
        "</font><br><img src='tooltip_linebreak'",
        "</font><br><img src='parchment_linebreak'",
        "</font><br><img src='itemexamine_linebreak'",
        "</font><br><img src='img://daogp_abilities_IB2'",
    ];
    const ROW_CLOSE: &str = "</textformat>";

    let owned;
    let working = if let Some(marker) = parse_paragon_total(tooltip) {
        if let Some(total) = marker.value.as_deref() {
            let total_suffix = format_header_total_suffix(total, marker.tone, TooltipTheme::Dark);
            if let Some(hdr_close) = marker.before.rfind("</header>") {
                if marker.replace_header
                    && let Some(title) = marker.title.as_deref()
                    && !title.is_empty()
                    && let Some(hdr_open) = marker.before[..hdr_close].rfind("<header>")
                {
                    owned = format!(
                        "{}<header>{}{total_suffix}{}{}",
                        &marker.before[..hdr_open],
                        title.trim_end(),
                        &marker.before[hdr_close..],
                        marker.after
                    );
                } else {
                    let hdr_clean = strip_header_math_parens(&marker.before[..hdr_close]).trim_end();
                    owned = format!(
                        "{hdr_clean}{total_suffix}{}{}",
                        &marker.before[hdr_close..],
                        marker.after
                    );
                }
            } else if let Some(title) = marker.title.as_deref()
                && !title.is_empty()
                && is_empty_or_numeric_prefix(marker.before)
            {
                owned = format!("<header>{}{total_suffix}</header>{}", title.trim_end(), marker.after);
            } else {
                owned = format!("{}{}", marker.before, marker.after);
            }
        } else {
            owned = format!("{}{}", marker.before, marker.after);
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
                let stripped = strip_html_tags(inner);
                let raw_title = stripped.trim();
                // Breakdown headers include the total in parens (`Melee critical chance (11.2%)`); strip only numeric
                // parenthetical totals so `Effects (Self)` is never mistaken for a stat title.
                let title = strip_header_math_parens(raw_title).trim();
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

    // Split trailing summary lines across `\r\n`, `\n`, or HTML `<br>` variants.
    let normalized = tail
        .replace("\r\n", "\n")
        .replace("<br/>", "\n")
        .replace("<BR/>", "\n")
        .replace("<br>", "\n")
        .replace("<BR>", "\n");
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
