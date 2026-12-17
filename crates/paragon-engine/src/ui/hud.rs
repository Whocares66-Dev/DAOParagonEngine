//! The interface's first pieces (issue #19), in Bevy UI on the interface's camera: the hero's health and mana or
//! stamina bars, the controlled creature's quickbar and the selected or attacked target with its health.
//! The engine draws selection rings as effects (render/vfx/rings.rs `selection_rings`, 0x006AAC50).
//!
//! 1 to 0 use the quickbar's slots 1 to 10 as a click on the quickbar does in the game (`PerformAbilityMessage`,
//! aim.rs: on its user, the caster's attack target, or aimed). Not the game's look (its Scaleform movies, #19), nor yet
//! its icons, tooltips, cooldowns shown or the party's portraits.
//!
//! A bar's fill is the property's current value over its total, as the game's movies read `Attributes.<id>.Current` and
//! `.Total` (gui.rs's member view; the total is worked out on every read, CreatureProperties::GetTotal 0x006435C0,
//! properties.rs), so a health or mana maximum that grows with a level or an item shows at once.

use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::game::party::selection::controlled;
use paragon_core::gui::{Interface, system::bar_value_of};
use paragon_core::world::state::object::Object;
use paragon_data::tables::Tables;
use std::fmt::Write;
use std::sync::Arc;

/// Whether the game's own interface (gui.rs, the `gui` feature) took this frame's click, so it is not the world's too;
/// and, by button (left 0, right 1, middle 2), whether it took that button's last press.
pub use paragon_plugin::gui::GuiTaken;

/// The pointer and the game's interface this frame, for the cursor's pick.
pub use paragon_plugin::gui::PointerOverGui;

/// Present when the game's own HUD movies are played: the placeholder below is not drawn.
#[derive(Resource)]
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

pub(crate) fn register(app: &mut App) {
    app.init_resource::<GuiTaken>()
        .init_resource::<PointerOverGui>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                center_on_party,
                hud_view
                    .pipe(update)
                    .run_if(not(resource_exists::<RealHud>))
                    .in_set(crate::frame::InterfaceUpdateSet),
            ),
        );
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

/// One slot of the quickbar shown: its slot on the bar, the ability and its name.
pub struct QuickSlot {
    pub slot: i32,
    pub ability: i32,
    pub name: String,
}

/// The controlled creature's quickbar: the slots of its current bar (the script world's quick bars, SetQuickslot's and
/// the save's), in slot order. Nobody controlled, or a creature without the party's data: none.
fn quickbar(
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    interface: &Interface,
    caster: u32,
) -> Vec<QuickSlot> {
    let strings = talks.strings();
    quickbar_entries(interface, caster)
        .map(|(slot, ability)| QuickSlot {
            slot,
            ability,
            name: quickbar_name(install, ability, strings.as_deref()),
        })
        .collect()
}

fn quickbar_entries(interface: &Interface, caster: u32) -> impl Iterator<Item = (i32, i32)> + '_ {
    interface.quickbars.get(&caster).into_iter().flat_map(|bar| {
        bar.slots
            .iter()
            .filter(move |((b, _), s)| *b == bar.current && s.ability != 0)
            .map(|(&(_, slot), entry)| (slot, entry.ability))
    })
}

fn quickbar_name(install: &paragon_assets::Index, ability: i32, strings: Option<&paragon_assets::Strings>) -> String {
    install
        .worksheet_cell(1, ability, "NameStrRef")
        .ok()
        .and_then(|c| c.number())
        .and_then(|n| strings?.lookup(n as i32 as u32))
        .unwrap_or_else(|| format!("ability {ability}"))
}

/// `CenterOnMainPartyMemberMessage` (`GameModeExplore` 0x0070C0E0): the explore camera controller's slot 0x20, which
/// `CenterOnObjectUnderCursorMessage` (0x0070C100) and `CenterOnObjectMessage` (0x0070C140, [`center_on_object`]) call
/// as well after their `CCParty::Select(id, 0)`: `SnapToTarget` (0x0076FCE0), the focus on the controlled creature at
/// once. Slot 0x20 is `SnapToTarget`: the controller's vtable is 0x00B1D954 (stored at 0x0076F8CC), and its entry
/// 0x00B1D974 is 0x0076FCE0.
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

/// `CenterOnObjectMessage` (0x0070C140): the object selected alone (`CCParty::Select(id, 0)`), then the camera snapped
/// to the controlled creature (slot 0x20). `CenterOnObjectUnderCursorMessage` (0x0070C100, the select button's double
/// click, input/clicks.rs) is the same with the hovered object's id. The snap is answered for the caller to send.
#[must_use]
pub fn center_on_object(world: &mut paragon_core::world::World, id: u32) -> crate::camera::CameraTarget {
    paragon_core::game::party::selection::select(
        &mut paragon_core::scripting::delivery::functions(world).game,
        id,
        false,
    );
    crate::camera::CameraTarget::Snap
}

/// Invoke the Quickbar movie in input order (0x006E30D0, 0x0060EDF8).
/// An earlier party key or script may have changed the caster, bar, inventory or target.
pub(crate) fn quickbar_key(world: &mut World, key: crate::input::KeyMessage) {
    use crate::input::KeyMessage;
    if world.contains_resource::<RealHud>() {
        #[cfg(feature = "gui")]
        world
            .run_system_cached_with(crate::ui::gui::quickbar_key, key)
            .expect("Quickbar activation");
        return;
    }
    if key == KeyMessage::SwitchWeaponSet {
        // EffectBar.UpdateWeaponSetToggleButton checks both attributes before the press.
        rules::with_game(world, |f| {
            let w = &f.game.world;
            let caster = controlled(w.party_state());
            if w.creature(caster).is_some_and(|c| c.gear.can_change_equipment)
                && let Some(o) = w.get(caster)
                && paragon_core::game::items::can_use::equipment_layout(f.game.tables, &o.tag).can_switch_weapon_sets
            {
                paragon_core::gui::quickbar::handle_message_switch_weapon_set_message(&mut f.game, caster);
            }
        });
        return;
    }
    let KeyMessage::ActivateQuickslot(n) = key else { return };
    let force_self = world
        .resource::<crate::input::Inputs>()
        .is_down(paragon_core::input::tables::NumberedInput::ForceSelfTarget);
    let slot = i32::from(n.saturating_sub(1));
    rules::with_scripts(world, |w, install, cache, talks| {
        let Some(talks) = talks else { return };
        let caster = controlled(w.party_state());
        let Some(bar) = w.interface().quickbars.get(&caster) else {
            return;
        };
        let Some(entry) = bar.slots.get(&(bar.current, slot)).filter(|e| e.ability != 0) else {
            return;
        };
        let (ability, item) = (entry.ability, entry.item(w, caster));
        // The movie disables a depleted slot. Sending a tagless request here would
        // instead let the command pick a different item that grants the same ability.
        if entry.is_item() && item == paragon_core::scripting::value::OBJECT_INVALID {
            return;
        }
        let selected = w.input().explore.selected_target;
        crate::input::aim::perform_ability(
            w,
            install,
            cache,
            Some(talks),
            ability,
            caster,
            item,
            force_self,
            selected,
        );
    });
}

/// Names are rebuilt when the displayed slots, install or talk tables change. The table identity also follows
/// gender changes, which replace the talk tables without changing their resource wrapper.
#[derive(Default)]
struct HudQuickbar {
    install: Option<Arc<paragon_assets::Index>>,
    strings: Option<Arc<paragon_assets::Strings>>,
    slots: Vec<QuickSlot>,
    text: Arc<String>,
}

impl HudQuickbar {
    fn text(
        &mut self,
        interface: &Interface,
        caster: u32,
        install: &Arc<paragon_assets::Index>,
        talks: &crate::conversation::dialogue::talks::Talks,
    ) -> Arc<String> {
        let strings = talks.strings();
        let same_strings = match (&strings, &self.strings) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same_strings
            || !self.install.as_ref().is_some_and(|index| Arc::ptr_eq(index, install))
            || !quickbar_entries(interface, caster).eq(self.slots.iter().map(|s| (s.slot, s.ability)))
        {
            self.slots = quickbar(install, talks, interface, caster);
            let text = Arc::make_mut(&mut self.text);
            text.clear();
            for QuickSlot { slot, name, .. } in self.slots.iter().filter(|s| s.slot < 10) {
                if !text.is_empty() {
                    text.push_str("    ");
                }
                write!(text, "{} {name}", (slot + 1) % 10).unwrap();
            }
            self.install = Some(install.clone());
            self.strings = strings;
        }
        self.text.clone()
    }
}

/// The values that need core's property evaluator, read before the UI writes.
struct HudView {
    hero: Entity,
    quickbar: Option<Arc<String>>,
    target: Option<(Entity, bool)>,
    health: f32,
    mana: f32,
    health_fill: f32,
    mana_fill: f32,
    target_fill: f32,
}

fn hud_view(
    world: &World,
    mut quickbar_cache: Local<HudQuickbar>,
    nodes: Query<(), Or<(With<HudText>, With<QuickbarText>, With<TargetText>, With<Bar>)>>,
) -> Option<HudView> {
    if nodes.is_empty() {
        return None;
    }
    let install = world.get_resource::<crate::world::level::Install>()?;
    let w = rules::rules(world);
    let hero = w.entity_of(w.hero())?;
    let hero_props = w.properties(w.hero());
    let (health, health_fill) = bar_value_of(hero_props, paragon_core::game::combat::HEALTH);
    let (mana, mana_fill) = bar_value_of(hero_props, paragon_core::game::combat::MANA_STAMINA);
    let caster = controlled(w.party_state());
    // SelectTarget (0x0070D030) owns the explicit target. A hostile click (0x00712DE0) sets
    // the party members' attack targets instead. Resolve both live without changing targeting.
    let target = w
        .input()
        .explore
        .selected_target
        .filter(|&id| w.object(id).is_some())
        .or_else(|| paragon_core::gui::explore_target_marker::attack_target(w, caster));
    let quickbar = world
        .get_resource::<crate::conversation::dialogue::talks::Talks>()
        .map(|talks| quickbar_cache.text(w.interface(), caster, &install.0, talks));
    Some(HudView {
        hero,
        quickbar,
        target: target.and_then(|id| w.entity_of(id).map(|entity| (entity, w.creature_dead(id)))),
        health,
        mana,
        health_fill,
        mana_fill,
        target_fill: target.map_or(0.0, |id| {
            bar_value_of(w.properties(id), paragon_core::game::combat::HEALTH).1
        }),
    })
}

/// Reuse the text buffers and write components only when their displayed value changes.
fn update(
    In(view): In<Option<HudView>>,
    objects: Query<&Object>,
    mut shown: Local<[String; 2]>,
    mut texts: ParamSet<(
        Query<&mut Text, With<HudText>>,
        Query<&mut Text, With<QuickbarText>>,
        Query<&mut Text, With<TargetText>>,
    )>,
    mut bars: Query<(&Bar, &mut Node)>,
) {
    let Some(view) = view else { return };
    if let Ok(mut text) = texts.p0().single_mut() {
        shown[0].clear();
        let name = objects
            .get(view.hero)
            .ok()
            .and_then(|o| o.name.text.as_deref())
            .unwrap_or("Hero");
        write!(shown[0], "{name}   {:.0} health   {:.0} mana", view.health, view.mana).unwrap();
        if text.0 != shown[0] {
            text.0.clone_from(&shown[0]);
        }
    }
    if let Some(shown) = &view.quickbar
        && let Ok(mut text) = texts.p1().single_mut()
        && text.0 != **shown
    {
        text.0.clone_from(shown);
    }
    if let Ok(mut text) = texts.p2().single_mut() {
        shown[1].clear();
        if let Some((entity, dead)) = view.target
            && let Ok(object) = objects.get(entity)
        {
            shown[1].push_str(&object.tag);
            if dead {
                shown[1].push_str(" (dead)");
            }
        }
        if text.0 != shown[1] {
            text.0.clone_from(&shown[1]);
        }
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

    #[test]
    fn hud_reads_live_selection_and_the_controlled_creatures_attack_target() {
        use paragon_core::game::combat::HEALTH;
        use paragon_core::world::properties::PropertyValue;
        use paragon_core::world::state::object::ObjectType;

        let mut app = App::new();
        let w = paragon_core::world::World::install(app.world_mut());
        let hero = w.hero();
        paragon_core::game::party::selection::set_selection(w, hero, false);
        let area = w.place(hero).unwrap().area;
        let foe = w.add(ObjectType::Creature, "foe", "", area, paragon_core::math::Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "other", "", area, paragon_core::math::Vec3::ZERO);
        for id in [hero, foe, other] {
            w.store_property(id, HEALTH, PropertyValue::Current, 5.0);
        }
        w.creature_mut(hero).unwrap().combat.set_attack_target(Some(foe));
        let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
        let index = paragon_assets::Index::build(&empty, None, None).unwrap();
        app.insert_resource(crate::world::level::Install(Arc::new(index)))
            .add_systems(Update, hud_view.pipe(update));
        let text = app.world_mut().spawn((TargetText, Text::new(""))).id();
        let displayed = |app: &mut App| {
            app.update();
            app.world().get::<Text>(text).unwrap().0.clone()
        };
        assert_eq!(displayed(&mut app), "foe");
        assert_eq!(rules::rules(app.world()).input().explore.selected_target, None);
        rules::rules_mut(app.world_mut()).input_mut().explore.selected_target = Some(other);
        assert_eq!(displayed(&mut app), "other");
        rules::rules_mut(app.world_mut()).destroy(other);
        assert_eq!(displayed(&mut app), "foe");
        rules::rules_mut(app.world_mut()).destroy(foe);
        assert_eq!(displayed(&mut app), "");
    }
}

#[cfg(test)]
fn quickslot_app() -> Option<(App, u32, Vec<i32>)> {
    use crate::input::KeyMessage;
    use paragon_core::gui::explore_targeting::{Order, PerformAbility, handle_message_perform_ability_message};
    let install = crate::test_support::install()?;
    let mut app = App::new();
    let mut w = paragon_core::world::World::default();
    let hero = w.hero();
    paragon_core::game::party::selection::set_selection(&mut w, hero, false);
    w.game_mode_controller_mut()
        .set_mode_for_test(paragon_core::gui::GameMode::Explore);
    w.interface_mut().target_required = false;
    rules::rules_into(app.world_mut(), w);
    app.insert_resource(crate::world::level::Install(install))
        .init_resource::<crate::scripting::ScriptCache>()
        .init_resource::<crate::conversation::dialogue::talks::Talks>()
        .init_resource::<crate::input::Inputs>()
        .add_message::<KeyMessage>()
        .add_systems(PreUpdate, crate::input::clicks::handle);
    let abilities = rules::with_game(app.world_mut(), |f| {
        let tables = f.game.tables;
        paragon_core::tables::abi_base::ordered_ids(tables)
            .filter(|&id| {
                matches!(
                    handle_message_perform_ability_message(&mut f.game, id, hero, u32::MAX, false, None),
                    PerformAbility::Allowed {
                        order: Order::Begin,
                        ..
                    }
                )
            })
            .take(2)
            .collect::<Vec<_>>()
    })
    .unwrap();
    assert_eq!(abilities.len(), 2);
    Some((app, hero, abilities))
}

#[test]
fn native_hud_swaps_weapon_sets_on_the_bound_key_unless_equipment_is_locked() {
    use crate::input::KeyMessage;
    use paragon_core::input::bindings::{ActionKeys, Event, Mapper};
    use paragon_core::input::modes::{InputModes, Slot};
    use paragon_core::input::tables::{Action, Group, Trigger};

    let Some((mut app, hero, _)) = quickslot_app() else {
        return;
    };
    let keys = ActionKeys::load(Vec::new(), None);
    let mut modes = InputModes::default();
    modes.activate(Slot::GameMode, Group::GameModeExplore);
    let press = Event {
        word: keys.get(Action::SwapWeaponSets, 0),
        trigger: Trigger::Press,
    };
    let swap = Mapper::build(&keys)
        .collect_messages(press, &modes)
        .find_map(KeyMessage::from_text)
        .unwrap();
    assert_eq!(swap, KeyMessage::SwitchWeaponSet);
    for (allowed, expected) in [(false, 0), (true, 1), (false, 1)] {
        rules::rules_mut(app.world_mut())
            .creature_mut(hero)
            .unwrap()
            .gear
            .can_change_equipment = allowed;
        app.world_mut().write_message(swap);
        app.update();
        assert_eq!(
            rules::rules(app.world()).creature(hero).unwrap().gear.active_weapon_set,
            expected
        );
    }
    // Dog's equipmentlayout row disables weapon sets even with equipment changes unlocked.
    let w = rules::rules_mut(app.world_mut());
    w.retag(hero, "gen00fl_dog");
    w.creature_mut(hero).unwrap().gear.can_change_equipment = true;
    app.world_mut().write_message(swap);
    app.update();
    assert_eq!(
        rules::rules(app.world()).creature(hero).unwrap().gear.active_weapon_set,
        1
    );
}

#[test]
fn quickslot_burst_skips_empty_slots_and_activates_the_third_in_frame() {
    use crate::input::KeyMessage;
    use paragon_core::gui::quickbar::QuickSlot as Entry;
    let Some((mut app, hero, abilities)) = quickslot_app() else {
        return;
    };
    let bar = rules::rules_mut(app.world_mut())
        .interface_mut()
        .quickbars
        .entry(hero)
        .or_default();
    bar.slots.clear();
    bar.slots.insert((bar.current, 2), Entry::ability(abilities[0]));
    bar.slots.insert((bar.current, 3), Entry::ability(abilities[1]));
    for (slots, generation) in [(&[3][..], 1), (&[1, 2, 3], 2), (&[4, 3], 4)] {
        rules::rules_mut(app.world_mut()).input_mut().aim.end();
        for &slot in slots {
            app.world_mut().write_message(KeyMessage::ActivateQuickslot(slot));
        }
        for _ in 0..3 {
            app.update();
            let aim = rules::rules(app.world())
                .input()
                .aim
                .aim()
                .expect("aim in dispatch frame");
            assert_eq!((aim.ability, aim.generation), (abilities[0], generation));
        }
    }
    // With the movie present only its callback may use the slot.
    app.insert_resource(RealHud);
    rules::rules_mut(app.world_mut()).input_mut().aim.end();
    app.world_mut().write_message(KeyMessage::ActivateQuickslot(3));
    app.update();
    assert!(rules::rules(app.world()).input().aim.aim().is_none());
}

/// InputMapper::Dispatch (0x0087D690) invokes the Quickbar movie (0x0060ED40) in message order.
/// The slot reads SelectedChar.ID, AbilityTemplate.ID and SourceItem.ID when pressed.
#[test]
fn quickslot_uses_the_character_selected_at_the_press_in_either_key_order() {
    use crate::input::KeyMessage;
    use paragon_core::game::{
        combat::HEALTH,
        items::{ItemData, ItemTemplate},
        party::{membership, selection},
    };
    use paragon_core::gui::{explore_targeting::check_targeting, quickbar::QuickSlot};
    use paragon_core::math::Vec3 as Position;
    use paragon_core::scripting::value::OBJECT_INVALID;
    use paragon_core::world::{properties::PropertyValue, state::object::ObjectType};

    let Some((mut app, hero, abilities)) = quickslot_app() else {
        return;
    };
    let w = rules::rules_mut(app.world_mut());
    let area = w.place(hero).unwrap().area;
    let member = w.add(ObjectType::Creature, "member", "", area, Position::ZERO);
    for id in [hero, member] {
        w.store_property(id, HEALTH, PropertyValue::Current, 5.0);
    }
    membership::set_follower_state(w, member, membership::ACTIVE);
    let [first, second] =
        [(hero, abilities[0], "first"), (member, abilities[1], "second")].map(|(caster, ability, tag)| {
            let item = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Position::ZERO);
            let pack = w.pack_of(caster);
            let mut data = ItemData::of(&ItemTemplate {
                stack: 1,
                ..Default::default()
            });
            data.owner = pack;
            data.ability = ability;
            w.insert_part(item, data);
            w.holdings_mut(pack).unwrap().inventory.push(item);
            let bar = w.interface_mut().quickbars.entry(caster).or_default();
            bar.slots.insert(
                (bar.current, 0),
                QuickSlot {
                    tag: tag.into(),
                    template: tag.into(),
                    ..QuickSlot::ability(ability)
                },
            );
            (caster, ability, item)
        });

    let activate = KeyMessage::ActivateQuickslot(1);
    let select = KeyMessage::SelectPartyMember {
        index: 1,
        inclusive: false,
    };
    for (messages, expected) in [([select, activate], second), ([activate, select], first)] {
        let w = rules::rules_mut(app.world_mut());
        w.input_mut().aim.end();
        selection::set_selection(w, hero, false);
        for message in messages {
            app.world_mut().write_message(message);
        }
        app.update();
        let w = rules::rules(app.world());
        assert_eq!(controlled(w.party_state()), member);
        let aim = w.input().aim.aim().expect("aim in dispatch frame");
        assert_eq!((aim.caster, aim.ability, aim.item), expected, "{messages:?}");
        // CheckTargeting (0x00711E80) drops an aim when its caster has lost control.
        rules::with_game(app.world_mut(), |f| check_targeting(&mut f.game)).unwrap();
        assert_eq!(
            rules::rules(app.world()).input().aim.aim().is_some(),
            expected.0 == member
        );
    }
}

#[cfg(test)]
mod spent_slots {
    use super::*;
    use paragon_core::game::combat::HEALTH;
    use paragon_core::game::commands::USE_ABILITY;
    use paragon_core::game::items::{ItemData, ItemTemplate};
    use paragon_core::game::party::item_abilities::ItemInstance;
    use paragon_core::gui::quickbar::{SavedQuickslot, load_quickbars, quickslot_usable, rebuild_movie_quick_slots};
    use paragon_core::scripting::value::OBJECT_INVALID;
    use paragon_core::world::properties::PropertyValue;
    use paragon_core::world::state::object::ObjectType;

    /// The shipped Quickbar's UseAbility simulates a button press. The spent tome's button
    /// is disabled even when a different tome with the same ability can be used.
    #[test]
    fn a_spent_tome_key_does_not_use_the_other_tome_after_load() {
        const TOME: i32 = 200260;
        const SPENT: &str = "gen_im_qck_book_attribute";
        const LIVE: &str = "gen_im_qck_book_attribute2";
        let Some((mut app, hero, _)) = quickslot_app() else {
            return;
        };
        let w = rules::rules_mut(app.world_mut());
        w.store_property(hero, HEALTH, PropertyValue::Current, 5.0);
        let slots = [SPENT, LIVE].map(|tag| SavedQuickslot {
            ability: TOME,
            item_tag: tag.into(),
            template: tag.into(),
            ..default()
        });
        load_quickbars(w, hero, &slots, 0, false, 0);

        // The pack loads before the movie rebuilds spent instances, so a tagless
        // lookup would find the live tome first.
        let pack = w.pack_of(hero);
        let item = w.add(ObjectType::Item, LIVE, LIVE, OBJECT_INVALID, default());
        let mut data = ItemData::of(&ItemTemplate {
            base_item: 39,
            stack: 1,
            ..default()
        });
        data.owner = pack;
        data.ability = TOME;
        w.insert_part(item, data);
        w.holdings_mut(pack).unwrap().inventory.push(item);
        w.party_state_mut().item_abilities.insert(
            hero,
            vec![ItemInstance {
                ability: TOME,
                tag: LIVE.into(),
                item,
            }],
        );
        rules::with_game(app.world_mut(), |f| {
            rebuild_movie_quick_slots(&mut f.game, hero);
            assert_eq!(quickslot_usable(&mut f.game, hero, 0), Err(Some(244342)));
            assert_eq!(quickslot_usable(&mut f.game, hero, 1), Ok(()));
        })
        .unwrap();

        quickbar_key(app.world_mut(), crate::input::KeyMessage::ActivateQuickslot(1));
        assert!(rules::rules(app.world()).orders(hero).unwrap().commands.is_empty());
        quickbar_key(app.world_mut(), crate::input::KeyMessage::ActivateQuickslot(2));
        let order = rules::rules(app.world()).orders(hero).unwrap().commands.back().unwrap();
        assert_eq!((order.kind, order.int(0), order.object(1)), (USE_ABILITY, TOME, item));
    }
}
