//! The remote control's commands, orders, party and tactics.

use crate::remote::inspection::{object_component, object_component_mut};
use crate::remote::{
    bad, float3, game, named_object, object_named, object_of, param, param_bool, param_f64, param_i64, param_str,
    scripts, tagged,
};
use crate::scripting::rules;
use crate::vector::ToCore;
use bevy::prelude::*;
use bevy::remote::{BrpError, BrpResult};
use paragon_core::ai::tactics::party_tactics::PartyTactics;
use paragon_core::game::commands::mirror_facing;
use paragon_core::game::commands::{CommandData, Location, queue::Orders};
use paragon_core::game::{
    combat::CreatureData,
    party::{PartyData, membership, selection::controlled},
};
use paragon_core::world::World as RulesWorld;
use paragon_core::world::state::{
    activity::Activity,
    object::{Object, ObjectType, place::Place},
};
use serde_json::{Value, json};

/// AddCommand's nOverrideAddBehavior where a script gives none (-1, 0x0066E165): commands.gda's row for the command's
/// type decides what the new command clears.
const TABLE_DECIDES: i32 = -1;

/// Search by tag and object type as GetNearestObjectByTag does. A portal and its
/// destination waypoint can share a tag. Only abilities can target the caster by tag.
/// Explicit targetId takes precedence over a tag, even across areas.
fn command_target(world: &World, actor: u32, kind: &str, params: Option<&Value>) -> Result<Option<u32>, BrpError> {
    use ObjectType::{AreaOfEffect, Creature, Placeable};

    let kinds = match kind {
        "use" => Placeable.bit(),
        "deathblow" => Creature.bit(),
        "talk" | "attack" | "interact" => Creature.bit() | Placeable.bit(),
        "ability" => Creature.bit() | Placeable.bit() | AreaOfEffect.bit(),
        _ => return Ok(None),
    };
    if let Some(value) = param(params, "targetId") {
        return value
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
            .map(Some)
            .ok_or_else(|| bad("targetId must be an unsigned 32-bit integer"));
    }
    let Some(target) = param(params, "target") else {
        return Ok(None);
    };
    let tag = target
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad("target must be a nonempty tag or #id"))?;
    if tag.starts_with('#') {
        return object_of(world, tag).map(Some);
    }
    paragon_core::world::creature::nearest::by_tag(RulesWorld::from_ecs(world), actor, tag, kinds, kind == "ability")
        .map(Some)
        .ok_or_else(|| bad(format!("no target tagged {tag} in the actor's area")))
}

/// Gives a creature a command, as a script's AddCommand: `move` or `jump` to `to` (game x, y),
/// `turn` to `facing`, `play` an `animation` (`loops`), `wait` `seconds`, `attack` the creature
/// tagged `target` (S5: one swing, as CommandAttack; `result` is its nForcedResult), `deathblow` the creature tagged
/// `target` (CommandDeathBlow as the combat scripts queue it; `death` its type), `sheathe` or draw the weapons, `wait`,
/// use `ability` (an abi_base ID) at the creature tagged `target`, or at the ground `to` (S5: CommandUseAbility);
/// `targetId` names the target by its id where several share a tag; `clear` first if asked.
pub(super) fn command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let object = tagged(world, params.as_ref(), "command")?;
    let kind = param_str(params.as_ref(), "kind").unwrap_or("");
    let num = |name: &str| param_f64(params.as_ref(), name);
    let target = command_target(world, object, kind, params.as_ref())?;
    // A use as a click gives it carries the action the placeable's state offers (`interact::use_object`: a stair or
    // door transitions only with its AREA_TRANSITION action, a bare 0 runs placeable_core's use and nothing comes of
    // it); `action` says another.
    let use_action = (kind == "use" && param(params.as_ref(), "action").is_none())
        .then(|| {
            let install = &world.resource::<crate::world::level::Install>().0;
            let o = target?;
            Some(crate::world::interact::placeable_action_of(
                RulesWorld::from_ecs(world),
                install,
                o,
                0,
            ))
        })
        .flatten();
    let party = world.resource::<PartyData>();
    let is_controlled = controlled(party) == object;
    let is_player_move = kind == "move" && param_bool(params.as_ref(), "player").unwrap_or(is_controlled);
    let to = float3(param(params.as_ref(), "to"));
    // The controlled creature's player move is the click's: the party's group move (0x00764020, 0x006389F0), which also
    // plans the follow at once and swaps the formation's sides for a point behind the leader (`group_move`), as
    // Eluvian's `order` move does in the game (the followers' first orders come about 1.0 s after it) and
    // `paragon/party` `order` does here. A bare queued command skips that, and the followers then move into the
    // leader's way (#341).
    if is_player_move
        && is_controlled
        && let Some(to) = to
    {
        if param_bool(params.as_ref(), "clear").unwrap_or(false) {
            clear_commands(world, object);
        }
        let run = param_bool(params.as_ref(), "run").unwrap_or(world.resource::<PartyData>().run);
        let z = object_component::<Place>(world, object).map_or(0.0, |o| o.position.z);
        with_orders(world, |f| {
            paragon_core::game::party::follow::group_move(&mut f.game, Vec3::new(to[0], to[1], z).core(), run);
        })?;
        return Ok(json!({ "object": object }));
    }
    let area = object_component::<Place>(world, object).map_or(0, |o| o.area);
    let place = || {
        to.map(|p| Location {
            area,
            position: paragon_core::math::Vec3::from_array(p),
            facing: 0.0,
            orientation: None,
        })
    };
    let c = match kind {
        "move" | "jump" => {
            let to = place().ok_or_else(|| bad("move and jump want `to`: [x, y]"))?;
            // A move of the creature the player controls is the player's order, as the click's and Eluvian's `order`
            // move (flag 6, PARTY.md "Orders to the selected"): run or walked as the party's run/walk toggle says (on,
            // as the game's party runs until told to walk). Any other creature's move is a script's AddCommand
            // (CommandMoveToLocation, bRun 0: a walk). `player` and `run` say otherwise.
            let player = is_player_move;
            let run = kind == "move" && param_bool(params.as_ref(), "run").unwrap_or(player && party.run);
            let mut c = CommandData {
                kind: if kind == "move" {
                    paragon_core::game::commands::MOVE_TO_LOCATION
                } else {
                    paragon_core::game::commands::JUMP_TO_LOCATION
                },
                ints: vec![run.into(), 0],
                // A jump's area is its object 0 (`CommandJumpToLocation` 0x00670010).
                objects: if kind == "jump" { vec![to.area] } else { Vec::new() },
                vectors: to.command_vectors(),
                ..CommandData::default()
            };
            if kind == "move" {
                c.set_flag(paragon_core::game::commands::FLAG_RUN, run);
                // A click's move: flag 6 its argument and the command the player's (MoveToLocation, CALL 0x006AE08B).
                c.set_flag(paragon_core::game::commands::FLAG_PLAYER, player);
                c.player_issued = player;
            }
            c
        }
        // A conversation started as CommandStartConversation starts one: its walk, then the
        // dialogue event to the target (`dialog` names a file, else the target's own).
        "talk" => CommandData {
            kind: paragon_core::game::commands::START_CONVERSATION,
            objects: vec![target.ok_or_else(|| bad("talk wants a target (a tag)"))?],
            strings: vec![param_str(params.as_ref(), "dialog").unwrap_or("").to_owned()],
            ..CommandData::default()
        },
        // A use of an object as CommandUseObject gives one (the click's order, interact.rs): its walk to the use spot,
        // then EVENT_TYPE_USE; `action` the placeable action asked (the one the placeable's state offers by default, as
        // a click's).
        "use" => CommandData {
            kind: paragon_core::game::commands::USE_OBJECT,
            ints: vec![num("action").map_or(use_action.unwrap_or(0), |a| a as i32)],
            objects: vec![target.ok_or_else(|| bad("use wants a target (a tag or #id)"))?],
            ..CommandData::default()
        },
        // InteractWithObject's command on this creature (the initiator): `animation` the interaction's row, `loops`,
        // pose 1 with its exit, and `player` to skip the reposition.
        "interact" => CommandData {
            kind: paragon_core::game::commands::INTERACT,
            ints: vec![
                num("animation").unwrap_or(0.0) as i32,
                1,
                num("loops").unwrap_or(0.0) as i32,
            ],
            objects: target.into_iter().collect(),
            flags: vec![
                false,
                param_bool(params.as_ref(), "player").unwrap_or(false),
                true,
                false,
                true,
            ],
            ..CommandData::default()
        },
        "turn" => paragon_core::game::commands::command_turn(num("facing").unwrap_or(0.0) as f32),
        "play" => CommandData {
            kind: paragon_core::game::commands::PLAY_ANIMATION,
            ints: vec![
                num("animation").unwrap_or(1.0) as i32,
                num("loops").unwrap_or(1.0) as i32,
                0,
                1,
            ],
            ..CommandData::default()
        },
        // Sheathing (sub-action 48): `draw` 1 draws, 0 sheathes, 2 toggles; `delay` the milliseconds before.
        "sheathe" => CommandData {
            kind: paragon_core::game::commands::SHEATHING,
            ints: vec![num("draw").unwrap_or(1.0) as i32, num("delay").unwrap_or(0.0) as i32],
            ..CommandData::default()
        },
        "wait" => paragon_core::game::commands::command_wait(num("seconds").unwrap_or(1.0) as f32),
        // S5: CommandAttack(target, nForcedResult) as `ScriptCommand::COMMANDATTACK` (0x0066E710) makes it: the forced
        // result is the command's int 2 there (`SetInteger(2, ..)` at 0x0066E7F3), the first int here, 0 without
        // `result`. With a result the swing rolls nothing: it runs no COMMAND_PENDING, plays the row of that result for
        // both hands and raises no impact (`Swing` 0x007A87C0 at 0x007A8935..0x007A8984), so a forced
        // COMBAT_RESULT_DEATHBLOW (4) queues no deathblow; `deathblow` below is the kill.
        "attack" => CommandData {
            kind: paragon_core::game::commands::ATTACK,
            ints: vec![num("result").unwrap_or(0.0) as i32],
            objects: vec![target.ok_or_else(|| bad("attack wants a target (a tag)"))?],
            ..CommandData::default()
        },
        // A deathblow as the combat scripts queue it from an attack's COMMAND_PENDING: the attack's result 4 set
        // (SetAttackResult), then CommandDeathBlow(target, `death`: 0 lets the engine choose) added in front and static
        // (`ScriptCommand::COMMANDDEATHBLOW` 0x0066E860 sets the static word at 0x0066E973), queued below.
        "deathblow" => {
            let t = target.ok_or_else(|| bad("deathblow wants a target (a tag)"))?;
            if let Some(mut c) = object_component_mut::<CreatureData>(world, object) {
                c.attack.hands[0] = paragon_core::game::combat::attack::attack_record::Hand {
                    result: paragon_core::game::combat::attack::RESULT_DEATHBLOW,
                    target: t,
                    effect: 0,
                };
            }
            CommandData {
                kind: paragon_core::game::commands::DEATHBLOW,
                ints: vec![num("death").unwrap_or(0.0) as i32],
                objects: vec![t],
                is_static: true,
                ..CommandData::default()
            }
        }
        // S5: CommandUseAbility(ability, target, the ground point, conjure time -1, no item).
        "ability" => {
            let ability = num("ability").ok_or_else(|| bad("ability wants an ability (an abi_base ID)"))? as i32;
            let point = to.unwrap_or_default();
            if target.is_none() && to.is_none() {
                return Err(bad("ability wants a target (a tag) or `to`: [x, y]"));
            }
            // A selected creature's is the player's order, as the quickbar's (`Orders::UseAbility` 0x007F6690 →
            // `CCObject::QueuePlayerCommand` 0x0073D060: QueueNewCommand(25, ..., front 0, static 0, player issued 1,
            // override -1), so after commands.gda's add behaviour (QueueCommand 0x0073CD10: row 25, AddBehavior 2,
            // AddBehaviorSelf 1) at the back of the queue (`queue_player_command`), which raises PLAYER_COMMAND_ADDED
            // (94) and its order line; any other creature's is a script's CommandUseAbility. `player` says otherwise.
            let player = param_bool(params.as_ref(), "player").unwrap_or_else(|| {
                party.selection.ids().contains(&object)
                    && object_component::<Object>(world, object).is_some_and(|o| o.kind == ObjectType::Creature)
            });
            let mut c = CommandData {
                kind: paragon_core::game::commands::USE_ABILITY,
                ints: vec![ability],
                floats: vec![-1.0],
                vectors: vec![paragon_core::math::Vec3::from_array(point)],
                objects: vec![target.unwrap_or(paragon_core::scripting::value::OBJECT_INVALID)],
                strings: vec![String::new()],
                ..CommandData::default()
            };
            c.player_issued = player;
            c
        }
        other => {
            return Err(bad(format!(
                "no command kind {other:?}: move, jump, turn, play, wait, sheathe, attack, deathblow, ability"
            )));
        }
    };
    if param_bool(params.as_ref(), "clear").unwrap_or(false) {
        clear_commands(world, object);
    }
    if c.kind == paragon_core::game::commands::USE_ABILITY && c.player_issued {
        // The player's order as the explore mode gives it (`GameModeExplore::UseAbility` 0x00711680: `Orders::UseAbility`
        // 0x007F6690, then the aim ended), on the target, else at the point.
        let (ability, item) = (c.ints[0], paragon_core::scripting::value::OBJECT_INVALID);
        let point = target.is_none().then(|| Vec3::from_array(to.unwrap_or_default()));
        scripts(world, |rules, install, cache, talks| {
            crate::input::aim::use_ability(rules, install, cache, talks, ability, object, item, c.objects[0], point);
        })?;
    } else if c.kind == paragon_core::game::commands::DEATHBLOW {
        // AddCommand(attacker, CommandDeathBlow(..), TRUE, TRUE) (0x0066E0E0 to `QueueCommand` 0x0073CD10):
        // commands.gda's add behaviour for the type clears what the attacker was doing (the attack that found the
        // kill), then the command goes in front.
        game(world, |f| {
            paragon_core::game::commands::queue::queue_new_command(&mut f.game, object, c, TABLE_DECIDES, true)
        })?;
    } else {
        RulesWorld::from_ecs_mut(world).add_command(object, c);
    }
    Ok(json!({ "object": object }))
}

/// Clears every command of `object`, as the scripts' ClearAllCommands does.
fn clear_commands(world: &mut World, object: u32) {
    rules::with_tables(world, |game| {
        let tables = game.tables;
        game.world.clear_all_commands(tables, object);
    });
}

/// The player's orders as a click gives them (`scripting::with_world_functions`): their events at once on the scripts,
/// commands.gda's add behaviours read.
fn with_orders<T>(
    world: &mut World,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> Result<T, BrpError> {
    scripts(world, |rules, install, cache, talks| {
        crate::scripting::with_world_functions(rules, install, cache, talks, call)
    })
}

/// #34: the party as the engine keeps it, after what is asked: `control` (a tag or an id) selects
/// a member as a click does (control to it, ON_SELECT), `add` adds one to the selection (Shift),
/// `all` toggles select all, `hold` sets HoldPositions, `run` the party's run/walk toggle,
/// `follow` {tag, on} sets a follower's follow flag, `ai` {tag, on} its party AI, `order` [x, y]
/// gives the player's move order to the selection (the click's), and `attack` (a tag or an id)
/// sends every selected creature at it (the click's attack). Answers the selection, the controlled creature, the leader
/// and each member's slot, place, command and whether the controlled creature perceives it.
pub(super) fn party(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let control = param(params.as_ref(), "control")
        .map(|v| object_named(world, v))
        .transpose()?;
    let add = param(params.as_ref(), "add")
        .map(|v| object_named(world, v))
        .transpose()?;
    let switch = |name: &str| -> Result<Option<(u32, bool)>, BrpError> {
        let Some(v) = param(params.as_ref(), name) else {
            return Ok(None);
        };
        let tag = v.get("tag").ok_or_else(|| bad(format!("{name} wants a tag")))?;
        let on = v.get("on").and_then(Value::as_bool).unwrap_or(true);
        Ok(Some((object_named(world, tag)?, on)))
    };
    let follow = switch("follow")?;
    let ai = switch("ai")?;
    let order = float3(param(params.as_ref(), "order"));
    let attack = param(params.as_ref(), "attack")
        .map(|v| object_named(world, v))
        .transpose()?;
    for (member, additive) in [(control, false), (add, true)] {
        if let Some(member) = member {
            let script = RulesWorld::from_ecs_mut(world);
            paragon_core::game::party::selection::select(
                &mut paragon_core::scripting::delivery::functions(script).game,
                member,
                additive,
            );
        }
    }
    if param_bool(params.as_ref(), "all").unwrap_or(false) {
        paragon_core::game::party::selection::select_all(RulesWorld::from_ecs_mut(world));
    }
    if let Some(hold) = param_bool(params.as_ref(), "hold") {
        world.resource_mut::<PartyData>().hold = hold;
    }
    if let Some(run) = param_bool(params.as_ref(), "run") {
        world.resource_mut::<PartyData>().run = run;
    }
    if let Some((o, on)) = follow {
        paragon_core::game::party::follower_info::for_script_set_follow_party_leader(
            RulesWorld::from_ecs_mut(world),
            o,
            on,
        );
    }
    if let Some((o, on)) = ai
        && let Some(t) = object_component_mut::<CreatureData>(world, o).and_then(|c| c.into_inner().tactics.as_mut())
    {
        t.set_party_ai(on);
    }
    if let Some(point) = order {
        // What each mover was doing is hard-cleared by its new move's add behaviour (issue_move, commands.gda row 20).
        let controlled = controlled(world.resource::<PartyData>());
        let z = object_component::<Place>(world, controlled).map_or(0.0, |o| o.position.z);
        // The click's group move runs whatever the toggle (`move_click`, 0x00764122).
        with_orders(world, |f| {
            paragon_core::game::party::follow::move_click(&mut f.game, Vec3::new(point[0], point[1], z).core());
        })?;
    }
    if let Some(target) = attack {
        // The click's attack (`PerformActionOnTarget` 0x00712830, case 4), the core's one model of it.
        with_orders(world, |f| {
            paragon_core::gui::explore_actions::perform_action_on_target(
                &mut f.game,
                target,
                paragon_core::gui::explore_actions::KIND_ATTACK,
                false,
            );
        })?;
    }
    let script = RulesWorld::from_ecs(world);
    let party = world.resource::<PartyData>();
    let controlled = controlled(party);
    let observer = object_component::<CreatureData>(world, controlled);
    let active = party.membership.active();
    let outside = party.membership.non_party().iter().filter(|m| !active.contains(m));
    let members: Vec<Value> = active.iter().chain(outside).copied()
        .filter_map(|m| {
            let o = object_component::<Object>(world, m)?;
            let place = object_component::<Place>(world, m)?;
            let orders = object_component::<Orders>(world, m);
            Some(json!({
                "id": m,
                "tag": o.tag,
                "slot": (m != controlled).then(|| paragon_core::game::party::follow::slot_of(script, m, controlled)).flatten(),
                "position": place.position.to_array(),
                "facing": mirror_facing(place.facing()),
                "command": orders.and_then(|q| q.current.as_ref()).map(|c| json!({ "kind": c.kind, "ints": c.ints,
                    "to": c.location().map(|l| l.position.to_array()), "player": c.player_issued })),
                "queued": orders.map_or(0, |q| q.commands.len()),
                "perceived": observer.is_some_and(|c| c.perception.perceives(m)),
                "follow": party.membership.record(m).is_none_or(|r| r.follows_leader),
                "aiLevel": object_component::<Activity>(world, m).map(|a| a.ai_level.level),
            }))
        })
        .collect();
    let selection: Vec<_> = party
        .selection
        .ids()
        .iter()
        .copied()
        .filter(|&id| object_component::<Object>(world, id).is_some_and(|o| o.kind == ObjectType::Creature))
        .collect();
    Ok(json!({
        "selection": selection,
        "controlled": controlled,
        "leader": paragon_core::game::party::membership::leader(party),
        "hold": party.hold,
        "run": party.run,
        "swapped": party.follow.swapped,
        "moving": party.motion.get(&controlled).map(|m| m.destination.to_array()),
        "members": members,
    }))
}

/// SetFollowerState on a creature (`tag` or `id`, `state` 1 active, 2 available, 0 out): a party for testing.
pub(super) fn follower(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let id = named_object(world, params.as_ref())?.ok_or_else(|| bad("follower wants a tag or an id"))?;
    let state = param_i64(params.as_ref(), "state").unwrap_or(1) as i32;
    paragon_core::game::party::membership::set_follower_state(RulesWorld::from_ecs_mut(world), id, state);
    Ok(json!({ "object": id, "state": state }))
}

/// A party member's tactics (`tag` or `id`) as the script world keeps them, the store its GetTactic* read: the switch,
/// the preset and each row (counted from 1, as the scripts count them). With `preset`, load an offered
/// predefined preset via the active party member's script. With `enabled`, set the party AI switch.
pub(super) fn tactics(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let id = named_object(world, params.as_ref())?.ok_or_else(|| bad("tactics wants a tag or an id"))?;
    if let Some(preset) = param_i64(params.as_ref(), "preset") {
        let w = RulesWorld::from_ecs(world);
        let preset = i32::try_from(preset).map_err(|_| bad("invalid preset"))?;
        if preset <= 0 || !PartyTactics::of(w, id).is_some_and(|t| t.preset_ids().contains(&preset)) {
            return Err(bad("preset not offered for this creature"));
        }
        // Benched followers retain their preset IDs, but their camp script does not
        // populate rows on event 83. Loading would clear their saved tactics first.
        if !membership::in_party(w, id) {
            return Err(bad(
                "add the companion to the active party before loading a tactics preset",
            ));
        }
        game(world, |f| PartyTactics::load_predefined(&mut f.game, id, preset))?;
    }
    if let Some(on) = param_bool(params.as_ref(), "enabled") {
        PartyTactics::ensure(RulesWorld::from_ecs_mut(world), id)
            .ok_or_else(|| bad("no creature"))?
            .set_party_ai(on);
    }
    let Some(t) = object_component::<CreatureData>(world, id).and_then(|c| c.tactics.as_ref()) else {
        return Ok(json!({ "object": id, "tactics": null }));
    };
    let rows: Vec<Value> = t
        .rows()
        .iter()
        .enumerate()
        .map(|(i, e)| {
            json!({ "index": i + 1, "enabled": e.enabled(), "target": e.target(), "condition": e.condition(),
                "command": e.command(), "param": e.command_param(), "targetObject": e.target_follower().word(),
                "conditionObject": e.condition_follower().word(), "itemTag": e.item_tag() })
        })
        .collect();
    Ok(
        json!({ "object": id, "enabled": t.party_ai(), "dirty": t.edited(), "presetType": t.preset().number(),
        "presetIndex": t.preset_index(), "preset": t.preset_id(), "presets": t.preset_ids(), "rows": rows }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_target_uses_distance_in_the_actors_area_without_changing_script_order() {
        use paragon_core::math::Vec3;

        let mut world = World::new();
        let rules = RulesWorld::install(&mut world);
        let street = rules.add(ObjectType::Area, "street", "", rules.module(), Vec3::ZERO);
        let house = rules.add(ObjectType::Area, "house", "", rules.module(), Vec3::ZERO);
        let origin = Vec3::X * 20.0;
        let actor = rules.add(ObjectType::Creature, "actor", "", street, origin);
        let near = rules.add(ObjectType::Creature, "father", "", street, origin + Vec3::X);
        let far = rules.add(ObjectType::Creature, "father", "", street, origin + Vec3::Z * 5.0);
        let other = rules.add(ObjectType::Creature, "father", "", house, origin);
        let resolve = |args| command_target(&world, actor, "talk", Some(&args)).unwrap();
        assert_eq!(resolve(json!({"target":"father"})), Some(near));
        assert_eq!(resolve(json!({"target":"FATHER"})), Some(near));
        assert_eq!(resolve(json!({"target":format!("#{other}")})), Some(other));
        assert_eq!(resolve(json!({"target":"father", "targetId":far})), Some(far));
        assert_eq!(resolve(json!({"targetId":other})), Some(other));
        assert_eq!(resolve(json!({})), None);
        assert_eq!(
            command_target(&world, actor, "ability", Some(&json!({"target":"actor"}))).unwrap(),
            Some(actor)
        );
        assert!(command_target(&world, actor, "talk", Some(&json!({"target":"actor"}))).is_err());
        assert_eq!(object_of(&world, "father").unwrap(), other);
    }

    #[test]
    fn command_target_rejects_distant_or_empty_tags_and_malformed_ids() {
        use paragon_core::math::Vec3;

        let mut world = World::new();
        let rules = RulesWorld::install(&mut world);
        let street = rules.add(ObjectType::Area, "street", "", rules.module(), Vec3::ZERO);
        let house = rules.add(ObjectType::Area, "house", "", rules.module(), Vec3::ZERO);
        let actor = rules.add(ObjectType::Creature, "actor", "", street, Vec3::ZERO);
        rules.add(ObjectType::Creature, "father", "", street, Vec3::X);
        rules.add(ObjectType::Creature, "visitor", "", house, Vec3::X);
        for tag in [json!("visitor"), json!(""), json!("missing"), json!(null), json!(7)] {
            assert!(
                command_target(&world, actor, "talk", Some(&json!({"target":tag}))).is_err(),
                "{tag}"
            );
        }
        for id in [
            json!(null),
            json!(-1),
            json!(1.5),
            json!(true),
            json!("1"),
            json!(u64::from(u32::MAX) + 1),
        ] {
            let args = json!({"target":"father", "targetId":id});
            assert!(command_target(&world, actor, "talk", Some(&args)).is_err(), "{args}");
        }
    }

    // In cir300ar_fade the waypoint named cir300wp_spirit_1_b is at the other end
    // of the route from the portal with that same tag. Only the portal can be used.
    #[test]
    fn command_target_skips_nearer_waypoints_and_triggers() {
        use paragon_core::math::Vec3;

        let mut world = World::new();
        let rules = RulesWorld::install(&mut world);
        let area = rules.add(ObjectType::Area, "fade", "", rules.module(), Vec3::ZERO);
        let actor = rules.add(ObjectType::Creature, "actor", "", area, Vec3::ZERO);
        let portal = rules.add(ObjectType::Placeable, "portal", "", area, Vec3::X * 10.0);
        rules.add(ObjectType::Waypoint, "portal", "", area, Vec3::X);
        let spirit = rules.add(ObjectType::Creature, "spirit", "", area, Vec3::Y * 5.0);
        rules.add(ObjectType::Trigger, "spirit", "", area, Vec3::Y);
        let resolve =
            |kind: &str, tag: &str| command_target(&world, actor, kind, Some(&json!({"target":tag}))).unwrap();
        assert_eq!(resolve("use", "portal"), Some(portal));
        for kind in ["attack", "talk", "interact", "ability"] {
            assert_eq!(resolve(kind, "spirit"), Some(spirit), "{kind}");
            assert_eq!(resolve(kind, "portal"), Some(portal), "{kind}");
        }
        assert_eq!(resolve("deathblow", "spirit"), Some(spirit));
        assert!(command_target(&world, actor, "deathblow", Some(&json!({"target":"portal"}))).is_err());
        assert!(command_target(&world, actor, "use", Some(&json!({"target":"spirit"}))).is_err());
    }

    #[test]
    fn remote_wait_has_the_scripts_whole_milliseconds() {
        for (seconds, expected) in [(1.001, 1001), (-0.5, 0)] {
            let mut world = World::new();
            let id = RulesWorld::install(&mut world).hero();
            let args = json!({"tag": format!("#{id}"), "kind": "wait", "seconds": seconds});
            command(In(Some(args)), &mut world).unwrap();
            let orders = RulesWorld::from_ecs(&world).orders(id).unwrap();
            assert_eq!(orders.commands.back().unwrap().ints, [expected]);
        }
    }

    #[test]
    fn a_benched_follower_keeps_tactics_when_a_preset_is_requested() {
        let mut world = World::new();
        let rules = RulesWorld::install(&mut world);
        let id = rules.add(
            ObjectType::Creature,
            "archer",
            "archer",
            rules.hero(),
            paragon_core::math::Vec3::ZERO,
        );
        membership::set_follower_state(rules, id, 2);
        assert!(membership::in_pool(rules, id));
        let tactics_data = PartyTactics::ensure(rules, id).unwrap();
        tactics_data.add_preset_id(3);
        tactics_data.switch_off();

        let read = || In(Some(json!({"id": id})));
        let before = tactics(read(), &mut world).unwrap();
        let request = In(Some(json!({"id": id, "preset": 3, "enabled": true})));
        let err = tactics(request, &mut world).unwrap_err();
        assert!(err.message.contains("active party"));
        assert_eq!(tactics(read(), &mut world).unwrap(), before);

        let toggle = In(Some(json!({"id": id, "enabled": true})));
        assert_eq!(tactics(toggle, &mut world).unwrap()["enabled"], true);
    }
}
