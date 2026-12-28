//! Install the scripting systems at their places in the game's frame.

use super::client_options::client_options;
#[cfg(feature = "gui")]
use super::client_options::tutorial_option;
use super::clocks::{game_time_scale, step_animation};
use super::dispatch::ensure_script_host;
use super::trace::log_notes;
use super::{
    ScriptCache, ScriptTrace, abilities, ambient, body_overlay, chargen, commands, death, objects, performer, rules,
    scene_model, world_pass,
};
use abilities::abilities_frame;
use ambient::hero_at_camera;
use bevy::prelude::*;
use chargen::new_game;
use commands::{
    active_wanted, carry_out, clear_paths, hard_stops, setup_movement_paths, show_active, stance, sync_stances,
    test_move,
};
use death::{corpse_fades, death_hooks, death_noticed, die, die_needed, fade_corpses};
use paragon_core::app::host_orders::HostOrders;
use paragon_core::world::World;
use performer::effects::effect_poses;
use performer::{
    clips::fetch_clips, combat_moves::additive_animations, level_of_detail::lod_bands, level_of_detail::scene_fades,
    mode_trees::apply_cast_trees, mode_trees::apply_mode_trees, places::draw_pass_creature_place, places::draw_places,
    places::mark_named_nodes, places::placed_drawings, places::places_to_world, play_rows::animation_requests,
    play_rows::freeze_statues, play_rows::give_kept_rows, play_rows::idle_twitch, play_rows::play_rows,
    play_rows::show_played, play_rows::start_rows, play_rows::statues, stepping::trace_clips, weapons::hang_weapons,
};

/// [`show_active`] with the reading of the rules it is piped from (`active_wanted`): a piped system is named by a set,
/// as a system with an input or an output is no set of its own.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ShowActiveSet;

/// Flush corpse restoration and cache invalidation before the scene applies its alpha.
pub(super) fn model_fades() -> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::ScheduleSystem> {
    (corpse_fades.pipe(fade_corpses), scene_model::scene_model).chain()
}

/// The tree orders waiting on the creature whose turn it is, carried out before its command step: the exe changes a
/// body's trees inside the call that asks (`CCCreature::ApplyAnimationTree` 0x006B5B30 from a script or an ability,
/// `UpdateWeaponTrees` 0x006A56B0 from a clip's equip event in the client pass), so the step that follows in the same
/// frame measures its rows (`AnimationStepLength` 0x006957A0) and plays them over the changed list, and the replay of
/// a removed tree's row (`CCCreature::Play` at blend -2.0) comes before the step's own play, not over it. The orders
/// are [`apply_cast_trees`]'s to carry out; the pass after the world's frame ([`apply_mode_trees`]) takes what the
/// steps themselves asked and the creatures that had no turn.
fn turn_trees(world: &mut bevy::ecs::world::World) {
    let Some(entity) = world
        .get_resource::<world_pass::PassCreature>()
        .and_then(|pass| pass.entity)
    else {
        return;
    };
    world
        .run_system_cached_with(apply_cast_trees, entity)
        .expect("the turn's drawing can apply its animation trees");
}

pub struct ScriptPlugin;

impl Plugin for ScriptPlugin {
    fn build(&self, app: &mut App) {
        // The rules' world is the app's own: its object table and state installed here, its module, party and hero made
        // (a world moved in before, a test's, is kept).
        if !rules::has_rules(app.world()) {
            World::install(app.world_mut());
        }
        crate::save::saving::register(app);
        let trace_enabled = cfg!(feature = "remote")
            || crate::settings::Settings::in_world(app.world())
                .diagnostics
                .script_trace;
        if !app.world().contains_resource::<ScriptTrace>() {
            app.insert_resource(ScriptTrace::new(trace_enabled));
        }
        app.add_observer(objects::mark_gone)
            .add_observer(death_noticed)
            .init_resource::<ScriptCache>()
            .init_resource::<HostOrders>()
            .init_resource::<crate::creature::character::HeroMorphs>()
            .init_resource::<performer::play_rows::LoopingRows>()
            .init_resource::<performer::play_rows::Shown>()
            .add_systems(PreStartup, ensure_script_host)
            .add_systems(First, ensure_script_host)
            .add_systems(First, crate::frame::follow_pause.before(bevy::time::TimeSystems))
            .add_message::<crate::audio::creature_sound::ProjectileSound>()
            .add_message::<crate::audio::creature_sound::StopAllSounds>()
            // The rows the app asks played on the bodies (`play_rows`), what every play handed the bodies' animation
            // bases (`show_played`), and what a sync effect's removal left the body to do.
            .add_message::<paragon_core::animation::play::RowPlay>()
            .add_message::<paragon_core::animation::play::Played>()
            .add_message::<paragon_core::animation::body_trees::BodyTreeEvent>()
            .add_message::<paragon_core::game::effects::sync_pair::Released>()
            // What the rules ask of a creature's walker, carried out after the deaths (`clear_paths`, `hard_stops`,
            // `setup_movement_paths`).
            .add_message::<paragon_core::world::state::movement_controller::PathCleared>()
            .add_message::<paragon_core::world::state::movement_controller::HardStopped>()
            .add_message::<paragon_core::world::state::movement_controller::MovementPathSetUp>()
            // The objects a script placed, whose drawings are put there at once, a cut's actor's too
            // (`placed_drawings`).
            .add_message::<paragon_core::world::state::movement_controller::Placed>()
            // A statue's change, a script's additive animation and a release from a scene, each read where it was
            // taken.
            .add_message::<paragon_core::world::creature::setters::StatueChange>()
            .add_message::<paragon_core::animation::play::AdditivePlay>()
            .add_message::<paragon_core::conversation::scene_objects::ReleasePlay>()
            // The band pass asked at once, read by the pass at `LodManager::Update`'s point every frame.
            .add_message::<paragon_core::game::performing::BandPassAsked>()
            .add_systems(
                Update,
                (
                    client_options,
                    hero_at_camera
                        .in_set(crate::frame::WorldLiveSet)
                        .run_if(super::ambient::not_loading),
                    new_game.run_if(chargen::new_game_due),
                    // The poses as last drawn, for the world's frame to read. Read after it, they would reach the next
                    // one a draw late, and the look-at would never settle (#642).
                    places_to_world,
                    // The world's frame: core's walk, the app's parts at their places (world_pass.rs).
                    world_pass::world_frame,
                    log_notes,
                    effect_poses,
                    play_rows,
                    show_played,
                    sync_stances,
                    die.run_if(die_needed),
                    // The drawings put where the world's frame left their objects, those a script placed first (a cut's
                    // actor's among them).
                    placed_drawings,
                    draw_places,
                    crate::save::capture::save_slots::autosave,
                    crate::save::capture::save_slots::post_campaign_save,
                )
                    .chain()
                    .in_set(crate::frame::WorldPassSet),
            )
            .add_systems(
                Update,
                (
                    mark_named_nodes.before(places_to_world),
                    // A restored creature's saved looping row is its load's, before the world's frame resumes its
                    // commands; a row kept while a creature was not drawn is given to its drawing first.
                    (give_kept_rows, start_rows).chain().before(world_pass::world_frame),
                    statues.after(world_pass::world_frame).before(play_rows),
                    freeze_statues.after(show_played),
                    // What the script world asked of the host: the modes' blend trees, a simulated death's hooks and
                    // the physics let go. Stop locomotion before restoring a loaded corpse's clip.
                    apply_mode_trees.after(world_pass::world_frame).before(play_rows),
                    death_hooks.after(world_pass::world_frame).before(die),
                    (clear_paths, hard_stops, setup_movement_paths).chain().after(die),
                )
                    .in_set(crate::frame::WorldPassSet),
            )
            // The combat trees switch where the combat state changes (`SetCombatState`'s enter calls `SetCombatTrees`
            // 0x006A7F30 at once, 0x006ABA40), before this frame's commands begin: a move that begins in the frame the
            // state turns would otherwise start under the exploring trees, with a start clip that sets the speed at
            // once (a hurlock's approach, #375). A creature's turn: the twitch at its place (the ambient branch's or
            // the statue block's), the host's part of the statue block (the party's update, movement/follow.rs), and
            // its command step, each acting on the creature whose turn it is. Its combat trees switch before its step
            // begins (`SetCombatState`'s enter calls `SetCombatTrees` 0x006A7F30 at once, 0x006ABA40): a move that
            // begins in the frame the state turns would otherwise start under the exploring trees, with a start clip
            // that sets the speed at once (a hurlock's approach, #375).
            // The client pass's parts the app holds (`ClientAIMaster::Update` 0x0064A2D0): each object's `UpdateFade`
            // before its slot 0x160 (0x0064A44C), removals deferred until the gate takes its turns, then the projectiles'
            // flight (`CProjectileManager::Update` 0x00679D20). The blocked tick, the head of slot 0x160's
            // `UpdateMovement` (`carry_out_frame`), is the walk plugin's, chained before the walk (movement/walk.rs).
            .add_systems(
                world_pass::ClientPass,
                (
                    scene_fades.before(crate::creature::update_gate::UpdateGateSet),
                    // Final feet are available after root motion. The event drain and every
                    // command step that follows the client pass must see them on the grid.
                    crate::movement::creature_stamps::sync.after(crate::creature::root_motion::RootMotionSet),
                ),
            )
            .init_resource::<abilities::ProjectileShapes>()
            .add_systems(
                world_pass::ClientProjectiles,
                (abilities::read_projectile_shapes, abilities_frame).chain(),
            )
            .insert_resource(world_pass::direct_host())
            .add_schedule(world_pass::schedule(world_pass::CreatureTwitch))
            .add_schedule(world_pass::schedule(world_pass::CreatureStatue))
            .add_schedule(world_pass::schedule(world_pass::CreatureStep))
            .add_systems(world_pass::CreatureTwitch, idle_twitch)
            .add_systems(
                world_pass::CreatureStep,
                (
                    statues,
                    stance,
                    // The trees asked of this creature since its last turn are on its body before its step measures
                    // or plays a row (`turn_trees`).
                    turn_trees,
                    // The creature's drawing put where its place is before its step (a script's place, #417); the step
                    // itself reads the rules' place. Pending movement clears/stops/LOD updates emitted during earlier
                    // steps of this frame drain before `carry_out` so they never clobber a walk started here.
                    // Placeable door blocking syncs before `carry_out` so doors opened earlier in the same world pass
                    // update PhysX blocking before subsequent creatures step (`UpdateDoorCollision` 0x0074E850 ->
                    // `SetCollisionBlocking` 0x0074D350).
                    draw_pass_creature_place,
                    clear_paths,
                    hard_stops,
                    setup_movement_paths,
                    fetch_clips,
                    crate::movement::ground::placeable_blocking,
                    carry_out,
                    performer::effects::begin_effect_command,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    // PARAGON_MOVE queues its order for the next frame's head.
                    test_move
                        .after(crate::frame::WorldPassSet)
                        .before(crate::frame::ModeUpdateSet),
                    // The requests the pass queued are run in its frame (`CCObject::UpdateMovement` 0x00697C90).
                    animation_requests
                        .after(crate::frame::WorldPassSet)
                        .before(crate::frame::ModeUpdateSet),
                    hang_weapons
                        .in_set(crate::frame::WorldPassSet)
                        .after(world_pass::world_frame),
                    additive_animations
                        .after(crate::frame::WorldPassSet)
                        .before(crate::frame::ModeUpdateSet),
                    body_overlay::overlay
                        .after(crate::frame::WorldPassSet)
                        .before(crate::frame::ModeUpdateSet),
                    // Apply model fades after `ModeUpdateSet` (`lod_bands`) so objects shown by
                    // `LodManager::PutInBand` (e.g. distant party members jumping back into range)
                    // write their initial fade-in opacity before `PostUpdate::show_active` reveals them.
                    model_fades()
                        .in_set(crate::frame::WorldLiveSet)
                        .after(crate::frame::ModeUpdateSet)
                        .before(crate::frame::InterfaceUpdateSet),
                    // FrameUpdate's tail (0x005D7560), after the mode's update, whose clip events (the game speed) are
                    // read first: the scale of the frame, before `FrameStep`; and `LodManager::Update` (0x00619060)
                    // after the camera's update.
                    game_time_scale
                        .after(crate::frame::ModeUpdateSet)
                        .before(crate::frame::FrameStepSet),
                    lod_bands
                        .in_set(crate::frame::ModeUpdateSet)
                        // The cut's deferred timeline step supplies this frame's camera origin.
                        .after(crate::conversation::cutscene::CutsceneStepSet)
                        .after(crate::camera::CameraUpdateSet),
                    #[cfg(feature = "gui")]
                    // Read back the training seen this frame and hand the option to the next world pass.
                    tutorial_option.in_set(crate::frame::InterfacePhase::PostDrive),
                ),
            )
            // A destroyed object's drawing goes at the end of the frame of its destroy, before a transition's or a
            // load's routine makes the next area's.
            .add_systems(Last, objects::despawn_gone.in_set(crate::frame::LastPhase::Despawn))
            // `FrameStep` (0x004025C0): the animation manager's update after the frame clock's.
            .add_systems(
                Update,
                step_animation
                    .in_set(crate::frame::FrameStepSet)
                    .after(crate::frame::frame_step),
            )
            // Done can deactivate an actor. Apply that and Update's CutHidden before the pose gate
            // reads visibility so a newly visible actor gets its bones back on the first frame.
            .configure_sets(
                PostUpdate,
                ShowActiveSet
                    .after(crate::creature::clipset::advance)
                    .before(crate::creature::pose_gate::gate_poses)
                    .before(TransformSystems::Propagate)
                    .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
            )
            .add_systems(
                PostUpdate,
                (
                    // Apply the body overlay after the clip set's weights and before Bevy samples the pose.
                    body_overlay::step_weight
                        .after(crate::creature::clipset::advance)
                        .before(bevy::animation::advance_animations)
                        .in_set(bevy::app::AnimationSystems),
                    active_wanted.pipe(show_active).in_set(ShowActiveSet),
                ),
            );
        if crate::settings::Settings::in_world(app.world()).diagnostics.anim_trace {
            app.add_systems(Update, trace_clips);
        }
    }
}

#[cfg(test)]
impl ScriptPlugin {
    pub(crate) fn step_animation_system() -> std::any::TypeId {
        IntoSystem::into_system(step_animation).system_type()
    }
    pub(crate) fn lod_bands_system() -> std::any::TypeId {
        IntoSystem::into_system(lod_bands).system_type()
    }
}

#[cfg(test)]
mod tests {
    use super::turn_trees;
    use crate::creature::clipset::ClipSet;
    use crate::scripting::performer::Performer;
    use crate::scripting::rules::{rules, rules_into, rules_mut};
    use crate::scripting::world_pass::{CreatureStep, PassCreature, schedule};
    use bevy::prelude::*;
    use paragon_core::animation::trees::APPLY;
    use paragon_core::world::state::object::ObjectType;

    /// The world's frame shall read the poses as last drawn: read after it, they reach the look-at a draw behind the
    /// head's own turn, and the head swings about its target for good (#642).
    #[test]
    fn the_poses_are_read_before_the_worlds_frame() {
        let mut app = App::new();
        app.add_plugins((crate::frame::FrameOrderPlugin, crate::scripting::ScriptPlugin));
        let [poses, frame] = app.world_mut().schedule_scope(Update, |world, schedule| {
            schedule.initialize(world).unwrap();
            [
                IntoSystem::into_system(super::places_to_world).system_type(),
                IntoSystem::into_system(super::world_pass::world_frame).system_type(),
            ]
            .map(|wanted| {
                let mut systems = schedule.systems().unwrap();
                systems.position(|(_, s)| s.system_type() == wanted).unwrap()
            })
        });
        assert!(poses < frame, "the poses at {poses}, the world's frame at {frame}");
    }

    /// Fixture: the tree a script asks of the creature before its turn.
    const ASKED_TREE: &str = "shieldwall";

    /// Whether the creature's body had the asked tree when the system after `turn_trees` ran, where a step's
    /// `fetch_clips` and `carry_out` run.
    #[derive(Resource, Default)]
    struct OnBodyAtStep(Option<bool>);

    fn body_has_tree(world: &World, id: u32) -> bool {
        rules(world)
            .playing_rows(id)
            .is_some_and(|rows| rows.trees().index_of(ASKED_TREE).is_some())
    }

    /// An app whose `CreatureStep` is `turn_trees` and a reading of the body after it, and a drawn creature.
    fn app_with_creature() -> (App, Entity, u32) {
        let mut app = App::new();
        rules_into(app.world_mut(), default());
        let id = {
            let w = rules_mut(app.world_mut());
            let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
            w.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO)
        };
        let drawing = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            id,
            (
                Performer::new(AnimationNodeIndex::new(1), default()),
                crate::world::level::Walker::default(),
                AnimationPlayer::default(),
                ClipSet::new(),
                Transform::IDENTITY,
            ),
        );
        app.init_resource::<OnBodyAtStep>()
            .add_schedule(schedule(CreatureStep))
            .add_systems(
                CreatureStep,
                (turn_trees, move |world: &mut World| {
                    let has = body_has_tree(world, id);
                    world.resource_mut::<OnBodyAtStep>().0 = Some(has);
                })
                    .chain(),
            );
        (app, drawing, id)
    }

    fn turn_of(id: u32, entity: Option<Entity>) -> PassCreature {
        PassCreature {
            id,
            entity,
            turn: paragon_core::frame::Turn {
                id,
                ..Default::default()
            },
        }
    }

    /// When a tree is asked of a creature before its turn in a frame, the creature's body shall hold the tree before
    /// its command step of that frame runs, and the order shall be taken. [CCCreature::ApplyAnimationTree 0x006B5B30
    /// changes the base's list inside the call; RunCurrentCommand 0x0073CB60 runs after it]
    #[test]
    fn a_tree_asked_before_a_creatures_turn_is_on_its_body_when_its_step_runs() {
        let (mut app, drawing, id) = app_with_creature();
        rules_mut(app.world_mut()).apply_animation_tree(id, APPLY, ASKED_TREE, false);
        assert!(!body_has_tree(app.world(), id), "the order waits for the host");
        app.world_mut().insert_resource(turn_of(id, Some(drawing)));
        app.world_mut().run_schedule(CreatureStep);
        assert_eq!(app.world().resource::<OnBodyAtStep>().0, Some(true));
        assert!(rules(app.world()).creature(id).unwrap().tree_orders.is_empty());
    }

    /// While the creature whose turn it is has no drawing, its step shall leave its tree orders waiting: a body with
    /// no figure has no list to change, and the pass after the world's frame decides what becomes of them.
    #[test]
    fn a_turn_with_no_drawing_leaves_the_orders_waiting() {
        let (mut app, _, id) = app_with_creature();
        rules_mut(app.world_mut()).apply_animation_tree(id, APPLY, ASKED_TREE, false);
        app.world_mut().insert_resource(turn_of(id, None));
        app.world_mut().run_schedule(CreatureStep);
        assert_eq!(app.world().resource::<OnBodyAtStep>().0, Some(false));
        assert_eq!(rules(app.world()).creature(id).unwrap().tree_orders.len(), 1);
    }

    /// `model_fades()` (`scene_model`) must run after `lod_bands` (`ModeUpdateSet`) so that a hidden
    /// creature whose fade-out reset its materials to opaque `1.0` receives its initial fade-in alpha
    /// on the very frame `LodManager::PutInBand` calls `SetVisible(true)`, before `PostUpdate::show_active`
    /// flips `Visibility::Hidden` to `Visibility::Inherited`.
    /// [CCObject::SetVisible 0x0069A950 -> AddToScene + SetVisibilityTarget(1) + UpdateFade;
    /// AnimBase::RemoveFromScene 0x00A5D980 leaves opacity at 0.0 while out of scene.]
    #[test]
    fn lod_show_applies_initial_fade_alpha_on_first_visible_frame() {
        use crate::render::material::{character::DaoCharacter, static_mesh::DaoStatic};
        use crate::render::material_fade::{CameraFaded, tests::character_material};
        use crate::render::render_path::{PathCamera, PathMaterials, Vanilla};
        use crate::render::shadow::FadeoutObject;
        use paragon_core::game::party::selection::set_selection;
        use paragon_core::world::objects::scene::Scene;
        use std::time::Duration;

        // 1. Schedule order check against the real ScriptPlugin graph.
        let mut ordered = App::new();
        ordered.add_plugins((crate::frame::FrameOrderPlugin, crate::scripting::ScriptPlugin));
        let [lod, scene] = ordered.world_mut().schedule_scope(Update, |world, schedule| {
            schedule.initialize(world).unwrap();
            [
                IntoSystem::into_system(super::lod_bands).system_type(),
                IntoSystem::into_system(super::scene_model::scene_model).system_type(),
            ]
            .map(|wanted| {
                let mut systems = schedule.systems().unwrap();
                systems.position(|(_, s)| s.system_type() == wanted).unwrap()
            })
        });
        assert!(lod < scene, "lod_bands at {lod}, scene_model at {scene}");

        // 2. End-to-end single-frame check: hidden creature jumps into range -> first visible frame is faded, not 1.0.
        let index = paragon_assets::Index::build(&std::env::temp_dir().join("lod-fade-first-frame"), None, None)
            .expect("empty index");
        let mut made = paragon_core::world::World::default();
        let area = made.add(ObjectType::Area, "a", "a", made.module(), default());
        let hero = made.add(ObjectType::Creature, "hero", "hero", area, default());
        set_selection(&mut made, hero, false);
        let follower = made.add(ObjectType::Creature, "follower", "follower", area, default());
        {
            let m = made.model_state_mut(follower).unwrap();
            m.scene = Scene::gone();
            m.shown_in_room = true;
        }

        let mut app = App::new();
        app.add_plugins(crate::frame::FrameOrderPlugin)
            .init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<crate::world::rooms::RoomVisibility>()
            .insert_resource(crate::world::level::Install(index.into()))
            .add_message::<paragon_core::game::performing::BandPassAsked>()
            .add_systems(
                Update,
                (
                    super::lod_bands.in_set(crate::frame::ModeUpdateSet),
                    super::model_fades()
                        .in_set(crate::frame::WorldLiveSet)
                        .after(crate::frame::ModeUpdateSet)
                        .before(crate::frame::InterfaceUpdateSet),
                ),
            )
            .add_systems(PostUpdate, super::active_wanted.pipe(super::show_active));
        rules_into(app.world_mut(), made);

        let mut real = Time::<Real>::default();
        real.advance_by(Duration::from_millis(16));
        app.insert_resource(real);
        app.world_mut()
            .resource_mut::<Time<crate::frame::Frame>>()
            .advance_by(Duration::from_millis(16));

        app.world_mut().spawn((PathCamera, Transform::IDENTITY));
        let original = character_material(app.world_mut(), 1.0, Vec4::ZERO);
        let drawing = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            follower,
            (Transform::IDENTITY, Visibility::Hidden),
        );
        let mesh = app
            .world_mut()
            .spawn((ChildOf(drawing), PathMaterials::new(Vanilla::Character(original), None)))
            .id();

        app.update();

        assert_eq!(
            *app.world().get::<Visibility>(drawing).unwrap(),
            Visibility::Inherited,
            "creature should become visible on the frame LodManager shows it"
        );
        let Vanilla::Character(handle) = &app.world().get::<PathMaterials>(mesh).unwrap().vanilla else {
            panic!("character material");
        };
        let mat = app.world().resource::<Assets<DaoCharacter>>().get(handle).unwrap();
        assert!(
            mat.params.misc.x > 0.0 && mat.params.misc.x < 0.1,
            "first visible frame must start faded in (~0.032), not opaque 1.0; got {}",
            mat.params.misc.x
        );
        assert!(mat.state.blend.is_some(), "first visible frame must be alpha-blended");
        assert!(app.world().get::<CameraFaded>(mesh).is_some());
        assert!(app.world().get::<FadeoutObject>(mesh).is_some());
    }
}
