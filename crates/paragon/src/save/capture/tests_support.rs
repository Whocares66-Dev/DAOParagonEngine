//! What the capture's tests share.

use crate::save::capture::object_records::creature_of;
use bevy::prelude::*;
use daolib_sys::save::SavedCreature;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;

/// A world with the party in an area, and a creature of each tag in it with its follower state.
pub(super) fn party_world(members: &[(&str, i32)]) -> (World, Vec<u32>) {
    let mut world = World::default();
    let area = world.add(
        ObjectType::Area,
        "tst100ar",
        "tst100ar",
        2,
        paragon_core::math::Vec3::ZERO,
    );
    paragon_core::game::party::membership::adopt_party(&mut world, area);
    let ids = members
        .iter()
        .map(|&(tag, state)| {
            let id = world.add(ObjectType::Creature, tag, tag, area, paragon_core::math::Vec3::ZERO);
            paragon_core::game::party::membership::restore_follower_state(&mut world, id, state);
            id
        })
        .collect();
    (world, ids)
}

/// A world with the party in an area and one creature of it outside the party, which `set` changes; the creature's
/// record as `CCCreature::SaveToStruct` (0x006B2470) writes it.
pub(super) fn written(set: impl FnOnce(&mut World, u32)) -> SavedCreature {
    let (mut world, _) = party_world(&[]);
    let area = world.get(world.hero()).map_or(u32::MAX, |h| h.area);
    let c = world.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
    set(&mut world, c);
    creature_of(&world, c, false, &|_, _| None).expect("creature")
}

pub(super) fn placed(tag: &str, at: [f32; 3]) -> crate::world::area::Placed {
    crate::world::area::Placed::from(&daolib_sys::AreaObject {
        template: String::new(),
        tag: tag.into(),
        at,
        turn: [0.0, 0.0, 0.0, 1.0],
        active: true,
        importance: 0,
        vars: Vec::new(),
        floats: Vec::new(),
        texts: Vec::new(),
        state: 0,
        rooms: (-1, -1),
        weapons_drawn: false,
        map_note: None,
        fields: Default::default(),
        reactions: Default::default(),
    })
}

pub(super) fn audio_area() -> crate::world::area::Area {
    use crate::world::area::{Area, Trigger};
    let ring = |at: Vec3| {
        vec![
            at.truncate(),
            at.truncate() + Vec2::X * 4.0,
            at.truncate() + Vec2::Y * 4.0,
        ]
    };
    let (a, b) = (Vec3::new(10.0, 10.0, 0.0), Vec3::new(30.0, 10.0, 0.0));
    let mut region = placed("sounds_region", a.to_array());
    region.at = a;
    let mut music = placed("music_region", b.to_array());
    music.at = b;
    Area {
        tag: "tst100ar_audio".into(),
        sounds: vec![daolib_sys::AreaSound {
            tag: "amb_a".into(),
            active: true,
            ..Default::default()
        }],
        triggers: vec![
            Trigger {
                placed: region,
                kind: 4,
                class: 4,
                script: String::new(),
                outline: ring(a),
                geometry: Vec::new(),
                reverb: "cave".into(),
                sounds: vec![daolib_sys::AreaSound {
                    tag: "in_region".into(),
                    active: true,
                    ..Default::default()
                }],
                music: Default::default(),
                saved_music: None,
            },
            Trigger {
                placed: music,
                kind: 5,
                class: 5,
                script: String::new(),
                outline: ring(b),
                geometry: Vec::new(),
                reverb: String::new(),
                sounds: Vec::new(),
                music: daolib_sys::MusicRegion {
                    enter_state: 3,
                    enter_delay_ms: 500,
                    exit_state: 1,
                    exit_delay_ms: 2000,
                },
                saved_music: None,
            },
        ],
        ..Default::default()
    }
}
