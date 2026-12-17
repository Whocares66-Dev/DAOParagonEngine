//! A cut's bind of an object (`CutscenePlayer::BindObject` 0x007CF390): through its conversation's records when it has
//! one (`BindParticipant` 0x007F1E90), and what the binding does to the object (`Conversation::BindLookAt` 0x007F2460).

use super::*;
use crate::ai::movement::Motion;
use crate::ai::movement::movement_controller::MovementController;
use crate::conversation::ambient::BarkClear;
use crate::conversation::participants::{bind_effects, bind_object, let_go, release_effects};
use crate::game::commands::CommandData;
use crate::rendering::model_lod_level::NO_MODEL_LEVEL;

fn command(is_static: bool) -> CommandData {
    CommandData {
        is_static,
        ..CommandData::default()
    }
}

/// An object of `kind`, deactivated in the cutscene mode (hidden at once, out of the scene's list), the world then back
/// in explore, where `SetActive(1)` alone leaves the showing to the band pass.
fn hidden(kind: ObjectType) -> (World, u32) {
    let (mut w, o) = world_with(kind, "o", Vec3::ZERO);
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Cutscene);
    w.set_active(o, false);
    assert!(!w.model_state(o).unwrap().scene.shown(), "fixture: hidden");
    w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
    (w, o)
}

/// A creature with one command queued, not static.
fn queued_creature(w: &mut World, tag: &str) -> u32 {
    let c = w.add(ObjectType::Creature, tag, tag, w.module(), Vec3::ZERO);
    w.orders_mut(c).unwrap().commands.push_back(command(false));
    c
}

/// When a cut binds an object, the conversation shall immediately make it active and shown, its model in the scene's
/// list, whatever its class. [BindLookAt 0x007F2460: SetActive slot 0x140 at 0x007F24B7, SetVisible slot 0x13C at
/// 0x007F24C5]
#[test]
fn a_bound_object_is_made_active_and_shown() {
    let (mut alone, c) = hidden(ObjectType::Creature);
    alone.set_active(c, true);
    assert!(
        !alone.model_state(c).unwrap().scene.shown(),
        "fixture: SetActive alone shows nothing"
    );
    for (case, kind) in [
        ("a creature", ObjectType::Creature),
        ("a placeable", ObjectType::Placeable),
        ("an item", ObjectType::Item),
    ] {
        let (mut w, o) = hidden(kind);
        bind_effects(&mut w, &mut Watch::default(), o);
        let active = w.activity(o).unwrap().active;
        let o = w.model_state(o).unwrap();
        assert!(active && o.scene.shown() && o.scene.listed(), "{case}");
    }
}

/// When a cut binds an object, the conversation shall immediately keep the level its model is drawn at in the world, -1
/// for an object with no model. [BindLookAt 0x007F2460: SaveLodState 0x006952A0 at 0x007F24C9; GetModelLodLevel
/// 0x00695DE0]
#[test]
fn a_bind_keeps_the_model_level_the_world_draws() {
    let (mut w, drawn) = world_with(ObjectType::Creature, "c", Vec3::ZERO);
    let bare = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
    w.insert_model_level(drawn, 2);
    for (case, o, level) in [("drawn at level 2", drawn, 2), ("no model", bare, NO_MODEL_LEVEL)] {
        bind_effects(&mut w, &mut Watch::default(), o);
        assert_eq!(w.model_state(o).unwrap().saved_model_level, level, "{case}");
    }
}

/// When a cut binds a creature, the conversation shall immediately deliver event 86 to the module from the creature,
/// its object 0, before its commands are cleared; any other object's bind tells nothing. [BindLookAt 0x007F2460: the
/// creature cast at 0x007F24D5, JZ at 0x007F24EA; 0x007F254D, SetObject at 0x007F2568, DeliverNow at 0x007F25A7]
#[test]
fn a_bound_creature_is_told_to_the_module_before_its_commands_go() {
    for (case, kind, told) in [
        ("a creature", ObjectType::Creature, true),
        ("a placeable", ObjectType::Placeable, false),
        ("an item", ObjectType::Item, false),
    ] {
        let (mut w, o) = world_with(kind, "o", Vec3::ZERO);
        w.orders_mut(o).unwrap().commands.push_back(command(false));
        let mut watch = Watch::default();
        bind_effects(&mut w, &mut watch, o);
        let module = w.module();
        let heard: Vec<_> = watch
            .enters_dialogue()
            .iter()
            .map(|t| {
                (
                    t.to,
                    t.event.creator,
                    t.event.target,
                    t.event.data.objects().to_vec(),
                    t.commands,
                )
            })
            .collect();
        let want = if told {
            vec![(module, o, module, vec![o], 1)]
        } else {
            Vec::new()
        };
        assert_eq!(heard, want, "{case}: the handler sees the command still queued");
    }
}

/// The production defaults must run the module and its add-ins inside the bind and share stored flags with scripts.
#[test]
fn scene_binding_and_plot_actions_use_the_world_rules() {
    use crate::world::plots::plot::{PlotData, PlotFlagData};

    struct Rules;

    impl Scripts for Rules {
        fn run(&mut self, _: &mut World, _: &str, _: u32) -> Result<Option<i32>, String> {
            unreachable!()
        }

        fn release_look_at(&mut self, _: &mut World, _: u32) -> Option<ReleaseShown> {
            unreachable!()
        }
    }

    impl crate::scripting::events::Scripts for Rules {
        fn load(&mut self, name: &str) -> Option<Arc<crate::scripting::machine::Script>> {
            use crate::scripting::machine::{Op, Script};
            Some(Arc::new(Script::assemble(name, vec![Op::Retn])))
        }
    }

    let (mut world, owner) = world_with(ObjectType::Creature, "guard", Vec3::ZERO);
    let module = world.module();
    world.script_state_mut(module).unwrap().script = "campaign".into();
    world.module_lists_mut().add_in_scripts = vec!["addin".into()];
    crate::test_support::install_scripts(&mut world, Rules, None);
    bind_effects(&mut world, &mut Rules, owner);
    let done = world.take_delivered_now();
    let ran: Vec<_> = done
        .ran
        .iter()
        .map(|(name, receiver, kind, result)| {
            assert!(result.is_ok());
            (name.as_str(), *receiver, *kind)
        })
        .collect();
    assert_eq!(ran, [("campaign", module, 86), ("addin", module, 86)]);

    crate::test_support::enter_plots(
        &mut world,
        [PlotData {
            guid: "GUARD".into(),
            resref: "guard".into(),
            flags: vec![PlotFlagData {
                id: 1,
                journal: u32::MAX,
                ..Default::default()
            }],
            ..Default::default()
        }],
    );
    Rules.set_plot_flag(&mut world, "GUARD", 1, true, owner);
    assert!(world.plots().manager.stored_flag("GUARD", 1));
    assert!(Rules.plot_flag(&mut world, "guard", 1, owner));
}

/// When a cut binds a creature or a placeable, the conversation shall immediately clear its commands but the static
/// ones; an object of another class keeps every command. [BindLookAt 0x007F2460: ClearAllCommands(1, 0) 0x0073C930 at
/// 0x007F25F9 and 0x007F26C2; the placeable cast, JZ at 0x007F26A1]
#[test]
fn a_bind_clears_every_command_but_the_static_ones() {
    // (case, the class, the static command under way kept, the queued ones left as static flags)
    let cases = [
        ("a creature", ObjectType::Creature, true, vec![true]),
        ("a placeable", ObjectType::Placeable, true, vec![true]),
        ("an item", ObjectType::Item, true, vec![false, true]),
    ];
    for (case, kind, current_kept, left) in cases {
        let (mut w, o) = world_with(kind, "o", Vec3::ZERO);
        let held = w.orders_mut(o).unwrap();
        held.current = Some(command(true));
        held.commands.extend([command(false), command(true)]);
        bind_effects(&mut w, &mut Watch::default(), o);
        let o = w.orders(o).unwrap();
        assert_eq!(o.current.as_ref().is_some_and(|c| c.is_static), current_kept, "{case}");
        assert_eq!(
            o.commands.iter().map(|c| c.is_static).collect::<Vec<_>>(),
            left,
            "{case}"
        );
    }
}

/// After a cut binds a creature, until its release, the creature's movement controller shall answer IsMoving 0,
/// whatever its motion; a placeable bound has no controller to turn off. [BindLookAt 0x007F2460: +0xAA5 = 0 at
/// 0x007F25BD; ReleaseLookAt 0x007F2800: +0xAA5 = 1 at 0x007F2A9D; IsMoving 0x00A630E0]
#[test]
fn a_bound_creature_is_moving_no_more_until_its_release() {
    let (mut w, c) = world_with(ObjectType::Creature, "c", Vec3::ZERO);
    let chest = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    let mut walker = MovementController::<()>::default();
    walker.set_state(Motion::Moving);
    assert!(walker.is_moving(w.movement_enabled(c), true), "fixture: moving");
    let mut list = Participants::default();
    assert!(list.bind_participant(c));
    bind_effects(&mut w, &mut Watch::default(), c);
    bind_effects(&mut w, &mut Watch::default(), chest);
    assert!(!walker.is_moving(w.movement_enabled(c), true), "bound");
    assert!(w.movement_enabled(chest), "a placeable");
    release_effects(&mut w, &mut Watch::default(), &list.release_all(false));
    assert!(walker.is_moving(w.movement_enabled(c), true), "released");
}

/// Release can recreate the physics controller before the next walking update. The snap must see the
/// hard stop from BindLookAt even if the creature was still turning on its last update.
#[test]
fn a_bind_stops_the_motion_used_by_the_release_snap() {
    let (mut w, c) = world_with(ObjectType::Creature, "c", Vec3::ZERO);
    w.set_moving(c, true);
    w.insert_move_direction(c, crate::math::Vec2::X);
    let mut list = Participants::default();
    assert!(list.bind_participant(c));
    bind_effects(&mut w, &mut Watch::default(), c);
    assert!(!w.moving(c));
    assert_eq!(w.move_direction(c), None);
    release_effects(&mut w, &mut Watch::default(), &list.release_all(false));
    assert!(w.movement_enabled(c));
    assert!(!w.moving(c));
}

/// When a cut first binds a creature through its conversation, the conversation shall immediately end the creature's
/// barks, before the module hears event 86; a bind without a conversation ends none. [BindParticipant 0x007F1E90:
/// Clear(id, 0, 0) at 0x007F1EBA, BindLookAt at 0x007F1EC0; BindObject 0x007CF390: 0x007CF399, 0x007CF3B8]
#[test]
fn a_first_bind_through_the_conversation_ends_the_creatures_barks_first() {
    // (case, through a conversation, the bark clears pending as event 86 is heard)
    for (case, through, clears) in [("through a conversation", true, 1), ("without one", false, 0)] {
        let mut w = World::default();
        let c = queued_creature(&mut w, "c");
        let mut list = Participants::default();
        let mut watch = Watch::default();
        bind_object(&mut w, &mut watch, through.then_some(&mut list), c);
        let want: Vec<BarkClear> = if through {
            vec![BarkClear::of(c, false)]
        } else {
            Vec::new()
        };
        assert_eq!(w.bark_clears().0, want, "{case}");
        assert_eq!(
            watch.enters_dialogue()[0].bark_clears,
            clears,
            "{case}: ended before the event"
        );
    }
}

/// When a cut binds a creature, the cut shall immediately bind it (event 86, its commands cleared, its barks ended
/// through a conversation) unless the cut's conversation lists it bound already. [BindObject 0x007CF390:
/// 0x007CF397..0x007CF3B8; BindParticipant 0x007F1E90: 0x007F1EA8, 0x007F1EAC]
#[test]
fn a_creature_is_bound_unless_its_conversation_holds_it_bound() {
    // (case, through a conversation, what happens between the two binds, whether the second binds)
    type Between = fn(&mut World, &mut Participants, u32);
    let cases: [(&str, bool, Between, bool); 5] = [
        ("bound again", true, |_, _, _| {}, false),
        ("marked by the last cut", true, |_, l, c| l.mark(c), false),
        ("deactivated since", true, |w, _, c| w.set_active(c, false), false),
        ("released since", true, |_, l, _| drop(l.release_all(false)), true),
        ("without a conversation", false, |_, _, _| {}, true),
    ];
    for (case, through, between, binds) in cases {
        let mut w = World::default();
        let c = queued_creature(&mut w, "c");
        let mut list = Participants::default();
        let mut watch = Watch::default();
        bind_object(&mut w, &mut watch, through.then_some(&mut list), c);
        between(&mut w, &mut list, c);
        let active = w.activity(c).unwrap().active;
        w.orders_mut(c).unwrap().commands.push_back(command(false));
        w.bark_clears_mut().0.clear();
        bind_object(&mut w, &mut watch, through.then_some(&mut list), c);
        assert_eq!(
            watch.enters_dialogue().len(),
            if binds { 2 } else { 1 },
            "{case}: event 86"
        );
        assert_eq!(
            w.take_told::<crate::conversation::participants::BoundForScene>().len(),
            if binds { 2 } else { 1 },
            "{case}: the body's bind told the host"
        );
        assert_eq!(w.orders(c).unwrap().commands.is_empty(), binds, "{case}: the clear");
        assert_eq!(w.bark_clears().0.is_empty(), !(binds && through), "{case}: the barks");
        assert_eq!(w.activity(c).unwrap().active, binds || active, "{case}: made active");
        if through {
            assert_eq!(list.bound_ids(), [c], "{case}: bound");
            assert!(list.remove_marked().1.is_empty(), "{case}: unmarked");
        }
    }
}

/// When a cut without a conversation unbinds an object it bound, the cut shall immediately give the object's update
/// back and drop its worn set, unless the object was held before the bind. [BindObject 0x007CF390: BindLookAt at
/// 0x007CF3B8; UnbindObject 0x007CF3D0: ReleaseLookAt at 0x007CF3F8]
#[test]
fn an_unbind_without_a_conversation_gives_back_only_the_hold_its_bind_made() {
    let mut w = World::default();
    let free = queued_creature(&mut w, "free");
    let listed = queued_creature(&mut w, "listed");
    let mut list = Participants::default();
    list.add_participant(listed, Some(&mut w));
    // (case, the object, through its conversation, whether the bind reports its hold)
    let cases = [
        ("held by nothing", free, false, true),
        ("held again by nothing", free, false, false),
        ("held from its listing", listed, true, false),
    ];
    for (case, o, through, froze) in cases {
        let reported = bind_object(&mut w, &mut Watch::default(), through.then_some(&mut list), o);
        assert_eq!(reported, froze, "{case}");
        assert!(w.is_frozen(o), "{case}: held");
    }
    w.creature_data_mut(free).cut_worn = Some(1);
    let_go(
        &mut w,
        &Released {
            id: free,
            froze: true,
            ambient: -1,
        },
    );
    assert!(!w.is_frozen(free));
    assert_eq!(w.creature_data(free).cut_worn, None);
    let_go(
        &mut w,
        &Released {
            id: listed,
            froze: false,
            ambient: -1,
        },
    );
    assert!(w.is_frozen(listed), "a participant stays held while listed");
}
