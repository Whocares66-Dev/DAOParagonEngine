//! Structured, script-audited ability specifications evaluated dynamically against the inspected creature's live
//! stats, equipped gear, learned abilities, loaded GDA tables, and targeted sandbox probe results.
//!
//! All section headers, labels, units, conditions, and formulas must follow `dev/DETAILED_STATS.md`.
//!
//! Each vanilla ability spec encodes the exact mechanics audited directly from Dragon Age: Origins' `.ncs` scripts
//! (per-hit weapon hands, guaranteed/conditional crits, attack-roll bonuses, RNG proc chances, resistance checks, and
//! `rules_core.ncs` combat passives such as `Destroyer`, `Stunning Blows`, `Threaten`, and `Staff Focus`), while
//! pulling live numeric values (weapon damage, Spellpower scaling, GDA passive stats, AoE radii, and active synergies)
//! dynamically from the current `World`, `Data`, and sandbox probe. Abilities without a spec automatically fall back to
//! the generic sandbox prober.

mod awakening;
mod dlc;
mod items;
mod skills;
mod specializations;
mod spells;
mod talents;

use paragon_types::constants::property::SPELLPOWER;

use crate::game::combat::ability::{TARGET_FRIENDLY, TARGET_GROUND, TARGET_HOSTILE, TARGET_SELF};
use crate::tables::{abi_base, persistent};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::TOTAL;

use super::breakdown::ability_display_name;
use super::format::{
    TooltipTheme, colored_delta, escape_html, format_num, format_property_delta, format_row_label,
    format_sections_html, property_name_for_creature,
};
use super::gda_details::{USE_TYPE_PASSIVE, ability_aoe_info, ability_cone_angle, passive_rows};
use super::probe::{CasterSnapshot, ProbedAbility};
use super::props::EPSILON;

/// Resolves a localized DAO spell-combo name from the talk table, falling back to `fallback`.
pub(super) fn combo_name(b: &SpecBuilder<'_>, strref: i32, fallback: &str) -> String {
    b.ctx
        .tables
        .string(strref)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

/// Formats an elemental damage formula with an optional elemental damage bonus multiplier.
pub(super) fn elem_formula(base: &str, bonus_pct: f32, elem: &str) -> String {
    if bonus_pct.abs() >= EPSILON {
        let mult = 1.0 + bonus_pct / 100.0;
        format!(
            "{base} x {} ({elem} damage bonus +{}%)",
            format_num(mult),
            format_num(bonus_pct)
        )
    } else {
        base.to_owned()
    }
}

/// Computes `(100 + Spellpower) * scale` adjusted by an optional elemental damage bonus property, returning
/// `(evaluated_damage, formula_tooltip)`.
pub(super) fn sp_elem_damage(
    b: &SpecBuilder<'_>,
    scale: f32,
    bonus_prop: Option<(i32, &'static str)>,
) -> (f32, String) {
    let base = (100.0 + b.ctx.spellpower()) * scale;
    let base_formula = if (scale - 1.0).abs() < EPSILON {
        "100 + Spellpower".to_owned()
    } else {
        format!("(100 + Spellpower) x {}", format_num(scale))
    };
    if let Some((prop, elem_name)) = bonus_prop {
        let bonus = b.ctx.prop_total(prop);
        let mult = 1.0 + bonus / 100.0;
        return (base * mult, elem_formula(&base_formula, bonus, elem_name));
    }
    (base, base_formula)
}

/// URL prefix embedded in `<a href='paragon-formula:...'>` tags on parchment screens so hovering a scaling number
/// displays its exact game formula in DAO's floating tooltip.
pub const FORMULA_URL_PREFIX: &str = "paragon-formula:";

/// Encodes a multiline formula tooltip body into a safe Flash HTML attribute payload (`paragon-formula:...`).
fn encode_formula_url(formula: &str) -> String {
    let mut out = String::from(FORMULA_URL_PREFIX);
    for ch in formula.chars() {
        match ch {
            '\n' => out.push_str("%0A"),
            '\'' => out.push_str("%27"),
            '"' => out.push_str("%22"),
            '&' => out.push_str("%26"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '%' => out.push_str("%25"),
            _ => out.push(ch),
        }
    }
    out
}

/// Wraps `styled` HTML in a clickable/hoverable `paragon-formula:` link when rendered on parchment screens.
pub(crate) fn wrap_formula_link(styled: &str, formula: &str, theme: TooltipTheme) -> String {
    if matches!(theme, TooltipTheme::Parchment) && !formula.is_empty() {
        let href = encode_formula_url(formula);
        format!("<a href='{href}'><u>{styled}</u></a>")
    } else {
        styled.to_owned()
    }
}

/// Decodes a `paragon-formula:...` link URL hovered inside an `EditText` into DAO `FloatingTooltip` HTML
/// (`<header>Formula</header>...`). Returns `None` if `url` is not a formula link.
pub fn format_formula_tooltip_html(url: &str) -> Option<String> {
    let raw = url.strip_prefix(FORMULA_URL_PREFIX)?;
    let mut decoded = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            decoded.push(byte as char);
            i += 3;
            continue;
        }
        // Safe UTF-8 step for non-ASCII characters (e.g. `×`, `°`).
        let ch = raw[i..].chars().next()?;
        decoded.push(ch);
        i += ch.len_utf8();
    }
    if decoded.trim().is_empty() {
        return None;
    }
    let body = decoded.lines().map(escape_html).collect::<Vec<_>>().join("<br>");
    Some(format!("<header>Formula</header>{body}"))
}

/// Wraps an already-formatted HTML value in a hoverable formula link on `Parchment` screens (interactive menus where
/// the mouse can hover numbers); leaves `Dark`/`DarkWide` floating tooltips untouched.
fn wrap_formula(value_html: String, formula: Option<&str>, theme: TooltipTheme) -> String {
    match (theme, formula) {
        (TooltipTheme::Parchment, Some(f)) if !f.is_empty() => {
            let href = encode_formula_url(f);
            format!("<a href='{href}'><u>{value_html}</u></a>")
        }
        _ => value_html,
    }
}

/// Controls which scoped `Effects (...)` sections a structured ability spec renders:
/// - `All`: full talent/quickbar description (every section + auto-Threat).
/// - `StatusCaster`: active status icon on the caster themselves (hides enemy-only sections and on-cast Threat).
/// - `StatusAlly`: active status icon on a non-caster ally (hides caster-only `Effects (Self)`, enemy sections, and
///   on-cast Threat — e.g. Alistair hovering Wynne's Haste or Cleansing Aura sees only the ally/party buff).
/// - `StatusHostile`: active debuff icon from a hostile caster (keeps only target/enemy/area sections).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EffectScopeFilter {
    All,
    StatusCaster,
    StatusAlly,
    StatusHostile,
}

/// Live character and probe context passed into every structured ability spec.
pub(crate) struct EvalContext<'a> {
    pub(crate) world: &'a World,
    pub(crate) tables: &'a dyn Data,
    /// Caster creature used for stat formulas (Spellpower, Cunning, Level, learned synergies).
    pub(crate) creature: Option<u32>,
    /// Recipient creature used for class-aware property labels (`Mana` vs. `Stamina`). Equals `creature` for talent
    /// tooltips, and equals the buffed/debuffed character for status-bar icons (so Wynne receiving Leliana's Song of
    /// Valor sees `Mana Regen`, not `Stamina Regen`).
    pub(crate) label_creature: Option<u32>,
    pub(crate) snapshot: &'a CasterSnapshot,
    pub(crate) ability: i32,
    pub(crate) probed: Option<&'a ProbedAbility>,
    pub(crate) theme: TooltipTheme,
}

impl<'a> EvalContext<'a> {
    pub(crate) fn has_ability(&self, ability: i32) -> bool {
        self.snapshot.has_ability(ability)
    }

    pub(crate) fn is_modal_active(&self, ability: i32) -> bool {
        self.creature
            .is_some_and(|id| self.world.creature(id).is_some_and(|c| c.modal.contains(&ability)))
    }

    pub(crate) fn prop_total(&self, prop: i32) -> f32 {
        self.creature.map_or(0.0, |id| self.world.property(id, prop, TOTAL))
    }

    pub(crate) fn ability_name(&self, ability: i32) -> String {
        ability_display_name(self.tables, ability)
    }

    pub(crate) fn aoe_radius(&self) -> Option<(&'static str, f32)> {
        ability_aoe_info(self.tables, self.ability)
    }

    /// Reads a persistent AoE radius (`aoe_base` / `persistent.gda`) directly by row ID.
    pub(crate) fn persistent_radius(&self, aoe_id: i32) -> f32 {
        persistent::radius(self.tables, aoe_id)
    }

    /// Returns the caster's live total Spellpower (`PROPERTY_ATTRIBUTE_SPELLPOWER`, 13).
    pub(crate) fn spellpower(&self) -> f32 {
        self.prop_total(SPELLPOWER)
    }

    /// Returns `1.0 + bonus / 100.0` for an elemental damage bonus property (e.g. `+20% Fire Damage`).
    pub(crate) fn elem_damage_mult(&self, bonus_prop: i32) -> f32 {
        1.0 + self.prop_total(bonus_prop) / 100.0
    }

    /// Returns the `idx`-th live probed hit damage (if available from the sandbox probe).
    pub(crate) fn probed_damage(&self, idx: usize) -> Option<f32> {
        self.probed.and_then(|p| p.damages.get(idx)).map(|d| d.amount)
    }

    fn find_probed_mod(
        &self,
        target: Option<super::probe::ProbeTarget>,
        prop: i32,
    ) -> Option<&super::probe::ProbedModifier> {
        let p = self.probed?;
        match target {
            Some(t) => p.modifiers.iter().find(|m| m.target == t && m.property == prop),
            None => p.modifiers.iter().find(|m| m.property == prop),
        }
    }

    /// Returns the live probed property modifier amount for `prop`, or `None` when not present (or unprobed).
    pub(crate) fn probed_mod_opt(&self, prop: i32) -> Option<f32> {
        self.find_probed_mod(None, prop).map(|m| m.amount)
    }

    /// Returns the live probed modifier for `prop` when probed (returning `None` if the active script did NOT apply
    /// `prop`, e.g. when a mod removes Haste's Ranged Aim Speed penalty), falling back to `Some(unprobed_default)`
    /// only when no script probe ran.
    pub(crate) fn probed_mod_or_unprobed(&self, prop: i32, unprobed_default: f32) -> Option<f32> {
        if self.probed.is_some() {
            self.probed_mod_opt(prop)
        } else {
            Some(unprobed_default)
        }
    }

    /// Returns the live probed property modifier amount for `prop` (falling back to `default` when unprobed).
    pub(crate) fn probed_mod(&self, prop: i32, default: f32) -> f32 {
        self.probed_mod_opt(prop).unwrap_or(default)
    }

    /// Returns the live probed modifier duration for `prop` (falling back to `default`).
    pub(crate) fn probed_mod_dur(&self, prop: i32, default: f32) -> f32 {
        self.find_probed_mod(None, prop)
            .and_then(|m| m.duration_secs)
            .unwrap_or(default)
    }

    /// Returns the live probed status duration for `name` (falling back to `default`).
    pub(crate) fn probed_status_dur(&self, name: &str, default: f32) -> f32 {
        self.probed
            .and_then(|p| p.statuses.iter().find(|s| s.name == name))
            .and_then(|s| s.duration_secs)
            .unwrap_or(default)
    }

    /// Returns the live probed AoE duration in seconds (falling back to `default`).
    pub(crate) fn probed_aoe_dur(&self, default: f32) -> f32 {
        self.probed.and_then(|p| p.aoe_duration_secs).unwrap_or(default)
    }

    /// Returns the live probed movement speed `(pct, duration_secs)` when present.
    pub(crate) fn probed_movement(&self) -> Option<(f32, Option<f32>)> {
        self.probed.and_then(|p| p.movement_pct)
    }

    fn probed_movement_pct_opt(&self, target: Option<super::probe::ProbeTarget>) -> Option<f32> {
        let p = self.probed?;
        match target {
            Some(t) => p
                .movement_pcts
                .iter()
                .find(|m| m.target == t)
                .map(|m| m.pct)
                .or_else(|| {
                    p.movement_pcts
                        .is_empty()
                        .then(|| p.movement_pct.map(|(pct, _)| pct))
                        .flatten()
                }),
            None => p.movement_pct.map(|(pct, _)| pct),
        }
    }

    /// Returns the live probed movement speed percentage delta (falling back to `default`).
    pub(crate) fn probed_movement_pct(&self, default: f32) -> f32 {
        self.probed_movement_pct_opt(None).unwrap_or(default)
    }

    /// Returns the live probed movement speed duration in seconds (falling back to `default`).
    pub(crate) fn probed_movement_dur(&self, default: f32) -> f32 {
        self.probed_movement().and_then(|(_, dur)| dur).unwrap_or(default)
    }

    /// Returns the live probed flat threat change (falling back to `default`).
    pub(crate) fn probed_threat(&self, default: f32) -> f32 {
        self.probed.and_then(|p| p.threat_flat).unwrap_or(default)
    }

    /// Returns the live probed direct heal amount (falling back to `default`).
    pub(crate) fn probed_heal(&self, default: f32) -> f32 {
        self.probed.and_then(|p| p.heals.first().copied()).unwrap_or(default)
    }

    /// Returns the live probed mana/stamina delta matching `on_self`, if any.
    pub(crate) fn probed_mana_stamina(&self, on_self: bool) -> Option<f32> {
        self.probed
            .and_then(|p| p.mana_stamina.iter().find(|m| m.on_self == on_self))
            .map(|m| m.amount)
    }

    /// Returns whether the live probe observed a dispel of a magical effect on the target.
    pub(crate) fn probed_dispelled(&self) -> bool {
        self.probed.is_some_and(|p| p.dispelled)
    }
}

/// Canonical `Effects (...)` section scope for a structured ability spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EffectSection {
    Self_,
    Ally,
    Allies,
    FallenAllies,
    Party,
    Target,
    Enemies,
    OtherEnemies,
    Area,
}

impl EffectSection {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Self_ => "Effects (Self)",
            Self::Ally => "Effects (Ally)",
            Self::Allies => "Effects (Allies)",
            Self::FallenAllies => "Effects (Fallen Allies)",
            Self::Party => "Effects (Party)",
            Self::Target => "Effects (Target)",
            Self::Enemies => "Effects (Enemies)",
            Self::OtherEnemies => "Effects (Other Enemies)",
            Self::Area => "Effects (Area)",
        }
    }

    /// Maps this section to its [`super::probe::ProbeTarget`] for probed lookups. [`Self::Area`] returns `None`
    /// because area effects can target allies, enemies, or both (e.g. Spellbloom vs. Grease).
    fn probe_target(self) -> Option<super::probe::ProbeTarget> {
        use super::probe::ProbeTarget;
        match self {
            Self::Self_ => Some(ProbeTarget::Self_),
            Self::Ally | Self::Allies | Self::FallenAllies | Self::Party => Some(ProbeTarget::Ally),
            Self::Target | Self::Enemies | Self::OtherEnemies => Some(ProbeTarget::Enemy),
            Self::Area => None,
        }
    }

    fn is_hostile(self) -> bool {
        matches!(self, Self::Target | Self::Enemies | Self::OtherEnemies | Self::Area)
    }

    fn matches_scope(self, filter: EffectScopeFilter) -> bool {
        match filter {
            EffectScopeFilter::All => true,
            EffectScopeFilter::StatusCaster => matches!(self, Self::Self_ | Self::Party | Self::Allies),
            EffectScopeFilter::StatusAlly => matches!(
                self,
                Self::Ally | Self::Allies | Self::FallenAllies | Self::Party | Self::Target | Self::Area
            ),
            EffectScopeFilter::StatusHostile => self.is_hostile(),
        }
    }

    /// Canonical display order: closest to self first, furthest from self last.
    fn rank(self) -> u8 {
        match self {
            Self::Self_ => 1,
            Self::Ally => 2,
            Self::Allies => 3,
            Self::FallenAllies => 4,
            Self::Party => 5,
            Self::Target => 6,
            Self::Enemies | Self::OtherEnemies => 7,
            Self::Area => 8,
        }
    }
}

/// Ergonomic row builder for structured `Effects` sections, reusing `format_section_html` for exact decimal alignment,
/// color coding, and theme consistency.
pub(crate) struct SpecBuilder<'a> {
    pub(crate) ctx: &'a EvalContext<'a>,
    sections: Vec<(EffectSection, Vec<(String, String, String)>)>,
    current_section: EffectSection,
    rows: Vec<(String, String, String)>,
}

/// Extracts a trailing ` (Physical resistance check)` or ` (Mental resistance check)` qualifier so it can be placed
/// on its own indented sub-line (`  (Physical resistance check)`) instead of pushing the value column right or
/// truncating long labels like `Movement Speed`.
fn split_resistance_check(label: &str) -> (&str, Option<&'static str>) {
    if let Some(base) = label.strip_suffix(" (Physical resistance check)") {
        (base, Some("(Physical resistance check)"))
    } else if let Some(base) = label.strip_suffix(" (Mental resistance check)") {
        (base, Some("(Mental resistance check)"))
    } else {
        (label, None)
    }
}

impl<'a> SpecBuilder<'a> {
    pub(crate) fn new(ctx: &'a EvalContext<'a>) -> Self {
        Self {
            ctx,
            sections: Vec::new(),
            current_section: default_section(ctx.tables, ctx.ability),
            rows: Vec::new(),
        }
    }

    /// Starts a scoped effects section. If the current section is empty, switches it in place; otherwise flushes it
    /// and starts a new section underneath.
    pub(crate) fn section(&mut self, section: EffectSection) {
        if self.rows.is_empty() {
            self.current_section = section;
        } else {
            let flushed = std::mem::take(&mut self.rows);
            let old = std::mem::replace(&mut self.current_section, section);
            self.sections.push((old, flushed));
        }
    }

    /// Appends any `passive_abilities.gda` stat rows dynamically from `tables`.
    pub(crate) fn passive_gda(&mut self) {
        self.rows.extend(passive_rows(
            self.ctx.world,
            self.ctx.tables,
            self.ctx.label_creature,
            self.ctx.ability,
            self.ctx.theme,
        ));
    }

    /// Shared row emitter for flush/indented, neutral/colored, and plain/formula rows, folding any trailing
    /// resistance check onto an indented sub-line (`  (...)` or `    (...)`).
    fn push_row(&mut self, indent: bool, tone: Option<bool>, label: &str, value: String, formula: Option<&str>) {
        let (base, check) = split_resistance_check(label);
        let localized_base = crate::i18n::tr(base);
        let base_lbl = format_row_label(&localized_base, None, self.ctx.theme);
        let lbl = if indent { format!("  {base_lbl}") } else { base_lbl };
        let localized_val = crate::i18n::tr(&value).into_owned();
        let escaped = escape_html(&localized_val);
        let styled = match tone {
            Some(good) => colored_delta(&escaped, good, self.ctx.theme),
            None => escaped,
        };
        let localized_formula = formula.map(crate::i18n::tr);
        let html = wrap_formula(styled, localized_formula.as_deref(), self.ctx.theme);
        self.rows.push((lbl, html, localized_val));
        if let Some(note) = check {
            if indent {
                self.sub_sub_note(note);
            } else {
                self.sub_note(note);
            }
        }
    }

    /// Shared property-modifier emitter using live `properties.gda` naming and `format_property_delta` semantics.
    fn push_prop(&mut self, indent: bool, prop_id: i32, delta: f32, tag: Option<&str>, formula: Option<&str>) {
        if delta.abs() < EPSILON {
            return;
        }
        let name = property_name_for_creature(self.ctx.world, self.ctx.tables, self.ctx.label_creature, prop_id);
        let (plain, good) = format_property_delta(prop_id, delta);
        let (inline_tag, folded_check) = match tag {
            Some(t @ ("Physical resistance check" | "Mental resistance check")) => (None, Some(t)),
            other => (other, None),
        };
        let localized_tag = inline_tag.map(crate::i18n::tr);
        let base_lbl = format_row_label(&name, localized_tag.as_deref(), self.ctx.theme);
        let lbl = if indent { format!("  {base_lbl}") } else { base_lbl };
        let localized_formula = formula.map(crate::i18n::tr);
        let html = wrap_formula(
            colored_delta(&plain, good, self.ctx.theme),
            localized_formula.as_deref(),
            self.ctx.theme,
        );
        self.rows.push((lbl, html, plain));
        if let Some(check) = folded_check {
            if indent {
                self.sub_sub_note(&format!("({check})"));
            } else {
                self.sub_note(&format!("({check})"));
            }
        }
    }

    pub(crate) fn plain(&mut self, label: &str, value: impl Into<String>) {
        self.push_row(false, None, label, value.into(), None);
    }

    pub(crate) fn good(&mut self, label: &str, value: impl Into<String>) {
        self.push_row(false, Some(true), label, value.into(), None);
    }

    pub(crate) fn bad(&mut self, label: &str, value: impl Into<String>) {
        self.push_row(false, Some(false), label, value.into(), None);
    }

    pub(crate) fn sub_plain(&mut self, label: &str, value: impl Into<String>) {
        self.push_row(true, None, label, value.into(), None);
    }

    pub(crate) fn sub_good(&mut self, label: &str, value: impl Into<String>) {
        self.push_row(true, Some(true), label, value.into(), None);
    }

    pub(crate) fn sub_bad(&mut self, label: &str, value: impl Into<String>) {
        self.push_row(true, Some(false), label, value.into(), None);
    }

    pub(crate) fn plain_formula(&mut self, label: &str, value: impl Into<String>, formula: &str) {
        self.push_row(false, None, label, value.into(), Some(formula));
    }

    pub(crate) fn good_formula(&mut self, label: &str, value: impl Into<String>, formula: &str) {
        self.push_row(false, Some(true), label, value.into(), Some(formula));
    }

    pub(crate) fn bad_formula(&mut self, label: &str, value: impl Into<String>, formula: &str) {
        self.push_row(false, Some(false), label, value.into(), Some(formula));
    }

    pub(crate) fn sub_plain_formula(&mut self, label: &str, value: impl Into<String>, formula: &str) {
        self.push_row(true, None, label, value.into(), Some(formula));
    }

    pub(crate) fn sub_good_formula(&mut self, label: &str, value: impl Into<String>, formula: &str) {
        self.push_row(true, Some(true), label, value.into(), Some(formula));
    }

    pub(crate) fn prop(&mut self, prop_id: i32, delta: f32) {
        self.push_prop(false, prop_id, delta, None, None);
    }

    pub(crate) fn sub_prop(&mut self, prop_id: i32, delta: f32) {
        self.push_prop(true, prop_id, delta, None, None);
    }

    fn push_probed_prop(&mut self, indent: bool, prop_id: i32, default: f32) {
        let amount = self
            .ctx
            .find_probed_mod(self.current_section.probe_target(), prop_id)
            .map_or(default, |m| m.amount);
        self.push_prop(indent, prop_id, amount, None, None);
    }

    /// Emits `prop_id` using the live probed modifier amount for the current section (falling back to `default`).
    pub(crate) fn probed_prop(&mut self, prop_id: i32, default: f32) {
        self.push_probed_prop(false, prop_id, default);
    }

    /// Indented `probed_prop` for passive upgrade / synergy rows.
    pub(crate) fn sub_probed_prop(&mut self, prop_id: i32, default: f32) {
        self.push_probed_prop(true, prop_id, default);
    }

    pub(crate) fn prop_formula(&mut self, prop_id: i32, delta: f32, formula: &str) {
        self.push_prop(false, prop_id, delta, None, Some(formula));
    }

    pub(crate) fn prop_tag(&mut self, prop_id: i32, tag: &str, delta: f32) {
        self.push_prop(false, prop_id, delta, Some(tag), None);
    }

    /// Emits any additional `probed.modifiers` not in `handled_props` (e.g. a mod adding `PROP_DAMAGE_BONUS` to Shield
    /// Wall or `PROP_THREAT_DECREASE_RATE` to Rock Mastery / Shadow Striking), skipping Fatigue (shown in the header)
    /// and extreme regen-blocking sentinels (`<= -500`).
    pub(crate) fn emit_extra_probed_mods(&mut self, on_self: Option<bool>, handled_props: &[i32]) {
        let Some(probed) = self.ctx.probed else {
            return;
        };
        for m in &probed.modifiers {
            if let Some(want_self) = on_self
                && m.on_self() != want_self
            {
                continue;
            }
            if m.property == super::props::PROP_FATIGUE || handled_props.contains(&m.property) || m.amount <= -500.0 {
                continue;
            }
            self.prop(m.property, m.amount);
        }
    }

    /// Emits live-probed target level-difference and rank scaling (`Instant kill`, `Bonus damage` with inferred
    /// formula / exact sampled breakdown table, and rank multipliers). Returns `true` when probed scaling was emitted.
    pub(crate) fn emit_target_scaling(&mut self) -> bool {
        let Some(scaling) = self.ctx.probed.and_then(|p| p.target_scaling) else {
            return false;
        };
        let display = super::probe::describe_target_scaling(&scaling);
        if display.instant_kill_notes.is_empty() && display.bonus.is_none() {
            return false;
        }
        if !display.instant_kill_notes.is_empty() {
            self.note("Instant kill");
            for note in display.instant_kill_notes {
                self.sub_note(&note);
            }
        }
        if let Some((headline, formula, notes)) = display.bonus {
            self.good_formula("Bonus damage", headline, &formula);
            for note in notes {
                self.sub_note(&note);
            }
        }
        true
    }

    /// Inserts a blank vertical spacer line inside the current section (used to visually separate main effects from
    /// combo or sub-effect blocks).
    pub(crate) fn blank_line(&mut self) {
        if !self.rows.is_empty() && !self.rows.last().is_some_and(|(l, v, _)| l.is_empty() && v.is_empty()) {
            self.rows.push((String::new(), String::new(), String::new()));
        }
    }

    /// Appends a full-width header or note line, folding any trailing resistance check onto an indented sub-line.
    pub(crate) fn note(&mut self, text: &str) {
        let (base, check) = split_resistance_check(text);
        let localized = crate::i18n::tr(base);
        self.rows.push((escape_html(&localized), String::new(), String::new()));
        if let Some(note) = check {
            self.sub_note(note);
        }
    }

    /// Appends a 2-space indented note line (e.g. `  (Physical resistance check)`), folding any trailing resistance
    /// check onto a 4-space sub-line.
    pub(crate) fn sub_note(&mut self, text: &str) {
        let (base, check) = split_resistance_check(text);
        let localized = crate::i18n::tr(base);
        self.rows
            .push((format!("  {}", escape_html(&localized)), String::new(), String::new()));
        if let Some(note) = check {
            self.sub_sub_note(note);
        }
    }

    /// Appends a 4-space indented note line beneath a 2-space sub-row (e.g. `    (Physical resistance check)`).
    pub(crate) fn sub_sub_note(&mut self, text: &str) {
        let localized = crate::i18n::tr(text);
        self.rows
            .push((format!("    {}", escape_html(&localized)), String::new(), String::new()));
    }

    /// Appends the `Shattering (vs. Frozen / Petrified)` combo block using DAO's exact `Effects_TryShatter` rules
    /// (`spell_singletarget.ncs` / `rules_core.ncs`): `100%` on normal enemies, difficulty-scaled chance on
    /// lieutenants (`30%` Casual / `20%` Normal / `10%` Hard / `5%` Nightmare; disabled in Awakening / EP1+), and
    /// bosses are immune.
    pub(crate) fn shatter_combo(&mut self) {
        const COMBO_SHATTERING: i32 = 373_729;
        let cname = combo_name(self, COMBO_SHATTERING, "Shattering");
        self.note(&crate::i18n::trf("{0} (vs. Frozen / Petrified)", &[&cname]));
        self.sub_plain("Instant kill (normal)", "100%");
        let is_ep1 = self.ctx.world.is_package_loaded("core_ep1");
        if !is_ep1 {
            let lt_pct = match self.ctx.world.interface().game_difficulty {
                0 => "30%",
                1 => "20%",
                2 => "10%",
                _ => "5%",
            };
            self.sub_plain_formula(
                "Instant kill (lieutenant)",
                lt_pct,
                "Casual: 30%\nNormal: 20%\nHard: 10%\nNightmare: 5%",
            );
        }
    }

    /// Appends a weapon damage row with optional hand/modifier tag. Hand qualifiers (`main hand`, `offhand`, `shield`)
    /// stay inline on `Physical damage`; hit modifiers (`Crit`, `3x Crit`, `Backstab`) fold onto a standardized
    /// indented sub-note (`(Critical hit)`, `(3x critical hit)`, `(Backstab)`) per `dev/DETAILED_STATS.md`.
    pub(crate) fn weapon_hit(&mut self, tag: Option<&str>, amount: Option<f32>) {
        if let Some(dmg) = amount.filter(|d| d.abs() >= 0.005) {
            let (inline_tag, sub_note) = match tag {
                Some("Crit") => (None, Some("(Critical hit)")),
                Some("3x Crit") => (None, Some("(3x critical hit)")),
                Some("Backstab") => (None, Some("(Backstab)")),
                Some("main hand, Crit") => (Some("main hand"), Some("(Critical hit)")),
                Some("offhand, Crit") => (Some("offhand"), Some("(Critical hit)")),
                Some("shield, Crit") => (Some("shield"), Some("(Critical hit)")),
                other => (other, None),
            };
            let localized_tag = inline_tag.map(crate::i18n::tr);
            let phys = crate::i18n::tr("Physical damage");
            let lbl = format_row_label(&phys, localized_tag.as_deref(), self.ctx.theme);
            let val = format_num(dmg);
            self.rows.push((lbl, val.clone(), val));
            if let Some(note) = sub_note {
                self.sub_note(note);
            }
        }
    }

    /// Appends a flush `Duration` row (for section/spell-wide durations).
    pub(crate) fn duration(&mut self, secs: f32) {
        if secs > 0.0 {
            self.plain("Duration", format!("{}s", format_num(secs)));
        }
    }

    /// Appends a folded `  Duration` row (for a sub-effect whose duration differs from sibling rows).
    pub(crate) fn sub_duration(&mut self, secs: f32) {
        if secs > 0.0 {
            self.sub_plain("Duration", format!("{}s", format_num(secs)));
        }
    }

    /// Appends the ability's live AoE radius/cone-length (plus `Cone Angle` for cones) flush at the section level.
    pub(crate) fn aoe(&mut self) {
        self.aoe_or("", 0.0);
    }

    /// Appends the ability's live AoE radius/cone-length (plus `Cone Angle` for cones) flush at the section level,
    /// falling back to `fallback_m` when `abi_base` leaves `aoe_idx`/`AOE_Param1` unset.
    pub(crate) fn aoe_or(&mut self, fallback_label: &str, fallback_m: f32) {
        if let Some((label, dist)) = self.ctx.aoe_radius() {
            self.plain(label, format!("{}m", format_num(dist)));
            if let Some(angle) = ability_cone_angle(self.ctx.tables, self.ctx.ability) {
                self.plain("Cone angle", format!("{}°", format_num(angle)));
            }
        } else if fallback_m > 0.0 {
            self.plain(fallback_label, format!("{}m", format_num(fallback_m)));
        }
    }

    /// Appends a flush persistent AoE radius read directly from `persistent.gda` (`aoe_base`) row `aoe_id`.
    pub(crate) fn aoe_persistent(&mut self, aoe_id: i32, fallback_m: f32) {
        let r = self.ctx.persistent_radius(aoe_id);
        if r > 0.0 {
            self.plain("Radius", format!("{}m", format_num(r)));
        } else {
            self.aoe_or("Radius", fallback_m);
        }
    }

    /// Appends an indented persistent AoE `  Radius` read from `persistent.gda` row `aoe_id` (used when sibling effects
    /// in the same section have different radii, e.g. Cleansing Aura's 10m healing vs. 5m injury cure).
    pub(crate) fn sub_aoe_persistent(&mut self, aoe_id: i32, fallback_m: f32) {
        let r = self.ctx.persistent_radius(aoe_id);
        let dist = if r > 0.0 {
            r
        } else {
            self.ctx.aoe_radius().map_or(fallback_m, |(_, d)| d)
        };
        if dist > 0.0 {
            self.sub_plain("Radius", format!("{}m", format_num(dist)));
        }
    }

    /// Appends an indented `  Radius` read from `abi_base` with `fallback_m` when sibling effects have distinct radii.
    pub(crate) fn sub_aoe_or(&mut self, fallback_m: f32) {
        let dist = self.ctx.aoe_radius().map_or(fallback_m, |(_, d)| d);
        if dist > 0.0 {
            self.sub_plain("Radius", format!("{}m", format_num(dist)));
        }
    }

    fn push_signed(&mut self, indent: bool, label: &str, delta: f32, percent: bool, positive_is_good: bool) {
        let sign = if delta >= 0.0 { "+" } else { "-" };
        let pct = if percent { "%" } else { "" };
        let val = format!("{sign}{}{pct}", format_num(delta.abs()));
        let good = if positive_is_good { delta >= 0.0 } else { delta <= 0.0 };
        self.push_row(indent, Some(good), label, val, None);
    }

    /// Appends a signed integer/float delta formatted cleanly with `+`/`-` and green/red color.
    pub(crate) fn signed(&mut self, label: &str, delta: f32, percent: bool, positive_is_good: bool) {
        self.push_signed(false, label, delta, percent, positive_is_good);
    }

    fn push_movement_speed(&mut self, indent: bool, tag: Option<&str>, default: f32) {
        let pct = self
            .ctx
            .probed_movement_pct_opt(self.current_section.probe_target())
            .unwrap_or(default);
        let label = match tag {
            Some(t) => std::borrow::Cow::Owned(format!("Movement speed ({t})")),
            None => std::borrow::Cow::Borrowed("Movement speed"),
        };
        self.push_signed(indent, &label, pct, true, true);
    }

    /// Emits `Movement speed` using the live probed movement-rate percentage for the current section.
    pub(crate) fn movement_speed(&mut self, default: f32) {
        self.push_movement_speed(false, None, default);
    }

    /// Emits `Movement speed (<tag>)` (e.g. `"Physical resistance check"`) using the live probe.
    pub(crate) fn movement_speed_tag(&mut self, tag: &str, default: f32) {
        self.push_movement_speed(false, Some(tag), default);
    }

    /// Indented `Movement speed` using the live probe for the current section (falling back to `default`).
    pub(crate) fn sub_movement_speed(&mut self, default: f32) {
        self.push_movement_speed(true, None, default);
    }

    /// Appends a skill-group header (`AbilityName`) for passive synergies on active/modal skills.
    pub(crate) fn skill_group(&mut self, ability_id: i32) {
        let name = self.ctx.ability_name(ability_id);
        self.note(&name);
    }

    fn finish(mut self, filter: EffectScopeFilter) -> String {
        if !self.rows.is_empty() {
            let rows = std::mem::take(&mut self.rows);
            self.sections.push((self.current_section, rows));
        }
        // Automatically surface `abi_base.gda` `threat_impact` (`rules_core.ncs`: `threat_impact * 10` generated on
        // the caster upon hostile impact) under `Effects (Self)` on full talent/quickbar tooltips (not status icons).
        let threat_impact = abi_base::threat_impact(self.ctx.tables, self.ctx.ability);
        if filter == EffectScopeFilter::All && threat_impact.abs() >= 0.005 {
            let threat_lbl_text = crate::i18n::tr("Threat");
            let has_threat = self
                .sections
                .iter()
                .flat_map(|(_, rows)| rows.iter())
                .any(|(lbl, _, _)| {
                    let trimmed = lbl.trim_start();
                    trimmed.starts_with("Threat") || trimmed.starts_with(threat_lbl_text.as_ref())
                });
            let has_hostile = self.sections.iter().any(|(sec, _)| sec.is_hostile());
            if !has_threat && has_hostile {
                let threat = threat_impact * 10.0;
                let sign = if threat >= 0.0 { "+" } else { "-" };
                let val = format!("{sign}{}", format_num(threat.abs()));
                let good = threat <= 0.0;
                let lbl = format_row_label(&threat_lbl_text, None, self.ctx.theme);
                let html = colored_delta(&escape_html(&val), good, self.ctx.theme);
                if let Some((_, self_rows)) = self.sections.iter_mut().find(|(sec, _)| *sec == EffectSection::Self_) {
                    let mut insert_at = self_rows
                        .windows(2)
                        .position(|w| !w[0].0.starts_with("  ") && w[0].2.is_empty() && w[1].0.starts_with("  "))
                        .unwrap_or(self_rows.len());
                    if insert_at > 0 && self_rows[insert_at - 1].0.is_empty() && self_rows[insert_at - 1].2.is_empty() {
                        insert_at -= 1;
                    }
                    self_rows.insert(insert_at, (lbl, html, val));
                } else {
                    self.sections.push((EffectSection::Self_, vec![(lbl, html, val)]));
                }
            }
        }
        if filter != EffectScopeFilter::All {
            let filtered: Vec<_> = self
                .sections
                .iter()
                .filter(|(sec, _)| sec.matches_scope(filter))
                .cloned()
                .collect();
            if !filtered.is_empty() {
                self.sections = filtered;
            }
        }
        // Order multiple Effects sections consistently from closest to self to furthest from self,
        // and share one column alignment across all sections so values line up vertically.
        self.sections.sort_by_key(|(sec, _)| sec.rank());
        let titled: Vec<(String, Vec<(String, String, String)>)> = self
            .sections
            .into_iter()
            .map(|(sec, rows)| (sec.title().to_owned(), rows))
            .collect();
        format_sections_html(&titled, self.ctx.theme)
    }
}

/// Infers the default [`EffectSection`] from `abi_base.gda` (`UseType`, `TargetType`, `AOE_Type`, `AOE_Idx`) so
/// single-section abilities consistently display their target scope without per-ability boilerplate.
fn default_section(tables: &dyn Data, ability: i32) -> EffectSection {
    let use_type = abi_base::use_type(tables, ability).unwrap_or(0);
    let target_type = abi_base::target_type(tables, ability).unwrap_or(0);
    if use_type == USE_TYPE_PASSIVE || target_type == 0 {
        return EffectSection::Self_;
    }
    let is_aoe = abi_base::aoe_type(tables, ability).is_some_and(|t| t > 0) || abi_base::aoe_idx(tables, ability) > 0;
    let self_bit = target_type & TARGET_SELF != 0;
    let friendly = target_type & TARGET_FRIENDLY != 0;
    let hostile = target_type & TARGET_HOSTILE != 0;
    let ground = target_type & TARGET_GROUND != 0;

    if self_bit && !friendly && !hostile && !ground {
        if is_aoe {
            EffectSection::Enemies
        } else {
            EffectSection::Self_
        }
    } else if friendly && !hostile && !ground {
        if is_aoe {
            EffectSection::Allies
        } else {
            EffectSection::Ally
        }
    } else if ground {
        EffectSection::Area
    } else if hostile {
        if is_aoe {
            EffectSection::Enemies
        } else {
            EffectSection::Target
        }
    } else {
        EffectSection::Self_
    }
}

/// Returns the default scoped `Effects (...)` header title inferred from `abi_base.gda`.
pub(crate) fn default_section_title(tables: &dyn Data, ability: i32) -> &'static str {
    default_section(tables, ability).title()
}

/// Returns a structured Flash-HTML `Effects` section for audited vanilla abilities, or `None` for abilities without a
/// structured spec (which fall back to the generic sandbox prober).
#[cfg(test)]
pub(crate) fn format_ability_spec_html(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    snapshot: &CasterSnapshot,
    ability: i32,
    probed: Option<&ProbedAbility>,
    theme: TooltipTheme,
) -> Option<String> {
    format_ability_spec_html_scoped(
        world,
        tables,
        creature,
        creature,
        snapshot,
        ability,
        probed,
        theme,
        EffectScopeFilter::All,
    )
}

/// Like `format_ability_spec_html`, with separate `creature` (caster for stat formulas), `label_creature`
/// (recipient for class-aware `Mana` vs. `Stamina` labels), and `filter` (so status-bar icons show only sections
/// affecting that character).
#[allow(clippy::too_many_arguments)]
pub(crate) fn format_ability_spec_html_scoped(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    label_creature: Option<u32>,
    snapshot: &CasterSnapshot,
    ability: i32,
    probed: Option<&ProbedAbility>,
    theme: TooltipTheme,
    filter: EffectScopeFilter,
) -> Option<String> {
    let ctx = EvalContext {
        world,
        tables,
        creature,
        label_creature,
        snapshot,
        ability,
        probed,
        theme,
    };
    let mut builder = SpecBuilder::new(&ctx);
    if talents::build(&mut builder)
        || spells::build(&mut builder)
        || specializations::build(&mut builder)
        || skills::build(&mut builder)
        || items::build(&mut builder)
        || awakening::build(&mut builder)
        || dlc::build(&mut builder)
    {
        Some(builder.finish(filter))
    } else {
        None
    }
}
