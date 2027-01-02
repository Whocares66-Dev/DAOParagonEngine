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

use std::collections::BTreeMap;

use paragon_types::constants::property::SPELLPOWER;

use crate::game::combat::ability::{TARGET_FRIENDLY, TARGET_GROUND, TARGET_HOSTILE, TARGET_SELF};
use crate::tables::{abi_base, persistent};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::TOTAL;

use super::breakdown::ability_display_name;
use super::format::{
    TooltipTheme, attack_speed_formula, colored_delta, escape_html, format_damage_label, format_num,
    format_property_delta, format_row_label, format_sections_html, format_signed, property_name_for_creature,
    same_duration,
};
use super::gda_details::{USE_TYPE_PASSIVE, ability_aoe_info, ability_cone_angle, is_aoe_ability, passive_rows};
use super::probe::{CasterSnapshot, ProbeTarget, ProbedAbility, ReverseSynergy};
use super::props::{EPSILON, PROP_ATTACK_SPEED, PROP_DAMAGE_TAKEN, PROP_FATIGUE};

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
/// the mouse can hover numbers); leaves `Dark` and `ItemExamine` tooltips untouched.
pub(crate) fn wrap_formula(value_html: String, formula: Option<&str>, theme: TooltipTheme) -> String {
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

    /// Returns the `idx`-th live probed hostile hit damage (if available from the sandbox probe), filtering to
    /// `ProbeTarget::Enemy` when present so friendly-fire `Ally` copies or caster self-damage don't shift indices.
    pub(crate) fn probed_damage(&self, idx: usize) -> Option<f32> {
        let p = self.probed?;
        let has_enemy = p.damages.iter().any(|d| d.target == ProbeTarget::Enemy);
        if has_enemy {
            p.damages
                .iter()
                .filter(|d| d.target == ProbeTarget::Enemy)
                .nth(idx)
                .map(|d| d.amount)
        } else {
            p.damages.get(idx).map(|d| d.amount)
        }
    }

    fn find_probed_mod_inner(
        &self,
        section: Option<EffectSection>,
        prop: i32,
        allow_party_self_fallback: bool,
    ) -> Option<&super::probe::ProbedModifier> {
        let p = self.probed?;
        match section {
            Some(EffectSection::Party) => p
                .modifiers
                .iter()
                .find(|m| m.target == ProbeTarget::Ally && m.property == prop)
                .or_else(|| {
                    allow_party_self_fallback
                        .then(|| {
                            p.modifiers
                                .iter()
                                .find(|m| m.target == ProbeTarget::Self_ && m.property == prop)
                        })
                        .flatten()
                }),
            Some(sec) => sec.find_for_target(&p.modifiers, |m| m.target, |m| m.property == prop),
            None => p.modifiers.iter().find(|m| m.property == prop),
        }
    }

    fn find_probed_mod(&self, section: Option<EffectSection>, prop: i32) -> Option<&super::probe::ProbedModifier> {
        self.find_probed_mod_inner(section, prop, true)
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

    fn find_probed_movement_inner(
        &self,
        section: Option<EffectSection>,
        allow_party_self_fallback: bool,
    ) -> Option<&super::probe::ProbedMovement> {
        let p = self.probed?;
        match section {
            Some(EffectSection::Party) => {
                p.movement_pcts
                    .iter()
                    .find(|m| m.target == ProbeTarget::Ally)
                    .or_else(|| {
                        allow_party_self_fallback
                            .then(|| p.movement_pcts.iter().find(|m| m.target == ProbeTarget::Self_))
                            .flatten()
                    })
            }
            Some(sec) => sec.find_for_target(&p.movement_pcts, |m| m.target, |_| true),
            None => p.movement_pcts.first(),
        }
    }

    fn find_probed_movement(&self, section: Option<EffectSection>) -> Option<&super::probe::ProbedMovement> {
        self.find_probed_movement_inner(section, true)
    }

    /// Returns the live probed movement speed `(pct, duration_secs)` when present.
    pub(crate) fn probed_movement(&self) -> Option<(f32, Option<f32>)> {
        self.find_probed_movement(None).map(|m| (m.pct, m.duration_secs))
    }

    /// Returns the live probed movement speed duration in seconds (falling back to `default`).
    pub(crate) fn probed_movement_dur(&self, default: f32) -> f32 {
        self.find_probed_movement(None)
            .and_then(|m| m.duration_secs)
            .unwrap_or(default)
    }

    /// Returns the live probed flat threat change (falling back to `default`).
    pub(crate) fn probed_threat(&self, default: f32) -> f32 {
        self.probed.and_then(|p| p.threat_flat).unwrap_or(default)
    }

    /// Returns the live probed direct heal amount (falling back to `default`).
    pub(crate) fn probed_heal(&self, default: f32) -> f32 {
        self.probed.and_then(|p| p.heals.first()).map_or(default, |h| h.amount)
    }

    /// Returns the live probed mana/stamina delta matching `target` (or any non-self target when `None`).
    pub(crate) fn probed_mana_stamina(&self, target: ProbeTarget) -> Option<f32> {
        self.probed
            .and_then(|p| p.mana_stamina.iter().find(|m| m.target == target))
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
    Bare,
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
            Self::Bare => "Effects",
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

    pub(crate) fn from_title(title: &str) -> Self {
        match title {
            "Effects" => Self::Bare,
            "Effects (Self)" => Self::Self_,
            "Effects (Ally)" => Self::Ally,
            "Effects (Allies)" => Self::Allies,
            "Effects (Fallen Allies)" => Self::FallenAllies,
            "Effects (Party)" => Self::Party,
            "Effects (Target)" => Self::Target,
            "Effects (Enemies)" => Self::Enemies,
            "Effects (Other Enemies)" => Self::OtherEnemies,
            "Effects (Area)" => Self::Area,
            _ => Self::Self_,
        }
    }

    /// Looks up the first probed item matching `pred` whose [`ProbeTarget`] belongs to this section:
    /// `Self_` matches `ProbeTarget::Self_`; `Ally`/`Allies`/`FallenAllies`/`Party` match `ProbeTarget::Ally` (never
    /// pulling caster-only `Self_` penalties into `Effects (Party)` on dual-sided auras, since `setup_sandbox` adds
    /// `ally` to the active party so both `Engine_ApplyEffectOnParty` and `GetPartyList()` populate `Ally`); hostile
    /// sections match `ProbeTarget::Enemy`; `Bare`/`Area` match any participant.
    fn find_for_target<T>(
        self,
        items: &[T],
        target_of: impl Fn(&T) -> ProbeTarget,
        pred: impl Fn(&T) -> bool,
    ) -> Option<&T> {
        match self {
            Self::Self_ => items.iter().find(|x| target_of(x) == ProbeTarget::Self_ && pred(x)),
            Self::Ally | Self::Allies | Self::FallenAllies | Self::Party => {
                items.iter().find(|x| target_of(x) == ProbeTarget::Ally && pred(x))
            }
            Self::Target | Self::Enemies | Self::OtherEnemies => {
                items.iter().find(|x| target_of(x) == ProbeTarget::Enemy && pred(x))
            }
            Self::Bare | Self::Area => items.iter().find(|x| pred(x)),
        }
    }

    fn is_hostile(self) -> bool {
        matches!(self, Self::Target | Self::Enemies | Self::OtherEnemies | Self::Area)
    }

    fn matches_scope(self, filter: EffectScopeFilter) -> bool {
        match filter {
            EffectScopeFilter::All => true,
            EffectScopeFilter::StatusCaster => {
                matches!(self, Self::Bare | Self::Self_ | Self::Ally | Self::Allies | Self::Party)
            }
            EffectScopeFilter::StatusAlly => {
                matches!(
                    self,
                    Self::Bare | Self::Ally | Self::Allies | Self::FallenAllies | Self::Party | Self::Area
                )
            }
            EffectScopeFilter::StatusHostile => self == Self::Bare || self.is_hostile(),
        }
    }

    /// Canonical display order: closest to self first, furthest from self last.
    fn rank(self) -> u8 {
        match self {
            Self::Bare => 0,
            Self::Self_ => 1,
            Self::Ally => 2,
            Self::Allies => 3,
            Self::FallenAllies => 4,
            Self::Party => 5,
            Self::Target => 6,
            Self::Enemies => 7,
            Self::OtherEnemies => 8,
            Self::Area => 9,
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
    has_self_threat: bool,
    self_emitted_props: Vec<i32>,
    self_emitted_movement: bool,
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

/// Bitmask of sandbox participants (`Self_`, `Ally`, `Enemy`) that received an identical probed effect.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct RecipientMask(u8);

impl RecipientMask {
    const SELF: u8 = 1 << 0;
    const ALLY: u8 = 1 << 1;
    const ENEMY: u8 = 1 << 2;

    fn bit(target: super::probe::ProbeTarget) -> u8 {
        match target {
            super::probe::ProbeTarget::Self_ => Self::SELF,
            super::probe::ProbeTarget::Ally => Self::ALLY,
            super::probe::ProbeTarget::Enemy => Self::ENEMY,
        }
    }

    fn add(&mut self, target: super::probe::ProbeTarget) {
        self.0 |= Self::bit(target);
    }

    fn contains(self, target: super::probe::ProbeTarget) -> bool {
        self.0 & Self::bit(target) != 0
    }

    /// Maps the observed recipient subset to canonical [`EffectSection`] scope(s) via ONE shared rule covering every
    /// section in `dev/DETAILED_STATS.md` §1 (`Bare`, `Self`, `Ally`, `Allies`, `Fallen Allies`, `Party`, `Target`,
    /// `Enemies`, `Other Enemies`, `Area`).
    fn resolve(
        self,
        base_sec: EffectSection,
        is_aoe: bool,
        split_sections: bool,
    ) -> (EffectSection, Option<EffectSection>) {
        if !split_sections {
            return (base_sec, None);
        }
        let has_self = self.0 & Self::SELF != 0;
        let has_ally = self.0 & Self::ALLY != 0;
        let has_enemy = self.0 & Self::ENEMY != 0;

        let ally_sec = match base_sec {
            EffectSection::Ally | EffectSection::Allies | EffectSection::FallenAllies => base_sec,
            _ if is_aoe => EffectSection::Allies,
            _ => EffectSection::Ally,
        };
        let enemy_sec = match base_sec {
            EffectSection::Target | EffectSection::Enemies | EffectSection::OtherEnemies => base_sec,
            _ if is_aoe => EffectSection::Enemies,
            _ => EffectSection::Target,
        };

        match (has_self, has_ally, has_enemy) {
            (true, false, false) => (EffectSection::Self_, None),
            (false, true, false) => (ally_sec, None),
            (true, true, false) => (EffectSection::Party, None),
            (false, false, true) => (enemy_sec, None),
            (_, true, true) => (EffectSection::Area, None),
            (true, false, true) => {
                if base_sec == EffectSection::Area {
                    (EffectSection::Area, None)
                } else {
                    (EffectSection::Self_, Some(enemy_sec))
                }
            }
            (false, false, false) => (base_sec, None),
        }
    }
}

/// Coalesces identical probed items across `{Self_, Ally, Enemy}` into `(item, RecipientMask)` pairs while keeping
/// repeated hits on the same participant separate (so multi-hit strikes stay distinct while `Self_` + `Ally` becomes
/// `Effects (Party)` and `Ally` + `Enemy` becomes `Effects (Area)` for every effect kind).
fn coalesce_recipients<'a, T>(
    items: &'a [T],
    target_of: impl Fn(&T) -> super::probe::ProbeTarget,
    same_effect: impl Fn(&T, &T) -> bool,
) -> Vec<(&'a T, RecipientMask)> {
    let mut out: Vec<(&'a T, RecipientMask)> = Vec::new();
    for item in items {
        let t = target_of(item);
        if let Some((_, mask)) = out
            .iter_mut()
            .find(|(existing, mask)| !mask.contains(t) && same_effect(existing, item))
        {
            mask.add(t);
        } else {
            let mut mask = RecipientMask::default();
            mask.add(t);
            out.push((item, mask));
        }
    }
    out
}

impl<'a> SpecBuilder<'a> {
    pub(crate) fn new(ctx: &'a EvalContext<'a>) -> Self {
        Self::new_with_section(ctx, default_section(ctx.tables, ctx.ability))
    }

    pub(crate) fn new_with_section(ctx: &'a EvalContext<'a>, section: EffectSection) -> Self {
        Self {
            ctx,
            sections: Vec::new(),
            current_section: section,
            rows: Vec::new(),
            has_self_threat: false,
            self_emitted_props: Vec::new(),
            self_emitted_movement: false,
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

    /// Temporarily routes emitted rows into `section` without disturbing `self.current_section`.
    fn in_section(&mut self, section: EffectSection, f: impl FnOnce(&mut Self)) {
        let prev = self.current_section;
        if prev == section {
            f(self);
            return;
        }
        self.section(section);
        f(self);
        self.section(prev);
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
        if !indent && self.current_section == EffectSection::Self_ && !self.self_emitted_props.contains(&prop_id) {
            self.self_emitted_props.push(prop_id);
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
        let auto_formula =
            (formula.is_none() && prop_id == PROP_ATTACK_SPEED).then(|| attack_speed_formula(delta, &plain));
        let localized_formula = formula.map(crate::i18n::tr);
        let formula_ref = localized_formula.as_deref().or(auto_formula.as_deref());
        let html = wrap_formula(colored_delta(&plain, good, self.ctx.theme), formula_ref, self.ctx.theme);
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

    fn push_probed_prop(&mut self, indent: bool, prop_id: i32, tag: Option<&str>, default: f32) {
        let allow_self_fallback = !self.self_emitted_props.contains(&prop_id);
        let amount = self
            .ctx
            .find_probed_mod_inner(Some(self.current_section), prop_id, allow_self_fallback)
            .map_or(default, |m| m.amount);
        self.push_prop(indent, prop_id, amount, tag, None);
    }

    /// Emits `prop_id` using the live probed modifier amount for the current section (falling back to `default`).
    pub(crate) fn probed_prop(&mut self, prop_id: i32, default: f32) {
        self.push_probed_prop(false, prop_id, None, default);
    }

    /// Emits `prop_id` with a tag (e.g. `"Physical resistance check"`) using the live probed modifier for the current
    /// section (falling back to `default`).
    pub(crate) fn probed_prop_tag(&mut self, prop_id: i32, tag: &str, default: f32) {
        self.push_probed_prop(false, prop_id, Some(tag), default);
    }

    /// Indented `probed_prop` for passive upgrade / synergy rows.
    pub(crate) fn sub_probed_prop(&mut self, prop_id: i32, default: f32) {
        self.push_probed_prop(true, prop_id, None, default);
    }

    pub(crate) fn prop_formula(&mut self, prop_id: i32, delta: f32, formula: &str) {
        self.push_prop(false, prop_id, delta, None, Some(formula));
    }

    pub(crate) fn sub_prop_formula(&mut self, prop_id: i32, delta: f32, formula: &str) {
        self.push_prop(true, prop_id, delta, None, Some(formula));
    }

    pub(crate) fn prop_tag(&mut self, prop_id: i32, tag: &str, delta: f32) {
        self.push_prop(false, prop_id, delta, Some(tag), None);
    }

    /// Emits any additional `probed.modifiers` not in `handled_props` (e.g. a mod adding `PROP_DAMAGE_BONUS` to Shield
    /// Wall or `PROP_THREAT_DECREASE_RATE` to Rock Mastery / Shadow Form), routing every extra modifier to its true
    /// recipient section via the exact same [`coalesce_recipients`] + [`RecipientMask::resolve`] path as `emit_probed`
    /// (skipping Fatigue, which is shown in the header, and extreme regen-blocking sentinels `<= -500`).
    pub(crate) fn emit_extra_probed_mods(&mut self, handled_props: &[i32]) {
        let Some(probed) = self.ctx.probed else {
            return;
        };
        let filtered: Vec<&super::probe::ProbedModifier> = probed
            .modifiers
            .iter()
            .filter(|m| m.property != PROP_FATIGUE && !handled_props.contains(&m.property) && m.amount > -500.0)
            .collect();
        if filtered.is_empty() {
            return;
        }
        let is_aoe = is_aoe_ability(self.ctx.tables, self.ctx.ability);
        let base_sec = default_section(self.ctx.tables, self.ctx.ability);
        let grouped = coalesce_recipients(
            &filtered,
            |m| m.target,
            |a, b| a.property == b.property && (a.amount - b.amount).abs() < EPSILON,
        );
        for (m, mask) in grouped {
            let (s1, s2) = mask.resolve(base_sec, is_aoe, true);
            for sec in [Some(s1), s2].into_iter().flatten() {
                self.in_section(sec, |b| b.prop(m.property, m.amount));
            }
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
                self.rows
                    .push((format!("  {}", escape_html(&note)), String::new(), String::new()));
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

    /// Appends a weapon damage row with optional hand/modifier tag and returns `true` when a row was emitted. Hand
    /// qualifiers (`main hand`, `offhand`, `shield`) stay inline on `Physical damage`; hit modifiers (`Crit`,
    /// `3x Crit`, `Backstab`) fold onto a standardized indented sub-note (`(Critical hit)`, `(3x critical hit)`,
    /// `(Backstab)`) per `dev/DETAILED_STATS.md`.
    pub(crate) fn weapon_hit(&mut self, tag: Option<&str>, amount: Option<f32>) -> bool {
        if let Some(dmg) = amount.filter(|d| d.abs() >= EPSILON) {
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
            true
        } else {
            false
        }
    }

    /// Appends a parenthesized strike-modifier sub-note beneath a weapon hit using live localized `properties.gda`
    /// stat names (e.g. `  (+10 Attack)`, `  (+2 Armor penetration)`). Keeps attacker hit-roll and armor-penetration
    /// bonuses attached to the weapon strike instead of emitting recipient stat rows inside `Effects (Target)`.
    pub(crate) fn hit_prop(&mut self, prop_id: i32, delta: f32) {
        if delta.abs() < EPSILON {
            return;
        }
        let name = property_name_for_creature(self.ctx.world, self.ctx.tables, self.ctx.label_creature, prop_id);
        let (plain, _) = format_property_delta(prop_id, delta);
        self.rows.push((
            format!("  ({})", escape_html(&format!("{plain} {name}"))),
            String::new(),
            String::new(),
        ));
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
        let val = format_signed(delta, percent);
        let good = if positive_is_good {
            delta >= -EPSILON
        } else {
            delta <= EPSILON
        };
        self.push_row(indent, Some(good), label, val, None);
    }

    /// Appends a signed integer/float delta formatted cleanly with `+`/`-` and green/red color.
    pub(crate) fn signed(&mut self, label: &str, delta: f32, percent: bool, positive_is_good: bool) {
        self.push_signed(false, label, delta, percent, positive_is_good);
    }

    fn push_movement_speed(&mut self, indent: bool, tag: Option<&str>, default: f32) {
        if self.current_section == EffectSection::Self_ {
            self.self_emitted_movement = true;
        }
        let pct = self
            .ctx
            .find_probed_movement_inner(Some(self.current_section), !self.self_emitted_movement)
            .map_or(default, |m| m.pct);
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

    /// Canonical recipient section for caster threat: always `EffectSection::Self_` (keeping `Bare` only for
    /// single-creature live status tooltips).
    fn caster_threat_section(&self) -> EffectSection {
        if self.current_section == EffectSection::Bare {
            EffectSection::Bare
        } else {
            EffectSection::Self_
        }
    }

    /// Formats a flat caster threat delta (`+X` red, `-X` green) using one shared implementation for specs,
    /// `abi_base::threat_impact`, and generic script probes.
    fn format_flat_threat_row(&self, delta: f32) -> (String, String, String) {
        let threat_lbl = crate::i18n::tr("Threat");
        let val = format_signed(delta, false);
        let good = delta <= EPSILON;
        let lbl = format_row_label(&threat_lbl, None, self.ctx.theme);
        let html = colored_delta(&escape_html(&val), good, self.ctx.theme);
        (lbl, html, val)
    }

    /// Emits a flat caster threat delta (`+X` red, `-X` green) into `Effects (Self)`.
    pub(crate) fn self_threat(&mut self, delta: f32) {
        self.has_self_threat = true;
        let sec = self.caster_threat_section();
        let row = self.format_flat_threat_row(delta);
        self.in_section(sec, |b| b.rows.push(row));
    }

    /// Emits `Threat  Cleared` (green) into `Effects (Self)`.
    pub(crate) fn self_threat_cleared(&mut self) {
        self.has_self_threat = true;
        let sec = self.caster_threat_section();
        self.in_section(sec, |b| b.good("Threat", "Cleared"));
    }

    /// Emits a non-flat caster threat row (e.g. `"+5 / 4s"`, `"Top threat + 10"`, `"x2"`) into `Effects (Self)`.
    pub(crate) fn self_threat_text(&mut self, value: impl Into<String>, good: bool) {
        self.self_threat_labeled("Threat", value, good);
    }

    /// Emits a custom-labeled caster threat row (e.g. `"Threat on pull"`) into `Effects (Self)`.
    pub(crate) fn self_threat_labeled(&mut self, label: &str, value: impl Into<String>, good: bool) {
        self.has_self_threat = true;
        let sec = self.caster_threat_section();
        let val = value.into();
        self.in_section(sec, |b| {
            if good {
                b.good(label, val);
            } else {
                b.bad(label, val);
            }
        });
    }

    /// Emits `Threat  Cleared` (green) inside the current target section — ONLY for abilities whose script genuinely
    /// clears the target's own threat or threat table (Force Field, Distraction), never for caster threat.
    pub(crate) fn target_threat_cleared(&mut self) {
        self.good("Threat", "Cleared");
    }

    /// Canonical `Damage taken` percentage modifier (`+X%` red, `-X%` green — recipient-relative polarity).
    pub(crate) fn damage_taken(&mut self, pct: f32) {
        self.signed("Damage taken", pct, true, false);
    }

    /// Emits `Damage taken` from live-probed `PROP_DAMAGE_TAKEN` (fractional, e.g. `0.2` -> `+20%` red), falling back
    /// to `default_fraction` when unprobed.
    pub(crate) fn probed_damage_taken(&mut self, default_fraction: f32) {
        let frac = self
            .ctx
            .find_probed_mod(Some(self.current_section), PROP_DAMAGE_TAKEN)
            .map_or(default_fraction, |m| m.amount);
        self.damage_taken(frac * 100.0);
    }

    /// Emits reverse-synergy bonuses on a passive ability's tooltip into `Effects (Self)`, grouped alphabetically by
    /// each impacted active skill and using the exact same property/damage/status/immunity/threat formatting as specs.
    pub(crate) fn emit_reverse_synergies(&mut self, synergies: &[ReverseSynergy]) {
        if synergies.is_empty() {
            return;
        }
        let mut grouped: BTreeMap<(String, i32), Vec<&ReverseSynergy>> = BTreeMap::new();
        for syn in synergies {
            let active_name = ability_display_name(self.ctx.tables, syn.active_ability);
            grouped.entry((active_name, syn.active_ability)).or_default().push(syn);
        }
        self.in_section(EffectSection::Self_, |b| {
            for ((active_name, _), entries) in grouped {
                let start_len = b.rows.len();
                b.rows.push((escape_html(&active_name), String::new(), String::new()));
                for syn in entries {
                    for &(prop, delta) in &syn.modifier_deltas {
                        b.sub_prop(prop, delta);
                    }
                    if let Some((dt, delta)) = syn.damage_delta {
                        let dmg_label = format_damage_label(dt);
                        b.push_signed(true, &dmg_label, delta, false, true);
                    }
                    for status in &syn.added_statuses {
                        let val = status.duration_secs.map_or_else(
                            || crate::i18n::tr("Applied").into_owned(),
                            |s| format!("{}s", format_num(s)),
                        );
                        b.sub_plain(status.name, val);
                    }
                    for imm in &syn.added_immunities {
                        b.sub_good(imm.name, "Immune");
                    }
                    if let Some(threat) = syn.threat_delta {
                        b.push_signed(true, "Threat", threat, false, false);
                    }
                }
                if b.rows.len() == start_len + 1 {
                    b.rows.pop();
                }
            }
        });
    }

    /// Single shared renderer for probed script effects and live active status summaries, routing EVERY effect kind
    /// (damage, DoT, enchant, heal, mana/stamina, movement, status, immunity, modifier, threat) through ONE shared
    /// recipient-coalescing path (`coalesce_recipients` + `RecipientMask::resolve`) covering every canonical
    /// `EffectSection` (`Bare`, `Self_`, `Ally`, `Allies`, `FallenAllies`, `Party`, `Target`, `Enemies`,
    /// `OtherEnemies`, `Area`).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn emit_probed(
        &mut self,
        probed: &ProbedAbility,
        aoe: Option<(&'static str, f32)>,
        split_sections: bool,
    ) {
        use super::probe::{DamageHand, damage_type_label};

        let base_sec = self.current_section;
        let is_aoe = aoe.is_some()
            || probed.spawned_aoe
            || matches!(
                base_sec,
                EffectSection::Allies | EffectSection::FallenAllies | EffectSection::Enemies | EffectSection::Area
            );
        let expand_sections = |mask: RecipientMask| -> [Option<EffectSection>; 2] {
            let (first, second) = mask.resolve(base_sec, is_aoe, split_sections);
            [Some(first), second]
        };

        // Coalesce every probed effect kind through the exact same recipient router.
        let damages = coalesce_recipients(
            &probed.damages,
            |d| d.target,
            |a, b| a.damage_type == b.damage_type && a.hand == b.hand && (a.amount - b.amount).abs() < EPSILON,
        );
        let enchants = coalesce_recipients(
            &probed.enchant_damages,
            |e| e.target,
            |a, b| {
                a.damage_type == b.damage_type
                    && (a.amount - b.amount).abs() < EPSILON
                    && same_duration(a.duration_secs, b.duration_secs)
            },
        );
        let dots = coalesce_recipients(
            &probed.dots,
            |d| d.target,
            |a, b| {
                a.damage_type == b.damage_type
                    && (a.amount - b.amount).abs() < EPSILON
                    && same_duration(a.duration_secs, b.duration_secs)
            },
        );
        let heals = coalesce_recipients(
            &probed.heals,
            |h| h.target,
            |a, b| (a.amount - b.amount).abs() < EPSILON,
        );
        let mana_stamina = coalesce_recipients(
            &probed.mana_stamina,
            |m| m.target,
            |a, b| (a.amount - b.amount).abs() < EPSILON,
        );
        let movements = coalesce_recipients(
            &probed.movement_pcts,
            |m| m.target,
            |a, b| (a.pct - b.pct).abs() < EPSILON && same_duration(a.duration_secs, b.duration_secs),
        );
        let statuses = coalesce_recipients(
            &probed.statuses,
            |s| s.target,
            |a, b| a.name == b.name && same_duration(a.duration_secs, b.duration_secs),
        );
        let immunities = coalesce_recipients(
            &probed.immunities,
            |i| i.target,
            |a, b| a.name == b.name && same_duration(a.duration_secs, b.duration_secs),
        );
        let modifiers = coalesce_recipients(
            &probed.modifiers,
            |m| m.target,
            |a, b| {
                a.property == b.property
                    && (a.amount - b.amount).abs() < EPSILON
                    && same_duration(a.duration_secs, b.duration_secs)
            },
        );

        // Pre-compute unified per-section duration folding across all timed effect kinds: a section gets a single
        // `Duration  Xs` footer if and only if every duration-bearing item in that section shares one duration.
        let mut sec_durs: Vec<(EffectSection, Vec<Option<f32>>)> = Vec::new();
        let mut note_item_dur = |sec: EffectSection, dur: Option<f32>| {
            if let Some((_, list)) = sec_durs.iter_mut().find(|(s, _)| *s == sec) {
                list.push(dur);
            } else {
                sec_durs.push((sec, vec![dur]));
            }
        };
        for (e, mask) in &enchants {
            for sec in expand_sections(*mask).into_iter().flatten() {
                note_item_dur(sec, e.duration_secs);
            }
        }
        for (d, mask) in &dots {
            for sec in expand_sections(*mask).into_iter().flatten() {
                note_item_dur(sec, d.duration_secs);
            }
        }
        for (mv, mask) in &movements {
            for sec in expand_sections(*mask).into_iter().flatten() {
                note_item_dur(sec, mv.duration_secs);
            }
        }
        for (i, mask) in &immunities {
            for sec in expand_sections(*mask).into_iter().flatten() {
                note_item_dur(sec, i.duration_secs);
            }
        }
        for (m, mask) in &modifiers {
            for sec in expand_sections(*mask).into_iter().flatten() {
                note_item_dur(sec, m.duration_secs);
            }
        }

        // Pre-determine which section owns an AoE radius / persistent AoE duration (so `aoe_duration_secs` only
        // suppresses per-item duration folding in that AoE section, never in unrelated `Effects (Self)` sections).
        let aoe_owner_sec = if probed.aoe_duration_secs.is_some() {
            let mut active_secs: Vec<EffectSection> = Vec::new();
            let mut push_mask = |mask: RecipientMask| {
                for sec in expand_sections(mask).into_iter().flatten() {
                    if !active_secs.contains(&sec) {
                        active_secs.push(sec);
                    }
                }
            };
            for (_, m) in &damages {
                push_mask(*m);
            }
            for (_, m) in &enchants {
                push_mask(*m);
            }
            for (_, m) in &dots {
                push_mask(*m);
            }
            for (_, m) in &heals {
                push_mask(*m);
            }
            for (_, m) in &mana_stamina {
                push_mask(*m);
            }
            for (_, m) in &movements {
                push_mask(*m);
            }
            for (_, m) in &statuses {
                push_mask(*m);
            }
            for (_, m) in &immunities {
                push_mask(*m);
            }
            for (_, m) in &modifiers {
                push_mask(*m);
            }
            if split_sections {
                [
                    EffectSection::Area,
                    EffectSection::Enemies,
                    EffectSection::OtherEnemies,
                    EffectSection::Party,
                    EffectSection::Allies,
                    EffectSection::FallenAllies,
                    base_sec,
                ]
                .into_iter()
                .find(|s| active_secs.contains(s))
                .or_else(|| active_secs.first().copied())
            } else {
                Some(base_sec)
            }
        } else {
            None
        };

        let shared_section_dur = |sec: EffectSection| -> Option<f32> {
            if aoe_owner_sec == Some(sec) {
                return None;
            }
            let (_, durs) = sec_durs.iter().find(|(s, _)| *s == sec)?;
            let first = (*durs.first()?)?;
            if durs.iter().all(|d| same_duration(*d, Some(first))) {
                Some(first)
            } else {
                None
            }
        };
        let dur_covered_by_footer = |sec: EffectSection, dur: Option<f32>| -> bool {
            shared_section_dur(sec).is_some()
                || (aoe_owner_sec == Some(sec) && same_duration(dur, probed.aoe_duration_secs))
        };

        // 1. Direct weapon / spell impact damages.
        let dual_hands = probed.damages.iter().any(|d| d.hand == DamageHand::Main)
            && probed.damages.iter().any(|d| d.hand == DamageHand::Off);
        let mut primary_dmg_sec: Option<EffectSection> = None;
        for (dmg, mask) in &damages {
            for sec in expand_sections(*mask).into_iter().flatten() {
                primary_dmg_sec.get_or_insert(sec);
                self.in_section(sec, |b| {
                    let base_label = format_damage_label(dmg.damage_type);
                    let hand_tag = match (dual_hands, dmg.hand) {
                        (true, DamageHand::Main) => Some(crate::i18n::tr("main hand")),
                        (true, DamageHand::Off) => Some(crate::i18n::tr("offhand")),
                        _ => None,
                    };
                    let val = format_num(dmg.amount);
                    b.rows.push((
                        format_row_label(&base_label, hand_tag.as_deref(), b.ctx.theme),
                        val.clone(),
                        val,
                    ));
                });
            }
        }

        // 2. Probed target level/rank scaling (exact same helper as audited specs).
        if probed.target_scaling.is_some() {
            let scale_sec = primary_dmg_sec.unwrap_or_else(|| {
                if !split_sections || base_sec.is_hostile() {
                    base_sec
                } else {
                    EffectSection::Target
                }
            });
            self.in_section(scale_sec, |b| {
                let _ = b.emit_target_scaling();
            });
        }

        // 3. Weapon enchantment on-hit bonus damage (coatings / poisons / party weapon buffs).
        for (enc, mask) in &enchants {
            for sec in expand_sections(*mask).into_iter().flatten() {
                let covered = dur_covered_by_footer(sec, enc.duration_secs);
                self.in_section(sec, |b| {
                    let dtype = damage_type_label(enc.damage_type);
                    let label = if dtype.is_empty() {
                        crate::i18n::tr("Melee damage").into_owned()
                    } else {
                        let dt = crate::i18n::tr(dtype).to_lowercase();
                        crate::i18n::trf("Melee {0} damage", &[&dt])
                    };
                    let dur_tag = if !covered && !split_sections {
                        enc.duration_secs.map(|s| format!("{}s", format_num(s)))
                    } else {
                        None
                    };
                    let plain = format_signed(enc.amount, false);
                    b.rows.push((
                        format_row_label(&label, dur_tag.as_deref(), b.ctx.theme),
                        colored_delta(&plain, true, b.ctx.theme),
                        plain,
                    ));
                    if !covered
                        && split_sections
                        && let Some(secs) = enc.duration_secs
                    {
                        b.sub_duration(secs);
                    }
                });
            }
        }

        // 4. Damage over time.
        let dot_per_sec = !probed.damages.is_empty() || probed.aoe_duration_secs.is_some();
        for (dot, mask) in &dots {
            for sec in expand_sections(*mask).into_iter().flatten() {
                let covered = dur_covered_by_footer(sec, dot.duration_secs) || aoe_owner_sec == Some(sec);
                self.in_section(sec, |b| {
                    let base_label = format_damage_label(dot.damage_type);
                    let dur_tag = if !covered && !split_sections {
                        dot.duration_secs.map(|s| format!("{}s", format_num(s)))
                    } else {
                        None
                    };
                    let val = if dot_per_sec {
                        format!("{}/s", format_num(dot.amount))
                    } else {
                        format_num(dot.amount)
                    };
                    b.rows.push((
                        format_row_label(&base_label, dur_tag.as_deref(), b.ctx.theme),
                        val.clone(),
                        val,
                    ));
                    if !covered
                        && split_sections
                        && let Some(secs) = dot.duration_secs
                    {
                        b.sub_duration(secs);
                    }
                });
            }
        }

        // 5. Direct healing.
        for (heal, mask) in &heals {
            for sec in expand_sections(*mask).into_iter().flatten() {
                self.in_section(sec, |b| b.good("Health", format_signed(heal.amount, false)));
            }
        }

        // 6. Mana / Stamina restoration or drain.
        for (ms, mask) in &mana_stamina {
            for sec in expand_sections(*mask).into_iter().flatten() {
                let label = if matches!(sec, EffectSection::Self_ | EffectSection::Bare) {
                    ms.label
                } else {
                    "Mana / Stamina"
                };
                self.in_section(sec, |b| b.signed(label, ms.amount, false, true));
            }
        }

        // 7. Caster threat -> ONE canonical `self_threat*` path (`Effects (Self)`).
        if probed.threat_cleared {
            self.self_threat_cleared();
        } else if let Some(flat) = probed.threat_flat {
            self.self_threat(flat);
        }

        // 8. Movement speed (participates in unified per-section duration folding).
        for (m, mask) in &movements {
            for sec in expand_sections(*mask).into_iter().flatten() {
                let covered = dur_covered_by_footer(sec, m.duration_secs);
                self.in_section(sec, |b| {
                    let dur_tag = if !covered && !split_sections {
                        m.duration_secs.map(|s| format!("{}s", format_num(s)))
                    } else {
                        None
                    };
                    let plain = format_signed(m.pct, true);
                    let move_lbl = crate::i18n::tr("Movement speed");
                    b.rows.push((
                        format_row_label(&move_lbl, dur_tag.as_deref(), b.ctx.theme),
                        colored_delta(&plain, m.pct >= -EPSILON, b.ctx.theme),
                        plain,
                    ));
                    if !covered
                        && split_sections
                        && let Some(secs) = m.duration_secs
                    {
                        b.sub_duration(secs);
                    }
                });
            }
        }

        // 9. Dispels & crowd-control statuses.
        if probed.dispelled {
            let dispel_sec = if !split_sections || base_sec.is_hostile() {
                base_sec
            } else if is_aoe {
                EffectSection::Enemies
            } else {
                EffectSection::Target
            };
            self.in_section(dispel_sec, |b| b.note("Dispels magical effects"));
        }
        for (status, mask) in &statuses {
            for sec in expand_sections(*mask).into_iter().flatten() {
                self.in_section(sec, |b| {
                    let val = status.duration_secs.map_or_else(
                        || crate::i18n::tr("Applied").into_owned(),
                        |s| format!("{}s", format_num(s)),
                    );
                    b.plain(status.name, val);
                });
            }
        }

        // 10. Immunities.
        let immune_lbl = crate::i18n::tr("Immune");
        for (imm, mask) in &immunities {
            for sec in expand_sections(*mask).into_iter().flatten() {
                let covered = dur_covered_by_footer(sec, imm.duration_secs);
                self.in_section(sec, |b| {
                    let dur_tag = if !covered && !split_sections {
                        imm.duration_secs.map(|s| format!("{}s", format_num(s)))
                    } else {
                        None
                    };
                    let imm_name = crate::i18n::tr(imm.name);
                    b.rows.push((
                        format_row_label(&imm_name, dur_tag.as_deref(), b.ctx.theme),
                        colored_delta(&immune_lbl, true, b.ctx.theme),
                        immune_lbl.clone().into_owned(),
                    ));
                    if !covered
                        && split_sections
                        && let Some(secs) = imm.duration_secs
                    {
                        b.sub_duration(secs);
                    }
                });
            }
        }

        // 11. Property modifiers.
        for (m, mask) in &modifiers {
            for sec in expand_sections(*mask).into_iter().flatten() {
                let covered = dur_covered_by_footer(sec, m.duration_secs);
                self.in_section(sec, |b| {
                    let dur_tag = if !covered && !split_sections {
                        m.duration_secs.map(|s| format!("{}s", format_num(s)))
                    } else {
                        None
                    };
                    b.push_prop(false, m.property, m.amount, dur_tag.as_deref(), None);
                    if !covered
                        && split_sections
                        && let Some(secs) = m.duration_secs
                    {
                        b.sub_duration(secs);
                    }
                });
            }
        }

        // Flush & merge buckets, then snapshot top-level effect counts BEFORE appending AoE / Duration footers so a
        // 1-effect AoE indents both Radius and Duration consistently instead of mixing indented Radius + flush Duration.
        self.flush_and_merge();
        let primary_counts: Vec<(EffectSection, usize)> = self
            .sections
            .iter()
            .map(|(sec, rows)| (*sec, rows.iter().filter(|(l, _, _)| !l.starts_with("  ")).count()))
            .collect();
        let primary_count_of =
            |sec: EffectSection| -> usize { primary_counts.iter().find(|(s, _)| *s == sec).map_or(0, |(_, n)| *n) };

        // Pick the AoE-affected section in priority order (Area > Enemies > OtherEnemies > Party > Allies >
        // FallenAllies > base_sec > first section), falling back to `base_sec` when `emit_probed` emitted no rows yet
        // (e.g. a pure persistent-AoE ability where only `aoe` / `aoe_duration_secs` were captured).
        let primary_aoe_sec = if split_sections {
            [
                EffectSection::Area,
                EffectSection::Enemies,
                EffectSection::OtherEnemies,
                EffectSection::Party,
                EffectSection::Allies,
                EffectSection::FallenAllies,
                base_sec,
            ]
            .into_iter()
            .find(|&s| self.has_section_rows(s))
            .or_else(|| self.sections.first().map(|(s, _)| *s))
            .or(Some(base_sec))
        } else {
            self.sections.first().map(|(s, _)| *s).or(Some(base_sec))
        };

        if let Some((aoe_label, radius)) = aoe
            && radius > 0.0
            && let Some(sec) = primary_aoe_sec
        {
            let single = primary_count_of(sec) == 1;
            let val = format!("{}m", format_num(radius));
            let cone_angle = (self.ctx.ability > 0)
                .then(|| ability_cone_angle(self.ctx.tables, self.ctx.ability))
                .flatten();
            self.in_section(sec, |b| {
                if single {
                    b.sub_plain(aoe_label, val);
                    if let Some(angle) = cone_angle {
                        b.sub_plain("Cone angle", format!("{}°", format_num(angle)));
                    }
                } else {
                    b.plain(aoe_label, val);
                    if let Some(angle) = cone_angle {
                        b.plain("Cone angle", format!("{}°", format_num(angle)));
                    }
                }
            });
        }

        let mut footer_durs: Vec<(EffectSection, f32)> = Vec::new();
        for &(sec, _) in &sec_durs {
            if let Some(secs) = shared_section_dur(sec)
                && !footer_durs.iter().any(|&(s, _)| s == sec)
            {
                footer_durs.push((sec, secs));
            }
        }
        if let Some(aoe_dur) = probed.aoe_duration_secs
            && aoe_dur > 0.0
            && let Some(sec) = primary_aoe_sec
            && !footer_durs.iter().any(|&(s, _)| s == sec)
        {
            footer_durs.push((sec, aoe_dur));
        }
        if let Some(fb_dur) = probed.fallback_duration_secs
            && fb_dur > 0.0
            && let Some(sec) = self.sections.first().map(|(s, _)| *s)
            && !footer_durs.iter().any(|&(s, _)| s == sec)
        {
            footer_durs.push((sec, fb_dur));
        }

        for (sec, secs) in footer_durs {
            let count = primary_count_of(sec);
            let single = count == 1;
            self.in_section(sec, |b| {
                if single {
                    b.sub_duration(secs);
                } else {
                    b.duration(secs);
                }
            });
        }
    }

    fn flush_and_merge(&mut self) {
        if !self.rows.is_empty() {
            let rows = std::mem::take(&mut self.rows);
            self.sections.push((self.current_section, rows));
        }
        let mut merged: Vec<(EffectSection, Vec<(String, String, String)>)> = Vec::new();
        for (sec, rows) in std::mem::take(&mut self.sections) {
            if rows.is_empty() {
                continue;
            }
            if let Some((_, existing)) = merged.iter_mut().find(|(s, _)| *s == sec) {
                existing.extend(rows);
            } else {
                merged.push((sec, rows));
            }
        }
        self.sections = merged;
    }

    fn has_section_rows(&self, sec: EffectSection) -> bool {
        self.sections.iter().any(|(s, rows)| *s == sec && !rows.is_empty())
            || (self.current_section == sec && !self.rows.is_empty())
    }

    fn finish(mut self, filter: EffectScopeFilter) -> String {
        self.flush_and_merge();
        // Automatically surface `abi_base.gda` `threat_impact` (`rules_core.ncs`: `threat_impact * 10` generated on
        // the caster upon hostile impact) under `Effects (Self)` via the exact same flat-threat formatter.
        let threat_impact = if self.ctx.ability > 0 {
            abi_base::threat_impact(self.ctx.tables, self.ctx.ability)
        } else {
            0.0
        };
        if filter == EffectScopeFilter::All && threat_impact.abs() >= EPSILON {
            let has_hostile = self.sections.iter().any(|(sec, _)| sec.is_hostile());
            if !self.has_self_threat && has_hostile {
                let row = self.format_flat_threat_row(threat_impact * 10.0);
                if let Some((_, self_rows)) = self.sections.iter_mut().find(|(sec, _)| *sec == EffectSection::Self_) {
                    let mut insert_at = self_rows
                        .windows(2)
                        .position(|w| !w[0].0.starts_with("  ") && w[0].2.is_empty() && w[1].0.starts_with("  "))
                        .unwrap_or(self_rows.len());
                    if insert_at > 0 && self_rows[insert_at - 1].0.is_empty() && self_rows[insert_at - 1].2.is_empty() {
                        insert_at -= 1;
                    }
                    self_rows.insert(insert_at, row);
                } else {
                    self.sections.push((EffectSection::Self_, vec![row]));
                }
            }
        }
        if filter != EffectScopeFilter::All {
            let mut filtered: Vec<_> = self
                .sections
                .iter()
                .filter(|(sec, _)| sec.matches_scope(filter))
                .cloned()
                .collect();
            // Dual-target abilities written under `Effects (Target)` (e.g. Force Field `17019`) have no `Ally`/`Party`
            // section, so when cast on a friendly ally `StatusAlly` includes `Target` without leaking `Self_` (even if
            // the spell also has a secondary `Effects (Area)` combo block like Shockwave).
            if filter == EffectScopeFilter::StatusAlly {
                let has_friendly_section = filtered.iter().any(|(sec, _)| {
                    matches!(
                        sec,
                        EffectSection::Bare
                            | EffectSection::Ally
                            | EffectSection::Allies
                            | EffectSection::FallenAllies
                            | EffectSection::Party
                    )
                });
                let targets_friendly =
                    abi_base::target_type(self.ctx.tables, self.ctx.ability).unwrap_or(0) & TARGET_FRIENDLY != 0;
                if !has_friendly_section && (filtered.is_empty() || targets_friendly) {
                    filtered.extend(
                        self.sections
                            .iter()
                            .filter(|(sec, _)| *sec == EffectSection::Target)
                            .cloned(),
                    );
                }
            }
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
    let is_aoe = is_aoe_ability(tables, ability);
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
            if self_bit {
                EffectSection::Party
            } else {
                EffectSection::Allies
            }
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

/// Unified fallback renderer for unspec'd / modded abilities combining `passive_abilities.gda` rows, live probed
/// effects, reverse synergies, and AoE fallback inside ONE [`SpecBuilder`] pass (eliminating duplicate `"Effects (Self)"`
/// headers and sharing one column layout across all sections).
#[allow(clippy::too_many_arguments)]
pub(crate) fn format_fallback_ability_html(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    snapshot: &CasterSnapshot,
    ability: i32,
    probed: Option<&ProbedAbility>,
    synergies: &[ReverseSynergy],
    aoe: Option<(&'static str, f32)>,
    theme: TooltipTheme,
) -> String {
    let ctx = EvalContext {
        world,
        tables,
        creature,
        label_creature: creature,
        snapshot,
        ability,
        probed,
        theme,
    };
    let mut builder = SpecBuilder::new(&ctx);
    // Emit probed effects FIRST (before passive rows) so `emit_probed`'s AoE section picker never mistakes
    // passive `Effects (Self)` rows for the AoE's target section; then prepend passive rows to `Effects (Self)`.
    if let Some(probed) = probed {
        builder.emit_probed(probed, aoe, true);
    } else if let Some((label, radius)) = aoe
        && radius > 0.0
    {
        let sec = default_section(tables, ability);
        builder.in_section(sec, |b| {
            b.plain(label, format!("{}m", format_num(radius)));
            if let Some(angle) = ability_cone_angle(tables, ability) {
                b.plain("Cone angle", format!("{}°", format_num(angle)));
            }
        });
    }
    let p_rows = passive_rows(world, tables, creature, ability, theme);
    if !p_rows.is_empty() {
        builder.flush_and_merge();
        if let Some((_, self_rows)) = builder
            .sections
            .iter_mut()
            .find(|(sec, _)| *sec == EffectSection::Self_)
        {
            self_rows.splice(0..0, p_rows);
        } else {
            builder.sections.push((EffectSection::Self_, p_rows));
        }
    }
    if !synergies.is_empty() {
        builder.emit_reverse_synergies(synergies);
    }
    builder.finish(EffectScopeFilter::All)
}

/// Formats a generic probed ability through the exact same [`SpecBuilder`] pipeline as audited specs, routing every
/// probed effect kind to its canonical recipient section (`Effects (Self)`, `Effects (Ally)`, `Effects (Allies)`,
/// `Effects (Fallen Allies)`, `Effects (Party)`, `Effects (Target)`, `Effects (Enemies)`, `Effects (Other Enemies)`,
/// `Effects (Area)`), applying unified column alignment and `abi_base::threat_impact`.
#[cfg(test)]
pub(crate) fn format_probed_ability_spec_html(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    ability: i32,
    probed: &ProbedAbility,
    aoe: Option<(&'static str, f32)>,
    theme: TooltipTheme,
) -> String {
    let snapshot = CasterSnapshot::from_world(world, creature);
    format_fallback_ability_html(
        world,
        tables,
        creature,
        &snapshot,
        ability,
        Some(probed),
        &[],
        aoe,
        theme,
    )
}

/// Formats reverse-synergy bonuses through [`SpecBuilder`] (test helper sharing the exact production path).
#[cfg(test)]
pub(crate) fn format_reverse_synergies_html(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    synergies: &[ReverseSynergy],
    theme: TooltipTheme,
) -> String {
    let snapshot = CasterSnapshot::default();
    let ctx = EvalContext {
        world,
        tables,
        creature,
        label_creature: creature,
        snapshot: &snapshot,
        ability: 0,
        probed: None,
        theme,
    };
    let mut builder = SpecBuilder::new_with_section(&ctx, EffectSection::Self_);
    builder.emit_reverse_synergies(synergies);
    builder.finish(EffectScopeFilter::All)
}

/// Formats a single-section probed effect summary (e.g. live active status effects on one creature under `"Effects"`)
/// through [`SpecBuilder`] without splitting sections.
pub(crate) fn format_probed_single_section_html(
    world: &World,
    tables: &dyn Data,
    creature: Option<u32>,
    probed: &ProbedAbility,
    aoe: Option<(&'static str, f32)>,
    title: &str,
    theme: TooltipTheme,
) -> String {
    let snapshot = CasterSnapshot::default();
    let ctx = EvalContext {
        world,
        tables,
        creature,
        label_creature: creature,
        snapshot: &snapshot,
        ability: 0,
        probed: Some(probed),
        theme,
    };
    let mut builder = SpecBuilder::new_with_section(&ctx, EffectSection::from_title(title));
    builder.emit_probed(probed, aoe, false);
    builder.finish(EffectScopeFilter::All)
}
