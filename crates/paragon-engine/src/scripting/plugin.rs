//! Install the scripting systems at their places in the game's frame.

use super::client_options::client_options;
#[cfg(feature = "gui")]
use super::client_options::tutorial_option;
use super::clocks::{game_time_scale, step_animation};
use super::dispatch::ensure_script_host;
use super::idle_countdown::{TwitchNeedsRules, tick_idle_countdown, twitch_needs_rules};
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
    active_wanted, carry_out, clear_paths, hard_stops, setup_movement_paths, show_active, stance, test_move,
};
use death::{controller_off, corpse_fades, death_hooks, death_noticed, death_restarted, die, die_needed, fade_corpses};
use paragon_core::app::host_orders::HostOrders;
use paragon_core::world::World;
use performer::effects::effect_poses;
use performer::{
    clips::fetch_clips, combat_moves::additive_animations, combat_moves::evade, level_of_detail::lod_bands,
    level_of_detail::scene_fades, mode_trees::appear_clips, mode_trees::apply_mode_trees,
    places::draw_pass_creature_place, places::draw_places, places::mark_named_nodes, places::places_to_world,
    places::teleport_drawings, play_rows::PlayRow, play_rows::animation_requests, play_rows::freeze_statues,
    play_rows::give_kept_rows, play_rows::idle_twitch, play_rows::play_rows, play_rows::saved_animations,
    play_rows::start_rows, play_rows::statues, stepping::trace_clips, weapons::hang_weapons, weapons::move_weapons,
};

/// [`show_active`] with the reading of the rules it is piped from (`active_wanted`): a piped system is named by a set,
/// as a system with an input or an output is no set of its own.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ShowActiveSet;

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
            .add_observer(death_restarted)
            .init_resource::<ScriptCache>()
            .init_resource::<HostOrders>()
            .init_resource::<crate::frame::ClockHolds>()
            .init_resource::<crate::creature::character::HeroMorphs>()
            .init_resource::<performer::play_rows::LoopingRows>()
            .add_systems(PreStartup, ensure_script_host)
            .add_systems(First, ensure_script_host)
            .add_systems(First, crate::frame::follow_pause.before(bevy::time::TimeSystems))
            .add_message::<crate::audio::creature_sound::ProjectileSound>()
            .add_message::<crate::audio::creature_sound::StopAllSounds>()
            .add_message::<PlayRow>()
            .add_message::<performer::play_rows::PlayRowNow>()
            .add_message::<performer::play_rows::ReplayRow>()
            // The rows the rules tell the bodies to play at once, which `play_rows` reads with the app's own, the
            // appear clips and what a sync effect's removal left the body to do.
            .add_message::<paragon_core::animation::play::PausePlay>()
            .add_message::<paragon_core::animation::play::IdlePlay>()
            .add_message::<paragon_core::game::effects::suspend::EffectAnimationReplay>()
            .add_message::<paragon_core::animation::clip_events::ClipEventPlay>()
            .add_message::<paragon_core::animation::play::AppearClip>()
            .add_message::<paragon_core::game::effects::sync_pair::Released>()
            // What the rules ask of a creature's walker, carried out after the deaths (`clear_paths`, `hard_stops`,
            // `setup_movement_paths`).
            .add_message::<paragon_core::world::state::movement_controller::PathCleared>()
            .add_message::<paragon_core::world::state::movement_controller::HardStopped>()
            .add_message::<paragon_core::world::state::movement_controller::MovementPathSetUp>()
            // The objects a script placed, whose drawings are put there as a teleport, their emitters told
            // (`teleport_drawings`).
            .add_message::<paragon_core::world::state::movement_controller::Placed>()
            .add_message::<crate::render::vfx::PlaceTeleport>()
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
                    // The world's frame: core's walk, the app's parts at their places (world_pass.rs).
                    world_pass::world_frame,
                    log_notes,
                    evade,
                    effect_poses,
                    appear_clips,
                    play_rows,
                    die.run_if(die_needed),
                    // The drawings put where the world's frame left their objects, those a script placed as a teleport,
                    // before the poses are read from them.
                    teleport_drawings,
                    draw_places,
                    places_to_world,
                    crate::movement::creature_stamps::sync,
                    crate::save::capture::save_slots::autosave,
                    crate::save::capture::save_slots::post_campaign_save,
                    chargen::auto_level_party
                        .run_if(resource_exists::<crate::world::level::Install>)
                        .run_if(chargen::auto_level_requested),
                )
                    .chain()
                    .in_set(crate::frame::WorldPassSet),
            )
            .add_systems(
                Update,
                (
                    mark_named_nodes.before(places_to_world),
                    start_rows.before(play_rows).after(appear_clips),
                    // A restored creature's saved looping row is its load's, before the world's frame resumes its
                    // commands; a row kept while a creature was not drawn is given to its drawing first.
                    (
                        give_kept_rows,
                        saved_animations.run_if(resource_exists::<crate::world::level::Install>),
                    )
                        .chain()
                        .before(world_pass::world_frame),
                    statues.after(world_pass::world_frame).before(play_rows),
                    freeze_statues.after(play_rows),
                    // What the script world asked of the host: the modes' blend trees, a simulated death's hooks and
                    // the physics let go. `death_hooks` runs before `die` so its `hard_stop` does not wipe the death
                    // clip's root motion queued by `start_death`.
                    apply_mode_trees.after(world_pass::world_frame).before(play_rows),
                    death_hooks.after(world_pass::world_frame).before(die),
                    (controller_off, clear_paths, hard_stops, setup_movement_paths)
                        .chain()
                        .after(die)
                        .before(chargen::auto_level_party),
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
            // before its slot 0x160 (0x0064A44C), so the list the gate reads is this frame's; and last the projectiles'
            // flight (`CProjectileManager::Update` 0x00679D20). The blocked tick, the head of slot 0x160's
            // `UpdateMovement` (`carry_out_frame`), is the walk plugin's, chained before the walk (movement/walk.rs).
            .add_systems(
                world_pass::ClientPass,
                scene_fades.before(crate::creature::update_gate::UpdateGateSet),
            )
            .init_resource::<abilities::ProjectileShapes>()
            .add_systems(
                world_pass::ClientProjectiles,
                (
                    abilities::clear_failed_uses.run_if(abilities::failed_uses_waiting),
                    abilities::read_projectile_shapes,
                    abilities_frame,
                )
                    .chain(),
            )
            .add_schedule(world_pass::schedule(world_pass::CreatureTwitch))
            .add_schedule(world_pass::schedule(world_pass::CreatureStatue))
            .add_schedule(world_pass::schedule(world_pass::CreatureStep))
            .init_resource::<TwitchNeedsRules>()
            .add_systems(
                world_pass::CreatureTwitch,
                (tick_idle_countdown, idle_twitch.run_if(twitch_needs_rules)).chain(),
            )
            .add_systems(world_pass::CreatureStatue, abilities::tick_approach)
            .add_systems(
                world_pass::CreatureStep,
                (
                    statues,
                    stance,
                    // The creature's drawing put where its place is before its step (a script's place, #417); the step
                    // itself reads the rules' place.
                    draw_pass_creature_place,
                    fetch_clips,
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
                    // The pause's speed is drawn as the pause becomes the main clip (0x0069B478), the animation's.
                    // A draw's or a sheathing's clip events are handed out at the head of the client pass
                    // (`CCObject::DispatchAnimationEvents` 0x0069A600 to `OnEquipAnimationEvent` 0x006AAC00), before
                    // any creature's update of the frame.
                    move_weapons
                        .in_set(crate::frame::WorldPassSet)
                        .before(world_pass::world_frame),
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
                    (body_overlay::attach, body_overlay::overlay)
                        .chain()
                        .after(crate::frame::WorldPassSet)
                        .before(crate::frame::ModeUpdateSet),
                    corpse_fades
                        .pipe(fade_corpses)
                        .in_set(crate::frame::WorldLiveSet)
                        .after(crate::frame::WorldPassSet)
                        .before(crate::frame::ModeUpdateSet),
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
                    scene_model::scene_states
                        .pipe(scene_model::scene_model)
                        .in_set(crate::frame::WorldLiveSet)
                        .after(crate::frame::WorldPassSet)
                        .before(crate::frame::ModeUpdateSet),
                    #[cfg(feature = "gui")]
                    // Read back the training seen this frame and hand the option to the next world pass.
                    tutorial_option.in_set(crate::frame::InterfacePhase::PostDrive),
                ),
            )
            // A destroyed object's drawing goes at the end of the frame of its destroy, before a transition's or a
            // load's routine makes the next area's.
            .add_systems(
                Last,
                objects::despawn_gone
                    .in_set(crate::frame::LastPhase::Despawn)
                    .before(crate::world::transition::update_loading_mode),
            )
            // `FrameStep` (0x004025C0): the animation manager's update after the frame clock's.
            .add_systems(
                Update,
                step_animation
                    .in_set(crate::frame::FrameStepSet)
                    .after(crate::frame::frame_step),
            )
            // The overlay's weight stepped with the animation's update (`UpdateWeights` 0x00814340), before the clip
            // set weighs its clips. Object visibility (`show_active`) runs after `CameraSystems::Write` so both
            // cutscene `CutHidden` (written in `Update`) and dialogue `ShotHidden` (written by `line_camera` in
            // `PostUpdate`) take effect on Frame 0 before visibility propagation.
            .configure_sets(
                PostUpdate,
                ShowActiveSet
                    .after(crate::camera::CameraSystems::Write)
                    .before(TransformSystems::Propagate)
                    .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
            )
            .add_systems(
                PostUpdate,
                (
                    body_overlay::step_weight.before(crate::creature::clipset::advance),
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
