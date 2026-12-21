//! Dynamic ECS storage for WASM mods, minimal parallel-safe engine host adapter,
//! and non-exclusive per-frame input/event snapshot systems.

use std::collections::BTreeMap;
use std::sync::Arc;

use bevy_ecs::component::Component;
use bevy_ecs::message::{MessageCursor, Messages};
use bevy_ecs::query::FilteredAccessSet;
use bevy_ecs::reflect::ReflectResource;
use bevy_ecs::resource::Resource;
use bevy_ecs::system::{Res, ResMut};
use bevy_ecs::world::unsafe_world_cell::UnsafeWorldCell;
use bevy_ecs::world::{CommandQueue, World};
use bevy_input::ButtonInput;
use bevy_input::keyboard::KeyCode;
use bevy_input::mouse::{AccumulatedMouseMotion, MouseButton, MouseScrollUnit, MouseWheel};
use bevy_reflect::Reflect;
use bevy_time::{Real, Time};
use paragon_plugin::gui::{PointerOverGui, SharedTree};
use paragon_plugin::hooks::{
    AreaChanged, CombatStateChanged, CommandEnded, CooldownStarted, CreatureDied, DamageDealt, DialogueLine,
    EffectApplied, EffectRemoved, GameLoaded, ModKeyActionFired, PauseKeyPressed, SpellCast,
};
use paragon_plugin::ui::ModUiState;

/// Real Bevy component storing dynamic per-entity JSON payloads attached by WASM mods under
/// namespaced type names (e.g. `"photo_cam:state"`, `"turn_based:combatant"`).
/// Automatically cleaned up by Bevy when the owning entity despawns.
#[derive(Component, Default, Debug, Clone)]
pub struct ModComponents {
    entries: BTreeMap<String, String>,
}

impl ModComponents {
    pub fn set(&mut self, type_name: String, json: String) {
        self.entries.insert(type_name, json);
    }

    pub fn get(&self, type_name: &str) -> Option<&str> {
        self.entries.get(type_name).map(String::as_str)
    }

    pub fn remove(&mut self, type_name: &str) -> bool {
        self.entries.remove(type_name).is_some()
    }

    pub fn contains(&self, type_name: &str) -> bool {
        self.entries.contains_key(type_name)
    }
}

/// Marker component placed on every Bevy entity spawned by a WASM mod so unload/fault cleanup despawns them safely.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct ModOwnedEntity {
    pub mod_id: String,
}

/// Cross-mod shared ECS resource store (`"mod:key" -> JSON`), inspectable and composable across mods.
#[derive(Resource, Default, Debug)]
pub struct ModSharedResources {
    entries: BTreeMap<String, String>,
}

impl ModSharedResources {
    pub fn set(&mut self, key: String, json: String) {
        self.entries.insert(key, json);
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    pub fn remove(&mut self, key: &str) -> bool {
        self.entries.remove(key).is_some()
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }
}

/// Pathfinding result returned by [`EngineHostAdapter::find_path`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostPathResult {
    pub reachable: bool,
    pub waypoints: Vec<paragon_math::math::Vec3>,
    pub length: f32,
}

/// Minimal parallel-safe adapter implemented by `paragon-engine` (and stubbed in headless tests)
/// for engine-only operations that are not plain reflected ECS data:
/// polling custom keymap actions (`Inputs`), queueing renderer screenshots (`ScreenshotRequest`),
/// navmesh pathfinding, line-of-sight checks, and portrait studio requests.
pub trait EngineHostAdapter: Send + Sync {
    fn declare_input_access(&self, _world: &mut World, _access: &mut FilteredAccessSet) {}

    /// # Safety
    /// Caller must hold read access registered via [`Self::declare_input_access`] (or exclusive `&World`).
    unsafe fn is_custom_action_down(&self, world: UnsafeWorldCell<'_>, action: &str) -> bool;

    /// Enqueues a screenshot request as a deferred command so no exclusive `World` borrow is needed.
    fn queue_screenshot(&self, commands: &mut CommandQueue, hide_mod_ui: bool);

    /// Computes a navmesh path between `from` and `to` in Dragon Age world coordinates.
    fn find_path(
        &self,
        _world: &World,
        from: paragon_math::math::Vec3,
        to: paragon_math::math::Vec3,
    ) -> HostPathResult {
        HostPathResult {
            reachable: true,
            waypoints: vec![from, to],
            length: (to.x - from.x).hypot(to.y - from.y),
        }
    }

    /// Checks line-of-sight between `attacker` and `target` positions (defaults to `true` when headless).
    fn has_line_of_sight(
        &self,
        _world: &World,
        _from: paragon_math::math::Vec3,
        _to: paragon_math::math::Vec3,
    ) -> bool {
        true
    }

    /// Enqueues a portrait studio render request for `creature` as a deferred command.
    fn request_portrait(&self, _commands: &mut CommandQueue, _creature: u32) {}

    /// Whether `object`'s room is currently visible from the hero's room (defaults to `true` when headless).
    fn room_shown(&self, _world: &World, _object: u32) -> bool {
        true
    }
}

/// Default headless adapter; tests can swap in a custom adapter.
#[derive(Default)]
pub struct HeadlessEngineAdapter;

impl EngineHostAdapter for HeadlessEngineAdapter {
    unsafe fn is_custom_action_down(&self, _world: UnsafeWorldCell<'_>, _action: &str) -> bool {
        false
    }

    fn queue_screenshot(&self, _commands: &mut CommandQueue, _hide_mod_ui: bool) {}
}

/// Bevy resource holding the active [`EngineHostAdapter`].
#[derive(Resource, Clone)]
pub struct HostEngineAdapter(pub Arc<dyn EngineHostAdapter>);

impl Default for HostEngineAdapter {
    fn default() -> Self {
        Self(Arc::new(HeadlessEngineAdapter))
    }
}

/// Frame-scoped reflected input snapshot collected by ordinary non-exclusive Bevy systems (`Res`/`Messages`)
/// so all WASM mods read identical wheel notches, fired mod key actions, and pause presses in parallel
/// via standard reflection (`ecs::get_resource("WasmInputFrame")`).
#[derive(Resource, Default, Debug, Reflect)]
#[reflect(Resource)]
pub struct WasmInputFrame {
    pub real_delta_secs: f32,
    pub pointer_over_gui: bool,
    pub text_input_focused: bool,
    pub mouse_delta: [f32; 2],
    pub wheel_notches: i32,
    pub shift_down: bool,
    pub ctrl_down: bool,
    pub alt_down: bool,
    pub left_mouse_down: bool,
    pub right_mouse_down: bool,
    pub middle_mouse_down: bool,
    pub pause_key_pressed: bool,
    pub fired_actions: Vec<String>,
    /// True when a fullscreen game screen (inventory, options, journal, etc.) is open.
    pub any_screen_open: bool,
    /// Physical window dimensions `[width, height]` in pixels (populated by host window sync).
    pub viewport_physical: [u32; 2],
    /// UI-scaled virtual HUD stage dimensions `[width, height]` (`UiScale::stage_size_for`).
    pub viewport_ui: [u32; 2],
    /// Active UI scale factor (`UiScale::factor_for(viewport_physical)`): ratio of physical pixels to logical UI stage pixels.
    pub ui_scale: f32,
    /// Cursor hover target kind: `"Nothing"`, `"Ground"`, or `"Object"`.
    pub cursor_kind: String,
    /// Ground hover position `[x, y, z]` in Dragon Age world coordinates when `cursor_kind == "Ground"`.
    pub cursor_ground: [f32; 3],
    /// True if hovered ground point is walkable when `cursor_kind == "Ground"`.
    pub cursor_walkable: bool,
    /// Hovered object ID when `cursor_kind == "Object"`.
    pub cursor_object: u32,
    #[reflect(ignore)]
    wheel_cursor: MessageCursor<MouseWheel>,
    #[reflect(ignore)]
    action_cursor: MessageCursor<ModKeyActionFired>,
    #[reflect(ignore)]
    pause_cursor: MessageCursor<PauseKeyPressed>,
}

/// Non-exclusive system that starts a fresh frame's [`WasmInputFrame`] in `ModStage::PreInput`.
pub(crate) fn refresh_input_frame_start(
    mut frame: ResMut<WasmInputFrame>,
    time: Option<Res<Time<Real>>>,
    pointer: Option<Res<PointerOverGui>>,
    mod_ui: Option<Res<ModUiState>>,
    tree: Option<Res<SharedTree>>,
    motion: Option<Res<AccumulatedMouseMotion>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    wheel: Option<Res<Messages<MouseWheel>>>,
    actions: Option<Res<Messages<ModKeyActionFired>>>,
    pause: Option<Res<Messages<PauseKeyPressed>>>,
) {
    frame.wheel_notches = 0;
    frame.fired_actions.clear();
    frame.pause_key_pressed = false;
    update_input_frame(
        &mut frame,
        time.as_deref(),
        pointer.as_deref(),
        mod_ui.as_deref(),
        tree.as_deref(),
        motion.as_deref(),
        keys.as_deref(),
        mouse.as_deref(),
        wheel.as_deref(),
        actions.as_deref(),
        pause.as_deref(),
    );
}

/// Non-exclusive system that updates live polled state and accumulates any mid-frame input messages
/// (such as `ModKeyActionFired` emitted during `InputDispatch`) without clearing earlier frame events.
pub(crate) fn refresh_input_frame_accumulate(
    mut frame: ResMut<WasmInputFrame>,
    time: Option<Res<Time<Real>>>,
    pointer: Option<Res<PointerOverGui>>,
    mod_ui: Option<Res<ModUiState>>,
    tree: Option<Res<SharedTree>>,
    motion: Option<Res<AccumulatedMouseMotion>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
    wheel: Option<Res<Messages<MouseWheel>>>,
    actions: Option<Res<Messages<ModKeyActionFired>>>,
    pause: Option<Res<Messages<PauseKeyPressed>>>,
) {
    update_input_frame(
        &mut frame,
        time.as_deref(),
        pointer.as_deref(),
        mod_ui.as_deref(),
        tree.as_deref(),
        motion.as_deref(),
        keys.as_deref(),
        mouse.as_deref(),
        wheel.as_deref(),
        actions.as_deref(),
        pause.as_deref(),
    );
}

fn update_input_frame(
    frame: &mut WasmInputFrame,
    time: Option<&Time<Real>>,
    pointer: Option<&PointerOverGui>,
    mod_ui: Option<&ModUiState>,
    tree: Option<&SharedTree>,
    motion: Option<&AccumulatedMouseMotion>,
    keys: Option<&ButtonInput<KeyCode>>,
    mouse: Option<&ButtonInput<MouseButton>>,
    wheel: Option<&Messages<MouseWheel>>,
    actions: Option<&Messages<ModKeyActionFired>>,
    pause: Option<&Messages<PauseKeyPressed>>,
) {
    frame.real_delta_secs = time.map_or(0.0, Time::delta_secs);
    frame.pointer_over_gui = pointer.is_some_and(|p| p.over) || mod_ui.is_some_and(ModUiState::over_any_ui);
    frame.text_input_focused = mod_ui.is_some_and(|u| u.text_input_focused);
    frame.any_screen_open = tree.is_some_and(|t| t.lock().any_screen());
    frame.mouse_delta = motion.map_or([0.0, 0.0], |m| [m.delta.x, m.delta.y]);
    (frame.shift_down, frame.ctrl_down, frame.alt_down) = keys.map_or((false, false, false), |k| {
        (
            k.pressed(KeyCode::ShiftLeft) || k.pressed(KeyCode::ShiftRight),
            k.pressed(KeyCode::ControlLeft) || k.pressed(KeyCode::ControlRight),
            k.pressed(KeyCode::AltLeft) || k.pressed(KeyCode::AltRight),
        )
    });
    (frame.left_mouse_down, frame.right_mouse_down, frame.middle_mouse_down) =
        mouse.map_or((false, false, false), |m| {
            (
                m.pressed(MouseButton::Left),
                m.pressed(MouseButton::Right),
                m.pressed(MouseButton::Middle),
            )
        });
    if let Some(wheel) = wheel {
        let notches: i32 = frame
            .wheel_cursor
            .read(wheel)
            .map(|ev| match ev.unit {
                MouseScrollUnit::Line => ev.y.round() as i32,
                MouseScrollUnit::Pixel => {
                    if ev.y.abs() > 0.5 {
                        ev.y.signum() as i32
                    } else {
                        0
                    }
                }
            })
            .sum();
        frame.wheel_notches += notches;
    }
    if let Some(actions) = actions {
        for ev in frame.action_cursor.read(actions) {
            frame.fired_actions.push(ev.action.clone());
        }
    }
    if let Some(pause) = pause
        && frame.pause_cursor.read(pause).next().is_some()
    {
        frame.pause_key_pressed = true;
    }
}

/// Stage-scoped gameplay event snapshot populated by a normal non-exclusive Bevy system
/// so multiple WASM mods can read the same stage's events concurrently.
#[derive(Resource, Default, Debug)]
pub struct WasmEventInbox {
    pub damage_dealt: Vec<DamageDealt>,
    pub spell_cast: Vec<SpellCast>,
    pub effect_applied: Vec<EffectApplied>,
    pub effect_removed: Vec<EffectRemoved>,
    pub creature_died: Vec<CreatureDied>,
    pub command_ended: Vec<CommandEnded>,
    pub cooldown_started: Vec<CooldownStarted>,
    pub area_changed: Vec<AreaChanged>,
    pub combat_state_changed: Vec<CombatStateChanged>,
    pub dialogue_line: Vec<DialogueLine>,
    pub game_loaded: bool,

    damage_cursor: MessageCursor<DamageDealt>,
    spell_cursor: MessageCursor<SpellCast>,
    effect_applied_cursor: MessageCursor<EffectApplied>,
    effect_removed_cursor: MessageCursor<EffectRemoved>,
    died_cursor: MessageCursor<CreatureDied>,
    cmd_ended_cursor: MessageCursor<CommandEnded>,
    cd_cursor: MessageCursor<CooldownStarted>,
    area_cursor: MessageCursor<AreaChanged>,
    combat_cursor: MessageCursor<CombatStateChanged>,
    dialogue_cursor: MessageCursor<DialogueLine>,
    loaded_cursor: MessageCursor<GameLoaded>,
}

/// Non-exclusive system populating [`WasmEventInbox`] from typed Bevy message queues.
pub(crate) fn refresh_event_inbox(
    mut inbox: ResMut<WasmEventInbox>,
    damage: Option<Res<Messages<DamageDealt>>>,
    spell: Option<Res<Messages<SpellCast>>>,
    effect_applied: Option<Res<Messages<EffectApplied>>>,
    effect_removed: Option<Res<Messages<EffectRemoved>>>,
    died: Option<Res<Messages<CreatureDied>>>,
    cmd_ended: Option<Res<Messages<CommandEnded>>>,
    cd: Option<Res<Messages<CooldownStarted>>>,
    area: Option<Res<Messages<AreaChanged>>>,
    combat: Option<Res<Messages<CombatStateChanged>>>,
    dialogue: Option<Res<Messages<DialogueLine>>>,
    loaded: Option<Res<Messages<GameLoaded>>>,
) {
    let inbox = &mut *inbox;
    inbox.damage_dealt.clear();
    if let Some(msgs) = damage.as_deref() {
        inbox.damage_dealt.extend(inbox.damage_cursor.read(msgs).copied());
    }
    inbox.spell_cast.clear();
    if let Some(msgs) = spell.as_deref() {
        inbox.spell_cast.extend(inbox.spell_cursor.read(msgs).copied());
    }
    inbox.effect_applied.clear();
    if let Some(msgs) = effect_applied.as_deref() {
        inbox
            .effect_applied
            .extend(inbox.effect_applied_cursor.read(msgs).copied());
    }
    inbox.effect_removed.clear();
    if let Some(msgs) = effect_removed.as_deref() {
        inbox
            .effect_removed
            .extend(inbox.effect_removed_cursor.read(msgs).copied());
    }
    inbox.creature_died.clear();
    if let Some(msgs) = died.as_deref() {
        inbox.creature_died.extend(inbox.died_cursor.read(msgs).copied());
    }
    inbox.command_ended.clear();
    if let Some(msgs) = cmd_ended.as_deref() {
        inbox.command_ended.extend(inbox.cmd_ended_cursor.read(msgs).copied());
    }
    inbox.cooldown_started.clear();
    if let Some(msgs) = cd.as_deref() {
        inbox.cooldown_started.extend(inbox.cd_cursor.read(msgs).cloned());
    }
    inbox.area_changed.clear();
    if let Some(msgs) = area.as_deref() {
        inbox.area_changed.extend(inbox.area_cursor.read(msgs).cloned());
    }
    inbox.combat_state_changed.clear();
    if let Some(msgs) = combat.as_deref() {
        inbox
            .combat_state_changed
            .extend(inbox.combat_cursor.read(msgs).copied());
    }
    inbox.dialogue_line.clear();
    if let Some(msgs) = dialogue.as_deref() {
        inbox.dialogue_line.extend(inbox.dialogue_cursor.read(msgs).cloned());
    }
    inbox.game_loaded = loaded
        .as_deref()
        .is_some_and(|msgs| inbox.loaded_cursor.read(msgs).next().is_some());
}
