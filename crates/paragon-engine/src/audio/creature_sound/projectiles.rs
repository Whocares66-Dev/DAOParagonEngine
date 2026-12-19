use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;
use paragon_core::game::effects::projectiles::Projectile;
use paragon_core::tables::prj_base;

use super::{StartEvent, play_event, start_event};
use crate::audio::mixer::{EventOwner, Listener, Mixer, VoiceId};
use crate::scripting::install_data::InstallData;
use crate::vector::ToGlam;
use crate::world::level::Install;

/// The impact resolved at the instant the projectile hit (0x007E9147) or struck a wall (0x007E67F0).
#[derive(Message, Clone, Debug)]
pub struct ProjectileSound {
    pub path: String,
    pub at: Vec3,
}

/// One flying event per projectile, even when several share a shooter and target or cross in flight.
#[derive(Resource, Default)]
pub(super) struct Flights(EntityHashMap<Option<VoiceId>>);

/// CProjectile::Launch (0x007E80E0) starts the event at the actual release point. UpdateFlying
/// (0x007E9170) moves it with the projectile, and Arrive (0x007E90B0) stops it after playing the impact.
pub(super) fn projectile_sounds(
    mut mixer: ResMut<Mixer>,
    mut flights: ResMut<Flights>,
    mut events: MessageReader<ProjectileSound>,
    install: Res<Install>,
    listener: Res<Listener>,
    projectiles: Query<(Entity, &Projectile)>,
) {
    for hit in events.read() {
        play_event(&mut mixer, &listener, &hit.path, hit.at, true, &[], "projectile hit");
    }
    flights.0.retain(|entity, instance| {
        if let Ok((_, p)) = projectiles.get(*entity)
            && p.in_flight()
        {
            if let Some(id) = *instance {
                mixer.place_event(id, p.flying.at.glam(), None);
            }
            return true;
        }
        if let Some(id) = *instance {
            mixer.stop_event(id, false);
        }
        false
    });
    for (entity, p) in &projectiles {
        if !p.in_flight() || !p.flying.launched() {
            continue;
        }
        flights.0.entry(entity).or_insert_with(|| {
            let data = InstallData::new(&install.0, None);
            let path = prj_base::sound_flying(&data, p.kind).unwrap_or_default();
            start_event(
                &mut mixer,
                &listener,
                StartEvent {
                    path: path.trim(),
                    at: p.flying.at.glam(),
                    attenuated: true,
                    keep: true,
                    owner: EventOwner::Caller,
                    cutscene_scale: false,
                    values: &[],
                    what: "projectile",
                },
            )
            .first()
            .copied()
        });
    }
}

#[test]
fn overlapping_shots_move_and_stop_independently() {
    use crate::audio::mixer::tests::test_mixer;
    use crate::scripting::install_data::test_table;
    use paragon_core::game::{combat::ability::Flight, effects::projectiles::Phase};
    use paragon_core::math::Vec3 as Point;
    use paragon_formats::gda::Cell::{Float, Int, Text};
    use std::sync::Arc;

    let install = paragon_assets::Index::build(&std::env::temp_dir().join("projectile_audio"), None, None).unwrap();
    install.add_virtual_file(
        "base",
        "m2da_base.gda",
        test_table(&["ID", "Worksheet"], &[&[Int(4), Text("prj_".into())]]),
    );
    install.add_virtual_file(
        "base",
        "prj_base.gda",
        test_table(
            &["ID", "SoundFlying", "InitialSpeed"],
            &[&[Int(1), Text("fixture/loop".into()), Float(2.0)]],
        ),
    );
    let flight = Flight::read(&InstallData::new(&install, None), 1).unwrap();
    let mixer = test_mixer();
    crate::audio::mixer::tests::cache_test_sound(&mixer);
    let mut event = mixer.bank.event("fixture/loop").unwrap();
    Arc::make_mut(&mut event.fev).events[0].event.mode = paragon_core::audio::event::MODE_3D;
    mixer.bank.cache_test_project("fixture", event.fev);
    let mut app = App::new();
    app.add_message::<ProjectileSound>()
        .init_resource::<Listener>()
        .init_resource::<Flights>()
        .insert_resource(Install(Arc::new(install)))
        .insert_resource(mixer)
        .add_systems(Update, projectile_sounds);
    let mut p = Projectile {
        kind: 1,
        owner: 100,
        target: 200,
        phase: Phase::Flying,
        ..default()
    };
    p.flying
        .update(&flight, 0.016, Point::Y, 0., 100, 200, &mut || 0, &mut |_, _, _| None);
    let a = app.world_mut().spawn(p.clone()).id();
    let b = app.world_mut().spawn(p).id();
    app.update();

    let flights = app.world().resource::<Flights>();
    let first = flights.0[&a].unwrap();
    let second = flights.0[&b].unwrap();
    app.world_mut().get_mut::<Projectile>(a).unwrap().flying.at = Point::X;
    app.world_mut().get_mut::<Projectile>(b).unwrap().phase = Phase::Removed;
    app.update();
    let mixer = app.world().resource::<Mixer>();
    assert!(!mixer.is_stopping(first));
    assert!(mixer.is_stopping(second));
    assert_eq!(mixer.place_and_preset(first).unwrap().0, Some(Vec3::X));

    app.world_mut().despawn(a);
    app.update();
    assert!(app.world().resource::<Mixer>().is_stopping(first));
}
