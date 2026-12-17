use super::lifetime::BLEND_RATE;
use super::*;

use crate::render::material::effects::DaoVfxMesh;
use paragon_core::rendering::emitter::tag;
use paragon_core::rendering::visual_effect::clip::PhaseClip;
use paragon_core::rendering::visual_effect::phases::Phase;

#[path = "channel_tests.rs"]
mod channel_tests;

/// SyncEffectToOwner (0x0079D580) takes the item model's translation and the item's own orientation.
#[test]
fn weapon_swing_preserves_item_effect_facing() {
    use paragon_core::rendering::visual_effect::ending::EffectObjects;
    use paragon_core::world::state::object::ObjectType;
    let mut app = App::new();
    let rules = paragon_core::world::World::install(app.world_mut());
    let item = rules.add(ObjectType::Item, "blade", "", rules.module(), default());
    app.add_systems(Update, follow_owners);
    let level = app
        .world_mut()
        .spawn((crate::world::level::LevelRoot, Transform::IDENTITY))
        .id();
    let model = app.world_mut().spawn((ChildOf(level), Transform::IDENTITY)).id();
    let root = app.world_mut().spawn((ChildOf(model), Transform::IDENTITY)).id();
    let mut fx = VisualEffect::bare(default(), model);
    fx.root = root;
    fx.objects = EffectObjects::create(item, false, None);
    fx.follows = Some(false);
    app.world_mut().spawn(fx);
    for turn in [Quat::IDENTITY, Quat::from_xyzw(0., 0., 1., 0.)] {
        let swing = Transform::from_xyz(2., 3., 4.).with_rotation(turn);
        app.world_mut().entity_mut(model).insert(swing);
        app.update();
        let placed = swing * *app.world().get::<Transform>(root).unwrap();
        assert_eq!(placed.translation, swing.translation);
        assert_eq!(placed.rotation * Vec3::Y, Vec3::Y);
    }
}

const CAST: Phase = Phase::Cast;
const IMPACT: Phase = Phase::Impact;
const DURATION: Phase = Phase::Duration;
const CESSATION: Phase = Phase::Cessation;
const DONE: Phase = Phase::Done;

/// The life of an effect of `asset` in `phase`: placed, then advanced as far (an effect whose tree lacks the phase
/// stops at the first it has past it); held, unstarted.
fn life_at(asset: &EffectAsset, phase: Phase, held: bool) -> EffectLife {
    let mut life = life_of(asset, held);
    if held {
        return life;
    }
    while life.phase() < phase {
        life.advance();
    }
    life
}

/// Holds the effect `entity` unstarted, as a held placement leaves it.
fn hold(world: &mut World, entity: Entity) {
    let mut effect = world.get_mut::<VisualEffect>(entity).expect("the effect");
    effect.life = life_of(&effect.asset, true);
}

fn clip(seconds: f32) -> PhaseClip {
    PhaseClip {
        length: seconds.max(1e-3),
        seconds,
        channels: Vec::new(),
        events: Vec::new(),
        sampling: Default::default(),
    }
}

fn asset(phases: [Option<PhaseClip>; 4]) -> EffectAsset {
    EffectAsset {
        phases,
        ..Default::default()
    }
}

/// A world with the animation clock and the effect meshes' `materials`, and an effect of `made` spawned and drawn
/// on an owner in it (`held`: its life made again, placed held or not). Answers the world and the effect's entity.
fn spawned(made: EffectAsset, materials: Assets<DaoVfxMesh>, held: Option<bool>) -> (World, Entity) {
    let mut ecs = World::new();
    ecs.insert_resource(Time::<crate::frame::Animation>::default());
    ecs.insert_resource(materials);
    let owner = ecs.spawn(Transform::IDENTITY).id();
    let level_root = ecs.spawn_empty().id();
    let mut meshes = Assets::<Mesh>::default();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    let entity = {
        let mut commands = Commands::new(&mut queue, &ecs);
        let mut effect = crate::render::vfx::start::spawn_effect(
            &mut commands,
            &mut meshes,
            Arc::new(made),
            owner,
            &[],
            level_root,
            None,
            1.0,
            None,
        );
        if let Some(held) = held {
            effect.life = life_of(&effect.asset, held);
        }
        spawn_visual(&mut commands, (), effect)
    };
    queue.apply(&mut ecs);
    (ecs, entity)
}

/// A cutscene actor drives burst events even on an effect without animation channels.
#[test]
fn cutscene_bursts_follow_each_action_once_and_skip_seeks() {
    let (mut ecs, entity) = placed([None, None, None, None], true);
    let actor = effect(&mut ecs, entity).owner;
    let file = "test.impa.ani".to_owned();
    {
        let mut state = effect(&mut ecs, entity);
        state.cutscene_actor = Some(actor);
        state.cutscene_clips.insert(file.clone(), Some(Arc::new(bursting(1.0))));
    }
    let mut sample = |action, time, sought| {
        ecs.entity_mut(actor).insert(CutsceneVfxDrive {
            clips: vec![CutsceneClipSample {
                action,
                time,
                sought,
                weight: 1.0,
                file: file.clone(),
            }],
        });
        run(&mut ecs, 0.02, 1);
        let mut state = effect(&mut ecs, entity);
        let armed = state.emitters[0].is_armed();
        state.emitters[0] = EmitterSim::bare(0, &paragon_core::rendering::emitter::blueprint::Emitter::default());
        armed
    };
    assert!(sample(0, 0.0, false));
    assert!(!sample(0, 0.0, false));
    assert!(!sample(0, 0.02, false));
    assert!(!sample(0, 0.02, false));
    assert!(!sample(0, 0.95, false));
    assert!(sample(0, 1.01, false));
    assert!(!sample(0, 1.0, true));
    assert!(sample(1, 0.03, false));
    assert!(!sample(2, 0.5, true));
    assert!(!sample(2, 0.6, false));
}

#[test]
fn cutscene_particles_step_on_their_animation_clock_while_the_world_is_held() {
    use paragon_core::physics::physics_scene::MAX_TIMESTEP;
    let (mut ecs, entity) = placed([None, None, None, None], true);
    let mut e = effect(&mut ecs, entity);
    e.step = MAX_TIMESTEP * 0.5;
    assert_eq!(e.particle_physics_seconds(0.0), 0.0);
    e.cutscene_actor = Some(e.owner);
    assert_eq!(e.particle_physics_seconds(0.0), 0.0);
    assert_eq!(e.particle_physics_seconds(0.0), MAX_TIMESTEP);
    e.step = 0.0;
    assert_eq!(e.particle_physics_seconds(MAX_TIMESTEP), 0.0);
    e.cutscene_actor = None;
    assert_eq!(e.particle_physics_seconds(MAX_TIMESTEP), MAX_TIMESTEP);
}

/// A clip of `seconds` with a burst event for every burst emitter at its start.
fn bursting(seconds: f32) -> PhaseClip {
    PhaseClip {
        events: vec![(0.0, String::new())],
        ..clip(seconds)
    }
}

/// An effect of `phases` placed on an owner (placed held where `hold`), with one burst emitter's sim on its one
/// item, so a clip's event at its start is seen as the emitter armed. Answers the world and the effect's entity.
fn placed(phases: [Option<PhaseClip>; 4], hold: bool) -> (World, Entity) {
    let emitter = paragon_assets::Emitter {
        kind: 1,
        ..Default::default()
    };
    let mut made = asset(phases);
    made.effect.items = vec![paragon_assets::EffectItem {
        emitter: Some(emitter.clone()),
        ..Default::default()
    }];
    let (mut ecs, entity) = spawned(made, Assets::default(), Some(hold));
    effect(&mut ecs, entity)
        .emitters
        .push(EmitterSim::bare(0, &crate::render::vfx::emitter::blueprint(&emitter)));
    (ecs, entity)
}

/// An effect's and a trail's step shall be the animation manager's game step of the frame, the frame clock's step
/// capped at 0.1 s and scaled by the frame's time scale, and none while the manager is paused; a PauseAnimate row's
/// shall be the manager's pause-independent step, which runs on under the pause. [`Object::GetFrameDelta`
/// 0x005502D0 (flag 0x2000); `AnimationManager::GetFrameDelta` 0x00810340; `AnimationManager::Update` 0x0080E280]
#[test]
fn an_effects_step_is_the_animation_managers_and_a_pause_animate_rows_runs_on_under_the_pause() {
    /// Fixture: a frame's step on the frame clock, and a stall longer than the cap.
    const FRAME: f32 = 0.05;
    const STALL: f32 = 0.5;
    /// Fixture: a deathblow's slow motion.
    const HALF: f32 = 0.5;
    let near = |a: f32, b: f32| (a - b).abs() < 1e-7;
    let mut clock = Time::<crate::frame::Animation>::default();
    crate::frame::step_animation_clock(&mut clock, FRAME, HALF, false);
    assert!(near(object_delta(&clock, false), FRAME * HALF), "the game step, scaled");
    assert!(
        near(object_delta(&clock, true), FRAME * HALF),
        "PauseAnimate: the same step running"
    );
    crate::frame::step_animation_clock(&mut clock, STALL, HALF, true);
    assert_eq!(object_delta(&clock, false), 0.0, "paused: no game step");
    assert!(
        near(
            object_delta(&clock, true),
            paragon_core::app::time_scale::ANIMATION_STEP_MAX * HALF
        ),
        "PauseAnimate under the pause: the capped step, scaled"
    );
}

/// The animation manager's update for a frame of `seconds` at speed 1, the game running (`AnimationManager::Update`
/// 0x0080E280, its step capped at 0.1 s).
fn animation_frame(ecs: &mut World, seconds: f32) {
    crate::frame::step_animation_clock(
        &mut ecs.resource_mut::<Time<crate::frame::Animation>>(),
        seconds,
        1.0,
        false,
    );
}

/// `count` frames of `seconds` each through [`advance_effects`].
fn run(ecs: &mut World, seconds: f32, count: usize) {
    use bevy::ecs::system::RunSystemOnce;
    for _ in 0..count {
        animation_frame(ecs, seconds);
        ecs.run_system_once(advance_effects).expect("the update");
    }
}

fn effect(ecs: &mut World, entity: Entity) -> Mut<'_, VisualEffect> {
    ecs.get_mut::<VisualEffect>(entity).expect("the effect")
}

/// `FinishPlacement` (0x0079D9F0) advances an effect not placed held (`AdvancePhase` 0x007EAC30 from phase 0, CALL
/// 0x0079DA7B) into the first phase its tree has: its cast where it has one, else the next it has; and that phase
/// plays from its start (its event there fires with the first step).
#[test]
fn finish_placement_advances_an_effect_into_its_first_phase() {
    let (mut ecs, entity) = placed([Some(bursting(1.0)), Some(clip(1.0)), None, None], false);
    assert_eq!(effect(&mut ecs, entity).life.phase(), CAST);
    run(&mut ecs, 0.1, 1);
    assert!(effect(&mut ecs, entity).emitters[0].is_armed());
    let (mut ecs, entity) = placed([None, Some(clip(1.0)), Some(clip(1.0)), None], false);
    assert_eq!(effect(&mut ecs, entity).life.phase(), IMPACT);
    let (mut ecs, entity) = placed([None, None, Some(clip(1.0)), None], false);
    assert_eq!(effect(&mut ecs, entity).life.phase(), DURATION);
}

/// `FinishPlacement` does not advance an effect placed held (+0x448 1: 0x0079DA72-0x0079DA79): it is in no phase,
/// so no clip of it plays: its cast's event at the start does not fire, and it does not move on past its cast's
/// length.
#[test]
fn finish_placement_leaves_a_held_effect_in_no_phase() {
    let (mut ecs, entity) = placed([Some(bursting(0.3)), Some(clip(1.0)), None, None], true);
    run(&mut ecs, 0.1, 10);
    let made = effect(&mut ecs, entity);
    assert_eq!(made.life.phase(), Phase::Unstarted);
    assert!(!made.emitters[0].is_armed());
}

/// A held effect placed is marked placed with its phase still 0 (0x0079DA87), so `StartHeldEffect` (0x0079D810)
/// advances it into its first phase from that phase's start: however long it waited, its cast's event at the start
/// then fires and the cast plays its whole length before the effect moves on.
#[test]
fn start_held_effect_enters_the_first_phase_from_its_start() {
    let (mut ecs, entity) = placed([Some(bursting(0.35)), Some(clip(1.0)), None, None], true);
    run(&mut ecs, 0.1, 10);
    effect(&mut ecs, entity).release_held(false);
    {
        let made = effect(&mut ecs, entity);
        assert_ne!(made.life.phase(), Phase::Unstarted);
        assert_eq!(made.life.phase(), CAST);
        assert_eq!(made.time, 0.0);
    }
    run(&mut ecs, 0.1, 1);
    assert!(effect(&mut ecs, entity).emitters[0].is_armed());
    run(&mut ecs, 0.1, 2);
    assert_eq!(effect(&mut ecs, entity).life.phase(), CAST);
    run(&mut ecs, 0.1, 1);
    assert_eq!(effect(&mut ecs, entity).life.phase(), IMPACT);
}

/// `StartHeldEffect` on an effect already in a phase (0x0079D827: its phase is not 0) does nothing: it is neither
/// moved on nor started over.
#[test]
fn start_held_effect_leaves_a_playing_effect_as_it_is() {
    let (mut ecs, entity) = placed([Some(bursting(1.0)), Some(clip(1.0)), None, None], false);
    run(&mut ecs, 0.1, 5);
    let (phase, time) = {
        let made = effect(&mut ecs, entity);
        (made.life.phase(), made.time)
    };
    effect(&mut ecs, entity).release_held(false);
    let made = effect(&mut ecs, entity);
    assert_eq!((made.life.phase(), made.time), (phase, time));
    assert_eq!(phase, CAST);
}

/// `PartyPickerEntry::EndEffect` with `immediate` (0x00765400, as `SetOpeningPoses` 0x00766BA8 calls it) on an
/// effect just placed held: `StartHeldEffect` advances it from phase 0 into its cast, then `AdvancePhase` (CALL
/// 0x0076545C) takes it on to the next phase its tree has, so the cast is not played.
#[test]
fn a_held_effect_started_and_advanced_at_once_skips_its_first_phase() {
    let (mut ecs, entity) = placed([Some(bursting(1.0)), None, Some(clip(1.0)), None], true);
    {
        let mut made = effect(&mut ecs, entity);
        made.release_held(true);
        assert_eq!(made.life.phase(), DURATION);
        assert_eq!(made.time, 0.0);
    }
    run(&mut ecs, 0.1, 1);
    let made = effect(&mut ecs, entity);
    assert_eq!(made.life.phase(), DURATION);
    assert!(!made.emitters[0].is_armed());
}

/// FitDurationToVisual: every branch of 0x0079FA70.
#[test]
fn a_visuals_length_fits_its_effect() {
    const INSTANT: i32 = 1;
    const TEMPORARY: i32 = 2;
    const PERMANENT: i32 = 3;
    let looping = asset([None, Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))]);
    let flash = asset([None, Some(clip(1.0)), None, Some(clip(0.5))]);
    // Instant: temporary for its clips, unless impact-only.
    assert_eq!(fitted_duration(&looping, INSTANT, 0.0), Some((TEMPORARY, 3.0)));
    assert_eq!(fitted_duration(&flash, INSTANT, 0.0), None);
    // Lasting: only an impact-only one is cut to its clips.
    assert_eq!(fitted_duration(&looping, PERMANENT, 0.0), None);
    assert_eq!(fitted_duration(&flash, PERMANENT, 0.0), Some((TEMPORARY, 1.0)));
    // Temporary: the cessation's length early, no less than 0; impact-only no later than its clips.
    assert_eq!(fitted_duration(&looping, TEMPORARY, 10.0), Some((TEMPORARY, 9.5)));
    assert_eq!(fitted_duration(&looping, TEMPORARY, 0.2), Some((TEMPORARY, 0.0)));
    assert_eq!(fitted_duration(&flash, TEMPORARY, 10.0), Some((TEMPORARY, 0.5)));
}

/// An effect of `phases` at 0.7 s and weight 0.5: started and in `phase`, or (`hold`) placed held and unstarted,
/// the exe's phase 0.
fn playing(phases: [Option<PhaseClip>; 4], phase: Phase, hold: bool) -> VisualEffect {
    // The object it is on: an entity of its own world (the start reads neither it nor the root).
    let owner = World::new().spawn_empty().id();
    let mut effect = VisualEffect::bare(phases, owner);
    effect.life = life_at(&effect.asset, phase, hold);
    effect.time = 0.7;
    effect.weight = 0.5;
    effect
}

/// StartHeldEffect 0x0079D810: an effect placed held and unstarted (mode 3, phase 0) is advanced once (0x0079D832),
/// into its cast (SetPhase(1), 0x007EAC40), the clip from its start.
#[test]
fn an_unstarted_effect_starts_at_its_cast() {
    let mut e = playing(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        CAST,
        true,
    );
    e.release_held(false);
    assert_eq!((e.life.phase(), e.time, e.weight), (CAST, 0.0, 0.0));
    assert_ne!(e.life.phase(), Phase::Unstarted, "started");
}

/// A started effect (phase not 0, JNZ at 0x0079D82E) is left as it is, so a second start does nothing more.
#[test]
fn a_started_effect_is_left_alone() {
    let mut e = playing(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        DURATION,
        false,
    );
    e.release_held(false);
    assert_eq!((e.life.phase(), e.time, e.weight), (DURATION, 0.7, 0.5));
    let mut e = playing(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        CAST,
        true,
    );
    e.release_held(false);
    e.time = 0.3;
    e.weight = 0.9;
    e.release_held(false);
    assert_eq!((e.life.phase(), e.time, e.weight), (CAST, 0.3, 0.9));
}

/// EndEffect(immediate) 0x00765400: after the start, AdvancePhase once more (0x0076545C) takes the effect past its
/// cast to the next phase its tree has.
#[test]
fn an_advance_after_the_start_leaves_the_cast() {
    let mut e = playing(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        CAST,
        true,
    );
    e.release_held(true);
    assert_eq!((e.life.phase(), e.time), (IMPACT, 0.0));
    let mut e = playing([Some(clip(1.0)), None, Some(clip(2.0)), Some(clip(0.5))], CAST, true);
    e.release_held(true);
    assert_eq!(e.life.phase(), DURATION);
}

/// A started effect of `phases` in `from` (at 0.7 s, weight 0.5), advanced once: the phase it enters.
fn advanced(phases: [Option<PhaseClip>; 4], from: Phase) -> VisualEffect {
    let mut e = playing(phases, from, false);
    e.advance_playback();
    e
}

/// AdvancePhase 0x007EAC30 from phase 0: SetPhase(1) succeeding at 0x007EAC40, the cast.
#[test]
fn advance_phase_starts_an_unstarted_effect_at_its_cast() {
    let mut e = playing(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        DURATION,
        true,
    );
    e.advance_playback();
    assert_eq!(e.life.phase(), CAST);
}

/// StopPhaseAnimation(500, 502) (0x007EAC68, 0x007EACA0, 0x007EACAC, 0x007EACE5, 0x007EACF1): the cast's and the
/// impact's clips stop outright, nothing of them left fading, whichever phase is entered.
#[test]
fn advance_phase_stops_the_cast_and_impact_outright() {
    for (phases, from) in [
        (
            [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
            CAST,
        ),
        (
            [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
            IMPACT,
        ),
        ([Some(clip(1.0)), None, None, Some(clip(0.5))], CAST),
        ([Some(clip(1.0)), Some(clip(1.0)), None, Some(clip(0.5))], IMPACT),
    ] {
        assert!(advanced(phases, from).leaving.is_none());
    }
}

/// FadeOutPhaseAnimation(501) 0x007EACFD: the duration's clip, left for the cessation, fades from the time and
/// weight it had.
#[test]
fn advance_phase_fades_the_duration_into_the_cessation() {
    let e = advanced(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        DURATION,
    );
    let leaving = e.leaving.as_ref().expect("the duration fades");
    assert_eq!((leaving.time, leaving.weight), (0.7, 0.5));
}

/// The fade is the update's: SetWeightById(501, 0, 3.0) 0x007E99DF, the duration's weight falling at the blend rate
/// a frame while the cessation's rises.
#[test]
fn the_duration_left_by_advance_phase_fades_at_the_blend_rate() {
    let (mut world, entity) = world_playing([None, None, Some(clip(2.0)), Some(clip(5.0))], DURATION, 0.5);
    world.get_mut::<VisualEffect>(entity).unwrap().advance_playback();
    step_clocks(&mut world);
    frame(&mut world);
    let e = effect_of(&world, entity);
    assert_eq!(e.life.phase(), CESSATION);
    assert_eq!(e.weight, BLEND_RATE * STEP);
    let leaving = e.leaving.as_ref().expect("the duration still fades");
    assert_eq!((leaving.time, leaving.weight), (0.7 + STEP, 0.5 - BLEND_RATE * STEP));
}

/// SetPhase 0x007EAB50 to PlayPhaseAnimation 0x007E9950: the phase entered plays its clip from its start, from no
/// weight.
#[test]
fn advance_phase_plays_the_phase_entered_from_its_start() {
    for from in [CAST, IMPACT, DURATION] {
        let e = advanced(
            [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
            from,
        );
        assert_eq!((e.time, e.weight), (0.0, 0.0));
    }
}

/// 0x007EAD19: the phase entered is the effect's (+0x444), and it is started from then on.
#[test]
fn advance_phase_leaves_the_effect_started_in_the_phase_entered() {
    let mut e = playing(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        CAST,
        true,
    );
    e.advance_playback();
    assert_ne!(e.life.phase(), Phase::Unstarted);
    e.advance_playback();
    assert_eq!(e.life.phase(), IMPACT);
}

/// A clip 2 s long keying each of `channels` (item, tag) with one key.
fn keyed(channels: &[(usize, u32)]) -> PhaseClip {
    PhaseClip {
        length: 2.0,
        seconds: 2.0,
        channels: channels
            .iter()
            .map(|&(item, parameter)| paragon_core::animation::controllers::Channel {
                item,
                parameter,
                keys: vec![(0.0, [1.0, 2.0, 3.0, 0.0])],
            })
            .collect(),
        events: Vec::new(),
        sampling: Default::default(),
    }
}

/// A world with the clocks stopped (a frame of no step moves no weight) holding an effect of `phases` in `phase` at
/// `weight` on a placed owner.
fn world_playing(phases: [Option<PhaseClip>; 4], phase: Phase, weight: f32) -> (World, Entity) {
    let mut world = World::new();
    world.insert_resource(Time::<crate::frame::Animation>::default());
    world.init_resource::<Assets<DaoVfxMesh>>();
    let owner = world.spawn(Transform::default()).id();
    let mut effect = playing(phases, phase, false);
    effect.root = owner;
    effect.owner = owner;
    effect.weight = weight;
    let entity = world.spawn(effect).id();
    (world, entity)
}

/// A frame of the effects' update (UpdateWeights 0x00814340 and what follows it).
fn frame(world: &mut World) {
    use bevy::ecs::system::RunSystemOnce;
    world.run_system_once(advance_effects).expect("the system runs");
}

fn bound(world: &World, entity: Entity) -> Vec<(usize, u32)> {
    world
        .get::<VisualEffect>(entity)
        .expect("the effect plays on")
        .bound
        .clone()
}

/// StopEffect 0x0079E3E0 (not immediate) on the effect `entity`: whether it went; its commands applied.
fn stopped(world: &mut World, entity: Entity) -> bool {
    use bevy::ecs::system::RunSystemOnce;
    world
        .run_system_once(move |mut commands: Commands, mut q: Query<&mut VisualEffect>| {
            let mut effect = q.get_mut(entity).expect("the effect is there");
            stop(&mut commands, entity, &mut effect)
        })
        .expect("the system runs")
}

fn effect_of(world: &World, entity: Entity) -> &VisualEffect {
    world.get::<VisualEffect>(entity).expect("the effect plays on")
}

/// 0x0079E3FE: an unstarted effect (phase 0) is destroyed (0x0079E44B), even with an impact-only tree or a
/// cessation.
#[test]
fn an_unstarted_effect_is_destroyed() {
    for phases in [
        [None, Some(clip(1.0)), None, None],
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
    ] {
        let (mut world, entity) = world_playing(phases, CAST, 0.5);
        hold(&mut world, entity);
        assert!(stopped(&mut world, entity));
        assert!(world.get_entity(entity).is_err(), "destroyed");
    }
}

/// 0x0079E3F2: a done effect (phase 5) is destroyed, even with an impact-only tree.
#[test]
fn a_done_effect_is_destroyed() {
    let (mut world, entity) = world_playing([None, Some(clip(1.0)), None, None], DONE, 0.5);
    assert!(stopped(&mut world, entity));
    assert!(world.get_entity(entity).is_err(), "destroyed");
}

/// 0x0079E409: GetStopMode 1 (an impact, no duration of any length) leaves the effect to play out, untouched.
#[test]
fn an_impact_only_effect_plays_out() {
    for phases in [
        [None, Some(clip(1.0)), None, Some(clip(0.5))],
        [None, Some(clip(1.0)), Some(clip(0.0)), Some(clip(0.5))],
    ] {
        let (mut world, entity) = world_playing(phases, IMPACT, 0.5);
        assert!(!stopped(&mut world, entity));
        let e = effect_of(&world, entity);
        assert_eq!(
            (e.life.phase(), e.time, e.weight, e.life.is_stopping()),
            (IMPACT, 0.7, 0.5, false)
        );
        assert!(e.leaving.is_none());
    }
}

/// 0x0079E40E: an effect in its cessation (phase 4) is left as it is.
#[test]
fn an_effect_in_its_cessation_is_left_alone() {
    let (mut world, entity) = world_playing(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        CESSATION,
        0.5,
    );
    assert!(!stopped(&mut world, entity));
    let e = effect_of(&world, entity);
    assert_eq!((e.life.phase(), e.time, e.weight), (CESSATION, 0.7, 0.5));
}

/// SetPhase(4) 0x0079E43F succeeding: from the cast, impact or duration the effect enters its cessation, its clip
/// from its start (PlayPhaseAnimation 0x007E9950), and stays.
#[test]
fn a_stopped_effect_enters_its_cessation() {
    for phase in [CAST, IMPACT, DURATION] {
        let (mut world, entity) = world_playing(
            [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
            phase,
            0.5,
        );
        assert!(!stopped(&mut world, entity));
        let e = effect_of(&world, entity);
        assert_eq!((e.life.phase(), e.time, e.weight), (CESSATION, 0.0, 0.0));
        assert!(e.life.is_stopping());
    }
}

/// FadeOutPhaseAnimation(501) 0x0079E436: the duration's clip fades from where it was; StopPhaseAnimation(500, 502)
/// 0x0079E41E, 0x0079E42A: the cast's and the impact's stop outright, nothing left fading.
#[test]
fn the_duration_fades_and_the_cast_and_impact_stop() {
    let phases = || [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))];
    let (mut world, entity) = world_playing(phases(), DURATION, 0.5);
    stopped(&mut world, entity);
    let leaving = effect_of(&world, entity).leaving.as_ref().expect("the duration fades");
    assert_eq!((leaving.time, leaving.weight), (0.7, 0.5));
    for phase in [CAST, IMPACT] {
        let (mut world, entity) = world_playing(phases(), phase, 0.5);
        stopped(&mut world, entity);
        assert!(effect_of(&world, entity).leaving.is_none());
    }
}

/// SetPhase(4) failing (0x0079E446: no cessation clip): the effect is destroyed (0x0079E44B).
#[test]
fn a_stopped_effect_without_a_cessation_is_destroyed() {
    for phase in [CAST, IMPACT, DURATION] {
        let (mut world, entity) = world_playing([Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), None], phase, 0.5);
        assert!(stopped(&mut world, entity));
        assert!(world.get_entity(entity).is_err(), "destroyed");
    }
}

/// `VfxManager::DestroyEffect` 0x0079DF10 on the effect `entity`, its commands applied.
fn destroyed(world: &mut World, entity: Entity) {
    use bevy::ecs::system::RunSystemOnce;
    world
        .run_system_once(move |mut commands: Commands| end(&mut commands, entity))
        .expect("the system runs");
}

/// 0x0079DF7D: the effect's object is taken off its owner's model at once. Its nodes and root go with it, and the
/// owner stays.
#[test]
fn destroy_effect_takes_the_effect_off_its_owner() {
    let (mut ecs, entity) = placed(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        false,
    );
    let (owner, parts): (Entity, Vec<Entity>) = {
        let e = effect(&mut ecs, entity);
        (e.owner, e.nodes.iter().copied().chain([e.root]).collect())
    };
    destroyed(&mut ecs, entity);
    assert!(ecs.get_entity(entity).is_err(), "destroyed");
    for part in parts {
        assert!(ecs.get_entity(part).is_err(), "its part goes with it");
    }
    assert!(ecs.get_entity(owner).is_ok(), "the owner stays");
}

/// 0x0079DF34: an owner the client no longer finds is not touched, and the effect is still destroyed.
#[test]
fn destroy_effect_without_its_owner_still_destroys_it() {
    let (mut ecs, entity) = placed(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        false,
    );
    let owner = effect(&mut ecs, entity).owner;
    ecs.despawn(owner);
    destroyed(&mut ecs, entity);
    assert!(ecs.get_entity(entity).is_err(), "destroyed");
}

/// 0x0079DF87: the effect leaves the active effects, so no later frame finds or steps it.
#[test]
fn destroy_effect_takes_the_effect_out_of_the_active_ones() {
    let (mut ecs, entity) = placed(
        [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))],
        false,
    );
    let (mut other_ecs, _) = placed([Some(clip(1.0)), None, None, None], false);
    destroyed(&mut ecs, entity);
    run(&mut ecs, 0.1, 3);
    let mut active = ecs.query::<&VisualEffect>();
    assert_eq!(active.iter(&ecs).count(), 0);
    // A frame with nothing destroyed keeps its effect.
    run(&mut other_ecs, 0.1, 1);
    let mut kept = other_ecs.query::<&VisualEffect>();
    assert_eq!(kept.iter(&other_ecs).count(), 1);
}

/// DestroyEffect sets no phase: an effect destroyed in its duration goes at once and plays no cessation, unlike
/// StopEffect's graceful path (SetPhase(4), 0x0079E43F), which keeps it in its cessation.
#[test]
fn destroy_effect_plays_no_cessation() {
    let phases = || [Some(clip(1.0)), Some(clip(1.0)), Some(clip(2.0)), Some(clip(0.5))];
    let (mut world, entity) = world_playing(phases(), DURATION, 0.5);
    destroyed(&mut world, entity);
    assert!(world.get_entity(entity).is_err(), "gone at once");
    let (mut world, entity) = world_playing(phases(), DURATION, 0.5);
    assert!(!stopped(&mut world, entity));
    assert_eq!(effect_of(&world, entity).life.phase(), CESSATION);
}

/// A frame's step for the phase-clip tests: 1/16 s, under the most step and exact in binary.
const STEP: f32 = 0.0625;

/// The clocks moved on by [`STEP`], kept for every frame after.
fn step_clocks(world: &mut World) {
    animation_frame(world, STEP);
}

/// An effect at 0.7 s and weight 0.5 in its impact, moved on to its duration (SetPhase 0x007EAB50 through
/// AdvancePhase 0x007EAC30), then `frames` frames of [`STEP`].
fn entered_duration(frames: usize) -> VisualEffect {
    let (mut world, entity) = world_playing([None, Some(clip(1.0)), Some(clip(5.0)), None], IMPACT, 0.5);
    world.get_mut::<VisualEffect>(entity).unwrap().advance_playback();
    step_clocks(&mut world);
    for _ in 0..frames {
        frame(&mut world);
    }
    let mut e = world.entity_mut(entity);
    let e = e.take::<VisualEffect>().expect("the effect plays on");
    assert_eq!(e.life.phase(), DURATION);
    e
}

/// PlayPhaseAnimation (0x007E9950) starts at zero, plays at speed one and fades in at 3/s.
/// Each frame in this fixture is 1/16 s.
#[test]
fn phase_clip_advances_at_unit_speed_and_fades_to_full_weight() {
    for (frames, weight) in [(0, 0.0), (1, 0.1875), (2, 0.375), (6, 1.0), (10, 1.0), (20, 1.0)] {
        let effect = entered_duration(frames);
        assert_eq!(effect.time, frames as f32 / 16.0, "{frames} frames");
        assert_eq!(effect.weight, weight, "{frames} frames");
    }
}

/// FadeOutPhaseAnimation 0x007E99D0 under StopEffect (0x0079E436): the duration's weight falls by the blend rate
/// (the 3.0 at 0x00AE7130, 0x007E99DF) each step while its time runs on, toward 0 (FLDZ 0x007E99F3), and a clip at
/// 0 is out of the blend.
#[test]
fn fade_out_phase_animation_0x007e99d0_falls_to_no_weight_and_leaves_the_blend() {
    let (mut world, entity) = world_playing([None, None, Some(clip(2.0)), Some(clip(5.0))], DURATION, 0.5);
    stopped(&mut world, entity);
    step_clocks(&mut world);
    frame(&mut world);
    frame(&mut world);
    let leaving = effect_of(&world, entity)
        .leaving
        .as_ref()
        .expect("the duration still fades");
    assert_eq!(
        (leaving.time, leaving.weight),
        (0.7 + STEP + STEP, 0.5 - BLEND_RATE * STEP - BLEND_RATE * STEP)
    );
    frame(&mut world);
    assert!(
        effect_of(&world, entity).leaving.is_none(),
        "out of the blend at no weight"
    );
    assert_eq!(effect_of(&world, entity).life.phase(), CESSATION);
}

#[test]
fn duration_zero_burst_fires_once_at_exact_wrap() {
    use paragon_core::rendering::emitter::{
        blueprint::Emitter,
        sim::{Frame, Lcg},
    };
    const STEP: f32 = 1.0 / 16.0;
    let (mut ecs, entity) = placed([None, None, Some(bursting(1.0)), None], false);
    let emitter = Emitter {
        kind: 1,
        birth_rate: 3.0,
        life: 10.0,
        ..default()
    };
    effect(&mut ecs, entity).emitters[0] = EmitterSim::bare(0, &emitter);
    let frame = Frame {
        step: STEP,
        real_seconds: STEP,
        physics_seconds: STEP,
        node: default(),
        carrier: default(),
        orientation: paragon_core::math::Quat::IDENTITY,
        target: None,
        emit: true,
        seen: true,
        opacity: 1.0,
        teleported: false,
        presimulate: 0.0,
        eye: default(),
        scale: 1.0,
    };
    let mut random = Lcg::default();
    let mut births = || {
        run(&mut ecs, STEP, 1);
        let mut picture = effect(&mut ecs, entity);
        let sim = &mut picture.emitters[0];
        let before = sim.particles().len();
        sim.update(&emitter, &frame, None, &mut random);
        sim.particles().len() - before
    };
    assert_eq!(births(), 3, "initial phase entry");
    for _ in 1..15 {
        assert_eq!(births(), 0);
    }
    assert_eq!([births(), births()], [3, 0], "wrap and next step");
}
