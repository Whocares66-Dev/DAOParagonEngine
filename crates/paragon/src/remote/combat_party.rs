//! The remote control's commands, orders, party and tactics.

use crate::conversation::dialogue::talks::Talks;
use crate::remote::inspection::script_facing;
use crate::remote::{bad, float3, object_of, param};
use crate::scripting::ScriptWorld;
use crate::vector::ToCore;
use bevy::prelude::*;
use bevy::remote::{BrpError, BrpResult};
use paragon_core::game::commands::{CommandData, Location};
use serde_json::{Value, json};

/// AddCommand's nOverrideAddBehavior where a script gives none (-1, 0x0066E165): commands.gda's row for the command's type
/// decides what the new command clears.
const TABLE_DECIDES: i32 = -1;

/// Gives a creature a command, as a script's AddCommand: `move` or `jump` to `to` (game x, y),
/// `turn` to `facing`, `play` an `animation` (`loops`), `wait` `seconds`, `attack` the creature
/// tagged `target` (S5: one swing, as CommandAttack; `result` is its nForcedResult), `deathblow` the creature tagged `target`
/// (CommandDeathBlow as the combat scripts queue it; `death` its type), `sheathe` or draw the weapons, `wait`, use `ability`
/// (an abi_base ID) at the creature tagged `target`, or at the ground `to` (S5: CommandUseAbility); `targetId` names the
/// target by its id where several share a tag; `clear` first if asked.
pub(super) fn command(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tag = param(&params, "tag")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("command wants a tag"))?;
    let object = object_of(world, tag)?;
    let kind = param(&params, "kind").and_then(Value::as_str).unwrap_or("");
    let num = |name: &str| param(&params, name).and_then(Value::as_f64);
    // S5: the attack's target, by its id or its tag.
    let by_id = param(&params, "targetId").and_then(Value::as_u64).map(|id| id as u32);
    let target = match (kind, param(&params, "target").and_then(Value::as_str)) {
        ("attack" | "ability" | "deathblow", _) if by_id.is_some() => by_id,
        ("attack" | "deathblow", Some(t)) => Some(object_of(world, t)?),
        ("attack", None) => return Err(bad("attack wants a target (a tag)")),
        ("ability" | "talk" | "use" | "interact", Some(t)) => Some(object_of(world, t)?),
        _ => None,
    };
    // A use as a click gives it carries the action the placeable's state offers (`interact::use_object`: a stair or door
    // transitions only with its AREA_TRANSITION action, a bare 0 runs placeable_core's use and nothing comes of it); `action`
    // says another.
    let use_action = (kind == "use" && param(&params, "action").is_none())
        .then(|| {
            let install = world.resource::<crate::world::level::Install>().0.clone();
            let o = target?;
            let script = &world.resource::<ScriptWorld>().0;
            Some(crate::world::interact::placeable_action_of(script, &install, o, 0))
        })
        .flatten();
    let grid = crate::movement::walk::shown_grid_in(world).cloned();
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    // The controlled creature's player move is the click's: the party's group move (0x00764020, 0x006389F0), which also
    // plans the follow at once and swaps the formation's sides for a point behind the leader (`group_move`), as Eluvian's
    // `order` move does in the game (the followers' first orders come about 1.0 s after it) and `paragon/party` `order`
    // does here. A bare queued command skips that, and the followers then move into the leader's way (#341).
    if kind == "move"
        && param(&params, "player")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| paragon_core::game::party::selection::controlled(script) == object)
        && paragon_core::game::party::selection::controlled(script) == object
        && let Some(to) = float3(param(&params, "to"))
    {
        if param(&params, "clear").and_then(Value::as_bool).unwrap_or(false) {
            script.clear_all_commands(object);
        }
        let run = param(&params, "run")
            .and_then(Value::as_bool)
            .unwrap_or(script.party_state.run);
        let ground = |spot: paragon_core::math::Vec3, toward: paragon_core::math::Vec3| {
            crate::movement::follow::free_toward(grid.as_ref()?, spot, toward)
        };
        let z = script.get(object).map_or(0.0, |o| o.position.z);
        with_orders(world, |f| {
            paragon_core::game::party::follow::group_move(
                &mut f.game,
                Vec3::new(to[0], to[1], z).core(),
                run,
                Some(&ground),
            )
        });
        return Ok(json!({ "object": object }));
    }
    let area = script.get(object).map_or(0, |o| o.area);
    let place = || {
        float3(param(&params, "to")).map(|p| Location {
            area,
            position: paragon_core::math::Vec3::from_array(p),
            facing: 0.0,
            orientation: None,
        })
    };
    let c = match kind {
        "move" | "jump" => {
            let to = place().ok_or_else(|| bad("move and jump want `to`: [x, y]"))?;
            // A move of the creature the player controls is the player's order, as the click's and Eluvian's `order` move
            // (flag 6, PARTY.md "Orders to the selected"): run or walked as the party's run/walk toggle says (on, as the
            // game's party runs until told to walk). Any other creature's move is a script's AddCommand
            // (CommandMoveToLocation, bRun 0: a walk). `player` and `run` say otherwise.
            let player = kind == "move"
                && param(&params, "player")
                    .and_then(Value::as_bool)
                    .unwrap_or_else(|| paragon_core::game::party::selection::controlled(script) == object);
            let run = kind == "move"
                && param(&params, "run")
                    .and_then(Value::as_bool)
                    .unwrap_or(player && script.party_state.run);
            let mut c = CommandData {
                kind: if kind == "move" {
                    paragon_core::game::commands::MOVE_TO_LOCATION
                } else {
                    paragon_core::game::commands::JUMP_TO_LOCATION
                },
                ints: vec![run.into(), 0],
                location: Some(to),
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
            strings: vec![
                param(&params, "dialog")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            ],
            ..CommandData::default()
        },
        // A use of an object as CommandUseObject gives one (the click's order, interact.rs): its walk to the use spot,
        // then EVENT_TYPE_USE; `action` the placeable action asked (the one the placeable's state offers by default, as a click's).
        "use" => CommandData {
            kind: paragon_core::game::commands::USE_OBJECT,
            ints: vec![num("action").map_or(use_action.unwrap_or(0), |a| a as i32)],
            objects: vec![target.ok_or_else(|| bad("use wants a target (a tag or #id)"))?],
            ..CommandData::default()
        },
        // InteractWithObject's command on this creature (the initiator): `animation` the interaction's row, `loops`, pose 1 with
        // its exit, and `player` to skip the reposition.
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
                param(&params, "player").and_then(Value::as_bool).unwrap_or(false),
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
        "wait" => CommandData {
            kind: paragon_core::game::commands::WAIT,
            floats: vec![num("seconds").unwrap_or(1.0) as f32],
            ..CommandData::default()
        },
        // S5: CommandAttack(target, nForcedResult) as `ScriptCommand::COMMANDATTACK` (0x0066E710) makes it: the forced
        // result is the command's int 2 there (`SetInteger(2, ..)` at 0x0066E7F3), the first int here, 0 without `result`.
        // With a result the swing rolls nothing: it runs no COMMAND_PENDING, plays the row of that result for both hands
        // and raises no impact (`Swing` 0x007A87C0 at 0x007A8935..0x007A8984), so a forced COMBAT_RESULT_DEATHBLOW (4)
        // queues no deathblow; `deathblow` below is the kill.
        "attack" => CommandData {
            kind: paragon_core::game::commands::ATTACK,
            ints: vec![num("result").unwrap_or(0.0) as i32],
            objects: target.into_iter().collect(),
            ..CommandData::default()
        },
        // A deathblow as the combat scripts queue it from an attack's COMMAND_PENDING: the attack's result 4 set
        // (SetAttackResult), then CommandDeathBlow(target, `death`: 0 lets the engine choose) added in front and static
        // (`ScriptCommand::COMMANDDEATHBLOW` 0x0066E860 sets the static word at 0x0066E973), queued below.
        "deathblow" => {
            let t = target.ok_or_else(|| bad("deathblow wants a target (a tag)"))?;
            if let Some(o) = script.get_mut(object) {
                o.creature.attack.hands[0] = paragon_core::game::combat::attack::attack_record::Hand {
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
            let point = float3(param(&params, "to")).unwrap_or_default();
            if target.is_none() && float3(param(&params, "to")).is_none() {
                return Err(bad("ability wants a target (a tag) or `to`: [x, y]"));
            }
            // A selected creature's is the player's order, as the quickbar's (`Orders::UseAbility` 0x007F6690 →
            // `CCObject::QueuePlayerCommand` 0x0073D060: QueueNewCommand(25, ..., front 0, static 0, player issued 1,
            // override -1), so after commands.gda's add behaviour (QueueCommand 0x0073CD10: row 25, AddBehavior 2,
            // AddBehaviorSelf 1) at the back of the queue (`queue_player_command`), which raises PLAYER_COMMAND_ADDED
            // (94) and its order line; any other creature's is a script's CommandUseAbility. `player` says otherwise.
            let player = param(&params, "player")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| paragon_core::game::party::selection::selection(script).contains(&object));
            let mut c = CommandData {
                kind: paragon_core::game::commands::USE_ABILITY,
                ints: vec![ability],
                floats: vec![-1.0],
                location: Some(paragon_core::game::commands::Location {
                    position: paragon_core::math::Vec3::from_array(point),
                    ..Default::default()
                }),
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
    if param(&params, "clear").and_then(Value::as_bool).unwrap_or(false) {
        script.clear_all_commands(object);
    }
    if c.kind == paragon_core::game::commands::USE_ABILITY && c.player_issued {
        // The player's order, QueueCommand's modal check at once inside it (`queue_player_order`).
        let install = world.resource::<crate::world::level::Install>().0.clone();
        world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
            world.resource_scope(|world, talks: Mut<Talks>| {
                let mut script = world.resource_mut::<ScriptWorld>();
                crate::scripting::queue_player_order(&mut script, &install, &mut cache, Some(&talks), object, c);
            });
        });
    } else if c.kind == paragon_core::game::commands::DEATHBLOW {
        // AddCommand(attacker, CommandDeathBlow(..), TRUE, TRUE) (0x0066E0E0 to `QueueCommand` 0x0073CD10): commands.gda's
        // add behaviour for the type clears what the attacker was doing (the attack that found the kill), then the
        // command goes in front.
        let install = world.resource::<crate::world::level::Install>().0.clone();
        world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
            world.resource_scope(|world, talks: Mut<Talks>| {
                let mut script = world.resource_mut::<ScriptWorld>();
                crate::scripting::with_functions(&mut script, &install, &mut cache, Some(&talks), |f| {
                    paragon_core::game::commands::queue::queue_new_command(&mut f.game, object, c, TABLE_DECIDES, true)
                });
            });
        });
    } else {
        script.add_command(object, c);
    }
    Ok(json!({ "object": object }))
}

/// The player's orders as a click gives them (`input::controls::order_functions`): their events at once on the scripts,
/// commands.gda's add behaviours read.
fn with_orders<T>(
    world: &mut World,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> T {
    let install = world.resource::<crate::world::level::Install>().0.clone();
    world.resource_scope(|world, mut cache: Mut<crate::scripting::ScriptCache>| {
        world.resource_scope(|world, talks: Mut<Talks>| {
            let mut script = world.resource_mut::<ScriptWorld>();
            crate::input::controls::order_functions(&mut script, &install, &mut cache, Some(&talks), call)
        })
    })
}

/// #34: the party as the engine keeps it, after what is asked: `control` (a tag or an id) selects
/// a member as a click does (control to it, ON_SELECT), `add` adds one to the selection (Shift),
/// `all` toggles select all, `hold` sets HoldPositions, `run` the party's run/walk toggle,
/// `follow` {tag, on} sets a follower's follow flag, `ai` {tag, on} its party AI, `order` [x, y]
/// gives the player's move order to the selection (the click's), and `attack` (a tag or an id)
/// sends every selected creature at it (the click's attack). Answers the selection, the controlled creature, the leader and
/// each member's slot, place, command and whether the controlled creature perceives it.
pub(super) fn party(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let who = |world: &World, v: &Value| -> Result<u32, BrpError> {
        match v {
            Value::Number(n) => n.as_u64().map(|n| n as u32).ok_or_else(|| bad("an id")),
            Value::String(t) => object_of(world, t),
            _ => Err(bad("a tag or an id")),
        }
    };
    let control = param(&params, "control").map(|v| who(world, v)).transpose()?;
    let add = param(&params, "add").map(|v| who(world, v)).transpose()?;
    let switch = |name: &str| -> Result<Option<(u32, bool)>, BrpError> {
        let Some(v) = param(&params, name) else { return Ok(None) };
        let tag = v.get("tag").ok_or_else(|| bad(format!("{name} wants a tag")))?;
        let on = v.get("on").and_then(Value::as_bool).unwrap_or(true);
        Ok(Some((who(world, tag)?, on)))
    };
    let follow = switch("follow")?;
    let ai = switch("ai")?;
    let order = float3(param(&params, "order"));
    let attack = param(&params, "attack").map(|v| who(world, v)).transpose()?;
    let grid = crate::movement::walk::shown_grid_in(world).cloned();
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    if let Some(o) = control {
        paragon_core::game::party::selection::select(
            &mut paragon_core::scripting::delivery::functions(script).game,
            o,
            false,
        );
    }
    if let Some(o) = add {
        paragon_core::game::party::selection::select(
            &mut paragon_core::scripting::delivery::functions(script).game,
            o,
            true,
        );
    }
    if param(&params, "all").and_then(Value::as_bool).unwrap_or(false) {
        paragon_core::game::party::selection::select_all(script);
    }
    if let Some(hold) = param(&params, "hold").and_then(Value::as_bool) {
        script.party_state.hold = hold;
    }
    if let Some(run) = param(&params, "run").and_then(Value::as_bool) {
        script.party_state.run = run;
    }
    if let Some((o, on)) = follow {
        paragon_core::game::party::follower_info::for_script_set_follow_party_leader(script, o, on);
    }
    if let Some((o, on)) = ai
        && let Some(t) = paragon_core::ai::tactics::party_tactics::PartyTactics::of_mut(script, o)
    {
        t.set_party_ai(on);
    }
    if let Some(point) = order {
        // What each mover was doing is hard-cleared by its new move's add behaviour (issue_move, commands.gda row 20).
        let z = script
            .get(paragon_core::game::party::selection::controlled(script))
            .map_or(0.0, |o| o.position.z);
        let ground = |spot: paragon_core::math::Vec3, toward: paragon_core::math::Vec3| {
            crate::movement::follow::free_toward(grid.as_ref()?, spot, toward)
        };
        // The click's group move runs whatever the toggle (`move_click`, 0x00764122).
        with_orders(world, |f| {
            paragon_core::game::party::follow::move_click(
                &mut f.game,
                Vec3::new(point[0], point[1], z).core(),
                Some(&ground),
            )
        });
    }
    if let Some(target) = attack {
        // The click's attack (`PerformActionOnTarget` 0x00712830, case 4), the core's one model of it.
        with_orders(world, |f| {
            paragon_core::gui::explore_actions::perform_action_on_target(
                f,
                target,
                paragon_core::gui::explore_actions::KIND_ATTACK,
                false,
            )
        });
    }
    let script = &mut world.resource_mut::<ScriptWorld>().0;
    let controlled = paragon_core::game::party::selection::controlled(script);
    let perceived = script
        .get(controlled)
        .map(|o| o.creature.perception.perceived().collect::<Vec<_>>())
        .unwrap_or_default();
    let mut members = paragon_core::game::party::membership::members(script);
    let outside: Vec<u32> = script
        .party_state
        .membership
        .non_party()
        .iter()
        .copied()
        .filter(|m| !members.contains(m))
        .collect();
    members.extend(outside);
    let members: Vec<Value> = members
        .into_iter()
        .filter_map(|m| {
            let o = script.get(m)?;
            Some(json!({
                "id": m,
                "tag": o.tag,
                "slot": (m != controlled).then(|| paragon_core::game::party::follow::slot_of(script, m, controlled)).flatten(),
                "position": o.position.to_array(),
                "facing": script_facing(o.facing()),
                "command": o.current.as_ref().map(|c| json!({ "kind": c.kind, "ints": c.ints,
                    "to": c.location.map(|l| l.position.to_array()), "player": c.player_issued })),
                "queued": o.commands.len(),
                "perceived": perceived.contains(&m),
                "follow": paragon_core::game::party::follower_info::for_script_get_follow_party_leader(script, m),
                "aiLevel": o.ai_level.level,
            }))
        })
        .collect();
    Ok(json!({
        "selection": paragon_core::game::party::selection::selection(script),
        "controlled": controlled,
        "leader": paragon_core::game::party::membership::leader(script),
        "hold": script.party_state.hold,
        "run": script.party_state.run,
        "swapped": script.party_state.follow.swapped,
        "moving": script.party_state.motion.get(&controlled).map(|m| m.destination.to_array()),
        "members": members,
    }))
}

/// SetFollowerState on a creature (`tag` or `id`, `state` 1 active, 2 available, 0 out): a party for testing.
pub(super) fn follower(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let id = match (
        param(&params, "id").and_then(Value::as_u64),
        param(&params, "tag").and_then(Value::as_str),
    ) {
        (Some(id), _) => id as u32,
        (None, Some(tag)) => object_of(world, tag)?,
        (None, None) => return Err(bad("follower wants a tag or an id")),
    };
    let state = param(&params, "state").and_then(Value::as_i64).unwrap_or(1) as i32;
    paragon_core::game::party::membership::set_follower_state(&mut world.resource_mut::<ScriptWorld>().0, id, state);
    Ok(json!({ "object": id, "state": state }))
}

/// A party member's tactics (`tag` or `id`) as the script world keeps them, the store its GetTactic* read: the switch,
/// the preset and each row (counted from 1, as the scripts count them).
pub(super) fn tactics(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let id = match (
        param(&params, "id").and_then(Value::as_u64),
        param(&params, "tag").and_then(Value::as_str),
    ) {
        (Some(id), _) => id as u32,
        (None, Some(tag)) => object_of(world, tag)?,
        (None, None) => return Err(bad("tactics wants a tag or an id")),
    };
    let script = &world.resource::<ScriptWorld>().0;
    let Some(t) = paragon_core::ai::tactics::party_tactics::PartyTactics::of(script, id) else {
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
        "presetIndex": t.preset_index(), "presets": t.preset_ids(), "rows": rows }),
    )
}
