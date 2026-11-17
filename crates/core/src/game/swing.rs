//! A swing's and a shot's timed state as plain data (the attack command, DAOLib dev/COMBAT.md, "The attack command"): the
//! blows of a swing at the clip's events, the steps of a ranged shot, the arrow's flight state, the aim's cone and the rules
//! that plan them from clip lengths and events. The command's carrier ([`carry_out`]) runs them over its host, the app,
//! which reads the creature's clips, plays them and draws the arrows.

use crate::game::carrier::Blend;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::world::World;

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

/// Stand-in where the shooter has no Prop01 node posed (`CreatureData::prop01` is the arrow's launch, 0x007E80E0): its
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CombatAnimTable {
    rows: Vec<AnimRow>,
    /// The AttackerAnimation of the table's row [`NO_LIST_ANSWER`], 0 where it has none: what a key with no rows plays
    /// ([`CombatAnimTable::no_rows_animation`]).
    pub(crate) no_rows_animation: i32,
}

/// A combat animation table column's width in bits (`GetColumnBitWidth` 0x00A3A260: `log(max) / log(2) + 1` of the column's
/// largest value `max`), 1 for a column of zeros.
pub fn column_bit_width(max: u32) -> u32 {
    max.checked_ilog2().map_or(1, |l| l + 1)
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
    pub fn load(data: &dyn crate::world::game::Data) -> Self {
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
    pub fn read_row_columns<const N: usize>(
        data: &dyn crate::world::game::Data,
        row: i32,
        columns: [&str; N],
    ) -> Option<[u32; N]> {
        Self::read_table_row_columns(data, SWING_TABLE, row, columns)
    }

    /// [`Self::read_row_columns`] of any `table` `Load` (0x00A3B240) is handed: the swings' (104) or the deathblows' (102,
    /// `CSCommandHandler::Initialize` 0x00747480).
    pub fn read_table_row_columns<const N: usize>(
        data: &dyn crate::world::game::Data,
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

    /// The table of these rows, its row [`NO_LIST_ANSWER`] without an animation.
    pub fn new(rows: Vec<AnimRow>) -> Self {
        Self {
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

    /// A key field's width in bits ([`column_bit_width`] of the column's largest value).
    fn width(&self, column: impl Fn(&AnimRow) -> u32) -> u32 {
        column_bit_width(self.rows.iter().map(column).max().unwrap_or(0))
    }

    /// `CombatAnimTable::PackKey` (0x00A3A340): the key of `hands` and `result`, the hands above the result's field and the
    /// result above the third's (`hands << (w_result + w_third) | result << w_third | third`). The fields are not masked
    /// (`OR` at 0x00A3A357 and 0x00A3A359), so a value too wide for its field runs into the field above, and the shifts are
    /// x86's, by their count's low five bits (`SHL` at 0x00A3A351 and 0x00A3A355). The third field (TargetResult) is given no
    /// column (`CSSubActionHandler::Initialize` 0x007AB8D0), so it is 0 bits wide (`ComputeColumnWidths` 0x00A3AE10 sums
    /// nothing) and holds 0.
    pub fn pack_key(&self, hands: u32, result: u32) -> u32 {
        hands.wrapping_shl(self.width(|r| r.result)) | result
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
        let (hands_width, result_width) = (self.width(|r| r.wield), self.width(|r| r.result));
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

/// A creature's attack command under way.
pub struct AttackState {
    /// The command's id, to see it has not been cleared under the attack.
    pub command: u64,
    pub target: u32,
    /// The walk into reach (approach.rs; the AIMaster time slice, DAOLib dev/TURN_BASED.md:209).
    pub approach: crate::game::approach::Approach,
    /// The approach is over and the turn to face (sub-action 39) has begun: the arrival is not asked again, as the exe's
    /// sub-actions are separate (0x007A6150 queues them in a row).
    pub turning: bool,
    /// `AttackPrepare` (`CommandStep`'s attack, 0x007A6150) has run: when the draw it put in front ends (sub-action 48, the
    /// standing draw, `SetWeaponState(1, overlay 0)` 0x007A4F90), the turn and the swing waiting for it; `now` where nothing
    /// was drawn.
    pub prepared: Option<f32>,
    /// What `AttackPrepare` (0x007A6150) queued after the draw, chosen as it ran: the side turn attack (sub-action 13 alone,
    /// 0x007A644C) where set, else the turn to face and the swing or the shot (39, then 1 or 2). The facing and the target's
    /// place are those of that run, not of the draw's end.
    pub side_attack: bool,
    pub swing: Option<SwingState>,
    /// The approach `Commands::AttackStart` (0x00742FD0) chose, once (0x00743057): the ranged one's range (sub-action 15's
    /// float 0), none for the melee one (sub-action 4). `AttackPrepare` (0x007A6150) reads the same choice again from
    /// sub-action 0x32's int 1 (`GetInteger(1)`: the shot, 2, or the turn attack and the swing, 13 or 1), so a weapon changed
    /// while the command runs changes neither.
    pub ranged: Option<f32>,
    /// The approach's spaces, taken at the start as its range is: the ranged one's float 1, both personal spaces
    /// (`CCObject::PersonalSpaces` 0x00695320 at 0x007430B7, set at 0x00743110), or the melee one's float 3, the attacker's
    /// own (`PersonalSpace`, slot 0x9C, at 0x007431AB, set at 0x007431B5), which the ring's spot is asked at.
    pub spaces: f32,
}

/// `Commands::AttackStart` (0x00742FD0) of `attacker`'s attack at `target`: none for an attacker that is no creature
/// (0x00743006) or a target id naming no object (0x0074302C), where it adds no sub-action and the command ends with success
/// at its next step; else the attack, its approach decided now ([`AttackState::ranged`]: `HasRangedWeapon` 0x006A2AD0 at
/// 0x0074304B, the range at 0x0074305D), its spaces with it ([`AttackState::spaces`]) and its timeout the command's float 5. The sub-actions' data is a fresh
/// `CDataArrays` each (0x007430D6, 0x00743162) or the command's copied (0x00743209), allocations that fail only out of memory.
pub fn attack_start(
    f: &crate::scripting::commands::Functions<'_>,
    attacker: u32,
    target: u32,
    command: &crate::game::commands::CommandData,
    now: f32,
) -> Option<AttackState> {
    if f.world.get(attacker)?.kind != crate::world::state::object::ObjectType::Creature {
        return None;
    }
    f.world.get(target)?;
    let ranged = f.ranged_attack_range(attacker);
    let spaces = match ranged {
        Some(_) => crate::game::combat::attack::reach::ranged_spaces(f, attacker, target),
        None => crate::game::combat::attack::reach::per_space(f, attacker),
    };
    Some(AttackState {
        command: command.id,
        target,
        approach: crate::game::approach::Approach::new(now, crate::game::approach::approach_timeout(command)),
        turning: false,
        prepared: None,
        side_attack: false,
        swing: None,
        ranged,
        spaces,
    })
}

/// A shot's arrow once it has left the bow: its own object (`CProjectile`, whose arrival 0x007E87C0 raises the impact), not
/// the command's. The command ends with Fire and its Withdraw (`0x007A4DD0`'s steps) and the arrow flies on, its blow kept
/// with it: a command cleared or ended meanwhile neither stops it nor loses its impact (DAOLib dev/COMBAT.md, "An arrow's
/// flight").
pub struct ArrowAway {
    pub target: u32,
    /// The records the arrow strikes with, taken at its launch.
    pub swing: crate::game::combat::attack::combat_data::Swing,
    pub impact: Impact,
    pub shot: Shot,
}

/// A swing clip's events as the swing uses them: every AttackImpact (event 1) and every AttackImpactReaction (event 2), each
/// with the hand it is for ("Left" in its text: the off hand's, `OnAttackImpactReactionEvent` 0x006AB040 as `0x006A6230`), in
/// time order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwingEvents {
    /// Seconds into the clip, the hand (0 main, 1 off) and whether the main hand's weapon strikes
    /// ([`crate::game::combat::attack::swing::swing_is_main_hand`] of its string) of each event 1. A clip may carry several: the rage demon's atk_v3 has
    /// a "|Left" one at 0.53 s and a plain one at 1.17 s.
    pub impacts: Vec<(f32, usize, bool)>,
    pub reacts: Vec<(f32, usize)>,
}

impl SwingEvents {
    /// The events of a clip as (id, seconds, text).
    pub fn of<'a>(events: impl IntoIterator<Item = (u32, f64, &'a str)> + Clone) -> SwingEvents {
        let of = |id: u32| {
            let mut out: Vec<(f32, usize, bool)> = events
                .clone()
                .into_iter()
                .filter(|e| e.0 == id)
                .map(|e| {
                    (
                        e.1 as f32,
                        crate::game::combat::attack::swing::impact_hand(e.2),
                        crate::game::combat::attack::swing::swing_is_main_hand(e.2),
                    )
                })
                .collect();
            out.sort_by(|a, b| a.0.total_cmp(&b.0));
            out
        };
        // `CCCreature::OnAnimationEvent` 0x006C0BF0 dispatches on the event id less one (0x006C0C29 `ADD EAX, -0x1`) through the
        // byte table at 0x006C0DB0 (00 01 02 ...): its entry 0 is the impact (0x006C0C45, `OnAnimEventAttackImpact` 0x006A6230), its
        // entry 1 the reaction (0x006C0C52, `OnAttackImpactReactionEvent` 0x006AB040).
        let id_of_entry = |entry: u32| entry + 1;
        SwingEvents {
            impacts: of(id_of_entry(0)),
            reacts: of(id_of_entry(1)).into_iter().map(|(t, hand, _)| (t, hand)).collect(),
        }
    }
}

/// The swing's blows: each at its clip event over the speed (the two-handed swings' too: event 1 at 1.07 to 1.27 s); a clip
/// whose events cannot be read, at a fraction of the swing.
pub fn swing_impacts(events: Option<&SwingEvents>, now: f32, speed: f32, seconds: f32) -> Vec<Impact> {
    match events.filter(|e| !e.impacts.is_empty()) {
        Some(e) => e
            .impacts
            .iter()
            .map(|&(t, hand, main_hand)| Impact {
                at: now + t / speed,
                hand: Some(hand),
                main_hand,
                done: false,
            })
            .collect(),
        None => vec![Impact {
            at: now + seconds * IMPACT_AT,
            hand: Some(0),
            main_hand: true,
            done: false,
        }],
    }
}

/// The swing played: the scripts' results, when it lands and when it ends.
pub struct SwingState {
    pub swing: crate::game::combat::attack::combat_data::Swing,
    /// The melee swing, sub-action 1 (`CSSubActionHandler::Swing` 0x007A87C0), whose every run tests its attacker first
    /// (`crate::game::combat::attack::swing::swing_run_failure`); not the side turn attack's clip (sub-action 37) nor a shot's steps.
    pub is_swing: bool,
    /// A melee swing (the evade's gate: not a shot).
    pub melee: bool,
    /// The clip's AttackImpactReactions (event 2), each for its hand: when the target may evade that hand's miss.
    pub reacts: Vec<Impact>,
    /// The blows of the swing, each at its clip event (a shot's one arrow: every hand).
    pub impacts: Vec<Impact>,
    pub until: f32,
    /// The clips that follow the first, in order: when each begins, its animation row (found in the figure's clips when it
    /// plays), whether it loops and its fade in (a shot's Aim Loop, Fire and Withdraw).
    pub steps: Vec<(f32, i32, bool, Blend)>,
    /// A shot's aim wait, sub-action 6, from when until when; none for a swing.
    pub aim_wait: Option<(f32, f32)>,
    /// A shot's projectile, for its sounds: none for a swing or a weapon without one.
    pub shot: Option<Shot>,
    /// The creature's seconds out of the scene (`paragon_core::game::party::away`) the events have been put back for.
    pub away: f64,
}

impl SwingState {
    /// Puts the clip's events back by the seconds the creature has been out of the scene since last asked: its animation
    /// was not running, so its steps, its reaction, the projectile's load and launch and the blows that fall to it fall that
    /// much later. An arrow already away is the projectile's own, and the command's end, its sub-action's wait, is not the
    /// animation's.
    pub fn wait_for_scene(&mut self, away: f64) {
        let lost = (away - self.away) as f32;
        self.away = away;
        if lost <= 0.0 {
            return;
        }
        for step in &mut self.steps {
            step.0 += lost;
        }
        for react in self.reacts.iter_mut().filter(|r| !r.done) {
            react.at += lost;
        }
        let arrow_away = self.shot.as_ref().is_some_and(|s| s.launched);
        if let Some(shot) = self.shot.as_mut().filter(|s| !s.launched) {
            shot.launch_at += lost;
            if let Some(load) = shot.load_at.as_mut() {
                *load += lost;
            }
        }
        if !arrow_away {
            for impact in self.impacts.iter_mut().filter(|i| !i.done) {
                impact.at += lost;
            }
        }
    }
}

/// One AttackImpact of a swing: when it falls, the hand whose record it raises (none: every hand's, a shot's), and whether it has.
pub struct Impact {
    pub at: f32,
    pub hand: Option<usize>,
    /// Its event's string lacks "|Left" (`CCCreature::SwingIsMainHand` 0x0069E690, [`crate::game::combat::attack::swing::swing_is_main_hand`]): the main
    /// hand's item, not the off hand's, is the blow's weapon for its on-hit events. True where no event names it.
    pub main_hand: bool,
    pub done: bool,
}

/// A ranged attack's projectile, heard (creature_sound's `ProjectileSound`): its prj_base row, when it leaves (Fire's
/// ProjectileFire event), how long it flies, and whether it has left.
pub struct Shot {
    pub row: i32,
    pub launch_at: f32,
    /// The arrow's key among the shooter's (arrows.rs): its first launch time, which a wait for the scene moves on.
    pub key: u32,
    pub seconds: f32,
    pub launched: bool,
    /// The row's flight (the distance it must fly before its static test runs is asked at each sweep: `arrow_sweep_skip`).
    pub flight: Option<crate::game::combat::ability::Flight>,
    /// The arrow in flight once launched, the time of its last step, whether it has reached its aim, and where it was
    /// stopped by a wall or an object (the host draws it stuck there: `ProjectilePhase::Arrived`).
    pub arrow: Option<crate::game::combat::projectile::Flying>,
    pub last: f32,
    pub arrived: bool,
    pub stuck: Option<crate::game::combat::projectile::ArrowStop>,
    /// A miss's fixed destination (`paragon_core::miss_destination`, 0x007E76D0): the arrow flies straight at it, not at the
    /// target, and its impact comes where a wall stops it (DAOLib dev/COMBAT.md:177).
    pub miss: Option<Vec3>,
    /// When the arrow is made and held at the shooter's Prop01 (the shot's ProjectileLoad, 0x007E6F70), and whether it is:
    /// drawn from then (arrows.rs).
    pub load_at: Option<f32>,
    pub held: bool,
    /// What its load writes for its hold (`OnAnimEventProjectileLoad` 0x006B6F60), 0 each before: how far along Prop01's z
    /// it is held (+0x4F0, `Functions::weapon_projectile_offset`) and the effect row placed on it (+0x4AC, the ammunition's
    /// `ITEM_CRUST`), both read by `AttachToHoldNode` (0x007E6F70).
    pub offset: f32,
    pub crust: i32,
    /// The target's hook it sticks to (+0x4A8), picked as its load ends (`projectile_manager::start_hook`, 0x00679B10); none
    /// before, or with no target.
    pub hook: Option<u32>,
}

/// The aim point of an arrow at a target (`CProjectile::GetTargetHookNode` 0x007E6F00 through `GetDestination` 0x007E7120,
/// [`crate::game::cast::get_target_hook_node`]): the target's crust node of the arrow's own hook (`hook`, +0x4A8, 0x007E6F38; none
/// is the 0 the arrow was made with, 0x007E8522) as the host last posed it, else its CrustHook1, which the arrow's hook then
/// becomes for good (0x007E6F4A); with no node, the target's position as it stands (+0x120, 0x007E71AA). None where the
/// target is gone: an arrow keeps no point to fly to.
pub fn arrow_aim_of(world: &World, target: u32, hook: &mut Option<u32>) -> Option<Vec3> {
    let position = world.get(target)?.position;
    let made_with = hook.unwrap_or(0);
    let mut asked = made_with;
    let aim = crate::game::cast::get_destination(world, target, &mut asked, position);
    if asked != made_with {
        *hook = Some(asked);
    }
    Some(aim)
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
/// at 0x007A252D with ignore id -1) it is `sees_point` over [`point_sight_ray`], and a shooter in no area fails it (0x0067C713),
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
    let here = world.get(shooter)?.position;
    let there = match world.get(target) {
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
/// with none) and the scripts' attack time (`SetAttackDuration`, the combat data's +0x64; none or not above 0: not set), the
/// same for a shot and an aimed ability (`CSSubActionHandler::QueueAimFireIfSeen` 0x007A4DD0, from both `ShotPending`
/// 0x007A6490 and `UseAbilityPending` 0x007A83F0). The step's float 3 is the clip's length over the attack time (`FIDIV` at
/// 0x007A4E95), set only for a time above 0 (`JLE` at 0x007A4E7C), with no lower bound. `PlayAnimation` (0x007A4390) applies
/// float 3 only above 0 (`FCOMP` with 0 at 0x007A4485, `JNZ` at 0x007A4490): the step's length over it (`FIDIV` at
/// 0x007A44A3), the attack time. Else the step is the clip's own length at speed 1, so a creature with no Aim clip spends
/// no time on it, whatever time the scripts set.
pub fn aim_step(aim_length: f32, duration: Option<f32>) -> (f32, f32) {
    match duration.filter(|d| *d > 0.0).map(|d| (d, aim_length / d)) {
        Some((d, s)) if s > 0.0 => (d, s),
        _ => (aim_length, 1.0),
    }
}

/// A ranged attacker's shot once in range and the scripts have answered: `Aim` (249) for the scripts' attack time where they
/// set one (SetAttackDuration, for a humanoid) and the creature has the clip, else at its own length; the aim wait,
/// SetAimLoopDuration's seconds (`aim_loop`); then `Fire` (243) at its own length. A creature with no clip for a step
/// spends no time on it, the Aim too whatever the attack time.
/// Stand-in: the impact is made at Fire's ProjectileFire event (else half of it) rather than by an arrow in flight (the
/// weapon's ammunition is not read for its projectile). The arrow is made at the shot's ProjectileLoad event (9), Aim's
/// (played at its speed) or else Fire's, and held at Prop01 until ProjectileFire (0x007E6F70; DAOLib dev/COMBAT.md, "An
/// arrow's flight"). What follows the aim: its loop through the wait, Fire, and Fire's Withdraw, the loop and the Withdraw each
/// a clip's TransitionTo (the animation set's, at 3.0: [`Blend::Transition`]), Fire the step's own play
/// ([`Blend::Usual`]).
pub fn plan_shot(
    now: f32,
    duration: Option<f32>,
    aim_loop: Option<f32>,
    clips: &ShotClips,
    events: &ShotEvents,
) -> ShotPlan {
    // The Aim clip's length, 0 for a creature with none (`CCCreature::AnimationLength` and `AnimationStepLength` of
    // a row with no clip: `AnimBase::GetNodeLengthById` 0x00A5F7A0).
    let (aim_seconds, aim_speed) = aim_step(clips.aim.unwrap_or(0.0), duration);
    let wait = aim_loop.unwrap_or(0.0).max(0.0);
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

/// A blow landed: ATTACK_IMPACT for its hands ([`crate::game::combat::attack::swing::attack_impact`]) and what a landed blow does to the weapons'
/// properties ([`crate::game::items::item_props::landed_blow`]). The hands' results, for the trace.
pub fn strike(
    f: &mut Functions<'_>,
    attacker: u32,
    target: u32,
    blow: &crate::game::combat::attack::combat_data::Swing,
    shot: bool,
) -> Vec<i32> {
    crate::game::combat::attack::swing::attack_impact(f.world, attacker, target, blow);
    crate::game::items::item_props::landed_blow(f, attacker, target, blow, shot);
    blow.hands.iter().map(|h| h.result).collect()
}

/// A swing's impact reactions (event 2, `OnAttackImpactReactionEvent` 0x006AB040), each due at its time into the clip
/// over the clip's speed.
pub fn reactions(events: Option<&SwingEvents>, now: f32, speed: f32) -> Vec<Impact> {
    events.map_or_else(Vec::new, |e| {
        e.reacts
            .iter()
            .map(|&(t, hand)| Impact {
                at: now + t / speed,
                hand: Some(hand),
                main_hand: true,
                done: false,
            })
            .collect()
    })
}

/// How an arrow shows after a frame of its flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArrowSight {
    Flying,
    /// It has stopped or arrived: what it sticks in (none for a wall or a miss), whether it is kept where it is, and the
    /// target's hook it flew to.
    Arrived {
        target: Option<u32>,
        kept: bool,
        hook: u32,
    },
}

/// What the arrows' flight asks of its host: the level's ray, and where to show and sound what happened.
pub trait ArrowsHost {
    /// A line for the script trace.
    fn say(&mut self, line: String);
    /// The level's ray for a projectile from `from` to `to` under `mask` (the world's ray, 0x00648C60): where it met a
    /// shape and what it struck.
    fn arrow_ray(&self, from: Vec3, to: Vec3, mask: u32) -> Option<(Vec3, crate::game::combat::projectile::Struck)>;
    /// An arrow after this frame's step: `before` where it was, `at` where it is, `aim` where it flies to.
    fn seen(&mut self, shooter: u32, shot: &Shot, before: Vec3, at: Vec3, aim: Vec3, sight: ArrowSight);
    /// An arrow met a wall at `at` whose surface has a sound row (0x007E67F0 plays it there).
    fn met_wall(&mut self, shooter: u32, target: u32, row: i32, at: Vec3, surface: i32);
    /// An arrow's flight at `target` is over (`CProjectile::Arrive` 0x007E90B0): its flight sound stops (0x007E9155), and
    /// `ended` is the object it ended on (its +0x4C0: none for a miss's flight or a wall) with the arrow's place, where
    /// that object plays its impact ([`crate::game::effects::projectiles::arrive`]).
    fn arrived(&mut self, shooter: u32, target: u32, row: i32, ended: Option<(u32, Vec3)>);
}

/// The arrows a creature has loosed, each flown a frame (`CProjectile::UpdateFlying` 0x007E9170, stepping by the frame's
/// own dt) and struck with when its impact is due; an arrow whose impact is done and which has arrived or stuck is let
/// go. An arrow flies on whatever became of the command that loosed it.
pub fn fly_arrows(f: &mut Functions<'_>, host: &mut dyn ArrowsHost, away: &mut Vec<ArrowAway>, object: u32, now: f32) {
    for a in away.iter_mut() {
        let target = a.target;
        let shot = &mut a.shot;
        // `CProjectile::Update` (0x007E9630) first begins the cessation of an arrow flown over 1000 m: it flies no more
        // and raises no impact, its flight sound going with it.
        if !shot.arrived
            && shot.stuck.is_none()
            && let Some(arrow) = shot.arrow.filter(|arrow| arrow.flown_too_far())
        {
            shot.arrived = true;
            a.impact.done = true;
            let sight = ArrowSight::Arrived {
                target: None,
                kept: false,
                hook: shot.hook.unwrap_or(1),
            };
            host.seen(object, shot, arrow.at, arrow.at, arrow.at, sight);
            host.arrived(object, target, shot.row, None);
            continue;
        }
        if !shot.arrived
            && shot.stuck.is_none()
            && let Some(mut arrow) = shot.arrow
            && let Some(aim) = shot.miss.or_else(|| arrow_aim_of(f.world, target, &mut shot.hook))
        // 0x007E919D
        {
            // An arrow whose impact is due is brought to its target at once.
            let due = shot.miss.is_none() && now >= a.impact.at;
            let dt = (now - shot.last).max(0.0);
            shot.last = now;
            let skip = crate::game::combat::projectile::arrow_sweep_skip(f, object);
            let mut ray = |p: Vec3, q: Vec3, m: u32| host.arrow_ray(p, q, m);
            let world = &mut *f.world;
            let mut roll = || world.random.crt_rand();
            // A miss flies to its own point and is stopped by anything in its way, its target too.
            let ignored = if shot.miss.is_some() {
                crate::scripting::value::OBJECT_INVALID
            } else {
                target
            };
            let before = arrow.at;
            let (stop, arrived) = match shot.flight.as_ref().filter(|_| !due) {
                Some(flight) => arrow.update(flight, dt, aim, skip, object, ignored, &mut roll, &mut ray),
                None => arrow.finish(
                    aim,
                    Some(skip),
                    shot.flight.map_or(0.0, |f| f.length),
                    object,
                    ignored,
                    &mut roll,
                    &mut ray,
                ),
            };
            shot.arrow = Some(arrow);
            shot.arrived = arrived || due;
            let sight = if stop.is_some() || shot.arrived {
                let (ended_on, kept) = match stop {
                    Some(stop) => (stop.object, true),
                    None if shot.miss.is_some() => (None, true),
                    None => (Some(target), false),
                };
                // It sticks in the object it ended on only where its row stays (`Arrive`'s ImpactTimeout test, 0x007E90FF).
                let stuck_in = ended_on.filter(|&id| {
                    f.data
                        .and_then(|data| crate::game::effects::projectiles::arrive(data, f.world, shot.row, id))
                        .is_some_and(|arrival| arrival.stick)
                });
                ArrowSight::Arrived {
                    target: stuck_in,
                    kept,
                    hook: shot.hook.unwrap_or(1),
                }
            } else {
                ArrowSight::Flying
            };
            host.seen(object, shot, before, arrow.at, aim, sight);
            // A miss that reached its point with nothing in its way strikes nothing: its flight is over all the same.
            if shot.miss.is_some() && arrived && stop.is_none() {
                a.impact.done = true;
                host.arrived(object, target, shot.row, None);
            }
            // A flight that ends raises its impact then (`Arrive`'s first call, 0x007E90B7), not at the time planned for it;
            // a launch that found no arc (0x007E6850) raises none. A shot with no prj_base flight is never flown, so it has
            // none to end.
            if arrived && shot.miss.is_none() && shot.flight.is_some() && !arrow.unreachable() && !a.impact.done {
                a.impact.at = a.impact.at.min(now);
            }
            if let Some(stop) = stop {
                shot.stuck = Some(stop);
                if let Some(surface) = stop.surface {
                    host.met_wall(object, target, shot.row, stop.point, surface);
                }
                if shot.miss.is_none() {
                    crate::game::combat::projectile::block_arrow(&mut a.swing);
                }
                if !a.impact.done {
                    a.impact.at = a.impact.at.min(now);
                }
                host.say(format!(
                    "{now:.2} s: object {object}'s arrow is stopped at {:?} (sits at {:?}) by {:?}, {:.1} m flown",
                    stop.point, stop.stuck, stop.object, arrow.flown
                ));
            }
        }
        if !a.impact.done && now >= a.impact.at {
            a.impact.done = true;
            // The object the arrow ended on (its +0x4C0, 0x007E90B0): what stopped it (0x007E949B: a wall leaves none), else
            // its target, which a miss has cleared (0x007E79C1). It plays the impact, whatever the attack's result.
            let ended_on = match a.shot.stuck {
                Some(stop) => stop.object,
                None if a.shot.miss.is_some() => None,
                None => Some(target),
            };
            let ended = ended_on.zip(a.shot.arrow.map(|arrow| arrow.at));
            host.arrived(object, target, a.shot.row, ended);
            let blow = a.swing.clone();
            let results = strike(f, object, target, &blow, true);
            host.say(format!("{now:.2} s: object {object} strikes {target}: {results:?}"));
        }
    }
    away.retain(|a| !(a.impact.done && (a.shot.arrived || a.shot.stuck.is_some())));
}

#[cfg(test)]
mod tests {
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
    struct Cells {
        ids: Vec<i32>,
        cells: Vec<(i32, &'static str, i32)>,
    }

    impl crate::world::game::Data for Cells {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == SWING_TABLE).then_some(())?;
            self.cells
                .iter()
                .find(|(id, name, _)| *id == row && *name == column)
                .map(|c| c.2)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == SWING_TABLE).then_some(self.ids.len() as i32)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == SWING_TABLE).then_some(())?;
            self.ids.get(usize::try_from(index).ok()?).copied()
        }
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
        let data = Cells {
            ids: vec![0, 2, 5],
            cells: [cells(0, 0, 0, 1), cells(2, 1, 1, 20), cells(5, 1, 1, 50)].concat(),
        };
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
        let data = Cells {
            ids: vec![0, 1, 2, 3],
            cells: vec![
                (1, "WeaponWield", 1),
                (1, "AttackerAnimation", 10),
                (2, "AttackerResult", 1),
                (2, "AttackerAnimation", 20),
                (3, "WeaponWield", 2),
                (3, "AttackerResult", 3),
                (3, "AttackerAnimation", 30),
            ],
        };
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
        let data = Cells {
            ids: vec![0, 1],
            cells: cells(1, 2, 9, 10).to_vec(),
        };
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
        let data = Cells {
            ids: vec![0, 1],
            cells: cells(1, -1, 1, 10).to_vec(),
        };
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
        let health = (7, 3);
        world.get_mut(target).unwrap().properties.insert(health, 10.0);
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
        world.get_mut(target).unwrap().properties.insert(health, 0.0);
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

    #[test]
    fn a_left_impact_belongs_to_the_off_hand() {
        let of = |e: &[(u32, f64, &str)]| SwingEvents::of(e.iter().copied());
        let v1 = of(&[(19, 0.83, " "), (1, 0.97, "|Left")]);
        assert_eq!(v1.impacts, [(0.97, 1, false)]);
        let v3 = of(&[(1, 0.53, "|Left"), (19, 1.07, ""), (1, 1.17, "")]);
        assert_eq!(v3.impacts, [(0.53, 1, false), (1.17, 0, true)]);
        let v6 = of(&[(7, 0.87, ""), (19, 0.9, "|Left")]);
        assert!(v6.impacts.is_empty());
    }

    #[test]
    fn impacts_and_reactions_come_in_time_order_each_with_its_hand() {
        let e = SwingEvents::of([(1, 1.2, ""), (2, 0.87, "|Left"), (2, 0.8, ""), (1, 0.5, "|Left")]);
        assert_eq!(e.impacts, [(0.5, 1, false), (1.2, 0, true)]);
        assert_eq!(e.reacts, [(0.8, 0), (0.87, 1)]);
    }

    /// A creature with only a main-hand record strikes at a plain impact and not at a "|Left" one.
    #[test]
    fn a_hand_with_no_record_strikes_nothing() {
        let swing = crate::game::combat::attack::combat_data::Swing {
            hands: [
                crate::game::combat::attack::combat_data::Hand {
                    result: 1,
                    target: 2,
                    effect: 106,
                },
                crate::game::combat::attack::combat_data::Hand::default(),
            ],
            duration: None,
            aim_loop: None,
            left: false,
        };
        assert_eq!(swing.of_hand(0).hands[0].result, 1);
        assert_eq!(swing.of_hand(1).hands[0].result, 0);
        assert_eq!(swing.of_hand(1).hands[1].result, 0);
    }

    /// A swing's clip does not run while its creature is out of the scene, so its events (the blow, the arrow's launch)
    /// come later by the time spent out, while the command's own end does not move (`CCObject::DispatchAnimationEvents`
    /// 0x0069A600 raises only what the scene's animations gave; DAOLib dev/COMBAT.md, "The impact comes from the animation").
    #[test]
    fn a_swings_events_wait_for_the_creatures_return_and_its_end_does_not() {
        let mut s = SwingState {
            swing: crate::game::combat::attack::combat_data::Swing::default(),
            is_swing: true,
            melee: true,
            reacts: vec![Impact {
                at: 0.5,
                hand: Some(0),
                main_hand: true,
                done: false,
            }],
            impacts: vec![Impact {
                at: 1.0,
                hand: Some(0),
                main_hand: true,
                done: false,
            }],
            until: 2.0,
            steps: vec![(1.5, 7, false, Blend::Usual)],
            aim_wait: None,
            shot: None,
            away: 3.0,
        };
        s.wait_for_scene(4.5);
        assert_eq!((s.impacts[0].at, s.reacts[0].at, s.steps[0].0), (2.5, 2.0, 3.0));
        assert_eq!(s.until, 2.0);
        // Asked again with no more time out, nothing moves.
        s.wait_for_scene(4.5);
        assert_eq!(s.impacts[0].at, 2.5);
    }

    /// A swing's blows fall at their clip events, scaled by the speed the clip plays at, each for its hand and in the clip's
    /// order; a clip whose events cannot be read lands one blow at a fraction of the swing, never none (the blow comes from
    /// the animation's event, `CCCreature::OnAnimationEvent` 0x006C0BF0; DAOLib dev/COMBAT.md, "The impact comes from the
    /// animation").
    #[test]
    fn a_swings_blows_fall_at_their_events_time() {
        let now = 10.0;
        let events = SwingEvents::of([(1, 0.5, "|Left"), (1, 1.0, "")]);
        let blows = swing_impacts(Some(&events), now, 2.0, 1.5);
        let at: Vec<(f32, Option<usize>)> = blows.iter().map(|b| (b.at, b.hand)).collect();
        assert_eq!(at, [(now + 0.25, Some(1)), (now + 0.5, Some(0))]);
        assert!(blows.iter().all(|b| !b.done));
        for unread in [None, Some(&SwingEvents::default())] {
            let blows = swing_impacts(unread, now, 1.0, 1.5);
            assert_eq!(blows.len(), 1);
            assert_eq!(blows[0].at, now + 1.5 * IMPACT_AT);
        }
    }

    /// `QueueAimFireIfSeen` (0x007A4DD0): float 3 is the Aim's length over the attack time (`FIDIV` at 0x007A4E95) with no
    /// lower bound, set only for a time above 0 (`JLE` at 0x007A4E7C); the step then lasts the attack time.
    #[test]
    fn the_aim_step_is_the_attack_time_at_the_clips_length_over_it() {
        assert_eq!(aim_step(1.0, Some(2.0)), (2.0, 0.5));
        assert_eq!(aim_step(1.0, Some(0.5)), (0.5, 2.0));
        assert_eq!(aim_step(1.0, Some(20.0)), (20.0, 0.05));
        for unset in [None, Some(0.0), Some(-1.0)] {
            assert_eq!(aim_step(1.0, unset), (1.0, 1.0), "{unset:?}");
        }
    }

    /// A creature with no Aim clip has an `AnimationLength` of 0 (0x00694E5F), so float 3 is 0, which `PlayAnimation` does
    /// not apply (0x007A4485): the Aim takes no time, whatever the attack time.
    #[test]
    fn with_no_aim_clip_the_aim_step_takes_no_time() {
        for duration in [None, Some(1.5)] {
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
            Some(20.0),
            None,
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
        for duration in [None, Some(1.5)] {
            let plan = plan_shot(now, duration, Some(0.25), &clips, &events);
            assert_eq!(plan.aim_seconds, 0.0, "{duration:?}");
            assert_eq!(plan.aim_speed, 1.0, "{duration:?}");
            assert_eq!(plan.fire_at, now + 0.25, "{duration:?}: the wait, then Fire");
        }
        // With the clip, the attack time is the Aim's.
        let plan = plan_shot(
            now,
            Some(1.5),
            None,
            &ShotClips {
                aim: Some(1.0),
                ..clips
            },
            &events,
        );
        assert_eq!(plan.aim_seconds, 1.5);
        assert_eq!(plan.fire_at, now + 1.5);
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
        let plan = plan_shot(now, Some(2.0), Some(0.5), &clips, &events);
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
        let plan = plan_shot(now, None, None, &clips, &events);
        assert_eq!(plan.load_at, Some(plan.fire_at + 0.1));
        // A creature with no Fire clip fires nothing and has no Withdraw to play.
        let none = ShotClips { fire: None, ..clips };
        let plan = plan_shot(now, None, None, &none, &events);
        assert!(plan.steps.iter().all(|s| s.1 != FIRE && s.1 != WITHDRAW));
        assert_eq!(plan.fire_seconds, 0.0);
    }

    /// `CProjectile::GetTargetHookNode` 0x007E6F00: an arrow aims at the target's node of its own hook (+0x4A8, 0x007E6F38) and,
    /// where the target's model has none, at hook 1 (0x007E6F4A); a target with no nodes is aimed at where it stands.
    #[test]
    fn get_target_hook_node_0x007e6f00_tries_the_projectiles_hook_before_hook_one() {
        let (mut w, area) = crate::test_support::world();
        let target = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 0.0));
        w.get_mut(target).unwrap().creature.crust_nodes =
            vec![(1, Vec3::new(1.0, 2.0, 1.0)), (3, Vec3::new(1.0, 2.0, 1.5))];
        let aim = |mut hook: Option<u32>| (arrow_aim_of(&w, target, &mut hook), hook);
        assert_eq!(aim(Some(3)), (Some(Vec3::new(1.0, 2.0, 1.5)), Some(3)));
        // The arrow keeps hook 1 once its own was not found (0x007E6F4A).
        assert_eq!(
            aim(Some(9)),
            (Some(Vec3::new(1.0, 2.0, 1.0)), Some(1)),
            "no such hook: hook 1"
        );
        assert_eq!(aim(None), (Some(Vec3::new(1.0, 2.0, 1.0)), Some(1)));
        assert_eq!(aim_gone(&w), None);
        // A target with no model posed: its position as it stands (0x007E71AA), the hook left.
        w.get_mut(target).unwrap().creature.crust_nodes.clear();
        let mut hook = Some(3);
        assert_eq!(arrow_aim_of(&w, target, &mut hook), Some(Vec3::new(1.0, 2.0, 0.0)));
        assert_eq!(hook, Some(3));
    }

    /// An arrow whose target is no object has no aim.
    fn aim_gone(w: &World) -> Option<Vec3> {
        arrow_aim_of(w, crate::scripting::value::OBJECT_INVALID, &mut None)
    }

    /// An arrow in flight reads `GetDestination` (0x007E7120) each frame as every projectile does (`UpdateFlying` 0x007E9170):
    /// the hook it fell back to is kept, so a hook the target's model gains later is not gone back to.
    #[test]
    fn an_arrow_keeps_the_hook_its_aim_fell_back_to() {
        let (mut w, area) = crate::test_support::world();
        let target = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 0.0));
        let one = Vec3::new(1.0, 2.0, 1.0);
        w.get_mut(target).unwrap().creature.crust_nodes = vec![(1, one)];
        let mut hook = Some(6);
        assert_eq!(arrow_aim_of(&w, target, &mut hook), Some(one));
        assert_eq!(hook, Some(1));
        w.get_mut(target)
            .unwrap()
            .creature
            .crust_nodes
            .push((6, Vec3::new(1.0, 2.0, 1.5)));
        assert_eq!(arrow_aim_of(&w, target, &mut hook), Some(one));
    }

    /// Fixture: a straight prj_base row at 60 m/s, swept against the level, and its row number.
    const FLOWN: crate::game::combat::ability::Flight = crate::game::combat::ability::Flight {
        initial: 60.0,
        acceleration: 0.0,
        min: 60.0,
        top: 60.0,
        simulation: false,
        mass: 0.0,
        static_collisions: true,
        dynamic_collisions: false,
        length: 0.0,
        width: 0.0,
    };
    const FLOWN_ROW: i32 = 1;

    /// Fixture: an impact planned long after any flight here ends.
    const PLANNED: f32 = 100.0;

    /// What the arrows' flight told its host: each frame's sight and each flight's end; its level's ray meets `stopper`
    /// where a step reaches that x.
    #[derive(Default)]
    struct Told {
        stopper: Option<(f32, crate::game::combat::projectile::Struck)>,
        sights: Vec<ArrowSight>,
        ended: Vec<Option<(u32, Vec3)>>,
    }

    impl ArrowsHost for Told {
        fn say(&mut self, _: String) {}

        fn arrow_ray(&self, from: Vec3, to: Vec3, _: u32) -> Option<(Vec3, crate::game::combat::projectile::Struck)> {
            self.stopper
                .filter(|(x, _)| to.x >= *x)
                .map(|(x, struck)| (Vec3::new(x, from.y, from.z), struck))
        }

        fn seen(&mut self, _: u32, _: &Shot, _: Vec3, _: Vec3, _: Vec3, sight: ArrowSight) {
            self.sights.push(sight);
        }

        fn met_wall(&mut self, _: u32, _: u32, _: i32, _: Vec3, _: i32) {}

        fn arrived(&mut self, _: u32, _: u32, _: i32, ended: Option<(u32, Vec3)>) {
            self.ended.push(ended);
        }
    }

    /// prj_base's ImpactTimeout of every row, and no other cell.
    struct Stays(f32);

    impl crate::world::game::Data for Stays {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }

        fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
            (table == crate::game::combat::ability::PROJECTILES_TABLE && column == "ImpactTimeout").then_some(self.0)
        }

        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// An arrow just loosed from the origin at `target` with the attack's `result`, its impact planned for `impact_at`; a
    /// miss flies at `miss`.
    fn loosed(target: u32, result: i32, impact_at: f32, miss: Option<Vec3>) -> Vec<ArrowAway> {
        use crate::game::combat::attack::combat_data::Hand;
        vec![ArrowAway {
            target,
            swing: crate::game::combat::attack::combat_data::Swing {
                hands: [
                    Hand {
                        result,
                        target,
                        effect: -1,
                    },
                    Hand::RESET,
                ],
                ..Default::default()
            },
            impact: Impact {
                at: impact_at,
                hand: None,
                main_hand: true,
                done: false,
            },
            shot: Shot {
                row: FLOWN_ROW,
                launch_at: 0.9,
                key: 0,
                seconds: 0.0,
                launched: true,
                flight: Some(FLOWN),
                arrow: Some(crate::game::combat::projectile::Flying::new(Vec3::ZERO)),
                last: 0.9,
                arrived: false,
                stuck: None,
                miss,
                load_at: None,
                held: true,
                offset: 0.0,
                crust: 0,
                hook: None,
            },
        }]
    }

    /// The arrows flown a frame of 0.05 s at a time from 1 s until none is left: the time of the last frame.
    fn flown_out(
        w: &mut World,
        data: Option<&dyn crate::world::game::Data>,
        host: &mut Told,
        away: &mut Vec<ArrowAway>,
        shooter: u32,
    ) -> f32 {
        let mut now = 1.0;
        for _ in 0..40 {
            let mut f = Functions::new(&mut *w);
            f.data = data;
            fly_arrows(&mut f, host, away, shooter, now);
            if away.is_empty() {
                return now;
            }
            now += 0.05;
        }
        panic!("the arrow is still away at {now} s");
    }

    /// A shooter at the origin and a target `far` metres along x, in an area.
    fn shooter_and_target(far: f32) -> (World, u32, u32, u32) {
        let mut w = World::default();
        let area = w.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO,
        );
        let shooter = w.add(
            crate::world::state::object::ObjectType::Creature,
            "s",
            "",
            area,
            Vec3::ZERO,
        );
        let target = w.add(
            crate::world::state::object::ObjectType::Creature,
            "t",
            "",
            area,
            Vec3::new(far, 0.0, 0.0),
        );
        (w, area, shooter, target)
    }

    /// `Arrive` (0x007E90B0) raises the impact as the flight ends, with no hit list (`RaiseImpact` with 0 at
    /// 0x007E90B3..0x007E90B7): an arrow that reaches its target before the time planned for its impact strikes then,
    /// and its target, the object it ended on, is told with the arrow's place (the argument pushed at 0x007E9143).
    #[test]
    fn arrive_0x007e90b0_raises_the_impact_as_the_flight_ends() {
        let (mut w, _, shooter, target) = shooter_and_target(5.0);
        let aim = arrow_aim_of(&w, target, &mut None).expect("an aim");
        let mut away = loosed(target, 1, PLANNED, None);
        let mut host = Told::default();
        let ended_at = flown_out(&mut w, None, &mut host, &mut away, shooter);
        assert!(
            ended_at < 2.0,
            "struck at {ended_at} s, long before the planned {PLANNED} s"
        );
        let [Some((on, at))] = host.ended[..] else {
            panic!("one flight's end on an object: {:?}", host.ended);
        };
        assert_eq!(on, target);
        assert!(aim.distance(at) < 0.011, "{at:?} is the arrow's place at {aim:?}");
    }

    /// `Arrive` (0x007E90B0) reads no attack result: an arrow an object stopped (its +0x4C0 that object, 0x007E949B),
    /// blocked as it is (0x007E94AB), has that object play its impact where the arrow sits, not its target.
    #[test]
    fn arrive_0x007e90b0_an_arrow_an_object_stopped_ends_on_that_object() {
        let (mut w, area, shooter, target) = shooter_and_target(30.0);
        let in_the_way = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "",
            area,
            Vec3::new(12.0, 0.0, 0.0),
        );
        let mut away = loosed(target, 1, PLANNED, None);
        let mut host = Told {
            stopper: Some((12.0, crate::game::combat::projectile::Struck::Object(in_the_way))),
            ..Default::default()
        };
        flown_out(&mut w, None, &mut host, &mut away, shooter);
        let [Some((on, at))] = host.ended[..] else {
            panic!("one flight's end on an object: {:?}", host.ended);
        };
        assert_eq!(on, in_the_way);
        assert!(Vec3::new(12.0, 0.0, 0.0).distance(at) < 1e-3, "{at:?}");
    }

    /// `Arrive` (0x007E90B0) with no object at +0x4C0 (the `JZ` 0x007E90E2) still stops the flight sound
    /// (0x007E9149..0x007E9155): a wall leaves no object there, and a miss has cleared its target (0x007E79C1), so each
    /// flight's end is told once, with nothing to sound on.
    #[test]
    fn arrive_0x007e90b0_a_wall_and_a_miss_end_the_flight_on_no_object() {
        let (mut w, _, shooter, target) = shooter_and_target(30.0);
        let mut away = loosed(target, 1, PLANNED, None);
        let mut host = Told {
            stopper: Some((12.0, crate::game::combat::projectile::Struck::Wall { surface: None })),
            ..Default::default()
        };
        flown_out(&mut w, None, &mut host, &mut away, shooter);
        assert_eq!(host.ended, [None], "a wall");
        let mut away = loosed(
            target,
            crate::game::combat::attack::RESULT_MISS,
            f32::INFINITY,
            Some(Vec3::new(5.0, 0.0, 0.0)),
        );
        let mut host = Told::default();
        flown_out(&mut w, None, &mut host, &mut away, shooter);
        assert_eq!(host.ended, [None], "a miss that reached its point");
    }

    /// `Arrive` (0x007E90B0) calls `StickInTarget` only where the row's ImpactTimeout is above 0 (the `JP` at 0x007E90FF):
    /// an arrived arrow of a row that stays is shown stuck in its target, one of a row that does not is shown in nothing.
    #[test]
    fn arrive_0x007e90b0_an_arrow_is_shown_stuck_only_where_its_row_stays() {
        let shown_in = |timeout: f32| {
            let (mut w, _, shooter, target) = shooter_and_target(5.0);
            let mut away = loosed(target, 1, PLANNED, None);
            let mut host = Told::default();
            flown_out(&mut w, Some(&Stays(timeout)), &mut host, &mut away, shooter);
            match host.sights.last() {
                Some(ArrowSight::Arrived { target: stuck_in, .. }) => (*stuck_in, target),
                other => panic!("the last sight is the arrival: {other:?}"),
            }
        };
        let (stuck_in, target) = shown_in(3.0);
        assert_eq!(stuck_in, Some(target));
        let (stuck_in, _) = shown_in(0.0);
        assert_eq!(stuck_in, None);
    }

    /// `CProjectile::Update` (0x007E9630) begins the cessation of an arrow flown over 1000 m before it flies: it is let go
    /// at that frame with no impact, its planned strike never made, and its flight's end told on no object.
    #[test]
    fn update_0x007e9630_an_arrow_flown_over_1000_m_ends_with_no_impact() {
        let (mut w, _, shooter, target) = shooter_and_target(5.0);
        let mut away = loosed(target, 1, 1.0, None);
        if let Some(arrow) = away[0].shot.arrow.as_mut() {
            arrow.flown = crate::game::combat::projectile::LONGEST_FLIGHT + 1.0;
        }
        let mut host = Told::default();
        let mut f = Functions::new(&mut w);
        fly_arrows(&mut f, &mut host, &mut away, shooter, 1.0);
        assert!(away.is_empty(), "let go");
        assert_eq!(host.ended, [None], "no strike tells its target");
        assert!(matches!(
            host.sights[..],
            [ArrowSight::Arrived {
                target: None,
                kept: false,
                ..
            }]
        ));
    }

    /// The compare is strict (0x007E9641): an arrow flown exactly 1000 m is launched and flies its next step; that step
    /// takes it over, and the update after it ends the arrow with no impact.
    #[test]
    fn update_0x007e9630_an_arrow_flown_exactly_1000_m_flies_on() {
        let (mut w, _, shooter, target) = shooter_and_target(50.0);
        let mut away = loosed(target, 1, PLANNED, None);
        if let Some(arrow) = away[0].shot.arrow.as_mut() {
            arrow.flown = crate::game::combat::projectile::LONGEST_FLIGHT;
        }
        let mut host = Told::default();
        for now in [1.0, 1.05] {
            let mut f = Functions::new(&mut w);
            fly_arrows(&mut f, &mut host, &mut away, shooter, now);
        }
        let arrow = away[0].shot.arrow.expect("still away");
        assert!(arrow.at.x > 1.0, "{:?}", arrow.at);
        assert!(host.ended.is_empty());
        let mut f = Functions::new(&mut w);
        fly_arrows(&mut f, &mut host, &mut away, shooter, 1.1);
        assert!(away.is_empty());
        assert_eq!(host.ended, [None]);
    }
}
