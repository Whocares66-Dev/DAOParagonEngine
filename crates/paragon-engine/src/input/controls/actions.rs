//! Primary and secondary actions on the clicked or controller-selected object.

use bevy::prelude::*;

/// What the core's action rules ask of the app (`paragon_core::gui::explore_actions::ActionHost`): the install's game
/// data, and which creatures have a conversation (the dialogue marks).
pub struct ClickHost<'a> {
    data: crate::scripting::install_data::InstallData<'a>,
    talkers: std::borrow::Cow<'a, [u32]>,
}

impl<'a> ClickHost<'a> {
    pub fn new(install: &'a paragon_assets::Index, talkers: Vec<u32>) -> Self {
        Self {
            data: crate::scripting::install_data::InstallData::new(install, None),
            talkers: talkers.into(),
        }
    }
}

impl paragon_core::gui::explore_actions::ActionHost for ClickHost<'_> {
    fn data(&self) -> &dyn paragon_core::world::game::Data {
        &self.data
    }

    fn has_conversation(&self, creature: u32) -> bool {
        self.talkers.contains(&creature)
    }
}

/// Dispatch the same core action for a click and a controller selection. Resolve the action kind only
/// when the command runs, since an earlier action can run scripts or remove the target.
pub(crate) fn act_on(world: &mut World, target: u32, secondary: bool) {
    use paragon_core::gui::explore_actions::{perform_primary_action, perform_secondary_action};

    crate::scripting::rules::with_scripts(world, |rules, install, cache, talks| {
        let Some(object) = rules.get(target) else { return };
        info!(
            "{} action on {}",
            if secondary { "secondary" } else { "primary" },
            object.tag
        );
        let host = ClickHost::new(install, paragon_core::conversation::asking::with_conversation(rules));
        crate::scripting::with_world_functions(rules, install, cache, talks, |f| {
            if secondary {
                perform_secondary_action(&mut f.game, &host, target);
            } else {
                perform_primary_action(&mut f.game, &host, target);
            }
        });
    });
}

/// The primary click's kind for a creature (0x0070CAD0, ID 16224): the core's [`paragon_core::primary_kind`], with
/// `has_dialog` the target's conversation.
pub fn creature_kind(
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    target: u32,
    has_dialog: bool,
) -> i32 {
    let talker = [target];
    let host = ClickHost {
        data: crate::scripting::install_data::InstallData::new(install, None),
        talkers: std::borrow::Cow::Borrowed(if has_dialog { &talker } else { &[] }),
    };
    paragon_core::gui::explore_actions::get_primary_action_kind(w, &host, target)
}

#[test]
fn secondary_release_uses_the_pick_its_frame_began_with() {
    use super::{GroundClick, MouseButtons, Pick, UnderCursor};
    use crate::input::{KeyMessage, clicks, target_cycle};
    use crate::scripting::rules;
    use paragon_core::world::{properties::PropertyValue, state::object::ObjectType};

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty-install");
    let install = std::sync::Arc::new(paragon_assets::Index::build(&path, None, None).unwrap());
    for message in [
        KeyMessage::PerformPrimaryActionUnderCursor,
        KeyMessage::PerformSecondaryActionUnderCursor,
    ] {
        let (mut w, hero, area) = super::with_hero();
        w.game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);
        let [a, b] = ["a", "b"].map(|tag| {
            let id = w.add(ObjectType::Creature, tag, tag, area, paragon_core::math::Vec3::ZERO);
            w.creature_mut(id).unwrap().hostility.is_hostile = true;
            id
        });
        for id in [hero, a, b] {
            w.store_property(id, paragon_core::game::combat::HEALTH, PropertyValue::Current, 5.0);
            assert!(!w.creature_dead(id));
        }
        let mut app = App::new();
        rules::rules_into(app.world_mut(), w);
        app.insert_resource(crate::world::level::Install(install.clone()))
            .init_resource::<crate::scripting::ScriptCache>()
            .init_resource::<crate::audio::gamesound::InterfaceSounds>()
            .init_resource::<crate::ui::hud::GuiTaken>()
            .init_resource::<crate::ui::hud::PointerOverGui>()
            .init_resource::<GroundClick>()
            .insert_resource(MouseButtons {
                act: MouseButton::Right,
                select: MouseButton::Left,
            })
            .insert_resource(UnderCursor::Object(a))
            .add_message::<KeyMessage>()
            .configure_sets(PreUpdate, Pick.after(clicks::ClickMessages))
            .add_systems(PreUpdate, clicks::handle.in_set(clicks::ClickMessages))
            .add_systems(
                PreUpdate,
                (move |mut under: ResMut<UnderCursor>| *under = UnderCursor::Object(b)).in_set(Pick),
            )
            .add_systems(Update, target_cycle::perform_actions);
        // Both releases respect a GUI-owned press and the current mode, even with a live pick.
        for (mode, taken) in [
            (paragon_core::gui::GameMode::Explore, true),
            (paragon_core::gui::GameMode::Gui, false),
        ] {
            rules::rules_mut(app.world_mut())
                .game_mode_controller_mut()
                .set_mode_for_test(mode);
            app.world_mut().resource_mut::<crate::ui::hud::GuiTaken>().1[1] = taken;
            app.world_mut().write_message(message);
            app.update();
            assert_eq!(
                rules::rules(app.world()).creature(hero).unwrap().combat.attack_target(),
                None
            );
        }
        rules::rules_mut(app.world_mut())
            .game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);
        app.insert_resource(UnderCursor::Object(a));
        app.world_mut().write_message(message);
        app.update();
        let w = rules::rules(app.world());
        assert_eq!(w.creature(hero).unwrap().combat.attack_target(), Some(a), "{message:?}");
        assert!(
            w.orders(hero)
                .unwrap()
                .commands
                .iter()
                .any(|c| c.kind == paragon_core::game::commands::ATTACK && c.objects == [a])
        );
    }
}
