//! Turn-Based Combat — sandboxed WebAssembly mod for Paragon (port of `DAOTurnBased`).
//!
//! Exercises the full `paragon-mod-sdk` surface: synchronous command gating (`on_command_gate`),
//! `EffectClockControl` per-creature clocks, damage scaling & fight speed overrides, native
//! `optionsmenu.swf` options/keybindings + per-save co-save, 3D hover path/range previews,
//! native Scaleform UI (`turnorder.swf` + `turnbased_tactics.swf`), and MCP tools.

pub mod core;
mod i18n;
mod preview;
mod scaleform;
mod tools;
mod world_view;

use paragon_mod_sdk::engine::{
    Abilities, ActiveHero, ActiveModule, Activity, CreatureData, EffectClockControl, Effects, GameMode, Holdings,
    InputFrame, ItemData, ModelState, Object, Orders, PartyData, Place, PortraitNames,
};
use paragon_mod_sdk::i18n::Catalog;
use paragon_mod_sdk::{
    CommandDecision, CommandGateRequest, KeyChord, ModStage, OptionEntry, OptionSection, OptionsColumn, OptionsTab,
    ParagonWasmMod, ScaleformValue, SystemRunCondition, SystemSpec, actions, camera, combat, ecs, events,
    export_paragon_mod, hooks, hud, options, schedule,
};

use crate::core::machine::TurnMachine;
use crate::core::party_tactics::PartyTactics;
use crate::core::rules::{COMBAT_RADIUS_M, DAMAGE_LABELS, JOIN_RADIUS_M, SPEED_LABELS};
use crate::core::types::{HoverPreview, MachineDirective, ModSettings, PartyControl, TurnPhase};
use crate::scaleform::TurnScaleformUi;
use crate::world_view::{FrameWorld, SheetTableCache, creatures_in_area, distance_2d};

pub const KEY_ENABLED: &str = "TurnBasedCombat";
pub const KEY_DAMAGE_SCALE: &str = "TurnBasedDamageScale";
pub const KEY_FIGHT_SPEED: &str = "TurnBasedSpeed";
pub const KEY_PARTY_CONTROL: &str = "party_control";
pub const KEY_CAMERA_FOLLOW: &str = "camera_follow";
pub const KEY_TOGGLE_MODE: &str = "TurnBasedToggle";
pub const KEY_DELAY_TURN: &str = "TurnBasedDelay";
pub const KEY_END_TURN: &str = "TurnBasedEndTurn";

#[derive(Default)]
pub struct TurnBasedMod {
    catalog: Catalog,
    machine: TurnMachine,
    ui: TurnScaleformUi,
    preview: HoverPreview,
    sheet_tables: SheetTableCache,
    gate_enabled: bool,
    last_controlled: u32,
    focused_creature: u32,
}

impl TurnBasedMod {
    fn read_settings() -> ModSettings {
        ModSettings {
            enabled: options::get_toggle(KEY_ENABLED).unwrap_or(true),
            fight_speed_index: options::get_choice(KEY_FIGHT_SPEED).unwrap_or(1) as usize,
            damage_scale_index: options::get_choice(KEY_DAMAGE_SCALE).unwrap_or(0) as usize,
            party_control: match options::get_choice(KEY_PARTY_CONTROL).unwrap_or(0) {
                1 => PartyControl::Tactics,
                _ => PartyControl::Manual,
            },
            camera_follow: options::get_toggle(KEY_CAMERA_FOLLOW).unwrap_or(true),
        }
    }

    fn sync_settings(&mut self) {
        let next = Self::read_settings();
        if self.machine.settings != next {
            self.machine.apply_settings(next);
        }
    }

    fn drain_events(&mut self) {
        if events::game_loaded() {
            self.machine.reset_for_load();
            self.ui.reset_for_load();
            self.preview = HoverPreview::default();
            self.last_controlled = 0;
            self.focused_creature = 0;
        }
        for ev in events::command_ended() {
            self.machine.on_command_ended(ev.object_id, ev.kind, ev.status);
        }
        for ev in events::cooldown_started() {
            self.machine
                .on_cooldown_started(ev.creature, ev.ability, ev.item_tag, ev.duration);
        }
    }

    fn focus_camera(&mut self, creature: u32) {
        camera::focus_creature(0, creature);
        self.focused_creature = creature;
    }

    fn select_controlled(&mut self, creature: u32) {
        actions::select_controlled(creature);
        self.last_controlled = creature;
    }

    /// Applies queued machine directives and returns `(focused_any, selected_any)` for this tick.
    fn flush_directives(&mut self) -> (bool, bool) {
        let directives = self.machine.take_directives();
        let mut focused = false;
        let mut selected = false;
        for dir in &directives {
            match dir {
                MachineDirective::FocusCamera { creature } => {
                    self.focused_creature = *creature;
                    focused = true;
                }
                MachineDirective::ReleaseCamera => self.focused_creature = 0,
                MachineDirective::SelectControlled { creature } => {
                    self.last_controlled = *creature;
                    selected = true;
                }
                _ => {}
            }
        }
        apply_directives(&directives, &self.catalog);
        (focused, selected)
    }

    fn sync_gate_enabled(&mut self) {
        let want = self.machine.gate_active();
        if want != self.gate_enabled {
            self.gate_enabled = want;
            hooks::set_command_gate_enabled(want);
        }
    }

    fn run_pre_tick(&mut self) {
        self.sync_settings();

        if let Some(input) = ecs::resource::<InputFrame>() {
            if input.pause_key_pressed {
                self.machine.toggle_player_pause();
            }
            for action in &input.fired_actions {
                match action.as_str() {
                    KEY_END_TURN => self.machine.request_end_turn(),
                    KEY_DELAY_TURN => self.machine.request_delay_turn(),
                    KEY_TOGGLE_MODE if !self.machine.in_combat() => {
                        let next = !self.machine.settings.enabled;
                        options::set_toggle(KEY_ENABLED, next);
                        let mut updated = Self::read_settings();
                        updated.enabled = next;
                        self.machine.apply_settings(updated);
                    }
                    _ => {}
                }
            }
        }

        self.drain_events();
        self.sync_gate_enabled();
        self.flush_directives();
    }

    fn run_post_tick(&mut self) {
        self.drain_events();

        let frame_world = FrameWorld::read();
        if !frame_world.has_module {
            self.sync_gate_enabled();
            return;
        }

        let input = ecs::resource::<InputFrame>().unwrap_or_default();
        let dt = if input.real_delta_secs > 0.0 {
            input.real_delta_secs.min(0.1)
        } else {
            0.016
        };

        let hero = frame_world.hero;
        let party_ids = frame_world.party.members();
        let mut party_snaps = Vec::with_capacity(party_ids.len());
        for &id in party_ids {
            party_snaps.push(frame_world.snapshot_creature(id));
        }

        let in_combat_now = self.machine.in_combat();
        let radius = if in_combat_now {
            COMBAT_RADIUS_M
        } else {
            JOIN_RADIUS_M.max(COMBAT_RADIUS_M)
        };
        let area_creatures = creatures_in_area(hero);
        let mut hostile_snaps = Vec::new();
        for (id, entity, obj, place) in area_creatures {
            if party_ids.contains(&id) {
                continue;
            }
            if !combat::is_hostile(hero, id) {
                continue;
            }
            if !combat::room_shown(id) {
                continue;
            }
            let near_party = party_snaps
                .iter()
                .any(|p| p.exists && distance_2d(p.position, place.position) <= radius);
            if !near_party {
                continue;
            }
            let snap = frame_world.snapshot_entity(id, entity, &obj, Some(&place), Some(true));
            if snap.exists && snap.active && (!snap.dead || in_combat_now) {
                hostile_snaps.push(snap);
            }
        }

        // Refresh every combatant already in the turn order that the area scan skipped — e.g.
        // deactivated creatures (Harrowing spirit wolves calling `SetObjectActive(false)`),
        // destroyed creatures, surrendered enemies no longer hostile, party members put out of the
        // party, or enemies that moved beyond the discovery radius. Matches `DAOTurnBased`'s
        // `Bridge::AddNotFound`.
        if in_combat_now {
            for fighter in self.machine.order.fighters() {
                let id = fighter.id;
                if party_snaps.iter().any(|p| p.id == id) || hostile_snaps.iter().any(|h| h.id == id) {
                    continue;
                }
                hostile_snaps.push(frame_world.snapshot_creature(id));
            }
        }

        self.machine.tick(
            dt,
            &frame_world.mode,
            input.any_screen_open,
            &party_snaps,
            &hostile_snaps,
        );
        self.sync_gate_enabled();

        // Request live studio portraits for all active combatants (including enemies).
        for fighter in self.machine.order.fighters() {
            combat::request_portrait(fighter.id);
        }

        // Update 3D ground path & range preview, then sync Scaleform turn order & tactics UI.
        self.preview = preview::update_hover_preview(&self.machine, &frame_world, &input);
        let clicked_focus = self.ui.sync(
            &mut self.machine,
            &frame_world,
            &mut self.sheet_tables,
            &input,
            &self.preview,
            &self.catalog,
        );
        let (mut focused_this_tick, mut selected_this_tick) = self.flush_directives();

        if let Some(id) = clicked_focus {
            self.focus_camera(id);
            focused_this_tick = true;
            let is_living_party = frame_world.party.members().contains(&id) && {
                let snap = frame_world.snapshot_creature(id);
                snap.exists && !snap.dead
            };
            if is_living_party {
                self.select_controlled(id);
                selected_this_tick = true;
            }
        }

        // If the player selected a different party member via the left portrait bar (or F1-F4)
        // during combat, smoothly frame and swing behind that selected character too.
        let controlled = frame_world.party.selection.controlled;
        if self.machine.in_combat() {
            if controlled != 0
                && self.last_controlled != 0
                && controlled != self.last_controlled
                && !focused_this_tick
                && self.machine.settings.camera_follow
            {
                self.focus_camera(controlled);
            }
            if !selected_this_tick {
                self.last_controlled = controlled;
            }
            // If the player had clicked an enemy card to inspect it and then started moving/acting
            // with the active party member, smoothly swing the camera back to the active actor.
            if self.machine.phase() == TurnPhase::ExecutingPlayer
                && self.machine.settings.camera_follow
                && let Some(active_id) = self.machine.active_id()
                && self.focused_creature != active_id
            {
                self.focus_camera(active_id);
            }
        } else {
            self.last_controlled = 0;
            self.focused_creature = 0;
        }
    }

    fn run_capture_cosave(&self) {
        let encoded = self.machine.party_tactics.encode();
        if !encoded.is_empty() {
            options::cosave_write(&encoded);
        }
    }

    fn run_restore_cosave(&mut self) {
        if let Some(text) = options::cosave_read() {
            self.machine.party_tactics = PartyTactics::decode(&text);
        } else {
            self.machine.party_tactics.clear();
        }
    }
}

impl ParagonWasmMod for TurnBasedMod {
    fn init(&mut self) {
        self.catalog = i18n::load_for_game();
        self.ui.set_words_payload(self.catalog.encode_scaleform_words());

        let tr = |english| self.catalog.tr(english);
        options::register_section(OptionSection {
            title: tr("Turn-based").to_owned(),
            tab: OptionsTab::Game,
            column: Some(OptionsColumn::Left),
            entries: vec![
                OptionEntry::toggle(
                    KEY_ENABLED,
                    tr("Turn-based combat"),
                    tr("Play fights in turns. Changes outside a fight only."),
                    true,
                )
                .out_of_combat_only(),
                OptionEntry::choice(
                    KEY_DAMAGE_SCALE,
                    tr("Damage scaling"),
                    tr("Damage to your party and enemies during turn-based fights"),
                    DAMAGE_LABELS.iter().map(|s| (*s).to_owned()).collect(),
                    0,
                ),
                OptionEntry::choice(
                    KEY_FIGHT_SPEED,
                    tr("Fight speed"),
                    tr("How fast a turn-based fight runs"),
                    SPEED_LABELS.iter().map(|s| (*s).to_owned()).collect(),
                    1,
                ),
                OptionEntry::keybind(
                    KEY_TOGGLE_MODE,
                    tr("Toggle turn-based combat"),
                    tr("Toggles turn-based combat on or off while out of combat."),
                    KeyChord::key("None"),
                ),
                OptionEntry::keybind(
                    KEY_DELAY_TURN,
                    tr("Delay turn"),
                    tr("Moves the active fighter to the end of the current round."),
                    KeyChord::key("None"),
                ),
                OptionEntry::keybind(
                    KEY_END_TURN,
                    tr("End turn"),
                    tr("Ends the active fighter's turn and banks unused rollover time."),
                    KeyChord::key("Enter"),
                ),
            ],
        });

        TurnScaleformUi::register();
        hooks::register_command_gate(0);
        // Start disabled out of combat for zero WASM overhead until a fight begins.
        hooks::set_command_gate_enabled(false);
        self.gate_enabled = false;
        tools::register_tools();

        schedule::register_system(
            SystemSpec::new("pre_tick", ModStage::PreWorldTick)
                .with_condition(SystemRunCondition::ALWAYS)
                .read_res::<InputFrame>()
                .with_input()
                .with_events()
                .with_actions()
                .with_hud()
                .with_camera()
                .with_options_write()
                .with_hooks(),
        );
        schedule::register_system(
            SystemSpec::new("post_tick", ModStage::PostWorldTick)
                .with_condition(SystemRunCondition::ALWAYS)
                .read_res::<InputFrame>()
                .read_res::<GameMode>()
                .read_res::<ActiveModule>()
                .read_res::<ActiveHero>()
                .read_res::<PartyData>()
                .read_res::<PortraitNames>()
                .read_res::<EffectClockControl>()
                .read_comp::<Object>()
                .read_comp::<Place>()
                .read_comp::<Activity>()
                .read_comp::<ModelState>()
                .read_comp::<CreatureData>()
                .read_comp::<Orders>()
                .read_comp::<Effects>()
                .read_comp::<Abilities>()
                .read_comp::<Holdings>()
                .read_comp::<ItemData>()
                .with_objects()
                .with_tables()
                .with_combat_query()
                .with_input()
                .with_events()
                .with_actions()
                .with_hud()
                .with_camera()
                .with_world_draw()
                .with_scaleform()
                .with_hooks(),
        );
        schedule::register_system(
            SystemSpec::new("capture_cosave", ModStage::OnSaveCapture)
                .with_condition(SystemRunCondition::ON_SAVE_CAPTURE)
                .with_options_write(),
        );
        schedule::register_system(
            SystemSpec::new("restore_cosave", ModStage::OnSaveRestore)
                .with_condition(SystemRunCondition::ON_SAVE_RESTORE)
                .with_options_read(),
        );
    }

    fn run_system(&mut self, name: &str) {
        match name {
            "pre_tick" => self.run_pre_tick(),
            "post_tick" => self.run_post_tick(),
            "capture_cosave" => self.run_capture_cosave(),
            "restore_cosave" => self.run_restore_cosave(),
            _ => {}
        }
    }

    fn on_external_call(&mut self, _movie: &str, call_name: &str, args: &[ScaleformValue]) -> Option<ScaleformValue> {
        self.ui.on_external_call(call_name, args)
    }

    fn on_fscommand(&mut self, _movie: &str, command: &str, args: &str) -> Option<ScaleformValue> {
        self.ui.on_fscommand(command, args)
    }

    fn on_remote_tool(&mut self, name: &str, args_json: &str) -> Result<String, String> {
        tools::handle_remote_tool(&mut self.machine, &self.catalog, name, args_json)
    }

    fn on_command_gate(&mut self, req: &CommandGateRequest) -> CommandDecision {
        self.machine.evaluate_command(
            req.object,
            req.command_kind,
            req.source,
            req.ability.as_ref(),
            req.ranged,
            req.target,
        )
    }
}

pub(crate) fn apply_directives(directives: &[MachineDirective], catalog: &Catalog) {
    for dir in directives {
        match dir {
            MachineDirective::SetPaused { paused } => actions::set_paused(*paused, false),
            MachineDirective::SelectControlled { creature } => actions::select_controlled(*creature),
            MachineDirective::FocusCamera { creature } => camera::focus_creature(0, *creature),
            MachineDirective::ReleaseCamera => camera::release(),
            MachineDirective::ClearCommands { creature, hard } => actions::clear_commands(*creature, *hard),
            MachineDirective::PokeAi { creature } => actions::poke_ai(*creature),
            MachineDirective::FreezeAnimation { creature, frozen } => actions::set_animation_frozen(*creature, *frozen),
            MachineDirective::HoldEffects { held } => hooks::set_effects_held(*held),
            MachineDirective::SetOwnClock { creature, own } => hooks::set_creature_own_clock(*creature, *own),
            MachineDirective::AdvanceSharedEffectsMs { ms } => hooks::advance_shared_effects_ms(*ms),
            MachineDirective::AdvanceCreatureEffectsMs { creature, ms } => {
                hooks::advance_creature_effects_ms(*creature, *ms)
            }
            MachineDirective::ReleaseConjure { creature } => hooks::release_conjure(*creature),
            MachineDirective::SetCooldown {
                creature,
                ability,
                item_tag,
                remaining_secs,
                total_secs,
            } => actions::set_cooldown(*creature, *ability, item_tag, *remaining_secs, *total_secs),
            MachineDirective::RemoveEffectType { creature, effect_type } => {
                actions::remove_effect_type(*creature, *effect_type)
            }
            MachineDirective::DisplayFloaty { target, text, color } => {
                let localized = i18n::translate_floaty(catalog, text);
                actions::display_floaty(*target, &localized, *color);
            }
            MachineDirective::SetSpeedMultiplier { speed } => hud::set_speed_override(0, *speed),
            MachineDirective::SetDamageMultiplier { mult } => hooks::set_damage_scale(*mult),
            MachineDirective::InterceptPauseKey { intercept } => hud::set_pause_intercept(*intercept),
            MachineDirective::SuppressPauseBanner { suppress } => hud::set_suppress_pause_indicator(*suppress),
            MachineDirective::SuppressScriptPause { suppress } => hooks::set_suppress_script_pause(*suppress),
        }
    }
}

export_paragon_mod!(TurnBasedMod, command_gate);
