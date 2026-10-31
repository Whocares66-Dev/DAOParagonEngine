//! The interface's first pieces (issue #19), in Bevy UI on the interface's camera: the hero's
//! health and mana or stamina bars, the controlled creature's quickbar (its current bar's slots, by
//! NameStrRef), the creature selected (a left click on it) with its health, and a ring under it.
//!
//! 1 to 0 use the quickbar's slots 1 to 10 at the creature selected, or at the hero for one that
//! targets its user (TargetType 1), as a click on the quickbar does in the game: what the hero was
//! doing cleared, then USE_ABILITY. Not the game's look (its Scaleform movies, #19), nor yet its
//! icons, tooltips, cooldowns shown or the party's portraits.
//!
//! Stand-in, marked: a bar's maximum is the highest value seen, until the script crate gives the
//! properties' totals to the host.

use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// The creature the player has selected, by its object.
#[derive(Resource, Default)]
pub struct Selected(pub Option<u32>);

/// A selection of a creature gone, or left in another area by a transition, is dropped, so nothing (the quickbar's target
/// among them) acts on it; a load clears the selection where it replaces the world (savegame.rs). Whether the engine keeps
/// a target over a load is not read (inferred).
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
#[derive(Resource, Default)]
pub struct PointerOverGui {
    pub over: bool,
    pub targeted_player: Option<u32>,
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
                    pick.before(crate::walk::click_route),
                    double_click.after(pick),
                    quickbar_keys,
                    update,
                    ring,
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

/// An object's property value (properties.gda's row, value type 3 the current); none where unset.
fn value(o: &paragon_script::Object, property: i32, kind: i32) -> Option<f32> {
    o.properties.get(&(property, kind)).copied()
}

/// One slot of the quickbar shown: its slot on the bar, the ability, its name, whether it targets its user, the item it is
/// used from (`OBJECT_INVALID` for none; an id whose item is gone stays, its copies in the bar's `items`), and whether it
/// may be used now with `CanUseAbility`'s reason where not (`paragon_script::quickslot_usable`: 244342 for a gone item;
/// none for a refusal without text, such as a cooldown).
pub struct QuickSlot {
    pub slot: i32,
    pub ability: i32,
    pub name: String,
    pub on_self: bool,
    pub item: u32,
    pub usable: Result<(), Option<i32>>,
}

/// The controlled creature's quickbar: the slots of its current bar (the script world's quick bars, SetQuickslot's and the
/// save's), in slot order. Nobody controlled, or a creature without the party's data: none. `conjuring` is the ability the
/// controlled creature's use is conjuring (`scripting::conjuring_of`).
pub fn quickbar(
    install: &daolib_sys::Index,
    talks: &crate::dialogue::Talks,
    world: &ScriptWorld,
    conjuring: Option<i32>,
) -> Vec<QuickSlot> {
    let w = &world.0;
    let controlled = paragon_script::controlled(w);
    let Some(bar) = w.interface.quickbars.get(&controlled) else {
        return Vec::new();
    };
    let data = crate::scripting::InstallData::new(install, Some(talks));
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
            |(&(_, slot), &paragon_script::QuickSlot { ability, item, .. })| QuickSlot {
                slot,
                ability,
                name: number(ability, "NameStrRef")
                    .and_then(|n| talks.string(n as u32))
                    .unwrap_or_else(|| format!("ability {ability}")),
                on_self: number(ability, "TargetType") == Some(1),
                item,
                usable: paragon_script::quickslot_usable(w, Some(&data), controlled, slot, conjuring),
            },
        )
        .collect();
    slots.sort_unstable_by_key(|s| s.slot);
    slots
}

/// A left click on a creature selects it (the creature the ray meets, as the right button's action finds its target).
#[allow(clippy::too_many_arguments)]
pub fn pick(
    gui: Res<GuiTaken>,
    mouse: Res<ButtonInput<MouseButton>>,
    pointer: crate::controls::Pointer,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render_path::PathCamera>>,
    creatures: crate::controls::Creatures,
    install: Res<crate::level::Install>,
    scene: crate::controls::PickScene,
    mut world: ResMut<ScriptWorld>,
    mut selected: ResMut<Selected>,
    mut taken: ResMut<ClickTaken>,
    buttons: Res<crate::controls::MouseButtons>,
    drag: Res<crate::controls::DragBox>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    taken.0 = gui.0;
    // The select button's release (controls.rs; SelectPartyMemberUnderCursorMessage and SelectHostileUnderCursor).
    // A drag's release is the box's (controls.rs `drag_box`), not a click.
    if gui.0 || !mouse.just_released(buttons.select) || drag.ended || gui.took_press(buttons.select) {
        return;
    }
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    let Some(ray) = pointer.position().and_then(|c| camera.viewport_to_world(eye, c).ok()) else {
        return;
    };
    let hero = paragon_script::controlled(&world.0);
    let hit = crate::controls::creature_under_ray(&world.0, &install.0, ray, hero, &scene, &creatures);
    if let Some(object) = hit {
        // A party member is selected (Party::Select, Shift adding); any other creature is marked.
        let add = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        // Only a party member: `Party::Select` (0x00639E50, reached from 0x0070C0B0 with the cursor's object) tests no
        // more than +0x7F9 and life, and +0x7F9 is 1 from the constructor (0x006BA402) for every creature, so a hostile
        // clicked would become the controlled creature (seen: a genlock controlled, then destroyed, and the party
        // deaf to orders). What keeps the engine's select to the party (the binding's condition, or the hover value
        // 0x0070F270 gives for a hostile) is not read: inferred (#169).
        let member = paragon_script::members_in_order(&world.0).contains(&object);
        if member && paragon_script::select(&mut world.0, object, add) {
            taken.0 = true;
            return;
        }
        selected.0 = Some(object);
        taken.0 = true;
        info!("selected {}", world.0.get(object).map_or("?", |o| o.tag.as_str()));
    }
}

/// The select button's double-click on a party member (two presses within 200 ms, 0x0088028F, the second a "double-click"
/// event): `CenterOnObjectUnderCursorMessage` (`GameModeExplore::HandleMessage` 0x0070C100, bound under the cursor over a
/// party member or a portrait) selects it (`CCParty::Select(id, 0)`) and snaps the camera to it
/// (`CameraControllerExplore::SnapToTarget` 0x0076FCE0: the focus on the target, the pan zeroed by 0x0076EC00, no ease).
/// INFERRED (#169): the member is the one the first click selected (the second press's pick passes over the controlled
/// creature, as the pick does, so the press is taken as the double-click when the first click changed control).
fn double_click(
    gui: Res<GuiTaken>,
    mouse: Res<ButtonInput<MouseButton>>,
    buttons: Res<crate::controls::MouseButtons>,
    time: Res<Time<Real>>,
    world: Res<ScriptWorld>,
    mut game: ResMut<crate::camera::GameCamera>,
    mut last: Local<(f64, u32)>,
) {
    if gui.0 || !mouse.just_pressed(buttons.select) {
        return;
    }
    let now = time.elapsed_secs_f64();
    let controlled = paragon_script::controlled(&world.0);
    let (at, before) = std::mem::replace(&mut *last, (now, controlled));
    if now - at < DOUBLE_CLICK
        && before != controlled
        && paragon_script::members_in_order(&world.0).contains(&controlled)
    {
        game.snap();
        *last = (f64::NEG_INFINITY, controlled);
    }
}

/// Two presses of a button within this are a double-click (0x0088028F: 200 ms).
const DOUBLE_CLICK: f64 = 0.2;

/// `ActivateQuickslot1..10` (1 to 0 by default; keymap.rs): the quickbar's abilities used. The engine sends
/// `InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot <n>` (`Input::RegisterActions` 0x006E30D0), whose movie
/// function presses the slot (Quickbar.as `ActivateQuickslot`: the slot's `UseAbility`); here the slot is used at once. In
/// the explore and combat modes (`Input::RegisterInputMessages` 0x006DC900).
fn quickbar_keys(
    input: crate::keymap::Inputs,
    install: Res<crate::level::Install>,
    talks: Option<Res<crate::dialogue::Talks>>,
    selected: Res<Selected>,
    casts: Query<(&ScriptObject, &crate::scripting::Casting)>,
    mut world: ResMut<ScriptWorld>,
) {
    if !crate::keymap::in_play(&world.0) {
        return;
    }
    let Some(slot) = (1..=10).position(|n| input.pressed(&format!("ActivateQuickslot{n}"))) else {
        return;
    };
    let Some(talks) = talks else { return };
    // Key n is ActivateQuickslot<n>, the bar's slot n - 1 (DAOLib dev/GUI.md's key table).
    let conjuring = crate::scripting::conjuring_of(&casts, paragon_script::controlled(&world.0));
    let Some(s) = quickbar(&install.0, &talks, &world, conjuring)
        .into_iter()
        .find(|s| s.slot == slot as i32)
    else {
        return;
    };
    // The player's order asks CanUseAbility before it issues a command (GameModeExplore's PerformAbilityMessage handler,
    // 0x00711C38; `dao/Addresses.h`, kCCCreatureStats_CanUseAbility): a greyed slot does nothing.
    if let Err(reason) = s.usable {
        let why = reason
            .and_then(|r| talks.string(r as u32))
            .unwrap_or_else(|| "not now".into());
        info!("{}: {why}", s.name);
        return;
    }
    if s.item != paragon_script::OBJECT_INVALID {
        let caster = paragon_script::controlled(&world.0);
        let target = if s.on_self { None } else { selected.0 };
        if let Err(e) = crate::scripting::spending::use_item(
            &mut world,
            &install.0,
            Some(&talks),
            caster,
            s.item,
            target,
            Some(s.ability),
            None,
        ) {
            info!("{}: {e}", s.name);
        }
    } else {
        use_ability(&mut world, s.ability, &s.name, s.on_self, selected.0);
    }
}

/// The controlled creature uses an ability, on itself or on the creature selected, as a click on the quickbar does in the
/// game: USE_ABILITY as the player's order, after commands.gda's add behaviour (hard behind anything else, soft behind
/// another ability).
pub fn use_ability(world: &mut ScriptWorld, ability: i32, name: &str, on_self: bool, selected: Option<u32>) {
    // The user is the controlled creature (the selection's first), as the quickbar's click acts for it.
    let hero = paragon_script::controlled(&world.0);
    if world.0.get(hero).is_none() {
        info!("{name}: nobody is controlled");
        return;
    }
    let target = if on_self { Some(hero) } else { selected };
    let Some(target) = target.filter(|t| world.0.get(*t).is_some() && !world.0.creature_dead(*t)) else {
        info!("{name}: nothing selected");
        return;
    };
    info!("use {name} at {}", world.0.get(target).map_or("?", |o| o.tag.as_str()));
    // The player's order (Orders::UseAbility 0x007F6690 to QueuePlayerCommand 0x0073D060, which marks it the player's:
    // FLAG_PLAYER) goes to the back of the queue after the add behaviour's clear (QueueCommand 0x0073CD10 with the
    // override -1: commands.gda's row 25, AddBehavior 2, AddBehaviorSelf 1), which takes off the Wait the party's AI
    // gives an idle controlled creature (AI_SetPartyAllowedToAttack); the AI holds off while the queue is not empty.
    let order = paragon_script::CommandData {
        kind: paragon_script::USE_ABILITY,
        ints: vec![ability],
        floats: vec![-1.0],
        objects: vec![target],
        strings: vec![String::new()],
        ..paragon_script::CommandData::default()
    };
    paragon_script::queue_player_command(&mut world.0, hero, order);
}

#[allow(clippy::type_complexity)]
fn update(
    world: Res<ScriptWorld>,
    install: Res<crate::level::Install>,
    talks: Option<Res<crate::dialogue::Talks>>,
    selected: Res<Selected>,
    casts: Query<(&ScriptObject, &crate::scripting::Casting)>,
    mut highest: Local<HashMap<(u32, i32), f32>>,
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
    // A bar's fill: the current value over the highest seen (a stand-in for the total).
    let mut fill = |id: u32, o: &paragon_script::Object, property: i32| -> (f32, f32) {
        let now = value(o, property, 3).unwrap_or(0.0);
        let top = highest.entry((id, property)).or_insert(now);
        *top = top.max(now);
        (now, if *top > 0.0 { now / *top } else { 0.0 })
    };
    let (health, health_fill) = fill(hero_id, hero, 7);
    let (mana, mana_fill) = fill(hero_id, hero, 8);
    let name = hero.strings.get("name").cloned().unwrap_or_else(|| "Hero".into());
    let target = selected.0.and_then(|t| w.get(t).map(|o| (t, o)));
    let target_fill = target.map(|(t, o)| fill(t, o, 7));
    if let Ok(mut text) = texts.p0().single_mut() {
        let shown = format!("{name}   {health:.0} health   {mana:.0} mana");
        if text.0 != shown {
            text.0 = shown;
        }
    }
    if let Some(talks) = talks
        && let Ok(mut text) = texts.p1().single_mut()
    {
        let conjuring = crate::scripting::conjuring_of(&casts, paragon_script::controlled(w));
        let shown = quickbar(&install.0, &talks, &world, conjuring)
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

/// A ring on the ground under the creature selected.
fn ring(selected: Res<Selected>, creatures: Query<(&ScriptObject, &GlobalTransform)>, mut gizmos: Gizmos) {
    let Some(target) = selected.0 else { return };
    if let Some((_, at)) = creatures.iter().find(|(o, _)| o.0 == target) {
        let iso = Isometry3d::new(
            at.translation() + Vec3::Y * 0.05,
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        );
        gizmos.circle(iso, 0.7, Color::srgb(0.9, 0.2, 0.1));
    }
}

#[cfg(test)]
mod selection_tests {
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
