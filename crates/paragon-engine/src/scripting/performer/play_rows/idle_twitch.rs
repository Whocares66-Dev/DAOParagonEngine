//! Supply the body's state and its ObjectTimer to the creature's idle twitch (0x006AB6E0).

use crate::creature::clipset::rows_in;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::rules;
use crate::scripting::world_pass::PassCreature;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::ai::ai_slice::{SliceState, ms_of};
use paragon_core::animation::idle_twitch::{Frame, Party, update, update_with};
use paragon_core::animation::playing::PlayingRows;
use std::cell::LazyCell;

pub(in crate::scripting) fn idle_twitch(world: &mut World) {
    let (Some(pass), Some(time)) = (world.get_resource::<PassCreature>(), world.get_resource::<Time>()) else {
        return;
    };
    let object = pass.id;
    let frame = Frame {
        elapsed_ms: world
            .resource::<SliceState>()
            .update_ms(object, ms_of(time.delta_secs())) as i32,
        playing: pass.entity.and_then(|e| rows_in(world, e)).map(PlayingRows::current),
        combat_trees: pass
            .entity
            .and_then(|e| world.get::<Performer>(e))
            .is_some_and(|p| p.clips.combat_trees()),
    };
    let install = Install::of(world);
    let rules = rules::rules_mut(world);
    let party = Party {
        controlled: paragon_core::game::party::selection::controlled(rules.party_state()),
        mode: rules.game_mode_controller().mode(),
    };
    if let Some(install) = install {
        let data = LazyCell::new(|| InstallData::new(&install, None));
        update_with(rules, object, &party, &frame, || &*data);
    } else {
        rules.with_installed_tables(|game| update(game.world, object, &party, &frame, game.tables));
    }
}
