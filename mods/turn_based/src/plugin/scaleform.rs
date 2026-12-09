//! Exact `DAOTurnBased` Scaleform UI integration (`turnorder.swf` and `turnbased_tactics.swf`)
//! hosted natively via [`paragon_plugin::gui::ModScaleform`].

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::{Arc, Mutex};

use paragon_plugin::prelude::*;

use crate::core::rules::BASE_TURN_MS;
use crate::core::types::{OrderSlot, TurnPhase};
use crate::plugin::state::{TurnBasedState, TurnHudState};

const TURNORDER_SWF: &[u8] = include_bytes!("../../ui/turnorder.swf");
const TACTICS_SWF: &[u8] = include_bytes!("../../ui/turnbased_tactics.swf");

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

/// Shared synchronous bridge between Paragon's Ruffle `ExternalInterface`/`fscommand` hooks and the Bevy ECS systems.
#[derive(Default)]
struct ScaleformBridgeInner {
    view_payload: String,
    preview_payload: String,
    sheet_payload: String,
    /// Per-creature tactics checkbox state (`-1` hidden/hero, `0` manual, `1` use tactics).
    tactics_boxes: HashMap<u32, i32>,
    /// Queued UI actions from Scaleform clicks, drained by Bevy each frame.
    end_turn: bool,
    delay_turn: bool,
    focus_id: Option<u32>,
    scroll_delta: i32,
    inspect_id: Option<Option<u32>>,
    tactics_clicks: Vec<(u32, bool)>,
}

/// ECS resource owning the Scaleform UI bridge for `turnorder.swf` and `turnbased_tactics.swf`.
#[derive(Resource, Clone, Default)]
pub struct TurnScaleformBridge {
    inner: Arc<Mutex<ScaleformBridgeInner>>,
    installed: bool,
    last_tactics_boxes: HashMap<u32, i32>,
}

/// Registers `turnorder.swf`, `turnbased_tactics.swf`, and all `TB_*` / `TurnBased_*` callbacks directly on
/// `scaleform` and `bridge` (safe to call from `Plugin::build` before `Startup::spawn_nodes`).
pub fn install_scaleform(scaleform: &ModScaleform, bridge: &mut TurnScaleformBridge) {
    if bridge.installed {
        return;
    }
    bridge.installed = true;

    scaleform.register_movie(ModMovieSpec {
        name: MOVIE_TURNORDER.to_owned(),
        swf: TURNORDER_SWF.to_vec(),
        scale_mode: ScaleformScaleMode::ShowAll,
        visible: false,
        is_hud: true,
        hide_in_screenshots: false,
    });
    scaleform.register_child_swf(SWF_TACTICS_CHILD, TACTICS_SWF.to_vec());
    scaleform.load_into(MOVIE_TACTICS, CLIP_TACTICS_HOST, SWF_TACTICS_CHILD);

    let shared_ext = bridge.inner.clone();
    scaleform.add_external_handler(
        "turn_based_external",
        0,
        Arc::new(move |_movie, name, args| {
            let guard = shared_ext.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match name {
                "TB_GetView" => Some(ScaleformValue::String(guard.view_payload.clone())),
                "TB_GetPreview" => Some(ScaleformValue::String(guard.preview_payload.clone())),
                "TB_GetSheet" => Some(ScaleformValue::String(guard.sheet_payload.clone())),
                "TB_GetWords" | "TB_GetShow" => Some(ScaleformValue::String(String::new())),
                "TurnBased_TacticsBox" => {
                    let id = args.first().and_then(parse_id_arg);
                    let state = id.and_then(|id| guard.tactics_boxes.get(&id).copied()).unwrap_or(-1);
                    Some(ScaleformValue::Number(f64::from(state)))
                }
                _ => None,
            }
        }),
    );

    let shared_fsc = bridge.inner.clone();
    scaleform.add_fscommand_handler(
        "turn_based_fscommand",
        0,
        Arc::new(move |_movie, name, args| {
            let mut guard = shared_fsc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match name {
                "TB_EndTurn" => {
                    guard.end_turn = true;
                    Some(None)
                }
                "TB_Delay" => {
                    guard.delay_turn = true;
                    Some(None)
                }
                "TB_Focus" => {
                    if let Ok(id) = args.trim().parse::<u32>() {
                        guard.focus_id = Some(id);
                    }
                    Some(None)
                }
                "TB_Scroll" => {
                    if let Ok(delta) = args.trim().parse::<i32>() {
                        guard.scroll_delta = guard.scroll_delta.saturating_add(delta);
                    }
                    Some(None)
                }
                "TB_Inspect" => {
                    let trimmed = args.trim();
                    let target = if trimmed.is_empty() {
                        None
                    } else {
                        trimmed.parse::<u32>().ok()
                    };
                    guard.inspect_id = Some(target);
                    Some(None)
                }
                "TB_Cleared" | "TB_ShowCleared" => Some(None),
                "TurnBased_TacticsSays" => {
                    if let Some(msg) = args.strip_prefix('!') {
                        warn!("turnbased_tactics: {msg}");
                    } else {
                        info!("turnbased_tactics: {args}");
                    }
                    Some(None)
                }
                "TurnBased_UseWhenTurnBased" => {
                    let mut parts = args.split_whitespace();
                    if let (Some(id_str), Some(val_str)) = (parts.next(), parts.next())
                        && let Ok(id) = id_str.parse::<u32>()
                    {
                        let use_tactics = val_str == "1";
                        guard.tactics_clicks.push((id, use_tactics));
                    }
                    Some(None)
                }
                _ => None,
            }
        }),
    );
}

/// Startup fallback in case `ModScaleform` was inserted after `TurnBasedPlugin::build`.
pub fn register_scaleform_movies(scaleform: Res<ModScaleform>, mut bridge: ResMut<TurnScaleformBridge>) {
    install_scaleform(&scaleform, &mut bridge);
}

fn parse_id_arg(arg: &ScaleformValue) -> Option<u32> {
    match arg {
        ScaleformValue::String(s) => s.trim().parse::<u32>().ok(),
        ScaleformValue::Number(n) if n.is_finite() && *n >= 0.0 => Some(n.round() as u32),
        _ => None,
    }
}

/// Drains queued clicks/actions from `turnorder.swf` and `turnbased_tactics.swf` into [`TurnMachine`], then encodes
/// fresh `TB_GetView`, `TB_GetPreview`, `TB_GetSheet`, and `TurnBased_TacticsBox` snapshots for the next Ruffle tick.
pub fn sync_scaleform_ui(world: &mut World) {
    if !world.contains_resource::<ModScaleform>() || !world.contains_resource::<TurnScaleformBridge>() {
        return;
    }

    let scaleform = world.resource::<ModScaleform>().clone();
    let state = world.resource::<TurnBasedState>().clone();
    let bridge_inner = world.resource::<TurnScaleformBridge>().inner.clone();

    // 1. Drain actions triggered by Scaleform buttons/clicks.
    let (end_turn, delay_turn, focus_id, scroll_delta, inspect_change, tactics_clicks) = {
        let mut g = bridge_inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (
            std::mem::replace(&mut g.end_turn, false),
            std::mem::replace(&mut g.delay_turn, false),
            g.focus_id.take(),
            std::mem::replace(&mut g.scroll_delta, 0),
            g.inspect_id.take(),
            std::mem::take(&mut g.tactics_clicks),
        )
    };

    if end_turn {
        state.machine.lock().unwrap().request_end_turn();
    }
    if delay_turn {
        state.machine.lock().unwrap().request_delay_turn();
    }
    if let Some(id) = focus_id {
        world
            .resource_mut::<ModCameraDirector>()
            .focus_creature_for("turn_based", 0, id);
    }
    if let Some(inspect) = inspect_change {
        world.resource_mut::<TurnHudState>().hovered_fighter = inspect;
    }
    if !tactics_clicks.is_empty() && world.contains_resource::<ActiveModule>() {
        let rules = ParagonWorld::from_ecs(world);
        let hero = hero_id(rules);
        let mut machine = state.machine.lock().unwrap();
        let default_control = machine.settings.party_control;
        for (id, use_tactics) in tactics_clicks {
            if id != hero
                && let Some(obj) = rules.get(id)
                && !obj.tag.is_empty()
            {
                let control = if use_tactics {
                    crate::core::types::PartyControl::Tactics
                } else {
                    crate::core::types::PartyControl::Manual
                };
                machine
                    .party_tactics
                    .set_control(&obj.tag, false, control, default_control);
            }
        }
    }

    // 2. Determine scaled UI stage size for `turnorder.swf`'s `measureView(width, height)` so the turn bar, navbar
    // margin, minimap margin, and hover sheet match all native Scaleform HUD movies (`portraits.gfx`, `quickbar.gfx`,
    // `navbar.gfx`, `minimap.gfx`, `tooltips.gfx`) across every resolution and UI scale setting.
    let (view_w, view_h) = {
        let ui_scale = world.get_resource::<UiScale>().copied().unwrap_or_default();
        let mut q = world
            .query_filtered::<&paragon_plugin::bevy_window::Window, With<paragon_plugin::bevy_window::PrimaryWindow>>();
        let physical = q
            .iter(world)
            .next()
            .map_or((1280, 720), |w| (w.physical_width().max(1), w.physical_height().max(1)));
        let (sw, sh) = ui_scale.stage_size_for(physical);
        (sw as i32, sh as i32)
    };

    // 3. Read hovered creature sheet if inspecting a card on the turn order bar.
    let hovered_id = world.resource::<TurnHudState>().hovered_fighter;
    let sheet_payload = if let Some(id) = hovered_id
        && world.contains_resource::<ActiveModule>()
    {
        let tables = world.resource::<ModTables>().clone();
        let rules = ParagonWorld::from_ecs(world);
        read_creature_sheet(rules, &tables, id).map_or_default(|facts| encode_sheet(&facts))
    } else {
        String::new()
    };

    // 4. Compute Tactics checkbox states for all party members & pool followers.
    let mut tactics_boxes = HashMap::new();
    let mut tactics_changed = false;
    if world.contains_resource::<ActiveModule>() {
        let rules = ParagonWorld::from_ecs(world);
        let hero = hero_id(rules);
        let mut ids = party_members(rules);
        for pool_id in party_pool_members(rules) {
            if !ids.contains(&pool_id) {
                ids.push(pool_id);
            }
        }
        let machine = state.machine.lock().unwrap();
        let default_control = machine.settings.party_control;
        for id in ids {
            if id == hero {
                tactics_boxes.insert(id, -1);
            } else if let Some(obj) = rules.get(id) {
                let ticked = machine
                    .party_tactics
                    .effective_control(&obj.tag, false, default_control)
                    == crate::core::types::PartyControl::Tactics;
                tactics_boxes.insert(id, i32::from(ticked));
            }
        }
        let mut bridge_res = world.resource_mut::<TurnScaleformBridge>();
        if bridge_res.last_tactics_boxes != tactics_boxes {
            bridge_res.last_tactics_boxes = tactics_boxes.clone();
            tactics_changed = true;
        }
    }
    if tactics_changed {
        scaleform.queue_invoke(MOVIE_TACTICS, "_root.TurnBasedTactics_mc", "Refresh", Vec::new());
    }

    // 5. Encode `TB_GetView` & `TB_GetPreview`, and show/hide `turnorder.swf`.
    let screen_blocks_bar = world
        .get_resource::<SharedTree>()
        .is_some_and(|tree| tree.lock().any_screen());

    let hovered_world_creature = match world
        .get_resource::<paragon_engine::input::UnderCursor>()
        .copied()
        .unwrap_or(paragon_engine::input::UnderCursor::Nothing)
    {
        paragon_engine::input::UnderCursor::Object(id) => id,
        _ => 0,
    };

    let (bar_visible, view_payload, preview_payload) = {
        let machine = state.machine.lock().unwrap();
        let Some(budget) = machine.budget_view() else {
            world.resource_mut::<TurnHudState>().scroll_offset = 0;
            world.resource_mut::<TurnHudState>().hovered_fighter = None;
            scaleform.set_movie_visible(MOVIE_TURNORDER, false);
            let mut g = bridge_inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            g.view_payload = encode_inactive_bar(view_w, view_h);
            g.preview_payload = encode_no_preview(0.0, false, 0);
            g.sheet_payload.clear();
            g.tactics_boxes = tactics_boxes;
            return;
        };

        let raw_slots = machine.order.upcoming_slots(64);
        let cards = collect_cards(&machine, &raw_slots, budget.round, world);
        let total_cards = cards.len();

        let mut hud_state = world.resource_mut::<TurnHudState>();
        let max_scroll = total_cards.saturating_sub(BAR_ROW_MAX);
        if scroll_delta != 0 {
            let next = (hud_state.scroll_offset as isize + scroll_delta as isize).clamp(0, max_scroll as isize);
            hud_state.scroll_offset = next as usize;
        } else {
            hud_state.scroll_offset = hud_state.scroll_offset.min(max_scroll);
        }
        let before = hud_state.scroll_offset;
        let shown = total_cards.saturating_sub(before).min(BAR_ROW_MAX);
        let after = total_cards.saturating_sub(before + shown);

        let view_str = encode_bar(&budget, &cards, (before, shown, after), (view_w, view_h));
        let preview_str = encode_preview(&hud_state.preview, &budget, (view_w, view_h), hovered_world_creature);
        (!screen_blocks_bar, view_str, preview_str)
    };

    scaleform.set_movie_visible(MOVIE_TURNORDER, bar_visible);
    let mut g = bridge_inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    g.view_payload = view_payload;
    g.preview_payload = preview_payload;
    g.sheet_payload = sheet_payload;
    g.tactics_boxes = tactics_boxes;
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
    machine: &crate::core::machine::TurnMachine,
    slots: &[OrderSlot],
    base_round: u32,
    world: &World,
) -> Vec<EncodedCard> {
    let portrait_names = world.get_resource::<PortraitNames>();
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
                        == crate::core::types::PartyControl::Manual;

                let portrait = portrait_names.and_then(|pn| pn.0.get(&id)).map_or_default(|name| {
                    if name.is_empty() || name.contains('.') {
                        name.clone()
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
    budget: &crate::core::types::TurnBudgetView,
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

fn encode_preview(
    preview: &crate::core::types::HoverPreview,
    budget: &crate::core::types::TurnBudgetView,
    (w, h): (i32, i32),
    over: u32,
) -> String {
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

fn encode_sheet(facts: &CreatureSheetFacts) -> String {
    let prop = |id: i32| facts.properties.iter().find(|p| p.id == id);

    let level_label = prop(15).map_or_else(|| "Level".to_owned(), |p| clean_label(&p.label));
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
    if let Some(hp) = prop(7) {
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
    if let Some(en) = prop(8) {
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
    push_section(&mut out, "Stats", stats_rows.len(), &stats_rows);

    // 2. Attributes (Strength, Dexterity, Magic | Constitution, Cunning, Willpower)
    let mut attr_rows = Vec::new();
    for id in [1, 2, 4, 6, 5, 3] {
        if let Some(p) = prop(id) {
            attr_rows.push((
                clean_label(&p.label),
                fmt_stat(p.total, p.precision),
                tone_of(p.modifier, p.precision),
            ));
        }
    }
    push_section(&mut out, "Attributes", 3, &attr_rows);

    // 3. Offense
    let dual = facts.off_hand_kind != paragon_plugin::combat::WeaponKind::None;
    let crits = facts.main_hand_kind != paragon_plugin::combat::WeaponKind::Magic;
    let crit_id = if facts.main_hand_kind == paragon_plugin::combat::WeaponKind::Ranged {
        23
    } else {
        21
    };
    let mut main_rows = Vec::new();
    let mut off_rows = Vec::new();
    if let Some(dmg) = prop(50)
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
    if let Some(ap) = prop(53) {
        main_rows.push((
            clean_label(&facts.penetration_word),
            fmt_stat(ap.total, ap.precision),
            0,
        ));
    }
    if dual {
        if let Some(dmg) = prop(49)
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
        if let Some(ap) = prop(53) {
            off_rows.push((
                clean_label(&facts.penetration_word),
                fmt_stat(ap.total, ap.precision),
                0,
            ));
        }
    }
    if let Some(atk) = prop(if facts.is_mage { 13 } else { 9 }) {
        main_rows.push((
            clean_label(&atk.label),
            fmt_stat(atk.total, atk.precision),
            tone_of(atk.modifier, atk.precision),
        ));
    }
    let offense_left = main_rows.len();
    main_rows.extend(off_rows);
    push_section(&mut out, "Offense", offense_left, &main_rows);

    // 4. Defense
    let mut def_rows = Vec::new();
    for id in [11, 10] {
        if let Some(p) = prop(id) {
            def_rows.push((
                clean_label(&p.label),
                fmt_stat(p.total, p.precision),
                tone_of(p.modifier, p.precision),
            ));
        }
    }
    push_section(&mut out, "Defense", def_rows.len(), &def_rows);

    // 5. Resistances
    let mut res_rows = Vec::new();
    for p in facts.properties.iter().filter(|p| p.ui_mapping == 1) {
        res_rows.push((clean_label(&p.label), fmt_stat(p.total, p.precision), 0));
    }
    let res_left = res_rows.len();
    for p in facts.properties.iter().filter(|p| p.ui_mapping == 3) {
        res_rows.push((
            clean_label(&p.label),
            format!("{}%", fmt_stat(p.total, p.precision)),
            tone_of(p.total, p.precision),
        ));
    }
    push_section(&mut out, "Resistances", res_left, &res_rows);

    out
}
