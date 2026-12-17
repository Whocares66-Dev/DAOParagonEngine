//! A follower's combat start run on the game's own scripts over a loaded save, its commands stepped by core's bare host.
//! A hostile seen puts the game in combat mode and `module_core` puts the party in combat state, the follower's weapons
//! drawn by a silent Sheathing (`CCCreature::EnterCombat` 0x006ABA40; `EndShared` 0x00746900 raises no
//! COMMAND_COMPLETE for it). The follower then stands until the party is allowed to attack: the player's attack's
//! COMMAND_PENDING queues a Wait on each idle member (`AI_SetPartyAllowedToAttack`, DAOLib dev/PARTY.md), whose
//! COMMAND_COMPLETE runs `AI_DetermineCombatRound`. No event of Paragon's own wakes it.

use crate::save::test_support::{InstallHost, InstallScripts, world_from_save};
use paragon_core::frame::{OpenHost, update_creatures};
use paragon_core::game::carry_out::tests::{Bare, step_in};
use paragon_core::game::commands::queue::queue_player_command;
use paragon_core::game::commands::{ATTACK, CommandData, MOVE_TO_LOCATION, SHEATHING, WAIT};
use paragon_core::game::party::{membership, selection};
use paragon_core::scripting::events::dispatch;
use paragon_core::world::World;

/// The save the scenario loads: the hero, Alistair, Daveth and Jory at Ostagar's camp.
const SAVE: &str = "AgyMage/Slot_134";

/// The frame the scenario steps by.
const FRAME_MS: f32 = 50.0;
const FRAME_SECONDS: f64 = 0.05;

fn commands(world: &World, id: u32) -> (Option<i32>, Vec<i32>) {
    world.orders(id).map_or((None, Vec::new()), |o| {
        (
            o.current.as_ref().map(|c| c.kind),
            o.commands.iter().map(|c| c.kind).collect(),
        )
    })
}

#[test]
fn a_follower_joins_the_fight_once_the_player_attacks() {
    let (Some(install), Some(game)) = (crate::test_support::install(), crate::test_support::game()) else {
        return;
    };
    let Ok(file) = crate::save::savegame::open(SAVE, |_| {}) else {
        return;
    };
    // The world's script machine lives as long as the world: the install, its talk tables and its data with it.
    let talks: &'static crate::talk_tables::Talks =
        Box::leak(Box::new(crate::talk_tables::Talks::new(install.clone()).0));
    let install: &'static paragon_assets::Index = Box::leak(Box::new(install));
    let mut world = world_from_save(&game, install, talks, &file.save);
    let data: &'static crate::install_data::InstallData<'static> =
        Box::leak(Box::new(crate::install_data::InstallData::new(install, Some(talks))));
    let mut scripts = InstallScripts::new(install);
    world.set_script_host(std::sync::Arc::new(InstallHost {
        scripts: scripts.clone(),
        data,
    }));
    let hero = world.hero();
    let area = crate::save::test_support::add_area(&mut world);
    crate::save::test_support::put_party(&mut world, area);
    for (i, id) in membership::pool(&world).into_iter().enumerate() {
        world.move_place(id, Some(paragon_core::math::Vec3::new(i as f32 * 2.0, 0.0, 0.0)), None);
    }
    let follower = membership::pool(&world)
        .into_iter()
        .find(|&id| id != hero && membership::is_active_party_member(&world, id))
        .expect("an active follower");
    selection::set_selection_list(&mut world, &[hero], true);
    let foe = {
        let mut f = paragon_core::scripting::delivery::functions(&mut world);
        f.game.tables = data;
        f.game.scripts = Some(&mut scripts);
        let at = paragon_core::game::commands::Location {
            area,
            position: paragon_core::math::Vec3::new(0.0, 200.0, 0.0),
            facing: 0.0,
            orientation: None,
        };
        paragon_core::world::objects::create::create_object(&mut f.game, 32, "genlock_1", at, "", true, 0)
    };
    assert!(world.creature(foe).is_some(), "the foe made");
    world.standing_mut(foe).unwrap().allegiance.group = 1;
    // It walks in from beyond sight, hostile.
    world.move_place(foe, Some(paragon_core::math::Vec3::new(0.0, 6.0, 0.0)), None);

    let mut bodies: std::collections::HashMap<u32, Bare> = std::collections::HashMap::new();
    let mut frame = |world: &mut World, scripts: &mut InstallScripts<'static>| {
        // `update_creatures` advances the clock by the frame at its head.
        let now = (world.clock().now + FRAME_SECONDS) as f32;
        world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        dispatch(world, scripts, data);
        let mut f = paragon_core::scripting::delivery::functions(world);
        f.game.tables = data;
        f.game.scripts = Some(scripts);
        update_creatures(&mut f.game, FRAME_MS, false, &OpenHost, &mut |game, id| {
            if let Some(place) = game.world.creature(id).and(game.world.place(id)) {
                let body = bodies.entry(id).or_default();
                body.here = place.position;
                step_in(game, body, id, now);
            }
        });
    };
    // Two seconds for the party to see it: the mode turns to combat and the party is put in combat state, the follower's
    // weapons drawn silently (`CCCreature::EnterCombat` 0x006ABA40).
    for _ in 0..40 {
        frame(&mut world, &mut scripts);
    }
    assert_eq!(world.game_mode_controller().mode(), paragon_core::gui::GameMode::Combat);
    assert_eq!(
        commands(&world, follower),
        (None, Vec::new()),
        "the follower stands, not yet allowed to attack"
    );

    // The player orders the attack: its COMMAND_PENDING allows the party to attack (`AI_SetPartyAllowedToAttack`,
    // ai_main_h_2.nss:3357-3370), whose Wait's completion gives the follower its round.
    let mut f = paragon_core::scripting::delivery::functions(&mut world);
    f.game.tables = data;
    f.game.scripts = Some(&mut scripts);
    let attack = CommandData {
        kind: ATTACK,
        ints: vec![0],
        objects: vec![foe],
        ..CommandData::default()
    };
    queue_player_command(&mut f.game, hero, attack, true);
    drop(f);
    let mut seen = Vec::new();
    for _ in 0..60 {
        frame(&mut world, &mut scripts);
        let state = commands(&world, follower);
        if seen.last() != Some(&state) {
            seen.push(state);
        }
    }
    let fights = seen
        .iter()
        .any(|(current, _)| current.is_some_and(|kind| ![WAIT, SHEATHING, MOVE_TO_LOCATION].contains(&kind)));
    assert!(fights, "the follower got no round of its own: {seen:?}");
}
