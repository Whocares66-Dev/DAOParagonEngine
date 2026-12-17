//! The performer's weapons: drawn and sheathed, the stance played, moved between hand and back.

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::performer::combat_moves::play_overlay_animation;
use crate::scripting::performer::{BLEND, Performer};
use bevy::prelude::*;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::commands::CommandData;
use paragon_core::world::state::object_table::ObjectId;
use paragon_core::world::state::timer::WorldClock;

/// A clip's events that move the weapons: 3 EquipR, 4 EquipL, 5 UnequipR, 6 UnequipL, each its time
/// in seconds and id, by time; and its BlendStart (11), which fades an override layer out (`additive_animations`).
pub fn weapon_events(install: &paragon_assets::Index, file: &str) -> Vec<(f32, i32)> {
    let _phase = paragon_assets::profile::phase("weapon_events");
    let mut events: Vec<(f32, i32)> = crate::scripting::performer::clips::clip_events(install, file)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| (3..=6).contains(&e.id) || e.id == paragon_core::animation::clip_end::EVENT_BLEND_START as u32)
        .map(|e| (e.time as f32, e.id as i32))
        .collect();
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    events
}

/// A Sheathing command's sub-action 48 (int 0 of 0 sheathes, 1 draws, any other toggles), its wait out
/// (`paragon_core`'s step, `Commands::SheathingStart` 0x007429F0), as the engine runs it: done at once if the weapons
/// are already as asked; else the draw or sheathing clip of its weapon style plays, the row 100 or 101 and, while
/// the combat state is set, 177 or 178, its weapons moving at the clip's events (`move_weapons`) and
/// the step's length the clip's (sub-action 48's, on the command's list). A creature with no such clip changes at once,
/// and plays its unarmed row 110 or 111 where it has one (`paragon_core::game::performing::draw_or_sheathe_step`).
pub(in crate::scripting) fn sheathing(
    world: &mut paragon_core::world::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    transitions: &mut ClipSet,
    rows: &mut PlayingRows,
    object: u32,
    command: &CommandData,
    now: f32,
) -> Option<f32> {
    let (was, combat_state) = world.creature(object).map_or(
        (false, paragon_core::game::combat::combat_data::CombatState::Out),
        |o| (o.combat.weapons_drawn(), o.combat.state()),
    );
    // 0x007A273A: flag 0 of its data and the combat state 1 end it at once.
    let flag0 = command.flags.first().copied().unwrap_or(false);
    let skipped = paragon_core::game::performing::stance_skipped(flag0, combat_state); // `IsInCombat`, CALL 0x007A2733
    if skipped {
        return None; // RET 0x007A298A
    }
    let drawn = paragon_core::game::performing::sheathing_drawn(command, was);
    // Done at once with the weapons as asked, or while the other half's overlay (108 for a draw, 109 for a sheathe) has
    // weight.
    let overlay = performer.upper.and(performer.drawing.map(|d| d.1));
    if paragon_core::game::performing::stance_already(drawn, was, overlay) {
        return None; // RET 0x007A298A
    }
    // CALL 0x007A2883
    play_stance(
        world,
        performer,
        player,
        transitions,
        rows,
        object,
        drawn,
        combat_state,
        now,
    )
}

/// Sub-action 48's change of stance (0x007A26E0): the drawn state set, and the draw or sheathing clip of its weapon
/// style begun, its length answered; none for a creature with no such clip.
pub(in crate::scripting) fn play_stance(
    world: &mut paragon_core::world::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    transitions: &mut ClipSet,
    rows: &mut PlayingRows,
    object: u32,
    drawn: bool,
    combat_state: paragon_core::game::combat::combat_data::CombatState,
    now: f32,
) -> Option<f32> {
    // `HasAnimation` (0x00694E70, 0x007A2893 and 0x007A2944): the clip cache holds a clip for each row the creature
    // has.
    let step = paragon_core::game::performing::draw_or_sheathe_step(drawn, combat_state, |row| {
        performer.clips.contains_key(&row)
    });
    // The row's own clip puts the temporary trees' removal at the back of the list (0x007A28CB).
    paragon_core::game::carry_out::queue_temporary_trees_removal(world, object, step);
    // CCCreature::Play (0x006AA7E0) calls 0x006A7F30 for rows 100 and 110 (1) and 101 and 111 (0).
    let play = |performer: &mut Performer,
                player: &mut AnimationPlayer,
                transitions: &mut ClipSet,
                rows: &mut PlayingRows,
                row: i32| {
        if paragon_core::game::performing::combat_trees_asked_by(row).is_some() {
            performer.stance_wanted = drawn;
        }
        let (node, seconds) = performer.clips.get(&row).copied()?;
        transitions.play(rows, player, row, node, BLEND);
        // The step's own sub-action 37 has its flag 3 set (0x007A26E0, `CDataArrays::SetFlag(3, 1)` on the row's and
        // the unarmed row's): its duration is `L - L * 20 / 100` in integer milliseconds (0x007A44AE..0x007A44C7,
        // 0x00694FE0), the clip's last fifth left to the animation's own end. Vanilla's quick draw (1.133 s clip) ends
        // its command 0.93 s in, Eluvian 2026-11-04.
        Some((paragon_core::game::performing::stance_step(seconds), row))
    };
    match step {
        paragon_core::game::performing::StanceStep::Clip(row) => {
            let (seconds, _) = play(performer, player, transitions, rows, row)?;
            // The hands follow the clip's events (`move_weapons`): each raises its own byte, and the figure hangs by
            // them.
            performer.drawing = Some((now, row, 0));
            Some(seconds)
        }
        paragon_core::game::performing::StanceStep::Hands { unarmed } => {
            // 0x007A28E8: both hands' bytes change at once, and no weapon is moved (`SetWeaponsDrawn(.., 0)`).
            if let Some(o) = world.creature_mut(object) {
                o.combat
                    .set_weapons_drawn(drawn, paragon_core::game::combat::combat_data::DrawnHand::Both);
            }
            if let Some(row) = unarmed {
                play(performer, player, transitions, rows, row).map(|(seconds, _)| seconds)
            } else {
                // 0x007A296D: `SetCombatTrees(!drawn)`.
                performer.stance_wanted = drawn;
                None
            }
        }
    }
}

/// `CSSubActionHandler::SetWeaponState` (0x007A4F90) with its overlay set, as `Drive` (0x007A8C20) calls it on its
/// first run: a `mode` of 0 does nothing, 2 sheathes, any other draws. With the weapons already as asked: nothing where
/// the movement controller's combat flag (`CCCreature` +0xB29, +0xF9 of the controller at +0xA30: `stance_wanted`)
/// already is, nothing where the creature has a weapon set (`CCCombatData` +0x1C, not `s_weaponSetNone`, -1), else the
/// combat trees follow (`SetCombatTrees` 0x006A7F30). With them not as asked, the overlay: row 108 or 109 on the upper
/// body at a 3.0 blend, no command, the weapons moving at its events; with no such clip the combat trees change at
/// once.
pub(crate) fn set_weapon_state(
    world: &paragon_core::world::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    object: u32,
    mode: i32,
    now: f32,
) {
    let Some(creature) = world.creature(object) else {
        return;
    };
    set_weapon_state_with(creature, performer, player, mode, |performer, player, wanted| {
        play_overlay_animation(world, performer, player, object, wanted, now);
    });
}

fn set_weapon_state_with(
    creature: &CreatureData,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    mode: i32,
    play_overlay: impl FnOnce(&mut Performer, &mut AnimationPlayer, bool),
) {
    // 0x007A4FBD: a mode of 0 returns; 0x007A4FC8: 2 sheathes.
    let Some(wanted) = paragon_core::game::performing::weapon_state_wanted(mode) else {
        return;
    };
    if creature.combat.weapons_drawn() != wanted {
        // The overlay path: the clip of row 108 or 109 where the creature has one (`HasAnimation`, 0x007A5002), played
        // over the legs unless `PlayOverlayAnimation` declines (`play_overlay`); the combat trees by
        // `overlay_path_trees` (0x007A5002, 0x007A502E, 0x007A5036). A declined overlay changes nothing.
        let in_combat = creature.combat.state().is_in_combat();
        let has_clip = performer
            .clips
            .contains_key(&paragon_core::game::performing::overlay_row(wanted));
        // The `PlayOverlayAnimation` call (0x007A5013, 3.0 blend, not forced) is the clip's play.
        if has_clip {
            play_overlay(performer, player, wanted);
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

/// The events of a draw or sheathing clip under way, raised as the clip reaches them
/// (`CCCreature::OnEquipAnimationEvent` 0x006AAC00 -> `HandleEquipAnimationEvent` 0x006A64B0): each sets its own hand's
/// drawn byte (`paragon_core::world::creature::drawn_weapons::equip_animation_event`; the left hand's EquipL comes
/// before the right's EquipR in a sword and shield's draw, the right's UnequipR first in its sheathe), and
/// `hang_weapons` hangs the models by the bytes.
///
/// The events update the object's hand bytes before a finished overlay decides whether to end its stance.
pub(in crate::scripting) fn move_weapons(
    clock: Option<Res<WorldClock>>,
    mut creatures: Query<(&Draws, &mut Performer)>,
    ids: Query<&ObjectId>,
    mut objects: Query<&mut CreatureData>,
) {
    let Some(clock) = clock else {
        return;
    };
    let now = clock.now as f32;
    for (draws, mut performer) in &mut creatures {
        let Some((began, row, fired)) = performer.drawing else {
            continue;
        };
        if ids.get(draws.0).is_err() {
            continue;
        }
        let length = performer.clips.get(&row).map_or(0.0, |c| c.1);
        let seen = now - began;
        let events = performer.events.get(&row).map_or(&[][..], Vec::as_slice);
        let due = paragon_core::game::performing::events_due(events, fired, seen);
        let playing = seen < length;
        if due.is_empty() && playing {
            continue;
        }
        let has_equip = due.iter().any(|&(_, id)| (3..=6).contains(&id));
        if has_equip && let Ok(mut creature) = objects.get_mut(draws.0) {
            for &(_, id) in due {
                paragon_core::world::creature::drawn_weapons::equip_animation_event(&mut creature, id);
            }
        }
        let fired = fired + due.len();
        performer.drawing = playing.then_some((began, row, fired));
        if performer.drawing.is_none() {
            let (state, unsheathed) = objects.get(draws.0).map_or(
                (paragon_core::game::combat::combat_data::CombatState::Out, false),
                |c| (c.combat.state(), c.combat.weapons_drawn()),
            );
            if paragon_core::game::performing::finished_animation_ends_stance(row, state, unsheathed) {
                performer.stance_wanted = false;
            }
        }
    }
}

/// A creature's weapon models hung by its hands' drawn bytes (`CCCombatData` +0x08 and +0x09): each model on its drawn
/// node when its hand's byte is set, else on its sheathed one (`HandleEquipAnimationEvent`'s `AttachWeaponPart`
/// 0x006A1350, which every change of a byte but the no-clip sheathing's goes with). The bytes change at the events of a
/// draw or sheathing clip (`move_weapons`), at an equip (`refresh_wielded_weapons`) and at the creature's load, so a
/// figure built or redrawn is hung by them too. A cut that acts the creature hangs them itself (cutscene.rs
/// `drive_weapons`) and by the bytes when it lets go.
pub(in crate::scripting) fn hang_weapons(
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
    use crate::creature::figure::fixture::{Drawn, change_shape, dangling, draw};
    use crate::scripting::commands::stance;
    use crate::scripting::performer::combat_moves::additive_animations;
    use crate::scripting::performer::mode_trees::apply_mode_trees;
    use crate::scripting::performer::tests_support::{creature, hands, set};
    use crate::world::level::Weapons;
    use bevy::platform::collections::HashMap;
    use paragon_core::animation::play::RowPlay;
    use paragon_core::game::combat::combat_data::DrawnHand;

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
        app.add_message::<RowPlay>().add_systems(Update, systems);
        let (entity, id) = creature(&mut app);
        if turn {
            app.insert_resource(crate::scripting::world_pass::PassCreature {
                id,
                entity: Some(entity),
                ..Default::default()
            });
        }
        (app, entity, id)
    }

    /// `SetWeaponState(1, overlay 1)` on the creature, as `ApproachRanged` asks it: a draw on the move.
    fn draw_on_the_move(app: &mut App, entity: Entity, id: u32) {
        let world = app.world_mut();
        let object = world
            .resource::<paragon_core::world::state::object_table::Objects>()
            .entity(id)
            .unwrap();
        let mut performer = std::mem::replace(
            &mut *world.get_mut::<Performer>(entity).unwrap(),
            Performer::new(AnimationNodeIndex::new(1), HashMap::default()),
        );
        let mut player = std::mem::take(&mut *world.get_mut::<AnimationPlayer>(entity).unwrap());
        let creature = world.get::<CreatureData>(object).unwrap();
        let drawn = creature.combat.weapons_drawn();
        set_weapon_state_with(creature, &mut performer, &mut player, 1, |performer, player, wanted| {
            crate::scripting::performer::combat_moves::play_overlay_for_weapons(performer, player, drawn, wanted, 0.0);
        });
        *world.get_mut::<Performer>(entity).unwrap() = performer;
        *world.get_mut::<AnimationPlayer>(entity).unwrap() = player;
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
        draw_on_the_move(&mut app, entity, id);
        app.update();
        assert_eq!(speed(&app), 4.66, "the draw switches to the combat set");
        // EquipR and EquipL raise the hands' bytes 0.2 s in, and `UpdateWeaponTrees` (0x006A56B0) moves the trees (the
        // host's `apply_mode_trees`); the frames after, and the clip's end, take nothing back: it writes no combat
        // flag.
        {
            let mut creature = creature_data(&mut app, id);
            for event in [3, 4] {
                paragon_core::world::creature::drawn_weapons::equip_animation_event(&mut creature, event);
            }
        }
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(speed(&app), 4.66, "the combat set holds with the weapons drawn");
    }

    /// #444: a draw on the move (`SetWeaponState` 0x007A4F90 with its overlay set, a staff's row 108, whose EquipR is
    /// at 0.2 s and BlendStart at 0.23) sets the main hand's drawn byte at that event and nothing takes it back through
    /// the clip's end and after: the byte is written by `UpdateWeaponTrees` (0x006A56B0, at the events 3 to 6,
    /// `RefreshWieldedWeapons` and `BuildModel`) and by `DrawOrSheathe`'s clipless change (0x007A28E8) alone (the three
    /// callers of `SetWeaponsDrawn` 0x007C33D0), and a draw on the move is neither's again.
    #[test]
    fn a_draw_on_the_move_keeps_the_main_hand_drawn_through_the_clips_end() {
        for combat in [0, 1] {
            let (mut app, entity, id) = creature_app(
                (
                    stance,
                    move_weapons,
                    hang_weapons,
                    apply_mode_trees,
                    additive_animations,
                )
                    .chain(),
                true,
            );
            set(&mut app, id, "combat_state", combat);
            {
                let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
                performer.clips.insert(108, (AnimationNodeIndex::new(2), 1.0));
                // mh_c.stf_o_ent.evt: EquipR at 0.2 s and BlendStart (11) at 0.23 s.
                performer.events.insert(108, vec![(0.2, 3), (0.23, 11)]);
                // The equip overlay is an override clip: PlayOverlayAnimation (0x00696B50) plays no other.
                performer.kinds.insert(
                    AnimationNodeIndex::new(2),
                    paragon_core::animation::clip_set::Sampling::Override,
                );
                performer.walk = Some((AnimationNodeIndex::new(3), 1.0));
            }
            hands(&mut app, id, false);
            app.update();
            let main_hand = |app: &App| creature_data_ref(app, id).combat.main_hand_drawn();
            draw_on_the_move(&mut app, entity, id);
            // Frames of a tenth of a second to well past the clip's end.
            for frame in 1..=20 {
                app.world_mut().resource_mut::<WorldClock>().now = f64::from(frame) * 0.1;
                app.update();
                if frame >= 3 {
                    assert!(
                        main_hand(&app),
                        "combat {combat}: the byte is set from EquipR on, lost at frame {frame}"
                    );
                }
            }
        }
    }

    /// A weapon's draw clip under way (its events at 0 and 0.5 s of a 1 s clip) when the shape changes: the events that
    /// come after find the new figure's list, or none.
    #[test]
    fn a_draw_under_way_goes_on_through_a_shape_change() {
        let (mut app, entity, _) = creature_app((move_weapons, hang_weapons).chain(), false);
        let drawn = draw(app.world_mut(), entity, true);
        {
            let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
            performer.clips.insert(101, (AnimationNodeIndex::new(2), 1.0));
            performer.events.insert(101, vec![(0.0, 3), (0.5, 5)]);
            performer.drawing = Some((0.0, 101, 0));
        }
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0]);
        let drawn = change_shape(app.world_mut(), entity, true);
        app.world_mut().resource_mut::<WorldClock>().advance(1.0);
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
        let (mut app, entity, id) = creature_app((move_weapons, hang_weapons).chain(), false);
        let drawn = draw(app.world_mut(), entity, true);
        let shield = add_shield(&mut app, &drawn);
        set(&mut app, id, "weapon_record", 1);
        {
            let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
            performer.clips.insert(100, (AnimationNodeIndex::new(2), 1.133));
            performer.events.insert(100, vec![(0.30, 4), (0.63, 3)]);
            performer.drawing = Some((0.0, 100, 0));
        }
        let parents = |app: &App| {
            (
                app.world().get::<ChildOf>(drawn.holders[0]).unwrap().parent(),
                app.world().get::<ChildOf>(shield).unwrap().parent(),
            )
        };
        let counted = |app: &App| creature_data_ref(app, id).combat.weapons_drawn();
        app.world_mut().resource_mut::<WorldClock>().advance(0.4);
        app.update();
        assert_eq!(parents(&app), (drawn.bones[1], drawn.bones[0]), "the shield first");
        assert!(!counted(&app));
        app.world_mut().resource_mut::<WorldClock>().advance(0.7);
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
    fn move_weapons_does_not_dirty_creature_data_without_equip_events() {
        let (mut app, entity, id) = creature_app(move_weapons, false);
        {
            let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
            performer.clips.insert(108, (AnimationNodeIndex::new(2), 1.0));
            performer.events.insert(108, vec![(0.23, 11)]);
            performer.drawing = Some((0.0, 108, 0));
        }
        app.update();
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
        app.world_mut().resource_mut::<WorldClock>().now = 0.5;
        app.update();
        assert_eq!(
            app.world()
                .entity(object_entity)
                .get_ref::<CreatureData>()
                .unwrap()
                .last_changed(),
            tick_before
        );
        // Finish the clip with no remaining events.
        app.world_mut().resource_mut::<WorldClock>().now = 1.5;
        app.update();
        assert_eq!(
            app.world()
                .entity(object_entity)
                .get_ref::<CreatureData>()
                .unwrap()
                .last_changed(),
            tick_before
        );
        assert!(app.world().get::<Performer>(entity).unwrap().drawing.is_none());
    }
}
