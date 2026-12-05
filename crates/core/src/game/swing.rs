//! A swing's and a shot's timed state as plain data (the attack command, DAOLib dev/COMBAT.md, "The attack command"): the
//! blows of a swing at the clip's events, the steps of a ranged shot, the arrow's flight state, the aim's cone and the rules
//! that plan them from clip lengths and events. The command's carrier ([`carry_out`]) runs them over its host, the app,
//! which reads the creature's clips, plays them and draws the arrows.

use crate::game::carrier::Blend;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;

pub mod carry_out;

/// anim_base's `Aim` and `Fire`, the steps 37 of a ranged shot (`0x007A4DD0`, DAOLib src/dao/Animation.cpp).
pub const AIM: i32 = 249;
pub const FIRE: i32 = 243;
/// anim_base's `Withdraw`, Fire's `TransitionTo` (Fire 243 -> 248 -> 1, the pause, which loops): the Fire step runs on into it
/// (`AnimationStepLength`, 0x006957A0: the clip plus what it runs on into, up to the first loop; DAOLib dev/ANIMATION.md and
/// src/dao/Animation.cpp). Bow: Fire 0.433 s + Withdraw 0.333 s = the 766 ms seen in play.
pub const WITHDRAW: i32 = 248;
/// anim_base's `Aim Loop`, Aim's TransitionTo (a loop): what a shot holds through SetAimLoopDuration's wait. Seen in play
/// (Eluvian's animation.played, a bandit archer at 8 m): Aim 249 at 1.044 for 1.50 s, Aim Loop 242 for 0.30 s, Fire 243 for
/// 0.43 s, Withdraw 248 for 0.33 s, Pause; the arrow's attack_impact about 0.1 s after Fire begins.
pub const AIM_LOOP: i32 = 242;

/// A swing's length when neither the scripts (SetAttackDuration) nor a clip gives one.
pub const SWING_SECONDS: f32 = 1.5;
/// Stand-in, for a clip with no readable event 1: the impact at this fraction of the swing.
pub const IMPACT_AT: f32 = 0.5;
/// `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`.
pub const NO_SPACE: i32 = -5;

/// The launch height where the shooter has no Prop01 node posed (`Posed::prop01` is the arrow's launch, 0x007E80E0): its
/// height measured from vanilla's sweep watch (DAOLib #229, hurlock archers: the first rays at z 0.92 to 0.95).
pub const ARROW_LAUNCH_HEIGHT: f32 = 0.95;

/// The aim's widest angle between the shooter's facing and its target, in degrees (0x00B2117C).
const AIM_CONE: f32 = 67.5;

/// anim_combat's Attack v1 and Miss v1: the swings an attack plays, for a hit and a miss.
pub const ATTACK_SWING: i32 = 107;

/// The combat animation table (`CombatAnimTable`, 0x00A3B240 `Load`; the swings' is table 104, `nosynccombatanims`): which
/// animation rows an attack may play, by the hands that landed and its result. Each table row gives a WeaponWield, an
/// AttackerResult and the AttackerAnimation (anim_combat's row) it plays.
///
/// The sub-action handler's `Initialize` (0x007AB8D0) hands `Load` (the call at 0x007ABC79) its column lists: the first
/// list holds WeaponWield (0x1DE44006, built at 0x007ABC14), the second AttackerResult (0xE4D64BCE, built at 0x007ABBB7), the
/// third is empty (TargetResult is never read). The swing (`CSSubActionHandler::Swing` 0x007A87C0) fills the vectors it gives
/// `PickAnimation` the same way round: the hands' mask first (from `GetSwingResults` 0x006A40D0), the result second, the third
/// empty (0x007A89CB to 0x007A8A0A). So the key's first field is the hands and its second the result, and the parameter names
/// "result" and "wield" Ghidra gives `PickAnimation` and `Load` are the other way about.
///
/// The exe packs a key as `PackKey` 0x00A3A340 / `UnpackKey` 0x00A3A2E0 (fields as wide as `ComputeColumnWidths` 0x00A3AE10 and
/// `GetColumnBitWidth` 0x00A3A260 find for each column's largest value, `SplitKey` 0x00A3AD20 taking a field back to its
/// columns) and reads a row's columns by `ReadRowColumns` 0x00A3AEF0; each field has one column, so a row's value is compared
/// with the key's directly, which is the same test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatAnimTable {
    rows: Vec<AnimRow>,
    /// The WeaponWield and AttackerResult fields' widths in bits (`ComputeColumnWidths` 0x00A3AE10, called by `Load` before
    /// any row is filed: [`column_bit_width`] of [`column_bits`]).
    wield_width: u32,
    result_width: u32,
    /// The AttackerAnimation of the table's row [`NO_LIST_ANSWER`], 0 where it has none: what a key with no rows plays
    /// ([`CombatAnimTable::no_rows_animation`]).
    pub(crate) no_rows_animation: i32,
}

/// A combat animation table column's width in bits (`GetColumnBitWidth` 0x00A3A260) from its values ORed together
/// ([`column_bits`]): `(int)(log((double)(int)bits) / log(2.0)) + 1`, the place of the highest bit set. With no bit set
/// the logarithm is minus infinity, and with the top one set (a negative int) it is not a number: either way the cast
/// gives the least int, and the width, that plus 1, is used only as a count of x86 shifts (`PackKey` 0x00A3A340,
/// `UnpackKey` 0x00A3A2E0, `SplitKey`, the masks `(1 << width) - 1`), which take its low five bits: 1. So 1 here.
pub fn column_bit_width(bits: u32) -> u32 {
    if bits as i32 <= 0 {
        return 1;
    }
    bits.ilog2() + 1
}

/// A column's values ORed as `GetColumnBitWidth` (0x00A3A260) gathers them: for each number from 0 up to the table's row
/// count (the row 0 too, which `Load` files under no key), the cell of the row with that ID where the table's getter reads
/// it (`GetIntByRowId`, the `OR` only on its true answer), whatever the row's other columns do.
pub fn column_bits(data: &dyn Data, table: i32, column: &str) -> u32 {
    let count = data.m2da_rows(table, "").unwrap_or(0);
    (0..count)
        .filter_map(|row| data.m2da_int(table, column, row, ""))
        .fold(0, |bits, value| bits | value as u32)
}

impl Default for CombatAnimTable {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

/// A row of the table 104: its columns as the table loader reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimRow {
    /// WeaponWield: the hands the row is for (1 main, 2 off, 0 none).
    pub wield: u32,
    /// AttackerResult: 1 a hit, 3 a miss, 9 a backstab, 4 a deathblow.
    pub result: u32,
    pub animation: i32,
}

/// What `CombatAnimTable::PickNonRepeating` (0x00A3AFE0) answers for a key with no rows, no list or an empty one: the exe's
/// own 0 (`XOR EAX, EAX` at 0x00A3B0C6), not a value read from the table. The swing takes it as a row of the table, as it
/// does every answer (0x007A8A47).
pub const NO_LIST_ANSWER: i32 = 0;

/// The table `CombatAnimTable::Load` is given for the swings (`CSSubActionHandler::Initialize`: `push 0x68`).
pub const SWING_TABLE: i32 = 104;

impl CombatAnimTable {
    /// The table as `Load` reads it: the row numbers from 1 up to the table's row count (the first, 0, is "Invalid"), each a
    /// row ID, a row used only if its key columns read (`read_row_columns`), the animation being the AttackerAnimation of
    /// the row (read at the pick, 0x007A8A47).
    pub fn load(data: &dyn Data) -> Self {
        let count = data.m2da_rows(SWING_TABLE, "").unwrap_or(0);
        let rows = (1..count)
            .filter_map(|row| {
                let [wield, result] = Self::read_row_columns(data, row, ["WeaponWield", "AttackerResult"])?;
                Some(AnimRow {
                    wield,
                    result,
                    animation: data.m2da_int(SWING_TABLE, "AttackerAnimation", row, "").unwrap_or(0),
                })
            })
            .collect();
        Self {
            rows,
            wield_width: column_bit_width(column_bits(data, SWING_TABLE, "WeaponWield")),
            result_width: column_bit_width(column_bits(data, SWING_TABLE, "AttackerResult")),
            no_rows_animation: data
                .m2da_int(SWING_TABLE, "AttackerAnimation", NO_LIST_ANSWER, "")
                .unwrap_or(0),
        }
    }

    /// `CombatAnimTable::ReadRowColumns` (0x00A3AEF0): the values of a field's columns in the table's row `row`, read by the
    /// table's getter (its slot 10, `CALL EDX` at 0x00A3AF5D, the one `GetHashedM2DAInt` 0x00654700 calls: `GetIntByRowId`
    /// 0x004ED0A0, which finds the row by `FindRowAndColumn` 0x004ECE30), which takes the row's ID: `Load` (0x00A3B240) hands
    /// it its row counter, so the table's row ID, not its position. Every column is read, and the row reads only if all of
    /// them do (`AND` at 0x00A3AF5F; no columns, so the third field's, read); a value is the getter's int kept as the key's
    /// unsigned bits (0x00A3AF8D), a negative one too.
    ///
    /// Left: the exe clears the value's slot before each call of the getter (0x00A3AF25) and appends the slot whatever the
    /// getter answers, so a column whose getter answers false adds a 0 while the function answers false; `Load` drops the
    /// row on that answer (0x00A3B3B7) before any value is used, so here there are no values at all.
    pub fn read_row_columns<const N: usize>(data: &dyn Data, row: i32, columns: [&str; N]) -> Option<[u32; N]> {
        Self::read_table_row_columns(data, SWING_TABLE, row, columns)
    }

    /// [`Self::read_row_columns`] of any `table` `Load` (0x00A3B240) is handed: the swings' (104) or the deathblows' (102,
    /// `CSCommandHandler::Initialize` 0x00747480).
    pub fn read_table_row_columns<const N: usize>(
        data: &dyn Data,
        table: i32,
        row: i32,
        columns: [&str; N],
    ) -> Option<[u32; N]> {
        let values = columns.map(|name| data.m2da_int(table, name, row, ""));
        values
            .iter()
            .all(Option::is_some)
            .then(|| values.map(|v| v.unwrap_or(0) as u32))
    }

    /// The table of these rows and no others (its widths from these rows' values alone), its row [`NO_LIST_ANSWER`] without
    /// an animation.
    pub fn new(rows: Vec<AnimRow>) -> Self {
        let bits = |column: fn(&AnimRow) -> u32| rows.iter().fold(0, |bits, r| bits | column(r));
        Self {
            wield_width: column_bit_width(bits(|r| r.wield)),
            result_width: column_bit_width(bits(|r| r.result)),
            rows,
            no_rows_animation: 0,
        }
    }

    /// The animation a key with no rows plays: `PickNonRepeating` answers the table's row [`NO_LIST_ANSWER`] (0x00A3B0C6), and the
    /// swing reads that row's AttackerAnimation as it does any picked row's, 0 where the row has none (`CSSubActionHandler::Swing`
    /// 0x007A87C0, the read at 0x007A8A47).
    pub fn no_rows_animation(&self) -> i32 {
        self.no_rows_animation
    }

    /// `CombatAnimTable::PackKey` (0x00A3A340): the key of `hands` and `result`, the hands above the result's field and the
    /// result above the third's (`hands << (w_result + w_third) | result << w_third | third`). The fields are not masked
    /// (`OR` at 0x00A3A357 and 0x00A3A359), so a value too wide for its field runs into the field above, and the shifts are
    /// x86's, by their count's low five bits (`SHL` at 0x00A3A351 and 0x00A3A355). The third field (TargetResult) is given no
    /// column (`CSSubActionHandler::Initialize` 0x007AB8D0), so it is 0 bits wide (`ComputeColumnWidths` 0x00A3AE10 sums
    /// nothing) and holds 0.
    pub fn pack_key(&self, hands: u32, result: u32) -> u32 {
        hands.wrapping_shl(self.result_width) | result
    }

    /// The animations an attack may play when the `hands` that landed (`swing_hand_mask`: 1 the main hand, 2 the off hand, 3
    /// both, and for every creature that does not dual wield) and its `result` (1 a hit, a critical folded into it, 3 a miss),
    /// in the order the table's key lists hold them (`Load` files every row under each key it fits, the keys in the packed
    /// order 0x00A3A340, the rows of a key in the table's order), as `PickAnimation` (0x00A3B0D0) looks them up. A row fits a key
    /// when
    /// - its hands are all among the key's (0x00A3B5F4: `row & key == row`), so a key of both hands takes the rows of either,
    /// - its result is the key's, exactly (0x00A3B5FB).
    ///
    /// The key is packed as [`Self::pack_key`] does, unmasked, and read back field by field (`UnpackKey` 0x00A3A2E0): a key
    /// past every field's width (hands too wide) is none `Load` filed and finds nothing, and a result too wide for its field
    /// spills into the hands' bits, so it is looked up as the hands and result its key reads back as.
    pub fn animations_for(&self, hands: u32, result: u32) -> Vec<i32> {
        let (hands_width, result_width) = (self.wield_width, self.result_width);
        let key = self.pack_key(hands, result);
        if key.checked_shr(hands_width + result_width).unwrap_or(0) != 0 {
            return Vec::new();
        }
        let hands = key.checked_shr(result_width).unwrap_or(0);
        let result = key & 1u32.checked_shl(result_width).map_or(u32::MAX, |b| b - 1);
        let mut found: Vec<&AnimRow> = self
            .rows
            .iter()
            .filter(|r| r.wield & hands == r.wield && r.result == result)
            .collect();
        found.sort_by_key(|r| (r.wield, r.result));
        found.iter().map(|r| r.animation).collect()
    }

    /// The animations of the rows a swing can play (a merged result of 1, 3 or 9, `crate::game::combat::attack::swing::merge_attack_results`: a hit, a
    /// miss, a backstab), in the table's order: the clips a creature is given for its swings. A deathblow's row (4) is never
    /// a swing's: GetSwingResults fails on it.
    pub fn swing_animations(&self) -> Vec<i32> {
        let mut out = Vec::new();
        // `CCCreature::GetSwingResults` 0x006A40D0: the results it hands the pick, 1, 3 and 9 (0x006A4137-0x006A416C).
        for r in self.rows.iter().filter(|r| matches!(r.result, 1 | 3 | 9)) {
            if !out.contains(&r.animation) {
                out.push(r.animation);
            }
        }
        out
    }
}

/// What every step of an attack reads of its command, as `Commands::AttackStart` (0x00742FD0) set it on each sub-action's
/// data: the target (object 0 of each), the approach chosen once (0x00743057: the ranged one's range, sub-action 15's float
/// 0, none for the melee one, sub-action 4; `AttackPrepare` 0x007A6150 reads the same choice from sub-action 50's int 1, so
/// a weapon changed while the command runs changes neither) and the approach's spaces, taken with it (the ranged one's
/// float 1, both personal spaces: `CCObject::PersonalSpaces` 0x00695320 at 0x007430B7; the melee one's float 3, the
/// attacker's own: `PersonalSpace`, slot 0x9C, at 0x007431AB), which the ring's spot is asked at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackOrder {
    pub target: u32,
    pub ranged: Option<f32>,
    pub spaces: f32,
}

/// `Commands::AttackStart` (0x00742FD0) of `attacker`'s attack at `target`: none for an attacker that is no creature
/// (0x00743006) or a target id naming no object (0x0074302C), where it adds no sub-action and the command ends with success
/// at its next step; else the attack's order, its approach decided now ([`AttackOrder::ranged`]: `HasRangedWeapon`
/// 0x006A2AD0 at 0x0074304B, the range at 0x0074305D) and its spaces with it ([`AttackOrder::spaces`]). The sub-actions'
/// data is a fresh `CDataArrays` each (0x007430D6, 0x00743162) or the command's copied (0x00743209), allocations that
/// fail only out of memory.
pub fn attack_start(f: &crate::scripting::commands::Functions<'_>, attacker: u32, target: u32) -> Option<AttackOrder> {
    if f.game.world.get(attacker)?.kind != crate::world::state::object::ObjectType::Creature {
        return None;
    }
    f.game.world.get(target)?;
    let ranged = crate::game::items::equipment::ranged_attack_range(f.game.world, f.game.tables(), attacker);
    let spaces = match ranged {
        Some(_) => crate::game::combat::attack::reach::ranged_spaces(f.game.world, f.game.tables(), attacker, target),
        None => crate::game::combat::attack::reach::per_space(f.game.world, f.game.tables(), attacker),
    };
    Some(AttackOrder { target, ranged, spaces })
}

/// The swing played: the scripts' results, when it ends, and a shot's steps and arrow.
#[derive(Clone, Debug)]
pub struct SwingState {
    pub swing: crate::game::combat::attack::attack_record::Swing,
    /// The melee swing, sub-action 1 (`CSSubActionHandler::Swing` 0x007A87C0), whose every run tests its attacker first
    /// (`crate::game::combat::attack::swing::swing_run_failure`); not the side turn attack's clip (sub-action 37) nor a shot's steps.
    pub is_swing: bool,
    /// A melee swing (the evade's gate: not a shot).
    pub melee: bool,
    pub until: f32,
    /// The clips that follow the first, in order: when each begins, its animation row (found in the figure's clips when it
    /// plays), whether it loops and its fade in (a shot's Aim Loop, Fire and Withdraw).
    pub steps: Vec<(f32, i32, bool, Blend)>,
    /// A shot's aim wait, sub-action 6, from when until when; none for a swing.
    pub aim_wait: Option<(f32, f32)>,
    /// A shot's arrow until it is loosed: none for a swing, a weapon whose ammunition makes no projectile, or once loosed.
    pub shot: Option<Shot>,
    /// The creature's seconds out of the scene (`paragon_core::game::party::away`) the events have been put back for.
    pub away: f64,
}

impl SwingState {
    /// Puts a shot's clips' events back by the seconds the creature has been out of the scene since last asked: its
    /// animation was not running, so its steps and its arrow's load and launch fall that much later. The command's end,
    /// its sub-action's wait, is not the animation's. A melee swing's blows need none of this: they are its clip's events.
    pub fn wait_for_scene(&mut self, away: f64) {
        let lost = (away - self.away) as f32;
        self.away = away;
        if lost <= 0.0 {
            return;
        }
        for step in &mut self.steps {
            step.0 += lost;
        }
        if let Some(shot) = self.shot.as_mut() {
            shot.launch_at += lost;
            if let Some(load) = shot.load_at.as_mut() {
                *load += lost;
            }
        }
    }
}

/// A shot's arrow as its clips make and loose it: its prj_base row, when its "Projectile Load" and "Projectile Fire" events
/// come, how long its flight is heard to take (the launch's sound), and the projectile once its load made it.
#[derive(Clone, Debug)]
pub struct Shot {
    pub row: i32,
    pub load_at: Option<f32>,
    pub launch_at: f32,
    pub seconds: f32,
    /// The arrow made at the load ([`load_attack_projectile`](crate::game::effects::projectiles::load_attack_projectile)), its own object from
    /// then on.
    pub projectile: Option<u32>,
}

/// Where a creature holds its arrow when its `Prop01` is not posed (the arrow's place until its hold node is drawn, and its
/// launch's): [`ARROW_LAUNCH_HEIGHT`] above where it stands.
pub fn launch_place(o: &crate::world::state::object::place::Place) -> Vec3 {
    o.position + Vec3::Z * ARROW_LAUNCH_HEIGHT
}

/// Whether what lies `to` from a creature is past the aim's cone (`CSSubActionHandler::AimWait` 0x007A2410): the way to
/// it made unit by `Vector3::Normalized` (0x00451A30, so no way is (1, 0, 0)), its angle with the creature's orientation
/// vector (+0x130, as it stands: three components, not a facing angle) by `Vector3::AngleBetweenUnitDegrees`
/// (0x004D4BF0), past it over [`AIM_CONE`] (`67.5 < angle`).
pub fn past_aim_cone(orientation: Vec3, to: Vec3) -> bool {
    orientation.angle_between_unit_degrees(to.normalized()) > AIM_CONE
}

/// One run of the aim's wait, sub-action 6 (`CSSubActionHandler::AimWait` 0x007A2410; DAOLib dev/ABILITIES.md, "The aim"):
/// the status it fails with, none while it goes on. A dead target -7; no line of sight or past the cone -1. A target
/// that has gone does not fail: the aim goes on at `point`, the sub-action's vector 0 (`CDataArrays::GetVector`
/// answers the zero vector where there is none, and `QueueAimFireIfSeen` 0x007A4DD0 stores the zero vector it is given by
/// `ShotPending` 0x007A6490, a shooter's attack), so with none the point is the origin and is tested like any other.
/// The line of sight is `sees`, asked only of a target that exists; of a point (`Combat::LineOfSightToPoint` 0x0067C700, called
/// at 0x007A252D with ignore id -1) it is `sees_point` over [`point_sight_ray`](crate::game::combat::attack::line_of_sight::point_sight_ray), and a shooter in no area fails it (0x0067C713),
/// before the cone (0x007A2537), which is measured from `orientation`, the shooter's orientation vector (+0x130).
pub fn aim_wait_failure(
    world: &World,
    shooter: u32,
    target: u32,
    point: Option<Vec3>,
    orientation: Vec3,
    sees: impl FnOnce() -> bool,
    sees_point: impl FnOnce(crate::game::combat::attack::line_of_sight::SightRay) -> bool,
) -> Option<i32> {
    let here = world.place(shooter)?.position;
    let there = match world.place(target) {
        Some(t) => {
            if world.creature_dead(target) {
                return Some(crate::game::combat::attack::TARGET_DESTROYED);
            }
            if !sees() {
                return Some(crate::game::combat::attack::FAILED);
            }
            t.position
        }
        None => {
            let point = point.unwrap_or(Vec3::ZERO);
            match crate::game::combat::attack::line_of_sight::point_sight_ray(world, shooter, point) {
                Some(ray) if sees_point(ray) => point,
                _ => return Some(crate::game::combat::attack::FAILED),
            }
        }
    };
    past_aim_cone(orientation, there - here).then_some(crate::game::combat::attack::FAILED)
}

/// The clips a ranged shot has to play, by their lengths in seconds (none: the creature has no such clip).
pub struct ShotClips {
    pub aim: Option<f32>,
    pub aim_loop: bool,
    pub fire: Option<f32>,
    pub withdraw: Option<f32>,
}

/// The shot's animation events, seconds into each clip: Aim's and Fire's ProjectileLoad (9) and Fire's ProjectileFire (10).
pub struct ShotEvents {
    pub aim_load: Option<f32>,
    pub fire_load: Option<f32>,
    pub fire_launch: Option<f32>,
}

/// A ranged shot's timeline (the attack's sub-action 2 then the steps `0x007A4DD0` queues, DAOLib src/dao/Animation.cpp).
#[derive(Debug)]
pub struct ShotPlan {
    pub aim_seconds: f32,
    pub aim_speed: f32,
    pub wait: f32,
    pub fire_at: f32,
    pub fire_seconds: f32,
    /// Seconds into Fire when the projectile leaves.
    pub launched: f32,
    pub load_at: Option<f32>,
    /// What follows the aim: when each begins, its row, whether it loops and its fade in.
    pub steps: Vec<(f32, i32, bool, Blend)>,
}

/// The Aim step's seconds and speed, for the Aim clip's length (`CCCreature::AnimationLength` 0x00694E50, 0 for a creature
/// with none) and the scripts' attack time in whole milliseconds (`SetAttackDuration`, the combat data's +0x64; not above 0:
/// not set), the
/// same for a shot and an aimed ability (`CSSubActionHandler::QueueAimFireIfSeen` 0x007A4DD0, from both `ShotPending`
/// 0x007A6490 and `UseAbilityPending` 0x007A83F0). The step's float 3 is the clip's length over the attack time (`FIDIV` at
/// 0x007A4E95), set only for a time above 0 (`JLE` at 0x007A4E7C), with no lower bound. `PlayAnimation` (0x007A4390) applies
/// float 3 only above 0 (`FCOMP` with 0 at 0x007A4485, `JNZ` at 0x007A4490): the step's length over it (`FIDIV` at
/// 0x007A44A3), the attack time. Else the step is the clip's own length at speed 1, so a creature with no Aim clip spends
/// no time on it, whatever time the scripts set.
pub fn aim_step(aim_length: f32, attack_duration_ms: i32) -> (f32, f32) {
    let d = crate::ai::movement::ms_seconds(attack_duration_ms);
    match (attack_duration_ms > 0).then(|| aim_length / d) {
        Some(s) if s > 0.0 => (d, s),
        _ => (aim_length, 1.0),
    }
}

/// A ranged attacker's shot once in range and the scripts have answered: `Aim` (249) for the scripts' attack time where they
/// set one (SetAttackDuration, for a humanoid) and the creature has the clip, else at its own length; the aim wait,
/// SetAimLoopDuration's whole milliseconds (`aim_loop_ms`, none at 0 or less: the wait's `RemainingMs` below 1 ends it,
/// `AimWait` 0x007A2410); then `Fire` (243) at its own length. A creature with no clip for a step
/// spends no time on it, the Aim too whatever the attack time.
/// The arrow is made at the shot's ProjectileLoad event (9), Aim's (played at its speed) or else Fire's, held at Prop01 until
/// Fire's ProjectileFire event (10; half of Fire where its clip names none), and lands its blow when it arrives
/// (0x007E6F70, 0x007E90B0; DAOLib dev/COMBAT.md, "An arrow's flight"). What follows the aim: its loop through the wait, Fire, and Fire's Withdraw, the loop and the Withdraw each
/// a clip's TransitionTo (the animation set's, at 3.0: [`Blend::Transition`]), Fire the step's own play
/// ([`Blend::Usual`]).
pub fn plan_shot(
    now: f32,
    attack_duration_ms: i32,
    aim_loop_ms: i32,
    clips: &ShotClips,
    events: &ShotEvents,
) -> ShotPlan {
    // The Aim clip's length, 0 for a creature with none (`CCCreature::AnimationLength` and `AnimationStepLength` of
    // a row with no clip: `AnimBase::GetNodeLengthById` 0x00A5F7A0).
    let (aim_seconds, aim_speed) = aim_step(clips.aim.unwrap_or(0.0), attack_duration_ms);
    let wait = crate::ai::movement::ms_seconds(aim_loop_ms.max(0));
    let fire_at = now + aim_seconds + wait;
    // The Fire step is the clip and its Withdraw (StepLength); the shot ends with it. The projectile leaves at Fire's own
    // ProjectileFire event.
    let fire_clip = clips.fire.unwrap_or(0.0);
    let withdraw = if clips.fire.is_some() {
        clips.withdraw.unwrap_or(0.0)
    } else {
        0.0
    };
    let launched = events.fire_launch.unwrap_or(fire_clip * IMPACT_AT);
    // The arrow is made at the shot's ProjectileLoad event (9), Aim's (played at its speed) or else Fire's, and held
    // at Prop01 until ProjectileFire (0x007E6F70; DAOLib dev/COMBAT.md, "An arrow's flight").
    let load_at = match (events.aim_load, events.fire_load) {
        (Some(t), _) if clips.aim.is_some() => Some(now + t / aim_speed),
        (_, Some(t)) => Some(fire_at + t),
        _ => None,
    };
    // What follows the aim: its loop through the wait, Fire, and Fire's Withdraw, the loop and the Withdraw each a
    // clip's TransitionTo (the animation set's, at 3.0), Fire the step's own play.
    let mut steps = Vec::new();
    if wait > 0.0 && clips.aim.is_some() && clips.aim_loop {
        steps.push((now + aim_seconds, AIM_LOOP, true, Blend::Transition));
    }
    if let Some(length) = clips.fire {
        steps.push((fire_at, FIRE, false, Blend::Usual));
        if clips.withdraw.is_some() {
            steps.push((fire_at + length, WITHDRAW, false, Blend::Transition));
        }
    }
    ShotPlan {
        aim_seconds,
        aim_speed,
        wait,
        fire_at,
        fire_seconds: fire_clip + withdraw,
        launched,
        load_at,
        steps,
    }
}

#[cfg(test)]
mod tests {
    /// While the swings' table is loaded, the table shall size each key field by every row numbered from 0 up to its row
    /// count that has that field's column, the row 0 and a row with no value in its other column included, so a result
    /// that fits the field so sized is looked up as itself and one too wide for it runs into the hands' bits.
    /// [`GetColumnBitWidth` 0x00A3A260, called through `ComputeColumnWidths` 0x00A3AE10 by `Load` 0x00A3B240 before its row
    /// loop from 1; `PackKey` 0x00A3A340]
    #[test]
    fn a_key_fields_width_counts_row_0_and_rows_that_read_only_that_column() {
        let filed = || {
            crate::test_support::TableRows::default()
                .int(SWING_TABLE, "WeaponWield", 1, 1)
                .int(SWING_TABLE, "AttackerResult", 1, 1)
                .int(SWING_TABLE, "AttackerAnimation", 1, 107)
        };
        // A result of 3 against a field one bit wide spills into the hands and is looked up as hands 1, result 1.
        let plain = filed().ids(SWING_TABLE, &[0, 1]);
        let row_0 = filed()
            .int(SWING_TABLE, "AttackerResult", 0, 8)
            .ids(SWING_TABLE, &[0, 1]);
        let half_read = filed()
            .int(SWING_TABLE, "AttackerResult", 2, 4)
            .ids(SWING_TABLE, &[0, 1, 2]);
        for (case, data, found_by_3) in [
            ("the filed rows alone", plain, vec![107]),
            ("row 0's result of 8", row_0, vec![]),
            ("a row with a result of 4 and no hands", half_read, vec![]),
        ] {
            let table = CombatAnimTable::load(&data);
            assert_eq!(table.animations_for(1, 1), vec![107], "{case}");
            assert_eq!(table.animations_for(1, 3), found_by_3, "{case}");
        }
    }

    /// Table 104 as the install has it (nosynccombatanims): hit and miss rows, a backstab, a deathblow.
    fn table_104() -> CombatAnimTable {
        let row = |result, wield, animation| AnimRow {
            wield,
            result,
            animation,
        };
        CombatAnimTable::new(vec![
            row(1, 1, 107),
            row(1, 1, 106),
            row(1, 1, 138),
            row(1, 2, 139),
            row(1, 2, 140),
            row(1, 2, 102),
            row(3, 1, 105),
            row(3, 1, 182),
            row(3, 2, 191),
            row(3, 2, 192),
            row(9, 0, 2006),
            row(4, 0, 0),
        ])
    }

    /// A swing plays only rows of its result and of the hands that landed: a creature with one weapon (the hands asked for are
    /// 3, `swing_hand_mask`) is given the table's rows of both hands for a hit, in table order, and for a miss the miss rows; a
    /// dual wielder with one hand landing only that hand's rows; a backstab its own row (0x00A3B240 `Load`, 0x007A87C0 `Swing`).
    #[test]
    fn a_swing_is_given_the_rows_made_for_its_result_and_the_hands_that_landed() {
        let t = table_104();
        assert_eq!(
            t.animations_for(3, 1),
            [107, 106, 138, 139, 140, 102],
            "a single-weapon hit"
        );
        assert_eq!(
            t.animations_for(3, 3),
            [105, 182, 191, 192],
            "a single-weapon miss has no hit row among its rows"
        );
        assert_eq!(t.animations_for(1, 1), [107, 106, 138], "only the main hand landed");
        assert_eq!(t.animations_for(2, 1), [139, 140, 102], "only the off hand landed");
        assert_eq!(t.animations_for(0, 9), [2006], "a backstab");
        assert!(
            t.animations_for(3, 16).is_empty(),
            "a result too wide for its field reads back as result 0, which no row has"
        );
        // A backstab's row is among a creature's swings; a deathblow's never is.
        assert_eq!(
            t.swing_animations(),
            [107, 106, 138, 139, 140, 102, 105, 182, 191, 192, 2006]
        );
    }

    use super::*;

    fn row(wield: u32, result: u32, animation: i32) -> AnimRow {
        AnimRow {
            wield,
            result,
            animation,
        }
    }

    /// `UnpackKey` (0x00A3A2E0) reads back from a row's packed key the very fields `PackKey` (0x00A3A340) packed into it, so
    /// every row is found under the hands and result it was loaded with.
    #[test]
    fn a_row_is_found_under_the_hands_and_result_it_was_loaded_with() {
        let t = CombatAnimTable::new(vec![
            row(1, 1, 10),
            row(2, 3, 11),
            row(3, 9, 12),
            row(0, 4, 13),
            row(2, 9, 14),
        ]);
        assert_eq!(t.animations_for(1, 1), [10]);
        assert_eq!(t.animations_for(2, 3), [11]);
        assert_eq!(t.animations_for(3, 9), [14, 12]);
        assert_eq!(t.animations_for(0, 4), [13]);
    }

    /// `Load` (0x00A3B5F4) tests the hands read back by `UnpackKey` as a subset of the key's: one hand's row is found under
    /// both hands, both hands' row not under one, a row of no hands under any key.
    #[test]
    fn a_rows_hands_are_found_under_any_key_that_holds_them_all() {
        let t = CombatAnimTable::new(vec![row(1, 1, 10), row(3, 1, 11), row(0, 1, 12), row(2, 1, 13)]);
        assert_eq!(t.animations_for(3, 1), [12, 10, 13, 11]);
        assert_eq!(t.animations_for(1, 1), [12, 10]);
        assert_eq!(t.animations_for(2, 1), [12, 13]);
        assert_eq!(t.animations_for(0, 1), [12]);
    }

    /// `Load` (0x00A3B5FB) compares the result read back by `UnpackKey` exactly: a hit's row is not found under a miss or a
    /// backstab, though their bits hold its bit.
    #[test]
    fn a_rows_result_must_be_the_keys_exactly() {
        let t = CombatAnimTable::new(vec![row(1, 1, 10), row(1, 3, 11), row(1, 9, 12)]);
        assert_eq!(t.animations_for(1, 1), [10]);
        assert_eq!(t.animations_for(1, 3), [11]);
        assert_eq!(t.animations_for(1, 9), [12]);
        assert!(t.animations_for(1, 8).is_empty());
    }

    /// `UnpackKey` masks each field to its own width (0x00A3A303, 0x00A3A31F), so the result's bits never read as hands nor
    /// the hands' as a result: rows that differ only in which field holds a value are found apart.
    #[test]
    fn a_keys_fields_do_not_leak_into_each_other() {
        let t = CombatAnimTable::new(vec![row(1, 2, 10), row(2, 1, 11), row(3, 3, 12), row(0, 3, 13)]);
        assert_eq!(t.animations_for(1, 2), [10]);
        assert_eq!(t.animations_for(2, 1), [11]);
        assert!(t.animations_for(2, 2).is_empty());
        assert!(t.animations_for(1, 1).is_empty());
        assert_eq!(t.animations_for(3, 3), [13, 12]);
        assert_eq!(t.animations_for(0, 3), [13]);
    }

    /// `PackKey` (0x00A3A340) puts the hands above the result, shifted by the result field's width, the TargetResult field
    /// being 0 bits wide: with results up to 9 (4 bits), hands 3 and result 9 are 0x39.
    #[test]
    fn a_key_holds_the_hands_above_the_result() {
        let t = CombatAnimTable::new(vec![row(2, 9, 10), row(1, 1, 11)]);
        assert_eq!(t.pack_key(3, 9), 0x39);
        assert_eq!(t.pack_key(0, 9), 9);
        assert_eq!(t.pack_key(1, 0), 0x10);
        // With results up to 3 (2 bits) the hands sit two bits up.
        let t = CombatAnimTable::new(vec![row(1, 3, 10)]);
        assert_eq!(t.pack_key(3, 3), 0xF);
        assert_eq!(t.pack_key(1, 0), 0x4);
    }

    /// Keys order by hands first, then by result (the hands in the high bits, 0x00A3A351), and the rows a key gathers come in
    /// that order, not the table's.
    #[test]
    fn keys_order_by_hands_then_result() {
        let t = CombatAnimTable::new(vec![row(2, 1, 10), row(1, 9, 11), row(0, 1, 12), row(1, 1, 13)]);
        assert!(t.pack_key(1, 15) < t.pack_key(2, 0));
        assert!(t.pack_key(1, 1) < t.pack_key(1, 9));
        assert_eq!(t.animations_for(3, 1), [12, 13, 10]);
    }

    /// The fields are not masked (0x00A3A357, 0x00A3A359): a result too wide for its 2-bit field runs into the hands' bits, so
    /// hands 1 and result 4 are the key of hands 1 and result 0, and find its rows.
    #[test]
    fn a_result_too_wide_runs_into_the_hands() {
        let t = CombatAnimTable::new(vec![row(1, 0, 10), row(1, 3, 11), row(0, 1, 12)]);
        assert_eq!(t.pack_key(1, 4), t.pack_key(1, 0));
        assert_eq!(t.animations_for(1, 4), [10]);
        // Result 5 is hands 1, result 1: the no-hands row of result 1.
        assert_eq!(t.animations_for(0, 5), [12]);
    }

    /// Hands too wide for their field pack past every key `Load` filed (0x00A3B240), so they find nothing, not even the row
    /// of no hands that every key within the field takes.
    #[test]
    fn hands_too_wide_find_nothing() {
        let t = CombatAnimTable::new(vec![row(0, 1, 10), row(2, 1, 11)]);
        assert_eq!(t.animations_for(3, 1), [10, 11]);
        assert!(t.animations_for(4, 1).is_empty());
    }

    /// `Load` (0x00A3B240) splits only the TargetResult field (`SplitKey` 0x00A3AD20), which has no column, so it splits into
    /// nothing and its comparison leaves every row fitting: rows of the same hands and result, whatever else they hold, are
    /// all found under their key, in the table's order.
    #[test]
    fn rows_are_told_apart_by_their_hands_and_result_alone() {
        let t = CombatAnimTable::new(vec![
            row(1, 1, 10),
            row(2, 1, 40),
            row(1, 1, 20),
            row(1, 3, 50),
            row(1, 1, 30),
        ]);
        assert_eq!(t.animations_for(1, 1), [10, 20, 30]);
        assert_eq!(t.animations_for(3, 1), [10, 20, 30, 40]);
    }

    /// `ComputeColumnWidths` (0x00A3AE10) makes a field of no columns 0 bits wide (0x00A3AE23): TargetResult, given none,
    /// takes no room in the key, so the hands sit right above the result.
    #[test]
    fn a_field_of_no_columns_takes_no_room_in_the_key() {
        let t = CombatAnimTable::new(vec![row(1, 3, 10)]);
        assert_eq!(t.pack_key(1, 2), 0b110);
        assert_eq!(t.pack_key(0, 3), 0b11);
    }

    /// A field of one column is as wide as that column (0x00A3AECB), which follows its largest value: a result of 4 widens
    /// the result field to 3 bits and moves the hands up; a hands value of 2 widens the hands field so a key can hold it.
    #[test]
    fn a_fields_width_is_its_columns_and_follows_the_largest_value() {
        let narrow = CombatAnimTable::new(vec![row(0, 1, 10), row(1, 3, 11)]);
        assert_eq!(narrow.pack_key(1, 0), 0b100);
        let wide = CombatAnimTable::new(vec![row(0, 1, 10), row(1, 3, 11), row(1, 4, 12)]);
        assert_eq!(wide.pack_key(1, 0), 0b1000);
        // Hands 2 do not fit a hands field 1 bit wide, so they find nothing; a row of hands 2 widens it, and they find the
        // no-hands row.
        assert!(narrow.animations_for(2, 1).is_empty());
        let both = CombatAnimTable::new(vec![row(0, 1, 10), row(1, 3, 11), row(2, 3, 12)]);
        assert_eq!(both.animations_for(2, 1), [10]);
    }

    /// `PackBitList` (0x00A3A3B0) packs an empty value list to 0 (0x00A3A3CE to 0x00A3A436): the TargetResult field, given
    /// no column and no value, adds nothing to the key, so no hands and no result make key 0 and a result alone is its key.
    #[test]
    fn pack_bit_list_0x00a3a3b0_an_empty_list_packs_to_nothing() {
        let t = CombatAnimTable::new(vec![row(1, 3, 10), row(2, 9, 11)]);
        assert_eq!(t.pack_key(0, 0), 0);
        for result in [1, 3, 9] {
            assert_eq!(t.pack_key(0, result), result);
        }
    }

    /// `PackBitList` (0x00A3A3B0) shifts a field's one value by totalBits less its column's width, 0 (0x00A3A3F6, 0x00A3A416),
    /// so the hands and the result reach `PackKey` as themselves: the result is the key's low bits as given, and the hands
    /// are the bits above the result field's width as given.
    #[test]
    fn pack_bit_list_0x00a3a3b0_a_field_of_one_column_packs_to_its_value() {
        // Results up to 9: a 4-bit result field.
        let t = CombatAnimTable::new(vec![row(1, 1, 10), row(2, 9, 11), row(3, 3, 12)]);
        for hands in 0..4 {
            for result in 0..10 {
                let key = t.pack_key(hands, result);
                assert_eq!(key & 0xF, result, "hands {hands}, result {result}");
                assert_eq!(key >> 4, hands, "hands {hands}, result {result}");
            }
        }
    }

    /// `PackBitList` (0x00A3A3B0) ORs the whole shifted value in (0x00A3A41D), unmasked to its column's width: a result of 7
    /// in a 2-bit field keeps its third bit, which lands on the hands' first, and hands of 4 in a 2-bit field keep theirs.
    #[test]
    fn pack_bit_list_0x00a3a3b0_a_value_is_not_masked_to_its_width() {
        // Hands up to 2 and results up to 3: both fields 2 bits wide.
        let t = CombatAnimTable::new(vec![row(2, 3, 10), row(1, 1, 11)]);
        assert_eq!(t.pack_key(0, 7), 7);
        assert_eq!(t.pack_key(0, 7), t.pack_key(1, 3));
        assert_eq!(t.pack_key(4, 0), 4 << 2);
        assert_eq!(t.pack_key(4, 5), (4 << 2) | 5);
    }

    /// `PackKeyFromLists` (0x00A3A440) hands PackKey the first list's value first (pushed last, 0x00A3A487): the hands fill
    /// the key's high field above the result's, the empty target field adding nothing below.
    #[test]
    fn pack_key_from_lists_0x00a3a440_the_hands_sit_above_the_result() {
        // Results up to 3: a 2-bit result field.
        let t = CombatAnimTable::new(vec![row(1, 3, 10), row(2, 1, 11)]);
        assert_eq!(t.pack_key(1, 0), 0b100);
        assert_eq!(t.pack_key(2, 0), 0b1000);
        assert_eq!(t.pack_key(0, 1), 0b1);
        assert_eq!(t.pack_key(3, 2), 0b1110);
        assert_ne!(t.pack_key(1, 2), t.pack_key(2, 1));
    }

    /// `PackKeyFromLists` (0x00A3A440) packs each list with its own field's widths (0x00A3A448 to 0x00A3A47C): a field of
    /// one column puts its one value in as given, so the result is the key's low bits and the hands the bits above the
    /// result field's width, whatever the hands field's own width.
    #[test]
    fn pack_key_from_lists_0x00a3a440_each_list_packs_by_its_own_field() {
        // Hands up to 3 (2 bits) and results up to 1 (1 bit): the hands shift by the result's width, not their own.
        let t = CombatAnimTable::new(vec![row(3, 1, 10), row(1, 0, 11)]);
        for hands in 0..4 {
            for result in 0..2 {
                assert_eq!(
                    t.pack_key(hands, result),
                    hands << 1 | result,
                    "hands {hands}, result {result}"
                );
            }
        }
        // Results up to 9 (4 bits) and hands up to 1 (1 bit): the hands shift by 4.
        let t = CombatAnimTable::new(vec![row(1, 9, 10)]);
        assert_eq!(t.pack_key(1, 9), 1 << 4 | 9);
    }

    /// `PackKeyFromLists` (0x00A3A440) packs the empty third list (TargetResult, no column) to 0 in a field 0 bits wide:
    /// no hands and no result make key 0, and the result alone is the key's lowest bits.
    #[test]
    fn pack_key_from_lists_0x00a3a440_the_empty_target_list_adds_nothing() {
        let t = CombatAnimTable::new(vec![row(1, 1, 10), row(1, 3, 11)]);
        assert_eq!(t.pack_key(0, 0), 0);
        assert_eq!(t.pack_key(0, 3), 3);
        assert_eq!(t.pack_key(1, 0), 1 << 2);
    }

    /// `PackKeyFromLists` (0x00A3A440) masks no value (PackBitList's `OR` at 0x00A3A41D, PackKey's at 0x00A3A357): a result
    /// too wide for its field runs into the hands', its key the key of the hands and result it reads back as, and the
    /// lookup finds that key's rows.
    #[test]
    fn pack_key_from_lists_0x00a3a440_a_value_too_wide_runs_into_the_field_above() {
        // Results up to 3: a 2-bit result field; hands up to 2: a 2-bit hands field.
        let t = CombatAnimTable::new(vec![row(1, 1, 10), row(2, 3, 11), row(0, 1, 12)]);
        assert_eq!(t.pack_key(0, 5), t.pack_key(1, 1));
        // Result 6's third bit is the hands' first, already set by hands 1: the OR keeps one bit.
        assert_eq!(t.pack_key(1, 6), t.pack_key(1, 2));
        assert_eq!(t.animations_for(0, 5), t.animations_for(1, 1));
        assert_eq!(t.animations_for(0, 5), [12, 10]);
    }

    /// Table 104 as plain cells: its row IDs in their order, and each row's (ID, column, value).
    fn cells_table(ids: &[i32], cells: &[(i32, &str, i32)]) -> crate::test_support::TableRows {
        let mut table = crate::test_support::TableRows::default().ids(SWING_TABLE, ids);
        for &(id, column, value) in cells {
            table = table.int(SWING_TABLE, column, id, value);
        }
        table
    }

    /// A row of three cells: WeaponWield, AttackerResult, AttackerAnimation.
    fn cells(id: i32, wield: i32, result: i32, animation: i32) -> [(i32, &'static str, i32); 3] {
        [
            (id, "WeaponWield", wield),
            (id, "AttackerResult", result),
            (id, "AttackerAnimation", animation),
        ]
    }

    /// `ReadRowColumns` (0x00A3AEF0) reads through the table's getter by row ID (slot 10, 0x00A3AF5D), and `Load` (0x00A3B240)
    /// hands it its counter, 1 up to the row count: in a table of IDs 0, 2 and 5 it reads IDs 1 (none) and 2, never 5.
    #[test]
    fn a_rows_columns_are_read_by_its_id_not_its_place() {
        let data = cells_table(
            &[0, 2, 5],
            &[cells(0, 0, 0, 1), cells(2, 1, 1, 20), cells(5, 1, 1, 50)].concat(),
        );
        // Row 0 is not a swing's row but the no-list answer (`NO_LIST_ANSWER`, PickNonRepeating 0x00A3AFE0): its animation.
        let mut want = CombatAnimTable::new(vec![row(1, 1, 20)]);
        want.no_rows_animation = 1;
        assert_eq!(CombatAnimTable::load(&data), want);
        assert_eq!(
            CombatAnimTable::read_row_columns(&data, 2, ["WeaponWield", "AttackerResult"]),
            Some([1, 1])
        );
        assert_eq!(
            CombatAnimTable::read_row_columns(&data, 1, ["WeaponWield", "AttackerResult"]),
            None
        );
    }

    /// Every column is read and the row reads only if all of them do (`AND` at 0x00A3AF5F): a row missing its WeaponWield or
    /// its AttackerResult is not loaded.
    #[test]
    fn a_row_reads_only_if_every_column_does() {
        let data = cells_table(
            &[0, 1, 2, 3],
            &[
                (1, "WeaponWield", 1),
                (1, "AttackerAnimation", 10),
                (2, "AttackerResult", 1),
                (2, "AttackerAnimation", 20),
                (3, "WeaponWield", 2),
                (3, "AttackerResult", 3),
                (3, "AttackerAnimation", 30),
            ],
        );
        assert_eq!(CombatAnimTable::load(&data), CombatAnimTable::new(vec![row(2, 3, 30)]));
        assert_eq!(
            CombatAnimTable::read_row_columns(&data, 1, ["WeaponWield", "AttackerResult"]),
            None
        );
        assert_eq!(
            CombatAnimTable::read_row_columns(&data, 2, ["WeaponWield", "AttackerResult"]),
            None
        );
        assert_eq!(CombatAnimTable::read_row_columns(&data, 1, ["WeaponWield"]), Some([1]));
        // A field of no columns (TargetResult's) reads, with no values: the flag starts true (0x00A3AEFB).
        assert_eq!(CombatAnimTable::read_row_columns(&data, 1, []), Some([]));
    }

    /// The values come back one per column in the columns' order (appended at 0x00A3AF8D): the hands are WeaponWield's and the
    /// result AttackerResult's, never the other way about.
    #[test]
    fn the_values_come_back_in_the_columns_order() {
        let data = cells_table(&[0, 1], &cells(1, 2, 9, 10));
        assert_eq!(
            CombatAnimTable::read_row_columns(&data, 1, ["WeaponWield", "AttackerResult"]),
            Some([2, 9])
        );
        assert_eq!(
            CombatAnimTable::read_row_columns(&data, 1, ["AttackerResult", "WeaponWield"]),
            Some([9, 2])
        );
        assert_eq!(CombatAnimTable::load(&data), CombatAnimTable::new(vec![row(2, 9, 10)]));
    }

    /// A value is the getter's int kept as unsigned bits (0x00A3AF8D), with no sign check: a negative cell reads, and its row
    /// is loaded.
    #[test]
    fn a_negative_cell_reads_as_its_unsigned_bits() {
        let data = cells_table(&[0, 1], &cells(1, -1, 1, 10));
        assert_eq!(
            CombatAnimTable::read_row_columns(&data, 1, ["WeaponWield", "AttackerResult"]),
            Some([0xFFFF_FFFF, 1])
        );
        assert_eq!(
            CombatAnimTable::load(&data),
            CombatAnimTable::new(vec![row(0xFFFF_FFFF, 1, 10)])
        );
    }

    #[test]
    fn the_aim_cone_is_67_and_a_half_degrees_from_the_facing() {
        // Facing +y.
        // Clockwise from +y, where `Vector3::FromAngle` (0x004EAE30) turns the other way.
        let at = |degrees: f32| Vec3::from_angle(-degrees);
        assert!(!past_aim_cone(Vec3::Y, at(0.0)));
        assert!(!past_aim_cone(Vec3::Y, at(67.0)));
        assert!(!past_aim_cone(Vec3::Y, at(-67.0)));
        assert!(past_aim_cone(Vec3::Y, at(68.0)));
        assert!(past_aim_cone(Vec3::Y, at(-68.0)));
        // Three-dimensional: straight ahead and far up is past it.
        assert!(past_aim_cone(Vec3::Y, Vec3::new(0.0, 1.0, 3.0)));
        // No way at all is (1, 0, 0) by Normalized: a quarter turn from +y, past the cone; from +x, inside it.
        assert!(past_aim_cone(Vec3::Y, Vec3::ZERO));
        assert!(!past_aim_cone(Vec3::X, Vec3::ZERO));
        // Facing -x.
        assert!(!past_aim_cone(-Vec3::X, Vec3::new(-1.0, 0.0, 0.0)));
        assert!(past_aim_cone(-Vec3::X, Vec3::new(1.0, 0.0, 0.0)));
    }

    #[test]
    fn the_wait_fails_on_a_dead_target_and_past_the_cone_and_a_gone_one_falls_to_the_point() {
        let mut world = World::default();
        let area = world.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            world.module(),
            Vec3::ZERO,
        );
        let shooter = world.add(
            crate::world::state::object::ObjectType::Creature,
            "s",
            "",
            area,
            Vec3::ZERO,
        );
        let target = world.add(
            crate::world::state::object::ObjectType::Creature,
            "t",
            "",
            area,
            Vec3::new(0.0, 5.0, 0.0),
        );
        // Dead is current health (property 7, kind 3) at or below 0: there is no flag.
        let health = (7, crate::world::properties::CURRENT);
        world.store_property(target, health.0, health.1, 10.0);
        let failure =
            |w: &World, target, point, facing| aim_wait_failure(w, shooter, target, point, facing, || true, |_| true);
        assert_eq!(failure(&world, target, None, Vec3::Y), None);
        assert_eq!(
            failure(&world, target, None, -Vec3::Y),
            Some(crate::game::combat::attack::FAILED)
        );
        // No such object: the point, or with none the origin (`GetVector`'s zero vector); the sight closures here see both.
        let gone = crate::scripting::value::OBJECT_INVALID;
        for facing in [Vec3::Y, -Vec3::Y] {
            assert_eq!(
                failure(&world, gone, None, facing),
                failure(&world, gone, Some(Vec3::ZERO), facing)
            );
        }
        assert_eq!(failure(&world, gone, Some(Vec3::new(0.0, 1.0, 0.0)), Vec3::Y), None);
        assert_eq!(
            failure(&world, gone, Some(Vec3::new(0.0, -1.0, 0.0)), Vec3::Y),
            Some(crate::game::combat::attack::FAILED)
        );
        world.store_property(target, health.0, health.1, 0.0);
        assert_eq!(
            failure(&world, target, None, Vec3::Y),
            Some(crate::game::combat::attack::TARGET_DESTROYED)
        );
    }

    /// A shooter at `at` and a living target at `target_at`, in one area.
    fn aim_pair(at: Vec3, target_at: Vec3) -> (World, u32, u32) {
        let (mut w, area) = crate::test_support::world();
        let shooter = crate::test_support::creature(&mut w, area, 0, at);
        let target = crate::test_support::creature(&mut w, area, 1, target_at);
        crate::test_support::set_health(&mut w, target, 10.0);
        (w, shooter, target)
    }

    /// A dead target (health at or below 0, `ForScript_IsDead` 0x00695300 at 0x007A24AD) fails with -7 (0x007A24B6) before
    /// any line of sight is asked, whatever the facing; no point is aimed at in its place.
    #[test]
    fn aim_wait_0x007a2410_fails_a_dead_target_before_its_sight() {
        let (mut w, shooter, target) = aim_pair(Vec3::ZERO, Vec3::new(0.0, 5.0, 0.0));
        crate::test_support::set_health(&mut w, target, 0.0);
        for facing in [Vec3::Y, -Vec3::Y] {
            let got = aim_wait_failure(
                &w,
                shooter,
                target,
                Some(Vec3::new(0.0, 1.0, 0.0)),
                facing,
                || panic!("no sight of a dead target"),
                |_| panic!("no point's sight"),
            );
            assert_eq!(got, Some(crate::game::combat::attack::TARGET_DESTROYED));
        }
        crate::test_support::set_health(&mut w, target, -3.0);
        let got = aim_wait_failure(&w, shooter, target, None, Vec3::Y, || true, |_| true);
        assert_eq!(got, Some(crate::game::combat::attack::TARGET_DESTROYED));
    }

    /// A living target not seen (`Combat::LineOfSight` 0x0067C750, at 0x007A24CD) fails with -1 (0x007A24D9) even straight
    /// ahead; the point's sight is not asked of a target that exists.
    #[test]
    fn aim_wait_0x007a2410_fails_an_unseen_living_target_whatever_the_facing() {
        let (w, shooter, target) = aim_pair(Vec3::ZERO, Vec3::new(0.0, 5.0, 0.0));
        for facing in [Vec3::Y, -Vec3::Y, Vec3::X] {
            let got = aim_wait_failure(
                &w,
                shooter,
                target,
                Some(Vec3::new(0.0, 1.0, 0.0)),
                facing,
                || false,
                |_| panic!("no point's sight"),
            );
            assert_eq!(got, Some(crate::game::combat::attack::FAILED));
        }
    }

    /// A seen living target goes on (0, 0x007A25AA) within the cone of the orientation vector, the way to it the target's
    /// position less the shooter's (SUBPS at 0x007A24F3), not the target's position alone.
    #[test]
    fn aim_wait_0x007a2410_measures_the_way_from_the_shooter_to_a_seen_target() {
        let (w, shooter, target) = aim_pair(Vec3::new(10.0, 0.0, 0.0), Vec3::new(10.0, 5.0, 0.0));
        let run = |facing: Vec3| aim_wait_failure(&w, shooter, target, None, facing, || true, |_| panic!("no point"));
        assert_eq!(run(Vec3::Y), None);
        // From +x the target's own position is 27 degrees off, but the way to it is 90.
        assert_eq!(run(Vec3::X), Some(crate::game::combat::attack::FAILED));
        // The orientation vector as it stands, three components: straight up is a quarter turn off.
        assert_eq!(run(Vec3::Z), Some(crate::game::combat::attack::FAILED));
        assert_eq!(run(-Vec3::Y), Some(crate::game::combat::attack::FAILED));
    }

    /// The cone fails only past `AIM_CONE` (`FCOMP` with 0x00B2117C, `TEST AH, 0x41` / JZ at 0x007A25A2): an angle of exactly
    /// 67.5 goes on, one a step over fails with -1.
    #[test]
    fn aim_wait_0x007a2410_goes_on_at_exactly_the_cone() {
        let (w, shooter, target) = aim_pair(Vec3::ZERO, Vec3::new(0.0, 5.0, 0.0));
        let angle = |o: Vec3| o.angle_between_unit_degrees(Vec3::Y.normalized());
        // Facings on the ground whose y, the dot with the way +y, steps down from cos 67 degrees a float at a time: each
        // step turns the angle by less than a float's step at 67.5, so one lands on it exactly.
        let start = 67.0_f32.to_radians().cos().to_bits();
        let facings: Vec<Vec3> = (0..600_000u32)
            .map(|i| {
                let y = f32::from_bits(start - i);
                Vec3::new((1.0 - y * y).sqrt(), y, 0.0)
            })
            .collect();
        let at = *facings
            .iter()
            .find(|&&o| angle(o) == AIM_CONE)
            .expect("a facing exactly on the cone");
        let over = *facings
            .iter()
            .find(|&&o| angle(o) > AIM_CONE)
            .expect("a facing past the cone");
        let run = |facing| aim_wait_failure(&w, shooter, target, None, facing, || true, |_| true);
        assert_eq!(run(at), None);
        assert_eq!(run(over), Some(crate::game::combat::attack::FAILED));
        let gone = crate::scripting::value::OBJECT_INVALID;
        let point = Some(Vec3::new(0.0, 5.0, 0.0));
        assert_eq!(aim_wait_failure(&w, shooter, gone, point, at, || true, |_| true), None);
        assert_eq!(
            aim_wait_failure(&w, shooter, gone, point, over, || true, |_| true),
            Some(crate::game::combat::attack::FAILED)
        );
    }

    /// With no target object (JZ at 0x007A24A9) the aim is at the kept point: unseen (`LineOfSightToPoint` 0x0067C700 at
    /// 0x007A252D) it fails with -1 (0x007A2537) even straight ahead; seen, the cone is measured to the point from the
    /// shooter. The target's sight is never asked.
    #[test]
    fn aim_wait_0x007a2410_aims_at_the_point_where_no_target_is() {
        let (w, shooter, _) = aim_pair(Vec3::new(10.0, 0.0, 0.0), Vec3::ZERO);
        let gone = crate::scripting::value::OBJECT_INVALID;
        let point = Some(Vec3::new(10.0, 5.0, 0.0));
        let run = |facing: Vec3, sees: bool| {
            aim_wait_failure(
                &w,
                shooter,
                gone,
                point,
                facing,
                || panic!("no target's sight"),
                |_| sees,
            )
        };
        assert_eq!(run(Vec3::Y, false), Some(crate::game::combat::attack::FAILED));
        assert_eq!(run(Vec3::Y, true), None);
        assert_eq!(run(Vec3::X, true), Some(crate::game::combat::attack::FAILED));
        assert_eq!(run(-Vec3::Y, true), Some(crate::game::combat::attack::FAILED));
    }

    /// A target on the shooter's very spot has no way to it: `Vector3::Normalized` (0x00451A30) makes it (1, 0, 0), so the
    /// aim goes on facing +x and fails a quarter turn from it.
    #[test]
    fn aim_wait_0x007a2410_takes_no_way_as_plus_x() {
        let (w, shooter, target) = aim_pair(Vec3::new(3.0, 4.0, 0.0), Vec3::new(3.0, 4.0, 0.0));
        let run = |facing| aim_wait_failure(&w, shooter, target, None, facing, || true, |_| true);
        assert_eq!(run(Vec3::X), None);
        assert_eq!(run(Vec3::Y), Some(crate::game::combat::attack::FAILED));
        assert_eq!(run(-Vec3::X), Some(crate::game::combat::attack::FAILED));
    }

    /// A shot's clips do not run while its creature is out of the scene, so its clips' events (its steps, its arrow's load
    /// and launch) come later by the time spent out, while the command's own end does not move
    /// (`CCObject::DispatchAnimationEvents` 0x0069A600 raises only what the scene's animations gave; DAOLib dev/COMBAT.md,
    /// "The impact comes from the animation").
    #[test]
    fn a_shots_clip_events_wait_for_the_creatures_return_and_its_end_does_not() {
        let mut s = SwingState {
            swing: crate::game::combat::attack::attack_record::Swing::default(),
            is_swing: false,
            melee: false,
            until: 2.0,
            steps: vec![(1.5, 7, false, Blend::Usual)],
            aim_wait: None,
            shot: Some(Shot {
                row: 1,
                load_at: Some(0.5),
                launch_at: 1.0,
                seconds: 0.0,
                projectile: None,
            }),
            away: 3.0,
        };
        s.wait_for_scene(4.5);
        let shot = s.shot.as_ref().unwrap();
        assert_eq!((shot.load_at, shot.launch_at, s.steps[0].0), (Some(2.0), 2.5, 3.0));
        assert_eq!(s.until, 2.0);
        // Asked again with no more time out, nothing moves.
        s.wait_for_scene(4.5);
        assert_eq!(s.shot.as_ref().unwrap().launch_at, 2.5);
    }

    /// `QueueAimFireIfSeen` (0x007A4DD0): float 3 is the Aim's length over the attack time (`FIDIV` at 0x007A4E95) with no
    /// lower bound, set only for a time above 0 (`JLE` at 0x007A4E7C); the step then lasts the attack time.
    #[test]
    fn the_aim_step_is_the_attack_time_at_the_clips_length_over_it() {
        assert_eq!(aim_step(1.0, 2000), (2.0, 0.5));
        assert_eq!(aim_step(1.0, 500), (0.5, 2.0));
        assert_eq!(aim_step(1.0, 20000), (20.0, 0.05));
        for unset in [0, -1000] {
            assert_eq!(aim_step(1.0, unset), (1.0, 1.0), "{unset:?}");
        }
    }

    /// A creature with no Aim clip has an `AnimationLength` of 0 (0x00694E5F), so float 3 is 0, which `PlayAnimation` does
    /// not apply (0x007A4485): the Aim takes no time, whatever the attack time.
    #[test]
    fn with_no_aim_clip_the_aim_step_takes_no_time() {
        for duration in [0, 1500] {
            assert_eq!(aim_step(0.0, duration), (0.0, 1.0), "{duration:?}");
        }
    }

    /// `QueueAimFireIfSeen` (0x007A4DD0): the Aim clip plays at its length over the attack time (0x007A4E95) with no lower bound, so a
    /// time more than ten times the clip is a speed under 0.1.
    #[test]
    fn the_aim_speed_is_the_clips_length_over_the_time_with_no_floor() {
        let clips = ShotClips {
            aim: Some(1.0),
            aim_loop: true,
            fire: Some(0.8),
            withdraw: Some(0.4),
        };
        let plan = plan_shot(
            0.0,
            20000,
            0,
            &clips,
            &ShotEvents {
                aim_load: None,
                fire_load: None,
                fire_launch: None,
            },
        );
        assert!((plan.aim_speed - 0.05).abs() < 1e-6, "{}", plan.aim_speed);
    }

    /// A shooter with no Aim clip (a staff's wielder without one) spends no time on the Aim, even with an attack time
    /// set: `QueueAimFireIfSeen` (0x007A4DD0) makes its speed 0 over the time (0x007A4E95), and `PlayAnimation`
    /// (0x007A4390) takes a speed only above 0 (0x007A4485), so the step keeps the clip's length, 0. The wait and Fire
    /// follow at once.
    #[test]
    fn with_no_aim_clip_the_aim_takes_no_time_whatever_the_attack_time() {
        let clips = ShotClips {
            aim: None,
            aim_loop: false,
            fire: Some(0.8),
            withdraw: Some(0.4),
        };
        let events = ShotEvents {
            aim_load: None,
            fire_load: None,
            fire_launch: None,
        };
        let now = 3.0;
        for duration in [0, 1500] {
            let plan = plan_shot(now, duration, 250, &clips, &events);
            assert_eq!(plan.aim_seconds, 0.0, "{duration:?}");
            assert_eq!(plan.aim_speed, 1.0, "{duration:?}");
            assert_eq!(plan.fire_at, now + 0.25, "{duration:?}: the wait, then Fire");
        }
        // With the clip, the attack time is the Aim's.
        let plan = plan_shot(
            now,
            1500,
            0,
            &ShotClips {
                aim: Some(1.0),
                ..clips
            },
            &events,
        );
        // 1500 ms as the exe's seconds (`ms x 0.001f`), to a tolerance.
        assert!((plan.aim_seconds - 1.5).abs() < 1e-5, "{}", plan.aim_seconds);
        assert!((plan.fire_at - (now + 1.5)).abs() < 1e-5, "{}", plan.fire_at);
    }

    /// A shot's arrow is made at its load event (Aim's, scaled by the aim's speed, else Fire's) before the string is let go, the
    /// projectile leaves inside Fire's clip, and the shot ends only after Fire and its Withdraw (`0x007A4DD0`'s steps; the arrow
    /// held at Prop01 until ProjectileFire, 0x007E6F70; DAOLib dev/COMBAT.md, "An arrow's flight").
    #[test]
    fn a_shots_arrow_is_made_at_its_load_event_and_leaves_inside_fire() {
        let now = 5.0;
        let clips = ShotClips {
            aim: Some(1.0),
            aim_loop: true,
            fire: Some(0.8),
            withdraw: Some(0.4),
        };
        let events = ShotEvents {
            aim_load: Some(0.3),
            fire_load: Some(0.1),
            fire_launch: Some(0.5),
        };
        // The scripts' attack time of 2 s stretches the 1 s aim: it plays at half speed, so its event comes at twice its time.
        let plan = plan_shot(now, 2000, 500, &clips, &events);
        let load = plan.load_at.expect("an arrow is made");
        assert!((load - (now + 0.3 / plan.aim_speed)).abs() < 1e-5);
        assert!(load <= plan.fire_at, "the arrow is made before the string is let go");
        assert!(
            plan.launched <= clips.fire.unwrap(),
            "the projectile leaves inside Fire's clip"
        );
        assert!(
            (plan.fire_seconds - 1.2).abs() < 1e-5,
            "the shot lasts through Fire and its Withdraw"
        );
        let times: Vec<f32> = plan.steps.iter().map(|s| s.0).collect();
        assert!(times.windows(2).all(|w| w[0] <= w[1]), "the steps follow in order");
        assert_eq!(
            plan.steps.last().map(|s| (s.1, s.3)),
            Some((WITHDRAW, Blend::Transition))
        );
        // With no load event on the aim, Fire's makes it, in Fire's own time.
        let events = ShotEvents {
            aim_load: None,
            ..events
        };
        let plan = plan_shot(now, 0, 0, &clips, &events);
        assert_eq!(plan.load_at, Some(plan.fire_at + 0.1));
        // A creature with no Fire clip fires nothing and has no Withdraw to play.
        let none = ShotClips { fire: None, ..clips };
        let plan = plan_shot(now, 0, 0, &none, &events);
        assert!(plan.steps.iter().all(|s| s.1 != FIRE && s.1 != WITHDRAW));
        assert_eq!(plan.fire_seconds, 0.0);
    }
}
