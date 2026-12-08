//! `Commands::DeathblowStart`'s choice: the row of table 102 and whom it kills.

use crate::TABLE_APPEARANCE;
use crate::game::Game;
use crate::game::combat::attack::combat_anim_table::CombatAnimTable;
use crate::game::combat::attack::deathblow_sync_position;
use crate::game::effects::death;
use crate::world::World;
use crate::world::game::Data;

/// syncdeathanimations (table 102); the unsynchronized deaths (table 103).
pub const TABLE_SYNC_DEATH: i32 = 102;
/// The positional rows of table 102 a script may name (CommandDeathBlow's type 19 to 23).
const POSITIONAL_FIRST: i32 = 19;
const POSITIONAL_LAST: i32 = 23;
/// PiercingType table 6 values permitted for automatic deathblows: 1 blade (table 102's 1), 2 blunt (table 102's 0).
const PIERCING_BLADE: i32 = 1;
const PIERCING_BLUNT: i32 = 2;

/// Whether a creature is humanoid as combat has it (`IsHumanoid`, `0x00666450`): its apr_base `CombatModelTree`
/// contains "combat_humanoid" (not its ModelType, so genlocks and hurlocks are).
pub fn combat_humanoid(world: &World, tables: &dyn Data, creature: u32) -> bool {
    combat_humanoid_look(tables, world.model_state(creature).map_or(0, |o| o.appearance))
}

/// [`combat_humanoid`] of an apr_base row.
pub fn combat_humanoid_look(tables: &dyn Data, appearance: i32) -> bool {
    is_humanoid_tree(combat_model_tree(tables, appearance).as_deref())
}

fn combat_model_tree(tables: &dyn Data, appearance: i32) -> Option<String> {
    tables.m2da_string(TABLE_APPEARANCE, "CombatModelTree", appearance, "")
}

fn is_humanoid_tree(tree: Option<&str>) -> bool {
    tree.is_some_and(|tree| tree.contains("combat_humanoid"))
}

/// What [`deathblow_choice`] answers where the start handler refuses (the weapon class test): no kill, no clip.
pub const DEATHBLOW_REFUSED: i32 = -1;

/// A deathblow's start as `Commands::DeathblowStart` (0x00745E10) decides it: the row of table 102 its attacker plays
/// (0: the attacker plays animation 107 and a victim dies table 103's plain row 1; [`DEATHBLOW_REFUSED`]: nothing at
/// all), the placement, and the creature it kills.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeathblowChoice {
    pub row: i32,
    /// The large creature's spot (1 to 5), 0 for none: [`script_placement`] for a script's type, else the Position
    /// looked up with, which a row found or not keeps (0x0074606B, 0x0074618F).
    pub placement: i32,
    /// The creature the blow kills (the handler's EDI at 0x0074619E): none where there is no target creature, where it
    /// is the attacker itself, or where the automatic choice finds it already under a death effect.
    pub victim: Option<u32>,
    /// What decided it, for the log.
    pub why: String,
}

/// The row of table 102 a deathblow plays and whom it kills (the start handler `0x00745E10`, its disassembly read
/// 2026-11-06; `CombatAnimTable::PickRandomAnimation` 0x00A3A510 for the rows a key finds and `rand() % n`,
/// `sync_death_match`):
/// - **The target** is `GetCreatureById` of the command's object 0 (0x00745EE6), none where that is the attacker
///   (0x00745EDB).
/// - **A script's type** (`kind` not 0) is the row itself, with no test of the target (the jump at 0x00745F00 to
///   0x00746180).
/// - **The automatic choice** first tests the attacker's main hand (0x00745F06-0x00745F3D): a PiercingType (table 6)
///   other than 1 (blade, the table's 1) or 2 (blunt, its 0) refuses the blow. With no target the row is looked up at
///   once, everything of the target's 0 (0x00745F4E). Else, in order:
///   - the target's current command (`GetCurrentCommand` 0x0073C5F0, finished or not) static (+0xC) and not
///     ExecuteEffect (type byte +2 not 0x20): the plain death (0x00745F5B-0x00745F68 to 0x0074618F);
///   - its top effect a valid death-duration one (`SEffectsHolder::HasTopDeathEffect(0)` 0x0079F4A0): no row and no
///     kill (0x00745F79, 0x00746178);
///   - its playing animation's anim_base state 1 (`GetAnimState` 0x005CA710 of `GetPlayingAnimation` 0x006956B0): the
///     plain death (0x00745F92); `target_playing` is the host's row of it;
///   - else the row the table's random pick finds for `Partsbased` (1 with the gore option, `gore`, and a non-empty
///     `Neck_Model` in the target's apr_base row; the option's byte 0x00838210 is not identified, the game's default is
///     on), `PiercingType`, `Position`, `Appearance` (0 for a combat-humanoid target; else apr_base `ValidDeathBlows`:
///     below 0 no row, 0 or 1 itself, 2 is 1 with Position `max(FindDeathblowSyncPlacement, 1)`,
///     [`deathblow_position`](crate::game::combat::attack::deathblow_sync_position::deathblow_position)) and
///     `WeaponWield` (the attacker's weapon style, 0 at a Position).
/// - `target_look` is the host's apr_base row for a target the world has none for; `standin` the host's (piercing,
///   style) for a creature whose weapons the script world does not hold.
pub fn deathblow_choice(
    game: &mut Game<'_>,
    attacker: u32,
    target: u32,
    kind: i32,
    gore: bool,
    standin: Option<(i32, i32)>,
    target_look: Option<i32>,
    target_playing: Option<i32>,
    rand: &mut dyn FnMut() -> u32,
) -> DeathblowChoice {
    let victim = (target != attacker)
        .then_some(target)
        .filter(|&t| crate::game::combat::is_creature(game.world, t));
    let choice = |row: i32, placement: i32, victim: Option<u32>, why: String| DeathblowChoice {
        row,
        placement,
        victim,
        why,
    };
    if kind != 0 {
        return choice(kind, script_placement(kind), victim, "the script's row".into());
    }
    let data = game.tables();
    let piercing =
        match crate::game::items::equipment::main_hand_piercing(game.world, data, attacker).or(standin.map(|s| s.0)) {
            Some(PIERCING_BLUNT) => 0,
            Some(PIERCING_BLADE) => 1,
            // The class test (0x00745F29..0x00745F3D): a main hand with no item, or one whose PiercingType (0x007532A0) is
            // neither 1 nor 2, ends the handler there (0x00746456: answer 0), no kill and no clip.
            other => return choice(DEATHBLOW_REFUSED, 0, None, format!("main-hand PiercingType {other:?}")),
        };
    let style = match crate::game::items::equipment::weapon_style(game.world, attacker) {
        0 => standin.map_or(0, |(_, wield)| wield),
        style => style,
    };
    let Some((t, o)) = victim.and_then(|t| Some((t, game.world.model_state(t)?))) else {
        let (row, key) = sync_death_match(game.world, data, 0, piercing, 0, 0, style, rand);
        return choice(row, 0, None, format!("no target: {key}"));
    };
    if game
        .world
        .orders(t)
        .and_then(|q| q.current.as_ref())
        .is_some_and(|c| c.is_static && c.kind != crate::game::commands::EXECUTE_EFFECT)
    {
        return choice(0, 0, victim, "the target's current command is static".into());
    }
    if game
        .world
        .effects(t)
        .is_some_and(|e| death::has_top_death_effect(e, false))
    {
        return choice(0, 0, None, "the target is under a death effect".into());
    }
    // `GetAnimState` (0x005CA710) of the target's playing animation: a state of 1 sends the choice to the plain death
    // (0x00745F8F).
    if target_playing.is_some_and(|a| crate::animation::rows::is_lying(data, a)) {
        return choice(0, 0, victim, "the target's animation is of state 1".into());
    }
    // The target's apr_base row: the script world's, else the host's (a template with no Appearance field leaves the
    // world's at 0).
    let appearance = Some(o.appearance).filter(|a| *a != 0).or(target_look).unwrap_or(0);
    let partsbased = i32::from(
        gore && data
            .m2da_string(TABLE_APPEARANCE, "Neck_Model", appearance, "")
            .is_some_and(|n| !n.is_empty()),
    );
    let (mut position, mut look) = (0, 0);
    let tree = combat_model_tree(data, appearance);
    if !is_humanoid_tree(tree.as_deref()) {
        match data
            .m2da_int(TABLE_APPEARANCE, "ValidDeathBlows", appearance, "")
            .unwrap_or(-1)
        {
            v if v < 0 => {
                return choice(
                    0,
                    0,
                    victim,
                    format!("ValidDeathBlows {v} (appearance {appearance}, combat tree {tree:?})"),
                );
            }
            2 => {
                look = 1;
                // At least the first spot: `max(FindDeathblowSyncPlacement, 1)` (0x00746069-0x00746071).
                position =
                    deathblow_sync_position::deathblow_position_of(game.world, data, attacker, t, appearance).max(1);
            }
            v => look = v,
        }
    }
    let wield = if position == 0 { style } else { 0 };
    let (row, key) = sync_death_match(game.world, data, partsbased, piercing, position, look, wield, rand);
    choice(row, position, victim, key)
}

/// Table 102's row for a deathblow's five columns (`PickRandomAnimation` 0x00A3A510, the lists as `DeathblowStart`
/// fills them, 0x007460DB..0x0074613F: PiercingType; Position, Appearance and WeaponWield; Partsbased; 0 for none), and
/// the key for the log. The table is the command handler's, filed once
/// ([`crate::game::combat::attack::combat_anim_table::DeathblowAnimTable`]).
fn sync_death_match(
    world: &mut World,
    data: &dyn Data,
    partsbased: i32,
    piercing: i32,
    position: i32,
    look: i32,
    wield: i32,
    rand: &mut dyn FnMut() -> u32,
) -> (i32, String) {
    let table = world.deathblow_anims_mut().table(data, TABLE_SYNC_DEATH);
    let first = [piercing as u32];
    let second = [position as u32, look as u32, wield as u32];
    let third = [partsbased as u32];
    let key = table.pack_key_from_lists([&first, &second, &third]) as i32;
    let rows = table.rows(key);
    let n = rows.len();
    let row = CombatAnimTable::pick_from_rows(rows, rand);
    let key = format!(
        "Partsbased {partsbased} PiercingType {piercing} Position {position} Appearance {look} WeaponWield {wield}: {n} rows"
    );
    (row, key)
}

/// The placement a script's deathblow type gives (0x00746180: the positional rows 19 to 23 are the large creature's
/// spots 1 to 5, whatever the target; any other type 0).
pub fn script_placement(kind: i32) -> i32 {
    if (POSITIONAL_FIRST..=POSITIONAL_LAST).contains(&kind) {
        kind - (POSITIONAL_FIRST - 1)
    } else {
        0
    }
}
