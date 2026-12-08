//! The engine's idle twitch (`CCCreature::UpdateIdleTwitch` 0x006AB6E0).

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::world::state::object_table::ObjectId;

/// The engine's idle twitch (lib-agent-2, animidle 1.2: `CCCreature::UpdateIdleTwitch`, 0x006AB6E0): a creature out of
/// combat, in its pause (base animation row 1) with no current command, plays one of the twitches when its countdown
/// has run out.
///
/// The tests are the exe's, in its order (0x006AB708 to 0x006AB793): not in the combat state (0x006A2580), the pause
/// the base animation (0x006956B0 == 1), no current command (0x0073C600), and below AI level 2 a party member within 50
/// m on the ground (0x006AB749: 0x00630120, squared 2500); the countdown (`paragon_core::animation::idle_twitch`,
/// `ResetTwitchCountdown` 0x006A59D0) then runs down by the frame's time, so what it keeps while the creature is busy
/// is not lost. The creature's own update (`CCCreature::Update`) must run: active, not held, in an AI level list. The
/// pause is the recorded row (core's `PlayingRows`): a mover's is the movement controller's 0, a dead creature's its
/// death's.
///
/// The countdown is rolled at the creature's load (`OnCreated` 0x006C2118, its initial offset), at every command's end
/// (`EndShared`, core's `TwitchReset`) and when it runs out, whatever else happens then (0x006AB8DC). When it runs out
/// and the creature has no active ability with a blend tree (0x0071A530), the weapons are first brought to the area's
/// WeaponsDrawn (0x006A8580(0, 0), read 2026-10-23: a Sheathing queued at the back, a draw (int 0 = 1) where
/// WeaponsDrawn says so, else the toggle (2), with no delay, and no twitch follows); a creature with a weapon drawn
/// (0x007C34C0) stays; else the commands `paragon_core::animation::idle_twitch::queued_commands` gives are queued at
/// the back, a PlayAnimation 111 while the combat trees are on and the twitch itself, which then runs as any
/// PlayAnimation does. `rand()` is the C runtime's (`Randoms::crt_rand`), a stream of its own.
///
/// Exclusive, at the creature's turn in the world pass: the countdown and the commands it queues are core's.
pub(in crate::scripting) fn idle_twitch(
    install: Option<Res<crate::world::level::Install>>,
    time: Option<Res<Time>>,
    pass: Option<Res<crate::scripting::world_pass::PassCreature>>,
    mut commands: Commands,
    If(mut twitch): If<IdleTwitch>,
) {
    use paragon_core::animation::idle_twitch as idle;
    use paragon_core::game::commands::{CommandData, SHEATHING};
    let (Some(install), Some(time), Some(pass)) = (install, time, pass) else {
        return;
    };
    let ended = twitch.table.entity(pass.id).is_some_and(|entity| {
        let due = twitch.resets.contains(entity);
        if due {
            commands.entity(entity).remove::<idle::TwitchReset>();
        }
        due
    });
    let Some((entity, object, playing, combat_trees)) = pass.entity.and_then(|drawing| {
        let (draws, performer) = twitch.bodies.get(drawing).ok()?;
        let object = draws.id_in(&twitch.ids)?;
        Some((
            twitch.table.entity(object)?,
            object,
            twitch.rows.of(drawing)?.current(),
            performer.clips.combat_trees(),
        ))
    }) else {
        return;
    };
    let data = InstallData::new(&install.0, None);
    let mode = twitch.mode.mode();
    let base = |twitch: &IdleTwitch| {
        let controlled = paragon_core::game::party::selection::controlled(&twitch.party);
        let hostile = twitch_hostile(twitch, entity, controlled);
        (
            idle::base_ms(&data, mode, twitch.party.membership.active().contains(&object), hostile),
            hostile,
        )
    };
    let mut countdown = if let Ok(left) = twitch.countdowns.get(entity) {
        *left
    } else {
        let (base, hostile) = base(&twitch);
        idle::initial_countdown(&data, base, hostile, &mut twitch.random)
    };
    if ended {
        countdown = idle::reset_countdown(base(&twitch).0, &mut twitch.random);
    }
    let elapsed = twitch
        .slice
        .update_ms(object, paragon_core::ai::ai_slice::ms_of(time.delta_secs())) as i32;
    if let Ok((_, Some(place), activity, creature, _)) = twitch.parts.get(entity)
        && idle::can_tick_countdown(creature, twitch.orders.get(entity).ok(), Some(playing))
        && (activity.is_some_and(|a| a.ai_level.level >= 2) || twitch.party_near(place.position))
        && idle::tick_countdown(&mut countdown, elapsed)
        && let Some(creature) = creature
    {
        use paragon_core::world::game::Data;
        let drawn = creature.combat.weapons_drawn();
        let template = creature.combat.keeps_weapons_drawn();
        if !idle::has_blend_tree_ability(&creature.modal, |a| {
            data.m2da_string(idle::ABILITIES_TABLE, "BlendTree", a, "")
        }) {
            if drawn != template {
                let command = CommandData {
                    kind: SHEATHING,
                    ints: vec![if template { 1 } else { 2 }, 0],
                    silent: true,
                    ..default()
                };
                twitch.queue(entity, command);
            } else if !drawn {
                let row = idle::pick_pause_twitch_animation(mode, &mut twitch.random);
                for command in idle::queued_commands(combat_trees, row) {
                    twitch.queue(entity, command);
                }
                if row != 0 {
                    if let Ok(mut look) = twitch.looks.get_mut(entity) {
                        look.disable();
                    } else {
                        commands
                            .entity(entity)
                            .entry::<paragon_core::animation::looking::LookAtWrites>()
                            .or_default()
                            .and_modify(|mut look| look.disable());
                    }
                }
            }
        }
        countdown = idle::reset_countdown(base(&twitch).0, &mut twitch.random);
    }
    if let Ok(mut left) = twitch.countdowns.get_mut(entity) {
        if left.0 != countdown.0 {
            *left = countdown;
        }
    } else {
        commands.entity(entity).insert(countdown);
    }
}

type TwitchParts = (
    &'static paragon_core::world::state::object::Object,
    Option<&'static paragon_core::world::state::object::place::Place>,
    Option<&'static paragon_core::world::state::activity::Activity>,
    Option<&'static paragon_core::game::combat::CreatureData>,
    Option<&'static paragon_core::world::state::standing::Standing>,
);

#[derive(SystemParam)]
pub(in crate::scripting) struct IdleTwitch<'w, 's> {
    table: Res<'w, paragon_core::world::state::object_table::Objects>,
    party: Res<'w, paragon_core::game::party::PartyData>,
    mode: Res<'w, paragon_core::game_modes::game_mode_controller::GameModeController>,
    hostility: Res<'w, paragon_core::world::creature::group_hostility::GroupHostility>,
    slice: Res<'w, paragon_core::ai::ai_slice::SliceState>,
    random: ResMut<'w, paragon_core::random::Randoms>,
    sequence: ResMut<'w, paragon_core::world::resources::CommandSequence>,
    bodies: Query<'w, 's, (&'static Draws, &'static Performer), With<ClipSet>>,
    ids: Query<'w, 's, &'static ObjectId>,
    rows: crate::creature::clipset::Rows<'w, 's>,
    parts: Query<'w, 's, TwitchParts>,
    countdowns: Query<'w, 's, &'static mut paragon_core::animation::idle_twitch::TwitchCountdown>,
    resets: Query<'w, 's, (), With<paragon_core::animation::idle_twitch::TwitchReset>>,
    orders: Query<'w, 's, &'static mut paragon_core::game::commands::queue::Orders>,
    looks: Query<'w, 's, &'static mut paragon_core::animation::looking::LookAtWrites>,
}

impl IdleTwitch<'_, '_> {
    fn party_near(&self, at: paragon_core::math::Vec3) -> bool {
        self.party.membership.active().iter().any(|&member| {
            self.table
                .entity(member)
                .and_then(|e| self.parts.get(e).ok())
                .is_some_and(|(o, place, ..)| {
                    o.kind == paragon_core::world::state::object::ObjectType::Creature
                        && place.is_some_and(|place| {
                            let d = at - place.position;
                            d.x * d.x + d.y * d.y < 2500.0
                        })
                })
        })
    }

    fn queue(&mut self, entity: Entity, mut command: paragon_core::game::commands::CommandData) {
        command.id = self.sequence.next_id();
        if let Ok(mut orders) = self.orders.get_mut(entity) {
            orders.commands.push_back(command);
        }
    }
}

fn twitch_hostile(twitch: &IdleTwitch, entity: Entity, controlled: u32) -> bool {
    use paragon_core::world::state::object::ObjectType::Creature;
    let allegiance = |entity| {
        let (object, _, _, _, standing) = twitch.parts.get(entity).ok()?;
        (object.kind == Creature).then_some(&standing?.allegiance)
    };
    let (Some(a), Some(b)) = (allegiance(entity), twitch.table.entity(controlled).and_then(allegiance)) else {
        return false;
    };
    if a.group != b.group && (a.reaction_set == 1 || b.reaction_set == 1) {
        a.reaction_value == 1 || b.reaction_value == 1
    } else {
        twitch.hostility.hostile(a.group as u32, b.group as u32)
    }
}
