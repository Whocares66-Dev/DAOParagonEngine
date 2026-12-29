//! The performer's weapons: drawn and sheathed, the stance played, moved between hand and back.

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::performer::Performer;
use crate::scripting::performer::combat_moves::play_overlay_for_weapons;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::data_arrays::DataArrays;
use paragon_core::world::game::Data;

/// A Sheathing command's sub-action 48 (int 0 of 0 sheathes, 1 draws, any other toggles), its wait out
/// (`paragon_core`'s step, `Commands::SheathingStart` 0x007429F0), as the engine runs it: done at once if the weapons
/// are already as asked; else the draw or sheathing clip of its weapon style plays, the row 100 or 101 and, while
/// the combat state is set, 177 or 178, its weapons moving at the clip's events (marks 3 through 6) and
/// the step's length the clip's (sub-action 48's, on the command's list). A creature with no such clip changes at once,
/// and plays its unarmed row 110 or 111 where it has one (`paragon_core::game::performing::draw_or_sheathe_step`).
pub(in crate::scripting) fn sheathing(
    world: &mut paragon_core::world::World,
    data: &dyn Data,
    object: u32,
    request: &DataArrays,
    drawing: Option<Entity>,
) -> Option<f32> {
    let (was, combat_state) = world.creature(object).map_or(
        (false, paragon_core::game::combat::combat_data::CombatState::Out),
        |o| (o.combat.weapons_drawn(), o.combat.state()),
    );
    if paragon_core::game::performing::stance_skipped(request, combat_state) {
        return None; // RET 0x007A298A
    }
    let drawn = paragon_core::game::performing::sheathing_drawn(request, was);
    if let Some(entity) = drawing {
        play_stance(world, data, object, drawn, entity)
    } else {
        // `CSSubActionHandler::DrawOrSheathe` (0x007A26E0) without a model (`HasAnimation` false): switches
        // `WeaponsDrawn` immediately and returns no clip duration.
        paragon_core::game::performing::play_stance(world, data, object, drawn, None, |_, _| false);
        None
    }
}

/// Sub-action 48's change of stance (0x007A26E0): the drawn state set, and the draw or sheathing clip of its weapon
/// style begun, its length answered; none for a creature with no such clip.
pub(in crate::scripting) fn play_stance(
    world: &mut paragon_core::world::World,
    data: &dyn Data,
    object: u32,
    drawn: bool,
    drawing: Entity,
) -> Option<f32> {
    use paragon_core::game::performing::StanceStep;
    let wanted = paragon_core::game::performing::overlay_row(drawn);
    let performer = world.ecs().get::<Performer>(drawing)?;
    let player = world.ecs().get::<AnimationPlayer>(drawing)?;
    let overlay = performer
        .clips
        .get(&wanted)
        .and_then(|&(node, _)| player.animation(node))
        .filter(|a| crate::creature::anim::sampling::marks_raised(a.weight()))
        .map(|_| wanted);
    let step = paragon_core::game::performing::play_stance(world, data, object, drawn, overlay, |world, row| {
        data.has_animation(world, object, row).unwrap_or_else(|| {
            world
                .ecs()
                .get::<Performer>(drawing)
                .is_some_and(|p| p.clips.contains_key(&row))
        })
    })?;
    let row = match step {
        StanceStep::Clip(row) | StanceStep::Hands { unarmed: Some(row) } => row,
        StanceStep::Hands { unarmed: None } => {
            // 0x007A296D: without a clip there is no play to switch the trees.
            let mut performer = world.ecs_mut().get_mut::<Performer>(drawing)?;
            if performer.stance_wanted != drawn {
                performer.stance_wanted = drawn;
            }
            return None;
        }
    };
    if let Some(on) = paragon_core::game::performing::combat_trees_asked_by(row)
        && let Some(mut performer) = world.ecs_mut().get_mut::<Performer>(drawing)
    {
        performer.stance_wanted = on;
    }
    if let Some(mut walker) = world.ecs_mut().get_mut::<crate::world::level::Walker>(drawing) {
        walker.drop_walk();
    }
    // Flag 3 leaves the clip's last fifth to its own end (`AnimationStepLength` 0x007A44AE, truncated to ms).
    let ms = data.animation_step_length(world, object, row);
    if ms > 0 {
        return Some((ms - ms * 20 / 100) as f32 / 1000.0);
    }
    Some(paragon_core::game::performing::stance_step(
        world.ecs().get::<Performer>(drawing)?.clips.get(&row)?.1,
    ))
}

/// `CSSubActionHandler::SetWeaponState` (0x007A4F90) with its overlay set, as `Drive` (0x007A8C20) calls it on its
/// first run, a walk on its first (core's `CommandHost::set_weapon_state`) and a use's conjure (`CarrierHost::
/// overlay_stance`): a `mode` of 0 does nothing, 2 sheathes, any other draws. With the weapons already as asked: nothing where
/// the movement controller's combat flag (`CCCreature` +0xB29, +0xF9 of the controller at +0xA30: `stance_wanted`)
/// already is, nothing where the creature has a weapon set (`CCCombatData` +0x1C, not `s_weaponSetNone`, -1), else the
/// combat trees follow (`SetCombatTrees` 0x006A7F30). With them not as asked, the overlay: row 108 or 109 on the upper
/// body at a 3.0 blend, no command, the weapons moving at its events; with no such clip the combat trees change at
/// once.
pub(crate) fn set_weapon_state(
    creature: &CreatureData,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    set: &mut ClipSet,
    mode: i32,
) {
    // 0x007A4FBD: a mode of 0 returns; 0x007A4FC8: 2 sheathes.
    let Some(wanted) = paragon_core::game::performing::weapon_state_wanted(mode) else {
        return;
    };
    let drawn = creature.combat.weapons_drawn();
    if drawn != wanted {
        // The overlay path: the clip of row 108 or 109 where the creature has one (`HasAnimation`, 0x007A5002), played
        // over the legs unless `PlayOverlayAnimation` declines (0x007A5013, 3.0 blend, not forced); the combat trees by
        // `overlay_path_trees` (0x007A5002, 0x007A502E, 0x007A5036). A declined overlay changes nothing.
        let in_combat = creature.combat.state().is_in_combat();
        let has_clip = performer
            .clips
            .contains_key(&paragon_core::game::performing::overlay_row(wanted));
        if has_clip {
            play_overlay_for_weapons(performer, player, set, drawn, wanted);
        }
        if let Some(on) = paragon_core::game::performing::overlay_path_trees(has_clip, in_combat, wanted) {
            performer.stance_wanted = on;
        }
        return;
    }
    // 0x007A4F90: the record is not `CCCombatData::s_weaponSetNone` (0x00AD2F73's initialiser).
    let has_weapon_set = creature.combat.weapon_set() != paragon_core::game::combat::combat_data::WeaponSet::None;
    if let Some(on) = paragon_core::game::performing::as_asked_trees(performer.stance_wanted, wanted, has_weapon_set) {
        performer.stance_wanted = on;
    }
}

/// A creature's weapon models hung by its hands' drawn bytes (`CCCombatData` +0x08 and +0x09): each model on its drawn
/// node when its hand's byte is set, else on its sheathed one (`HandleEquipAnimationEvent`'s `AttachWeaponPart`
/// 0x006A1350, which every change of a byte but the no-clip sheathing's goes with). The bytes change at the events of a
/// draw or sheathing clip (marks 3 through 6), at an equip (`refresh_wielded_weapons`) and at the creature's load, so a
/// figure built or redrawn is hung by them too. A cut that acts the creature hangs them itself (cutscene.rs
/// `drive_weapons`) and by the bytes when it lets go.
pub(crate) fn hang_weapons(
    mut commands: Commands,
    mut creatures: Query<(
        Entity,
        &Draws,
        &mut Performer,
        Has<crate::conversation::cutscene::Acting>,
    )>,
    objects: Query<&CreatureData>,
    weapons: crate::creature::figure::Figured<&crate::world::level::Weapons>,
) {
    for (entity, draws, mut performer, acting) in &mut creatures {
        let Ok(o) = objects.get(draws.0) else {
            continue;
        };
        let drawn = (o.combat.main_hand_drawn(), o.combat.off_hand_drawn());
        if drawn == performer.hung {
            continue;
        }
        performer.hung = drawn;
        if acting {
            continue;
        }
        for w in weapons.of(entity).iter().flat_map(|w| &w.0) {
            let (node, at) = if w.of_hands(drawn) {
                w.drawn.unwrap_or(w.sheathed)
            } else {
                w.sheathed
            };
            commands.entity(w.holder).insert((ChildOf(node), at));
        }
    }
}

#[cfg(test)]
mod figure_tests {
    use crate::creature::clip_events::{ClipEventCrossed, ClipEventsPlugin, add_events};
    use crate::creature::clipset::{ClipSet, ClipSetPlugin};
    use crate::creature::figure::fixture::{Drawn, change_shape, dangling, draw};
    use crate::scripting::commands::stance;
    use crate::scripting::performer::combat_moves::{additive_animations, drive_weapon_state};
    use crate::scripting::performer::mode_trees::apply_mode_trees;
    use crate::scripting::performer::tests_support::{creature, hands, set};
    use crate::scripting::world_pass::ClientPass;
    use crate::world::level::Weapons;
    use bevy::animation::AnimationPlugin;
    use bevy::time::TimeUpdateStrategy;
    use paragon_core::animation::play::RowPlay;
    use paragon_core::game::combat::combat_data::DrawnHand;
    use paragon_core::world::objects::scene::{set_visibility_immediate, set_visible};
    use paragon_core::world::state::timer::WorldClock;
    use std::time::Duration;

    use super::*;

    fn holder_parent(app: &App, drawn: &Drawn) -> Entity {
        app.world().get::<ChildOf>(drawn.holders[0]).unwrap().parent()
    }

    /// An app running `systems`, with the rows' messages, and a creature in it; with `turn`, the creature's turn every
    /// frame (the stance is the creature's turn's: its step's head, world_pass.rs).
    fn creature_app<M>(
        systems: impl bevy::ecs::schedule::IntoScheduleConfigs<bevy::ecs::system::ScheduleSystem, M>,
        turn: bool,
    ) -> (App, Entity, u32) {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_message::<RowPlay>()
            .add_plugins(ClipEventsPlugin)
            .add_systems(PreUpdate, |world: &mut World| world.run_schedule(ClientPass))
            .add_systems(Update, systems);
        let (entity, id) = creature(&mut app);
        crate::scripting::rules::with_tables(app.world_mut(), |game| {
            set_visibility_immediate(game.world, id, true);
            set_visible(game, id, true, 0.0);
        });
        if turn {
            app.insert_resource(crate::scripting::world_pass::PassCreature {
                id,
                entity: Some(entity),
                ..Default::default()
            });
        }
        (app, entity, id)
    }

    fn cross(app: &mut App, entity: Entity, id: u32) {
        app.world_mut().write_message(ClipEventCrossed {
            entity,
            id,
            clip: "draw.ani".into(),
            text: "".into(),
        });
    }

    /// DrawOrSheathe (0x007A26E0) uses PlayAnimation (0x007A4390). Its Play resets root motion at
    /// the creature's position and tells the body to show the row exactly once, even for the fallback.
    #[test]
    fn a_full_draw_rebases_the_root_and_enters_combat_trees() {
        use crate::scripting::performer::play_rows::show_played;
        use crate::scripting::rules;
        use paragon_core::animation::play::Played;
        use paragon_core::math::Vec3 as CoreVec3;
        for row in [100, 110] {
            let (mut app, drawing, id) = crate::scripting::performer::tests_support::pose_app();
            app.init_resource::<crate::scripting::performer::play_rows::Shown>()
                .add_message::<Played>()
                .add_systems(Update, show_played);
            hands(&mut app, id, false);
            let node = AnimationNodeIndex::new(2);
            let mut body = app.world_mut().get_mut::<Performer>(drawing).unwrap();
            body.clips.insert(row, (node, 1.0));
            body.borrowed_clips.insert(row, (node, 1.0));
            // `CCObject::HasAnimation` (0x00694E70) asks the creature's trees for the row's node (`GetNodeById`):
            // the unarmed creature's tree has the unarmed draw row (110) and no weapon draw row (100).
            if row == 110 {
                body.borrowed = Some("pose_unarmed.anb".into());
            }
            rules::with_tables(app.world_mut(), |game| {
                game.world
                    .creature_mut(id)
                    .unwrap()
                    .root_motion
                    .play(None, CoreVec3::Y, CoreVec3::Y, 1.0);
                let mut draw = DataArrays::default();
                draw.set_int(0, 1);
                assert_eq!(sheathing(game.world, game.tables, id, &draw, Some(drawing)), Some(0.8));
                assert_eq!(game.world.creature(id).unwrap().root_motion.origin(), CoreVec3::ZERO);
                assert_eq!(game.world.creature(id).unwrap().combat.main_hand_drawn(), row == 110);
            });
            app.update();
            let w = rules::rules(app.world());
            let rows = w.playing_rows(id).unwrap();
            assert_eq!((rows.plays(), rows.current()), (1, row));
            assert!(app.world().get::<Performer>(drawing).unwrap().stance_wanted);
            assert!(
                app.world()
                    .get::<AnimationPlayer>(drawing)
                    .unwrap()
                    .animation(node)
                    .is_some()
            );
        }
    }

    /// Without a weapon or unarmed clip there is no Played message to change the trees. The creature is lent no tree:
    /// the fixture's has a node for each draw row, which `CCObject::HasAnimation` (0x00694E70, `GetNodeById`) finds.
    #[test]
    fn a_draw_without_clips_switches_the_live_performers_trees_immediately() {
        let (mut app, drawing, id) = crate::scripting::performer::tests_support::pose_app();
        app.world_mut().get_mut::<Performer>(drawing).unwrap().borrowed = None;
        hands(&mut app, id, false);
        crate::scripting::rules::with_tables(app.world_mut(), |game| {
            assert_eq!(play_stance(game.world, game.tables, id, true, drawing), None);
            assert!(game.world.creature(id).unwrap().combat.weapons_drawn());
        });
        assert!(app.world().get::<Performer>(drawing).unwrap().stance_wanted);
    }

    /// A shield (slot 4) hung on the figure's sheathed node, drawn on its drawn node.
    fn add_shield(app: &mut App, drawn: &Drawn) -> Entity {
        let shield = app.world_mut().spawn(ChildOf(drawn.bones[1])).id();
        app.world_mut()
            .get_mut::<Weapons>(drawn.figure)
            .unwrap()
            .0
            .push(crate::world::level::Wielded {
                holder: shield,
                slot: 4,
                sheathed: (drawn.bones[1], Transform::IDENTITY),
                drawn: Some((drawn.bones[0], Transform::IDENTITY)),
            });
        shield
    }

    /// Combat with weapons drawn, and the creature changes shape in it and back (the Fade's mouse wields nothing,
    /// 6855be8): its stance moves the holders of the figure it has, and none of an old one.
    #[test]
    fn a_stance_runs_through_shape_changes_in_combat() {
        let (mut app, entity, id) = creature_app((stance, hang_weapons).chain(), true);
        let drawn = draw(app.world_mut(), entity, true);
        app.update();
        hands(&mut app, id, true);
        set(&mut app, id, "combat_state", 1);
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0]);
        // The mouse: nothing wielded; the fight goes on and ends.
        change_shape(app.world_mut(), entity, false);
        app.update();
        hands(&mut app, id, false);
        set(&mut app, id, "combat_state", 0);
        app.update();
        // And a man again: sheathed, then drawn once more in a fight.
        let drawn = change_shape(app.world_mut(), entity, true);
        app.update();
        hands(&mut app, id, true);
        app.update();
        assert!(
            drawn.bones.contains(&holder_parent(&app, &drawn)),
            "the new figure's holder hangs on a node of its own figure"
        );
        assert!(app.world().get::<Weapons>(drawn.figure).is_some());
        assert!(dangling(app.world_mut()).is_empty());
    }

    /// `SetCombatTrees` (0x006A7F30) has no dead test: a `LeaveCombat` (0x006ABBF0) that reaches it on a creature
    /// already at 0 health swaps its trees back as on a living one, so a beast that died in combat and lives again
    /// stands and runs out of combat in its exploring trees, its combat state 0.
    #[test]
    fn a_dead_creature_leaves_its_combat_trees() {
        let (mut app, entity, id) = creature_app(stance, true);
        app.update();
        app.world_mut().get_mut::<Performer>(entity).unwrap().stance_wanted = true;
        let world = app.world_mut();
        let object = world
            .resource::<paragon_core::world::state::object_table::Objects>()
            .entity(id)
            .unwrap();
        crate::scripting::rules::rules_mut(world).store_property(
            id,
            paragon_core::game::combat::HEALTH,
            paragon_core::world::properties::PropertyValue::Current,
            0.0,
        );
        world
            .entity_mut(object)
            .insert(paragon_core::game::combat::combat_state::PendingCombatBody(vec![
                paragon_core::game::combat::combat_state::BodyChange::Trees(false),
            ]));
        app.update();
        assert!(!app.world().get::<Performer>(entity).unwrap().stance_wanted);
    }

    /// A draw on the move out of combat (`SetWeaponState` 0x007A4F90 with its overlay set, a staff's row 108): the
    /// overlay clip plays and `SetCombatTrees(1)` follows (0x007A502E, 0x007A5036), so the walker takes the combat
    /// set's speed, and it holds it through the events that draw the weapons and the frames after: nothing of the
    /// stance's writers gives the exploring set back while the creature is out of combat with its weapons drawn.
    #[test]
    fn a_draw_on_the_move_holds_the_combat_set() {
        let (mut app, entity, id) = creature_app((stance, hang_weapons, apply_mode_trees).chain(), true);
        let stance_of = |speed: f32| crate::scripting::performer::Stance {
            pause: AnimationNodeIndex::new(1),
            walk: Some((AnimationNodeIndex::new(3), 1.0)),
            speed,
            clip_speed: 1.0,
            run: Some((AnimationNodeIndex::new(4), 1.0)),
            run_speed: speed,
            run_clip_speed: 1.0,
        };
        {
            let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
            performer.exploring = Some(stance_of(1.54));
            performer.fighting = Some(stance_of(4.66));
            performer.clips.insert(108, (AnimationNodeIndex::new(2), 1.0));
            // The equip overlay is an override clip: PlayOverlayAnimation (0x00696B50) plays no other.
            performer.kinds.insert(
                AnimationNodeIndex::new(2),
                paragon_core::animation::clip_set::Sampling::Override,
            );
            performer.walk = Some((AnimationNodeIndex::new(3), 1.0));
        }
        app.world_mut()
            .get_mut::<crate::world::level::Walker>(entity)
            .unwrap()
            .walk = Some(AnimationNodeIndex::new(3));
        // The first frame: out of combat, weapons sheathed, the exploring set.
        hands(&mut app, id, false);
        app.update();
        let speed = |app: &App| {
            app.world()
                .get::<crate::world::level::Walker>(entity)
                .unwrap()
                .walk_speed
        };
        drive_weapon_state(app.world_mut(), entity, id, 1);
        app.update();
        assert_eq!(speed(&app), 4.66, "the draw switches to the combat set");
        // EquipR and EquipL raise the hands' bytes 0.2 s in, and `UpdateWeaponTrees` (0x006A56B0) moves the trees (the
        // host's `apply_mode_trees`); the frames after, and the clip's end, take nothing back: it writes no combat
        // flag.
        cross(&mut app, entity, 3);
        cross(&mut app, entity, 4);
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(speed(&app), 4.66, "the combat set holds with the weapons drawn");
    }

    /// The staff overlay's real marks with a one-second clip. The client pass receives
    /// each Bevy crossing on the next frame, before the stance and the weapon holders.
    fn staff_draw(combat: i32, marks: &[(f64, u32)]) -> (App, Entity, u32, AnimationNodeIndex) {
        let (mut app, entity, id) = creature_app(
            (stance, hang_weapons, apply_mode_trees, additive_animations).chain(),
            true,
        );
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin, ClipSetPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)))
            .add_message::<paragon_core::animation::play::AdditivePlay>();
        set(&mut app, id, "combat_state", combat);
        hands(&mut app, id, false);
        app.update();

        let mut graph = AnimationGraph::new();
        let node = staff_clip(&mut app, entity, &mut graph, 108, "mh_c.stf_o_ent.ani", marks);
        staff_clip(
            &mut app,
            entity,
            &mut graph,
            109,
            "mh_c.stf_o_ext.ani",
            &[(0.43, 5), (0.47, 11)],
        );
        let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
        app.world_mut().entity_mut(entity).insert(AnimationGraphHandle(graph));
        app.world_mut().get_mut::<Performer>(entity).unwrap().walk = Some((AnimationNodeIndex::new(3), 1.0));
        drive_weapon_state(app.world_mut(), entity, id, 1);
        assert_eq!(app.world().get::<ClipSet>(entity).unwrap().overlays(), &[(node, 108)]);
        (app, entity, id, node)
    }

    fn staff_clip(
        app: &mut App,
        entity: Entity,
        graph: &mut AnimationGraph,
        row: i32,
        file: &str,
        marks: &[(f64, u32)],
    ) -> AnimationNodeIndex {
        let mut clip = AnimationClip::default();
        clip.set_duration(1.0);
        let events: Vec<_> = marks
            .iter()
            .map(|&(time, id)| paragon_assets::ClipEvent {
                time,
                id,
                target: 1,
                text: String::new(),
            })
            .collect();
        add_events(file, &events, &mut clip, |_| false);
        let clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
        let node = graph.add_clip(clip, 1.0, graph.root);
        let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
        performer.clips.insert(row, (node, 1.0));
        performer.clips.insert_file(file, (node, 1.0));
        performer
            .kinds
            .insert(node, paragon_core::animation::clip_set::Sampling::Override);
        node
    }

    const STAFF_MARKS: &[(f64, u32)] = &[(0.2, 3), (0.23, 11)];

    fn step(app: &mut App) {
        app.world_mut().resource_mut::<WorldClock>().now += 0.1;
        app.update();
    }

    #[test]
    fn overlapping_draw_and_sheathe_both_finish_and_allow_another_draw() {
        let (mut app, entity, id, draw) = staff_draw(0, STAFF_MARKS);
        for _ in 0..4 {
            step(&mut app);
        }
        assert!(creature_data_ref(&app, id).combat.weapons_drawn());
        drive_weapon_state(app.world_mut(), entity, id, 2);
        let overlays = app.world().get::<ClipSet>(entity).unwrap().overlays();
        assert!(matches!(overlays, [(_, 108), (_, 109)]));
        let sheathe = overlays[1].0;
        for _ in 0..12 {
            step(&mut app);
        }
        assert!(!creature_data_ref(&app, id).combat.weapons_drawn());
        assert!(app.world().get::<ClipSet>(entity).unwrap().overlays().is_empty());
        let player = app.world().get::<AnimationPlayer>(entity).unwrap();
        assert!(player.animation(draw).is_none() && player.animation(sheathe).is_none());
        drive_weapon_state(app.world_mut(), entity, id, 1);
        for _ in 0..4 {
            step(&mut app);
        }
        assert!(creature_data_ref(&app, id).combat.weapons_drawn());
    }

    #[test]
    fn stopping_a_draw_before_equip_keeps_the_weapon_sheathed() {
        let (mut app, entity, id, node) = staff_draw(0, STAFF_MARKS);
        step(&mut app);
        app.world_mut().get_mut::<AnimationPlayer>(entity).unwrap().stop(node);
        for _ in 0..4 {
            step(&mut app);
        }
        assert!(!creature_data_ref(&app, id).combat.main_hand_drawn());
    }

    #[test]
    fn a_paused_draw_waits_for_the_playhead_to_cross_equip() {
        let (mut app, entity, id, _) = staff_draw(0, STAFF_MARKS);
        step(&mut app);
        app.world_mut().get_mut::<AnimationPlayer>(entity).unwrap().pause_all();
        // More world time passes than the entire clip lasts.
        for _ in 0..12 {
            step(&mut app);
            assert!(!creature_data_ref(&app, id).combat.main_hand_drawn());
        }
        app.world_mut().get_mut::<AnimationPlayer>(entity).unwrap().resume_all();
        for _ in 0..3 {
            step(&mut app);
        }
        assert!(creature_data_ref(&app, id).combat.main_hand_drawn());
    }

    /// #444: mh_c.stf_o_ent.evt draws at EquipR. Neither BlendStart nor the end takes it back.
    #[test]
    fn a_draw_on_the_move_keeps_the_main_hand_drawn_through_the_clips_end() {
        for combat in [0, 1] {
            let (mut app, entity, id, node) = staff_draw(combat, STAFF_MARKS);
            for frame in 1..=20 {
                step(&mut app);
                // The 0.2 s mark is swept in [0.2, 0.3), then heard in the next client pass.
                assert_eq!(
                    creature_data_ref(&app, id).combat.main_hand_drawn(),
                    frame >= 4,
                    "combat {combat}, frame {frame}"
                );
            }
            assert!(
                app.world()
                    .get::<AnimationPlayer>(entity)
                    .unwrap()
                    .animation(node)
                    .is_none()
            );
        }
    }

    /// A weapon's draw clip under way (its events at 0 and 0.5 s of a 1 s clip) when the shape changes: the events that
    /// come after find the new figure's list, or none.
    #[test]
    fn a_draw_under_way_goes_on_through_a_shape_change() {
        let (mut app, entity, _) = hanging();
        let drawn = draw(app.world_mut(), entity, true);
        cross(&mut app, entity, 3);
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0]);
        let drawn = change_shape(app.world_mut(), entity, true);
        cross(&mut app, entity, 5);
        app.update();
        assert_eq!(
            holder_parent(&app, &drawn),
            drawn.bones[1],
            "the second event sheathes the new figure's"
        );
        let drawn = change_shape(app.world_mut(), entity, false);
        app.world_mut().resource_mut::<WorldClock>().advance(2.0);
        app.update();
        assert!(dangling(app.world_mut()).is_empty());
        assert!(app.world().get::<Weapons>(drawn.figure).is_none());
    }

    /// A sword and shield's draw (the clip's EquipL at 0.30 s, EquipR at 0.63 s): the shield is on its drawn node while
    /// the sword is still on its back, and the creature counts as drawn for the scripts only once the second event is
    /// in (`WeaponsDrawn` 0x007C34C0 for the WS record).
    #[test]
    fn a_sword_and_shield_draw_hangs_the_shield_first_and_counts_after_the_sword() {
        let (mut app, entity, id) = hanging();
        let drawn = draw(app.world_mut(), entity, true);
        let shield = add_shield(&mut app, &drawn);
        set(&mut app, id, "weapon_record", 1);
        let parents = |app: &App| {
            (
                app.world().get::<ChildOf>(drawn.holders[0]).unwrap().parent(),
                app.world().get::<ChildOf>(shield).unwrap().parent(),
            )
        };
        let counted = |app: &App| creature_data_ref(app, id).combat.weapons_drawn();
        cross(&mut app, entity, 4);
        app.update();
        assert_eq!(parents(&app), (drawn.bones[1], drawn.bones[0]), "the shield first");
        assert!(!counted(&app));
        cross(&mut app, entity, 3);
        app.update();
        assert_eq!(parents(&app), (drawn.bones[0], drawn.bones[0]));
        assert!(counted(&app));
    }

    fn creature_data_ref(app: &App, id: u32) -> &CreatureData {
        let entity = app
            .world()
            .resource::<paragon_core::world::state::object_table::Objects>()
            .entity(id)
            .unwrap();
        app.world().get::<CreatureData>(entity).unwrap()
    }

    fn creature_data(app: &mut App, id: u32) -> Mut<'_, CreatureData> {
        let world = app.world_mut();
        let entity = world
            .resource::<paragon_core::world::state::object_table::Objects>()
            .entity(id)
            .unwrap();
        world.get_mut::<CreatureData>(entity).unwrap()
    }

    /// One hand's drawn byte, the other's left as it is.
    fn hand(app: &mut App, id: u32, which: DrawnHand, drawn: bool) {
        creature_data(app, id).combat.set_weapons_drawn(drawn, which);
    }

    /// An app that only hangs the weapons, and a creature in it.
    fn hanging() -> (App, Entity, u32) {
        creature_app(hang_weapons, false)
    }

    /// `AttachWeaponPart` (0x006A1350) attaches nothing for a creature with no wielding figure (its guards at
    /// 0x006A1357, 0x006A135B and 0x006A1366): what hangs on the figure's nodes stays where it is, whatever the hands'
    /// bytes.
    #[test]
    fn hang_weapons_attaches_nothing_on_a_figure_that_wields_nothing() {
        let (mut app, entity, id) = hanging();
        let drawn = draw(app.world_mut(), entity, false);
        let bystander = app.world_mut().spawn(ChildOf(drawn.bones[1])).id();
        for byte in [true, false] {
            hands(&mut app, id, byte);
            app.update();
            assert_eq!(app.world().get::<ChildOf>(bystander).unwrap().parent(), drawn.bones[1]);
            assert!(app.world().get::<Weapons>(drawn.figure).is_none());
        }
        // And a creature with no figure at all.
        let (mut app, _, id) = hanging();
        hands(&mut app, id, true);
        app.update();
    }

    /// `AttachWeaponPart` (0x006A1350) attaches the slot's weapon to the node its caller names (0x006A13A7): on its
    /// drawn node when its hand's byte is set, on its sheathed one when it is cleared.
    #[test]
    fn hang_weapons_hangs_a_weapon_on_the_node_its_hands_byte_names() {
        let (mut app, entity, id) = hanging();
        let drawn = draw(app.world_mut(), entity, true);
        hands(&mut app, id, true);
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0], "drawn: its drawn node");
        hands(&mut app, id, false);
        app.update();
        assert_eq!(
            holder_parent(&app, &drawn),
            drawn.bones[1],
            "sheathed: its sheathed node"
        );
    }

    /// `AttachWeaponPart` (0x006A1350) hands the slot on as it is given (0x006A13A4), so the weapon of that slot alone
    /// moves: slot 3's goes by the main hand's byte and slot 4's by the off hand's.
    #[test]
    fn hang_weapons_moves_each_slots_weapon_by_its_own_hand() {
        let (mut app, entity, id) = hanging();
        let drawn = draw(app.world_mut(), entity, true);
        let shield = add_shield(&mut app, &drawn);
        let parents = |app: &App| {
            (
                app.world().get::<ChildOf>(drawn.holders[0]).unwrap().parent(),
                app.world().get::<ChildOf>(shield).unwrap().parent(),
            )
        };
        let (head, back) = (drawn.bones[0], drawn.bones[1]);
        hand(&mut app, id, DrawnHand::Main, true);
        app.update();
        assert_eq!(parents(&app), (head, back), "the main hand's byte moves slot 3's alone");
        hand(&mut app, id, DrawnHand::Off, true);
        app.update();
        assert_eq!(parents(&app), (head, head));
        hand(&mut app, id, DrawnHand::Main, false);
        app.update();
        assert_eq!(parents(&app), (back, head), "the off hand's byte holds slot 4's");
    }

    /// `AttachWeaponPart` (0x006A1350) forwards what the push is made from (the appearance's +0x58 and +0x50 and the
    /// base items of slot 0 and of the slot, 0x006A1370 to 0x006A139E), so the weapon is attached at its node's push:
    /// the drawn node's when drawn, the sheathed node's when sheathed.
    #[test]
    fn hang_weapons_attaches_a_weapon_at_its_nodes_push() {
        let (mut app, entity, id) = hanging();
        let drawn = draw(app.world_mut(), entity, true);
        let (at_drawn, at_sheathed) = (Transform::from_xyz(0.0, 0.25, 0.0), Transform::from_xyz(0.5, 0.0, 0.0));
        {
            let mut weapons = app.world_mut().get_mut::<Weapons>(drawn.figure).unwrap();
            weapons.0[0].drawn = Some((drawn.bones[0], at_drawn));
            weapons.0[0].sheathed = (drawn.bones[1], at_sheathed);
        }
        let at = |app: &App| *app.world().get::<Transform>(drawn.holders[0]).unwrap();
        hands(&mut app, id, true);
        app.update();
        assert_eq!(at(&app), at_drawn);
        hands(&mut app, id, false);
        app.update();
        assert_eq!(at(&app), at_sheathed);
    }

    /// Finishing a draw clip or passing a non-equip event (BlendStart, 11) must not spuriously mark `CreatureData`
    /// changed.
    #[test]
    fn a_draw_without_equip_events_does_not_dirty_creature_data() {
        let (mut app, entity, id, node) = staff_draw(0, &[(0.23, 11)]);
        step(&mut app);
        let object_entity = app
            .world()
            .resource::<paragon_core::world::state::object_table::Objects>()
            .entity(id)
            .unwrap();
        let tick_before = app
            .world()
            .entity(object_entity)
            .get_ref::<CreatureData>()
            .unwrap()
            .last_changed();
        // Cross BlendStart (11) without any equip event 3..=6.
        for _ in 0..4 {
            step(&mut app);
        }
        assert_eq!(
            app.world()
                .entity(object_entity)
                .get_ref::<CreatureData>()
                .unwrap()
                .last_changed(),
            tick_before
        );
        // Finish the clip with no remaining events.
        for _ in 0..10 {
            step(&mut app);
        }
        assert_eq!(
            app.world()
                .entity(object_entity)
                .get_ref::<CreatureData>()
                .unwrap()
                .last_changed(),
            tick_before
        );
        assert!(
            app.world()
                .get::<AnimationPlayer>(entity)
                .unwrap()
                .animation(node)
                .is_none()
        );
    }

    /// Regression: Shale (`apr_shale.gda` 10100, `C_SHALE_exp.anb` / `C_SHALE_cbt.anb`) has no upper-body `108`/`109`
    /// overlay clips (`anim_combat.gda` gives `109` `Replacement = 1`). Moving out of combat (`SetWeaponState` mode 2)
    /// must not cache `Replacement = 1` (`c_shalea.rdy.ani`) under row `109` — doing so made `set_weapon_state` skip
    /// `SetCombatTrees(false)` AND made `play_stance` mistake the playing `rdy` clip for an active `109` overlay,
    /// permanently trapping Shale in her crouched combat-ready pose even on `/` or idle recheck.
    #[test]
    fn shale_without_unequip_overlay_leaves_combat_trees_and_can_sheathe() {
        use paragon_core::animation::playing::PlayingRows;
        use paragon_core::animation::trees::{AppearanceTrees, TreeSet};
        use paragon_core::game::performing::PAUSE_ROW;

        let Some(install) = crate::test_support::install() else {
            return;
        };
        if install.anim_clip_in_tree("c_shale_cbt.anb", 101).is_none() {
            return;
        }
        let (mut app, entity, id) = creature_app(stance, true);
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin, ClipSetPlugin))
            .insert_resource(crate::world::level::Install(install.clone()))
            .init_resource::<crate::audio::creature_sound::ClipNames>()
            .add_message::<paragon_core::animation::play::Played>()
            .add_message::<paragon_core::animation::body_trees::BodyTreeEvent>();

        let data = crate::scripting::install_data::InstallData::new(&install, None);
        let appearance = AppearanceTrees::of(&data, 10_100);
        let mut trees = TreeSet::for_appearance(&appearance, false, &crate::creature::trees::has_resource(&install));
        trees.set_combat_trees(true, &appearance, &[]);

        let mut graph = AnimationGraph::new();
        let mut clip = AnimationClip::default();
        clip.set_duration(1.833);
        let clip_handle = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
        let rdy_node = graph.add_clip(clip_handle, 1.0, graph.root);
        let graph_handle = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);

        {
            let w = crate::scripting::rules::rules_mut(app.world_mut());
            w.model_state_mut(id).unwrap().appearance = 10_100;
            let mut rows = PlayingRows::default();
            rows.set_appearance(10_100);
            *rows.trees_mut() = trees.clone();
            rows.set_combat_trees_flag(true);
            rows.play(PAUSE_ROW, Some(&data));
            w.insert_part(id, rows);
        }
        hands(&mut app, id, true);
        {
            let mut drawing = app.world_mut().entity_mut(entity);
            drawing.insert((
                AnimationGraphHandle(graph_handle),
                crate::world::level::ClipTree {
                    appearance: 10_100,
                    gender: 0,
                },
                crate::world::level::ClipRest(Default::default(), Default::default(), Default::default()),
            ));
            let mut performer = drawing.get_mut::<Performer>().unwrap();
            performer.stance_known = true;
            performer.stance_wanted = true;
            performer.clips.set_combat_flag(true);
            performer.clips.insert_file("c_shalea.rdy.ani", (rdy_node, 1.833));
            performer.clips.follow(&trees, |set, row| {
                crate::scripting::performer::clips::own_tree_file(&install, set, row)
            });
            performer.clips.insert(PAUSE_ROW, (rdy_node, 1.833));
        }
        // `c_shalea.rdy.ani` is actively playing at weight 1.0 (crouched combat ready).
        app.world_mut()
            .get_mut::<AnimationPlayer>(entity)
            .unwrap()
            .play(rdy_node)
            .repeat();

        // 1. Moving out of combat (`SetWeaponState` mode 2) must NOT pollute row 109 and must switch off combat trees.
        drive_weapon_state(app.world_mut(), entity, id, 2);
        {
            let performer = app.world().get::<Performer>(entity).unwrap();
            assert!(
                !performer.clips.contains_key(&109),
                "missing unequip overlay 109 must not fall back to Replacement=1 (rdy.ani)"
            );
            assert!(
                !performer.stance_wanted,
                "Shale has no 109 overlay, so SetWeaponState(2) must turn off combat trees"
            );
        }

        // 2. Standing sheathe (`/` or idle recheck) must NOT mistake playing rdy.ani for an active 109 overlay,
        //    and must play 101 (`c_shalea.exit.ani`) to stand back up.
        let step = crate::scripting::rules::with_tables(app.world_mut(), |game| {
            play_stance(game.world, game.tables, id, false, entity)
        });
        assert!(
            step.is_some(),
            "play_stance(false) must run 101 exit instead of skipping via polluted row 109"
        );
        let rows = crate::scripting::rules::rules(app.world()).playing_rows(id).unwrap();
        assert_eq!(rows.current(), 101);
        assert!(!rows.combat_trees());
    }
}
