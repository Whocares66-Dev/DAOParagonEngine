//! The interface's first pieces (issue #19), in Bevy UI on the interface's camera: the hero's
//! health and mana or stamina bars, the controlled creature's quickbar (its current bar's slots, by
//! NameStrRef), the creature selected (a left click on it) with its health. No ring of its own is drawn under the creature
//! selected: the engine's rings are its own effects (render/vfx/rings.rs `selection_rings`, 0x006AAC50); #347 (a red line circle off a
//! clicked follower's feet was this file's stand-in).
//!
//! 1 to 0 use the quickbar's slots 1 to 10 as a click on the quickbar does in the game (`PerformAbilityMessage`, aim.rs:
//! on its user, the caster's attack target, or aimed). Not the game's look (its Scaleform movies, #19), nor yet its
//! icons, tooltips, cooldowns shown or the party's portraits.
//!
//! A bar's fill is the property's current value over its total, as the game's movies read `Attributes.<id>.Current` and
//! `.Total` (gui.rs's member view; the total is worked out on every read, CreatureProperties::GetTotal 0x006435C0,
//! properties.rs), so a health or mana maximum that grows with a level or an item shows at once.

use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::prelude::*;

/// The creature the player has selected, by its object.
#[derive(Resource, Default)]
pub struct Selected(pub Option<u32>);

/// A selection of a creature gone, or left in another area by a transition, is dropped, so nothing (the quickbar's target
/// among them) acts on it, as the engine looks its target up afresh (`GetObjectById(g_selectedTarget)`, 0x00711B50). A load
/// keeps it: the target is written by `GameModeExplore::SelectTarget` 0x0070D030 alone, which nothing on a load calls.
fn drop_stale_selection(world: Res<ScriptWorld>, mut selected: ResMut<Selected>) {
    let Some(id) = selected.0 else { return };
    let w = &world.0;
    let here = w.get(w.hero()).map(|h| h.area);
    if w.get(id).map(|o| o.area) != here || here.is_none() {
        selected.0 = None;
    }
}

/// Whether this frame's left click was taken by the interface (a creature selected), so it is not a
/// walk too.
#[derive(Resource, Default)]
pub struct ClickTaken(pub bool);

/// Whether the game's own interface (gui.rs, the `gui` feature) took this frame's click, so it is not the world's too; and,
/// by button (left 0, right 1, middle 2), whether it took that button's last press: the click's release, frames later, is
/// the interface's too, not the world's (#253: the first alone is set in the frame of the press, and a release over the
/// world after a press the interface took still picked and acted there).
#[derive(Resource, Default)]
pub struct GuiTaken(pub bool, pub [bool; 3]);

impl GuiTaken {
    /// Whether the interface took the press of this mouse button that is held, or was released this frame.
    pub fn took_press(&self, button: MouseButton) -> bool {
        match button {
            MouseButton::Left => self.1[0],
            MouseButton::Right => self.1[1],
            MouseButton::Middle => self.1[2],
            _ => false,
        }
    }
}

/// The pointer and the game's interface this frame, for the cursor's pick (controls.rs `update_cursor`): whether it is
/// over something of a movie that takes the mouse (`ScaleformManager::MouseOverInterface` 0x00511420, which the pick
/// asks first, 0x0070EAAC), and the creature a portrait's rollover wrote to `GameModeExplore.GUITargetedPlayer`
/// (0x00C35FF0, Portrait.as:69-82), 0 and -1 being none. Both stay unset without the `gui` feature.
#[derive(Resource)]
pub struct PointerOverGui {
    pub over: bool,
    pub targeted_player: Option<u32>,
    /// The interface's default cursor (`GUISystem` +0x104, "standard" from its constructor 0x00524379, set each frame by
    /// `ScaleformManager::Update` 0x00516760; cursor.rs `interface_default`), which `GUISystem::SetCursor` 0x00523960 passes
    /// for the empty name as it is.
    pub cursor: String,
    /// The cursors the movies asked for with `SetCursorMessage` since the last frame, in order (`GUISystem::SetCursor` 0x00523960,
    /// reached by the message's handler 0x00523940); an empty name is the interface's own.
    pub asked: Vec<String>,
}

impl Default for PointerOverGui {
    fn default() -> Self {
        Self {
            over: false,
            targeted_player: None,
            cursor: crate::input::cursor::STANDARD.to_owned(),
            asked: Vec::new(),
        }
    }
}

/// Present when the game's own HUD movies are played: the placeholder below is not drawn.
#[derive(Resource)]
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub struct RealHud;

#[derive(Component)]
struct HudText;

#[derive(Component)]
enum Bar {
    Health,
    Mana,
    Target,
}

#[derive(Component)]
struct QuickbarText;

#[derive(Component)]
struct TargetText;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Selected>()
            .init_resource::<ClickTaken>()
            .init_resource::<GuiTaken>()
            .init_resource::<PointerOverGui>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    drop_stale_selection.before(pick).before(quickbar_keys),
                    pick,
                    double_click.after(pick).after(crate::movement::follow::mark_controlled),
                    center_on_party,
                    quickbar_keys,
                    update,
                ),
            );
    }
}

fn bar(parent: &mut ChildSpawnerCommands, kind: Bar, colour: Color) {
    parent
        .spawn((
            Node {
                width: Val::Px(220.0),
                height: Val::Px(10.0),
                margin: UiRect::top(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
        ))
        .with_children(|b| {
            b.spawn((
                kind,
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(colour),
            ));
        });
}

fn setup(mut commands: Commands, real: Option<Res<RealHud>>) {
    if real.is_some() {
        return;
    }
    let font = |size: f32| TextFont {
        font_size: bevy::text::FontSize::Px(size),
        ..default()
    };
    // The hero: name, health, mana or stamina; bottom left.
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: Val::Px(16.0),
            bottom: Val::Px(16.0),
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .with_children(|p| {
            p.spawn((HudText, Text::new(""), font(16.0), TextColor(Color::WHITE)));
            bar(p, Bar::Health, Color::srgb(0.7, 0.1, 0.1));
            bar(p, Bar::Mana, Color::srgb(0.2, 0.35, 0.85));
        });
    // The quickbar: bottom middle.
    commands.spawn((
        QuickbarText,
        Text::new(""),
        font(15.0),
        TextColor(Color::srgb(0.95, 0.9, 0.75)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(30.0),
            right: Val::Percent(30.0),
            bottom: Val::Px(16.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
    ));
    // The creature selected: top middle.
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(40.0),
            right: Val::Percent(40.0),
            top: Val::Px(12.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|p| {
            p.spawn((TargetText, Text::new(""), font(16.0), TextColor(Color::WHITE)));
            bar(p, Bar::Target, Color::srgb(0.75, 0.2, 0.1));
        });
}

/// A bar's current value, its total and how full it is: the current over the total (a total that is not above 0 gives an
/// empty bar). The values are properties.gda's value types 3 (current) and 1 (total) through the engine's own answer.
fn bar_value(world: &paragon_core::World, id: u32, property: i32) -> (f32, f32) {
    // GetCurrent 0x006437A0 and GetTotal 0x006435C0.
    let now = paragon_core::property_current(world, id, property);
    let total = paragon_core::property_total(world, id, property);
    (now, fill_of(now, total))
}

/// The fraction of a bar: `current / total`, 0 where the total is not above 0, within 0 and 1.
fn fill_of(current: f32, total: f32) -> f32 {
    if total > 0.0 {
        (current / total).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// One slot of the quickbar shown: its slot on the bar, the ability, its name, and the item it is used from
/// (`OBJECT_INVALID` for none; an id whose item is gone stays, its copies in the bar's `items`).
pub struct QuickSlot {
    pub slot: i32,
    pub ability: i32,
    pub name: String,
    pub item: u32,
}

/// The controlled creature's quickbar: the slots of its current bar (the script world's quick bars, SetQuickslot's and the
/// save's), in slot order. Nobody controlled, or a creature without the party's data: none.
pub fn quickbar(
    install: &daolib_sys::Index,
    talks: &crate::conversation::dialogue::Talks,
    world: &ScriptWorld,
) -> Vec<QuickSlot> {
    let w = &world.0;
    let controlled = paragon_core::controlled(w);
    let Some(bar) = w.interface.quickbars.get(&controlled) else {
        return Vec::new();
    };
    let number = |id: i32, column: &str| {
        install
            .worksheet_cell(1, id, column)
            .ok()
            .and_then(|c| c.number())
            .map(|n| n as i32)
    };
    let mut slots: Vec<QuickSlot> = bar
        .slots
        .iter()
        .filter(|((b, _), s)| *b == bar.current && s.ability != 0)
        .map(
            |(&(_, slot), &paragon_core::QuickSlot { ability, item, .. })| QuickSlot {
                slot,
                ability,
                name: number(ability, "NameStrRef")
                    .and_then(|n| talks.string(n as u32))
                    .unwrap_or_else(|| format!("ability {ability}")),
                item,
            },
        )
        .collect();
    slots.sort_unstable_by_key(|s| s.slot);
    slots
}

/// A left click on a creature selects it (the creature the ray meets, as the right button's action finds its target; the ray is
/// `CastCursorRay`'s, 0x0070B590).
#[allow(clippy::too_many_arguments)]
pub fn pick(
    gui: Res<GuiTaken>,
    mouse: Res<ButtonInput<MouseButton>>,
    pointer: crate::input::controls::Pointer,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: crate::input::controls::Creatures,
    install: Res<crate::world::level::Install>,
    scene: crate::input::controls::PickScene,
    mut world: ResMut<ScriptWorld>,
    mut selected: ResMut<Selected>,
    mut taken: ResMut<ClickTaken>,
    buttons: Res<crate::input::controls::MouseButtons>,
    drag: Res<crate::input::controls::DragBox>,
    inputs: Res<crate::input::Inputs>,
    (aiming, mut cache, talks, game): (
        Res<crate::input::aim::AbilityTargeting>,
        ResMut<crate::scripting::ScriptCache>,
        Option<Res<crate::conversation::dialogue::Talks>>,
        Res<crate::camera::GameCamera>,
    ),
) {
    taken.0 = gui.0;
    // The select button's release (controls.rs; SelectPartyMemberUnderCursorMessage and SelectHostileUnderCursor).
    // A drag's release is the box's (controls.rs `drag_box`), not a click. While an ability is aimed the input context is
    // a targeting one (0x00710120), whose release is the aim's (aim.rs `click`).
    if aiming.is_in_targeting_mode() {
        taken.0 |= mouse.just_released(buttons.select);
        return;
    }
    if gui.0 || !mouse.just_released(buttons.select) || drag.ended || gui.took_press(buttons.select) {
        return;
    }
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    let Some(cast) = pointer
        .position()
        .and_then(|c| crate::camera::projection::cursor_segment(camera, eye, c, scene.aspect.0, *scene.clip))
    else {
        return;
    };
    let hero = paragon_core::controlled(&world.0);
    let skipped = pick_skips(&world.0, game.is_tactical_view()); // IsTacticalCamera, 0x0070EC76 (0x0076EF50)
    let hit = crate::input::controls::creature_under_ray(&world.0, &install.0, cast, skipped, &scene, &creatures); // 0x0070F27B
    if let Some(object) = hit {
        // A party member is selected (Party::Select, Shift adding); any other creature is marked.
        let add = inputs.is_down(crate::input::NumberedInput::SelectionModifier);
        // Only a party member: `Party::Select` (0x00639E50, reached from 0x0070C0B0 with the cursor's object) tests no
        // more than +0x7F9 and life, and +0x7F9 is 1 from the constructor (0x006BA402) for every creature, so a hostile
        // clicked would become the controlled creature (seen: a genlock controlled, then destroyed, and the party
        // deaf to orders). What keeps the engine's select to the party is the input context the cursor's
        // object gives (`GameModeExplore::UpdateInputContext` 0x00710120, from the hover 0x0070F270 keeps): only the controlled
        // creature, or a living one `CCParty::IsInParty`, is CursorOverPartyMember (or CursorOverPortrait), the contexts
        // that bind `SelectPartyMemberUnderCursorMessage`; a hostile is CursorOverHostileNPC, which binds
        // `SelectHostileUnderCursorMessage` alone (DAOLib dev/input_modes.csv).
        let member = paragon_core::members_in_order(&world.0).contains(&object);
        if member && paragon_core::select(&mut paragon_core::Functions::new(&mut world.0), object, add) {
            taken.0 = true;
            return;
        }
        // A hostile one (`SelectHostileUnderCursorMessage` 0x00712DE0, bound under the cursor over a hostile, 0x00710120):
        // each selected member's attack target (its combat data's +4) becomes it, which an AutoTarget ability then uses
        // (aim.rs), and the primary action is performed again for each where the controlled creature is already going for
        // a hostile one (0x00710B60, core `select_hostile_under_cursor`).
        if paragon_core::hostile_to(&world.0, hero, object) {
            let host = crate::input::controls::ClickHost::new(&install.0, Vec::new());
            crate::input::controls::order_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                paragon_core::select_hostile_under_cursor(f, &host, object)
            });
        }
        selected.0 = Some(object);
        taken.0 = true;
        info!("selected {}", world.0.get(object).map_or("?", |o| o.tag.as_str()));
    }
}

/// The creature the pick passes over (`GameModeExplore::PickUnderCursor` 0x0070EAA0): a creature that is the one selected
/// member is skipped while the camera is not the tactical one (slot 0x3C, `IsTacticalCamera` 0x0076EF50) and no ability is
/// aimed (the caller's test); no creature at all (`OBJECT_INVALID`) otherwise.
fn pick_skips(world: &paragon_core::World, tactical: bool) -> u32 {
    let alone = paragon_core::selection(world);
    match alone.as_slice() {
        [only] if !tactical => *only,
        _ => paragon_core::OBJECT_INVALID,
    }
}

/// The select button's double-click on a party member (two presses within 200 ms, 0x0088028F, the second a "double-click"
/// event): `CenterOnObjectUnderCursorMessage` (`GameModeExplore::HandleMessage` 0x0070C100, bound under the cursor over a
/// party member or a portrait) selects the creature the cursor is over (`CCParty::Select(id, 0)`, the hover +0xCC that
/// `UpdateCursor` 0x0070F270 takes from the pick, [`pick_skips`]) and snaps the camera to it
/// (`CameraControllerExplore::SnapToTarget` 0x0076FCE0: the focus on the target, the pan zeroed by 0x0076EC00, no ease).
#[allow(clippy::too_many_arguments)]
fn double_click(
    gui: Res<GuiTaken>,
    mouse: Res<ButtonInput<MouseButton>>,
    buttons: Res<crate::input::controls::MouseButtons>,
    time: Res<Time<Real>>,
    pointer: crate::input::controls::Pointer,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    creatures: crate::input::controls::Creatures,
    install: Res<crate::world::level::Install>,
    scene: crate::input::controls::PickScene,
    mut world: ResMut<ScriptWorld>,
    mut targets: MessageWriter<crate::camera::CameraTarget>,
    mut last: Local<f64>,
    aiming: Res<crate::input::aim::AbilityTargeting>,
    game: Res<crate::camera::GameCamera>,
) {
    if gui.0 || !mouse.just_pressed(buttons.select) || aiming.is_in_targeting_mode() {
        return;
    }
    let now = time.elapsed_secs_f64();
    let before = std::mem::replace(&mut *last, now);
    if now - before >= DOUBLE_CLICK {
        return;
    }
    *last = f64::NEG_INFINITY;
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    let Some(cast) = pointer
        .position()
        .and_then(|c| crate::camera::projection::cursor_segment(camera, eye, c, scene.aspect.0, *scene.clip))
    else {
        return;
    };
    let skipped = pick_skips(&world.0, game.is_tactical_view()); // IsTacticalCamera, 0x0070EC76 (0x0076EF50)
    let hit = crate::input::controls::creature_under_ray(&world.0, &install.0, cast, skipped, &scene, &creatures); // 0x0070F27B
    // Only where the hover is a party member: the contexts that bind the message (`UpdateInputContext` 0x00710120).
    if let Some(object) = hit
        && paragon_core::members_in_order(&world.0).contains(&object)
        && paragon_core::select(&mut paragon_core::Functions::new(&mut world.0), object, false)
    {
        targets.write(crate::camera::CameraTarget::Snap);
    }
}

/// `CenterOnMainPartyMemberMessage` (`GameModeExplore` 0x0070C0E0): the explore camera controller's slot 0x20, which
/// `CenterOnObjectUnderCursorMessage` (0x0070C100) and `CenterOnObjectMessage` (0x0070C140, [`center_on_object`]) call as
/// well after their `CCParty::Select(id, 0)`: `SnapToTarget` (0x0076FCE0), the focus on the controlled creature at once.
/// Slot 0x20 is `SnapToTarget`: the controller's vtable is 0x00B1D954 (stored at 0x0076F8CC), and its entry 0x00B1D974 is 0x0076FCE0.
fn center_on_party(
    mut keys: MessageReader<crate::input::KeyMessage>,
    mut targets: MessageWriter<crate::camera::CameraTarget>,
) {
    for m in keys.read() {
        if matches!(m, crate::input::KeyMessage::Other("CenterOnMainPartyMemberMessage")) {
            targets.write(crate::camera::CameraTarget::Snap);
        }
    }
}

/// `CenterOnObjectMessage` (0x0070C140): the object selected alone (`CCParty::Select(id, 0)`), then the camera snapped to the
/// controlled creature (slot 0x20).
#[cfg_attr(not(feature = "gui"), allow(dead_code))] // the interface's message (ui/gui.rs)
pub fn center_on_object(
    world: &mut paragon_core::World,
    id: u32,
    targets: &mut MessageWriter<crate::camera::CameraTarget>,
) {
    paragon_core::select(&mut paragon_core::Functions::new(world), id, false);
    targets.write(crate::camera::CameraTarget::Snap);
}

/// Two presses of a button within this are a double-click (0x0088028F: 200 ms).
const DOUBLE_CLICK: f64 = 0.2;

/// `ActivateQuickslot1..10` (1 to 0 by default): the quickbar's abilities used. The key sends `InvokeCallbackMessage
/// Quickbar Quickbar.ActivateQuickslot <n>` (`Input::RegisterActions` 0x006E30D0), whose movie function presses the
/// slot (Quickbar.as `ActivateQuickslot`: the slot's `UseAbility`), which sends `PerformAbilityMessage` as a click on
/// the slot does: aim.rs `perform_ability`. Let through by the explore and combat modes (`RegisterInputMessages`
/// 0x006DC900).
#[allow(clippy::too_many_arguments)]
fn quickbar_keys(
    mut messages: MessageReader<crate::input::KeyMessage>,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    casts: Query<(&ScriptObject, &crate::scripting::abilities::Casting)>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    mut targeting: ResMut<crate::input::aim::AbilityTargeting>,
    inputs: Res<crate::input::Inputs>,
    selected: Res<crate::input::target_cycle::SelectedTarget>,
) {
    let Some(n) = messages.read().find_map(|m| match *m {
        crate::input::KeyMessage::ActivateQuickslot(n) => Some(n),
        _ => None,
    }) else {
        return;
    };
    // Message n is the bar's slot n - 1 (DAOLib dev/GUI.md's key table).
    let slot = usize::from(n.saturating_sub(1));
    let Some(talks) = talks else { return };
    // Key n is ActivateQuickslot<n>, the bar's slot n - 1 (DAOLib dev/GUI.md's key table).
    let caster = paragon_core::controlled(&world.0);
    let conjuring = crate::scripting::abilities::conjuring_of(&casts, caster);
    let Some(s) = quickbar(&install.0, &talks, &world)
        .into_iter()
        .find(|s| s.slot == slot as i32)
    else {
        return;
    };
    crate::input::aim::perform_ability(
        &mut world,
        &install.0,
        &mut cache,
        Some(&talks),
        &mut targeting,
        s.ability,
        caster,
        s.item,
        conjuring,
        inputs.is_down(crate::input::NumberedInput::ForceSelfTarget),
        selected.0,
    );
}

/// The player's order for `caster` to use an ability (`Orders::UseAbility` 0x007F6690, from `GameModeExplore::UseAbility`
/// 0x00711680; ORDER_RECEIVED and the `ProcessWithEvent` event are `paragon_core::ability_order_head`; its branch for a mode switched on is not here, as before): USE_ABILITY with int 0 the ability, object 0 the target (`OBJECT_INVALID` for a point) and vector 0 the
/// point, queued as the player's (`QueuePlayerCommand` 0x0073D060, FLAG_PLAYER) after commands.gda's add behaviour (hard
/// behind anything else, soft behind another ability).
#[allow(clippy::too_many_arguments)]
pub fn order_ability(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    ability: i32,
    caster: u32,
    target: u32,
    point: Option<[f32; 3]>,
) {
    // Nothing for a caster gone or dead (its slot 0x1D0, `CCCreature::IsDead` 0x006A3660, answering 1: no stats, or health below 1).
    if world.0.get(caster).is_none() || world.0.creature_dead(caster) {
        info!("ability {ability}: nobody to use it");
        return;
    }
    // `Orders::OrderReceived` (0x007F66F8) and the `ProcessWithEvent` event of the three crafting skills (0x007F6772), no command.
    if crate::scripting::with_functions(world, install, cache, talks, |f| {
        paragon_core::ability_order_head(f, ability, caster, target)
    }) {
        return;
    }
    info!(
        "use ability {ability} at {}",
        world
            .0
            .get(target)
            .map_or_else(|| format!("{point:?}"), |o| o.tag.clone())
    );
    // The player's order (Orders::UseAbility 0x007F6690 to QueuePlayerCommand 0x0073D060, which marks it the player's:
    // FLAG_PLAYER) goes to the back of the queue after the add behaviour's clear (QueueCommand 0x0073CD10 with the
    // override -1: commands.gda's row 25, AddBehavior 2, AddBehaviorSelf 1), which takes off the Wait the party's AI
    // gives an idle controlled creature (AI_SetPartyAllowedToAttack); the AI holds off while the queue is not empty.
    let area = world.0.get(caster).map_or(paragon_core::OBJECT_INVALID, |o| o.area);
    let order = paragon_core::CommandData {
        kind: paragon_core::USE_ABILITY,
        ints: vec![ability],
        floats: vec![-1.0],
        objects: vec![target],
        strings: vec![String::new()],
        location: point.map(|position| paragon_core::Location {
            area,
            position,
            ..paragon_core::Location::default()
        }),
        ..paragon_core::CommandData::default()
    };
    crate::scripting::queue_player_order(world, install, cache, talks, caster, order);
}

#[allow(clippy::type_complexity)]
fn update(
    world: Res<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    selected: Res<Selected>,
    mut texts: ParamSet<(
        Query<&mut Text, With<HudText>>,
        Query<&mut Text, With<QuickbarText>>,
        Query<&mut Text, With<TargetText>>,
    )>,
    mut bars: Query<(&Bar, &mut Node)>,
) {
    let w = &world.0;
    let hero_id = w.hero();
    let Some(hero) = w.get(hero_id) else { return };
    // The health and the mana or stamina properties (the bars of the party movie's `Attributes.<id>`, 0x0071E300).
    let (health, health_fill) = bar_value(w, hero_id, paragon_core::HEALTH);
    let (mana, mana_fill) = bar_value(w, hero_id, paragon_core::MANA_STAMINA);
    let name = hero.strings.get("name").cloned().unwrap_or_else(|| "Hero".into());
    let target = selected.0.and_then(|t| w.get(t).map(|o| (t, o)));
    // The target's health, property 7 as above (0x0071E300).
    let target_fill = target.map(|(t, _)| bar_value(w, t, paragon_core::HEALTH));
    if let Ok(mut text) = texts.p0().single_mut() {
        let shown = format!("{name}   {health:.0} health   {mana:.0} mana");
        if text.0 != shown {
            text.0 = shown;
        }
    }
    if let Some(talks) = talks
        && let Ok(mut text) = texts.p1().single_mut()
    {
        let shown = quickbar(&install.0, &talks, &world)
            .iter()
            .filter(|s| s.slot < 10)
            .map(|s| format!("{} {}", (s.slot + 1) % 10, s.name))
            .collect::<Vec<_>>()
            .join("    ");
        if text.0 != shown {
            text.0 = shown;
        }
    }
    if let Ok(mut text) = texts.p2().single_mut() {
        let shown = match target {
            Some((id, o)) if world.0.creature_dead(id) => format!("{} (dead)", o.tag),
            Some((_, o)) => o.tag.clone(),
            None => String::new(),
        };
        if text.0 != shown {
            text.0 = shown;
        }
    }
    for (kind, mut node) in &mut bars {
        let f = match kind {
            Bar::Health => health_fill,
            Bar::Mana => mana_fill,
            Bar::Target => target_fill.map_or(0.0, |(_, f)| f),
        };
        let width = Val::Percent((f * 100.0).clamp(0.0, 100.0));
        if node.width != width {
            node.width = width;
        }
    }
}

#[cfg(test)]
mod selection_tests {
    /// A bar is the current over the total; a total of nothing is an empty bar; a current over the total is a full one.
    #[test]
    fn a_bar_is_the_current_over_the_total() {
        assert_eq!(super::fill_of(50.0, 200.0), 0.25);
        assert_eq!(super::fill_of(10.0, 0.0), 0.0);
        assert_eq!(super::fill_of(300.0, 200.0), 1.0);
    }

    use super::*;

    /// A selection of a creature gone from the world is dropped before anything acts on it.
    #[test]
    fn a_selection_of_a_creature_gone_is_dropped() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>()
            .insert_resource(Selected(Some(987_654)))
            .add_systems(Update, drop_stale_selection);
        app.update();
        assert_eq!(app.world().resource::<Selected>().0, None);
    }
}
