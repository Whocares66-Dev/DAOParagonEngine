//! A creature's acting: its `Performer` (the clips loaded for it and the one playing), the animation a command asks for
//! fetched and stepped, the weapon drawn and sheathed, the overlays and evades, the deathblow, the idle twitches, the
//! stance's pause and move, the level of detail bands, and the model's places given back to the script world.

pub(super) mod effects;

use super::abilities::{CASTS, MISSING_NODE_MS, cast_events, has_own_node};
use super::attack::{ATTACK_SWING, AttackState, Body, HIT_ROWS, MISS_ROWS, SwingEvents};
use super::install_data::InstallData;
use super::route::Searching;
use super::{FAILED, ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, creature_clock, with_functions};
use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use effects::{Pose, executing_effect};
use paragon_core::GameMode;
use paragon_core::{
    ATTACK, AnimationStep, CommandData, LOOPING, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, PLAY_ANIMATION,
    PlayingAnimation, SHEATHING, START_CONVERSATION, SUCCESSFUL, USE_ABILITY, USE_OBJECT, World,
};
use std::time::Duration;

/// A creature's clips by animation row, as its animation set finds them: the set's trees are in an order, which
/// `CCCreature::SetCombatTrees` (0x006A7F30) changes (the weapon style's tree first with the trees on, the creature's own first
/// off: `AnimBase::MoveTreeToPosition`), and with it the clip a row names. The order is the one piece of state, held here as
/// the set holds it; the exe's other half of the call is the movement controller's combat-speed flag (`SetCombatSpeed`, the
/// controller's +0xF9, `Performer::in_combat`). A row loaded for one order is not the other's; a row the figure was built
/// with (its idle, walk, draw and swings, chosen by their trees when it was made) is the same in both.
#[derive(Clone, Default)]
pub struct ClipCache {
    rows: HashMap<(i32, bool), (AnimationNodeIndex, f32)>,
    combat_trees: bool,
}

impl ClipCache {
    fn new(rows: HashMap<i32, (AnimationNodeIndex, f32)>) -> Self {
        let mut cache = Self::default();
        for (row, clip) in rows {
            cache.insert(row, clip);
        }
        cache
    }

    /// Whether the combat trees are on (the order `SetCombatTrees` last made).
    pub fn combat_trees(&self) -> bool {
        self.combat_trees
    }

    /// `SetCombatTrees(on)`: the trees' order.
    pub fn set_combat_trees(&mut self, on: bool) {
        self.combat_trees = on;
    }

    /// A row's clip in the trees' order now.
    pub fn get(&self, row: &i32) -> Option<&(AnimationNodeIndex, f32)> {
        self.rows.get(&(*row, self.combat_trees))
    }

    pub fn contains_key(&self, row: &i32) -> bool {
        self.get(row).is_some()
    }

    /// A row the figure was built with: the same in either order.
    pub fn insert(&mut self, row: i32, clip: (AnimationNodeIndex, f32)) {
        self.rows.insert((row, false), clip);
        self.rows.insert((row, true), clip);
    }

    /// A row of the figure's build for one order: the clip its trees give a row both of them have.
    pub fn insert_order(&mut self, row: i32, combat_trees: bool, clip: (AnimationNodeIndex, f32)) {
        self.rows.insert((row, combat_trees), clip);
    }

    /// A row found for the order now (`load_row`).
    fn insert_loaded(&mut self, row: i32, clip: (AnimationNodeIndex, f32)) {
        self.rows.insert((row, self.combat_trees), clip);
    }

    /// The rows of the order now.
    pub fn iter(&self) -> impl Iterator<Item = (&i32, &(AnimationNodeIndex, f32))> {
        let order = self.combat_trees;
        self.rows
            .iter()
            .filter(move |((_, o), _)| *o == order)
            .map(|((row, _), clip)| (row, clip))
    }
}

/// A creature's animations for its commands: its pause, and each animation it has a clip for
/// by its row of the animation tables (graph node, seconds); and when what it is doing ends.
#[derive(Component)]
pub struct Performer {
    pub pause: AnimationNodeIndex,
    pub clips: ClipCache,
    /// The override tree of an effect's creator, loaded into this creature's trees while the effect shows
    /// (`CCCreature::vfunction29` 0x006B9170 through `0x006B5B30`(1, name, 0)), and its clips by row: a row the tree has is
    /// played from it, not from the creature's own trees (`load_row`).
    borrowed: Option<String>,
    borrowed_clips: HashMap<i32, (AnimationNodeIndex, f32)>,
    /// The blend tree its sustained mode puts on it (`ApplyAnimationTree(creature, 2, tree, 0)` 0x006B5B30, slot 2, as
    /// `Engine_SetModalAbilityGUI` 0x0071DA90 and `SwitchModalAbilityOff` 0x006B9970 ask), and its clips by row, searched after
    /// the lent tree's and before the weapon set's (the order between them inferred, #169).
    pub(super) mode_tree: Option<String>,
    mode_clips: HashMap<i32, (AnimationNodeIndex, f32)>,
    /// Its walk cycle and the rate it plays at (its walking speed over the cycle's).
    pub walk: Option<(AnimationNodeIndex, f32)>,
    pub(super) until: Option<f32>,
    /// Its PlayAnimation under way, stepped each time `until` is reached (paragon_core's
    /// PlayingAnimation).
    pub(super) animation: Option<PlayingAnimation>,
    /// When its animation's step in hand began and how many seconds it lasts (`step_animation`), for the sub-action a save
    /// keeps of it (`commands::live_subactions`).
    pub(super) step: Option<(f32, f32)>,
    /// The sub-action record a load put back for its animation, whose bytes a save taken now keeps as read.
    pub(super) kept: Option<paragon_core::Subaction>,
    /// Whether what it is doing is a move along its walker's path, done when the path is.
    pub(super) moving: bool,
    /// Its attack command under way (S5, `Attacking::carry_out`).
    pub(super) attack: Option<AttackState>,
    /// The placeable a use-object command walks to, used when the walk ends.
    pub(super) using: Option<(u32, Vec2)>,
    /// A move to an object's timeout: when it fails as COMMAND_FAILED_TIMEOUT (-10), from the command's float 5.
    pub(super) deadline: Option<f32>,
    /// The one a start-conversation command walks to, and the dialog named, spoken to when the
    /// walk ends.
    pub(super) talking: Option<(u32, String)>,
    /// The creature a move to an object or a talk follows (`move_update::Follow`).
    pub(super) follow: Option<super::move_update::Follow>,
    /// Whether its weapons hang drawn (the drawn state the scripts keep, `weapons_unsheathed`).
    pub(super) drawn: bool,
    /// #34: where its move to a location is going, so a move retargeted in place (the party
    /// follow's, a click's) is found its way again.
    pub(super) goal: Option<Vec3>,
    /// #34: its run cycle and the rate it plays at (its running speed over the cycle's), for a
    /// move that runs (the follow's always, a click's as the party's toggle says).
    pub run: Option<(AnimationNodeIndex, f32)>,
    /// #34: when a move to a location whose start a group move put off (paragon-core's
    /// MOVE_DELAY) sets off.
    pub(super) start_at: Option<f32>,
    /// A walk's path search still answering 4, still searching (RequestPath 0x0073EA80, once an update from the move
    /// update 0x007A9130): the goal it keeps, the calls it has had and what the walk is for; asked again each update
    /// until its answer is due ([`super::route::step_search`], `Route::call`).
    pub(super) searching: Option<Searching>,
    /// How long its move has stood (the move update's counter, `paragon_core::Stall`): a walker its controller holds
    /// against a wall or a creature fails its move as the engine's does (#72).
    pub(super) stall: paragon_core::Stall,
    /// The band that ends its walk (`move_update::Band`: vector 1 and float 2 of the move update 0x007A9130), where the walk
    /// has one; a turn or a walk with none ends with its path.
    pub(super) band: Option<super::move_update::Band>,
    /// A move to a location's turn to its orientation (sub-action 42) begun: the command ends after it.
    pub(super) turned: bool,
    /// Its movement controller's blocked state, a creature in its way (`[creature+0xA40]`'s +0 and +4, 0x007A3A20): ticked
    /// each frame (0x006BB890), read by its walks' move update (`paragon_core::in_way`).
    pub(super) blocked: paragon_core::in_way::Blocked,
    /// Where a walk dropped by a wait for a creature in its way was going (0x006A2A20 zeroes the path, the sub-action keeps
    /// its goal): its search afresh goes there.
    pub(super) held: Option<Vec3>,
    /// Its stances: exploring's pause and walk, and combat's (its combat trees' pause and run, and
    /// the run's ground speed and its cycle's), swapped in as it enters and leaves combat (`stance`).
    pub exploring: Option<Stance>,
    pub fighting: Option<Stance>,
    /// The stance the engine's last call of 0x006A7F30 asked for (its combat trees, the movement controller's +0xF9 and
    /// Game_CbtSpeed on, or the exploring ones): set where the engine calls it (`stance`, `sheathing`, `move_weapons`), applied
    /// by `stance` to the clip cache's combat trees (`ClipCache::set_combat_trees`, `in_combat()`).
    pub(super) stance_wanted: bool,
    /// Whether `stance_wanted` has been given its first value (the creature's load, 0x006BDC70 calling 0x006A7F30 with
    /// the combat state, or 0x006A8580(1, 0) with WeaponsDrawn).
    pub(super) stance_known: bool,
    /// The combat state as `stance` last saw it, for the engine's enter and leave (0x006ABA40, 0x006ABBF0).
    pub(super) combat_seen: bool,
    /// Its idle twitch: the countdown (`CCCreature` +0x7E0, milliseconds; none before the load's roll) (`idle_twitch`).
    twitch_ms: Option<i32>,
    /// The creature clock at the last pass, to take the elapsed time from.
    twitch_clock: f32,
    /// The pause is the main clip and its random speed has been drawn (`idle_twitch`).
    pause_speed_set: bool,
    rng: u32,
    /// Its draw and sheathing clips' events that move its weapons (3 EquipR, 4 EquipL, 5 UnequipR,
    /// 6 UnequipL), by animation row, each its time in seconds and id (`weapon_events`).
    pub events: HashMap<i32, Vec<(f32, i32)>>,
    /// The clip of its draw or sheathing under way: when it began, its row, and how many of the row's
    /// events have fired (`move_weapons`).
    pub(super) drawing: Option<(f32, i32, usize)>,
    /// Its swings' events by row (`swing_events`), whether it fights with two weapons (a DW style:
    /// each hand's swing has its own rows), and the last swing it picked (its key and index).
    pub swing_events: HashMap<i32, SwingEvents>,
    /// Its cast clips' events by row (`cast_events`: 7, 9, 10).
    pub cast_events: HashMap<i32, [Option<f32>; 3]>,
    pub dual_wield: bool,
    last_swing: Option<(bool, u8, usize)>,
    /// The override layer playing over what it does (a hit's flinch, anim_base 103): its node, when it
    /// began and its length (`additive_animations`).
    flinch: Option<(AnimationNodeIndex, f32, f32)>,
    /// The graph's layers (creature/anim.rs `Layers`), where it has them, and which of its clips are additive by their own
    /// flag: such a clip is played with its weight on the additive layer, not as an override.
    pub layers: Option<crate::creature::anim::Layers>,
    pub additive: std::collections::HashSet<AnimationNodeIndex>,
    /// The upper body's equip or unequip (anim_combat 108, 109) while the legs move: the same kind of layer.
    pub(super) upper: Option<(AnimationNodeIndex, f32, f32)>,
    /// A Sheathing command waiting out its delay (the draw's 0 to 99 ms, the sheathing's 1 to 3 s).
    pub(super) deferred: Option<CommandData>,
    /// Where a turned start's clip leaves the run cycle (its MvmtSetOffset event, in seconds), by row.
    pub offsets: HashMap<i32, f32>,
    /// A swing of its own missed at this target and reached its reaction event: the target's evade is asked
    /// (`evade`).
    pub(super) evade_for: Option<u32>,
    /// How it wields as its model was built (table 102's WeaponWield: 1 one weapon, 2 two, 3 two-handed): the stand-in for
    /// a creature whose weapons the script world does not hold (spawned from a template, not equipped there).
    pub wield: i32,
    /// A deathblow it gives, under way (`deathblow`).
    pub(super) blow: Option<Blow>,
    /// The pose of an effect it stands under (`effect_poses`).
    pub(super) pose: Option<Pose>,
    /// The interact command (type 37) under way: its reposition and sync animation (`interact`).
    pub(super) interact: Option<super::interact::Interacting>,
    /// The row of the animation last played (the animation controller's current animation, AnimBase +0x13C, which the
    /// look-at's resume reads), and the main node it was seen on. Inferred: the engine sets +0x13C where its animation set
    /// plays a row; here it is the last main animation that is one of the clips loaded for a row.
    last_row: Option<i32>,
    last_node: Option<AnimationNodeIndex>,
}

/// Whether the animation table's row has DisableLookAt set (`GdaTables::GetAnimDisableLookAt` 0x005CA660, read by
/// `CCCreature::ResumeLookAt` 0x006A0040): draw and sheathe, the damage and death rows and most reactions.
pub(crate) fn disables_look_at(install: &daolib_sys::Index, row: i32) -> bool {
    use paragon_core::Data;
    InstallData::new(install, None).m2da_int(TABLE_ANIMATIONS, "DisableLookAt", row, "") == Some(1)
}

/// A deathblow under way, on the attacker (CommandDeathBlow, its start 0x00745E10 and sub-action 37: lib-agent-2).
pub(super) struct Blow {
    command: u64,
    /// When the attacker's clip ends.
    until: f32,
    /// At a positional row (table 102's 19 to 23, the large creature's spots): the camera follows the attacker's head
    /// while it lasts (0x00746440 with the placement above 0, flag 1 of the command; 0x007473CA at its end).
    followed: bool,
}

/// The movement tree's transition clips (movement.anb's Transition node; lib-agent-2, animmove and
/// anim2-move): the stops of a run, `runpausefl` (anim_base 74) and `runpausefr` (75), which play in
/// place as the creature comes to rest, on the foot that is down; the starts of a run, `pauserunf` (84,
/// 0.2 s) and the turned ones, 91 and 87 (right 90, 180) and 92 and 88 (left); and the standing turns,
/// `turnr90` (59) and `turnl90` (61); and `shuffle` (97), the stop a start clip names before its run's foot. The
/// movement controller plays them (movement/walk.rs, movement/transition.rs).
pub const TRANSITIONS: [i32; 10] = [74, 75, 84, 87, 88, 91, 92, 59, 61, 97];

/// Where a start clip leaves the cycle it hands to: its MvmtSetOffset event (26), the string a number
/// of frames at 30 a second, in seconds; 0 for none.
pub fn start_offset(install: &daolib_sys::Index, file: &str) -> f32 {
    let _phase = daolib_sys::profile::phase("start_offset");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .find(|e| e.id == 26)
        .and_then(|e| e.text.trim().parse::<f32>().ok())
        .map_or(0.0, |frames| frames / 30.0)
}

/// The draw and the sheathing of anim_combat: 100 enter, 101 exit, and 177, 178 their quick ones, which
/// the commands use while the combat state is set (lib-agent-2, sheathe.md, sub-action 48).
pub const DRAWS: [i32; 4] = [100, 101, 177, 178];

/// A clip's events that move the weapons: 3 EquipR, 4 EquipL, 5 UnequipR, 6 UnequipL, each its time
/// in seconds and id, by time.
pub fn weapon_events(install: &daolib_sys::Index, file: &str) -> Vec<(f32, i32)> {
    let _phase = daolib_sys::profile::phase("weapon_events");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let mut events: Vec<(f32, i32)> = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| (3..=6).contains(&e.id))
        .map(|e| (e.time as f32, e.id as i32))
        .collect();
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    events
}

/// A Sheathing command (sub-action 48: int 0 of 0 sheathes, 1 draws, any other toggles; int 1 the
/// delay in ms before it begins), as the engine runs it: done at once if the weapons are already as
/// asked; else the draw or sheathing clip of its weapon style plays, the row 100 or 101 and, while
/// the combat state is set, 177 or 178, its weapons moving at the clip's events (`move_weapons`) and
/// the command done when it ends (`carry_out`'s `until`). A creature with no such clip changes at once
/// (the engine's unarmed rows 110 and 111 are not played yet).
#[allow(clippy::too_many_arguments)]
pub(super) fn sheathing(
    world: &mut paragon_core::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    transitions: &mut ClipSet,
    object: u32,
    command: &CommandData,
    now: f32,
    waited: bool,
) {
    let wait = command.ints.get(1).copied().unwrap_or(0).max(0) as f32 / 1000.0;
    if !waited && wait > 0.0 {
        performer.deferred = Some(command.clone());
        performer.until = Some(now + wait);
        return;
    }
    let (was, fighting) = world.get(object).map_or((false, false), |o| {
        (
            o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0,
            o.state.get("combat_state").copied().unwrap_or(0) == 1,
        )
    });
    let drawn = match command.ints.first().copied().unwrap_or(0) {
        0 => false,
        1 => true,
        _ => !was,
    };
    if drawn == was {
        world.complete(object, SUCCESSFUL);
        return;
    }
    match play_stance(world, performer, player, transitions, object, drawn, fighting, now) {
        Some(seconds) => performer.until = Some(now + seconds),
        None => world.complete(object, SUCCESSFUL),
    }
}

/// Sub-action 48's change of stance (0x007A26E0): the drawn state set, and the draw or sheathing clip of its weapon style
/// begun, its length answered; none for a creature with no such clip.
#[allow(clippy::too_many_arguments)]
pub(super) fn play_stance(
    world: &mut paragon_core::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    transitions: &mut ClipSet,
    object: u32,
    drawn: bool,
    fighting: bool,
    now: f32,
) -> Option<f32> {
    if let Some(o) = world.get_mut(object) {
        o.state.insert("weapons_unsheathed", i32::from(drawn));
    }
    let row = match (drawn, fighting) {
        (true, true) => 177,
        (true, false) => 100,
        (false, true) => 178,
        (false, false) => 101,
    };
    // CCCreature::Play (0x006AA7E0) calls 0x006A7F30 for rows 100 and 110 (1) and 101 and 111 (0); a row the creature
    // lacks goes to 0x006A7F30(drawn) at once (sub-action 48, 0x007A26E0). Combat's 177 and 178 change no stance.
    if matches!(row, 100 | 101) || !performer.clips.contains_key(&row) {
        performer.stance_wanted = drawn;
    }
    let (node, seconds) = performer.clips.get(&row).copied()?;
    transitions.play(player, node, BLEND);
    performer.drawing = Some((now, row, 0));
    // The weapons follow the clip's events, not `stance`'s.
    performer.drawn = drawn;
    // The step's own sub-action 37 has its flag 3 set (0x007A26E0, `CDataArrays::SetFlag(3, 1)` on the row's and the unarmed row's):
    // its duration is `L - L * 20 / 100` in integer milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), the clip's last fifth left
    // to the animation's own end. Vanilla's quick draw (1.133 s clip) ends its command 0.93 s in, Eluvian 2026-11-04.
    Some(stance_step(seconds))
}

/// The length of sub-action 48's clip step: `L - L * 20 / 100` in integer milliseconds.
fn stance_step(seconds: f32) -> f32 {
    let ms = (seconds * 1000.0).round() as i32;
    (ms - ms * 20 / 100) as f32 / 1000.0
}

/// A draw or sheathe over the legs (`0x007A4F90` with its overlay set; `CCCreature::SetCombatState`'s enter and leave on
/// the move, 0x006ABA40 and 0x006ABBF0): row 108 or 109 on the upper body at a 3.0 blend, no command, the weapons moving
/// at its events; with no such clip the combat trees change at once. A draw takes the combat trees at once either way.
pub(super) fn overlay_stance(
    world: &mut paragon_core::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    object: u32,
    drawn: bool,
    now: f32,
) {
    let Some(o) = world.get_mut(object) else {
        return;
    };
    let was = o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0;
    o.state.insert("weapons_unsheathed", i32::from(drawn));
    let row = if drawn { 108 } else { 109 };
    // The draw (108) only while the sheathe (109) is at weight 0 and the other way about (lib-agent-2, layer2; rows 100 and 101 are
    // not played here).
    let opposite = if drawn { 109 } else { 108 };
    let blocked = performer.upper.is_some() && performer.drawing.is_some_and(|d| d.1 == opposite);
    if was != drawn
        && !blocked
        && let Some((node, seconds)) = performer.clips.get(&row).copied()
    {
        player.play(node).set_weight(0.0);
        performer.upper = Some((node, now, seconds));
        performer.drawing = Some((now, row, 0));
        performer.drawn = drawn;
        if drawn {
            performer.stance_wanted = true;
        }
    } else {
        // No overlay clip, or the weapons already as asked: nothing to wait for.
        performer.stance_wanted = drawn;
    }
}

/// The weapons of a draw or sheathing clip under way moved at its events: each hand's to its drawn
/// node at its Equip, to its sheathed node at its Unequip (HandleEquipAnimationEvent).
pub(super) fn move_weapons(
    world: Res<ScriptWorld>,
    mut commands: Commands,
    mut creatures: Query<(Entity, &ScriptObject, &mut Performer)>,
    weapons: crate::creature::figure::Figured<&crate::world::level::Weapons>,
) {
    let now = creature_clock(&world);
    for (entity, &ScriptObject(object), mut performer) in &mut creatures {
        let weapons = weapons.of(entity);
        let Some((began, row, mut fired)) = performer.drawing else {
            continue;
        };
        let length = performer.clips.get(&row).map_or(0.0, |c| c.1);
        let seen = now - began;
        let events = performer.events.get(&row).cloned().unwrap_or_default();
        while let Some(&(at, id)) = events.get(fired) {
            if at > seen {
                break;
            }
            fired += 1;
            for w in weapons.iter().flat_map(|w| &w.0) {
                if w.right != matches!(id, 3 | 5) {
                    continue;
                }
                let (node, place) = if id <= 4 {
                    w.drawn.unwrap_or(w.sheathed)
                } else {
                    w.sheathed
                };
                commands.entity(w.holder).insert((ChildOf(node), place));
            }
        }
        performer.drawing = (seen < length).then_some((began, row, fired));
        // The moving sheathe's overlay over (109 unequip): CCCreature's animation-done hook (0x006AA8F0, inferred as that
        // hook) calls 0x006A7F30(0) once it is out of combat with its weapons sheathed.
        if row == 109 && performer.drawing.is_none() {
            let (state, unsheathed) = world.0.get(object).map_or((0, false), |o| {
                (
                    o.state.get("combat_state").copied().unwrap_or(0),
                    o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0,
                )
            });
            if state != 1 && !unsheathed {
                performer.stance_wanted = false;
            }
        }
    }
}

/// The overlay animations the scripts ask for with PlayAdditiveAnimation: anim_base 103, the hit's
/// flinch of body and face (humanoid_overlay.anb's `bdmg`, mh_o.rct_odmg_v1, 1.3 s).
pub const OVERLAYS: [i32; 3] = [103, EVADE_V1, EVADE_V2];

/// anim_combat 108 `equip` and 109 `unequip`: the draw and the sheathe of a creature on the move, the upper body's
/// override clips of its weapon style's overlay tree (lib-agent-2, ANIMATION.md "Drawing", 0x00696B50(row, 0, 3.0)).
pub const UPPER: [i32; 2] = [108, 109];

/// The overlay tree of a weapon style's tree (`ow.anb` has `owoverlay.anb`, `staff.anb` `staffoverlay.anb`).
pub fn overlay_tree(style: &str) -> String {
    format!("{}overlay.anb", style.strip_suffix(".anb").unwrap_or(style))
}

/// anim_combat's Evade v1 and v2 (rows 181 and 176): the target's block or dodge on a miss. The clip is the weapon style's
/// (`rct_ow_block`, `rct_sw_block`, `rct_tw_block_v2`, `rct_dw_block`, else `rct_ev_v1`; lib-agent-2, anim2hit 3).
pub const EVADE_V1: i32 = 181;
pub const EVADE_V2: i32 = 176;
/// The angle within which a target must face its attacker to evade (0x006AAE20: 30 degrees).
const EVADE_FACING: f32 = 30.0;

/// An override layer (the hit's flinch, row 103) rises linearly from 0 to weight 1 over 0.20 s (blend rate 5.0, `0x00659300` to
/// `0x00696B50`; lib-agent-2, layer2) and then holds the clip's pose on the bones it keys. No fade-out was found in the exe (the sampler
/// `0x00549E30` gives W >= 1 the override alone): the layer is let go when the clip ends, where Done's
/// `FadeOutFinishedAnimation` (0x00694E90, State 1 and 2 rows) takes its weight to 0 at once and stops the clip.
const OVERRIDE_WEIGHT: f32 = 1.0;
const OVERRIDE_RISE: f32 = 0.20;
/// The equip overlay's (rows 108, 109) rise: they are played at a 3.0 blend, 1/3 s (inferred, #169: the flinch's 5.0 is the
/// only rise read).
const UPPER_RISE: f32 = 1.0 / 3.0;

/// The animations the scripts asked a creature to play over what it does (`PlayAdditiveAnimation`,
/// lib-agent-2 anim2-hits: the hit reaction, row 103, an override clip that keys only the body and
/// face bones it moves): played once on a node of its own (the transitions leave it be), weighed in
/// and out over the base clips.
pub(super) fn additive_animations(
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(&ScriptObject, &mut Performer, &mut AnimationPlayer, &mut ClipSet)>,
) {
    let now = creature_clock(&world);
    let asked = std::mem::take(&mut world.0.additive_animations);
    for (object, mut performer, mut player, mut set) in &mut creatures {
        for (_, row) in asked.iter().filter(|(o, _)| *o == object.0) {
            if let Some(&(node, length)) = performer.clips.get(row) {
                if let Some((old, ..)) = performer.flinch.take() {
                    player.stop(old);
                }
                player.play(node).set_weight(0.0);
                performer.flinch = Some((node, now, length));
                info!(
                    "{now:.2} s: object {} plays additive row {row} ({length:.2} s)",
                    object.0
                );
            } else {
                debug!("{now:.2} s: object {} has no clip for additive row {row}", object.0);
            }
        }
        for slot in [0, 1] {
            let layer = if slot == 0 { performer.flinch } else { performer.upper };
            let Some((node, began, length)) = layer else {
                continue;
            };
            let t = now - began;
            if t >= length {
                player.stop(node);
                if slot == 0 {
                    performer.flinch = None;
                } else {
                    performer.upper = None;
                    // The override row's end is `CCCreature::FadeOutFinishedAnimation` (0x006AA8F0): for the unequip row
                    // 109, out of combat with the weapons not drawn, the combat trees go (SetCombatTrees(0)).
                    if let Some(o) = world.0.get(object.0)
                        && o.state.get("weapons_unsheathed").copied().unwrap_or(0) == 0
                        && o.state.get("combat_state").copied().unwrap_or(0) == 0
                    {
                        performer.stance_wanted = false;
                    }
                }
            } else {
                // The weight rises over the blend it was played at, and holds to the clip's end: an override row is State 1
                // or 2, whose Done is `FadeOutFinishedAnimation` (0x00694E90): weight 0 at once (blend -1.0, `SetImmediate`)
                // and the clip stopped, so there is no fall (the clip stopping above).
                let rise = (t / if slot == 0 { OVERRIDE_RISE } else { UPPER_RISE }).min(1.0);
                if performer.additive.contains(&node) {
                    // An additive clip (the mabari's `dmg_v1`) goes on at its weight, not in the base's ratio.
                    if let Some(active) = player.animation_mut(node) {
                        active.set_weight((OVERRIDE_WEIGHT * rise).max(f32::MIN_POSITIVE));
                    }
                } else {
                    set.set_override(node, OVERRIDE_WEIGHT * rise);
                }
            }
        }
    }
    // What was asked of a creature without clips for it is let go.
}

/// The target's evade on a miss (lib-agent-2, anim2hit 3 and cbt-ev, 0x006AAE20): the attacker's swing clip reached its event 2 with
/// the blow a miss. The gate (cbt-ev, "Q3", read at 0x006AAE9E to 0x006AAF4E), after the clip and facing: the target is
/// idle (no command) and the attacker's own queue is empty (its count includes the command under way, so an attacker mid-attack
/// never finds it so: inferred); or its own attack command is in its Swing sub-action (1: `0x0073C7B0`), aimed at this attacker, with a
/// melee weapon, and both its hands' results still 0 or 3 (no result yet, or a miss). Never while it walks up (sub-actions 4, 50, 39),
/// turns or uses an ability. The attacker's melee reach (`0x006A3DC0`) is implied by a melee swing having reached its event 2.
/// The target must face the attacker within 30 degrees. Then Evade v1 (181) or v2 (176) by the parity of rand(): the engine adds a
/// PlayAnimation command in front with override 2 (`0x0073D150`: flags 1, 0, 2 call `ClearAllCommands(1, 0)` first), so the target's
/// whole queue is cleared (its own swing cancelled, -2) and the evade is its one command.
pub(super) fn evade(
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(&ScriptObject, &mut Performer, &crate::world::level::Walker)>,
) {
    let now = creature_clock(&world);
    let asked: Vec<(u32, u32)> = creatures
        .iter_mut()
        .filter_map(|(object, mut performer, ..)| performer.evade_for.take().map(|t| (object.0, t)))
        .collect();
    for (attacker, target) in asked {
        let Some(from) = world.0.get(attacker).map(|o| Vec2::new(o.position[0], o.position[1])) else {
            continue;
        };
        let attacker_queue = world
            .0
            .get(attacker)
            .map_or(0, |o| o.commands.len() + usize::from(o.current.is_some()));
        for (object, mut performer, walker) in &mut creatures {
            if object.0 != target || world.0.creature_dead(target) || world.0.update_held(target) {
                continue;
            }
            let Some(o) = world.0.get(target) else { continue };
            let allowed = if o.current.is_none() {
                attacker_queue == 0
            } else if o.current.as_ref().is_some_and(|c| c.kind == ATTACK) {
                performer.attack.as_ref().is_some_and(|a| {
                    a.target == attacker
                        && a.swing
                            .as_ref()
                            .is_some_and(|s| s.melee && s.swing.hands.iter().all(|h| matches!(h.result, 0 | 3)))
                })
            } else {
                false
            };
            // The clip must be the tree's own: a creature without an evade node (wolf, ogre) resolves row 181 to its pause.
            let has_clip = performer.clips.get(&EVADE_V1).is_some_and(|c| c.0 != performer.pause);
            if !allowed || !has_clip {
                continue;
            }
            let here = Vec2::new(o.position[0], o.position[1]);
            let to = from - here;
            let facing = Vec2::new(-walker.facing.sin(), walker.facing.cos());
            if to.length_squared() < 1e-6 || facing.angle_to(to).abs().to_degrees() > EVADE_FACING {
                continue;
            }
            let row = if performer.random() & 1 == 0 {
                EVADE_V2
            } else {
                EVADE_V1
            };
            let row = if performer.clips.contains_key(&row) {
                row
            } else {
                EVADE_V1
            };
            // QueueNewCommand's own path: add behaviour 2 clears hard, through the scripts' ClearAllCommands.
            paragon_core::queue_command_front(
                &mut world.0,
                target,
                CommandData {
                    kind: PLAY_ANIMATION,
                    ints: vec![row, 1, 0],
                    ..CommandData::default()
                },
                2,
            );
            info!("{now:.2} s: object {target} evades {attacker} (row {row})");
        }
    }
}

/// The deathblow's rows: table 102 `syncdeathanimations`, whose rows give the attacker's clip (CastAnim) and the target's (React).
const TABLE_SYNC_DEATH: i32 = 102;
/// The attacker's animation where no row of table 102 fits (anim_base 107, Attack v1).
const DEATHBLOW_DEFAULT_CAST: i32 = 107;

/// CommandDeathBlow (type 38, on the attacker alone: the scripts queue it at the front after SetAttackResult 4, combat_h.nss:957),
/// its start handler 0x00745E10 (DAOLib dev/ANIMATION.md, "The deathblow", and the Deathblow entry above it; lib-agent-2,
/// 2026-10-23): a row of table 102 syncdeathanimations by `paragon_core::deathblow_row` (the exact match, `rand() % n` among
/// several), the plain death (no row) for a target already in ExecuteEffect (the guard 0x0073C5F0 at 0x00745F54-0x00745F68).
/// The kill lands here, at the start: a type-7 death effect on the target, the attacker its creator, its ints the row and 1
/// (`Functions::deathblow_death`, 0x007461C3-0x00746234 through 0x007A1A20), whose handler 0x007A12E0 raises APPLY_EFFECT and
/// queues the target's ExecuteEffect (32), which plays the row's React (`die`, from the effect's animation). No animation
/// event and no scripted damage: event 30 only paints a visual effect (0x006A62F0). The target is given no command and is
/// neither moved nor turned; the attacker plays the row's CastAnim (sub-action 37, 0x007A5FC0) where it stands, turned to the
/// target. Its placement record (0x0074639D's 0.15 s) reaches only the root-motion object, whose update (0x00A65ED0) moves a
/// creature for a clip with a gob track (field 4008) alone, which no deathblow clip has (DAOLib dev/ANIMATION.md, "Who carries
/// out the placement"): in vanilla the attacker moved 0.004 m across a deathblow (#298, Eluvian). No row: the attacker plays
/// 107 and the target dies table 103's
/// row 1. Not done: the large creatures' own spots (tables 118 to 122) and the slow motion (0x00745DF0).
#[allow(clippy::type_complexity)]
pub(super) fn deathblow(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &mut crate::world::level::Walker,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
        &mut Transform,
    )>,
) {
    use paragon_core::Data;
    let now = creature_clock(&world);
    let data = InstallData::new(&install.0, None);
    // The deathblows begun this frame: attacker, its command and the target.
    let starts: Vec<(u32, u64, u32, i32)> = creatures
        .iter()
        .filter_map(|(object, performer, ..)| {
            // A finished deathblow (its sub-actions done, waiting for its next step) is not begun again.
            let c = world.0.under_way(object.0)?;
            (c.kind == paragon_core::DEATHBLOW && performer.blow.is_none()).then(|| {
                (
                    object.0,
                    c.id,
                    c.objects.first().copied().unwrap_or(paragon_core::OBJECT_INVALID),
                    c.ints.first().copied().unwrap_or(0),
                )
            })
        })
        .collect();
    for (attacker, command, target, kind) in starts {
        let target_ok = world
            .0
            .get(target)
            .is_some_and(|o| o.kind == paragon_core::ObjectType::Creature)
            && !world.0.creature_dead(target)
            && target != attacker;
        let (from, wield) = creatures
            .iter()
            .find(|c| c.0.0 == attacker)
            .map_or((Vec2::ZERO, 1), |c| (c.8.translation.truncate(), c.1.wield));
        // A creature with nothing equipped in the script world (a bare model; placed and created creatures carry their
        // template's items, level.rs give_template_items and objects.rs create_object) is taken as wielding a blade in the
        // style its model was built in, where the engine would find no row for an empty hand.
        let look = creatures.iter().find(|c| c.0.0 == target).map(|c| c.7.appearance);
        // The guard 0x0073C5F0 (0x00745F54): a target already in ExecuteEffect (command 32) gets the plain death.
        let executing = executing_effect(&world.0, target);
        let standin = world
            .0
            .get(attacker)
            .is_some_and(|o| o.equipped.is_empty())
            .then_some((1, wield));
        // The row: the script's type, else table 102's exact match (paragon_core::deathblow_row, lib-agent-2 cbt-db: the start handler
        // 0x00745E10), the gore option taken as on (the game's default; its byte, 0x00838210, is not identified). None: the attacker
        // plays animation 107 and the target dies the plain table-103 row 1 death.
        // The start's first gate (0x00745EAF: ForScript_IsHumanoid 0x006A25A0 on the attacker, else the handler answers 0 and
        // does nothing): the attacker's apr_base CombatModelTree has "combat_humanoid". It holds for every row, a script's
        // included: the main-hand weapon class test (0x00745F29, PiercingType 1 or 2) is in the type-0 choice alone, so a
        // row the script gives skips it (settled in the disassembly: the jump at 0x00745F00 passes over it).
        // Inferred: that the command then ends FAILED (what the answer 0 does to a command is unread).
        let attacker_look = creatures.iter().find(|c| c.0.0 == attacker).map(|c| c.7.appearance);
        let humanoid = {
            let row = world
                .0
                .get(attacker)
                .map(|o| o.appearance)
                .filter(|a| *a != 0)
                .or(attacker_look)
                .unwrap_or(0);
            let mut functions = paragon_core::Functions::new(&mut world.0);
            functions.data = Some(&data);
            paragon_core::combat_humanoid_look(&functions, row)
        };
        if !humanoid {
            world.0.complete(attacker, FAILED);
            info!(
                "{now:.2} s: object {attacker}'s deathblow on {target} is refused: the attacker is no combat humanoid"
            );
            continue;
        }
        let row = {
            let mut rand = || {
                creatures
                    .iter_mut()
                    .find(|c| c.0.0 == attacker)
                    .map_or(0, |mut c| c.1.random())
            };
            let mut functions = paragon_core::Functions::new(&mut world.0);
            functions.data = Some(&data);
            let (row, why) = if !target_ok {
                (0, "no target".into())
            } else if executing {
                (0, "the target in ExecuteEffect".into())
            } else {
                paragon_core::deathblow_row(&functions, attacker, target, kind, true, standin, look, &mut rand)
            };
            info!("{now:.2} s: object {attacker}'s deathblow row {row} ({why})");
            row
        };
        if row == paragon_core::DEATHBLOW_REFUSED {
            // The weapon class test refused it (0x00745F3D): the handler answers 0 and has done nothing. Inferred: the
            // command then ends FAILED.
            world.0.complete(attacker, FAILED);
            continue;
        }
        if target_ok {
            // The kill, at the start (0x007461C3-0x00746234): the target's death effect, its APPLY_EFFECT run on its script.
            with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                f.deathblow_death(attacker, target, row)
            });
        }
        let cast = if row > 0 {
            data.m2da_int(TABLE_SYNC_DEATH, "CastAnim", row, "").unwrap_or(0)
        } else {
            DEATHBLOW_DEFAULT_CAST
        };
        if target_ok {
            world.0.melee.release(target, None);
        }
        let to = creatures
            .iter()
            .find(|c| c.0.0 == target)
            .map_or(from, |c| c.8.translation.truncate());
        let chosen = if target_ok {
            creatures
                .iter_mut()
                .find(|c| c.0.0 == attacker)
                .and_then(|mut c| load_row(&install.0, &mut graphs, &mut clip_assets, c.5, c.6, c.7, &mut c.1, cast))
        } else {
            None
        };
        let Some((cast_node, cast_len)) = chosen else {
            // No clip to play: the command done.
            world.0.complete(attacker, if target_ok { SUCCESSFUL } else { FAILED });
            info!("{now:.2} s: object {attacker}'s deathblow on {target} has no clip (row {row}, cast {cast})");
            continue;
        };
        if let Some(mut c) = creatures.iter_mut().find(|c| c.0.0 == attacker) {
            let p = &mut *c.1;
            p.attack = None;
            p.until = None;
            p.moving = false;
            p.blow = Some(Blow {
                command,
                until: now + cast_len,
                followed: paragon_core::positional_row(row),
            });
            c.4.stop(true);
            c.4.speed = 0.0;
            c.4.running = false;
            c.3.play(&mut c.2, cast_node, BLEND);
            // The cast clip hands back to the pause when it is done (0x00696C50, at 3.0), the command ending with it.
            let pause = c.1.pause;
            let (graph, rest, tree) = (c.5, c.6, c.7);
            let (performer, clips) = (&mut c.1, &mut c.3);
            clips.follow(
                cast,
                pause,
                |r| row_transition(&data, r),
                |r| row_loops(&data, r),
                |r| {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        performer,
                        r,
                    )
                    .map(|c| c.0)
                },
            );
            // Turned to the target from where it stands.
            c.4.facing = f32::atan2(-(to.x - from.x), to.y - from.y);
        }
        info!(
            "{now:.2} s: object {attacker} deathblows {target}: row {row}, cast {cast} ({cast_len:.2} s), the kill at its start"
        );
    }
    // The blows under way: their end.
    for (object, mut performer, mut player, mut transitions, _, _, _, _, _) in &mut creatures {
        if let Some(blow) = performer.blow.as_ref()
            && now >= blow.until
        {
            let command = blow.command;
            performer.blow = None;
            if world.0.get(object.0).and_then(|o| o.current.as_ref()).map(|c| c.id) == Some(command) {
                world.0.complete(object.0, SUCCESSFUL);
            }
            // The pause comes by the clip's Done, asked at its start; a clip that had not ended is handed back now.
            if !transitions.handing_on() {
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
            }
        }
    }
}

/// What `Conversation::BindLookAt` (0x007F2460) does to a creature a cut binds besides the look-at: `HardStop` (the movement
/// controller to idle, its tree weights zeroed and leaf clips stopped: 0x00A6BE10) and `SetCombatTrees(0)` (0x006A7F30, the
/// combat trees off). The equip events 5 and 6 are the cut's weapons (`ActionDrawWeapon`). Not done: `StopAllSounds`
/// (0x0069E590: `SoundEmitter::StopAllInstances` on the emitters at +0x870 and +0x8D0, which Paragon's creature voices do not
/// map to yet) and the physics controller's destruction.
pub(super) fn bound_to_cut(
    mut commands: Commands,
    mut bound: Query<
        (Entity, &mut Performer, &mut crate::world::level::Walker),
        Added<crate::conversation::cutscene::Acting>,
    >,
) {
    for (entity, mut performer, mut walker) in &mut bound {
        performer.stance_wanted = false;
        hard_stop(&mut commands, entity, &mut performer, &mut walker);
    }
}

/// The movement controller to idle at once, with no clip left: `MovementController::HardStop` 0x00A63AF0 (`SetState(0)`, then
/// `MovementAnimController::HardStop` 0x00A6BE10: `SetMode(1, 0)`, tree weights zeroed, leaf clips stopped). Here: the path
/// dropped, the motion idle, the start or stop clip let go (`held`, `stop_row`) and the clip's root motion ended. Inferred
/// (#169): that HardStop ends the root motion (the stopped leaf clip implies it), and that a creature's death does the same
/// (what a death does to the controller is unread).
pub(crate) fn hard_stop(
    commands: &mut Commands,
    entity: Entity,
    performer: &mut Performer,
    walker: &mut crate::world::level::Walker,
) {
    performer.moving = false;
    walker.stop(false);
    walker.set_state(crate::movement::transition::Motion::Idle);
    walker.held = None;
    walker.stop_row = 0;
    walker.stop_pending = false;
    walker.speed = 0.0;
    walker.running = false;
    walker.turning = None;
    walker.heading = None;
    commands
        .entity(entity)
        .remove::<crate::creature::root_motion::RootMotion>();
}

/// The blend trees the sustained modes asked for (`creature.blend_tree_changes`, `paragon_core::BlendTreeChange`): a mode's
/// tree is put on its creature in slot 2 (`ApplyAnimationTree(creature, 2, tree, 0)` 0x006B5B30), and taken off with it. The
/// exe queues a play-animation sub-action (0x88 on, 0x89 off) when the change is queued, which runs after the commands before
/// it, so a queued change waits here until the creature has no command under way or queued (inferred, #169: the sub-action's
/// own record is unread); a direct one is applied at once. A creature with no figure has nothing to show and its queue is
/// dropped.
pub(super) fn apply_mode_trees(mut world: ResMut<ScriptWorld>, mut creatures: Query<(&ScriptObject, &mut Performer)>) {
    let mut drawn = std::collections::HashSet::new();
    for (object, mut performer) in &mut creatures {
        drawn.insert(object.0);
        let Some(o) = world.0.get_mut(object.0) else { continue };
        if o.creature.blend_tree_changes.is_empty() {
            continue;
        }
        let idle = o.current.is_none() && o.commands.is_empty();
        let mut changes = std::mem::take(&mut o.creature.blend_tree_changes).into_iter();
        for change in changes.by_ref() {
            if change.queued && !idle {
                // Not yet: it and the changes after it wait their turn.
                o.creature.blend_tree_changes.push(change);
                break;
            }
            let now = change.on.then_some(change.tree.clone());
            if now.is_some() || performer.mode_tree.as_deref() == Some(change.tree.as_str()) {
                performer.mode_tree = now;
                performer.mode_clips.clear();
            }
        }
        o.creature.blend_tree_changes.extend(changes);
    }
    for id in world.0.ids() {
        if !drawn.contains(&id)
            && let Some(o) = world.0.get_mut(id)
        {
            o.creature.blend_tree_changes.clear();
        }
    }
}

/// A creature made active with an animation (SetObjectActive's nAnimation: the wisps' 1, the rage demon's 648 by
/// WR_SetObjectActive where apr_base BHasAppearAnim says so) plays its clip at once, as the engine's slot 44 does with an
/// instant blend (0x006618B0; DAOLib PARTY.md:16). The script world has queued the static Wait that holds the creature for
/// 80 % of the clip, and a Wait plays nothing over it.
#[allow(clippy::type_complexity)]
pub(super) fn appear_clips(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
) {
    if world.0.appear_clips.is_empty() {
        return;
    }
    let asked = std::mem::take(&mut world.0.appear_clips);
    for (object, mut performer, mut player, mut transitions, graph, rest, tree) in &mut creatures {
        let Some(&(_, row)) = asked.iter().rev().find(|(o, _)| *o == object.0) else {
            continue;
        };
        if let Some((node, length)) = load_row(
            &install.0,
            &mut graphs,
            &mut clip_assets,
            graph,
            rest,
            tree,
            &mut performer,
            row,
        ) {
            transitions.play(&mut player, node, Duration::ZERO);
            debug!("object {} appears: row {row} ({length:.2} s)", object.0);
        }
    }
}

/// A row of the animation tables played on a creature outside its commands, through its slot 44 (0x006AA7E0, then
/// 0x0069B3D0) as a conversation's line with no cut asks it: ShowLine (0x0068E250, at 0x0068E973) plays the line's
/// ConversationLineAnimation at speed 1.0 with the blend code -2.0, a fade over a fifth of the clip's length, and the reply
/// taken after a line marked RevertAnim (0x0068D8F0, at 0x0068D98C) plays row 1, the pause, the same way (lib-agent-2,
/// DAOLib dev/ANIMATION.md, "Conversation gestures on a line with no cut"). No command is queued: nothing ends it but
/// the next clip. The same clip again does nothing.
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayRow {
    pub object: u32,
    pub row: i32,
}

/// A row played with the blend code -1.0, the weight jumping to the clip at once (`CCCreature::Play` 0x006AA7E0 with blend -1.0,
/// DAOLib dev/ANIMATION.md, "The blend"): the pause `BeginConversation` (0x006913E0) gives its owner. Otherwise as [`PlayRow`].
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayRowNow {
    pub object: u32,
    pub row: i32,
}

/// Whether a row's clip loops: the tree node's flag decides (`AnimBase::IsAnimationLooping` 0x00A5E940, asked by 0x00695390),
/// the animation table's Type bit 0 only for a clip no tree has. The two agree on every row of humanoid.anb (lib-agent-2,
/// the review of #385); monster trees were not compared. Row 1, the pause, loops.
pub(crate) fn row_loops(data: &InstallData, row: i32) -> bool {
    use paragon_core::Data;
    row == 1 || data.m2da_int(TABLE_ANIMATIONS, "Type", row, "").unwrap_or(0) & 1 != 0
}

/// A row's TransitionTo (the next clip, AnimBase +0x140 when the creature's trees have the row, 0x00A5FCC0); 0 for none.
pub(crate) fn row_transition(data: &InstallData, row: i32) -> i32 {
    use paragon_core::Data;
    data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", row, "").unwrap_or(0)
}

/// The rows asked by `PlayRow` played, and a one-shot of them, done, handed to its TransitionTo as the animation set's Done
/// does (0x00696C50, at 3.0: `TRANSITION_BLEND`): a gesture back to the pause, an enter clip on to its loop (800 to 802).
/// A row loops by its Type bit 0 (`row_loops`), any other is a one-shot.
#[allow(clippy::type_complexity)]
pub(super) fn play_rows(
    install: Res<crate::world::level::Install>,
    mut asked: MessageReader<PlayRow>,
    mut asked_now: MessageReader<PlayRowNow>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
) {
    let mut asked: Vec<(PlayRow, bool)> = asked.read().map(|a| (*a, false)).collect();
    asked.extend(asked_now.read().map(|a| {
        (
            PlayRow {
                object: a.object,
                row: a.row,
            },
            true,
        )
    }));
    let data = InstallData::new(&install.0, None);
    for (object, mut performer, mut player, mut transitions, graph, rest, tree) in &mut creatures {
        let Some((row, instant)) = asked
            .iter()
            .rev()
            .find(|a| a.0.object == object.0)
            .map(|a| (a.0.row, a.1))
        else {
            continue;
        };
        let (node, length) = if row == 1 {
            let length = install
                .0
                .anim_clip(tree.appearance, tree.gender, 1)
                .and_then(|f| crate::creature::anim::read_clip(&install.0, &f).ok())
                .map_or(0.0, |c| c.length);
            (performer.pause, length)
        } else {
            match load_row(
                &install.0,
                &mut graphs,
                &mut clip_assets,
                graph,
                rest,
                tree,
                &mut performer,
                row,
            ) {
                Some(found) => found,
                None => continue,
            }
        };
        if transitions.main() == Some(node) {
            continue;
        }
        let blend = if instant {
            Duration::ZERO
        } else {
            Duration::from_secs_f32(0.2 * length)
        };
        let one_shot = !row_loops(&data, row);
        let playing = transitions.play_row(&mut player, row, node, blend);
        if !one_shot {
            playing.repeat();
        } else {
            // The clip's TransitionTo when it is done (Done, 0x00696C50), and on from a one-shot of its own: a gesture
            // back to the pause, an enter clip on to its loop (800 to 802).
            let pause = performer.pause;
            transitions.follow(
                row,
                pause,
                |r| row_transition(&data, r),
                |r| row_loops(&data, r),
                |r| {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        r,
                    )
                    .map(|c| c.0)
                },
            );
        }
        debug!("object {} plays row {row} ({length:.2} s)", object.0);
    }
}

/// The pause's twitches, anim_base rows 640 to 644 (pausetwitch_v1 to v5): one-shot clips the engine
/// picks among at random, not the trees.
pub const TWITCHES: [i32; 5] = [640, 641, 642, 643, 644];

/// The engine's idle twitch (lib-agent-2, animidle 1.2: `CCCreature::UpdateIdleTwitch`, 0x006AB6E0): a creature out of
/// combat, in its pause (base animation row 1) with no current command, plays one of the twitches when its countdown has
/// run out.
///
/// The tests are the exe's, in its order (0x006AB708 to 0x006AB793): not in the combat state (0x006A2580), the pause
/// the base animation (0x006956B0 == 1), no current command (0x0073C600), and below AI level 2 a party member within 50 m
/// on the ground (0x006AB749: 0x00630120, squared 2500); the countdown (`paragon_core::idle_twitch`,
/// `ResetTwitchCountdown` 0x006A59D0) then runs down by the frame's time, so what it keeps while the creature is busy is
/// not lost. The creature's own update (`CCCreature::Update`) must run: active, not held, in an AI level list. Paragon
/// keeps a mover and a dead creature apart from "the pause is the base animation" as `moving` and `creature_dead`, as its
/// locomotion and death are not the clip set's main clip.
///
/// The countdown is rolled at the creature's load (`OnCreated` 0x006C2118, its initial offset), at every command's end
/// (`EndShared`, `World::twitch_resets`) and when it runs out, whatever else happens then (0x006AB8DC). When it runs out
/// and the creature has no active ability with a blend tree (0x0071A530), the weapons are first brought to the area's
/// WeaponsDrawn (0x006A8580(0, 0), read 2026-10-23: a Sheathing queued at the back, a draw (int 0 = 1) where WeaponsDrawn
/// says so, else the toggle (2), with no delay, and no twitch follows); a creature with a weapon drawn (0x007C34C0) stays;
/// else the commands `paragon_core::idle_twitch::queued_commands` gives are queued at the back, a PlayAnimation 111
/// while the combat trees are on and the twitch itself, which then runs as any PlayAnimation does. `rand()` is the C
/// runtime's (`Randoms::crt_rand`), a stream of its own.
pub(super) fn idle_twitch(
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut creatures: Query<(&ScriptObject, &mut Performer, &mut AnimationPlayer, &ClipSet)>,
) {
    use paragon_core::Data;
    use paragon_core::idle_twitch::{
        ABILITIES_TABLE, base_ms, countdown_ms, has_blend_tree_ability, load_offset_ms, queued_commands,
    };
    let now = creature_clock(&world);
    let party = paragon_core::members_in_order(&world.0);
    let mode = world.0.interface.game_mode;
    let controlled = paragon_core::controlled(&world.0);
    let ended = std::mem::take(&mut world.0.twitch_resets);
    let data = InstallData::new(&install.0, None);
    for (object, mut performer, mut player, transitions) in &mut creatures {
        let elapsed_ms = ((now - performer.twitch_clock).max(0.0) * 1000.0) as i32;
        performer.twitch_clock = now;
        // The pause played as row 1 runs at its speed + (rand % 90) / 100 - 0.45 (0x0069B478), drawn when it becomes the
        // main clip.
        let pause_main = transitions.main() == Some(performer.pause);
        if pause_main && !performer.pause_speed_set {
            let speed = 1.0 + (performer.random() % 90) as f32 / 100.0 - 0.45;
            if let Some(active) = player.animation_mut(performer.pause) {
                active.set_speed(speed);
            }
        }
        performer.pause_speed_set = pause_main;
        let Some(o) = world.0.get(object.0) else { continue };
        let hostile = paragon_core::hostile_to(&world.0, object.0, controlled);
        let base = base_ms(mode, party.contains(&object.0), hostile);
        let runs = o.active && paragon_core::ai_updated(&world.0, object.0) && !world.0.update_held(object.0);
        let idle = pause_main
            && !performer.moving
            && !world.0.creature_dead(object.0)
            && o.current.is_none()
            && o.commands.is_empty()
            // Out of combat by the combat state (0x006A2580), not by the stance: a drawn creature keeps the combat trees.
            && o.state.get("combat_state").copied().unwrap_or(0) != 1;
        let near = paragon_core::ai_level(&world.0, object.0) >= 2
            || party
                .iter()
                .filter_map(|&m| world.0.get(m))
                .any(|m| (o.position[0] - m.position[0]).powi(2) + (o.position[1] - m.position[1]).powi(2) < 2500.0);
        let drawn = o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0;
        let template_drawn = o.state.get("weapons_drawn").copied().unwrap_or(0) != 0;
        let blend_tree = has_blend_tree_ability(&o.creature.modal, |a| {
            data.m2da_string(ABILITIES_TABLE, "BlendTree", a, "")
        });
        // Set at the creature's load (OnCreated: the load's offset) and at a command's end (initial 0).
        if performer.twitch_ms.is_none() {
            let offset = load_offset_ms(hostile, world.0.random.crt_rand());
            performer.twitch_ms = Some(countdown_ms(base, world.0.random.crt_rand(), offset));
        }
        if ended.contains(&object.0) {
            performer.twitch_ms = Some(countdown_ms(base, world.0.random.crt_rand(), 0));
        }
        if !(runs && idle && near) {
            continue;
        }
        let left = performer.twitch_ms.unwrap_or(0) - elapsed_ms;
        performer.twitch_ms = Some(left);
        if left > 0 {
            continue;
        }
        // Every path out of the expired countdown reloads it (0x006AB8DC).
        performer.twitch_ms = Some(countdown_ms(base, world.0.random.crt_rand(), 0));
        if blend_tree {
            continue;
        }
        if drawn != template_drawn {
            world.0.add_command(
                object.0,
                CommandData {
                    kind: SHEATHING,
                    ints: vec![if template_drawn { 1 } else { 2 }, 0],
                    ..CommandData::default()
                },
            );
            continue;
        }
        if drawn {
            continue;
        }
        let pick = world.0.random.crt_rand();
        for command in queued_commands(performer.clips.combat_trees(), mode, pick) {
            world.0.add_command(object.0, command);
        }
    }
}

/// A stance's idle, its move cycle at its rate, and the move's ground speed and its cycle's; and
/// its run's (#34; combat's is its run again, the combat trees having one cycle).
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    pub pause: AnimationNodeIndex,
    pub walk: Option<(AnimationNodeIndex, f32)>,
    pub speed: f32,
    pub clip_speed: f32,
    pub run: Option<(AnimationNodeIndex, f32)>,
    pub run_speed: f32,
    pub run_clip_speed: f32,
}

/// #34, #277: flag 1 (run) of the sub-action a command walks by, as each command's start sets it (read 2026-10-25):
/// - a move to a location (sub-action 14 on a copy of the command's data), to an object (0x00746F00, sub-action 4 or 15
///   on a copy) and to several places (sub-action 52 on a copy, 0x007457C0): the command's flag 1, the script's bRun
///   (CommandMoveToLocation's int 0 holds it too, Paragon's own), the follow's always 1 (DAOLib dev/PARTY.md:344);
/// - an attack (`Commands::AttackStep` 0x00742FD0): 1 for the melee approach (sub-action 4); the ranged one (15) sets
///   none, which the attack's approach gives itself, so this is the melee's;
/// - an ability (0x00743F50): 1 for each approach, 4, 14 and 15;
/// - a use (`Commands::UseObjectStart` 0x00745920, sub-action 4) and a conversation (0x007452A0, sub-action 15 or 14): 1;
/// - an interaction's reposition (0x00743690, sub-action 15 or 14) sets none, and nothing else walks.
pub(super) fn run_flag(command: &CommandData) -> bool {
    match command.kind {
        MOVE_TO_LOCATION => command.flag(paragon_core::FLAG_RUN) || command.ints.first().is_some_and(|r| *r != 0),
        MOVE_TO_OBJECT | MOVE_TO_POINTS => command.flag(paragon_core::FLAG_RUN),
        ATTACK | USE_ABILITY | USE_OBJECT | START_CONVERSATION => true,
        _ => false,
    }
}

/// #277: whether a walk runs, as the move update decides it when it starts the walk on a new path
/// (`CSSubActionHandler::MoveUpdate` 0x007A9130, at 0x007A9370..0x007A93D0): `SetMoving(run)` (0x00A639C0: movement
/// state 2, run, else 1, walk) with run = (the sub-action's flag 1, or the creature's combat state, the first dword of
/// its combat data +0xC60, non-zero) and its byte +0xB25 clear and the path long ([`long_way`] with 2.0). In combat the
/// speed is the combat one whichever (`Mover::GetSpeed` 0x00A63120 takes Game_CbtSpeed for states 1 and 2 once the
/// combat trees are on, 0x00A631D0 from 0x006A7F30), which the stance's walk and run both are here.
/// Byte +0xB25 is the controller's +0xF5, written only by its constructor, so it never blocks a run (DAOLib dc0d73b).
pub(super) fn runs(flag: bool, fighting: bool, path: &[Vec3]) -> bool {
    (flag || fighting) && long_way(path, 2.0)
}

/// The walk-or-run length test, 0x00A62E00(limit) (the creature's MovementPath at [creature+0xA40], ID 33580; DAOLib PATHFINDING.md), on a path whose first point is where
/// the walk starts (INFERRED: the engine's path holds its start as Paragon's does, `walker.next` being 1): 5 points or
/// more is long; under 2 is not; else the start (MovementPath +0x60, `SetStart` 0x00A62990) more
/// than `limit` from the goal (+0x30, `SetGoal` 0x00A629C0) on the ground, or the squares of the legs' ground lengths
/// summed past limit squared (sic: the squares summed, 0x00A62EA8..0x00A62F16), each leg added and tested in turn.
fn long_way(path: &[Vec3], limit: f32) -> bool {
    let n = path.len();
    if n >= 5 {
        return true;
    }
    if n < 2 {
        return false;
    }
    let limit = limit * limit;
    if path[0].truncate().distance_squared(path[n - 1].truncate()) > limit {
        return true;
    }
    let mut sum = 0.0;
    for leg in path.windows(2) {
        sum += leg[0].truncate().distance_squared(leg[1].truncate());
        if sum > limit {
            return true;
        }
    }
    false
}

impl Performer {
    pub fn new(pause: AnimationNodeIndex, clips: HashMap<i32, (AnimationNodeIndex, f32)>) -> Self {
        Self {
            pause,
            clips: ClipCache::new(clips),
            borrowed: None,
            borrowed_clips: HashMap::default(),
            mode_tree: None,
            mode_clips: HashMap::default(),
            walk: None,
            until: None,
            animation: None,
            step: None,
            kept: None,
            moving: false,
            attack: None,
            using: None,
            deadline: None,
            talking: None,
            follow: None,
            drawn: false,
            goal: None,
            run: None,
            start_at: None,
            searching: None,
            stall: paragon_core::Stall::default(),
            band: None,
            turned: false,
            blocked: paragon_core::in_way::Blocked::Clear,
            held: None,
            exploring: None,
            fighting: None,
            stance_wanted: false,
            stance_known: false,
            combat_seen: false,
            twitch_ms: None,
            twitch_clock: 0.0,
            pause_speed_set: false,
            rng: 0x9E37_79B9,
            events: HashMap::default(),
            swing_events: HashMap::default(),
            cast_events: HashMap::default(),
            dual_wield: false,
            last_swing: None,
            flinch: None,
            layers: None,
            additive: Default::default(),
            upper: None,
            drawing: None,
            deferred: None,
            offsets: HashMap::default(),
            evade_for: None,
            wield: 1,
            pose: None,
            blow: None,
            interact: None,
            last_row: None,
            last_node: None,
        }
    }

    /// The current animation's row (AnimBase +0x13C) given the main animation now playing: the row of the clip when this
    /// is a new one (the pause is row 1), else the last (a movement cycle is the movement controller's, not the set's).
    pub(crate) fn current_row(&mut self, main: Option<AnimationNodeIndex>) -> Option<i32> {
        if main != self.last_node {
            self.last_node = main;
            let row = main.and_then(|node| {
                if node == self.pause {
                    return Some(1);
                }
                self.clips
                    .iter()
                    .chain(self.borrowed_clips.iter())
                    .chain(self.mode_clips.iter())
                    .find(|(_, (n, _))| *n == node)
                    .map(|(row, _)| *row)
            });
            if row.is_some() {
                self.last_row = row;
            }
        }
        self.last_row
    }

    /// Whether a deathblow of it puts it on the camera's follow list (`Blow::followed`).
    pub fn camera_follows(&self) -> bool {
        self.blow.as_ref().is_some_and(|b| b.followed)
    }

    /// A figure drawn again (the hero's shape changed, `level::redraw_hero`): the new figure's clips, cycles, stances and
    /// their events taken, everything the creature is doing kept (its commands' state, its pose, its draw), which
    /// names animations by row. The clips playing on the old graph (the flinch, the upper body's, a stop handing back to the pause) are dropped with it.
    pub fn refigure(&mut self, figure: Performer) {
        self.pause = figure.pause;
        // The trees' order is the creature's (SetCombatTrees was asked of it), not the figure's.
        let combat_trees = self.clips.combat_trees();
        self.clips = figure.clips;
        self.clips.set_combat_trees(combat_trees);
        self.walk = figure.walk;
        self.run = figure.run;
        self.exploring = figure.exploring;
        self.fighting = figure.fighting;
        self.events = figure.events;
        self.swing_events = figure.swing_events;
        self.cast_events = figure.cast_events;
        self.dual_wield = figure.dual_wield;
        self.offsets = figure.offsets;
        self.wield = figure.wield;
        self.layers = figure.layers;
        self.additive = figure.additive;
        self.flinch = None;
        self.upper = None;
    }

    /// The next of a small generator (xorshift), for the picks the engine makes with rand().
    pub(super) fn random(&mut self) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng
    }

    /// The row of a swing's clip (the engine's picker, 0x00A3AFE0, lib-agent-2 anim2-hits): of the
    /// rows of its result that fit the hands that landed (`mask`: 1 the main hand's, 2 the off hand's,
    /// 3 both), at random, never the one it last swung for the same key (with more than two, nor the one
    /// before it). The pool is the table's, whatever clips the creature has: a row it has no clip for plays Attack v1
    /// (`0x006A41A0`'s fallback to row 107, DAOLib dev/ANIMATION.md), so the rage demon, with no v5, swings v1 for two picks in six.
    pub(super) fn pick_swing(&mut self, missed: bool, mask: u8) -> i32 {
        let pool: Vec<i32> = if missed { &MISS_ROWS[..] } else { &HIT_ROWS[..] }
            .iter()
            .filter(|(_, wield)| wield & mask != 0)
            .map(|(row, _)| *row)
            .collect();
        let n = pool.len();
        if n <= 1 {
            return pool.first().copied().unwrap_or(ATTACK_SWING);
        }
        let index = match self.last_swing {
            Some((m, k, last)) if m == missed && k == mask => {
                if n == 2 {
                    (last + 1) % 2
                } else {
                    (last + 1 + self.random() as usize % (n - 2)) % n
                }
            }
            _ => self.random() as usize % n,
        };
        self.last_swing = Some((missed, mask, index));
        pool[index]
    }

    /// A move's cycle, where the creature is already moving (a move retargeted, a path found again): from a standstill
    /// the movement controller sets off (movement/walk.rs: a run's start clip, else the cycle), as the engine's anim
    /// controller does when its motion begins (`MovementAnimController::UpdateMotion` 0x00A6BD80, `EnterStart`
    /// 0x00A6AE30), whatever the command.
    pub(super) fn begin_move(
        &self,
        walker: &mut crate::world::level::Walker,
        player: &mut AnimationPlayer,
        transitions: &mut ClipSet,
    ) {
        if walker.motion != crate::movement::transition::Motion::Moving {
            return;
        }
        if let Some((cycle, rate)) = self.cycle(walker.running)
            && transitions.main() != Some(cycle)
            && walker.held.is_none()
        {
            transitions.play(player, cycle, MOVE_BLEND).repeat().set_speed(rate);
        }
    }

    /// Whether it fights (its combat trees and the movement controller's combat flag, +0xF9): no transition clips.
    pub fn in_combat(&self) -> bool {
        self.clips.combat_trees()
    }

    /// #34: the cycle a move plays, its run's where it runs and has one.
    pub(crate) fn cycle(&self, running: bool) -> Option<(AnimationNodeIndex, f32)> {
        if running { self.run.or(self.walk) } else { self.walk }
    }
}

/// The blend from one animation into the next: a play call's rate in weight a second, so a fade
/// lasts 1 / rate, and the commands' default rate is 2.5, 0.4 s (lib-agent-2, animfade: sub-action 37
/// at 0x007A4558; the .tbi's per-pair Bezier curves, 0.43 to 0.6 s over seven pairs, are not
/// played yet).
pub(super) const BLEND: Duration = Duration::from_millis(400);

/// A clip's TransitionTo when it is done (the animation set's Done handler, 0x00696C50): blend 3.0, 1/3 s. Seen in play
/// (Eluvian's animation.played): Aim 249 -> Aim Loop 242, Fire 243 -> Withdraw 248 -> Pause 1, Cast Direct 246 -> Cast
/// Direct end 290 -> Pause, the knockdown's 148 -> 151 -> 152 -> Pause, every one at 3.0 where the commands' own plays are
/// at 2.5.
pub(super) const TRANSITION_BLEND: Duration = Duration::from_nanos(333_333_333);

/// The movement tree's blend (rate 4.0, 0.25 s: animmove, MovementAnimController's [+0x50] = the float at 0x00ADEF1C), for its
/// cycles and the pause it goes back to. The controller sets it entering idle from the modes 2, 4, 8 and 0x10 (the byte table at
/// 0x00A6B700, read in the exe: 0 at those, 1 at the others; 0x00A6B6C0), entering a start from 1, 4, 8 and 0x10 (the table at
/// 0x00A6B750; 0x00A6B710), and entering motion from 1, 4 and 8 (0x00A6A865, inferred from the reconciled reading); a play
/// through the pause from the tree's own weights is not a mode change.
pub(crate) const MOVE_BLEND: Duration = Duration::from_millis(250);

/// The LodManager's band pass (0x006184E0, tick 0x00619060; DAOLib dev/PARTY.md:529 on), every 1/3 s of game time
/// (0x00B03C10): each creature's 3-D distance from the camera's point to its model, where it is drawn (another area or no model counts
/// 1000; 0x006170F0), the point the area's layout keeps (`[area +0x658]+0x550`, 0x006170B0): in a cut the player's LOD position, not
/// a camera's (0x007D3A10, `Playing::lod_position`; the player has set the layout's +0x580, 0x007E3DFE, so nothing else writes it), and in play the explore camera's focus, not its eye (seen in play,
/// 2026-10-23, Eluvian's frame capture in the camp: in the tactical view Bodahn, 2 m from the hero and 19 m from the
/// eye, kept his level 0 models, and Shale, 13 m from the panned focus and 6 m from the hero, had his level 2 head;
/// the writer in explore is not read [I]), the band of it (`paragon_core::band_of`: 10 and 29 m, a cutscene 19 and 39), stored on the
/// creature; a change runs UpdateAILevel at once (`set_band`), and the band is the level of detail its models are drawn
/// at (model_lod.rs). The distance (0x006170F0, read 2026-10-23) is x1.5 for a creature under 0.7 of a man's size and
/// x0.5 over 2, the size sqrt((2 PerSpace)^2 + Height^2) of its apr_base row (Height_F for a woman: CAppearance
/// 0x00748A40 and 0x007484A0, by the columns' hashes) over 1.8848; x1.2 for a dead creature that is not the party's.
/// In explore (game mode 0) a creature of LOD class 0, a party member (CCObject +0x240: 2 at construction, 0 when added
/// to the party, 0x00637560, or made a non-party follower, ForScript_AddNonPartyFollower 0x006342E0; 1 when removed,
/// 0x006377E0, or its appearance set, CCCreature::SetAppearance; the active party taken for the class 0 here, a
/// non-party follower not yet [I]), within
/// band 2's outer edge is band 0 whatever its distance (0x00618A90). A placeable is in the pass too (it is scene-controlled, `CCObject::SetSceneControlled` 0x00698E50, as its
/// model loads, `CCPlaceable::LoadModel` 0x00752600, and an inactive object leaves the list, `CCObject::SetActive`
/// 0x00698CD0): its distance is the same 3-D one to its model, a door's x0.5 (the placeable's BaseType +0x638 is 1,
/// 0x00617240), and the pass only shows or hides it (`paragon_core::shown_at`); the band an object is put in is used for a
/// creature alone here. Not modelled: the bands' cost cap.
#[allow(clippy::too_many_arguments)]
pub(super) fn lod_bands(
    time: Res<Time>,
    real: Res<Time<Real>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    game_camera: Option<Res<crate::camera::GameCamera>>,
    cut: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    dialogue: Option<Res<crate::conversation::dialogue::Dialogue>>,
    cameras: Query<&Transform, With<crate::render::render_path::PathCamera>>,
    figures: Query<(&ScriptObject, Option<&crate::world::level::ClipTree>, &Transform)>,
    mut since: Local<f32>,
    mut sizes: Local<HashMap<(i32, i32), f32>>,
    mut doors: Local<HashMap<i32, bool>>,
    mut cut_seen: Local<Option<String>>,
) {
    *since += time.delta_secs();
    // An activation, a party join or a mode's entry asks for the pass at once (the exe's timer set to -1).
    if std::mem::take(&mut world.0.band_pass_due) {
        *since = paragon_core::BAND_PERIOD;
    }
    // A cut's start runs the pass at once from its own LOD origin, as it binds (0x007D3A10 at 0x007E3EE4, then
    // LodManager::Update with 1000 s), so its first frame isn't drawn at the bands the explore camera left.
    let cut_now = cut.as_ref().and_then(|c| c.playing.as_ref()).map(|p| p.name.as_str());
    let began = cut_now.is_some() && cut_now != cut_seen.as_deref();
    if cut_now != cut_seen.as_deref() {
        *cut_seen = cut_now.map(str::to_owned);
    }
    if *since < paragon_core::BAND_PERIOD && !began {
        return;
    }
    *since = 0.0;
    let Ok(camera) = cameras.single() else { return };
    let cutscene = world.0.interface.game_mode == GameMode::Cutscene;
    let eye = match (
        cut.as_ref().and_then(|c| c.playing.as_ref()),
        game_camera.as_ref().and_then(|c| c.eye_and_focus()),
    ) {
        (Some(playing), _) => playing.lod_position(),
        (None, Some((_, focus))) if !cutscene => focus,
        _ => crate::audio::mixer::to_game(camera.translation),
    };
    let explore = world.0.interface.game_mode == GameMode::Explore;
    let area = world.0.get(paragon_core::controlled(&world.0)).map(|c| c.area);
    // Each drawn creature's look and its model's place: where it is drawn, which a cut moves while the object's own
    // position stays where the cut found it (#345: Gorim, his object 10 m off at the conversation's start, drew his level
    // 2 armour in close shots).
    let shown: HashMap<u32, (Option<(i32, i32)>, Vec3)> = figures
        .iter()
        .map(|(o, tree, at)| (o.0, (tree.map(|t| (t.appearance, t.gender)), at.translation)))
        .collect();
    let party = paragon_core::party_members(&world.0);
    // The objects `IsObjectInDialogOrCutscene` (0x005D5600) answers for, which the pass leaves as they are: in dialogue mode
    // a conversation's participants, held in `frozen`, while one is open, else the player's bound objects; in a cutscene the
    // player's bound objects (`GameModeDialog::IsParticipant` 0x0068CC30, `GameModeCutscene::HasActor`).
    let cut_bound = || {
        cut.as_ref()
            .and_then(|c| c.playing.as_ref())
            .map(|p| p.bound_objects())
            .unwrap_or_default()
    };
    world.0.scene_bound = match world.0.interface.game_mode {
        GameMode::Dialog if dialogue.as_ref().is_some_and(|d| d.is_playing()) => world.0.frozen.clone(),
        GameMode::Dialog | GameMode::Cutscene => cut_bound().into_iter().collect(),
        _ => Default::default(),
    };
    let (dt, game_dt) = (real.delta_secs(), time.delta_secs());
    for id in world.0.ids() {
        let Some(o) = world.0.get(id).filter(|o| {
            matches!(
                o.kind,
                paragon_core::ObjectType::Creature | paragon_core::ObjectType::Placeable
            )
        }) else {
            continue;
        };
        let creature = o.kind == paragon_core::ObjectType::Creature;
        // A placeable with no model drawn is not in the list (it is scene-controlled as its model loads), nor is an
        // inactive object (`CCObject::SetActive` takes it out).
        if !creature && !shown.contains_key(&id) {
            continue;
        }
        let mut distance = match shown.get(&id) {
            Some((look, model)) if Some(o.area) == area => {
                let d = eye.distance(*model);
                if creature {
                    let size = (*look).map_or(0.0, |(appearance, gender)| {
                        *sizes
                            .entry((appearance, gender))
                            .or_insert_with(|| crate::world::level::appearance_size(&install.0, appearance, gender))
                    });
                    d * size_factor(size)
                } else {
                    d
                }
            }
            _ => 1000.0,
        };
        if !creature {
            // A door's distance is halved (`LodManager::BandDistance` 0x006170F0 at 0x00617240).
            let door = *doors
                .entry(o.appearance)
                .or_insert_with(|| crate::movement::ground::is_door(&install.0, o.appearance));
            if door {
                distance *= 0.5;
            }
        } else {
            if world.0.creature_dead(id) && !paragon_core::party_pool(&world.0).contains(&id) && id != world.0.hero() {
                distance *= 1.2;
            }
            let band = if explore && party.contains(&id) && distance <= 29.5 {
                0
            } else {
                paragon_core::band_of(distance, paragon_core::band(&world.0, id), cutscene)
            };
            paragon_core::set_band(&mut world.0, id, Some(band));
        }
        // The same put (LodManager::PutInBand 0x006184E0) shows the object or hides it by the band's distance, unless it is
        // bound to the dialogue or cutscene running (`IsObjectInDialogOrCutscene`): a hidden one fades out of the scene and
        // raises no animation event (`paragon_core::set_visible`).
        if world.0.get(id).is_some_and(|o| o.active) && !world.0.object_in_dialog_or_cutscene(id) {
            let shown = paragon_core::shown_at(&world.0, id, distance);
            paragon_core::set_visible(&mut world.0, id, shown, dt, game_dt);
        }
    }
}

/// The fades of the scene's objects each frame (`CCObject::UpdateFade` 0x00695A90, from the client AI master's update, paused
/// or not): an object the band pass hid leaves the scene when its half second is over. The render clock's, not the
/// game's (`paragon_core::tick_scene`).
pub(super) fn scene_fades(time: Res<Time>, real: Res<Time<Real>>, mut world: ResMut<ScriptWorld>) {
    paragon_core::tick_scene(&mut world.0, real.delta_secs(), time.delta_secs());
}

/// The band distance's factor for a creature's size over a man's (0x006170F0: [0x00C33B10] = 1.8848, DAOLib dev/
/// PARTY.md): x1.5 under 0.7, x0.5 over 2, none for no size.
fn size_factor(size: f32) -> f32 {
    if size <= 1e-6 {
        return 1.0;
    }
    let ratio = size / 1.8848;
    if ratio < 0.7 {
        1.5
    } else if ratio > 2.0 {
        0.5
    } else {
        1.0
    }
}

/// PARAGON_ANIM_TRACE: each creature's main clip as it changes, by its anim_base row, in the log ("anim <t> s: object <id>
/// <tag> row <row>, <length> s"), the line Eluvian's animation.played (Eluvian #165) gives of the game, so the two timelines
/// of a fight can be diffed. One observer, so no play call is touched: the clip found back by the Performer's row table.
pub(super) fn trace_clips(
    time: Res<Time>,
    world: Res<ScriptWorld>,
    mut last: Local<HashMap<Entity, AnimationNodeIndex>>,
    creatures: Query<(Entity, &ScriptObject, &Performer, &ClipSet)>,
) {
    for (entity, object, performer, transitions) in &creatures {
        let Some(main) = transitions.main() else {
            continue;
        };
        if last.insert(entity, main) == Some(main) {
            continue;
        }
        let row = if main == performer.pause {
            Some((1, 0.0))
        } else {
            performer
                .clips
                .iter()
                .find(|(_, (node, _))| *node == main)
                .map(|(row, (_, length))| (*row, *length))
        };
        let tag = world.0.get(object.0).map_or("", |o| o.tag.as_str());
        match row {
            Some((row, length)) => info!(
                "anim {:.2} s: object {} {tag} row {row}, {length:.2} s",
                time.elapsed_secs(),
                object.0
            ),
            None => info!(
                "anim {:.2} s: object {} {tag} a clip of no row (walk, run or a cut's)",
                time.elapsed_secs(),
                object.0
            ),
        }
    }
}

/// Each creature's place and facing into the script world, as it moves (GetPosition, GetLocation,
/// the nearest objects); first, a creature a script placed or turned (SetPosition, SetFacing, ...:
/// the world's `placed`) is moved there, so the script's place is not lost to the drawn one (#22:
/// Mouse's human form set where the mouse is, bhm600cr_mouse's EVENT_TYPE_DIALOGUE). A creature a cut is playing
/// keeps its own place: the cut drives its model's place, not the object's (0x007CF450 sets the model's, not the
/// object's +0x120; DAOLib dev/CUTSCENES.md, "The actors"), so a script asks it where it was bound or where a script
/// put it, and the cut's release (0x007E10A0) can tell a creature a script moved from one it did not.
pub(super) fn places_to_world(
    mut world: ResMut<ScriptWorld>,
    mut teleports: MessageWriter<crate::render::vfx::PlaceTeleport>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Transform,
        Option<&mut crate::world::level::Walker>,
        Has<crate::conversation::cutscene::Acting>,
    )>,
    (parents, hooks, named, roots): (
        Query<&ChildOf>,
        Query<(Entity, &crate::creature::model_parts::CrustHook, &GlobalTransform)>,
        Query<(Entity, &NamedNode, &GlobalTransform)>,
        Query<&GlobalTransform, With<crate::world::level::LevelRoot>>,
    ),
) {
    let to_level = roots
        .single()
        .map_or(bevy::math::Affine3A::IDENTITY, |r| r.affine().inverse());
    // The nodes read below, each given to the object whose model holds it: from the nodes up, not down every node of
    // every model each frame (#333).
    let mut nodes: HashMap<Entity, ModelPlaces> = HashMap::default();
    let owner = |node: Entity| {
        std::iter::successors(Some(node), |e| parents.get(*e).ok().map(ChildOf::parent))
            .find(|e| creatures.contains(*e))
    };
    for (node, hook, global) in &hooks {
        if let Some(object) = owner(node) {
            let at = to_level.transform_point3(global.translation()).to_array();
            nodes.entry(object).or_default().crust.push((i32::from(hook.0), at));
        }
    }
    for (node, name, global) in &named {
        if let Some(object) = owner(node) {
            let places = nodes.entry(object).or_default();
            let slot = match name {
                NamedNode::Head => &mut places.head,
                NamedNode::Prop01 => &mut places.prop01,
            };
            slot.get_or_insert(to_level.transform_point3(global.translation()));
        }
    }
    let placed = std::mem::take(&mut world.0.placed);
    for (entity, object, mut at, walker, acting) in &mut creatures {
        let Some(o) = world.0.get_mut(object.0) else { continue };
        if placed.contains(&object.0) {
            // Its effects' emitters leave no streak along the move (SetPlaceTeleport 0x00547940).
            teleports.write(crate::render::vfx::PlaceTeleport(entity));
            at.translation = Vec3::from_array(o.position);
            at.rotation = Quat::from_rotation_z(o.facing.to_radians());
            if let Some(mut walker) = walker {
                walker.facing = o.facing.to_radians();
            }
            continue;
        }
        if !acting {
            o.position = at.translation.to_array();
            o.facing = at.rotation.to_euler(EulerRot::ZYX).0.to_degrees();
        }
        let ModelPlaces {
            mut crust,
            head,
            prop01,
        } = nodes.remove(&entity).unwrap_or_default();
        // Its model's crust nodes, where the animation has them (the melee rings 1 to 9 are centred on them,
        // melee_ring.rs: the node's world place as the graphics last updated it, 0x0055DDF0), by id (each reader finds
        // a hook by its id).
        crust.sort_by_key(|(id, _)| *id);
        o.creature.crust_nodes = crust;
        // Its node `head`'s height above the model's own z (the attack's sight ends, 0x0067C750 via slot 0x1B0).
        o.creature.head = head.map(|h| h.z - at.translation.z);
        // Its node Prop01, where a plain ranged attack's arrow is held (as `crate::render::vfx::hold_point` finds it, crust 0).
        o.creature.prop01 = prop01.map(|p| p.to_array());
    }
}

/// A creature a script has just placed (`SetPosition`, a pooled creature taken by `CreateObject`: the world's `placed`) is moved
/// where the script put it before any command of this frame begins. The exe's `SetPosition` writes the object's place at
/// once (0x006B5EF0), and the commands that follow read it; `places_to_world`, later in the frame, would leave a command
/// beginning in the frame of the placement to search from the creature's drawn place (a pooled creature taken from its
/// parking at (65505, 65505) found no path, #417). `places_to_world` still takes the list and does the same.
pub(super) fn place_early(
    world: Res<ScriptWorld>,
    mut teleports: MessageWriter<crate::render::vfx::PlaceTeleport>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Transform,
        Option<&mut crate::world::level::Walker>,
    )>,
) {
    if world.0.placed.is_empty() {
        return;
    }
    for (entity, object, mut at, walker) in &mut creatures {
        if !world.0.placed.contains(&object.0) {
            continue;
        }
        let Some(o) = world.0.get(object.0) else { continue };
        teleports.write(crate::render::vfx::PlaceTeleport(entity));
        at.translation = Vec3::from_array(o.position);
        at.rotation = Quat::from_rotation_z(o.facing.to_radians());
        if let Some(mut walker) = walker {
            walker.facing = o.facing.to_radians();
        }
    }
}

/// The places of an object's model's nodes that `places_to_world` gives the script world, in the level's space.
#[derive(Default)]
struct ModelPlaces {
    crust: Vec<(i32, [f32; 3])>,
    head: Option<Vec3>,
    prop01: Option<Vec3>,
}

/// A model node `places_to_world` reads by its name, marked as the node is made.
#[derive(Component, Clone, Copy)]
pub(crate) enum NamedNode {
    Head,
    Prop01,
}

/// The nodes named `head` and `Prop01` (in any case), marked once as they are named.
pub(super) fn mark_named_nodes(mut commands: Commands, named: Query<(Entity, &Name), Added<Name>>) {
    for (entity, name) in &named {
        let node = if name.as_str().eq_ignore_ascii_case("head") {
            NamedNode::Head
        } else if name.as_str().eq_ignore_ascii_case("Prop01") {
            NamedNode::Prop01
        } else {
            continue;
        };
        commands.entity(entity).insert(node);
    }
}

/// The animation tables' number among the m2da tables (anim_base): `TransitionTo` is a row's next.
pub(super) const TABLE_ANIMATIONS: i32 = 0;
/// apr_base, the appearances.
pub(super) const TABLE_APPEARANCE_ROWS: i32 = 2;

/// The clips of the PlayAnimation a creature is about to begin, made as it is asked, from its
/// appearance's trees (core's anb::ClipOf): the animation and what its `TransitionTo`s lead on to
/// (650 "Crouch Pray Enter", 652 its loop, 654 its exit), added to its graph and to its
/// `Performer`. The exe looks a clip up by the animation's row when the command runs, so a pattern
/// set by a script at run time (Lily's, 32, by bhm000ar_generic_area's Ambient_Start) is played as
/// one in the template is; Paragon once loaded the template's pattern's clips with the creature and
/// so played none of the other.
#[allow(clippy::type_complexity)]
pub(super) fn fetch_clips(
    install: Res<crate::world::level::Install>,
    world: Res<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
) {
    use paragon_core::Data;
    for (object, mut performer, graph, rest, tree) in &mut creatures {
        if performer.animation.is_some() {
            continue;
        }
        let Some(o) = world.0.get(object.0) else { continue };
        let Some(command) = o
            .current
            .as_ref()
            .or(o.commands.front())
            .filter(|c| c.kind == PLAY_ANIMATION || c.kind == USE_ABILITY || c.kind == paragon_core::INTERACT)
        else {
            continue;
        };
        let data = InstallData::new(&install.0, None);
        if command.kind == paragon_core::INTERACT {
            // An interaction's clips: its table's cells for this creature's side (sub-action 53, 0x007A4BC0), each made as
            // the row is, with no chain after it.
            for row in super::interact::clip_rows(&world.0, &data, command) {
                if !performer.clips.contains_key(&row) {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        row,
                    );
                }
            }
            continue;
        }
        // A PlayAnimation's row; an ability's conjure and cast rows (its CastAnim, the talents' `sw_tal_*` among them,
        // which the creature's load does not preload: #304's hurlocks stood still through Shield Bash and Assault).
        let first = command.ints.first().copied().unwrap_or(0);
        let starts = if command.kind == PLAY_ANIMATION {
            vec![first]
        } else {
            paragon_core::AbilityRow::read(&data, first)
                .map(|r| vec![r.conjure_anim, r.cast_anim])
                .unwrap_or_default()
        };
        for mut row in starts {
            // The chain of rows, a loop's exit and a one-shot's next, as far as the exe's sub-action goes (two).
            for _ in 0..3 {
                if row <= 0 || performer.clips.contains_key(&row) {
                    break;
                }
                load_row(
                    &install.0,
                    &mut graphs,
                    &mut clip_assets,
                    graph,
                    rest,
                    tree,
                    &mut performer,
                    row,
                );
                row = data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", row, "").unwrap_or(0);
            }
        }
    }
}

/// A creature's clip for an animation row, made from its appearance's trees (core's anb::ClipOf) and added to its graph and its
/// `Performer` if it is not there; its node and seconds, or none for a creature with no clip for the row.
#[allow(clippy::too_many_arguments)]
/// The file a row's clip is read from: the animation set asks its trees in their order, and `SetCombatTrees` (0x006A7F30) is
/// the order: with the combat trees on the weapon style's tree is moved to the front (`MoveTreeToPosition` to 0) and the
/// creature's own go after it, off it is the other way (the model tree to 0), so a row both have is the weapon style's in
/// combat and the creature's own out of it, and a row only one has is found either way. A dual wielder dies in the
/// humanoid's `sw_die_v1` (2.1 s) out of combat and in `dw_die_v1` (2.7 s) in it, as the game's death comes 2.108 s and
/// 2.717 s after its effect begins.
pub(crate) fn clip_file(
    combat_trees: bool,
    style: impl FnOnce() -> Option<String>,
    own: impl FnOnce() -> Option<String>,
) -> Option<String> {
    if combat_trees {
        style().or_else(own)
    } else {
        own().or_else(style)
    }
}

/// Which tree a row's clip comes from: the creature's own (its set's), the effect creator's lent override tree, or its sustained
/// mode's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tree {
    Own,
    Lent,
    Mode,
}

/// The file a row's clip is read from, and whether it is the effect creator's override tree's: the creator's tree is
/// searched first [inferred: the pool's order; the humanoid's own trees have no clip for the monster's grab rows, which
/// the override tree holds], then the weapon set's tree as HasAnimation asks each tree of the creature's set (0x00694E70;
/// the order between the two for a row both have is inferred, #169, as `own_cast_clip`'s).
pub(crate) fn row_file(
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
) -> Option<(String, Tree)> {
    let borrowed = performer
        .borrowed
        .as_deref()
        .and_then(|name| install.anim_clip_in_tree(name, row));
    if let Some(file) = borrowed {
        return Some((file, Tree::Lent));
    }
    let mode = performer
        .mode_tree
        .as_deref()
        .and_then(|name| install.anim_clip_in_tree(name, row));
    if let Some(file) = mode {
        return Some((file, Tree::Mode));
    }
    let combat_trees = performer.clips.combat_trees();
    clip_file(
        combat_trees,
        || tree.style.and_then(|style| install.anim_clip_in_tree(style, row)),
        || install.anim_clip(tree.appearance, tree.gender, row),
    )
    .map(|file| (file, Tree::Own))
}

pub(super) fn load_row(
    install: &daolib_sys::Index,
    graphs: &mut Assets<AnimationGraph>,
    clip_assets: &mut Assets<AnimationClip>,
    graph: &AnimationGraphHandle,
    rest: &crate::world::level::ClipRest,
    tree: &crate::world::level::ClipTree,
    performer: &mut Performer,
    row: i32,
) -> Option<(AnimationNodeIndex, f32)> {
    let Some((file, from)) = row_file(install, tree, performer, row) else {
        return performer.clips.get(&row).copied();
    };
    let have = match from {
        Tree::Lent => performer.borrowed_clips.get(&row),
        Tree::Mode => performer.mode_clips.get(&row),
        Tree::Own => performer.clips.get(&row),
    };
    if let Some(&have) = have {
        return Some(have);
    }
    let clip = crate::creature::anim::read_clip(install, &file).ok()?;
    let mut animations = graphs.get_mut(&graph.0)?;
    let mut made = crate::creature::anim::bevy_clip(&clip, &rest.0);
    crate::audio::creature_sound::add_events(install, &file, &mut made);
    let parent = performer.layers.map_or(animations.root, |l| l.parent(clip.additive));
    let node = animations.add_clip(clip_assets.add(made), 1.0, parent);
    if clip.additive {
        performer.additive.insert(node);
    }
    match from {
        Tree::Lent => _ = performer.borrowed_clips.insert(row, (node, clip.length)),
        Tree::Mode => _ = performer.mode_clips.insert(row, (node, clip.length)),
        Tree::Own => {
            performer.clips.insert_loaded(row, (node, clip.length));
            performer
                .cast_events
                .entry(row)
                .or_insert_with(|| cast_events(install, &file));
        }
    }
    Some((node, clip.length))
}

/// One step of a creature's PlayAnimation under way (paragon_core's PlayingAnimation, the exe's
/// sub-action 37): the clip it asks for played, looping, and its next step timed; or the command
/// ended with its status. A COMMAND_LOOPING end leaves the loop playing (the exe's end handler does
/// not stop it, inferred); any other end goes back to the pause. Whether it ended.
pub(super) fn step_animation(
    world: &mut World,
    install: &daolib_sys::Index,
    object: u32,
    body: &mut Body<'_>,
    now: f32,
    trace_lines: &mut ScriptTrace,
    trace: bool,
) -> bool {
    let Some(mut playing) = body.performer.animation.take() else {
        return true;
    };
    let data = InstallData::new(install, None);
    let clips = &body.performer.clips;
    let (appearance, gender) = world
        .get(object)
        .map_or((0, 1), |o| (o.appearance, o.state.get("gender").copied().unwrap_or(1)));
    let borrowed = body.performer.borrowed.as_deref();
    let mode = body.performer.mode_tree.as_deref();
    // The clip played may be a Replacement's (core's lookup, for the picture), but the step is timed by the creature's own
    // node (0x00A5F7A0 takes no Replacement): one its trees lack has the length -1 s (`MISSING_NODE_MS`), so the step is
    // untimed and the command ends at its next step, as vanilla's arcane horror's taunt 149 (talent_threaten, which its
    // trees lack) ends in 0.05 s (#213).
    let own = |a: i32| {
        borrowed.is_some_and(|tree| install.anim_clip_in_tree(tree, a).is_some())
            || mode.is_some_and(|tree| install.anim_clip_in_tree(tree, a).is_some())
            || has_own_node(
                install,
                &crate::world::level::ClipTree {
                    appearance,
                    gender,
                    style: None,
                },
                a,
            )
    };
    let length = |a: i32| match clips.get(&a) {
        Some(&(_, seconds)) if own(a) => seconds,
        _ => MISSING_NODE_MS as f32 / 1000.0,
    };
    // A blend as the play call makes it (paragon_core::Blend): the fade's time, the exit clip's a fifth of its length.
    let fade = |blend: paragon_core::Blend, row: Option<i32>| {
        let step = row.and_then(|a| clips.get(&a)).map_or(0.0, |&(_, seconds)| seconds);
        Duration::from_secs_f32(blend.seconds(step))
    };
    let set_up = playing.clone();
    let step = playing.step(&data, &length);
    // The sub-action's set-up plays the clip and then drops a creature's walk (`CCCreature::DropWalk` 0x006A2A20, called at
    // 0x007A4636 in `PlayAnimation` 0x007A4390), so a stop its command's start asked for plays no clip.
    if set_up.drops_walk(&step) {
        body.walker.drop_walk();
    }
    match step {
        AnimationStep::Run { play, seconds, blend } => {
            if let (Some(row), Some(&(node, _))) = (play, play.and_then(|a| body.performer.clips.get(&a))) {
                // A looping row loops (the tree node's flag first, 0x00695390, 0x00A5E940; the table's Type bit 0 where no
                // tree has the clip); any other is a one-shot, which holds its last pose until the step ends.
                let looping = row_loops(&data, row);
                // `CCCreature::Play` (0x006AA7E0) asks 0x006A7F30 for the combat trees with the enter rows 100 and 110 (on) and
                // the exit rows 101 and 111 (off), when the creature has the clip.
                match row {
                    100 | 110 => body.performer.stance_wanted = true,
                    101 | 111 => body.performer.stance_wanted = false,
                    _ => {}
                }
                let active = body.transitions.play_row(body.player, row, node, fade(blend, play));
                if looping {
                    active.repeat();
                }
            }
            body.performer.until = Some(now + seconds);
            body.performer.step = Some((now, seconds));
            body.performer.animation = Some(playing);
            false
        }
        AnimationStep::End { status, play, blend } => {
            world.complete(object, status);
            trace_lines.push(format!("{now:.2} s: object {object} completes its animation, {status}"));
            if trace {
                info!("{now:.2} s: object {object} completes its animation, {status}");
            }
            let looped = play.and_then(|a| body.performer.clips.get(&a)).map(|&(node, _)| node);
            match looped {
                Some(node) if status == LOOPING => {
                    _ = body.transitions.play(body.player, node, fade(blend, play)).repeat()
                }
                _ if status == LOOPING => {}
                _ => {
                    // The step's clip hands on to its TransitionTo when it is done (0x00696C50, at 3.0), to the first
                    // loop, the pause where there is none; one that loops has no end, and goes to the pause at once.
                    let pause = body.performer.pause;
                    let ends = body
                        .transitions
                        .main()
                        .and_then(|m| body.player.animation(m))
                        .is_some_and(|a| a.repeat_mode() == bevy::animation::RepeatAnimation::Never);
                    if ends {
                        let clips = &body.performer.clips;
                        body.transitions.follow(
                            play.unwrap_or(PAUSE_ROW),
                            pause,
                            |r| row_transition(&data, r),
                            |r| row_loops(&data, r),
                            |r| clips.get(&r).map(|c| c.0),
                        );
                    } else {
                        body.transitions.play(body.player, pause, BLEND).repeat();
                    }
                }
            }
            true
        }
    }
}

/// An ability's clip as the creature's own: core's lookup falls back to the creature's pause where its trees have
/// no clip for an animation (the rat's and the stone golem's have no cast), and the engine plays nothing then. A
/// clip of a cast row (`CASTS`) that is the pause itself is therefore none; any other row's is kept. So is an evade's
/// (rows 181 and 176): the wolf's and the ogre's trees have none, a target without the row never evades (HasAnimation(181),
/// 0x006AAE20 gate 2, DAOLib dev/ANIMATION.md "Evade / miss"), and its pause played as the evade cut its own swings short.
pub fn own_clip(row: i32, file: Option<String>, pause: Option<&str>) -> Option<String> {
    let own = !CASTS.contains(&row) && row != EVADE_V1 && row != EVADE_V2;
    file.filter(|f| own || Some(f.as_str()) != pause)
}

/// #277: which walks run (`run_flag`, `runs`, `long_way`: the move update 0x007A9130 and 0x00A62E00).
#[cfg(test)]
mod run_tests {
    use super::*;

    /// A row both the weapon style's tree and the creature's own have is the style's clip with the combat trees on and the
    /// creature's own off; a row only one has is found either way (the trees are reordered, not dropped).
    #[test]
    fn the_combat_trees_order_the_trees_a_row_is_asked_of() {
        let style = || Some("mh_c.dw_die_v1.ani".to_owned());
        let own = || Some("mh_c.sw_die_v1.ani".to_owned());
        assert_eq!(clip_file(true, style, own).as_deref(), Some("mh_c.dw_die_v1.ani"));
        assert_eq!(clip_file(false, style, own).as_deref(), Some("mh_c.sw_die_v1.ani"));
        assert_eq!(clip_file(true, || None, own).as_deref(), Some("mh_c.sw_die_v1.ani"));
        assert_eq!(clip_file(false, style, || None).as_deref(), Some("mh_c.dw_die_v1.ani"));
    }

    /// The cache answers for the order it is in: a row loaded for one order is not the other's, a built-in row is both's.
    #[test]
    fn a_row_loaded_for_one_order_is_not_the_others() {
        let n = AnimationNodeIndex::new;
        let mut cache = ClipCache::new(HashMap::from_iter([(1, (n(1), 2.0))]));
        assert_eq!(cache.get(&1), Some(&(n(1), 2.0)));
        cache.insert_loaded(250, (n(5), 2.1));
        assert_eq!(cache.get(&250), Some(&(n(5), 2.1)));
        cache.set_combat_trees(true);
        assert_eq!(cache.get(&250), None);
        assert_eq!(cache.get(&1), Some(&(n(1), 2.0)));
        cache.insert_loaded(250, (n(6), 2.7));
        cache.set_combat_trees(false);
        assert_eq!(cache.get(&250), Some(&(n(5), 2.1)));
        assert!(cache.iter().any(|(row, _)| *row == 250) && cache.iter().count() == 2);
    }

    fn command(kind: i32, run: bool) -> CommandData {
        let mut c = CommandData {
            kind,
            ..CommandData::default()
        };
        c.set_flag(paragon_core::FLAG_RUN, run);
        c
    }

    fn line(points: &[(f32, f32)]) -> Vec<Vec3> {
        points.iter().map(|&(x, y)| Vec3::new(x, y, 0.0)).collect()
    }

    /// The current animation (AnimBase +0x13C, which the look-at's resume reads) is the last row played: a node that is no
    /// row's (a movement cycle) leaves it.
    #[test]
    fn the_current_row_is_the_last_one_played() {
        let (pause, hit, walk) = (
            AnimationNodeIndex::new(1),
            AnimationNodeIndex::new(2),
            AnimationNodeIndex::new(3),
        );
        let mut performer = Performer::new(pause, HashMap::from_iter([(103, (hit, 1.0))]));
        assert_eq!(performer.current_row(None), None);
        assert_eq!(performer.current_row(Some(pause)), Some(1));
        assert_eq!(performer.current_row(Some(hit)), Some(103));
        assert_eq!(performer.current_row(Some(walk)), Some(103));
    }

    #[test]
    fn each_command_carries_its_flag() {
        // The approaches each start sets flag 1 on: the melee attack, the abilities, the use, the conversation.
        for kind in [ATTACK, USE_ABILITY, USE_OBJECT, START_CONVERSATION] {
            assert!(run_flag(&command(kind, false)), "{kind}");
        }
        // The moves carry the script's bRun.
        for kind in [MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS] {
            assert!(run_flag(&command(kind, true)), "{kind}");
            assert!(!run_flag(&command(kind, false)), "{kind}");
        }
        // The interaction's reposition sets none.
        assert!(!run_flag(&command(paragon_core::INTERACT, false)));
    }

    #[test]
    fn a_long_way_is_five_points_or_more_than_two_metres() {
        assert!(!long_way(&line(&[(0.0, 0.0)]), 2.0));
        // Two points: the start more than 2 m from the goal.
        assert!(long_way(&line(&[(0.0, 0.0), (2.1, 0.0)]), 2.0));
        assert!(!long_way(&line(&[(0.0, 0.0), (1.9, 0.0)]), 2.0));
        // Height does not count.
        assert!(!long_way(&[Vec3::ZERO, Vec3::new(1.9, 0.0, 5.0)], 2.0));
        // Five points, however short.
        assert!(long_way(
            &line(&[(0.0, 0.0), (0.1, 0.0), (0.2, 0.0), (0.3, 0.0), (0.4, 0.0)]),
            2.0
        ));
        // The goal near the start, the legs' squares summed past 4: 1.5^2 * 2 = 4.5.
        assert!(long_way(&line(&[(0.0, 0.0), (1.5, 0.0), (0.0, 0.1)]), 2.0));
        // Their lengths summed are 2.4 m, past 2, but their squares 1.44 + 1.44 = 2.88, under 4: not long (sic).
        assert!(!long_way(&line(&[(0.0, 0.0), (1.2, 0.0), (0.0, 0.0)]), 2.0));
    }

    #[test]
    fn a_walk_runs_on_its_flag_or_in_combat_when_long() {
        let far = line(&[(0.0, 0.0), (10.0, 0.0)]);
        let near = line(&[(0.0, 0.0), (1.0, 0.0)]);
        assert!(runs(true, false, &far));
        assert!(runs(false, true, &far));
        assert!(!runs(false, false, &far));
        assert!(!runs(true, true, &near));
    }
}

#[cfg(test)]
mod acting_places {
    use super::*;
    use paragon_core::ObjectType;

    /// A creature a cut plays keeps its own place in the script world while its drawing moves (0x007CF450: the
    /// cut sets the model's place, not the object's +0x120); one a script places is moved there all the same, and
    /// one no cut plays follows its drawing (#218).
    #[test]
    fn an_acting_creature_keeps_its_own_place() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>()
            .add_message::<crate::render::vfx::PlaceTeleport>()
            .add_systems(Update, places_to_world);
        let (acting, walking) = {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            let area = w.add(ObjectType::Area, "area", "area", w.module(), [0.0; 3]);
            let a = w.add(ObjectType::Creature, "teagan", "teagan", area, [1.0, 2.0, 3.0]);
            let b = w.add(ObjectType::Creature, "perth", "perth", area, [1.0, 2.0, 3.0]);
            (a, b)
        };
        let moved = Transform::from_xyz(9.0, 9.0, 0.0);
        let drawn = app
            .world_mut()
            .spawn((ScriptObject(acting), moved, crate::conversation::cutscene::Acting))
            .id();
        app.world_mut().spawn((ScriptObject(walking), moved));
        app.update();
        let place = |app: &App, o: u32| app.world().resource::<ScriptWorld>().0.get(o).unwrap().position;
        assert_eq!(place(&app, acting), [1.0, 2.0, 3.0]);
        assert_eq!(place(&app, walking), [9.0, 9.0, 0.0]);
        // A script's SetPosition on the acting creature: its place is the script's, and its drawing goes there.
        {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            w.get_mut(acting).unwrap().position = [5.0, 6.0, 7.0];
            w.placed.push(acting);
        }
        app.update();
        assert_eq!(place(&app, acting), [5.0, 6.0, 7.0]);
        assert_eq!(
            app.world().get::<Transform>(drawn).unwrap().translation,
            Vec3::new(5.0, 6.0, 7.0)
        );
    }
}

#[cfg(test)]
mod figure_tests {
    use super::*;
    use crate::creature::figure::fixture::{Drawn, change_shape, dangling, draw};
    use crate::scripting::commands::stance;
    use crate::world::level::Weapons;
    use paragon_core::ObjectType;

    /// A creature in the script world and drawn, with what its commands keep on its entity.
    fn creature(app: &mut App) -> (Entity, u32) {
        let id = {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
            w.add(ObjectType::Creature, "c", "c", area, [0.0; 3])
        };
        let node = AnimationNodeIndex::new(1);
        let entity = app
            .world_mut()
            .spawn((
                ScriptObject(id),
                Performer::new(node, HashMap::default()),
                crate::world::level::Walker::default(),
                AnimationPlayer::default(),
                ClipSet::new(),
                Transform::IDENTITY,
            ))
            .id();
        (entity, id)
    }

    fn set(app: &mut App, id: u32, key: &'static str, value: i32) {
        app.world_mut()
            .resource_mut::<ScriptWorld>()
            .0
            .get_mut(id)
            .unwrap()
            .state
            .insert(key, value);
    }

    fn holder_parent(app: &App, drawn: &Drawn) -> Entity {
        app.world().get::<ChildOf>(drawn.holders[0]).unwrap().parent()
    }

    /// Combat with weapons drawn, and the creature changes shape in it and back (the Fade's mouse wields nothing, 6855be8):
    /// its stance moves the holders of the figure it has, and none of an old one.
    #[test]
    fn a_stance_runs_through_shape_changes_in_combat() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>().add_systems(Update, stance);
        let (entity, id) = creature(&mut app);
        let drawn = draw(app.world_mut(), entity, true);
        app.update();
        set(&mut app, id, "weapons_unsheathed", 1);
        set(&mut app, id, "combat_state", 1);
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0]);
        // The mouse: nothing wielded; the fight goes on and ends.
        change_shape(app.world_mut(), entity, false);
        app.update();
        set(&mut app, id, "weapons_unsheathed", 0);
        set(&mut app, id, "combat_state", 0);
        app.update();
        // And a man again: sheathed, then drawn once more in a fight.
        let drawn = change_shape(app.world_mut(), entity, true);
        app.update();
        set(&mut app, id, "weapons_unsheathed", 1);
        app.update();
        assert!(
            drawn.bones.contains(&holder_parent(&app, &drawn)),
            "the new figure's holder hangs on a node of its own figure"
        );
        assert!(app.world().get::<Weapons>(drawn.figure).is_some());
        assert!(dangling(app.world_mut()).is_empty());
    }

    /// A weapon's draw clip under way (its events at 0 and 0.5 s of a 1 s clip) when the shape changes: the events that come
    /// after find the new figure's list, or none.
    #[test]
    fn a_draw_under_way_goes_on_through_a_shape_change() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>().add_systems(Update, move_weapons);
        let (entity, _) = creature(&mut app);
        let drawn = draw(app.world_mut(), entity, true);
        {
            let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
            performer.clips.insert(101, (AnimationNodeIndex::new(2), 1.0));
            performer.events.insert(101, vec![(0.0, 3), (0.5, 5)]);
            performer.drawing = Some((0.0, 101, 0));
        }
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0]);
        let drawn = change_shape(app.world_mut(), entity, true);
        app.world_mut().resource_mut::<ScriptWorld>().0.tick(1.0);
        app.update();
        assert_eq!(
            holder_parent(&app, &drawn),
            drawn.bones[1],
            "the second event sheathes the new figure's"
        );
        let drawn = change_shape(app.world_mut(), entity, false);
        app.world_mut().resource_mut::<ScriptWorld>().0.tick(2.0);
        app.update();
        assert!(dangling(app.world_mut()).is_empty());
        assert!(app.world().get::<Weapons>(drawn.figure).is_none());
    }
}

#[cfg(test)]
mod stance_tests {
    use super::stance_step;

    /// Vanilla's quick draw (anim_combat 177, a 1.1333 s clip) ended its command 0.93 s after its start (Eluvian, Lyna, the
    /// basement), its exit (101, the same clip length) 0.92 s: the clip's length less a fifth (0x007A26E0 sets flag 3).
    #[test]
    fn a_draws_step_is_its_clip_less_a_fifth() {
        assert!((stance_step(1.13333) - 0.907).abs() < 1e-4);
        assert!((stance_step(1.0) - 0.8).abs() < 1e-6);
    }
}
