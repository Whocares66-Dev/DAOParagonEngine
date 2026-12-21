//! Exact `DAOTurnBased` Scaleform UI integration (`turnorder.swf` and `turnbased_tactics.swf`)
//! hosted natively via `paragon_mod_sdk::scaleform`.

use std::collections::HashMap;
use std::fmt::Write;

use paragon_mod_sdk::engine::{CursorTarget, InputFrame};
use paragon_mod_sdk::i18n::Catalog;
use paragon_mod_sdk::{MovieSpec, ScaleformValue, log, property, scaleform};

use crate::core::machine::TurnMachine;
use crate::core::rules::BASE_TURN_MS;
use crate::core::types::{
    CreatureSheetFacts, HoverPreview, OrderSlot, PartyControl, TurnBudgetView, TurnPhase, WeaponKind,
};
use crate::world_view::{FrameWorld, SheetTableCache, object_tag};

const TURNORDER_SWF: &[u8] = include_bytes!("../ui/turnorder.swf");
const TACTICS_SWF: &[u8] = include_bytes!("../ui/turnbased_tactics.swf");

const MOVIE_TURNORDER: &str = "turnorder";
const MOVIE_TACTICS: &str = "tactics";
const CLIP_TACTICS_HOST: &str = "TurnBasedTactics_mc";
const SWF_TACTICS_CHILD: &str = "turnbased_tactics.swf";

const BAR_VERSION: i32 = 14;
const PREVIEW_VERSION: i32 = 5;
const SHEET_VERSION: i32 = 1;
const BAR_ROW_MAX: usize = 10;

const CARD_SEP: char = '\u{001E}';
const FIELD_SEP: char = '\u{001F}';

/// State for `turnorder.swf` and `turnbased_tactics.swf` Scaleform callbacks and encoded payloads.
#[derive(Default)]
pub struct TurnScaleformUi {
    view_payload: String,
    preview_payload: String,
    sheet_payload: String,
    words_payload: String,
    /// Per-creature tactics checkbox state (`-1` hidden/hero, `0` manual, `1` use tactics).
    tactics_boxes: HashMap<u32, i32>,
    last_tactics_boxes: HashMap<u32, i32>,
    /// Scroll offset and hovered combatant card on the turn order bar.
    pub scroll_offset: usize,
    pub hovered_fighter: Option<u32>,
    /// Queued UI actions from Scaleform clicks, drained during `post_tick`.
    end_turn: bool,
    delay_turn: bool,
    focus_id: Option<u32>,
    scroll_delta: i32,
    inspect_id: Option<Option<u32>>,
    tactics_clicks: Vec<(u32, bool)>,
}

impl TurnScaleformUi {
    /// Registers `turnorder.swf`, `turnbased_tactics.swf`, and `TB_` / `TurnBased_` callback prefixes.
    pub fn register() {
        scaleform::register_movie_spec(MovieSpec::new(MOVIE_TURNORDER, TURNORDER_SWF).is_hud());
        scaleform::register_child_swf(SWF_TACTICS_CHILD, TACTICS_SWF);
        scaleform::load_into(MOVIE_TACTICS, CLIP_TACTICS_HOST, SWF_TACTICS_CHILD);

        scaleform::register_external_prefix("TB_", 0);
        scaleform::register_external_prefix("TurnBased_", 0);
        scaleform::register_fscommand_prefix("TB_", 0);
        scaleform::register_fscommand_prefix("TurnBased_", 0);
    }

    pub fn set_words_payload(&mut self, payload: String) {
        self.words_payload = payload;
    }

    pub fn reset_for_load(&mut self) {
        self.scroll_offset = 0;
        self.hovered_fighter = None;
    }

    /// Handles synchronous `ExternalInterface.call` polls from `turnorder.swf` and `turnbased_tactics.swf`.
    pub fn on_external_call(&self, name: &str, args: &[ScaleformValue]) -> Option<ScaleformValue> {
        match name {
            "TB_GetView" => Some(ScaleformValue::String(self.view_payload.clone())),
            "TB_GetPreview" => Some(ScaleformValue::String(self.preview_payload.clone())),
            "TB_GetSheet" => Some(ScaleformValue::String(self.sheet_payload.clone())),
            "TB_GetWords" => Some(ScaleformValue::String(self.words_payload.clone())),
            "TB_GetShow" => Some(ScaleformValue::String(String::new())),
            "TurnBased_TacticsBox" => {
                let id = args.first().and_then(parse_id_arg);
                let state = id.and_then(|id| self.tactics_boxes.get(&id).copied()).unwrap_or(-1);
                Some(ScaleformValue::Number(f64::from(state)))
            }
            _ => None,
        }
    }

    /// Handles synchronous `fscommand` notifications from `turnorder.swf` and `turnbased_tactics.swf`.
    pub fn on_fscommand(&mut self, name: &str, args: &str) -> Option<ScaleformValue> {
        match name {
            "TB_EndTurn" => {
                self.end_turn = true;
                Some(ScaleformValue::Undefined)
            }
            "TB_Delay" => {
                self.delay_turn = true;
                Some(ScaleformValue::Undefined)
            }
            "TB_Focus" => {
                if let Ok(id) = args.trim().parse::<u32>() {
                    self.focus_id = Some(id);
                }
                Some(ScaleformValue::Undefined)
            }
            "TB_Scroll" => {
                if let Ok(delta) = args.trim().parse::<i32>() {
                    self.scroll_delta = self.scroll_delta.saturating_add(delta);
                }
                Some(ScaleformValue::Undefined)
            }
            "TB_Inspect" => {
                let trimmed = args.trim();
                let target = if trimmed.is_empty() {
                    None
                } else {
                    trimmed.parse::<u32>().ok()
                };
                self.inspect_id = Some(target);
                Some(ScaleformValue::Undefined)
            }
            "TB_Cleared" | "TB_ShowCleared" => Some(ScaleformValue::Undefined),
            "TurnBased_TacticsSays" => {
                if let Some(msg) = args.strip_prefix('!') {
                    log::warn(&format!("turnbased_tactics: {msg}"));
                } else {
                    log::info(&format!("turnbased_tactics: {args}"));
                }
                Some(ScaleformValue::Undefined)
            }
            "TurnBased_UseWhenTurnBased" => {
                let mut parts = args.split_whitespace();
                if let (Some(id_str), Some(val_str)) = (parts.next(), parts.next())
                    && let Ok(id) = id_str.parse::<u32>()
                {
                    let use_tactics = val_str == "1";
                    self.tactics_clicks.push((id, use_tactics));
                }
                Some(ScaleformValue::Undefined)
            }
            _ => None,
        }
    }

    /// Drains queued clicks/actions into `machine`, then encodes fresh `TB_GetView`, `TB_GetPreview`,
    /// `TB_GetSheet`, and `TurnBased_TacticsBox` snapshots for the next Ruffle tick.
    /// Returns any creature ID requested by a `TB_Focus` card click.
    pub fn sync(
        &mut self,
        machine: &mut TurnMachine,
        frame_world: &FrameWorld,
        sheet_tables: &mut SheetTableCache,
        input: &InputFrame,
        preview: &HoverPreview,
        catalog: &Catalog,
    ) -> Option<u32> {
        let end_turn = std::mem::replace(&mut self.end_turn, false);
        let delay_turn = std::mem::replace(&mut self.delay_turn, false);
        let focus_id = self.focus_id.take();
        let scroll_delta = std::mem::replace(&mut self.scroll_delta, 0);
        let inspect_change = self.inspect_id.take();
        let tactics_clicks = std::mem::take(&mut self.tactics_clicks);

        if end_turn {
            machine.request_end_turn();
        }
        if delay_turn {
            machine.request_delay_turn();
        }
        if let Some(inspect) = inspect_change {
            self.hovered_fighter = inspect;
        }

        let has_module = frame_world.has_module;
        if !tactics_clicks.is_empty() && has_module {
            let hero = frame_world.hero;
            let default_control = machine.settings.party_control;
            for (id, use_tactics) in tactics_clicks {
                if id != hero
                    && let Some(tag) = object_tag(id)
                    && !tag.is_empty()
                {
                    let control = if use_tactics {
                        PartyControl::Tactics
                    } else {
                        PartyControl::Manual
                    };
                    machine.party_tactics.set_control(&tag, false, control, default_control);
                }
            }
        }

        let (view_w, view_h) = input.ui_viewport();

        // Read hovered creature sheet if inspecting a card on the turn order bar.
        let sheet_payload = if let Some(id) = self.hovered_fighter
            && has_module
        {
            sheet_tables
                .read_creature_sheet(id)
                .map_or_default(|facts| encode_sheet(&facts, catalog))
        } else {
            String::new()
        };

        // Compute Tactics checkbox states for all party members & pool followers.
        let mut tactics_boxes = HashMap::new();
        let mut tactics_changed = false;
        if has_module {
            let hero = frame_world.hero;
            let ids = frame_world.party.pool_members();
            let default_control = machine.settings.party_control;
            for id in ids {
                if id == hero {
                    tactics_boxes.insert(id, -1);
                } else if let Some(tag) = object_tag(id) {
                    let ticked =
                        machine.party_tactics.effective_control(&tag, false, default_control) == PartyControl::Tactics;
                    tactics_boxes.insert(id, i32::from(ticked));
                }
            }
            if self.last_tactics_boxes != tactics_boxes {
                self.last_tactics_boxes = tactics_boxes.clone();
                tactics_changed = true;
            }
        }
        if tactics_changed {
            scaleform::queue_invoke(MOVIE_TACTICS, "_root.TurnBasedTactics_mc", "Refresh", Vec::new());
        }

        let hovered_world_creature = match input.cursor_target() {
            CursorTarget::Object(id) => id,
            _ => 0,
        };

        let Some(budget) = machine.budget_view() else {
            self.scroll_offset = 0;
            self.hovered_fighter = None;
            scaleform::set_movie_visible(MOVIE_TURNORDER, false);
            self.view_payload = encode_inactive_bar(view_w, view_h);
            self.preview_payload = encode_no_preview(0.0, false, 0);
            self.sheet_payload.clear();
            self.tactics_boxes = tactics_boxes;
            return focus_id;
        };

        let raw_slots = machine.order.upcoming_slots(64);
        let cards = collect_cards(machine, frame_world, &raw_slots, budget.round);
        let total_cards = cards.len();

        let max_scroll = total_cards.saturating_sub(BAR_ROW_MAX);
        if scroll_delta != 0 {
            let next = (self.scroll_offset as isize + scroll_delta as isize).clamp(0, max_scroll as isize);
            self.scroll_offset = next as usize;
        } else {
            self.scroll_offset = self.scroll_offset.min(max_scroll);
        }
        let before = self.scroll_offset;
        let shown = total_cards.saturating_sub(before).min(BAR_ROW_MAX);
        let after = total_cards.saturating_sub(before + shown);

        let view_payload = encode_bar(&budget, &cards, (before, shown, after), (view_w, view_h));
        let preview_payload = encode_preview(preview, &budget, (view_w, view_h), hovered_world_creature);
        let bar_visible = !input.any_screen_open;

        scaleform::set_movie_visible(MOVIE_TURNORDER, bar_visible);
        self.view_payload = view_payload;
        self.preview_payload = preview_payload;
        self.sheet_payload = sheet_payload;
        self.tactics_boxes = tactics_boxes;
        focus_id
    }
}

fn parse_id_arg(arg: &ScaleformValue) -> Option<u32> {
    match arg {
        ScaleformValue::String(s) => s.trim().parse::<u32>().ok(),
        ScaleformValue::Number(n) if n.is_finite() && *n >= 0.0 => Some(n.round() as u32),
        _ => None,
    }
}

struct EncodedCard {
    id: u32,
    side: i32,
    rank: i32,
    health_pct: i32,
    down: bool,
    current: bool,
    yours: bool,
    round: u32,
    name: String,
    tag: String,
    portrait: String,
    energy_pct: i32,
    mana: bool,
    owed_ms: i32,
    waits: bool,
    pending_ability: i32,
    icon: String,
    pending_name: String,
    walk_cut: bool,
    reserved_pct: i32,
}

fn collect_cards(
    machine: &TurnMachine,
    frame_world: &FrameWorld,
    slots: &[OrderSlot],
    base_round: u32,
) -> Vec<EncodedCard> {
    let default_control = machine.settings.party_control;
    let mut out = Vec::new();
    let mut round = base_round;

    for slot in slots {
        match *slot {
            OrderSlot::RoundDivider { round: next_round } => {
                round = next_round;
            }
            OrderSlot::Fighter { id, is_active } => {
                let Some(fighter) = machine.order.fighter(id) else {
                    continue;
                };
                let snap = &fighter.last_snapshot;
                let side = if fighter.is_party { 0 } else { 2 };
                let rank = if fighter.is_party { 0 } else { snap.rank };
                let health_pct =
                    ((snap.health_current / snap.health_total.max(1.0)).clamp(0.0, 1.0) * 100.0).round() as i32;
                let energy_pct =
                    ((snap.energy_current / snap.energy_total.max(1.0)).clamp(0.0, 1.0) * 100.0).round() as i32;
                let reserved_pct =
                    ((snap.energy_reserved / snap.energy_total.max(1.0)).clamp(0.0, 1.0) * 100.0).round() as i32;
                let yours = fighter.is_party
                    && machine
                        .party_tactics
                        .effective_control(&fighter.tag, fighter.is_hero, default_control)
                        == PartyControl::Manual;

                let portrait = frame_world.portrait_name(id).map_or_default(|name| {
                    if name.is_empty() || name.contains('.') {
                        name.to_owned()
                    } else {
                        format!("{name}.dds")
                    }
                });

                let pending = machine.pending_action(id);
                let (owed_ms, pending_ability) = match pending {
                    Some(p) => (p.owed_ms, if p.ability > 0 { p.ability } else { -1 }),
                    None => (0, 0),
                };

                out.push(EncodedCard {
                    id,
                    side,
                    rank,
                    health_pct,
                    down: snap.dead,
                    current: is_active,
                    yours,
                    round,
                    name: fighter.name.clone(),
                    tag: fighter.tag.clone(),
                    portrait,
                    energy_pct,
                    mana: snap.is_mage,
                    owed_ms,
                    waits: fighter.delayed_this_round,
                    pending_ability,
                    icon: String::new(),
                    pending_name: String::new(),
                    walk_cut: false,
                    reserved_pct,
                });
            }
        }
    }
    out
}

fn push_clean(out: &mut String, text: &str) {
    out.push(FIELD_SEP);
    for c in text.chars() {
        if c >= ' ' {
            out.push(c);
        }
    }
}

fn encode_inactive_bar(w: i32, h: i32) -> String {
    let mut out = BAR_VERSION.to_string();
    let _ = write!(
        out,
        "{s}0{s}0{s}0{s}0{s}0.0{s}0.0{s}0.0{s}0.0{s}4.0{s}0.0{s}0{s}0.0{s}0{s}0{s}0{s}0{s}{s}{w}{s}{h}",
        s = FIELD_SEP
    );
    out
}

fn encode_bar(
    budget: &TurnBudgetView,
    cards: &[EncodedCard],
    (before, shown, after): (usize, usize, usize),
    (w, h): (i32, i32),
) -> String {
    let player_turn = matches!(
        budget.phase,
        TurnPhase::AwaitingPlayer | TurnPhase::ExecutingPlayer | TurnPhase::Settling
    );
    let delay_code = if !player_turn {
        0
    } else if budget.can_delay {
        1
    } else {
        2
    };
    let move_left = budget.remaining_meters().max(0.0);
    let move_max = (budget.total_secs() * budget.pace_mps.max(0.1)).max(move_left);
    let time_left = budget.remaining_secs().max(0.0);
    let time_total = budget.total_secs().max(0.1);
    let turn_secs = BASE_TURN_MS as f32 / 1000.0;
    let rolled_secs = (budget.carry_in_ms.max(0) as f32) / 1000.0;

    let mut out = BAR_VERSION.to_string();
    let _ = write!(
        out,
        "{s}1{s}{round}{s}{cur}{s}{pt}{s}{ml:.1}{s}{mm:.1}{s}{tl:.1}{s}{tt:.1}{s}{ts:.1}{s}0.0{s}{delay}{s}{rol:.1}{s}{paused}{s}{before}{s}{shown}{s}{after}{s}{s}{w}{s}{h}",
        s = FIELD_SEP,
        round = budget.round,
        cur = budget.active_id,
        pt = i32::from(player_turn),
        ml = move_left,
        mm = move_max,
        tl = time_left,
        tt = time_total,
        ts = turn_secs,
        delay = delay_code,
        rol = rolled_secs,
        paused = i32::from(budget.player_paused),
    );

    for card in cards {
        out.push(CARD_SEP);
        let _ = write!(
            out,
            "{id}{s}{side}{s}{rank}{s}{hp}{s}{down}{s}{cur}{s}{yours}{s}{round}",
            s = FIELD_SEP,
            id = card.id,
            side = card.side,
            rank = card.rank,
            hp = card.health_pct,
            down = i32::from(card.down),
            cur = i32::from(card.current),
            yours = i32::from(card.yours),
            round = card.round,
        );
        push_clean(&mut out, &card.name);
        push_clean(&mut out, &card.tag);
        push_clean(&mut out, &card.portrait);
        let _ = write!(
            out,
            "{s}{en}{s}{mana}{s}{owed:.1}{s}{waits}{s}{pab}",
            s = FIELD_SEP,
            en = card.energy_pct,
            mana = i32::from(card.mana),
            owed = (card.owed_ms.max(0) as f32) / 1000.0,
            waits = i32::from(card.waits),
            pab = card.pending_ability,
        );
        push_clean(&mut out, &card.icon);
        push_clean(&mut out, &card.pending_name);
        let _ = write!(
            out,
            "{s}{wc}{s}{res}",
            s = FIELD_SEP,
            wc = i32::from(card.walk_cut),
            res = card.reserved_pct,
        );
    }
    out
}

fn encode_no_preview(cost_secs: f32, spills: bool, over: u32) -> String {
    format!(
        "{PREVIEW_VERSION}{s}0{s}0{s}0{s}0.0{s}0.0{s}0{s}{cost:.1}{s}{sp}{s}{over}",
        s = FIELD_SEP,
        cost = cost_secs.max(0.0),
        sp = i32::from(spills),
    )
}

fn encode_preview(preview: &HoverPreview, budget: &TurnBudgetView, (w, h): (i32, i32), over: u32) -> String {
    if !preview.active {
        return encode_no_preview(0.0, false, over);
    }
    let cost_secs = (preview.cost_ms.max(0) as f32) / 1000.0;
    let spills = preview.overflows;
    let mode = if !preview.reachable {
        0
    } else if spills {
        2
    } else {
        1
    };
    format!(
        "{PREVIEW_VERSION}{s}{w}{s}{h}{s}{mode}{s}{len:.1}{s}{meters:.1}{s}0{s}{cost:.1}{s}{sp}{s}{over}",
        s = FIELD_SEP,
        len = preview.distance_m.max(0.0),
        meters = budget.remaining_meters().max(0.0),
        cost = cost_secs,
        sp = i32::from(spills),
    )
}

fn clean_label(text: &str) -> String {
    let base = text.split("<percent/>").next().unwrap_or(text);
    base.trim_end_matches([' ', ':']).to_owned()
}

fn fmt_stat(value: f32, precision: i32) -> String {
    let p = precision.clamp(0, 6) as usize;
    let s = format!("{value:.p$}");
    if s.starts_with('-') && s.chars().all(|c| matches!(c, '-' | '0' | '.')) {
        s[1..].to_owned()
    } else {
        s
    }
}

fn tone_of(value: f32, precision: i32) -> i32 {
    let scale = 10f64.powi(precision.max(0));
    let rounded = (f64::from(value) * scale).round();
    if rounded > 0.0 {
        1
    } else if rounded < 0.0 {
        2
    } else {
        0
    }
}

fn append_record(out: &mut String, fields: &[String]) {
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.push(FIELD_SEP);
        }
        for c in field.chars() {
            if c >= ' ' {
                out.push(c);
            }
        }
    }
}

fn encode_sheet(facts: &CreatureSheetFacts, catalog: &Catalog) -> String {
    let prop = |id: i32| facts.properties.iter().find(|p| p.id == id);

    let level_label = prop(property::LEVEL).map_or_else(|| catalog.tr("Level").to_owned(), |p| clean_label(&p.label));
    let level_str = format!("{level_label} {}", facts.level);

    let mut out = String::new();
    append_record(
        &mut out,
        &[
            SHEET_VERSION.to_string(),
            facts.id.to_string(),
            facts.name.clone(),
            level_str,
        ],
    );

    // Classes record.
    out.push(CARD_SEP);
    let mut classes_fields = Vec::with_capacity(facts.classes.len() * 2);
    for (cname, icon) in &facts.classes {
        classes_fields.push(cname.clone());
        classes_fields.push(icon.clone());
    }
    append_record(&mut out, &classes_fields);

    // Helper to encode one section.
    let push_section = |out: &mut String, title: &str, left: usize, rows: &[(String, String, i32)]| {
        out.push(CARD_SEP);
        let mut fields = Vec::with_capacity(2 + rows.len() * 3);
        fields.push(title.to_owned());
        fields.push(left.to_string());
        for (label, value, tone) in rows {
            fields.push(label.clone());
            fields.push(value.clone());
            fields.push(tone.to_string());
        }
        append_record(out, &fields);
    };

    // 1. Stats (Health, Mana/Stamina)
    let mut stats_rows = Vec::new();
    if let Some(hp) = prop(property::HEALTH) {
        stats_rows.push((
            clean_label(&hp.label),
            format!(
                "{} / {}",
                fmt_stat(hp.current, hp.precision),
                fmt_stat(hp.total, hp.precision)
            ),
            0,
        ));
    }
    if let Some(en) = prop(property::MANA_STAMINA) {
        stats_rows.push((
            facts.energy_word.clone(),
            format!(
                "{} / {}",
                fmt_stat(en.current, en.precision),
                fmt_stat(en.total, en.precision)
            ),
            0,
        ));
    }
    push_section(&mut out, catalog.tr("Stats"), stats_rows.len(), &stats_rows);

    // 2. Attributes (Strength, Dexterity, Magic | Constitution, Cunning, Willpower)
    let mut attr_rows = Vec::new();
    for id in [
        property::STRENGTH,
        property::DEXTERITY,
        property::MAGIC,
        property::CONSTITUTION,
        property::CUNNING,
        property::WILLPOWER,
    ] {
        if let Some(p) = prop(id) {
            attr_rows.push((
                clean_label(&p.label),
                fmt_stat(p.total, p.precision),
                tone_of(p.modifier, p.precision),
            ));
        }
    }
    push_section(&mut out, catalog.tr("Attributes"), 3, &attr_rows);

    // 3. Offense
    let dual = facts.off_hand_kind != WeaponKind::None;
    let crits = facts.main_hand_kind != WeaponKind::Magic;
    let crit_id = if facts.main_hand_kind == WeaponKind::Ranged {
        property::RANGED_CRIT_CHANCE
    } else {
        property::MELEE_CRIT_CHANCE
    };
    let mut main_rows = Vec::new();
    let mut off_rows = Vec::new();
    if let Some(dmg) = prop(property::MAINHAND_DAMAGE)
        && dmg.total > 0.0
    {
        main_rows.push((
            clean_label(&dmg.label),
            fmt_stat(dmg.total, dmg.precision),
            tone_of(dmg.modifier, dmg.precision),
        ));
    }
    if crits && let Some(c) = prop(crit_id) {
        main_rows.push((
            clean_label(&facts.crit_word),
            format!("{}%", fmt_stat(c.total, c.precision)),
            0,
        ));
    }
    if let Some(ap) = prop(property::ARMOR_PENETRATION) {
        main_rows.push((
            clean_label(&facts.penetration_word),
            fmt_stat(ap.total, ap.precision),
            0,
        ));
    }
    if dual {
        if let Some(dmg) = prop(property::OFFHAND_DAMAGE)
            && dmg.total > 0.0
        {
            off_rows.push((
                clean_label(&dmg.label),
                fmt_stat(dmg.total, dmg.precision),
                tone_of(dmg.modifier, dmg.precision),
            ));
        }
        if crits && let Some(c) = prop(crit_id) {
            off_rows.push((
                clean_label(&facts.crit_word),
                format!("{}%", fmt_stat(c.total, c.precision)),
                0,
            ));
        }
        if let Some(ap) = prop(property::ARMOR_PENETRATION) {
            off_rows.push((
                clean_label(&facts.penetration_word),
                fmt_stat(ap.total, ap.precision),
                0,
            ));
        }
    }
    if let Some(atk) = prop(if facts.is_mage {
        property::SPELLPOWER
    } else {
        property::ATTACK
    }) {
        main_rows.push((
            clean_label(&atk.label),
            fmt_stat(atk.total, atk.precision),
            tone_of(atk.modifier, atk.precision),
        ));
    }
    let offense_left = main_rows.len();
    main_rows.extend(off_rows);
    push_section(&mut out, catalog.tr("Offense"), offense_left, &main_rows);

    // 4. Defense
    let mut def_rows = Vec::new();
    for id in [property::ARMOR, property::DEFENSE] {
        if let Some(p) = prop(id) {
            def_rows.push((
                clean_label(&p.label),
                fmt_stat(p.total, p.precision),
                tone_of(p.modifier, p.precision),
            ));
        }
    }
    push_section(&mut out, catalog.tr("Defense"), def_rows.len(), &def_rows);

    // 5. Resistances
    let mut res_rows = Vec::new();
    for p in facts
        .properties
        .iter()
        .filter(|p| p.ui_mapping == property::ui_mapping::RAW_RESISTANCE)
    {
        res_rows.push((clean_label(&p.label), fmt_stat(p.total, p.precision), 0));
    }
    let res_left = res_rows.len();
    for p in facts
        .properties
        .iter()
        .filter(|p| p.ui_mapping == property::ui_mapping::PERCENT_RESISTANCE)
    {
        res_rows.push((
            clean_label(&p.label),
            format!("{}%", fmt_stat(p.total, p.precision)),
            tone_of(p.total, p.precision),
        ));
    }
    push_section(&mut out, catalog.tr("Resistances"), res_left, &res_rows);

    out
}
