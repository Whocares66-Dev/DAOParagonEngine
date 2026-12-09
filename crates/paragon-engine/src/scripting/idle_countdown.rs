//! Advance idle twitch countdowns from ECS state and invoke the rules when needed.

use super::{Draws, performer, world_pass};
use bevy::prelude::*;

/// Whether this turn needs the idle twitch rules to roll a countdown or queue orders.
#[derive(Resource, Default)]
pub(super) struct TwitchNeedsRules(bool);

pub(super) fn twitch_needs_rules(frame: Res<TwitchNeedsRules>) -> bool {
    frame.0
}

/// Advance an existing idle countdown. Its first roll, command resets and expired countdowns go through the
/// core rule, which owns the random draws, weapons and order queue.
pub(super) fn tick_idle_countdown(
    pass: Res<world_pass::PassCreature>,
    time: Option<Res<Time>>,
    install: Option<Res<crate::world::level::Install>>,
    slice: Res<paragon_core::ai::ai_slice::SliceState>,
    party: Res<paragon_core::game::party::PartyData>,
    mut needs_rules: ResMut<TwitchNeedsRules>,
    body: TwitchBody,
) {
    use paragon_core::animation::idle_twitch::{can_tick_countdown, tick_countdown};
    let TwitchBody {
        objects,
        drawings,
        ids,
        rows,
        parts,
        mut countdowns,
        resets,
    } = body;
    needs_rules.0 = false;
    let (Some(time), Some(_)) = (time, install) else { return };
    if objects.entity(pass.id).is_some_and(|e| resets.contains(e)) {
        needs_rules.0 = true;
        return;
    }
    let Some(entity) = pass.entity else { return };
    let (Ok(draws), Some(rows)) = (drawings.get(entity), rows.of(entity)) else {
        return;
    };
    let Ok(id) = ids.get(draws.0) else { return };
    let Some(object) = objects.entity(id.0) else { return };
    let Ok(mut countdown) = countdowns.get_mut(object) else {
        needs_rules.0 = true;
        return;
    };
    let Ok((_, place, activity, creature, orders)) = parts.get(object) else {
        return;
    };
    if !can_tick_countdown(creature, orders, Some(rows.current())) {
        return;
    }
    let Some(place) = place else { return };
    let nearby = || {
        party
            .membership
            .active()
            .iter()
            .filter_map(|&m| objects.entity(m))
            .any(|m| {
                parts.get(m).is_ok_and(|(object, place_of_member, ..)| {
                    use paragon_core::world::state::object::ObjectType;
                    object.kind == ObjectType::Creature
                        && place_of_member.is_some_and(|member| {
                            let delta = place.position - member.position;
                            delta.x * delta.x + delta.y * delta.y < 2500.0
                        })
                })
            })
    };
    if activity.is_none_or(|a| a.ai_level.level < 2) && !nearby() {
        return;
    }
    let elapsed = slice.update_ms(id.0, paragon_core::ai::ai_slice::ms_of(time.delta_secs())) as i32;
    let mut left = *countdown;
    if tick_countdown(&mut left, elapsed) {
        needs_rules.0 = true;
    } else if *countdown != left {
        *countdown = left;
    }
}

type TwitchParts = (
    &'static paragon_core::world::state::object::Object,
    Option<&'static paragon_core::world::state::object::place::Place>,
    Option<&'static paragon_core::world::state::activity::Activity>,
    Option<&'static paragon_core::game::combat::CreatureData>,
    Option<&'static paragon_core::game::commands::queue::Orders>,
);

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct TwitchBody<'w, 's> {
    objects: Res<'w, paragon_core::world::state::object_table::Objects>,
    drawings: Query<'w, 's, &'static Draws, (With<performer::Performer>, With<crate::creature::clipset::ClipSet>)>,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    rows: crate::creature::clipset::Rows<'w, 's>,
    parts: Query<'w, 's, TwitchParts>,
    countdowns: Query<'w, 's, &'static mut paragon_core::animation::idle_twitch::TwitchCountdown>,
    resets: Query<'w, 's, (), With<paragon_core::animation::idle_twitch::TwitchReset>>,
}
