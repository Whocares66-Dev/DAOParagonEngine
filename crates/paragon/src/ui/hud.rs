//! The interface's first pieces (issue #19), in Bevy UI on the interface's camera: the hero's
//! health and mana or stamina bars, the controlled creature's quickbar (its current bar's slots, by
//! NameStrRef), the hostile creature selected (a left click on it, input/clicks.rs) with its health. No ring of its own is drawn under the creature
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

use crate::scripting::rules;
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use paragon_core::gui::system::bar_value;
use paragon_data::tables::Tables;

/// The creature the player has selected, by its object.
#[derive(Resource, Default)]
pub struct Selected(pub Option<u32>);

/// A selection of a creature gone, or left in another area by a transition, is dropped, so nothing (the quickbar's target
/// among them) acts on it, as the engine looks its target up afresh (`GetObjectById(g_selectedTarget)`, 0x00711B50). A load
/// keeps it: the target is written by `GameModeExplore::SelectTarget` 0x0070D030 alone, which nothing on a load calls.
fn drop_stale_selection(rules: rules::Rules, mut selected: ResMut<Selected>) {
    let Some(id) = selected.0 else { return };
    let w = &rules;
    let here = w.place(w.hero()).map(|h| h.area);
    if w.place(id).map(|o| o.area) != here || here.is_none() {
        selected.0 = None;
    }
}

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
            cursor: paragon_core::input::cursor::STANDARD.to_owned(),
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
            .init_resource::<GuiTaken>()
            .init_resource::<PointerOverGui>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    drop_stale_selection.before(quickbar_keys),
                    center_on_party,
                    // The quickslot keys' messages are handled as the input is dispatched (0x00412EB0).
                    quickbar_keys.in_set(crate::frame::InputDispatchSet),
                    hud_view.pipe(update).in_set(crate::frame::InterfaceUpdateSet),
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
    talks: &crate::conversation::dialogue::talks::Talks,
    w: &paragon_core::world::World,
) -> Vec<QuickSlot> {
    let controlled = paragon_core::game::party::selection::controlled(w.party_state());
    let Some(bar) = w.interface().quickbars.get(&controlled) else {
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
            |(&(_, slot), &paragon_core::gui::quickbar::QuickSlot { ability, item, .. })| QuickSlot {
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
/// controlled creature (slot 0x20). `CenterOnObjectUnderCursorMessage` (0x0070C100, the select button's double click,
/// input/clicks.rs) is the same with the hovered object's id. The snap is answered for the caller to send.
#[must_use]
pub fn center_on_object(world: &mut paragon_core::world::World, id: u32) -> crate::camera::CameraTarget {
    paragon_core::game::party::selection::select(
        &mut paragon_core::scripting::delivery::functions(world).game,
        id,
        false,
    );
    crate::camera::CameraTarget::Snap
}

/// `ActivateQuickslot1..10` (1 to 0 by default): the quickbar's abilities used. The key sends `InvokeCallbackMessage
/// Quickbar Quickbar.ActivateQuickslot <n>` (`Input::RegisterActions` 0x006E30D0), whose movie function presses the
/// slot (Quickbar.as `ActivateQuickslot`: the slot's `UseAbility`), which sends `PerformAbilityMessage` as a click on
/// the slot does: aim.rs `perform_ability`. Let through by the explore and combat modes (`RegisterInputMessages`
/// 0x006DC900). Exclusive: the ability's use runs the rules whole.
fn quickbar_keys(
    world: &mut World,
    frame: &mut SystemState<(MessageReader<crate::input::KeyMessage>, Res<crate::input::Inputs>)>,
) {
    if !world.contains_resource::<crate::world::level::Install>() || !rules::has_rules(world) {
        return;
    }
    let Ok((mut messages, inputs)) = frame.get_mut(world) else {
        return;
    };
    let Some(n) = messages.read().find_map(|m| match *m {
        crate::input::KeyMessage::ActivateQuickslot(n) => Some(n),
        _ => None,
    }) else {
        return;
    };
    let force_self = inputs.is_down(paragon_core::input::tables::NumberedInput::ForceSelfTarget);
    // Message n is the bar's slot n - 1 (DAOLib dev/GUI.md's key table).
    let slot = usize::from(n.saturating_sub(1));
    rules::with_scripts(world, |w, install, cache, talks| {
        let Some(talks) = talks else { return };
        // Key n is ActivateQuickslot<n>, the bar's slot n - 1 (DAOLib dev/GUI.md's key table).
        let caster = paragon_core::game::party::selection::controlled(w.party_state());
        let selected = w.input().explore.selected_target;
        let Some(s) = quickbar(install, talks, w).into_iter().find(|s| s.slot == slot as i32) else {
            return;
        };
        crate::input::aim::perform_ability(
            w,
            install,
            cache,
            Some(talks),
            s.ability,
            caster,
            s.item,
            force_self,
            selected,
        );
    });
}

/// What the HUD's texts and bars show, read over the rules by [`hud_view`] for [`update`].
struct HudView {
    hero: String,
    quickbar: Option<String>,
    target: String,
    health_fill: f32,
    mana_fill: f32,
    target_fill: f32,
}

/// The HUD's texts and bars as the rules stand: none where the hero is not there.
fn hud_view(
    world: &World,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    selected: Res<Selected>,
) -> Option<HudView> {
    let w = rules::rules(world);
    let hero_id = w.hero();
    let hero = w.get(hero_id)?;
    // The health and the mana or stamina properties (the bars of the party movie's `Attributes.<id>`, 0x0071E300).
    let (health, health_fill) = bar_value(w, hero_id, paragon_core::game::combat::HEALTH);
    let (mana, mana_fill) = bar_value(w, hero_id, paragon_core::game::combat::MANA_STAMINA);
    let name = hero.name.text.clone().unwrap_or_else(|| "Hero".into());
    let target = selected.0.and_then(|t| w.get(t).map(|o| (t, o)));
    // The target's health, property 7 as above (0x0071E300).
    let target_fill = target.map(|(t, _)| bar_value(w, t, paragon_core::game::combat::HEALTH));
    let quickbar = talks.map(|talks| {
        quickbar(&install.0, &talks, w)
            .iter()
            .filter(|s| s.slot < 10)
            .map(|s| format!("{} {}", (s.slot + 1) % 10, s.name))
            .collect::<Vec<_>>()
            .join("    ")
    });
    let target_text = match target {
        Some((id, o)) if w.creature_dead(id) => format!("{} (dead)", o.tag),
        Some((_, o)) => o.tag.clone(),
        None => String::new(),
    };
    Some(HudView {
        hero: format!("{name}   {health:.0} health   {mana:.0} mana"),
        quickbar,
        target: target_text,
        health_fill,
        mana_fill,
        target_fill: target_fill.map_or(0.0, |(_, f)| f),
    })
}

/// The HUD's texts and bars as [`hud_view`] read them, each written where it changed.
fn update(
    In(view): In<Option<HudView>>,
    mut texts: ParamSet<(
        Query<&mut Text, With<HudText>>,
        Query<&mut Text, With<QuickbarText>>,
        Query<&mut Text, With<TargetText>>,
    )>,
    mut bars: Query<(&Bar, &mut Node)>,
) {
    let Some(view) = view else { return };
    if let Ok(mut text) = texts.p0().single_mut()
        && text.0 != view.hero
    {
        text.0.clone_from(&view.hero);
    }
    if let Some(shown) = &view.quickbar
        && let Ok(mut text) = texts.p1().single_mut()
        && text.0 != *shown
    {
        text.0.clone_from(shown);
    }
    if let Ok(mut text) = texts.p2().single_mut()
        && text.0 != view.target
    {
        text.0.clone_from(&view.target);
    }
    for (kind, mut node) in &mut bars {
        let f = match kind {
            Bar::Health => view.health_fill,
            Bar::Mana => view.mana_fill,
            Bar::Target => view.target_fill,
        };
        let width = Val::Percent((f * 100.0).clamp(0.0, 100.0));
        if node.width != width {
            node.width = width;
        }
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    /// A selection of a creature gone from the world is dropped before anything acts on it.
    #[test]
    fn a_selection_of_a_creature_gone_is_dropped() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.insert_resource(Selected(Some(987_654)))
            .add_systems(Update, drop_stale_selection);
        app.update();
        assert_eq!(app.world().resource::<Selected>().0, None);
    }
}
