use super::hooks::{bind_effect_root, copy_counts};
use super::plan::VisualLook;
use super::*;
use crate::render::vfx::asset::EffectAsset;
use crate::render::vfx::playing::{VisualEffect, node_of};
use crate::scripting::rules;
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use bevy::math::Affine3A;
use bevy::prelude::*;
use paragon_assets::EffectItem;
use paragon_core::game::effects::visuals::VisualOrder;
use paragon_core::rendering::visual_effect::ending::{EffectObjects, Ending};
use std::sync::Arc;

/// When a switch into the dialogue or the cutscene mode is published, the party's members' area slots shall be let
/// go in that frame, a cut following a cut included, and the same update reserve anew for a member still ordered to
/// move; a frame with no switch, or a switch into another mode, shall keep them. [CCParty::RemoveMembersAreaEntries
/// 0x006300B0 at GameModeDialog::Enter 0x0068FECB and GameModeCutscene::Enter 0x00692BFA; UpdatePartyAreaSlot
/// 0x006AE780]
#[test]
fn a_scenes_switch_lets_the_partys_area_slots_go_in_its_frame() {
    use paragon_core::game::commands::{CommandData, FLAG_PLAYER, MOVE_TO_LOCATION};
    use paragon_core::gui::GameMode;
    let mut world = paragon_core::world::World::default();
    let hero = world.hero();
    let mut order = CommandData {
        kind: MOVE_TO_LOCATION,
        vectors: vec![paragon_core::math::Vec3::new(1.0, 2.0, 0.0)],
        ..CommandData::default()
    };
    order.set_flag(FLAG_PLAYER, true);
    world.orders_mut(hero).expect("the hero").commands.push_back(order);
    let mut app = App::new();
    rules::rules_into(app.world_mut(), world);
    app.init_resource::<MoveMarkers>()
        .add_plugins(crate::modes::ModesPlugin)
        .add_systems(Update, update_move_markers);
    let serial = |app: &App| {
        let markers = app.world().resource::<MoveMarkers>();
        markers.held().next().map(|(_, slot)| slot.serial)
    };
    app.update();
    for (case, switch, released) in [
        ("no switch", None, false),
        ("into combat", Some(GameMode::Combat), false),
        ("a conversation", Some(GameMode::Dialog), true),
        ("a cut", Some(GameMode::Cutscene), true),
        ("a cut following a cut", Some(GameMode::Cutscene), true),
    ] {
        let before = serial(&app).expect("the hero's marker");
        if let Some(mode) = switch {
            crate::modes::enter_for_test(app.world_mut(), mode);
        }
        app.update();
        let after = serial(&app).expect("reserved anew");
        assert_eq!(after != before, released, "{case}");
    }
}

#[test]
fn move_slots_follow_entities_and_allocate_in_object_order() {
    use paragon_core::game::commands::{CommandData, FLAG_PLAYER, MOVE_TO_LOCATION};
    use paragon_core::game::party::{membership, selection};
    use paragon_core::math::Vec3 as Position;
    use paragon_core::world::{properties::PropertyValue, state::object::ObjectType};
    let order = |w: &mut paragon_core::world::World, id, position| {
        let mut order = CommandData {
            kind: MOVE_TO_LOCATION,
            vectors: vec![position],
            ..default()
        };
        order.set_flag(FLAG_PLAYER, true);
        w.orders_mut(id).unwrap().commands.push_back(order);
    };
    let mut w = paragon_core::world::World::default();
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let follower = |w: &mut paragon_core::world::World, reuse: Option<u32>| {
        let id = w.add(ObjectType::Creature, "member", "", area, Position::ZERO);
        if let Some(new) = reuse {
            w.rekey(id, new);
        }
        let id = reuse.unwrap_or(id);
        w.store_property(id, paragon_core::game::combat::HEALTH, PropertyValue::Current, 5.0);
        membership::set_follower_state(w, id, membership::ACTIVE);
        order(w, id, Position::ZERO);
        id
    };
    let a = follower(&mut w, None);
    let b = follower(&mut w, None);
    assert!(a < b);
    assert!(selection::set_selection_list(&mut w, &[b, a], true));
    let mut app = App::new();
    rules::rules_into(app.world_mut(), w);
    app.init_resource::<MoveMarkers>()
        .add_message::<StateTransitionEvent<paragon_core::gui::GameMode>>()
        .add_systems(Update, update_move_markers);
    let slots = |app: &App| {
        app.world()
            .resource::<MoveMarkers>()
            .held()
            .map(|(entity, slot)| {
                (
                    app.world()
                        .get::<paragon_core::world::state::object_table::ObjectId>(entity)
                        .unwrap()
                        .0,
                    slot.serial,
                )
            })
            .collect::<Vec<_>>()
    };
    app.update();
    assert_eq!(slots(&app), [(a, 1), (b, 2)]);
    let w = rules::rules_mut(app.world_mut());
    order(w, b, Position::ZERO);
    let new = b + 100;
    w.rekey(a, new);
    app.update();
    assert_eq!(slots(&app), [(b, 2), (new, 1)]);
    let w = rules::rules_mut(app.world_mut());
    w.destroy(new);
    order(w, b, Position::new(0.0, 0.0, 0.01));
    app.update();
    assert_eq!(slots(&app), [(b, 3)]);
    let w = rules::rules_mut(app.world_mut());
    w.destroy(b);
    follower(w, Some(b));
    assert!(selection::set_selection_list(w, &[b], true));
    app.update();
    assert_eq!(slots(&app), [(b, 4)]);
    for replace in [rules::rules_into, rules::unload_module] {
        let mut w = paragon_core::world::World::default();
        order(&mut w, hero, Position::ZERO);
        let last = slots(&app)[0].1;
        replace(app.world_mut(), w);
        app.update();
        assert_eq!(slots(&app), [(hero, last + 1)]);
    }
}

/// What the effects' plan ended in each frame.
#[derive(Resource, Default)]
struct Ended(Vec<Vec<(Entity, Ending)>>);

/// When an object is destroyed in a frame, the effects drawn on its drawing shall be stopped in that frame, a
/// placeable's with their cessation played: one held against the object, and one no game object placed, matched by
/// the drawing it is drawn on, which is found by the destroyed object's id through the frame though the object's
/// entity is gone. An effect drawn on another object's drawing shall be kept. [`RemoveEffectsOfObject` 0x0079EC20,
/// called by `~CCObject` 0x0069A440 with stopGracefully true]
#[test]
fn a_destroyed_owners_effects_are_stopped_in_the_frame_of_the_destroy() {
    use crate::scripting::objects::{despawn_gone, mark_gone, spawn_drawing};
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    app.add_observer(mark_gone)
        .init_resource::<MoveMarkers>()
        .init_resource::<crate::world::level::ShownArea>()
        .init_resource::<Ended>();
    let placeable = |app: &mut App, tag: &str| {
        let w = rules::rules_mut(app.world_mut());
        let area = w.module();
        w.add(
            paragon_core::world::state::object::ObjectType::Placeable,
            tag,
            "",
            area,
            paragon_core::math::Vec3::ZERO,
        )
    };
    let (owner, kept) = (placeable(&mut app, "owner"), placeable(&mut app, "kept"));
    app.world_mut().spawn(LevelRoot);
    let owner_drawing = spawn_drawing(app.world_mut(), owner, ());
    let kept_drawing = spawn_drawing(app.world_mut(), kept, ());
    let mut held = VisualEffect::bare([None, None, None, None], owner_drawing);
    held.objects = EffectObjects::create(owner, false, None);
    let held = app.world_mut().spawn(held).id();
    let placed = app
        .world_mut()
        .spawn(VisualEffect::bare([None, None, None, None], owner_drawing))
        .id();
    app.world_mut()
        .spawn(VisualEffect::bare([None, None, None, None], kept_drawing));
    let destroy_once = move |world: &mut World, mut done: Local<bool>| {
        if !*done {
            *done = true;
            rules::rules_mut(world).destroy(owner);
        }
    };
    let record = |In(plan): In<Option<EffectPlan>>, mut ended: ResMut<Ended>| {
        let mut ends = plan.map_or_else(Vec::new, |plan| plan.ends);
        ends.sort();
        ended.0.push(ends);
    };
    app.add_systems(
        Update,
        (destroy_once, take_effect_orders.pipe(plan_effects).pipe(record)).chain(),
    )
    .add_systems(Last, despawn_gone);
    app.update();
    let mut stopped = vec![(held, Ending::Stop), (placed, Ending::Stop)];
    stopped.sort();
    assert_eq!(app.world().resource::<Ended>().0, [stopped]);
    assert!(
        app.world().get_entity(owner_drawing).is_err(),
        "the drawing gone at the frame's end"
    );
}

/// Fixture: the visual effects row of the effect a placeable holds, and the effect's id.
const PICTURE_ROW: i32 = 77;
const PICTURE_ID: i32 = 1;

/// What the effects' plan ended and started in each frame: the ends by entity, the starts by (object, effect id).
#[derive(Resource, Default)]
struct Planned(Vec<(Vec<(Entity, Ending)>, Vec<(u32, Option<i32>)>)>);

/// An app whose frames plan the effects and record the plan ([`Planned`]) without drawing it: a level, and a
/// placeable in its area holding a lasting visual effect of [`PICTURE_ID`] whose visual is made, drawn by a
/// drawing; the drawing's first frame, which makes the pictures of what its object holds, run and forgotten. The
/// placeable and its drawing.
fn planned_frames() -> (App, u32, Entity) {
    use paragon_core::game::effects::{EffectData, TYPE_VISUAL_EFFECT, Visual};
    use paragon_core::world::state::object::ObjectType;
    let mut world = paragon_core::world::World::default();
    let area = world.add(
        ObjectType::Area,
        "a",
        "a",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let c = world.add(ObjectType::Placeable, "c", "", area, paragon_core::math::Vec3::ZERO);
    let mut held = EffectData {
        id: PICTURE_ID,
        kind: TYPE_VISUAL_EFFECT,
        ..Default::default()
    };
    held.script.set_ints(vec![PICTURE_ROW]);
    held.engine.set_ints(vec![0, 0, PICTURE_ROW]);
    held.visual = Visual::Made;
    *world.effects_mut(c).unwrap() = vec![held].into();
    let mut app = App::new();
    rules::rules_into(app.world_mut(), world);
    app.add_message::<VisualOrder>()
        .init_resource::<MoveMarkers>()
        .init_resource::<crate::world::level::ShownArea>()
        .init_resource::<Planned>();
    app.world_mut().spawn(LevelRoot);
    let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), c, ());
    let record = |In(plan): In<Option<EffectPlan>>, mut planned: ResMut<Planned>| {
        let (mut ends, starts) = match plan {
            Some(plan) => (plan.ends, plan.starts.iter().map(|s| (s.object, s.id)).collect()),
            None => (Vec::new(), Vec::new()),
        };
        ends.sort();
        planned.0.push((ends, starts));
    };
    app.add_systems(Update, take_effect_orders.pipe(plan_effects).pipe(record));
    app.update();
    app.world_mut().resource_mut::<Planned>().0.clear();
    (app, c, drawing)
}

/// A picture of the placeable's effect [`PICTURE_ID`] on its drawing, as [`start_effects`] spawns it.
fn spawn_picture(app: &mut App, c: u32, drawing: Entity) -> Entity {
    let mut picture = VisualEffect::bare([None, None, None, None], drawing);
    picture.key = Some((c, PICTURE_ID));
    picture.objects = EffectObjects::create(c, false, None);
    app.world_mut().spawn(picture).id()
}

#[test]
fn a_missing_marker_is_planned_again_with_an_unchanged_reservation() {
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::game::commands::{CommandData, FLAG_PLAYER, MOVE_TO_LOCATION};

    let (mut app, _, _) = planned_frames();
    let world = rules::rules_mut(app.world_mut());
    let hero = world.hero();
    let area = world.module();
    let mut order = CommandData {
        kind: MOVE_TO_LOCATION,
        vectors: vec![paragon_core::math::Vec3::ZERO],
        ..Default::default()
    };
    order.set_flag(FLAG_PLAYER, true);
    world.orders_mut(hero).unwrap().commands.push_back(order);

    app.add_message::<StateTransitionEvent<paragon_core::gui::GameMode>>();
    app.world_mut().run_system_once(update_move_markers).unwrap();
    let (_, slot) = app.world().resource::<MoveMarkers>().held().next().unwrap();
    app.insert_resource(crate::world::level::ShownArea(Some(area)));
    let key = (area, Some(-(slot.serial as i32)));
    // The planner's recorder doesn't spawn the first picture, so the next frame should try it again.
    app.update();
    app.update();
    for (_, starts) in &app.world().resource::<Planned>().0 {
        assert_eq!(*starts, [key]);
    }
}

/// The rules' orders to the effects' pictures told, in this order, before the next frame.
fn tell(app: &mut App, orders: impl IntoIterator<Item = VisualOrder>) {
    let w = rules::rules_mut(app.world_mut());
    for order in orders {
        w.tell(order);
    }
}

/// The effects to make that [`take_effect_orders`] handed out in each frame, none for a frame it handed out
/// nothing.
#[derive(Resource, Default)]
struct Taken(Vec<Option<Vec<(u32, i32, i32)>>>);

/// When the rules' world is replaced (by a world moved in, or by a module's unload: a load, a new game) while no
/// level is drawn, the orders to the effects' pictures the replaced world told and the host has not yet taken shall
/// be let go with it: the first frame with a level drawn shall take only what the new world told.
/// [`ClientExoApp::UnloadModule` 0x005D6A50 lets the old module's objects go, and with them the effects they held]
#[test]
fn orders_told_by_a_replaced_rules_world_are_let_go_with_it() {
    use paragon_core::game::effects::visuals::Order;
    let show = |holder| {
        VisualOrder::Visual(Order::Show {
            holder,
            id: PICTURE_ID,
            row: PICTURE_ROW,
        })
    };
    let by_move: fn(&mut World) = |w| rules::rules_into(w, paragon_core::world::World::default());
    let by_unload: fn(&mut World) = |w| rules::unload_module(w, paragon_core::world::World::default());
    for (case, replace) in [("moved in", by_move), ("unloaded", by_unload)] {
        const OLD: u32 = 7;
        const NEW: u32 = 8;

        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        let record = |In(orders): In<Option<EffectOrders>>, mut taken: ResMut<Taken>| {
            taken.0.push(orders.map(|o| {
                o.visuals
                    .into_iter()
                    .filter_map(|((h, i), v)| v.show_row().map(|row| (h, i, row)))
                    .collect()
            }));
        };
        app.add_message::<VisualOrder>()
            .init_resource::<Taken>()
            .add_systems(Update, take_effect_orders.pipe(record));
        tell(&mut app, [show(OLD)]);
        app.update();
        replace(app.world_mut());
        tell(&mut app, [show(NEW)]);
        app.world_mut().spawn(LevelRoot);
        app.update();
        assert_eq!(
            app.world().resource::<Taken>().0,
            [None, Some(vec![(NEW, PICTURE_ID, PICTURE_ROW)])],
            "{case}"
        );
    }
}

/// When the rules stop an effect's picture and make it again in one frame, the host shall end the picture drawn and
/// start a new one in that frame: the frame's stops are taken before its starts. [RemoveVisualEffect 0x007A0150,
/// then ApplyVisualEffect 0x007A00A0, each acting at its call]
#[test]
fn a_picture_stopped_and_made_again_in_one_frame_is_ended_and_started_in_it() {
    use paragon_core::game::effects::visuals::Order;
    let (mut app, c, drawing) = planned_frames();
    let drawn = spawn_picture(&mut app, c, drawing);
    tell(
        &mut app,
        [
            VisualOrder::Visual(Order::Stop {
                holder: c,
                id: PICTURE_ID,
                immediate: false,
            }),
            VisualOrder::Visual(Order::Show {
                holder: c,
                id: PICTURE_ID,
                row: PICTURE_ROW,
            }),
        ],
    );
    app.update();
    assert_eq!(
        app.world().resource::<Planned>().0,
        [(vec![(drawn, Ending::Stop)], vec![(c, Some(PICTURE_ID))])]
    );
}

/// When the rules make an effect's picture and stop it in one frame, before it is drawn, the host shall start the
/// picture in that frame and end it, its cessation played, in the next, once its entity exists. [#137;
/// ApplyVisualEffect 0x007A00A0, then RemoveVisualEffect 0x007A0150]
#[test]
fn a_stop_of_a_picture_made_in_its_frame_waits_a_frame_for_it() {
    use paragon_core::game::effects::visuals::Order;
    let (mut app, c, drawing) = planned_frames();
    tell(
        &mut app,
        [
            VisualOrder::Visual(Order::Show {
                holder: c,
                id: PICTURE_ID,
                row: PICTURE_ROW,
            }),
            VisualOrder::Visual(Order::Stop {
                holder: c,
                id: PICTURE_ID,
                immediate: false,
            }),
        ],
    );
    app.update();
    let made = spawn_picture(&mut app, c, drawing);
    app.update();
    assert_eq!(
        app.world().resource::<Planned>().0,
        [
            (Vec::new(), vec![(c, Some(PICTURE_ID))]),
            (vec![(made, Ending::Stop)], Vec::new())
        ]
    );
}

#[test]
fn a_pending_stop_cannot_reach_the_same_key_after_rules_replacement() {
    use paragon_core::game::effects::visuals::Order;
    let (mut app, c, drawing) = planned_frames();
    tell(
        &mut app,
        [
            VisualOrder::Visual(Order::Show {
                holder: c,
                id: PICTURE_ID,
                row: PICTURE_ROW,
            }),
            VisualOrder::Visual(Order::Stop {
                holder: c,
                id: PICTURE_ID,
                immediate: false,
            }),
        ],
    );
    app.update();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    spawn_picture(&mut app, c, drawing);
    app.update();
    assert!(app.world().resource::<Planned>().0[1].0.is_empty());
}

/// When an object is made inactive and active again in one frame, the host shall take its pictures off at once and
/// make them again in that frame, and keep the pictures made again: the stop its deactivation told was for the
/// pictures taken off. [CCObject::SetActive 0x00698CD0: slot +0x8C at 0x00698E35 (`RemoveVisualEffects`
/// 0x006978C0), then `ResumeEffects` 0x006978F0 at 0x00698E22]
#[test]
fn an_object_made_inactive_and_active_in_one_frame_has_its_pictures_made_again() {
    use paragon_core::game::effects::visuals::Order;
    use paragon_core::world::state::effect_pictures::ActivityChange;
    let (mut app, c, drawing) = planned_frames();
    let drawn = spawn_picture(&mut app, c, drawing);
    // As SetActive tells them: the change, its effects' visuals stopped, the change back, the resume's visual made.
    tell(
        &mut app,
        [
            VisualOrder::Activity(ActivityChange {
                object: c,
                active: false,
            }),
            VisualOrder::Visual(Order::Stop {
                holder: c,
                id: PICTURE_ID,
                immediate: false,
            }),
            VisualOrder::Activity(ActivityChange {
                object: c,
                active: true,
            }),
            VisualOrder::Visual(Order::Show {
                holder: c,
                id: PICTURE_ID,
                row: PICTURE_ROW,
            }),
        ],
    );
    app.update();
    // The picture made again, as start_effects spawns it.
    spawn_picture(&mut app, c, drawing);
    app.update();
    assert_eq!(
        app.world().resource::<Planned>().0,
        [
            (vec![(drawn, Ending::Destroy)], vec![(c, Some(PICTURE_ID))]),
            (Vec::new(), Vec::new())
        ]
    );
}

/// Repeated `Stop -> Show -> Stop -> Show` pairs for the same effect within one frame (such as
/// `reapply_hand_item_effects` running across multiple equipped items during save load) end in `Show`, so the
/// intermediate `Stop` must not be carried into the next frame to destroy the newly started visual.
#[test]
fn repeated_stop_show_pairs_in_one_frame_do_not_carry_stale_stop_into_next_frame() {
    use paragon_core::game::effects::visuals::Order;
    let (mut app, c, drawing) = planned_frames();
    tell(
        &mut app,
        [
            VisualOrder::Visual(Order::Stop {
                holder: c,
                id: PICTURE_ID,
                immediate: true,
            }),
            VisualOrder::Visual(Order::Show {
                holder: c,
                id: PICTURE_ID,
                row: PICTURE_ROW,
            }),
            VisualOrder::Visual(Order::Stop {
                holder: c,
                id: PICTURE_ID,
                immediate: true,
            }),
            VisualOrder::Visual(Order::Show {
                holder: c,
                id: PICTURE_ID,
                row: PICTURE_ROW,
            }),
        ],
    );
    app.update();
    // Spawn the newly started picture (as `start_effects` does) and advance a frame: it must survive.
    spawn_picture(&mut app, c, drawing);
    app.update();
    assert_eq!(
        app.world().resource::<Planned>().0,
        [(Vec::new(), vec![(c, Some(PICTURE_ID))]), (Vec::new(), Vec::new())]
    );
}

/// `Stop -> Show -> Stop` on an already-playing picture in one frame must end the old picture immediately on frame 0,
/// start the replacement on frame 0, and end the replacement on frame 1.
#[test]
fn stop_show_stop_on_an_existing_picture_ends_both_the_old_and_new_pictures() {
    use paragon_core::game::effects::visuals::Order;
    let (mut app, c, drawing) = planned_frames();
    let old = spawn_picture(&mut app, c, drawing);
    tell(
        &mut app,
        [
            VisualOrder::Visual(Order::Stop {
                holder: c,
                id: PICTURE_ID,
                immediate: true,
            }),
            VisualOrder::Visual(Order::Show {
                holder: c,
                id: PICTURE_ID,
                row: PICTURE_ROW,
            }),
            VisualOrder::Visual(Order::Stop {
                holder: c,
                id: PICTURE_ID,
                immediate: false,
            }),
        ],
    );
    app.update();
    app.world_mut().despawn(old);
    let replacement = spawn_picture(&mut app, c, drawing);
    app.update();
    assert_eq!(
        app.world().resource::<Planned>().0,
        [
            (vec![(old, Ending::Destroy)], vec![(c, Some(PICTURE_ID))]),
            (vec![(replacement, Ending::Stop)], Vec::new()),
        ]
    );
}

/// `Show -> Stop` on an already-playing picture in one frame ends the playing picture on frame 0 without spawning a
/// phantom duplicate to stop on frame 1.
#[test]
fn show_then_stop_on_an_already_playing_picture_ends_it_without_spawning_a_duplicate() {
    use paragon_core::game::effects::visuals::Order;
    let (mut app, c, drawing) = planned_frames();
    let existing = spawn_picture(&mut app, c, drawing);
    tell(
        &mut app,
        [
            VisualOrder::Visual(Order::Show {
                holder: c,
                id: PICTURE_ID,
                row: PICTURE_ROW,
            }),
            VisualOrder::Visual(Order::Stop {
                holder: c,
                id: PICTURE_ID,
                immediate: false,
            }),
        ],
    );
    app.update();
    app.world_mut().despawn(existing);
    app.update();
    assert_eq!(
        app.world().resource::<Planned>().0,
        [(vec![(existing, Ending::Stop)], Vec::new()), (Vec::new(), Vec::new())]
    );
}

/// When the engine places a visual on an object itself, the host shall start its picture in the frame it was told.
/// [VfxManager::Place 0x0079EDC0]
#[test]
fn an_engine_placement_is_started_in_the_frame_told() {
    let (mut app, c, _) = planned_frames();
    tell(
        &mut app,
        [VisualOrder::Place(paragon_core::game::effects::engine_adds::VfxPlace {
            object: c,
            row: PICTURE_ROW,
        })],
    );
    app.update();
    assert_eq!(app.world().resource::<Planned>().0, [(Vec::new(), vec![(c, None)])]);
}

/// Summary of one [`PictureStart`] recorded by the equipped-item plan tests.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RecordedStart {
    object: u32,
    id: Option<i32>,
    drawn: Option<Entity>,
    wearer: Option<u32>,
    weapon_model: bool,
    appearance: i32,
}

#[derive(Resource, Default)]
struct DetailedPlan(Vec<(Vec<(Entity, Ending)>, Vec<RecordedStart>)>);

fn make_visual_effect(id: i32, row: i32) -> paragon_core::game::effects::EffectData {
    use paragon_core::game::effects::{EffectData, TYPE_VISUAL_EFFECT, Visual};
    let mut effect = EffectData {
        id,
        kind: TYPE_VISUAL_EFFECT,
        ..Default::default()
    };
    effect.script.set_ints(vec![row]);
    effect.engine.set_ints(vec![0, 0, row]);
    effect.visual = Visual::Made;
    effect
}

fn add_owned_item(world: &mut paragon_core::world::World, tag: &str, area: u32, wearer: u32) -> u32 {
    use paragon_core::game::items::{ItemData, ItemTemplate};
    use paragon_core::world::state::object::ObjectType;
    let id = world.add(ObjectType::Item, tag, "", area, paragon_core::math::Vec3::ZERO);
    let mut data = ItemData::of(&ItemTemplate::default());
    data.owner = wearer;
    world.insert_part(id, data);
    id
}

fn detailed_plan_app(world: paragon_core::world::World) -> App {
    let mut app = App::new();
    rules::rules_into(app.world_mut(), world);
    app.add_message::<VisualOrder>()
        .init_resource::<MoveMarkers>()
        .init_resource::<crate::world::level::ShownArea>()
        .init_resource::<DetailedPlan>();
    app.world_mut().spawn(LevelRoot);
    let record = |In(plan): In<Option<EffectPlan>>, mut recorded: ResMut<DetailedPlan>| {
        let (mut ends, starts) = match plan {
            Some(plan) => (
                plan.ends,
                plan.starts
                    .iter()
                    .map(|s| RecordedStart {
                        object: s.object,
                        id: s.id,
                        drawn: s.drawn,
                        wearer: s.wearer,
                        weapon_model: s.weapon_model,
                        appearance: s.appearance,
                    })
                    .collect(),
            ),
            None => (Vec::new(), Vec::new()),
        };
        ends.sort();
        recorded.0.push((ends, starts));
    };
    app.add_systems(Update, take_effect_orders.pipe(plan_effects).pipe(record));
    app
}

/// #39 (`CCObject::CreateVisual` 0x00697830, `CCItem::GetModelObject` 0x00753E70): equipped armour on a drawn wearer
/// (even one with no `Weapons` component) resolves to the wearer's drawing (`ItemModelObject::Wearer`) while keeping
/// the item as owner (`effect.key`, `effect.objects.owner`) and the wearer as crust target; unequipping stops only the
/// item's effect without touching an unrelated effect on the wearer, and re-equipping starts it again on the wearer.
#[test]
fn equipped_armour_vfx_uses_wearer_drawing_across_equip_unequip_and_reequip() {
    use paragon_core::game::effects::visuals::Order;
    use paragon_core::game::items::SLOT_CHEST;
    use paragon_core::world::state::object::ObjectType;

    let mut world = paragon_core::world::World::default();
    let area = world.add(
        ObjectType::Area,
        "a",
        "a",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let wearer = world.add(ObjectType::Creature, "hero", "", area, paragon_core::math::Vec3::ZERO);
    let armour = add_owned_item(&mut world, "plate", area, wearer);
    *world.effects_mut(armour).unwrap() = vec![make_visual_effect(PICTURE_ID, PICTURE_ROW)].into();

    let mut app = detailed_plan_app(world);
    // Wearer has a drawing and NO Weapons component.
    let wearer_drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), wearer, ());
    app.update();
    app.world_mut().resource_mut::<DetailedPlan>().0.clear();

    // An unrelated visual effect already playing on the wearer.
    let mut unrelated = VisualEffect::bare([None, None, None, None], wearer_drawing);
    unrelated.key = Some((wearer, 2));
    unrelated.objects = EffectObjects::create(wearer, false, Some(wearer));
    let unrelated = app.world_mut().spawn(unrelated).id();

    // Equip: armour enters chest slot and core tells Order::Show on the item.
    rules::rules_mut(app.world_mut())
        .holdings_mut(wearer)
        .unwrap()
        .equipped
        .insert(SLOT_CHEST, armour);
    tell(
        &mut app,
        [VisualOrder::Visual(Order::Show {
            holder: armour,
            id: PICTURE_ID,
            row: PICTURE_ROW,
        })],
    );
    app.update();
    let expected_start = RecordedStart {
        object: armour,
        id: Some(PICTURE_ID),
        drawn: Some(wearer_drawing),
        wearer: Some(wearer),
        weapon_model: false,
        appearance: 0,
    };
    assert_eq!(
        app.world().resource::<DetailedPlan>().0.last(),
        Some(&(Vec::new(), vec![expected_start.clone()])),
        "equip starts the armour effect on the wearer's drawing"
    );

    // Spawn the armour picture as apply_effect_plan would.
    let mut armour_fx = VisualEffect::bare([None, None, None, None], wearer_drawing);
    armour_fx.key = Some((armour, PICTURE_ID));
    armour_fx.objects = EffectObjects::create(armour, true, Some(wearer));
    let armour_fx = app.world_mut().spawn(armour_fx).id();

    // Unequip: armour leaves chest slot and core stops the item's effect; the wearer's unrelated effect survives.
    rules::rules_mut(app.world_mut())
        .holdings_mut(wearer)
        .unwrap()
        .equipped
        .remove(&SLOT_CHEST);
    tell(
        &mut app,
        [VisualOrder::Visual(Order::Stop {
            holder: armour,
            id: PICTURE_ID,
            immediate: false,
        })],
    );
    app.update();
    assert_eq!(
        app.world().resource::<DetailedPlan>().0.last(),
        Some(&(vec![(armour_fx, Ending::Stop)], Vec::new())),
        "unequip stops only the armour's effect and keeps the wearer's unrelated effect ({unrelated:?})"
    );
    app.world_mut().despawn(armour_fx);

    // Re-equip: armour returns to chest slot and replays its visual effect on the wearer's drawing.
    rules::rules_mut(app.world_mut())
        .holdings_mut(wearer)
        .unwrap()
        .equipped
        .insert(SLOT_CHEST, armour);
    tell(
        &mut app,
        [VisualOrder::Visual(Order::Show {
            holder: armour,
            id: PICTURE_ID,
            row: PICTURE_ROW,
        })],
    );
    app.update();
    assert_eq!(
        app.world().resource::<DetailedPlan>().0.last(),
        Some(&(Vec::new(), vec![expected_start])),
        "re-equip starts the armour effect again on the wearer's drawing"
    );
}

/// Destroying an equipped armour item whose visual effect was drawn on its wearer's drawing shall stop only the item's
/// effect (via `effect.objects.owner`) and leave unrelated effects on the wearer untouched.
#[test]
fn destroying_equipped_armour_stops_only_its_effects_and_keeps_wearers_effects() {
    use paragon_core::game::items::SLOT_CHEST;
    use paragon_core::world::state::object::ObjectType;

    let mut world = paragon_core::world::World::default();
    let area = world.add(
        ObjectType::Area,
        "a",
        "a",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let wearer = world.add(ObjectType::Creature, "hero", "", area, paragon_core::math::Vec3::ZERO);
    let armour = add_owned_item(&mut world, "plate", area, wearer);
    world.holdings_mut(wearer).unwrap().equipped.insert(SLOT_CHEST, armour);

    let mut app = detailed_plan_app(world);
    let wearer_drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), wearer, ());
    app.update();
    app.world_mut().resource_mut::<DetailedPlan>().0.clear();

    let mut armour_fx = VisualEffect::bare([None, None, None, None], wearer_drawing);
    armour_fx.key = Some((armour, PICTURE_ID));
    armour_fx.objects = EffectObjects::create(armour, true, Some(wearer));
    let armour_fx = app.world_mut().spawn(armour_fx).id();

    let mut wearer_fx = VisualEffect::bare([None, None, None, None], wearer_drawing);
    wearer_fx.key = Some((wearer, 2));
    wearer_fx.objects = EffectObjects::create(wearer, false, Some(wearer));
    let _wearer_fx = app.world_mut().spawn(wearer_fx).id();

    rules::rules_mut(app.world_mut()).destroy(armour);
    app.update();
    assert_eq!(
        app.world().resource::<DetailedPlan>().0.last(),
        Some(&(vec![(armour_fx, Ending::Stop)], Vec::new())),
        "destroying the armour stops only the armour's effect, not the wearer's"
    );
}

/// Placing a wearer with both a wielded weapon and equipped armour replays both items' stored effects onto their
/// respective models: the weapon onto its `Weapons` holder (`weapon_model = true`) and the armour onto the wearer's
/// drawing (`weapon_model = false`).
#[test]
fn placing_wearer_replays_equipped_armour_and_weapon_effects_on_their_models() {
    use crate::creature::figure::FigureOf;
    use crate::world::level::creature_spawn::{Weapons, Wielded};
    use paragon_core::game::items::{SLOT_CHEST, SLOT_MAIN};
    use paragon_core::world::state::object::ObjectType;

    let mut world = paragon_core::world::World::default();
    let area = world.add(
        ObjectType::Area,
        "a",
        "a",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let wearer = world.add(ObjectType::Creature, "hero", "", area, paragon_core::math::Vec3::ZERO);
    let sword = add_owned_item(&mut world, "sword", area, wearer);
    let armour = add_owned_item(&mut world, "plate", area, wearer);
    *world.effects_mut(sword).unwrap() = vec![make_visual_effect(1, PICTURE_ROW)].into();
    *world.effects_mut(armour).unwrap() = vec![make_visual_effect(2, PICTURE_ROW)].into();
    let equipped = &mut world.holdings_mut(wearer).unwrap().equipped;
    equipped.insert(SLOT_MAIN, sword);
    equipped.insert(SLOT_CHEST, armour);

    let mut app = detailed_plan_app(world);
    let wearer_drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), wearer, ());
    let figure = app
        .world_mut()
        .spawn((Name::new("body"), FigureOf(wearer_drawing), ChildOf(wearer_drawing)))
        .id();
    let hand = app.world_mut().spawn((Name::new("prop01"), ChildOf(figure))).id();
    let weapon_holder = app.world_mut().spawn((Name::new("sword held"), ChildOf(hand))).id();
    app.world_mut().entity_mut(figure).insert(Weapons(vec![Wielded {
        holder: weapon_holder,
        slot: 3,
        sheathed: (hand, Transform::IDENTITY),
        drawn: None,
    }]));

    app.update();
    let (_, starts) = app.world().resource::<DetailedPlan>().0.last().unwrap();
    assert_eq!(
        starts,
        &[
            RecordedStart {
                object: sword,
                id: Some(1),
                drawn: Some(weapon_holder),
                wearer: Some(wearer),
                weapon_model: true,
                appearance: 0,
            },
            RecordedStart {
                object: armour,
                id: Some(2),
                drawn: Some(wearer_drawing),
                wearer: Some(wearer),
                weapon_model: false,
                appearance: 0,
            },
        ]
    );
}

fn item(parent: Option<usize>, hook: Option<u8>) -> EffectItem {
    EffectItem {
        parent,
        crust_hook: hook,
        ..Default::default()
    }
}

/// `ObjectNodePointLightBlueprint::Instantiate` (0x0055FAC0) as an effect's light is made: the blueprint's colour
/// (`SetColor`, 0x0055FB0C), radius (0x0055FB11), domain and flicker values; its wave is made as it joins the scene
/// (render/vfx/lights.rs).
#[test]
fn an_effect_light_takes_its_blueprints_colour_radius_and_flicker() {
    let light = paragon_assets::EffectLight {
        colour: [0.9, 0.6, 0.3, 1.0],
        radius: 4.5,
        intensity_variation: 0.2,
        intensity_period: 0.1,
        intensity_period_delta: 0.05,
        affect_domain: 1,
        use_variation_tint: false,
    };
    let lamp = EffectItem {
        name: "lamp".into(),
        kind: paragon_assets::NodeKind::Light,
        light: Some(light),
        ..Default::default()
    };
    let (_, made, _, _) = attach(vec![lamp], false, &[]);
    assert_eq!(made.lights.len(), 1);
    let sim = &made.lights[0];
    assert_eq!(sim.colour, [0.9, 0.6, 0.3, 1.0]);
    assert_eq!(sim.radius, 4.5);
    assert_eq!(sim.domain, 1);
    assert_eq!(sim.wave, (0.2, 0.1, 0.05));
    assert_eq!((sim.intensity, sim.tint), (1.0, [1.0; 4]));
}

/// Fixture: a scale and a tint an effect gives its visual.
const FIXTURE_SCALE: f32 = 2.0;
/// Fixture: a tint an effect gives its visual.
const FIXTURE_TINT: [f32; 3] = [0.5, 0.25, 1.0];

/// `GetVisualParams` (0x0079F540) as the host takes it: the effect's scale and tint, the defaults for an effect
/// with none.
#[test]
fn get_visual_params_reach_the_visual() {
    let none = VisualLook::of(&paragon_core::game::effects::EffectData::default());
    assert_eq!(none, VisualLook::default());
    let mut e = paragon_core::game::effects::EffectData::default();
    e.engine.set_floats(vec![0.0, 0.0, 0.0, FIXTURE_SCALE]);
    e.engine.set_ints(vec![0, 0, 0, 0, 1]);
    e.engine.set_vectors(vec![
        Vec3::ZERO.core(),
        Vec3::ZERO.core(),
        Vec3::ZERO.core(),
        paragon_core::math::Vec3::from_array(FIXTURE_TINT),
    ]);
    let look = VisualLook::of(&e);
    assert_eq!(look.scale, FIXTURE_SCALE);
    assert_eq!(look.tint, Some(Vec3::from_array(FIXTURE_TINT).extend(1.0)));
}

/// `ResumeEffects` (0x006978F0): an object made active or placed makes the pictures of the effects it holds that
/// show one, and none of a stopped one.
#[test]
fn resume_effects_0x006978f0_makes_the_held_effects_pictures() {
    /// Fixture: a visual effects row.
    const ROW: i32 = 77;
    /// Fixture: the id of the stopped effect.
    const STOPPED_ID: i32 = 2;
    let mut world = paragon_core::world::World::default();
    let c = world.add(
        paragon_core::world::state::object::ObjectType::Creature,
        "c",
        "",
        0,
        Vec3::ZERO.core(),
    );
    let mut shown = paragon_core::game::effects::EffectData {
        id: 1,
        kind: paragon_core::game::effects::TYPE_VISUAL_EFFECT,
        ..Default::default()
    };
    shown.script.set_ints(vec![ROW]);
    shown.engine.set_ints(vec![0, 0, ROW]);
    shown.visual = paragon_core::game::effects::Visual::Made;
    let mut stopped = shown.clone();
    stopped.id = STOPPED_ID;
    stopped.visual = paragon_core::game::effects::Visual::None;
    *world.effects_mut(c).unwrap() = vec![shown, stopped].into();
    assert_eq!(
        paragon_core::game::effects::held_pictures(&world, c),
        [(1, i64::from(ROW))]
    );
}

/// Fixture: a creature with a hand bone, the hand's attach node under it, and a weapon held at the node.
const CREATURE: u32 = 1;
const BONE: u32 = 2;
const NODE: u32 = 3;
const HELD: u32 = 4;
/// Fixture: the hand bone's name, and another bone's.
const BONE_NAME: &str = "RHand";
const OTHER_BONE: &str = "Chest1";

fn entity(n: u32) -> Entity {
    Entity::from_raw_u32(n).unwrap()
}

/// Fixture: the hierarchy creature > bone > node > held weapon.
fn parent_of(e: Entity) -> Option<Entity> {
    [(HELD, NODE), (NODE, BONE), (BONE, CREATURE)]
        .iter()
        .find(|&&(child, _)| entity(child) == e)
        .map(|&(_, p)| entity(p))
}

fn name_of(e: Entity) -> Option<String> {
    (e == entity(BONE)).then(|| BONE_NAME.to_owned())
}

fn is_creature(e: Entity) -> bool {
    e == entity(CREATURE)
}

fn shape(node: &str, allow: bool) -> BoundShape {
    BoundShape {
        node: entity(BONE),
        local: Affine3A::IDENTITY,
        shape: paragon_assets::PhysicsShape {
            name: String::new(),
            node: node.to_owned(),
            kind: paragon_assets::ShapeKind::Sphere,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            dimensions: [0.0; 3],
            radius: 1.0,
            height: 0.0,
            allow_emitter_spawn: allow,
            volume: 1.0,
            mask: 0,
        },
    }
}

/// An effect with one emitter of the attachment type `kind`.
fn emitting(kind: u32) -> Vec<EffectItem> {
    vec![EffectItem {
        emitter: Some(paragon_assets::Emitter {
            attachment: Some(paragon_assets::Attachment {
                kind,
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }]
}

/// The followed object's shapes, as `bind_shapes` gives them: one on the hand bone, one elsewhere.
fn creature_shapes() -> Vec<BoundShape> {
    vec![shape(BONE_NAME, true), shape(OTHER_BONE, true)]
}

fn bound(crust: bool, items: &[EffectItem], owner: u32, shapes: Vec<BoundShape>) -> Vec<String> {
    bind_emitters_to_followed_actor_shapes(crust, items, entity(owner), parent_of, is_creature, name_of, |o| {
        assert_eq!(o, entity(CREATURE), "the shapes bound are the followed object's");
        shapes
    })
    .into_iter()
    .map(|b| b.shape.node)
    .collect()
}

/// BindEmittersToFollowedActorShapes (0x00548A70) needs a non-crust effect on a type-4 attachment.
#[test]
fn followed_actor_shapes_require_the_owners_attachment() {
    for (crust, kind, owner, expected) in [
        (true, FOLLOWED_ACTOR_ATTACHMENT, HELD, &[][..]),
        (false, FOLLOWED_ACTOR_ATTACHMENT, CREATURE, &[]),
        (false, FOLLOWED_ACTOR_ATTACHMENT, HELD, &[BONE_NAME]),
        (false, 1, HELD, &[]),
    ] {
        assert_eq!(bound(crust, &emitting(kind), owner, creature_shapes()), expected);
    }
}

/// 0x00548B32-0x00548B43, 0x00548C18: the first attach dependency with a node is the one used; the object followed
/// is the nearest one above the node, the search going no further.
#[test]
fn bind_emitters_to_followed_actor_shapes_uses_the_first_attach_dependency() {
    let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
    let nearest = |e: Entity| e == entity(CREATURE) || e == entity(BONE);
    let mut asked = None;
    bind_emitters_to_followed_actor_shapes(false, &items, entity(HELD), parent_of, nearest, name_of, |o| {
        asked = Some(o);
        Vec::new()
    });
    assert_eq!(asked, Some(entity(BONE)));
}

/// 0x00548B49-0x00548B62: the actor is the one at the node's +0x170, the node's parent bone's: only the shapes on
/// that bone, compared without case.
#[test]
fn bind_emitters_to_followed_actor_shapes_binds_the_nodes_bone_shapes() {
    let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
    let shapes = vec![shape(&BONE_NAME.to_ascii_lowercase(), true), shape(OTHER_BONE, true)];
    assert_eq!(bound(false, &items, HELD, shapes), [BONE_NAME.to_ascii_lowercase()]);
}

/// BindToPhysicsShapes 0x00542166: a shape whose allow-emitter-spawn flag is clear is not bound.
#[test]
fn bind_emitters_to_followed_actor_shapes_binds_only_spawn_shapes() {
    let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
    let shapes = vec![shape(BONE_NAME, false), shape(BONE_NAME, true)];
    assert_eq!(bound(false, &items, HELD, shapes).len(), 1);
    assert!(bound(false, &items, HELD, vec![shape(BONE_NAME, false)]).is_empty());
}

/// 0x00548B4F-0x00548B55: a node with no actor (no bone above it to name) binds nothing, and nothing bound is
/// false.
#[test]
fn bind_emitters_to_followed_actor_shapes_binds_nothing_for_a_node_with_no_actor() {
    let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
    let shapes = bind_emitters_to_followed_actor_shapes(
        false,
        &items,
        entity(HELD),
        parent_of,
        is_creature,
        |_| None,
        |_| creature_shapes(),
    );
    assert!(shapes.is_empty());
    // A node with no parent (the owner hangs from the followed object's own root) has no actor either.
    assert!(bound(false, &items, BONE, creature_shapes()).is_empty());
}

/// 0x00548BF1: the result is true when any shape is bound: shapes bound where the bone carries one, none where it
/// does not.
#[test]
fn bind_emitters_to_followed_actor_shapes_is_true_when_a_shape_binds() {
    let items = emitting(FOLLOWED_ACTOR_ATTACHMENT);
    assert!(!bound(false, &items, HELD, creature_shapes()).is_empty());
    assert!(bound(false, &items, HELD, vec![shape(OTHER_BONE, true)]).is_empty());
}

/// A crust hook's subtree is made once per hook of its id on the owner (0x005B3080), none where it has none; other
/// nodes, and any node of an effect that is no crust, once.
#[test]
fn a_crust_subtree_copies_once_per_owner_hook() {
    // 0 a plain node, 1 a hook of id 4 with 2 under it, 3 a hook of id 9.
    let items = [
        item(None, None),
        item(Some(0), Some(4)),
        item(Some(1), None),
        item(Some(0), Some(9)),
    ];
    let hooks = |id: u8| if id == 4 { 3 } else { 0 };
    assert_eq!(copy_counts(&items, true, hooks), [1, 3, 3, 0]);
    assert_eq!(copy_counts(&items, false, hooks), [1, 1, 1, 1]);
}

/// Fixture: the crust hook id the effects' hook nodes carry.
const HOOK: u8 = 4;
/// Fixture: another crust hook id, of an owner hook no node of the effects carries.
const OTHER_HOOK: u8 = 9;

/// An effect of `items` (a crust row's or not) spawned on an owner with hooks of `hook_ids`, in order; the commands
/// applied. Answers the world, the effect, the owner and the owner's hooks' entities.
fn attach(items: Vec<EffectItem>, crust: bool, hook_ids: &[u8]) -> (World, VisualEffect, Entity, Vec<Entity>) {
    attach_scaled(items, crust, hook_ids, 1.0)
}

/// [`attach`], the effect given `scale` (`VfxObject::SetScale` 0x007E9C40, as `LoadFromRow` 0x007EA550 passes it).
fn attach_scaled(
    items: Vec<EffectItem>,
    crust: bool,
    hook_ids: &[u8],
    scale: f32,
) -> (World, VisualEffect, Entity, Vec<Entity>) {
    let effect = paragon_assets::Effect {
        items,
        ..Default::default()
    };
    let row = paragon_assets::EffectRow {
        crust,
        ..Default::default()
    };
    let asset = Arc::new(EffectAsset {
        row,
        effect,
        ..Default::default()
    });
    let mut ecs = World::new();
    let owner = ecs.spawn_empty().id();
    let hooks: Vec<Entity> = hook_ids.iter().map(|_| ecs.spawn(ChildOf(owner)).id()).collect();
    let owner_hooks: Vec<(u8, Entity)> = hook_ids.iter().copied().zip(hooks.iter().copied()).collect();
    let level_root = ecs.spawn_empty().id();
    let mut meshes = Assets::<Mesh>::default();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    let made = {
        let mut commands = Commands::new(&mut queue, &ecs);
        spawn_effect(
            &mut commands,
            crate::render::vfx::materials::SpawnResources::meshes_only(&mut meshes),
            asset,
            owner,
            &owner_hooks,
            level_root,
            None,
            scale,
        )
    };
    queue.apply(&mut ecs);
    (ecs, made, owner, hooks)
}

#[test]
fn suppressed_emitters_create_neither_particles_nor_splat_meshes() {
    use super::spawn::EmitterFilter;
    use crate::render::vfx::materials::VfxMaterial;
    use paragon_core::rendering::visual_effect::clip::BURST_EMIT_TYPE;

    let mut asset = EffectAsset::default();
    for kind in [BURST_EMIT_TYPE, 0] {
        asset.effect.items.push(EffectItem {
            emitter: Some(paragon_assets::Emitter {
                kind,
                is_physics_emitter: true,
                ..default()
            }),
            ..default()
        });
        asset.materials.push(Some(VfxMaterial::Sprite {
            sprite: default(),
            distortion: None,
        }));
        asset.splat_materials.push(Some(default()));
    }
    let asset = Arc::new(asset);
    for (filter, expected) in [
        (None, &[0, 1][..]),
        (Some(EmitterFilter::Paperdoll), &[1][..]),
        (Some(EmitterFilter::HooklessWeapon), &[][..]),
    ] {
        let mut world = World::new();
        let owner = world.spawn_empty().id();
        let level = world.spawn_empty().id();
        let mut meshes = Assets::<Mesh>::default();
        let effect = spawn_effect(
            &mut world.commands(),
            crate::render::vfx::materials::SpawnResources::meshes_only(&mut meshes),
            asset.clone(),
            owner,
            &[],
            level,
            filter,
            1.0,
        );
        world.flush();
        assert!(effect.emitters.iter().map(|e| e.item()).eq(expected.iter().copied()));
        assert_eq!(meshes.len(), expected.len() * 2);
        assert_eq!(world.query::<&Mesh3d>().iter(&world).count(), expected.len() * 2);
    }
}

fn parent(ecs: &World, e: Entity) -> Entity {
    ecs.get::<ChildOf>(e).expect("a parent").parent()
}

/// The owner's nodes of `names`, each under the node at its `parents` index (the owner itself where none), spawned
/// in order; then an effect with a crust hook node spawned on the owner, which holds no hooks, and attached to it.
/// Answers the world, the effect, the owner's nodes and the level's root.
fn attached_to(names: &[&str], parents: &[Option<usize>]) -> (World, VisualEffect, Vec<Entity>, Entity) {
    let items = vec![item(None, None), item(Some(0), Some(HOOK))];
    let (mut ecs, made, owner, _) = attach(items, true, &[]);
    let mut nodes: Vec<Entity> = Vec::new();
    for (name, up) in names.iter().zip(parents) {
        let under = up.map_or(owner, |p| nodes[p]);
        nodes.push(ecs.spawn((Name::new(name.to_string()), ChildOf(under))).id());
    }
    let level_root = ecs.spawn_empty().id();
    attach_to_owner(&mut ecs, &made, level_root);
    (ecs, made, nodes, level_root)
}

fn attach_to_owner(ecs: &mut World, made: &VisualEffect, level_root: Entity) {
    let mut state =
        bevy::ecs::system::SystemState::<(Commands, Query<&Children>, super::bindings::OwnerNames)>::new(ecs);
    {
        let (mut commands, children, named) = state.get_mut(ecs).expect("the queries");
        bind_effect_root(&mut commands, made, &children, &named, level_root);
    }
    state.apply(ecs);
}

/// After a weapon swap the surviving enemy ring precedes the new body in the creature's children.
/// Both contain a GOB. Replacing the ring must leave the creature's sustained effect on its body.
#[test]
fn attach_effect_object_survives_replacing_the_ring_after_a_redraw() {
    use crate::render::vfx::playing::PartOf;
    let (mut ecs, made, owner, _) = attach(vec![item(None, Some(HOOK))], true, &[]);
    let level_root = ecs.spawn_empty().id();
    let ring = ecs.spawn_empty().id();
    let ring_root = ecs.spawn((ChildOf(owner), PartOf(ring))).id();
    ecs.spawn((Name::new("GOB"), ChildOf(ring_root), PartOf(ring)));
    let body = ecs.spawn(ChildOf(owner)).id();
    let gob = ecs.spawn((Name::new("GOB"), ChildOf(body))).id();
    attach_to_owner(&mut ecs, &made, level_root);
    ecs.despawn(ring);
    assert!(ecs.get_entity(made.root).is_ok(), "the ring took the crust with it");
    assert_eq!(parent(&ecs, made.root), gob);
}

/// 0x00543C2C-0x00543C92: the effect is attached at the owner's node named "GOB" (the owner's `FindNodeByName`,
/// CALL 0x00543C52; the effect's `AttachToObjectNode`, CALL 0x00543C92), not at the owner itself: its root is the
/// GOB node's child, wherever the node is under the owner, and its own nodes stay under its root.
#[test]
fn attach_effect_object_hangs_the_whole_at_the_owners_gob() {
    let gob = paragon_core::rendering::visual_effect::placement::EFFECT_OBJECT_NODE;
    let (ecs, made, nodes, _) = attached_to(&["body", gob, "spine"], &[None, Some(0), Some(1)]);
    assert_eq!(parent(&ecs, made.root), nodes[1]);
    assert_ne!(parent(&ecs, made.root), made.owner);
    assert_eq!(parent(&ecs, made.nodes[0]), made.root);
}

/// `ObjectNode::FindNodeByName` (0x0055E280) tests a node before its children's subtrees, each in order
/// (0x0055E2D0-0x0055E300), without case (0x0055E29F): of two nodes of the name, the one deep in the first child's
/// subtree is the attach node, not the owner's later child.
#[test]
fn attach_effect_object_takes_the_first_gob_depth_first_in_any_case() {
    // 0 body, 1 spine under body, 2 gob under spine, 3 GOB under the owner.
    let (ecs, made, nodes, _) = attached_to(&["body", "spine", "gob", "GOB"], &[None, Some(0), Some(1), None]);
    assert_eq!(parent(&ecs, made.root), nodes[2]);
}

/// An owner with no node named GOB gives a null node, which `AttachToObjectNode` refuses (0x0054D898): the effect
/// is attached to nothing, neither the owner nor any node of it.
#[test]
fn attach_effect_object_without_a_gob_attaches_to_nothing_of_the_owner() {
    let (ecs, made, nodes, level_root) = attached_to(&["body", "GOBLIN"], &[None, Some(0)]);
    assert_eq!(parent(&ecs, made.root), level_root);
    assert_ne!(parent(&ecs, made.root), made.owner);
    assert!(!nodes.contains(&parent(&ecs, made.root)));
}

/// The attach is given no offsets (the two PUSH 0 at 0x00543C7D and 0x00543C7F): the effect sits on the GOB node
/// itself, no translation and no turn from it, and keeps its own scale.
#[test]
fn attach_effect_object_sits_on_the_gob_with_no_offset() {
    let gob = paragon_core::rendering::visual_effect::placement::EFFECT_OBJECT_NODE;
    let (ecs, made, nodes, _) = attached_to(&[gob], &[None]);
    assert_eq!(parent(&ecs, made.root), nodes[0]);
    let at = ecs.get::<Transform>(made.root).unwrap();
    assert_eq!(at.translation, Vec3::ZERO);
    assert_eq!(at.rotation, Quat::IDENTITY);
    assert_eq!(at.scale, Vec3::ONE);
}

/// Both skips of the hook pairing (JZ 0x00543C03, JZ 0x00543C18) land on the lookup at 0x00543C2C: an owner with no
/// crust hooks pairs nothing, the effect's hook node bare on its root, and the effect is at the GOB all the same.
#[test]
fn attach_effect_object_attaches_at_the_gob_where_no_hooks_are_paired() {
    let gob = paragon_core::rendering::visual_effect::placement::EFFECT_OBJECT_NODE;
    let (ecs, made, nodes, _) = attached_to(&[gob], &[None]);
    assert!(made.extra_nodes.is_empty());
    assert_eq!(parent(&ecs, made.nodes[1]), made.root);
    assert_eq!(parent(&ecs, made.root), nodes[0]);
}

/// Both maps held (0x00543BF8, 0x00543C10): `CrustHookMap::AttachObject` (0x00562FE0) puts the effect's copy i of a
/// hook node under the owner's hook i of its id, skipping the owner's hooks of other ids; a node under the hook
/// node goes with its copy.
#[test]
fn attach_effect_object_pairs_crust_copies_with_the_owners_hooks_by_id_and_index() {
    let items = vec![item(None, None), item(Some(0), Some(HOOK)), item(Some(1), None)];
    let (ecs, made, _, hooks) = attach(items, true, &[HOOK, OTHER_HOOK, HOOK]);
    let first = node_of(&made.nodes, &made.extra_nodes, 1, 0).unwrap();
    let second = node_of(&made.nodes, &made.extra_nodes, 1, 1).unwrap();
    assert_eq!(parent(&ecs, first), hooks[0]);
    assert_eq!(parent(&ecs, second), hooks[2]);
    assert_eq!(
        parent(&ecs, node_of(&made.nodes, &made.extra_nodes, 2, 0).unwrap()),
        first
    );
    assert_eq!(
        parent(&ecs, node_of(&made.nodes, &made.extra_nodes, 2, 1).unwrap()),
        second
    );
    assert_eq!(made.extra_nodes.len(), 2);
}

/// `CrustHookMap::AttachObject` (0x00562FE0) walks the effect's ids only (0x0056304A-0x00563251): the owner's hooks
/// of an id no node of the effect carries are given no node of it.
#[test]
fn attach_object_leaves_the_owners_hooks_of_other_ids_bare() {
    let items = vec![item(None, None), item(Some(0), Some(HOOK))];
    let (ecs, made, _, hooks) = attach(items, true, &[OTHER_HOOK, HOOK, OTHER_HOOK]);
    let mut all = made.nodes.clone();
    all.extend(made.extra_nodes.iter().map(|n| n.2));
    for other in [hooks[0], hooks[2]] {
        assert!(all.iter().all(|&n| parent(&ecs, n) != other));
    }
    assert_eq!(parent(&ecs, made.nodes[1]), hooks[1]);
}

/// An effect that is no crust holds no hook map (0x00543C18 skips the attach): its hook node stays under its own
/// root with its own transform, whatever hooks the owner holds.
#[test]
fn attach_effect_object_leaves_a_non_crust_effects_hook_nodes_on_its_root() {
    let mut hooked = item(Some(0), Some(HOOK));
    hooked.translation = [1.0, 2.0, 3.0];
    let (ecs, made, _, hooks) = attach(vec![item(None, None), hooked], false, &[HOOK]);
    assert_eq!(parent(&ecs, made.nodes[1]), made.nodes[0]);
    assert!(!hooks.contains(&parent(&ecs, made.nodes[1])));
    assert_eq!(
        ecs.get::<Transform>(made.nodes[1]).unwrap().translation,
        Vec3::new(1.0, 2.0, 3.0)
    );
    assert!(made.extra_nodes.is_empty());
}

/// `HasSameNodeCounts` (0x00562E50) refuses AttachObject's pairing where an id both maps hold has different counts
/// (0x00562F80). An effect with one hook item of each id makes as many copies of it as the owner has hooks of it
/// (0x005B3080), so every id agrees and every owner hook is paired with one copy of the item of its id.
#[test]
fn has_same_node_counts_holds_for_one_hook_item_of_each_id() {
    let items = vec![
        item(None, None),
        item(Some(0), Some(HOOK)),
        item(Some(0), Some(OTHER_HOOK)),
    ];
    let ids = [HOOK, OTHER_HOOK, HOOK, OTHER_HOOK, OTHER_HOOK];
    let counts = copy_counts(&items, true, |id| ids.iter().filter(|&&i| i == id).count());
    assert_eq!(counts, [1, 2, 3]);
    let (ecs, made, _, hooks) = attach(items, true, &ids);
    for (at, id) in [(1, HOOK), (2, OTHER_HOOK)] {
        let mut paired: Vec<Entity> = (0..counts[at])
            .map(|copy| parent(&ecs, node_of(&made.nodes, &made.extra_nodes, at, copy).unwrap()))
            .collect();
        paired.sort();
        let mut owned: Vec<Entity> = ids
            .iter()
            .zip(&hooks)
            .filter(|(i, _)| **i == id)
            .map(|(_, h)| *h)
            .collect();
        owned.sort();
        assert_eq!(paired, owned);
    }
}

/// Two hook items of one id file twice the owner's hooks of it in the effect's map (each copy by `InstantiateHook`
/// 0x005B3180 through `AddCrustNode` 0x0054EA50), so `HasSameNodeCounts` answers false (0x00562F82) and
/// `AttachObject` pairs nothing (0x0056302C), the id that agrees included: every copy stays in the effect under
/// its item's parent, none on a hook of the owner.
#[test]
fn has_same_node_counts_refusing_leaves_every_copy_in_the_effect() {
    let items = vec![
        item(None, None),
        item(Some(0), Some(HOOK)),
        item(Some(0), Some(HOOK)),
        item(Some(0), Some(OTHER_HOOK)),
    ];
    let (ecs, made, _, hooks) = attach(items, true, &[HOOK, OTHER_HOOK]);
    assert!(made.extra_nodes.is_empty());
    for at in 1..4 {
        assert_eq!(parent(&ecs, made.nodes[at]), made.nodes[0]);
        assert!(!hooks.contains(&parent(&ecs, made.nodes[at])));
    }
}

/// A copy left unpaired keeps its place in the effect: the crust node `Instantiate` hangs the copies on and the
/// copy itself both carry the item's transform (`InitNode` 0x00572230 at 0x005B30E0 and 0x005B31BF), so it is
/// applied twice, where a paired copy takes its hook's place instead.
#[test]
fn has_same_node_counts_refusing_leaves_a_copy_its_own_transform_twice() {
    let mut moved = item(Some(0), Some(HOOK));
    moved.translation = [1.0, 2.0, 3.0];
    moved.rotation = [0.0, 0.0, 0.0, 1.0];
    moved.scale = 1.0;
    let items = vec![item(None, None), moved.clone(), item(Some(0), Some(HOOK))];
    let (ecs, made, _, _) = attach(items, true, &[HOOK]);
    assert_eq!(
        ecs.get::<Transform>(made.nodes[1]).unwrap().translation,
        Vec3::new(2.0, 4.0, 6.0)
    );
    let (ecs, made, _, hooks) = attach(vec![item(None, None), moved], true, &[HOOK]);
    assert_eq!(parent(&ecs, made.nodes[1]), hooks[0]);
    assert_eq!(ecs.get::<Transform>(made.nodes[1]).unwrap().translation, Vec3::ZERO);
}

/// An id the effect holds and the owner does not is not compared (0x00562F52-0x00562F58): it does not stop the
/// effect's other ids pairing with the owner's hooks.
#[test]
fn has_same_node_counts_skips_an_id_only_one_map_holds() {
    let items = vec![
        item(None, None),
        item(Some(0), Some(HOOK)),
        item(Some(0), Some(OTHER_HOOK)),
    ];
    let (ecs, made, _, hooks) = attach(items, true, &[HOOK]);
    assert_eq!(parent(&ecs, made.nodes[1]), hooks[0]);
    assert_eq!(parent(&ecs, made.nodes[2]), made.root);
}

/// An empty map passes (0x00562E69): a crust effect with no hook nodes on an owner with no hooks keeps its nodes
/// under its own root.
#[test]
fn has_same_node_counts_passes_an_empty_map() {
    let (ecs, made, _, _) = attach(vec![item(None, None), item(Some(0), None)], true, &[]);
    assert_eq!(parent(&ecs, made.nodes[0]), made.root);
    assert_eq!(parent(&ecs, made.nodes[1]), made.nodes[0]);
    assert!(made.extra_nodes.is_empty());
}

/// An owner with no hook of the node's id pairs nothing with it (0x00562FE0 has no node of the id to pair): the
/// hook node is kept bare on the effect's root with its own transform.
#[test]
fn attach_effect_object_pairs_nothing_where_the_owner_has_no_hook_of_the_id() {
    let mut hooked = item(None, Some(HOOK));
    hooked.translation = [1.0, 2.0, 3.0];
    let (ecs, made, _, hooks) = attach(vec![hooked], true, &[OTHER_HOOK]);
    assert_eq!(parent(&ecs, made.nodes[0]), made.root);
    assert_ne!(parent(&ecs, made.nodes[0]), hooks[0]);
    assert_eq!(
        ecs.get::<Transform>(made.nodes[0]).unwrap().translation,
        Vec3::new(1.0, 2.0, 3.0)
    );
    assert!(made.extra_nodes.is_empty());
}

/// `SetScale` (0x007E9C40) hands the scale to the visual's object (slot +0xAC, CALL 0x007E9C69), one factor for
/// every axis: the effect's root is scaled by it.
#[test]
fn set_scale_scales_the_effects_object_uniformly() {
    let (ecs, made, _, _) = attach_scaled(vec![item(None, None)], false, &[], 2.5);
    assert_eq!(ecs.get::<Transform>(made.root).unwrap().scale, Vec3::splat(2.5));
}

/// The scale is the object's, not its nodes': a node keeps its own translation and scale under the scaled root,
/// which carries them, and its rest is its own.
#[test]
fn set_scale_leaves_the_nodes_their_own_transforms() {
    let mut moved = item(Some(0), None);
    moved.translation = [1.0, 2.0, 3.0];
    moved.scale = 1.5;
    let (ecs, made, _, _) = attach_scaled(vec![item(None, None), moved], false, &[], 2.0);
    let node = ecs.get::<Transform>(made.nodes[1]).unwrap();
    assert_eq!(node.translation, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(node.scale, Vec3::splat(1.5));
    assert_eq!(made.rest[1].translation, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(parent(&ecs, made.nodes[0]), made.root);
}

/// A copy paired with an owner's hook leaves the scaled root for the hook, and carries the object's scale there.
#[test]
fn set_scale_carries_to_a_copy_on_an_owners_hook() {
    let (ecs, made, _, hooks) = attach_scaled(vec![item(None, None), item(Some(0), Some(HOOK))], true, &[HOOK], 3.0);
    assert_eq!(parent(&ecs, made.nodes[1]), hooks[0]);
    assert_eq!(ecs.get::<Transform>(made.nodes[1]).unwrap().scale, Vec3::splat(3.0));
}

/// The object's scale is the one its particles' sprites are sized by: the effect keeps it.
#[test]
fn set_scale_is_the_effects_sprite_scale() {
    let (_, made, _, _) = attach_scaled(vec![item(None, None)], false, &[], 0.75);
    assert_eq!(made.scale, 0.75);
}

/// A hook item holding a light, under a plain root node.
fn lit_hook_items() -> Vec<EffectItem> {
    let mut hooked = item(Some(0), Some(HOOK));
    hooked.light = Some(paragon_assets::EffectLight::default());
    vec![item(None, None), hooked]
}

/// `Instantiate` (0x005B3080) copies the hook item once per node the target's crust map holds of the blueprint's id
/// (`GetNodeCount` 0x00562E10 at 0x005B30B4, the loop 0x005B3100-0x005B312F): three hooks of the id on the owner
/// make three copies, each of its own node, and each copy's light is made, whatever hooks of other ids it holds.
#[test]
fn instantiate_makes_one_copy_per_owner_hook_of_the_id() {
    let (_, made, _, _) = attach(lit_hook_items(), true, &[HOOK, OTHER_HOOK, HOOK, HOOK]);
    let copies: Vec<Entity> = (0..3)
        .map(|copy| node_of(&made.nodes, &made.extra_nodes, 1, copy).expect("a copy"))
        .collect();
    assert_eq!(made.extra_nodes.len(), 2);
    // No fourth copy: `node_of` answers the item's own node for a copy never made, so ask the copies themselves.
    assert!(!made.extra_nodes.iter().any(|&(item, copy, _)| item == 1 && copy == 3));
    assert!(copies[0] != copies[1] && copies[1] != copies[2] && copies[0] != copies[2]);
    let lit: Vec<(usize, usize)> = made.lights.iter().map(|l| (l.item, l.copy)).collect();
    assert_eq!(lit, [(1, 0), (1, 1), (1, 2)]);
}

/// Instantiate (0x005B30AB, 0x005B30F5) creates no copies without a matching owner hook.
#[test]
fn an_owner_without_matching_hooks_gets_no_copies() {
    for hooks in [&[OTHER_HOOK][..], &[]] {
        let (_, made, _, _) = attach(lit_hook_items(), true, hooks);
        assert!(made.lights.is_empty());
        assert!(made.extra_nodes.is_empty());
    }
}

/// With no target (JZ 0x005B308A to 0x005B3149) the hook item is made once by `InstantiateHook` (slot +0xa8),
/// with no crust node: one light, whatever hooks the owner holds.
#[test]
fn instantiate_without_a_target_makes_the_hook_item_once() {
    let (_, made, _, _) = attach(lit_hook_items(), false, &[HOOK, HOOK]);
    let lit: Vec<(usize, usize)> = made.lights.iter().map(|l| (l.item, l.copy)).collect();
    assert_eq!(lit, [(1, 0)]);
}

/// When a creature's figure is rebuilt (e.g. entering/exiting conversation or changing gear via `redraw_worn`),
/// crust/figure-attached sustained VFX whose `root` was despawned with the old figure (like Threaten) must be
/// destroyed and immediately re-planned in the same frame, while non-crust owner-attached VFX whose `root`
/// survived `take_away` must be kept without restarting.
#[test]
fn figure_rebuild_replays_despawned_crust_vfx_while_keeping_surviving_owner_vfx() {
    const CRUST_ID: i32 = 10;
    const SURVIVING_ID: i32 = 11;
    let (mut app, c, drawing) = planned_frames();
    // Register both held effects on `c` in core's world.
    {
        let w = rules::rules_mut(app.world_mut());
        *w.effects_mut(c).expect("effects holder") = vec![
            make_visual_effect(CRUST_ID, 90281),
            make_visual_effect(SURVIVING_ID, 90282),
        ]
        .into();
    }

    // Spawn a figure + GOB child for the crust effect, and a surviving root for the non-crust effect.
    let old_figure = app.world_mut().spawn(crate::creature::figure::FigureOf(drawing)).id();
    let old_gob = app.world_mut().spawn(ChildOf(old_figure)).id();
    let surviving_root = app.world_mut().spawn(ChildOf(drawing)).id();

    let mut crust_vfx = VisualEffect::bare([None, None, None, None], drawing);
    crust_vfx.root = old_gob;
    crust_vfx.key = Some((c, CRUST_ID));
    crust_vfx.objects = EffectObjects::create(c, false, None);
    let crust_entity = app.world_mut().spawn(crust_vfx).id();

    let mut surviving_vfx = VisualEffect::bare([None, None, None, None], drawing);
    surviving_vfx.root = surviving_root;
    surviving_vfx.key = Some((c, SURVIVING_ID));
    surviving_vfx.objects = EffectObjects::create(c, false, None);
    surviving_vfx.remote = Some(paragon_assets::RemoteMaterial::default());
    let surviving_entity = app.world_mut().spawn(surviving_vfx).id();

    // Flush the initial HasFigure insertion so we test an actual rebuild.
    app.update();
    app.world_mut().resource_mut::<Planned>().0.clear();

    // Simulate `take_away` despawning the old figure (taking `old_gob`) and `draw_figures` spawning a new figure.
    app.world_mut().despawn(old_figure);
    app.world_mut().spawn(crate::creature::figure::FigureOf(drawing));
    app.update();

    let planned = &app.world().resource::<Planned>().0;
    assert_eq!(planned.len(), 1);
    let (ends, starts) = &planned[0];
    assert_eq!(ends, &[(crust_entity, Ending::Destroy)]);
    assert_eq!(starts, &[(c, Some(CRUST_ID))]);
    assert!(!ends.iter().any(|&(e, _)| e == surviving_entity));
}

#[path = "live_tests.rs"]
mod live_tests;

#[test]
fn play_once_shares_its_key_with_same_frame_replay_and_stop() {
    use paragon_core::game::effects::{DURATION_INSTANT, DURATION_TEMPORARY, visuals::Order};
    for stop in [false, true] {
        let (mut app, holder, drawing) = planned_frames();
        let mut instant = make_visual_effect(PICTURE_ID, PICTURE_ROW);
        instant.duration_type = DURATION_INSTANT;
        tell(
            &mut app,
            [VisualOrder::Visual(Order::PlayOnce {
                holder,
                effect: Box::new(instant),
            })],
        );
        if stop {
            tell(
                &mut app,
                [VisualOrder::Visual(Order::Stop {
                    holder,
                    id: PICTURE_ID,
                    immediate: false,
                })],
            );
        } else {
            let mut fitted = make_visual_effect(PICTURE_ID, PICTURE_ROW);
            fitted.duration_type = DURATION_TEMPORARY;
            *rules::rules_mut(app.world_mut()).effects_mut(holder).unwrap() = vec![fitted].into();
            app.world_mut().spawn(crate::creature::figure::FigureOf(drawing));
        }
        app.update();
        let made = spawn_picture(&mut app, holder, drawing);
        app.update();
        let ends = if stop { vec![(made, Ending::Stop)] } else { Vec::new() };
        assert_eq!(
            app.world().resource::<Planned>().0,
            [(Vec::new(), vec![(holder, Some(PICTURE_ID))]), (ends, Vec::new())]
        );
    }
}
