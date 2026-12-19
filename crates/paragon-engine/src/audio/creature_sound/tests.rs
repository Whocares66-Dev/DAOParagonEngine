use std::sync::Arc;

use bevy::camera::primitives::Aabb;
use paragon_assets::Index;
use paragon_core::audio::materials as sound_tables;
use paragon_core::audio::movement_sound_state::MovementSoundHost;
use paragon_data::tables::Tables;

use super::emitters::{CreatureEmitter, cache_model_centres, model_centre, update_sound_emitters};
use super::*;
use crate::audio::mixer::tests::{spatial, test_mixer, test_spec};
use crate::audio::mixer::{Listener, Mixer, Spatial, VoiceId, VoiceSpec};
use crate::scripting::install_data::InstallData;
use crate::scripting::rules;
use crate::world::level::Install;

/// ForScript_PlaySound (0x005BC7F0) rejects an empty path and destroys an unresolved instance (0x005BC90F).
#[test]
fn invalid_script_sounds_start_nothing() {
    let listener = Listener::default();
    let missing = "no_project/no_group/no_event";
    for (path, position, spatial) in [
        ("", Vec3::ZERO, true),
        (missing, Vec3::new(1.0, 2.0, 3.0), true),
        (missing, listener.at, false),
    ] {
        let mut m = test_mixer();
        let voices = start_event(
            &mut m,
            &listener,
            StartEvent {
                path,
                at: position,
                attenuated: spatial,
                keep: false,
                owner: crate::audio::mixer::EventOwner::Manager,
                cutscene_scale: false,
                values: &[],
                what: "test",
            },
        );
        assert!(voices.is_empty(), "{path:?}, spatial={spatial}");
        assert!(m.take_music_orders().is_empty());
    }
}

/// `ActionSound::ActionSound` (0x007DA670): a cut's sound action whose event the bank does not resolve (`Resolve`
/// 0x005BA530 false, `JNZ` not taken at 0x007DA794) has its instance destroyed and nulled (0x007DA79F-0x007DA7AD),
/// so its start, kept and at the cutscene's scale as `cutscene_sounds` asks it, sounds nothing at its actor's
/// emitter.
#[test]
fn action_sound_0x007da670_plays_nothing_for_an_event_that_does_not_resolve() {
    let mut m = test_mixer();
    let listener = Listener::default();
    let voices = start_event(
        &mut m,
        &listener,
        StartEvent {
            path: "no_project/no_group/no_event",
            at: Vec3::new(1.0, 2.0, 3.0),
            attenuated: true,
            keep: true,
            owner: crate::audio::mixer::EventOwner::Manager,
            cutscene_scale: true,
            values: &[],
            what: "cutscene",
        },
    );
    assert!(voices.is_empty());
    assert!(m.take_music_orders().is_empty());
}

/// 0x006B62FB..0x006B6315: the first switch on `id - 1` builds a key for 1, 3 to 7, 9, 10, 14, 17, 18 and 19 and
/// plays 20 and 28 themselves; every other id is its default (0x006B6331), which plays nothing.
#[test]
fn only_the_events_the_handler_switches_on_make_a_sound() {
    let event = |id: u32| paragon_assets::ClipEvent {
        time: f64::from(id),
        id,
        text: "x".into(),
        ..Default::default()
    };
    let sounds = ClipSounds::new("clip".into(), (0..64).map(event).collect());
    let ids: Vec<u32> = sounds.crossed(0.0, 64.0).map(|e| e.id).collect();
    assert_eq!(ids, [1, 3, 4, 5, 6, 7, 9, 10, 14, 17, 18, 19, 20, 28]);
}

/// A clip whose time is set by its player (`SetAnimationTime` 0x007CE1B0's seek, 0x00813B00) raises the sound
/// events its time passed, from the previous time on and short of the new one; a time that wrapped past the end
/// takes the rest of the clip and its start; and only the sound events of the `.evt` (an attack's impact, 2, makes
/// none: SOUND_IDS).
#[test]
fn a_seeked_clip_raises_the_sound_events_its_time_passed() {
    let event = |time: f64, id: u32, text: &str| paragon_assets::ClipEvent {
        time,
        id,
        text: text.into(),
        ..Default::default()
    };
    let sounds = ClipSounds::new(
        "cut_clip".into(),
        vec![
            event(0.9, 9, "late"),
            event(0.1, 9, "early"),
            event(0.5, 2, "impact"),
            event(0.5, 17, "middle"),
        ],
    );
    let texts = |from: f32, to: f32| sounds.crossed(from, to).map(|e| e.text.as_str()).collect::<Vec<_>>();
    assert_eq!(texts(0.0, 0.5), ["early"]);
    assert_eq!(texts(0.5, 0.6), ["middle"]);
    assert_eq!(texts(0.6, 0.6), Vec::<&str>::new());
    // Wrapped: the end of the clip, then its start.
    assert_eq!(texts(0.8, 0.2), ["late", "early"]);
    let message = sounds.sound(Entity::PLACEHOLDER, sounds.crossed(0.4, 0.6).next().unwrap(), 0.75);
    assert_eq!((&*message.clip, message.id, message.weight), ("cut_clip", 17, 0.75));
}

// Object::GetWorldBoundingBoxCorners 0x00543010 reads the model's cached box: a node moved after it was kept moves
// nothing.
#[test]
fn a_models_centre_is_kept_and_a_node_moved_later_does_not_shift_it() {
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    app.add_systems(Update, cache_model_centres);
    let placeable = {
        let w = rules::rules_mut(app.world_mut());
        let area = w.module();
        w.add(
            paragon_core::world::state::object::ObjectType::Placeable,
            "placeable",
            "",
            area,
            paragon_core::math::Vec3::ZERO,
        )
    };
    let root = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        placeable,
        (AnimationPlayer::default(), GlobalTransform::default()),
    );
    let aabb = Aabb::from_min_max(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0));
    let node = app
        .world_mut()
        .spawn((
            ChildOf(root),
            aabb,
            GlobalTransform::from(Transform::from_translation(Vec3::new(2.0, 0.0, 0.0))),
        ))
        .id();
    app.update();
    let kept = *app.world().get::<ModelCentre>(root).expect("kept");
    assert_eq!(kept, ModelCentre(Vec3::new(2.0, 0.0, 0.0)));
    *app.world_mut().get_mut::<GlobalTransform>(node).unwrap() =
        GlobalTransform::from(Transform::from_translation(Vec3::new(9.0, 3.0, 0.0)));
    app.update();
    assert_eq!(*app.world().get::<ModelCentre>(root).unwrap(), kept);
}

// CCPlaceable::OnAnimationEvent 0x0074C360: the sound is at the middle of the model's box, taken through the
// placeable.
#[test]
fn a_placeables_sound_is_at_the_centre_of_its_models_box_through_its_transform() {
    let root = GlobalTransform::from(Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)));
    let part = GlobalTransform::from(Transform::from_translation(Vec3::new(11.0, 0.0, 2.0)));
    let aabb = Aabb::from_min_max(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0));
    let other = GlobalTransform::from(Transform::from_translation(Vec3::new(13.0, 0.0, 2.0)));
    let centre = model_centre(&root, [(part, aabb), (other, aabb)]).expect("a box");
    assert!((centre - Vec3::new(12.0, 0.0, 2.0)).length() < 1e-5, "{centre}");
    assert_eq!(model_centre(&root, []), None);
}

/// The movement state byte the walk/run parameter ramps by (0x006AD8F0): 1 walking, 2 running, 0 standing.
#[test]
fn the_sound_state_is_the_controllers() {
    use crate::world::level::hero::Walker;
    use paragon_core::ai::movement::Motion;
    let mut w = Walker::default();
    assert_eq!(w.sound_state(), 0);
    w.motion = Motion::Moving;
    assert_eq!(w.sound_state(), 1);
    w.running = true;
    assert_eq!(w.sound_state(), 2);
    w.motion = Motion::Stopping;
    assert_eq!(w.sound_state(), 3);
    w.motion = Motion::Turning;
    assert_eq!(w.sound_state(), 4);
}

/// The tables a footstep, a hit and an interface click read, over this machine's install: a human
/// on stone, a sword on chain mail, the menu's click. Each is named as the engine's own reads name it, without the
/// extension: the by-name lookup keys a table file by its stem (`GdaStore::FindTableByName` 0x004E0590).
#[test]
fn the_sound_tables_give_the_events_the_engine_builds() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let data = InstallData::new(&install, None);
    let text = |t: &str, row, column: &str| sound_tables::cell_text(&data, t, row, column);
    // Surface 5 is Stone (AUDIO.md 8.3).
    assert_eq!(
        text("sound_movement_footsteps", 5, "Humanoid_Large").as_deref(),
        Some("glo_fly_fs/humanoid/large/stone")
    );
    assert_eq!(
        text("sound_movement_scuffing", 5, "ScuffingSound").as_deref(),
        Some("glo_fly_fs/scuff/stone")
    );
    // Sword (1) against chain (armour material 12 is Armor-Chain).
    let label = text("sound_item_materials", 12, "Label").expect("a label");
    assert!(label.eq_ignore_ascii_case("Armor-Chain"));
    assert_eq!(
        text("sound_weapon_hits", 1, &label).as_deref(),
        Some("glo_fly_wep/weapon_impacts/sword/impact_armor/chain_arm")
    );
    assert_eq!(
        text("sound_weapon_actions", 1, "Swish").as_deref(),
        Some("glo_fly_wep/weapon_impacts/sword/movement/swish")
    );
    // The click of the button row.
    assert!(text("sound_gui", 1, "Click").is_some_and(|p| p.starts_with("glo_gui/gui/")));
    // An arrow (prj_base SoundMatType 21) on a wall: surface 5 is Stone, 12 "Hollow_wood" (the column
    // "Hollow_Wood"), a row past the table none; no SoundMatType none.
    assert_eq!(
        sound_tables::wall_impact(&data, Some(21), 5).as_deref(),
        Some("glo_fly_wep/weapon_impacts/arrow/impact_materials/metal")
    );
    assert_eq!(
        sound_tables::wall_impact(&data, Some(21), 12).as_deref(),
        Some("glo_fly_wep/weapon_impacts/arrow/impact_materials/wood")
    );
    assert_eq!(sound_tables::wall_impact(&data, Some(21), 99), None);
    assert_eq!(sound_tables::wall_impact(&data, None, 5), None);
}

/// Five voices at the origin, the first four held by `voice` as its body's, its weapon's, a foot's and a foley
/// slot's sounds; the fifth held by none.
fn hold_four(mixer: &mut Mixer, voice: &mut CreatureEmitter) -> [VoiceId; 5] {
    let voices = std::array::from_fn(|_| test_voice(mixer, Vec3::ZERO));
    voice.body.push(voices[0]);
    voice.weapon.push(voices[1]);
    voice.feet[0] = Some(voices[2]);
    voice.foley[1] = Some(voices[3]);
    voices
}

/// A voice heard from a place, as a 3-D event's is.
fn test_voice(mixer: &mut Mixer, at: Vec3) -> VoiceId {
    mixer.play(VoiceSpec {
        spatial: Some(Spatial {
            max: 40.0,
            occludable: false,
            custom_rolloff: false,
            ..spatial(at)
        }),
        ..test_spec()
    })
}

/// `CCCreature::StopAllSounds` (0x0069E590, the calls at 0x0069E599 and 0x0069E5A5): every sound the creature's two
/// emitters hold is stopped by its own fade-out, the movement slots' too (the body's emitter holds them,
/// `InitMembers` 0x006B4070); another creature's sounds play on.
#[test]
fn stop_all_sounds_ends_every_sound_the_creatures_emitters_hold() {
    let mut mixer = test_mixer();
    let mut mine = CreatureEmitter::default();
    let [body, weapon, foot, foley, other] = hold_four(&mut mixer, &mut mine);
    let mut app = App::new();
    let (a, b) = (app.world_mut().spawn_empty().id(), app.world_mut().spawn_empty().id());
    app.world_mut().entity_mut(a).insert(mine);
    app.world_mut().entity_mut(b).insert(CreatureEmitter {
        body: vec![other],
        ..default()
    });
    app.insert_resource(mixer)
        .add_message::<StopAllSounds>()
        .add_systems(Update, stop_all_sounds);
    app.world_mut().write_message(StopAllSounds(a));
    app.update();
    let mixer = app.world().resource::<Mixer>();
    for v in [body, weapon, foot, foley] {
        assert!(mixer.is_stopping(v), "{v}");
    }
    assert!(!mixer.is_stopping(other));
    let mine = app.world().get::<CreatureEmitter>(a).unwrap();
    assert!(mine.body.is_empty() && mine.weapon.is_empty());
    assert_eq!(app.world().get::<CreatureEmitter>(b).unwrap().body, vec![other]);
}

#[test]
fn destroying_a_creature_stops_its_emitters_but_redrawing_it_does_not() {
    use crate::scripting::Draws;

    let mut mixer = test_mixer();
    let mut voice = CreatureEmitter::default();
    let [body, weapon, foot, foley, other] = hold_four(&mut mixer, &mut voice);
    let mut app = App::new();
    app.insert_resource(mixer)
        .add_observer(emitters::stop_destroyed_creature);
    let world = app.world_mut();
    let creature = world.spawn_empty().id();
    let drawing = world
        .spawn((
            Draws(creature),
            CreatureEmitter {
                body: vec![other],
                ..default()
            },
        ))
        .id();
    world.despawn(drawing);
    assert!(!world.resource::<Mixer>().is_stopping(other));
    world.spawn((Draws(creature), voice));
    world.despawn(creature);
    let mixer = world.resource::<Mixer>();
    for v in [body, weapon, foot, foley] {
        assert!(mixer.is_stopping(v), "{v}");
    }
    assert!(!mixer.is_stopping(other));
}

/// `SoundEmitter::SetReverbPresetName` (0x005B76B0, CALL 0x005B76F5): every sound the emitters hold is given the
/// name, the body's movement slots and the weapon's sounds with the body's own; another creature's sounds are not.
#[test]
fn set_reverb_preset_name_gives_every_held_sound_the_name() {
    let mut mixer = test_mixer();
    let mut voice = CreatureEmitter::default();
    let [body, weapon, foot, foley, other] = hold_four(&mut mixer, &mut voice);
    voice.set_reverb_preset_name(&mut mixer, "cave");
    for v in [body, weapon, foot, foley] {
        assert_eq!(mixer.place_and_preset(v).expect("alive").1, "cave", "{v}");
    }
    assert_eq!(mixer.place_and_preset(other).expect("alive").1, "");
}

/// 0x005B7704: the body's emitter keeps the name after handing it out, the one a sound-set line's voice is given
/// (0x0069FF3F); a creature whose emitter was never given one has an empty name, and a later name replaces the kept
/// one.
#[test]
fn set_reverb_preset_name_keeps_the_name_on_the_body_emitter() {
    use paragon_core::audio::movement_sound_state::EmitterReverb;
    let (mut app, entity) = emitter_app(empty_install(), false);
    let creature = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
    assert!(app.world().get::<BodyReverb>(entity).is_none());
    for (x, expected) in [(10.0, "cave"), (100.0, "hall")] {
        app.world_mut().write_message(EmitterReverb {
            creature,
            at: paragon_core::math::Vec3::new(x, 20.0, 0.0),
        });
        step(&mut app);
        assert_eq!(app.world().get::<BodyReverb>(entity).unwrap().0, expected);
        assert!(app.world().get::<CreatureEmitter>(entity).is_none());
    }
}

/// The name is handed out when it is given, not after: a sound the emitter takes on later keeps its own
/// (`SoundEmitter::AttachInstance` 0x005B9520 copies the place, not the name), while the emitter's kept name
/// stands.
#[test]
fn set_reverb_preset_name_does_not_reach_a_sound_held_later() {
    let mut mixer = test_mixer();
    let mut voice = CreatureEmitter::default();
    voice.set_reverb_preset_name(&mut mixer, "cave");
    let later = test_voice(&mut mixer, Vec3::ZERO);
    voice.body.push(later);
    assert_eq!(mixer.place_and_preset(later).expect("alive").1, "");
}

/// Runs one update of `update_sound_emitters` a frame on.
fn step(app: &mut App) {
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(16));
    app.update();
}

/// A voice at the origin that `entity`'s body emitter holds.
fn held_on_body(app: &mut App, entity: Entity) -> VoiceId {
    let body = test_voice(&mut app.world_mut().resource_mut::<Mixer>(), Vec3::ZERO);
    emitter(app, entity).body.push(body);
    body
}

/// The world, mixer and area `update_sound_emitters` runs over: an area holding a creature of apr_base row 1 at
/// (10, 20, 0), the hero (the controlled creature) itself where `controlled` and elsewhere where not, and the area
/// shown with its own preset `hall` and a reverb region of preset `cave` over the creature's place (outline (5, 15)
/// to (15, 25)). The creature's drawing has its transform and no propagation, as in the frame it is drawn:
/// `UpdateSoundEmitters` reads the creature's place as it stands (crate::transforms), not its `GlobalTransform`,
/// still at the origin.
fn emitter_app(install: Arc<Index>, controlled: bool) -> (App, Entity) {
    use paragon_core::math::Vec3 as CoreVec3;
    use paragon_core::world::state::object::ObjectType;
    let mut w = paragon_core::world::World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), CoreVec3::ZERO);
    let creature = if controlled {
        w.hero()
    } else {
        w.add(ObjectType::Creature, "c", "c", area, CoreVec3::ZERO)
    };
    w.put_in_area(creature, area);
    w.place_mut(creature).unwrap().position = CoreVec3::new(10.0, 20.0, 0.0);
    w.model_state_mut(creature).unwrap().appearance = 1;
    if controlled {
        // `GetControlledCreatureId` (0x005D5CA0): the selection's first, as `SetSelection` makes it.
        paragon_core::game::party::selection::set_selection(&mut w, creature, false);
    }
    let mut app = App::new();
    rules::rules_into(app.world_mut(), w);
    let entity = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        creature,
        Transform::from_translation(crate::coords::to_bevy(Vec3::new(10.0, 20.0, 0.0))),
    );
    // The reverb region as a whole save gives it (class 3, its points less its place at (10, 20)).
    let saved = paragon_formats::save::SavedArea {
        whole: true,
        triggers: vec![paragon_formats::save::SavedTrigger {
            tag: Some("reverb_region".into()),
            position: Some([10.0, 20.0, 0.0]),
            orientation: Some([0.0, 0.0, 0.0, 1.0]),
            active: Some(true),
            trigger_type: Some(paragon_core::audio::reverb_regions::TRIGGER_AUDIO_REVERB),
            geometry: vec![[-5.0, -5.0, 0.0], [5.0, -5.0, 0.0], [5.0, 5.0, 0.0], [-5.0, 5.0, 0.0]],
            reverb: Some("cave".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut shown = crate::world::area::Area {
        reverb_preset: "hall".into(),
        ..Default::default()
    };
    crate::save::savegame::area_overlay::overlay_area(&mut shown, &saved, 1);
    app.insert_resource(Install(install))
        .insert_resource(crate::world::level::AreaToShow(Some(shown)))
        .insert_resource(test_mixer())
        .init_resource::<Time>()
        .add_systems(Update, update_sound_emitters);
    (app, entity)
}

/// The creature's turn of the client pass for its movement sounds, as [`movement_sound_turns`] runs it (core's
/// `update_movement_sound_state`), a frame of 16 ms at its drawn place, (10, 20, 0).
fn turn(app: &mut App, entity: Entity) {
    let install = app.world().resource::<Install>().0.clone();
    let data = InstallData::new(&install, None);
    let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
    let place = paragon_core::math::Vec3::new(10.0, 20.0, 0.0);
    let host = MovementSoundHost {
        place,
        animation: Some(place),
        mover_state: 0,
    };
    paragon_core::audio::movement_sound_state::update_movement_sound_state(
        rules::rules_mut(app.world_mut()),
        &data,
        id,
        0.016,
        host,
    );
}

/// `UpdateSoundEmitters` (0x006AA4D0) over the install's apr_base: the body's emitter is the creature's place
/// raised by half its `GetHeight(0)`, and the sounds the body's emitter holds (a footstep's slot with them) are
/// moved there; the weapon's emitter is the body's where the figure holds nothing in its main hand. The first turn
/// runs out the countdown of `InitMembers` and asks the preset of the body's place, which every sound either holds
/// is given.
#[test]
fn the_emitters_are_placed_at_half_the_creatures_height_and_take_their_places_reverb() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    // apr_base row 1's Height, as the install has it.
    let height = install.table_number("apr_base.gda", 1, "Height").expect("a height") as f32;
    let (mut app, entity) = emitter_app(install, false);
    let mut mixer = app.world_mut().resource_mut::<Mixer>();
    let [body, weapon, foot] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
    let mut state = emitter(&mut app, entity);
    state.body.push(body);
    state.weapon.push(weapon);
    state.feet[1] = Some(foot);
    turn(&mut app, entity);
    step(&mut app);
    let expected = Vec3::new(10.0, 20.0, height * 0.5);
    let places = app
        .world()
        .get::<CreatureEmitter>(entity)
        .unwrap()
        .places
        .expect("placed");
    assert!((places.0 - expected).length() < 1e-4, "{:?}", places.0);
    assert_eq!(places.1, places.0);
    let mixer = app.world().resource::<Mixer>();
    for v in [body, weapon, foot] {
        let (at, preset) = mixer.place_and_preset(v).expect("alive");
        assert!((at.expect("3-D") - expected).length() < 1e-4, "{v}: {at:?}");
        assert_eq!(preset, "cave", "{v}");
    }
    // SetReverbPresetName 0x005B76B0 keeps the name on the body's emitter (0x005B7704).
    assert_eq!(app.world().get::<BodyReverb>(entity).unwrap().0, "cave");
}

/// 0x006AA548..0x006AA580: in a dialog or a cutscene the emitters are placed from the model's place
/// (`AnimBase::GetPosition` 0x00A5D9B0), which for a creature acting in a cut is not its object's: the drawn
/// entity's place is the one taken.
#[test]
fn an_acting_creatures_emitters_follow_its_model_not_its_object() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let height = install.table_number("apr_base.gda", 1, "Height").expect("a height") as f32;
    let (mut app, entity) = emitter_app(install, false);
    let body = held_on_body(&mut app, entity);
    let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
    // The cut moved the model; the object stays where it was.
    rules::rules_mut(app.world_mut()).place_mut(id).unwrap().position =
        paragon_core::math::Vec3::new(-50.0, -60.0, 0.0);
    step(&mut app);
    let places = app
        .world()
        .get::<CreatureEmitter>(entity)
        .unwrap()
        .places
        .expect("placed");
    let expected = Vec3::new(10.0, 20.0, height * 0.5);
    assert!((places.0 - expected).length() < 1e-4, "{:?}", places.0);
    assert!((heard_at(&app, body) - expected).length() < 1e-4);
}

/// 0x006AA74C: the controlled creature's emitters are placed but their sounds are given no preset, and the
/// countdown is drawn all the same (0x006AA6FE comes before the test): the CRT stream moves on, in the creature's
/// turn.
#[test]
fn the_controlled_creatures_emitters_take_no_preset() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (mut app, entity) = emitter_app(install, true);
    let body = held_on_body(&mut app, entity);
    let mut stream = *app.world().resource::<paragon_core::random::Randoms>();
    turn(&mut app, entity);
    step(&mut app);
    let (at, preset) = app.world().resource::<Mixer>().place_and_preset(body).expect("alive");
    assert!(at.is_some_and(|p| p.z > 0.0), "{at:?}");
    assert_eq!(preset, "");
    stream.crt_rand();
    assert_eq!(*app.world().resource::<paragon_core::random::Randoms>(), stream);
    let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
    let countdown = rules::rules(app.world()).movement_sound_state(id).unwrap().reverb.0;
    assert!((0.3..0.5).contains(&countdown), "{countdown}");
}

/// The movement sounds' part of a creature's client update (`UpdateMovementSoundState` 0x006AD8F0, CALL 0x006BD53A
/// in `AIUpdate` 0x006BD4D0) shall run in the client pass, after the gate (`ThrottleUpdate` 0x006A5200, whose turns
/// it walks) and the movement with its root motion, and before the look-at (`UpdateLookAt` 0x0069EAF0, CALL
/// 0x006BD575); and in no schedule of `Update` itself, where it would draw the CRT stream outside the rules' frame
/// (#577).
#[test]
fn the_movement_sounds_turns_run_in_the_client_pass_before_the_look_at() {
    let mut app = App::new();
    app.add_plugins((
        crate::frame::FrameOrderPlugin,
        CreatureSoundPlugin,
        crate::creature::root_motion::RootMotionPlugin,
        crate::creature::lookat::LookAtPlugin,
        crate::creature::update_gate::UpdateGatePlugin,
    ));
    let order = app
        .world_mut()
        .schedule_scope(crate::scripting::world_pass::ClientPass, |world, pass| {
            pass.initialize(world).unwrap();
            let key = |set: bevy::ecs::schedule::InternedSystemSet| {
                *pass
                    .graph()
                    .systems_in_set(set)
                    .unwrap()
                    .iter()
                    .next()
                    .expect("in the pass")
            };
            let turns = key(movement_sound_turns.into_system_set().intern());
            let look = key(crate::creature::lookat::update_look_at.into_system_set().intern());
            let gate = key(crate::creature::update_gate::UpdateGateSet.intern());
            let roots = key(crate::creature::root_motion::RootMotionSet.intern());
            // The built pass's systems in their run order.
            let order: Vec<_> = pass.systems().unwrap().map(|(k, _)| k).collect();
            let at = |k| order.iter().position(|&o| o == k).unwrap();
            (at(gate), at(roots), at(turns), at(look))
        });
    let (gate, roots, turns, look) = order;
    assert!(gate < turns, "after the gate: {order:?}");
    assert!(roots < turns, "after the root motion: {order:?}");
    assert!(turns < look, "before the look-at: {order:?}");
    let turns_type = IntoSystem::into_system(movement_sound_turns).system_type();
    let in_update = app.world_mut().schedule_scope(Update, |world, schedule| {
        schedule.initialize(world).unwrap();
        schedule
            .systems()
            .is_ok_and(|mut systems| systems.any(|(_, system)| system.system_type() == turns_type))
    });
    assert!(!in_update, "not in Update");
}

/// Where a voice is heard from.
fn heard_at(app: &App, v: VoiceId) -> Vec3 {
    let (at, _) = app.world().resource::<Mixer>().place_and_preset(v).expect("alive");
    at.expect("3-D")
}

/// `SoundEmitter::FlushTransformToInstances` (0x005B7710): each instance the emitter holds is put at the emitter's
/// place (`Set3DPosition` 0x005B67D0, CALL 0x005B7761). A 3-D voice is moved; a voice heard as it is has no place
/// to take (`Set3DPosition` returns on an instance with no 3-D event, 0x005B67D4), and an instance that has ended
/// is not there to move (the null skip, 0x005B7753).
#[test]
fn flush_transform_to_instances_0x005b7710_moves_a_3d_sound_and_no_other() {
    let mut mixer = test_mixer();
    let held = test_voice(&mut mixer, Vec3::ZERO);
    let flat = mixer.play(test_spec());
    let to = Vec3::new(1.0, 2.0, 3.0);
    mixer.place_event(held, to, None);
    mixer.place_event(flat, to, None);
    let ended: VoiceId = 9999;
    mixer.place_event(ended, to, None);
    assert_eq!(mixer.place_and_preset(held).expect("alive").0, Some(to));
    assert_eq!(mixer.place_and_preset(flat).expect("alive").0, None);
    assert!(mixer.place_and_preset(ended).is_none());
}

/// 0x005B7730..0x005B7781: every instance an emitter holds is moved with it, none left out: the body's emitter
/// holds the two feet's and the two foley slots' (attached at `InitMembers` 0x006B4070) and the sounds played on
/// it, the weapon's the sounds played on it. The creature moves and the next update moves them all to its new
/// places.
#[test]
fn flush_transform_to_instances_0x005b7710_every_sound_an_emitter_holds_follows_it() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (mut app, entity) = emitter_app(install, false);
    let mut mixer = app.world_mut().resource_mut::<Mixer>();
    let [left, right, foley_a, foley_b, body, weapon] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
    let mut state = emitter(&mut app, entity);
    state.feet[0] = Some(left);
    state.feet[1] = Some(right);
    state.foley[0] = Some(foley_a);
    state.foley[1] = Some(foley_b);
    state.body.push(body);
    state.weapon.push(weapon);
    step(&mut app);
    app.world_mut()
        .entity_mut(entity)
        .insert(Transform::from_translation(crate::coords::to_bevy(Vec3::new(
            30.0, 40.0, 0.0,
        ))));
    step(&mut app);
    let (at_body, at_weapon) = app
        .world()
        .get::<CreatureEmitter>(entity)
        .unwrap()
        .places
        .expect("placed");
    assert!(
        (at_body.x - 30.0).abs() < 1e-4 && (at_body.y - 40.0).abs() < 1e-4,
        "{at_body:?}"
    );
    for v in [left, right, foley_a, foley_b, body] {
        assert_eq!(heard_at(&app, v), at_body, "{v}");
    }
    assert_eq!(heard_at(&app, weapon), at_weapon);
}

/// 0x005B7755 and 0x005B7784: an emitter that has not moved since its last flush leaves its instances where the
/// last one put them; they are at its place all the same.
#[test]
fn flush_transform_to_instances_0x005b7710_an_unmoved_emitter_leaves_its_sounds_at_its_place() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (mut app, entity) = emitter_app(install, false);
    let body = held_on_body(&mut app, entity);
    step(&mut app);
    let first = heard_at(&app, body);
    step(&mut app);
    assert_eq!(heard_at(&app, body), first);
    let places = app
        .world()
        .get::<CreatureEmitter>(entity)
        .unwrap()
        .places
        .expect("placed");
    assert_eq!(heard_at(&app, body), places.0);
}

/// Silent creatures with no active voices are skipped lazily by `update_sound_emitters` (no `CreatureEmitter` record inserted);
/// once an emitter's held voices end, its cached `places` are cleared so a later clip event computes a fresh pose.
#[test]
fn flush_transform_to_instances_0x005b7710_silent_emitter_is_skipped_until_it_sounds() {
    let (mut app, entity) = emitter_app(empty_install(), false);
    step(&mut app);
    assert!(
        app.world().get::<CreatureEmitter>(entity).is_none(),
        "silent creature must not allocate a CreatureEmitter record"
    );

    // An emitter whose voices have all ended unregisters them and clears stale cached places.
    {
        let mut state = emitter(&mut app, entity);
        state.body.push(ENDED);
        state.places = Some((Vec3::ZERO, Vec3::ZERO));
    }
    step(&mut app);
    let state = app.world().get::<CreatureEmitter>(entity).unwrap();
    assert!(state.body.is_empty() && state.weapon.is_empty());
    assert!(state.places.is_none(), "stale places cleared once all voices end");

    // Once a live voice is held, the emitter is placed and the voice follows it.
    let body = held_on_body(&mut app, entity);
    step(&mut app);
    let places = app
        .world()
        .get::<CreatureEmitter>(entity)
        .unwrap()
        .places
        .expect("placed");
    assert_eq!(heard_at(&app, body), places.0);
}

/// An instance that has ended: an id the mixer does not hold.
const ENDED: VoiceId = 9999;

/// `SoundManager::UnregisterInstance` (0x005B7AC0, CALL 0x005B7B9D in the loop over every emitter, 0x005B7B14): the
/// ended instance leaves every emitter that holds it, the body's and the weapon's alike.
#[test]
fn unregister_instance_0x005b7ac0_every_emitter_drops_the_ended_instance() {
    let mut mixer = test_mixer();
    let [body, weapon] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
    assert!(!mixer.alive(ENDED));
    let mut voice = CreatureEmitter::default();
    voice.body.extend([body, ENDED]);
    voice.weapon.extend([ENDED, weapon]);
    voice.unregister_ended(&mixer);
    assert_eq!(voice.body, vec![body]);
    assert_eq!(voice.weapon, vec![weapon]);
}

/// `VectorRemoveValue` (0x004E9640, `std::remove` then `erase`): every copy of the instance leaves the list, and
/// the others stay in their order.
#[test]
fn unregister_instance_0x005b7ac0_drops_every_copy_and_keeps_the_others_in_order() {
    let mut mixer = test_mixer();
    let [a, b, c] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
    let mut voice = CreatureEmitter::default();
    voice.body.extend([a, ENDED, b, ENDED, c]);
    voice.unregister_ended(&mixer);
    assert_eq!(voice.body, vec![a, b, c]);
}

/// 0x005B7B8C and 0x005B7B53: an emitter that does not hold the instance keeps what it holds, and one holding
/// nothing stays empty.
#[test]
fn unregister_instance_0x005b7ac0_leaves_an_emitter_without_it_as_it_is() {
    let mut mixer = test_mixer();
    let [a, b] = std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO));
    let mut voice = CreatureEmitter::default();
    voice.body.extend([b, a]);
    voice.unregister_ended(&mixer);
    assert_eq!(voice.body, vec![b, a]);
    assert!(voice.weapon.is_empty());
}

/// Once dropped, the ended instance is not reached by the emitters' later work: `SetReverbPresetName` (0x005B76B0)
/// gives the name to the instances still held, and the dropped one is not in the mixer to take it.
#[test]
fn unregister_instance_0x005b7ac0_a_dropped_instance_takes_no_later_name() {
    let mut mixer = test_mixer();
    let held = test_voice(&mut mixer, Vec3::ZERO);
    let mut voice = CreatureEmitter::default();
    voice.body.extend([ENDED, held]);
    voice.unregister_ended(&mixer);
    voice.set_reverb_preset_name(&mut mixer, "cave");
    assert_eq!(voice.body, vec![held]);
    assert_eq!(mixer.place_and_preset(held).expect("alive").1, "cave");
    assert!(mixer.place_and_preset(ENDED).is_none());
}

#[cfg(feature = "gui")]
#[test]
fn picker_clone_keeps_its_emitter_voices_at_the_stage_position() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (mut app, drawing) = emitter_app(install, false);
    let creature = crate::scripting::objects::drawn_id(app.world(), drawing).unwrap();
    let stage_pos = Vec3::new(3000.0, -2.5, 1.0);
    let clone = app
        .world_mut()
        .spawn((
            crate::ui::picker_stage::PickerClone(creature),
            Transform::from_translation(crate::coords::to_bevy(stage_pos)),
            GlobalTransform::from_translation(crate::coords::to_bevy(stage_pos)),
        ))
        .id();
    let body = held_on_body(&mut app, clone);
    step(&mut app);
    assert!(app.world().get::<CreatureEmitter>(drawing).is_none());
    let places = app
        .world()
        .get::<CreatureEmitter>(clone)
        .and_then(|v| v.places)
        .expect("picker clone retained");
    assert!((places.0.x - stage_pos.x).abs() < 1e-3, "places={places:?}");
    assert!((places.0.y - stage_pos.y).abs() < 1e-3, "places={places:?}");
    assert!(places.0.z > stage_pos.z, "raised by half height: {places:?}");
    assert_eq!(heard_at(&app, body), places.0);
}

fn empty_install() -> Arc<Index> {
    Arc::new(Index::build(&std::env::temp_dir().join("paragon-empty-emitter-install"), None, None).unwrap())
}

fn emitter(app: &mut App, entity: Entity) -> Mut<'_, CreatureEmitter> {
    if app.world().get::<CreatureEmitter>(entity).is_none() {
        app.world_mut().entity_mut(entity).insert(CreatureEmitter::default());
    }
    app.world_mut().get_mut::<CreatureEmitter>(entity).unwrap()
}

#[test]
fn first_clip_events_share_state_and_stop_all_sees_them_in_the_same_frame() {
    let (mut app, entity) = emitter_app(empty_install(), false);
    crate::audio::mixer::tests::cache_test_sound(app.world().resource::<Mixer>());
    app.init_resource::<Time<Real>>()
        .init_resource::<Listener>()
        .add_message::<ClipSound>()
        .add_message::<StopAllSounds>()
        .add_systems(
            Update,
            (clip_sounds, stop_all_sounds).chain().after(update_sound_emitters),
        );
    for stop in [false, true] {
        app.world_mut().entity_mut(entity).remove::<CreatureEmitter>();
        for id in [20, 28] {
            app.world_mut().write_message(ClipSound {
                entity,
                id,
                clip: "walk".into(),
                text: "fixture/loop".into(),
                weight: 1.0,
            });
        }
        if stop {
            app.world_mut().write_message(StopAllSounds(entity));
        }
        step(&mut app);
        let state = app.world().get::<CreatureEmitter>(entity).unwrap();
        assert_eq!(state.body.len(), if stop { 0 } else { 2 });
        assert!(state.places.is_some());
    }
}

#[test]
fn lost_drawing_and_replacement_drop_only_emitter_bookkeeping() {
    let (mut app, drawing) = emitter_app(empty_install(), false);
    let creature = crate::scripting::objects::drawn_id(app.world(), drawing).unwrap();
    let voice = held_on_body(&mut app, drawing);
    app.world_mut()
        .entity_mut(drawing)
        .insert(BodyReverb("hall".into()))
        .remove::<crate::scripting::Draws>();
    step(&mut app);
    assert!(app.world().get::<CreatureEmitter>(drawing).is_none());
    assert!(app.world().get::<BodyReverb>(drawing).is_none());
    let replacement = crate::scripting::objects::spawn_drawing(app.world_mut(), creature, Transform::IDENTITY);
    assert!(app.world().get::<CreatureEmitter>(replacement).is_none());
    let next = held_on_body(&mut app, replacement);
    app.world_mut().despawn(replacement);
    step(&mut app);
    let mixer = app.world().resource::<Mixer>();
    for id in [voice, next] {
        assert!(mixer.alive(id) && !mixer.is_stopping(id));
    }
}

/// InitMembers (0x006B4070) attaches the movement instances before any foot falls.
/// SetReverbPresetName (0x005B76B0) reaches them even when idle, and the next
/// PlayMovementSoundInstance (0x006AA940) starts the foot's sound on that instance.
#[test]
fn idle_movement_slot_keeps_reverb() {
    use paragon_core::ai::pathfinding::grid::{Grid, WalkGrid};
    use paragon_data::placeable_types::InstallPlaceableTypes;

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (mut app, entity) = emitter_app(install.clone(), false);
    let creature = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
    let area = rules::rules(app.world()).place(creature).unwrap().area;
    let stone = WalkGrid::new(Grid {
        columns: 1,
        rows: 1,
        cell_size: 50.0,
        cells: vec![0],
        heights: vec![0],
        sounds: vec![5],
        ..default()
    });
    rules::rules_mut(app.world_mut()).set_walk_grid(area, stone, Arc::new(InstallPlaceableTypes::new(install.clone())));
    app.world_mut().resource_mut::<Mixer>().bank = Arc::new(crate::audio::soundbank::SoundBank::from_install(install));
    app.insert_resource(crate::world::level::ShownArea(Some(area)))
        .init_resource::<Time<Real>>()
        .init_resource::<Listener>()
        .add_message::<ClipSound>()
        .add_systems(Update, clip_sounds.after(update_sound_emitters));
    turn(&mut app, entity);
    step(&mut app);
    assert_eq!(app.world().get::<BodyReverb>(entity).unwrap().0, "cave");
    app.world_mut().write_message(ClipSound {
        entity,
        id: 14,
        clip: "walk".into(),
        text: "Right|Scuff".into(),
        weight: 1.0,
    });
    step(&mut app);
    let emitter = app.world().get::<CreatureEmitter>(entity).expect("foot down");
    let foot = *emitter.feet.iter().flatten().next().expect("stone scuff");
    assert_eq!(
        app.world().resource::<Mixer>().place_and_preset(foot).unwrap().1,
        "cave"
    );
}

#[test]
fn voice_playback_obeys_the_same_music_group_rule_as_other_instances() {
    use crate::audio::mixer::tests::event_named;

    for (path, allowed) in [("music/theme/main", false), ("music/cutscene/switch", true)] {
        let mut mixer = test_mixer();
        let mut event = event_named(path, &["#duck:movement,1,0,1,-6"]);
        Arc::make_mut(&mut event.fev).events[0].event.category = "music".into();
        mixer.bank.cache_test_project("music", event.fev);
        let event = mixer.bank.event(path).expect("the theme can load both events");
        let voice = start_voice(&mut mixer, &Listener::default(), Some(&event), Vec3::ZERO, "");
        assert_eq!(voice.is_some(), allowed, "{path}");
    }
}

/// `CCCreature::SetStealthEnabled` (0x006A2400): toggling stealth updates the volume of already-playing footstep
/// and movement-foley slot voices live while leaving non-movement body voices unchanged.
#[test]
fn toggling_stealth_updates_playing_movement_slot_voices_live() {
    let (mut app, entity) = emitter_app(empty_install(), false);
    let creature = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
    app.world_mut().resource_mut::<Mixer>().settings.stealth_db = Some(-12.0);
    let [foot, foley, body] = {
        let mut mixer = app.world_mut().resource_mut::<Mixer>();
        std::array::from_fn(|_| test_voice(&mut mixer, Vec3::ZERO))
    };
    {
        let mut state = emitter(&mut app, entity);
        state.feet[0] = Some(foot);
        state.foley[0] = Some(foley);
        state.body.push(body);
    }

    rules::rules_mut(app.world_mut())
        .creature_mut(creature)
        .unwrap()
        .concealment
        .stealth_mode = 1;
    step(&mut app);
    let stealth_gain = paragon_core::audio::event_properties::decibels_to_gain(-12.0);
    let mixer = app.world().resource::<Mixer>();
    assert_eq!(mixer.voice_volume(foot), Some(stealth_gain));
    assert_eq!(mixer.voice_volume(foley), Some(stealth_gain));
    assert_eq!(mixer.voice_volume(body), Some(1.0));

    rules::rules_mut(app.world_mut())
        .creature_mut(creature)
        .unwrap()
        .concealment
        .stealth_mode = 0;
    step(&mut app);
    let mixer = app.world().resource::<Mixer>();
    assert_eq!(mixer.voice_volume(foot), Some(1.0));
    assert_eq!(mixer.voice_volume(foley), Some(1.0));
    assert_eq!(mixer.voice_volume(body), Some(1.0));
}
