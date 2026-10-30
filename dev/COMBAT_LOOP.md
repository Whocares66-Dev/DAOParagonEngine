# Combat as one loop: the engine's contract to the game's AI scripts

Written 2026-10-27 on the user's direction ("Solve this problem by understanding how vanilla does it instead of slapping on patches"), after the late-game runs needed immortal parties and re-ordered attacks in every fight (#294, #34, #240, #213). The engine readings are DAOLib's (`dev/COMBAT.md`, `dev/AI.md`, `dev/PARAGON_PERCEPTION.md`); the script lines are the toolset's sources (DAOLib `toolset/extract/scripts`, BioWare's, not in any repository). This note is the model Paragon's combat is checked against; a fault is a place where Paragon breaks one of the contracts below, and it is fixed there.

## The principle

The engine does not fight. It runs one command at a time per creature and tells the scripts when things happen; the game's own scripts (`rules_core.nss`, `ai_main_h_2.nss` and its `ai_*_h` includes, `player_core.nss`, `creature_core.nss`), run by Paragon's VM, decide every next action:

- **One command is one swing** (DAOLib COMBAT.md, "The attack command"): `CommandAttack` (566, 0x0066E710) makes COMMAND_TYPE_ATTACK (1), whose step 0x00742FD0 queues the approach and one swing, and ends.
- **The next action comes from the end of the last one**: the end of every command raises `EVENT_TYPE_COMMAND_COMPLETE` to its creature; `rules_core` hands it to `AI_DetermineCombatRound(oLastTarget, nLastCommand, nStatus, nSubCommand)`, which queues the next command. A fight is this event, repeated.
- **The first action comes from perception**: `EVENT_TYPE_PERCEPTION_APPEAR` with the hostile flag starts combat for a non-follower and calls the first round for anyone not controlled.

So "the hero swings once" and "the companions stand idle" are not missing AI: they mean an event did not arrive, arrived with the wrong fields, or arrived while the creature still held a command.

## The loop, step by step

1. **Perception** (engine; DAOLib COMBAT.md "Perception", `crates/script/src/perception.rs`, 0x006B89B0 / 0x006B8540): a creature that comes into another's perception raises `PERCEPTION_APPEAR` to the perceiver, objects 0 = the one perceived, ints 0 = hostile, 1 = stealthed, 2 = hostility changed.
2. **Combat begins** (`rules_core.nss`:827–): on a hostile APPEAR,
   - a non-follower records the threat (`AI_Threat_UpdateEnemyAppeared`), sets its combat state (`SetCombatState(TRUE)`) and clears its commands (`WR_ClearAllCommands(TRUE)`);
   - anyone **not controlled**: a non-follower runs its first round (or, more than 25 m away with a ranged weapon, a `CommandWait` of 0–2 s first), a follower runs `AI_DetermineCombatRound()` at once;
   - allies within 15 m not yet in combat are sent running at the enemy (:1000–1062, COMBAT.md).
3. **A round** (`ai_main_h_2.nss`:305 `AI_DetermineCombatRound`): it returns at once, doing nothing, when
   - the creature is a non-combatant;
   - **the game mode is neither GM_COMBAT nor GM_EXPLORE** (then a non-controlled creature gets a do-nothing wait);
   - **the creature has a current command or anything queued** (`GetCurrentCommand` not invalid, or `GetCommandQueueSize` > 0): the AI never stacks on a command in progress;
   - its AI is off (`CREATURE_RULES_FLAG_AI_OFF`) or an `AI_MODIFIER_IGNORE` effect is on.
   Otherwise: a **follower whose party AI is off** (`IsPartyAIEnabled` false; the controlled creature, and any follower with tactics off) runs `AI_DetermineCombatRound_Partial(oLastTarget, ...)`, which continues what the player ordered (an attack on the last target goes on); everyone else runs its tactics (the package's rows, `_AI_ExecuteTactic`) and its default attack.
4. **The command runs** (engine): the approach (melee ring or weapon range, COMBAT.md), the swing, its impact (`EVENT_TYPE_ATTACK_IMPACT`, then `ATTACKED` to the target, which triggers perception both ways, `rules_core.nss`:619–), damage (`DAMAGED`), death.
5. **The command ends** (engine; 0x00743DD0 builds the event): `COMMAND_COMPLETE` to the creature, ints 0 = the command's type, 1 = its status (success, failed, `COMMAND_FAILED_PATH_ACTION_REQUIRED` with object 2 = the blocking object), 2 = its sub-command; **objects 0 = self, 1 = the command's target**. `rules_core.nss`:700–826:
   - type 0 is discarded as an engine error; a disabled, dead or dying creature does nothing;
   - a path blocked by something interactive (a door) is solved first (`AI_DeterminePathBlockedAction`), for the controlled creature or a non-follower;
   - **for a follower always, and for a non-follower while in combat**, the next round: `oLastTarget` = object 1 for an attack or an ability, then `AI_DetermineCombatRound(oLastTarget, type, status, sub)` (or the custom AI's event).
6. **Combat ends** when the perceived hostiles are gone (`PERCEPTION_DISAPPEAR`, `Combat_HandleCreatureDisappear`, the game mode's switch back; #240, #267).

## The contracts, and what to check in Paragon

Each line is something the loop above relies on. A fault anywhere in this list breaks every fight, which is why the faults looked like many.

| Contract | Read in | Paragon | Check |
|---|---|---|---|
| Every command's end raises COMMAND_COMPLETE once, with type, status and sub-command, **objects 0 = self, 1 = target** (and 2 = the blocker on a blocked path) | 0x00743DD0; `rules_core.nss`:702–707, 784 | fixed: object 0 the owner, object 1 the command's own object 0 (0x00743DD0 re-read; before, both OBJECT_INVALID, hidden in ordinary fights because GetAttackTarget still held the target) | the hero's one-blow attack (#294); a follower's next round losing its target |
| A cleared command (ClearAllCommands, a transition, a new order replacing it) ends with its own status and raises COMMAND_COMPLETE as the engine does | to read: which clears raise it, and with which status | #299's hard clear ends the current one as −2 | the AI's chain continues after a remote or player order |
| The round runs only with no current command and an empty queue | `ai_main_h_2.nss` `AI_DetermineCombatRound` | `GetCurrentCommand`, `GetCommandQueueSize` | a creature holding a never-ending command (the stuck USE_OBJECT, #299/#300; a static command) is idle for good |
| The game mode is GM_COMBAT in a fight and GM_EXPLORE out of it; anything else stops the AI | `GetGameMode` | `interface.game_mode` | a fight under a stale mode (a conversation's, a cutscene's) has no rounds |
| PERCEPTION_APPEAR to each creature that comes to perceive a hostile, with its three ints; the controlled creature gets none of the AI's first round, the others do | 0x006B89B0, COMBAT.md "Perception"; `rules_core.nss`:827– | perception.rs | companions not starting a fight they can see |
| `IsControlled`, `IsFollower`, `IsPartyAIEnabled` answer as the party has it (the controlled one's AI is the partial round) | `party_h`, the engine's party | party.rs | the controlled hero continuing an order; a follower with tactics on running them |
| `SetCombatState` / `GetCombatState` per creature, and the game mode's switch from them | the engine's combat state | | a non-follower's rounds only while in combat (`rules_core.nss`:782) |
| `ATTACKED` to the target at each impact, and its perception both ways | `rules_core.nss`:556, 619– | | a struck creature that never fights back |
| The threat table and `AI_Threat_GetThreatTarget` | `ai_threat_h.nss`, threatsystem.md | | the target the AI picks |

## The controlled creature's continuation, read

`AI_DetermineCombatRound_Partial` (`ai_main_h_2.nss`:959–), the round of the controlled creature and of any follower with its party AI off:

- nothing unless **its own combat state is set** (`GetCombatState(OBJECT_SELF)`);
- the target is **`GetAttackTarget(OBJECT_SELF)`** (the engine's selected attack target, the combat data's +4 that an attack's start writes, 0x00742FD0 / 0x00655000; `combat.rs`), and only if that is not a valid hostile, `oLastTarget` (COMMAND_COMPLETE's object 1);
- a valid hostile **within melee range with a melee weapon**: `CommandAttack(target)`; with a ranged weapon, within its range, after an attack or an ability: `CommandAttack(target)` (unless the follower's behaviour forbids attacking back);
- otherwise the controlled creature gets **nothing** (the player's next order is awaited); another follower gets the do-nothing wait;
- a hostile target lets the party attack (`AI_SetPartyAllowedToAttack(TRUE)`).

So the hero's swings go on only while all of these hold: the hero's combat state is set, its attack target (or the completed attack's object 1) is a live hostile, and it is still in melee range. A target that steps out of reach ends the chain in vanilla too; the player clicks again.

## How a fight is checked

Not by watching it: by its sequence. One fight from one save in both games (paragon-agent-2, step 2): Lyna/Slot_10's basement, a few hostiles, the hero given one attack by a real click, the followers on their own. For each creature the events it receives (type, ints, objects) and the commands it begins and ends (type, status, target) are logged in order in Paragon (`paragon/trace`) and in the game (Eluvian's event bus, or the probe where the bus lacks an event). The first place the two sequences part is the fault; it is fixed at its contract in the table above, and the fudges the runs used (immortal parties aside, the re-issued attacks, the reserve's commands at the gates) are dropped once the sequence matches.

## What the differential has shown (paragon-agent-2, 2026-10-27, master d1e2b20)

One fight staged alike in both games (Lyna/Slot_10, Arl Eamon's estate, the hero alone against three `hurlock_mace_shield`; Eluvian's `command.started/ended` against `paragon/trace`):

- **The loop's shape matches**: one swing per Attack, renewed on COMMAND_COMPLETE at the same target every 1.1–1.5 s, for the hero and the hurlocks; hit reactions (ExecuteEffect) and resume; the hurlocks' abilities mixed in; endless Waits after the hero's death in both. Paragon renews in the frame the command ends, as vanilla does. A swing whose last sub-action finishes is ended at the next step's head (StepCommands 0x0073D320), its COMMAND_COMPLETE run at once (the end's +0x4C == 1) and the next command started in that step (`events::end_finished_commands`, 48547ce). Paragon's trace logs "ends its attack" at the sub-action's finish, a frame before that end, where Eluvian's `command.ended` is the end itself, so the two logs differ by a frame without the chains differing (#313: the hero's chain 1.03 s per 1.0 s swing, vanilla 1.02–1.15 s).
- **An order given before combat begins is lost**: the combat start's weapon draw (command 39) replaced it, and the hero's first swing came from the ATTACKED handler. To rerun with vanilla's timing before it is called a fault.
- **Damage**: Paragon's hero died in about 10 s, vanilla's in about 20 s at the same swing rate: rules' numbers (damage or defence), not the loop.
- **Targets**: vanilla's hurlocks went for Shale first and Shale engaged at once; Paragon's took the hero and Shale took 7 s to reach and swing.
- **The controlled hero runs Wait (13) commands, in vanilla too** (113.2 s before the click and 138.1 s after the kill, in the party run below), so a Wait on the controlled creature is the original's behaviour; Paragon agrees with it.
- **A party fight** (the hero, Shale, Zevran, Wynne, placed alike): the followers' rounds match: chained attacks, Wynne's sustained abilities and heals, Zevran's abilities. The controlled hero acts on its order and on attacks against it, waits with nothing to do, and sheathes after combat, as in vanilla.
- **An order given in combat**: the weapon draw (39), the ordered Attack, the chain, the target's death, a Wait, the sheathing: vanilla's sequence exactly.

**So the contract holds for ordinary fights.** The "one blow" and "idle companions" of the late-game runs came from particular states, each found: the Landsmeet duel's attacks re-issued by `paragon/command` every 1.2 s, cancelling 1.0–1.4 s swings (the duel by one click runs at vanilla's pace, about 2 health a second, five or six minutes in both; #294 closed), the alienage's gate (#296), the woken hero at the city gates (#297), the stairs' use carried over (#299). The open faults are the damage numbers (filed by paragon-agent-2) and the target choice; the next differentials are on the scenes themselves, played by clicks (the Landsmeet duel first).

## Open

- Which clears raise COMMAND_COMPLETE, and their statuses (the remote's `paragon/command` with `clear`, `WR_ClearAllCommands`, a transition's hard clear).
- What the engine does between COMMAND_COMPLETE and the next round when the script queues nothing (the do-nothing wait's length and its own COMMAND_COMPLETE).
- The game mode's switch to and from GM_COMBAT (#240), and PERCEPTION_DISAPPEAR by distance (#267).
