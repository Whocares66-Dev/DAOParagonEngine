//! A creature's acting as the exe decides it, with the host's clips and nodes left out: the rules the app's performer
//! (crates/paragon/src/scripting/performer.rs) applies to what it plays. Rows of the animation tables, times, weights,
//! the gates of the evade and the deathblow's follow-up, the walk-or-run tests, the band pass's distance and the idle
//! twitch's gates all take plain values; the app keeps the figure's nodes and the animation player and calls these.
//!
//! The rules were moved from the app as they were; each keeps the reading it was ported from.

use crate::animation::clip_set::Sampling;
use crate::animation::trees::TreeSet;
use crate::game::commands::animation::TABLE_ANIMATIONS;
use crate::game::commands::{
    ATTACK, CommandData, FLAG_RUN, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, START_CONVERSATION, USE_ABILITY,
    USE_OBJECT,
};
use crate::game::swing::AIM;
use crate::game::swing::AIM_LOOP;
use crate::game::swing::FIRE;
use crate::game::swing::WITHDRAW;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::Object;
use std::collections::{HashMap, HashSet};

/// The movement tree's transition clips (movement.anb's Transition node; lib-agent-2, animmove and
/// anim2-move): the stops of a run, `runpausefl` (anim_base 74) and `runpausefr` (75), which play in
/// place as the creature comes to rest, on the foot that is down; the starts of a run, `pauserunf` (84,
/// 0.2 s) and the turned ones, 91 and 87 (right 90, 180) and 92 and 88 (left); and the standing turns,
/// `turnr90` (59) and `turnl90` (61); and `shuffle` (97), the stop a start clip names before its run's foot. The
/// movement controller plays them (movement/walk.rs, movement/transition.rs).
pub const TRANSITIONS: [i32; 10] = [74, 75, 84, 87, 88, 91, 92, 59, 61, 97];

/// The draw and the sheathing of anim_combat: 100 enter, 101 exit, 110, 111 their unarmed ones and 177, 178 their quick ones, which
/// the commands use while the combat state is set (lib-agent-2, sheathe.md, sub-action 48).
pub const DRAWS: [i32; 6] = [
    DRAW_ANIMATION,
    SHEATHE_ANIMATION,
    UNARMED_DRAW_ANIMATION,
    UNARMED_SHEATHE_ANIMATION,
    QUICK_DRAW_ANIMATION,
    QUICK_SHEATHE_ANIMATION,
];

/// The pause's twitches, anim_base rows 640 to 644 (pausetwitch_v1 to v5): one-shot clips the engine
/// picks among at random, not the trees.
pub const TWITCHES: [i32; 5] = [640, 641, 642, 643, 644];

/// anim_combat 108 `equip` and 109 `unequip`: the draw and the sheathe of a creature on the move, the upper body's
/// override clips of its weapon style's overlay tree (lib-agent-2, ANIMATION.md "Drawing", 0x00696B50(row, 0, 3.0)).
pub const UPPER: [i32; 2] = [108, 109];

/// anim_combat's Evade v1 and v2 (rows 181 and 176): the target's block or dodge on a miss. The clip is the weapon style's
/// (`rct_ow_block`, `rct_sw_block`, `rct_tw_block_v2`, `rct_dw_block`, else `rct_ev_v1`; lib-agent-2, anim2hit 3).
pub const EVADE_V1: i32 = 181;
pub const EVADE_V2: i32 = 176;
/// The angle within which a target must face its attacker to evade (0x006AAE20: 30 degrees).
const EVADE_FACING: f32 = 30.0;

/// The overlay animations the scripts ask for with PlayAdditiveAnimation: anim_base 103, the hit's
/// flinch of body and face (humanoid_overlay.anb's `bdmg`, mh_o.rct_odmg_v1, 1.3 s).
pub const OVERLAYS: [i32; 3] = [103, EVADE_V1, EVADE_V2];

/// anim_base's pause.
pub const PAUSE_ROW: i32 = 1;

/// anim_base's Die and Dead (the loop it ends in).
pub const DEATHS: [i32; 2] = [DIE, DEAD];
pub const DIE: i32 = 250;
pub const DEAD: i32 = 3;

/// The attacker's animation where no row of table 102 fits (anim_base 107, Attack v1).
pub const DEATHBLOW_DEFAULT_CAST: i32 = 107;

/// A creature's clips by animation row, as its animation set finds them: the set's trees are one list in an order
/// ([`TreeSet`], the creature's only record of it), which the exe's functions change (`CCCreature::SetCombatTrees` 0x006A7F30,
/// `UpdateWeaponTrees` 0x006A56B0, `ApplyAnimationTree` 0x006B5B30), and with it the clip a row names. A row's clip is kept for
/// the list's arrangement it was found in ([`TreeSet::stamp`]), so the cache cannot answer for an order the list is no longer
/// in; after a change [`ClipCache::arrange`] finds again each row the cache knows, among the clips it has made. The exe's other
/// half of `SetCombatTrees` is the movement controller's combat-speed flag (`SetCombatSpeed`, the controller's +0xF9), kept
/// here as [`ClipCache::combat_trees`]. `N` is the host's handle for a clip, which the rules never look into.
#[derive(Clone, Debug)]
pub struct ClipCache<N> {
    trees: TreeSet,
    rows: HashMap<(i32, u64), (N, f32)>,
    /// Every row ever given or loaded, to find again after the list changes.
    known: HashSet<i32>,
    /// The clips made, by their file (a clip is made once, whatever rows and arrangements ask for it).
    files: HashMap<String, (N, f32)>,
    combat_trees: bool,
}

impl<N> Default for ClipCache<N> {
    fn default() -> Self {
        Self {
            trees: TreeSet::default(),
            rows: HashMap::new(),
            known: HashSet::new(),
            files: HashMap::new(),
            combat_trees: false,
        }
    }
}

impl<N: Copy> ClipCache<N> {
    pub fn new(rows: impl IntoIterator<Item = (i32, (N, f32))>) -> Self {
        let mut cache = Self::default();
        for (row, clip) in rows {
            cache.insert(row, clip);
        }
        cache
    }

    /// The creature's animation set's trees, in their order.
    pub fn trees(&self) -> &TreeSet {
        &self.trees
    }

    /// The list given a figure at its making (its rows are inserted after, for its arrangement).
    pub fn set_trees(&mut self, trees: TreeSet) {
        self.trees = trees;
    }

    /// Whether the combat trees are on: the combat flag `SetCombatTrees` last set (`CCCreature` +0xB29, the controller's +0xF9).
    pub fn combat_trees(&self) -> bool {
        self.combat_trees
    }

    /// The flag alone, set where the trees are already as the exe leaves them (a figure built in its state).
    pub fn set_combat_flag(&mut self, on: bool) {
        self.combat_trees = on;
    }

    /// A change of the list (`change`), after which each row the cache knows that has no clip for the new arrangement takes
    /// the clip of the file `file_of` finds for it in the new list, where that clip has been made; a row whose file has not been
    /// made waits for its first load.
    pub fn arrange(&mut self, change: impl FnOnce(&mut TreeSet), file_of: impl Fn(&TreeSet, i32) -> Option<String>) {
        let before = self.trees.stamp();
        self.learn_files(&file_of);
        change(&mut self.trees);
        if self.trees.stamp() != before {
            self.find_rows(&file_of);
        }
    }

    /// The list replaced by another (a creature's figure drawn again keeps the animation set it had), the rows found again.
    pub fn replace_trees(&mut self, trees: TreeSet, file_of: impl Fn(&TreeSet, i32) -> Option<String>) {
        self.learn_files(&file_of);
        self.trees = trees;
        self.find_rows(&file_of);
    }

    /// The clips the list now gives its known rows, by the files they are of.
    fn learn_files(&mut self, file_of: &impl Fn(&TreeSet, i32) -> Option<String>) {
        let stamp = self.trees.stamp();
        for &row in &self.known {
            if let Some(clip) = self.rows.get(&(row, stamp))
                && let Some(file) = file_of(&self.trees, row)
            {
                self.files.entry(file).or_insert(*clip);
            }
        }
    }

    /// Each known row without a clip for the arrangement now takes the clip of the file the list finds it in, where that has been
    /// made; a row whose file has not been waits for its first load.
    fn find_rows(&mut self, file_of: &impl Fn(&TreeSet, i32) -> Option<String>) {
        let stamp = self.trees.stamp();
        for &row in &self.known {
            if self.rows.contains_key(&(row, stamp)) {
                continue;
            }
            if let Some(clip) = file_of(&self.trees, row).and_then(|file| self.files.get(&file)) {
                self.rows.insert((row, stamp), *clip);
            }
        }
    }

    /// A row's clip in the list's arrangement now.
    pub fn get(&self, row: &i32) -> Option<&(N, f32)> {
        self.rows.get(&(*row, self.trees.stamp()))
    }

    pub fn contains_key(&self, row: &i32) -> bool {
        self.get(row).is_some()
    }

    /// A row's clip for the arrangement now (a row loaded, or given by the host).
    pub fn insert(&mut self, row: i32, clip: (N, f32)) {
        self.insert_for(self.trees.stamp(), row, clip);
    }

    /// A row's clip for an arrangement the list can be in (`TreeSet::stamp`): the figure's build makes each row's clip for the
    /// arrangements a draw, a sheathe and the combat trees put the list in.
    pub fn insert_for(&mut self, stamp: u64, row: i32, clip: (N, f32)) {
        self.known.insert(row);
        self.rows.insert((row, stamp), clip);
    }

    /// A row found for the order now (`load_row`).
    pub fn insert_loaded(&mut self, row: i32, clip: (N, f32)) {
        self.insert(row, clip);
    }

    /// A clip made from a file, for whatever rows find that file.
    pub fn insert_file(&mut self, file: &str, clip: (N, f32)) {
        self.files.insert(file.to_owned(), clip);
    }

    /// The clip made from a file, if it has been.
    pub fn file_clip(&self, file: &str) -> Option<&(N, f32)> {
        self.files.get(file)
    }

    /// The rows of the arrangement now.
    pub fn iter(&self) -> impl Iterator<Item = (&i32, &(N, f32))> {
        let stamp = self.trees.stamp();
        self.rows
            .iter()
            .filter(move |((_, s), _)| *s == stamp)
            .map(|((row, _), clip)| (row, clip))
    }
}

/// Whether the animation table's row has DisableLookAt set (`GdaTables::GetAnimDisableLookAt` 0x005CA660, read by
/// `CCCreature::ResumeLookAt` 0x006A0040): draw and sheathe, the damage and death rows and most reactions. Row 0 is no
/// animation and disables nothing, its row unread (`TEST ESI, ESI; JBE` at 0x005CA66E). The cell is read as a byte by the
/// table's slot +0x2C (`CALL EDX` at 0x005CA69A, column hash 0x7EF3CC0) and any non-zero byte disables it (`TEST AL, AL`
/// at 0x006A0061); a row or column the table lacks leaves the 0 the answer starts at (0x005CA66A).
///
/// Left: the exe reaches its table store through the global at 0x00C1D090 (0x005CA670) and `FindTable` (0x004DF580) loads
/// the worksheet on its first use; here the tables are the host's `Data`.
pub fn disables_look_at(data: &dyn Data, row: i32) -> bool {
    row != 0
        && data
            .m2da_int(TABLE_ANIMATIONS, "DisableLookAt", row, "")
            .is_some_and(|v| v != 0)
}

/// Whether a row's clip loops: the tree node's flag decides (`AnimBase::IsAnimationLooping` 0x00A5E940, asked by 0x00695390),
/// the animation table's Type bit 0 only for a clip no tree has. The two agree on every row of humanoid.anb (lib-agent-2,
/// the review of #385); monster trees were not compared. Row 1, the pause, loops.
pub fn row_loops(data: &dyn Data, row: i32) -> bool {
    row == 1 || row_type_loops(data, row)
}

/// The animation table's Type bit 0 of a row: it loops.
pub fn row_type_loops(data: &dyn Data, row: i32) -> bool {
    data.m2da_int(TABLE_ANIMATIONS, "Type", row, "").unwrap_or(0) & 1 != 0
}

/// A row's TransitionTo (the next clip, AnimBase +0x140 when the creature's trees have the row, 0x00A5FCC0); 0 for none.
pub fn row_transition(data: &dyn Data, row: i32) -> i32 {
    data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", row, "").unwrap_or(0)
}

/// The next animation (AnimBase +0x140, `CCObject::GetNextAnimation` 0x00695700) after a play of `row`, as
/// `AnimBase::SetCurrentAnimation` (0x00A5FCC0) leaves it: a looping row is its own next (`IsAnimationLooping` 0x00A5E940, then
/// the store); a one-shot's next is its TransitionTo where that is not 0 (`SetNextAnimationIfNotLooping` 0x00A5F480, the low
/// word, zero-extended); a one-shot without one leaves the next it found.
pub fn next_animation(next: Option<i32>, row: i32, data: &dyn Data) -> Option<i32> {
    if row_loops(data, row) {
        return Some(row);
    }
    match row_transition(data, row) {
        0 => next,
        to => Some(i32::from(to as u16)), // MOVZX EAX, AX at 0x00A5F49F
    }
}

/// The play call's blend code for a fade over a fifth of the step (the float at 0x00AFF63C).
pub const BLEND_CODE_FIFTH: f32 = -2.0;
/// The play call's blend code for a fade over a twentieth of the step (the float at 0x00AF553C).
pub const BLEND_CODE_TWENTIETH: f32 = -3.0;
/// How near a blend must be to a code for `Animation::BlendLength` to take it as that code (the double at 0x00AE09B0).
const BLEND_CODE_NEAR: f64 = 1.0e-6;

/// `Animation::BlendLength` (0x00694FE0): the fade of a play call whose blend is a code, in whole milliseconds of the step
/// `step_ms`. A code within [`BLEND_CODE_NEAR`] of -2.0 (the double at 0x00AF2660) fades over 0x14 per cent of the step; one
/// within it of -3.0 (the double at 0x00AFEBB0) over 5 per cent (`mov ecx, 0x5` at 0x0069504C); any other code over 0x14 per
/// cent. The per cent is `imul ecx, [esp+4]`, then the signed division by a hundred the exe makes as `imul 0x51EB851F;
/// sar edx, 5` (0x00695015..0x00695029), which truncates toward zero as Rust's does.
pub fn blend_length(step_ms: i32, code: f32) -> i32 {
    let near = |c: f32| (f64::from(code) - f64::from(c)).abs() <= BLEND_CODE_NEAR;
    // `mov ecx, 0x14`, or `mov ecx, 0x5` for -3.0, in `Animation::BlendLength` (0x00694FE0).
    let percent = if !near(BLEND_CODE_FIFTH) && near(BLEND_CODE_TWENTIETH) {
        0x5
    } else {
        0x14
    };
    // The hundred the magic multiply divides by, as 0x14 * 5 (0x00694FE0).
    step_ms.wrapping_mul(percent) / (0x14 * 0x5)
}

/// The length of sub-action 48's clip step: `L - L * 20 / 100` in integer milliseconds.
pub fn stance_step(seconds: f32) -> f32 {
    let ms = (seconds * 1000.0).round() as i32;
    (ms - ms * 20 / 100) as f32 / 1000.0
}

/// anim_combat 100 `enter`, the draw's animation (`DrawOrSheathe` 0x007A26E0: `CMP EBP, 0x64` at 0x007A28EF).
pub const DRAW_ANIMATION: i32 = 100;
/// anim_combat 101 `exit`, the sheathe's animation (`CMP EBP, 0x65` at 0x007A28F9).
pub const SHEATHE_ANIMATION: i32 = 101;
/// anim_combat 177 `quick_enter`, the draw's animation while the combat state is set (`MOV EBP, 0xB1` at 0x007A281C).
pub const QUICK_DRAW_ANIMATION: i32 = 177;
/// anim_combat 178 `quick_exit`, the sheathe's animation while the combat state is set (`MOV EBP, 0xB2` at 0x007A2828).
pub const QUICK_SHEATHE_ANIMATION: i32 = 178;
/// What the unarmed draw is above the draw (`LEA EBX, [EBP + 0xA]` at 0x007A28F4): anim_combat 110 `unarmed_enter`.
pub const UNARMED_OFFSET: i32 = 10;
/// anim_combat 110 `unarmed_enter`, played for a draw the creature has no clip for (0x007A28F4).
pub const UNARMED_DRAW_ANIMATION: i32 = DRAW_ANIMATION + UNARMED_OFFSET;
/// anim_combat 111 `unarmed_exit`, played for a sheathe the creature has no clip for (`MOV EBX, 0x6F` at 0x007A28FE).
pub const UNARMED_SHEATHE_ANIMATION: i32 = 111;

/// Sub-action 48's skip (`DrawOrSheathe` 0x007A26E0, at 0x007A273A): flag 0 of its data set and the combat state 1
/// (`IsInCombat`, 0x006A2580) end it at once.
pub fn stance_skipped(flag0: bool, combat_state: i32) -> bool {
    flag0 && combat_state == 1
}

/// What sub-action 48 does for a change of stance once it is not done at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StanceStep {
    /// The row's clip as sub-action 37 with its flag 3 set (0x007A28B8), then sub-action 5 (0x007A28CB), which drops the creature's
    /// extra animation trees, a list only a command's string 0 fills (ANIMATION.md, "Sub-action 48").
    Clip(i32),
    /// No clip for the row: both hands' drawn bytes are set to the new state at once (`SetWeaponsDrawn`, 0x007A28E8), then the
    /// unarmed row's clip is sub-action 37 (0x007A295E) where the creature has one, else the combat trees follow the new state
    /// (`SetCombatTrees(!drawn)`, 0x007A296D).
    Hands { unarmed: Option<i32> },
}

/// Sub-action 48's change of stance (`DrawOrSheathe` 0x007A26E0): `drawn` the state asked (the draw, row 100, or the sheathe,
/// 101), `combat_state` the creature's (`[[+0xC60]]`, whatever it is but 0 makes the quick rows: 0x007A2815), `has_row`
/// `CCCreature::HasAnimation` (0x00694E70). The unarmed row is only for rows 100 and 101 (0x007A28F2, 0x007A28F4: `EBX` is 0 for 177 and 178; a
/// row 0 is not an animation the trees have, so the creature has none).
pub fn draw_or_sheathe_step(drawn: bool, combat_state: i32, has_row: impl Fn(i32) -> bool) -> StanceStep {
    let base = if drawn { DRAW_ANIMATION } else { SHEATHE_ANIMATION };
    let row = match (combat_state != 0, drawn) {
        (true, true) => QUICK_DRAW_ANIMATION,
        (true, false) => QUICK_SHEATHE_ANIMATION,
        (false, _) => base,
    };
    if has_row(row) {
        return StanceStep::Clip(row);
    }
    let unarmed = match row {
        DRAW_ANIMATION => Some(UNARMED_DRAW_ANIMATION),
        SHEATHE_ANIMATION => Some(UNARMED_SHEATHE_ANIMATION),
        _ => None,
    };
    StanceStep::Hands {
        unarmed: unarmed.filter(|r| has_row(*r)),
    }
}

/// What `CCCreature::Play` (0x006AA7E0) asks 0x006A7F30 for the combat trees with a row: on with the enter rows 100 and 110,
/// off with the exit rows 101 and 111, nothing for any other.
pub fn combat_trees_asked_by(row: i32) -> Option<bool> {
    match row {
        100 | 110 => Some(true),
        101 | 111 => Some(false),
        _ => None,
    }
}

/// A Sheathing command's delay (int 1, ms) in seconds, 0 for none: its wait's (sub-action 36, `Commands::SheathingStart`
/// 0x007429F0), a negative one no time (`SubAction::RemainingMs` 0x007A1AE0 answers 0 for a Length not above 0).
pub fn sheathing_wait(command: &CommandData) -> f32 {
    command.ints.get(1).copied().unwrap_or(0).max(0) as f32 / 1000.0
}

/// A Sheathing command's asked state (int 0 of 0 sheathes, 1 draws, any other toggles), `was` the state now.
pub fn sheathing_drawn(command: &CommandData, was: bool) -> bool {
    match command.ints.first().copied().unwrap_or(0) {
        0 => false,
        1 => true,
        _ => !was,
    }
}

/// The draw or sheathe over the legs (`0x007A4F90` with its overlay set): row 108 or 109 on the upper body.
pub fn overlay_row(drawn: bool) -> i32 {
    if drawn { 108 } else { 109 }
}

/// `CCObject::PlayOverlayAnimation` (0x00696B50): whether a row's clip is played over what the object plays. The clip must
/// be one its tree flags as an override or an additive clip (`AnimBase::GetAnimationState` 0x00A5E8A0 answering 1 or 2: the
/// clip's own flags, not the row's `State` column; 0x00696B67, 0x00696B74), and, unless `force`, its row must not already
/// have weight (`GetWeightById` 0x00A5F810 compared with 0.0 at 0x00696B8E: `weighted` is that weight not 0, a NaN too).
/// A played clip goes on at speed 1 to weight 1 over the caller's blend (the animation base's slot 0x58, 0x00696BC5).
pub fn play_overlay_animation(sampling: Sampling, force: bool, weighted: bool) -> bool {
    matches!(sampling, Sampling::Override | Sampling::Additive) && (force || !weighted)
}

/// `ScriptCommand::PLAYOVERLAYANIMATION` (0x00659300, PlayAdditiveAnimation), on an object found (`GetObjectById`
/// 0x005D5BE0): whether the request goes on to `CCObject::PlayOverlayAnimation` (0x00696B50, [`play_overlay_animation`]).
/// It is declined while the object's playing animation (`GetPlayingAnimation` 0x006956B0, `playing`: 0 for an object with
/// no animation base) has the anim_base `State` 1 (`GetAnimState` 0x005CA710 compared at 0x00659387, `JZ` past the play):
/// a creature lying dying, down or asleep takes no overlay. Any other State, a row without one (-1) too, goes on.
pub fn script_command_play_overlay_animation(data: &dyn Data, playing: i32) -> bool {
    crate::animation::rows::get_anim_state(data, playing) != crate::animation::rows::STATE_LYING
}

/// `CCObject::PlayOverlayAnimation` (0x00696B50) not forced declines a clip whose own layer has weight (0x00696B99: `GetWeightById(row)
/// != 0.0`), whatever the other row does: `drawing` is the draw or sheathe clip under way (its row and the seconds it has run). The
/// layer starts at weight 0 and rises, so a clip that has run any time has weight.
pub fn overlay_blocked(drawing: Option<(i32, f32)>, drawn: bool) -> bool {
    let row = overlay_row(drawn);
    drawing.is_some_and(|(r, seen)| r == row && seen > 0.0)
}

/// The weapon events a draw or sheathing clip has passed: those at or before `seen` seconds into it, after the `fired` already
/// raised (the events are in time order).
pub fn events_due(events: &[(f32, i32)], fired: usize, seen: f32) -> &[(f32, i32)] {
    let rest = events.get(fired..).unwrap_or(&[]);
    let n = rest.iter().take_while(|(at, _)| *at <= seen).count();
    &rest[..n]
}

/// Which hands a swing's row must fit (`CCCreature::GetSwingResults` 0x006A40D0): for a creature whose weapon style is 2 (dual
/// weapons, `GetWeaponStyle` now, whatever it was drawn with) bit 0 if the main hand's blow landed and bit 1 if the off hand's; 3
/// (any row) for every other style.
pub fn swing_hand_mask(weapon_style: i32, landed: [bool; 2]) -> u8 {
    if weapon_style == 2 {
        u8::from(landed[0]) | (u8::from(landed[1]) << 1)
    } else {
        3
    }
}

/// Sub-action 48's skip when the other half of a draw or sheathe is already under way (`CSSubActionHandler::DrawOrSheathe`
/// 0x007A26E0): a draw (row 100) is done at once if the weapons are drawn, or if 108 `equip` has weight (the overlay is drawing);
/// a sheathe (row 101) if they are sheathed, or if 109 `unequip` has weight. `overlay` is the row of the upper-body overlay under
/// way, if any.
pub fn stance_already(draw: bool, weapons_drawn: bool, overlay: Option<i32>) -> bool {
    if draw {
        weapons_drawn || overlay == Some(108)
    } else {
        !weapons_drawn || overlay == Some(109)
    }
}

/// The animation row whose end can take the combat trees away: 109 `unequip` (the 0x6D `FadeOutFinishedAnimation` compares).
pub const UNEQUIP_ROW: i32 = 109;

/// `CCCreature::FadeOutFinishedAnimation` (0x006AA8F0, read whole): a finished animation of row 109 (`unequip`, the `CMP` with
/// 0x6D on `AnimationEvent::GetAnimationId`) on a creature not in combat (`IsInCombat` 0x006A2580: the combat state 1) whose
/// weapons are not drawn (`CCCombatData::WeaponsDrawn`) turns the combat trees off (`SetCombatTrees(0)` 0x006A7F30). Any other
/// row's end, the draw's 108 `equip` among them, leaves the trees as they are.
pub fn finished_animation_ends_stance(row: i32, combat_state: i32, unsheathed: bool) -> bool {
    row == UNEQUIP_ROW && combat_state != 1 && !unsheathed
}

/// The weight a finished row is left at: the 0.0 `CCObject::FadeOutFinishedAnimation` hands `SetWeightById` (the `FLDZ` at
/// 0x00694EB4).
pub const FINISHED_WEIGHT: f32 = 0.0;

/// `CCObject::FadeOutFinishedAnimation` (0x00694E90, the object's slot 0xD0, which Done 0x00696C50 calls for a row its tree
/// flags override or additive): `tween` is the weight tween of the finished row's clip (`AnimationEvent::GetAnimationId`
/// 0x00694C40 names the row). In the exe's order:
/// - the row's weight goes to [`FINISHED_WEIGHT`] at the blend code -1.0 (the float at 0x00AE2E00,
///   [`BLEND_IMMEDIATE`](crate::animation::clip_set::BLEND_IMMEDIATE); `AnimBase::SetWeightById` 0x00A5C840 at 0x00694EBA),
///   so at once, whatever weight it had and whatever fade it was on: there is no fall;
/// - the row's clip is stopped on the animation base (its slot +0x60, `AnimBase::StopAnimationById` 0x00A5D2E0, at
///   0x00694ECB, which is `AnimBase::StopAnimation` 0x00A606B0 of the row's name): the caller's, on its player;
/// - the event is handled: the answer is always true (`MOV AL, 1` at 0x00694ECE), whatever the two calls answered.
///
/// Nothing is played after it: the function makes those two calls on the base and returns, with no play among them.
///
/// Left: both calls find the clip by the row's name (`GdaTables::GetAnimName` 0x005CB720) and do nothing for row 0 or a row
/// with no name (0x00A5C84F, 0x00A5D2EF); Done sends only a row whose clip its tree flags here, so a row with a clip, which
/// the caller holds by its node.
pub fn fade_out_finished_animation(tween: &mut crate::animation::clip_set::WeightTween) -> bool {
    tween.set_weight(FINISHED_WEIGHT, crate::animation::clip_set::BLEND_IMMEDIATE); // CALL 0x00A5C840 at 0x00694EBA
    true
}

/// What `CCObject::OnAnimEventAnimationDone` (0x00696C50) leaves the host to do with the finished clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationDone {
    /// Nothing: the clip loops (`IsAnimationLooping` 0x00695390, the return at 0x00696C71), or it is not the object's
    /// current animation (`GetPlayingAnimation` 0x006956B0, the jump at 0x00696CB2); the event is handled (1).
    Handled,
    /// A clip its tree flags override or additive (`AnimBase::GetAnimationState` 0x00A5E8A0 answering 1 or 2, 0x00696C86 and
    /// 0x00696C93): the object's slot 0xD0 (`FadeOutFinishedAnimation`, [`fade_out_finished_animation`], called at
    /// 0x00696CA0), its answer the event's.
    FadeOut,
    /// A deactivation was pending (+0x421, 0x00696CB6): the object deactivated (slot 0x140 with 0, 0x00696CC7), nothing
    /// played; the root motion's end time and flags cleared ([`AnimationDone::clears_root_motion`]).
    Deactivated,
    /// The next animation (AnimBase +0x140, `GetNextAnimation` 0x00695700) played at speed 1 and the blend 3.0 (the float at
    /// 0x00AE7130, [`Blend::TRANSITION`](crate::game::commands::animation::Blend::TRANSITION); `CCObject::Play` 0x0069B3D0, slot 0xB0,
    /// 0x00696CEB), then the root motion's end time and flags cleared.
    PlayNext,
}

impl AnimationDone {
    /// Whether the animation base's root motion is cleared after (0x00696CF3: +0xE4 = 0; 0x00696D05-0x00696D0B: +0xE8..+0xEA
    /// = 0), the stores of `CCCreature::ClearRootMotionFlags` (0x006A3CD0): for a current clip, deactivated or handed on.
    pub fn clears_root_motion(self) -> bool {
        matches!(self, AnimationDone::Deactivated | AnimationDone::PlayNext)
    }
}

/// `CCObject::OnAnimEventAnimationDone` (0x00696C50): the end of `object`'s clip of animation `row` (the event's clip name made
/// an id, `AnimationEvent::GetAnimationId` 0x00694C40). `looping` is `IsAnimationLooping` (0x00695390) of the row, `sampling`
/// the clip's tree flags (`GetAnimationState` 0x00A5E8A0) and `playing` the object's current animation (`GetPlayingAnimation`
/// 0x006956B0, AnimBase +0x13C). In the exe's order:
/// - a looping clip is handled, nothing done (0x00696C6C);
/// - an override or additive clip is the object's FadeOut (0x00696CA0), whatever it plays now;
/// - a clip that is not the current animation is handled, nothing done (0x00696CB2);
/// - else, a deactivation pending (+0x421), the object is deactivated (slot 0x140 with 0 at 0x00696CC7: a creature's
///   `CCCreature::SetActive` 0x006B5D90, [`World::set_active`](crate::world::World)); with none the host plays the next animation
///   ([`AnimationDone::PlayNext`]); either way the root motion's end time and its three flags are then cleared (0x00696CF3 to
///   0x00696D0B): the no-clip byte (+0xEA) here, [`CreatureData::lunging`](crate::game::combat::CreatureData), the rest the host's.
///
/// The event is handled (`MOV AL, 1` at 0x00696D11) but for the FadeOut, whose answer is always 1 too
/// ([`fade_out_finished_animation`]).
///
/// Left: the second `GetAnimationState` (0x00696C8B) is the `||` compiled, as in `OnAnimEventBlendStart`: the clip's flags
/// are read once (`sampling`).
pub fn on_anim_event_animation_done(
    world: &mut crate::world::World,
    object: u32,
    row: i32,
    looping: bool,
    sampling: Sampling,
    playing: i32,
) -> AnimationDone {
    if looping {
        return AnimationDone::Handled; // 0x00696C6C
    }
    if matches!(sampling, Sampling::Override | Sampling::Additive) {
        return AnimationDone::FadeOut; // CALL EDX (slot 0xD0) at 0x00696CA0
    }
    if row != playing {
        return AnimationDone::Handled; // JNZ 0x00696D0E at 0x00696CB2
    }
    let pending = world.get(object).is_some_and(|o| o.deactivating); // CMP byte [ESI + 0x421] at 0x00696CB6
    if pending {
        world.set_active(object, false); // slot 0x140(0) at 0x00696CC7
    }
    if let Some(o) = world.get_mut(object) {
        o.creature.lunging = false; // the no-clip byte +0xEA, 0x00696D0B
    }
    if pending {
        AnimationDone::Deactivated
    } else {
        AnimationDone::PlayNext
    }
}

/// An override layer (the hit's flinch, row 103) rises linearly from 0 to weight 1 over 0.20 s (blend rate 5.0, `0x00659300` to
/// `0x00696B50`; lib-agent-2, layer2) and then holds the clip's pose on the bones it keys. No fade-out was found in the exe (the sampler
/// `0x00549E30` gives W >= 1 the override alone): the layer is let go when the clip ends, where Done's
/// `FadeOutFinishedAnimation` (0x00694E90, State 1 and 2 rows) takes its weight to 0 at once and stops the clip.
pub const OVERRIDE_WEIGHT: f32 = 1.0;
pub const OVERRIDE_RISE: f32 = 0.20;
/// The equip overlay's (rows 108, 109) rise: they are played at a 3.0 blend, so 1/3 s: a blend is the weight's change a second
/// (`WeightTween::SetLinear` 0x00815130 sets the rate to blend / |target - weight|, `Update` 0x008151F0 takes it up over the time
/// stepped), as for the flinch's 5.0, 0.2 s.
pub const UPPER_RISE: f32 = 1.0 / 3.0;

/// The weight of a layer `t` seconds after it began (`upper`: the equip overlay's rise, else the flinch's): it rises over the blend
/// it was played at and holds to the clip's end.
pub fn layer_weight(t: f32, upper: bool) -> f32 {
    OVERRIDE_WEIGHT * (t / if upper { UPPER_RISE } else { OVERRIDE_RISE }).min(1.0)
}

/// The event id of a clip's BlendStart: a key of this id in the clip's `.evt`, as the shipped draw and sheathe clips carry.
/// `SweepEvents` 0x00815990 would also make id 0xB at the clip's end less the entry's notify time, but only when that time is
/// not negative, and the game never sets one: `ModelAnimationTree::PlayNode` 0x00813D70 and `Entry::RetireIfFinished`
/// 0x00811C70 put it back to -1.0, and its one setter, `SetNotifyTime` 0x008138D0, is reached only through
/// `Object::SetAnimationNodeNotifyTime` 0x00547170 (slot +0x58 of `Object`'s vtable 0x00AF85DC), which nothing calls. So the
/// `.evt` key is the only BlendStart.
pub const EVENT_BLEND_START: i32 = 11;

/// The weight a blend of 3.0 (`CCObject::OnAnimEventBlendStart` 0x00696BD0: `SetWeightById(id, 1e-6, 3.0)`) leaves a layer at.
pub const BLEND_START_WEIGHT: f32 = 1e-6;

/// What a clip's BlendStart does (`CCObject::OnAnimEventBlendStart` 0x00696BD0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendStart {
    /// The row's weight to [`BLEND_START_WEIGHT`] at a 3.0 blend (`SetWeightById` 0x00A5C840 at 0x00696C22); the event is
    /// handled (1).
    Fade,
    /// The object's `OnAnimEventAnimationDone` (slot 0xCC, 0x00696C50, at 0x00696C3B), its answer the event's: the clip is
    /// done there, as at its end (Done hands on only a clip still current).
    Done,
}

/// `CCObject::OnAnimEventBlendStart` (0x00696BD0): a BlendStart of a clip its tree flags override or additive
/// (`AnimBase::GetAnimationState` 0x00A5E8A0 answering 1 or 2, 0x00696BF4 and 0x00696C01) fades it; any other clip's is
/// its Done.
///
/// Left:
/// - the second `GetAnimationState` (0x00696BF9) is the `||` compiled: 0x00A5E8A0 reads nothing the first call changes, so
///   the clip's flags are read once (the caller's `Sampling`);
/// - `SetWeightById` 0x00A5C840 does nothing for row 0 or a row with no name (0x00A5C84F, 0x00A5C86E); a clip whose tree
///   flags it has a row with a name, or `GetAnimationState` answers 0 (0x00A5E8D1);
/// - the answer (1 for a fade at 0x00696C2A, Done's own at 0x00696C3B) goes back to the event's dispatcher alone, and
///   nothing here dispatches a clip's events by answer;
/// - a normal clip's Done at its BlendStart (0x00696C3B) is not applied by the app: its Done rule (`ClipSet`) runs at the
///   main clip's end, and no main clip's `.evt` is swept for a BlendStart (`SweepEvents` 0x00815990); only the draw and
///   sheathe rows' keys are loaded. The same holds a flinch layer's fade back: the app loads no `.evt` for its row.
pub fn on_anim_event_blend_start(sampling: Sampling) -> BlendStart {
    match sampling {
        Sampling::Override | Sampling::Additive => BlendStart::Fade,
        Sampling::Normal => BlendStart::Done,
    }
}

/// A layer's weight `t` seconds after it began as [`layer_weight`] gives it, and once its BlendStart has come (at
/// `blend_start`, seconds from the clip's start; `None` for a clip with none) falling from what it had then at the 3.0 blend's
/// rate, as the rise runs (the rate is the blend a second: `WeightTween::SetLinear` 0x00815130), to [`BLEND_START_WEIGHT`]. Only an override
/// or additive clip fades ([`on_anim_event_blend_start`]); any other clip's BlendStart is its Done.
pub fn layer_weight_fading(t: f32, upper: bool, blend_start: Option<f32>) -> f32 {
    let weight = layer_weight(t, upper);
    match blend_start {
        Some(b) if t >= b => {
            let from = layer_weight(b, upper);
            (from - (t - b) / UPPER_RISE).max(BLEND_START_WEIGHT)
        }
        _ => weight,
    }
}

/// The next of a small generator (xorshift), for the picks the engine makes with rand().
pub fn xorshift(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

/// The last swing a creature picked, which the next pick of the same key does not repeat.
#[derive(Clone, Copy, Debug, Default)]
pub struct SwingPick(Option<(i32, u8, usize)>);

impl SwingPick {
    /// The index of a swing's clip among `n` rows that fit the hands that landed (the engine's picker, 0x00A3AFE0, lib-agent-2
    /// anim2-hits): at random, never the one it last swung for the same key (the merged `result` and the `mask`, the packed
    /// key's two fields) (with more than two, nor the one before it). With one row or none, 0 and nothing kept. `random` is
    /// `rand()`. A creature with nothing kept reads the attacker map's default entry (index 0, key 0, `CombatAnimPicker`
    /// 0x007AAAAF..0x007AAAB2), which no swing's key equals (a result of 0 picks nothing, `CSSubActionHandler::Swing`), so its
    /// first pick is at random.
    pub fn pick(&mut self, n: usize, result: i32, mask: u8, mut random: impl FnMut() -> u32) -> usize {
        if n <= 1 {
            return 0;
        }
        let index = match self.0 {
            Some((r, k, last)) if r == result && k == mask => {
                if n == 2 {
                    (last + 1) % 2
                } else {
                    (last + 1 + random() as usize % (n - 2)) % n
                }
            }
            _ => random() as usize % n,
        };
        self.0 = Some((result, mask, index));
        index
    }

    /// `CombatAnimTable::PickNonRepeating` 0x00A3AFE0: the animation of the row of `table` picked for the key (`result` and
    /// `mask`, [`crate::game::swing::CombatAnimTable::animations_for`]), the index among the key's rows being [`SwingPick::pick`]'s.
    /// A key with one row answers it, and a key with no rows (no list, or an empty one: 0x00A3AFF5, 0x00A3B000, 0x00A3B011)
    /// the table's row 0 ([`crate::game::swing::CombatAnimTable::no_rows_animation`], 0x00A3B0C6); neither draws `random` (the C
    /// runtime's `rand()` 0x008E6A8E) nor changes the pick kept. The swing then plays the answer as any row: its clip where the
    /// creature has one, else Attack v1 (`CCCreature::PlayAttackAnimationRow` 0x006A41A0).
    ///
    /// Left out: the answer `ECDynArray<int>::s_default` for an index past the list (0x00A3B0B6), which no pick reaches (the
    /// index is taken modulo the count at 0x00A3B079, or is 0 with one row).
    pub fn pick_non_repeating(
        &mut self,
        table: &crate::game::swing::CombatAnimTable,
        result: i32,
        mask: u8,
        random: impl FnMut() -> u32,
    ) -> i32 {
        let pool = u32::try_from(result).map_or_else(|_| Vec::new(), |r| table.animations_for(u32::from(mask), r));
        match pool.len() {
            0 => table.no_rows_animation(),
            n => pool[self.pick(n, result, mask, random)],
        }
    }
}

/// The target's evade on a miss (lib-agent-2, anim2hit 3 and cbt-ev, 0x006AAE20): the gate (cbt-ev, "Q3", read at 0x006AAE9E to
/// 0x006AAF4E), after the clip and facing: the target is idle (no command) and the attacker's own queue is empty
/// ([`waiting_commands`]: the command under way is not in it); or its own attack command is in its Swing sub-action (1:
/// `0x0073C7B0`), aimed at this attacker, with a melee weapon, and both its hands' results still 0 or 3 (no result yet, or a
/// miss), which is `swinging_at_attacker`. Never while it walks up (sub-actions 4, 50, 39), turns or uses an ability.
/// `current` is the kind of the target's command under way.
pub fn evade_allowed(current: Option<i32>, attacker_queue: usize, swinging_at_attacker: bool) -> bool {
    match current {
        None => attacker_queue == 0,
        Some(kind) if kind == ATTACK => swinging_at_attacker,
        Some(_) => false,
    }
}

/// The attacker's queue as `PlayMissEvadeReaction` counts it (0x006AAEC6: `Stub::GetDword_0x8` of the list at +0x2CC, the size
/// at +0x2D4): the commands waiting. `StartNextCommand` (0x0073C7D0) pops the head into the command under way, so that one is
/// not in the count, and an attacker mid-attack with nothing queued after it counts 0.
pub fn waiting_commands(world: &World, object: u32) -> usize {
    world.get(object).map_or(0, |o| o.commands.len())
}

/// The target must face the attacker within 30 degrees (0x006AAE20): the way from the target to the attacker, normalised in
/// 3-D (`Vector3::Normalized`, CALL 0x006AAF88: (1, 0, 0) where they stand within a millimetre), against the target's
/// orientation vector (+0x130) by `Vector3::AngleBetween` (CALL 0x006AAF99), which takes both on the ground. More than 30
/// refuses (0x006AAFB4); a NaN does not.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn evade_faces(target: Vec3, attacker: Vec3, orientation: Vec3) -> bool {
    let (Vec3 { x: ax, y: ay, z: az }, Vec3 { x: tx, y: ty, z: tz }) = (attacker, target);
    let to = Vec3::new(ax - tx, ay - ty, az - tz).normalized(); // CALL 0x006AAF88
    !(orientation.angle_between(to) > EVADE_FACING)
}

/// Evade v1 (181) or v2 (176) by the parity of rand() (0x006AAFBA to 0x006AAFD2): 176 on an even draw whatever the
/// creature's clips; only 181's clip was asked for, before (0x006AAEA5).
pub fn evade_row(random: u32) -> i32 {
    if random & 1 == 0 { EVADE_V2 } else { EVADE_V1 }
}

/// The hand-record results that leave a swinging target free to evade (0x006AAF24 to 0x006AAF4E): 0, no result yet, and 3, a
/// miss (`RESULT_MISS`).
const EVADE_FREE_RESULTS: [i32; 2] = [0, crate::game::combat::attack::RESULT_MISS];

/// The add behaviour `QueuePlayAnimation` (0x0073D150) is given (`PUSH 0x2` at 0x006AAFE0): in front, the queue cleared hard
/// first (`ClearAllCommands(1, 0)`).
const EVADE_QUEUE_BEHAVIOUR: i32 = 2;

/// The evade's block as `PlayMissEvadeReaction` (0x006AAE20) fills it: its +4, the command's data int 7, set to 1 (0x006AAFFC),
/// the play's fade at 3.0 ([`crate::game::commands::animation::BLOCK_BLEND_FOLLOW_ON`]).
const EVADE_BLOCK_BLEND: i32 = crate::game::commands::animation::BLOCK_BLEND_FOLLOW_ON;

/// The evade's block's +8, the command's data int 1, as `CommandParameterBlock`'s constructor leaves it (0x0069F68D): a tree
/// kind of 1, which with the block's empty tree name changes no tree (`PlayAnimationStart` 0x00744870, 0x007449B5).
const EVADE_BLOCK_KIND: i32 = crate::animation::trees::APPLY_FIRST;

/// `CCCreature::PlayMissEvadeReaction` (0x006AAE20), for an attacker's hand whose record is a miss (3) on `target`, the
/// caller's (`OnAttackImpactReactionEvent` 0x006AB040) part: the target, a creature found (0x006AAE8F), must have Evade v1's clip
/// (`HasAnimation(0xB5)` 0x006AAEA5: `has_evade`), and then either be idle with the attacker's queue empty
/// ([`waiting_commands`], 0x006AAEC6), or be in its own attack's Swing sub-action (`IsConjuring` 1, 0x006AAEE4: the swing
/// itself, not the side turn attack's clip, sub-action 37, nor a shot's steps) at this attacker (its combat data +4,
/// 0x006AAEFD), with no ranged weapon now (`HasRangedWeapon` 0x006AAF07) and both its hands' records 0 or 3 (`target_attack`,
/// its attack under way). The attacker must have it in striking reach (`InStrikingReach` 0x006A3DC0) and it must face the
/// attacker ([`evade_faces`]). Only then is rand() drawn (`random`), the row picked ([`evade_row`]) and queued as a
/// PlayAnimation in front of a cleared queue (`QueuePlayAnimation` 0x0073D150 with front 1, static 0 and behaviour 2): of the
/// row alone, no loops and no play next (the data's int 2 and flag 4 are not set), fading in at 3.0 (its int 7 of 1), its
/// speed the block's 1.0. The row queued, or none. `f` carries the game's tables, which the ranged weapon and the reach read.
///
/// Left out: the answer in AL (0 for a null event or record or a record's result of 0, else 1), which the one caller
/// (0x006AB040) drops, going straight from its CALL (0x006AB0D2) to its epilogue; and the record's own test for a miss (0x006AAE7C), made where the reaction is raised
/// (`crate::game::swing::carry_out`), with the hand the event names.
pub fn play_miss_evade_reaction(
    f: &mut crate::scripting::commands::Functions<'_>,
    attacker: u32,
    target: u32,
    target_attack: Option<&crate::game::swing::AttackState>,
    has_evade: bool,
    random: impl FnOnce() -> u32,
) -> Option<i32> {
    if !has_evade {
        return None;
    }
    let from = f.world.get(attacker)?.position;
    let o = f
        .world
        .get(target)
        .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)?;
    let (at, orientation, current) = (o.position, o.orientation, o.current.as_ref().map(|c| c.kind));
    let swinging = target_attack.is_some_and(|a| {
        a.target == attacker
            && a.swing.as_ref().is_some_and(|s| {
                s.is_swing
                    && !crate::game::combat::attack::reach::has_ranged_weapon(f, target) // CALL 0x006A2AD0 at 0x006AAF07
                    && s.swing.hands.iter().all(|h| EVADE_FREE_RESULTS.contains(&h.result))
            })
    });
    if !evade_allowed(current, waiting_commands(f.world, attacker), swinging) {
        return None;
    }
    let reach = crate::game::combat::attack::reach::in_striking_reach(f, attacker, target); // CALL 0x006A3DC0 at 0x006AAF5D
    if !reach || !evade_faces(at, from, orientation) {
        return None;
    }
    let row = evade_row(random()); // CALL 0x008E6A8E at 0x006AAFBF
    crate::game::commands::queue::queue_new_command(
        f,
        target,
        CommandData {
            kind: crate::game::commands::PLAY_ANIMATION,
            ints: crate::game::commands::animation::block_ints(row, EVADE_BLOCK_KIND, EVADE_BLOCK_BLEND),
            ..CommandData::default()
        },
        EVADE_QUEUE_BEHAVIOUR,
        true,
    ); // CALL 0x0073D150 at 0x006AB004
    Some(row)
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
pub fn run_flag(command: &CommandData) -> bool {
    match command.kind {
        MOVE_TO_LOCATION => command.flag(FLAG_RUN) || command.ints.first().is_some_and(|r| *r != 0),
        MOVE_TO_OBJECT | MOVE_TO_POINTS => command.flag(FLAG_RUN),
        ATTACK | USE_ABILITY | USE_OBJECT | START_CONVERSATION => true,
        _ => false,
    }
}

/// The limit the walk's start gives `IsLongPath` (0x00A62E00), in metres.
const LONG_PATH_LIMIT: f32 = 2.0;

/// #277: whether a walk runs, as the move update decides it when it starts the walk on a new path
/// (`CSSubActionHandler::MoveUpdate` 0x007A9130, at 0x007A9370..0x007A93D0): `SetMoving(run)` (0x00A639C0: movement
/// state 2, run, else 1, walk) with run = (the sub-action's flag 1, or the creature's combat state, the first dword of
/// its combat data +0xC60, non-zero) and its byte +0xB25 clear and the path long ([`is_long_path`] with 2.0). In combat the
/// speed is the combat one whichever (`Mover::GetSpeed` 0x00A63120 takes Game_CbtSpeed for states 1 and 2 once the
/// combat trees are on, 0x00A631D0 from 0x006A7F30), which the stance's walk and run both are here.
/// `start` and `goal` are the walk's ends the path holds (`MovementPath::SetStart`, `SetGoal`).
/// Byte +0xB25 is the controller's +0xF5, written only by its constructor, so it never blocks a run (DAOLib dc0d73b).
pub fn runs<P: Copy + Into<Vec3>>(flag: bool, fighting: bool, start: Vec3, goal: Vec3, path: &[P]) -> bool {
    (flag || fighting) && is_long_path(start, goal, path, LONG_PATH_LIMIT)
}

/// `MovementPath::IsLongPath` (0x00A62E00, `limit`; the creature's MovementPath at [creature+0xA40], ID 33580; DAOLib
/// PATHFINDING.md): 5 waypoints or more is long; under 2 is not; else the path's stored start (+0x60, `SetStart` 0x00A62990, the walk's own start) more than `limit` from its stored goal (+0x30, `SetGoal` 0x00A629C0)
/// on the ground (`MOVAPS` of +0x60 and +0x30 at 0x00A62E50, not the first and last waypoints), or the squares of
/// the waypoint legs' ground lengths summed past limit squared (sic: the squares summed, 0x00A62EA8..0x00A62F16), each leg
/// added and tested in turn.
pub fn is_long_path<P: Copy + Into<Vec3>>(start: Vec3, goal: Vec3, path: &[P], limit: f32) -> bool {
    let n = path.len();
    if n >= 5 {
        return true;
    }
    if n < 2 {
        return false;
    }
    let flat = |a: Vec3, b: Vec3| {
        let (dx, dy) = (a.x - b.x, a.y - b.y);
        dx * dx + dy * dy
    };
    let limit = limit * limit;
    if flat(start, goal) > limit {
        return true;
    }
    let mut sum = 0.0;
    for leg in path.windows(2) {
        sum += flat(leg[0].into(), leg[1].into());
        if sum > limit {
            return true;
        }
    }
    false
}

/// The band distance's factor for a creature's size over a man's (0x006170F0: [0x00C33B10] = 1.8848, DAOLib dev/
/// PARTY.md): x1.5 under 0.7, x0.5 over 2, none for no size.
pub fn size_factor(size: f32) -> f32 {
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

/// The LodManager's countdown (`LodManager::Update` 0x00619060: the float it takes dt off at each call, due when it falls
/// below 0, then reloaded from `_s_reclassifyIntervalSeconds` 0x00B03C10, a third of a second, [`crate::rendering::lod_band::BAND_PERIOD`]).
/// Not due, the exe only classifies distances in its time slice. The timer is asked for at once by writing -1
/// ([`BandCountdown::ask`]: `CCObject::SetActive(1)` 0x00698DD5, `CCParty::Add` 0x00637786, `AddNonPartyFollower` 0x00634378,
/// `GameMode::Enter` 0x00694B99; each a float store of -1.0, the double at 0x00AE2E00). It starts at 0.0 (the constructor 0x00618CC0, `FSTP [+0x24]` at 0x00618D18), due on the first call that takes time.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BandCountdown(f32);

impl BandCountdown {
    /// One `LodManager::Update` call with `dt` seconds: whether the pass is due now (the timer then reloads).
    pub fn update(&mut self, dt: f32) -> bool {
        self.0 -= dt;
        if self.0 < 0.0 {
            self.0 = crate::rendering::lod_band::BAND_PERIOD;
            return true;
        }
        false
    }

    /// The pass runs at the next update: the timer is written -1.
    pub fn ask(&mut self) {
        self.0 = -1.0;
    }
}

/// The point the band pass measures from: the area's ChunkManager's +0x550 (`LodManager::UpdateOrigin` 0x006170B0 reads it
/// when a pass is due). In explore and combat it is the explore controller's focus (ctl+0xC0), which `ChunkManager::Update`
/// 0x005CA1B0 copies from the active viewer inside the module's update; `GameMode::Update` 0x00694640 runs the camera
/// (slot 0x58, which sets this frame's focus), then `LodManager::Update`, then the module's update. So a pass reads the focus
/// the previous frame's copy left: call [`ChunkOrigin::point`] for the pass, then [`ChunkOrigin::copy_focus`] with this
/// frame's focus. A conversation's camera and a cutscene's LOD position are written to the same place by their own writers
/// (0x0068D4B0, 0x007D3A10) and the host keeps them apart.
/// `_s_viewerJumpDistanceSquared` (0x00AFFDF0), the double compared at 0x005CA329.
const JUMP_DISTANCE_SQUARED: f64 = 900.0;

/// The ChunkManager's stream point (+0x550) as its viewer feeds it. The game has one viewer: the explore controller's (+0xB0,
/// its record built only by `CameraControllerExplore::CameraControllerExplore` 0x0076F890, which
/// `GameModeController::Initialize` 0x00641870 makes once). `SyncZoomToScene` 0x0076FD70 and `SnapToTarget`
/// 0x0076FCE0 register it with the current area's manager (`ChunkManager::SetViewer` 0x005C97F0), the former marking it
/// active (ctl+0xD0, the viewer's +0x20, 0x0076FDB8), and `ChunkManager::Update` 0x005CA1B0 copies the first active
/// viewer's point (its +0x10, ctl+0xC0, the focus): [`ChunkOrigin::copy_focus`] is that copy, so the registration has no
/// state of its own here. SetViewer's own jump test (0x005C9877, the same 30 m as Update's) never fires: the list is emptied
/// (0x005C98DB) before the viewer is pushed (0x005C98E6), so it only ever holds that one viewer, and the test measures it
/// against itself, or is skipped on a new area's empty list.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChunkOrigin(Option<Vec3>);

impl ChunkOrigin {
    /// The module update's copy of the controller's focus. Returns whether the viewer jumped: in explore (`explore`, game mode
    /// 0, 0x005D5E70), the new point more than 30 m (900 squared, the double at 0x00AFFDF0, 3-D `DistanceSquared` 0x0045B080)
    /// from the old one, which sets the ChunkManager's jump state (0x005CA339..0x005CA351). The state pauses the game
    /// (`SetPaused(1)`), forces one `LodManager::Update` of 1000 s with a 1 ms classify budget (`_DAT_00C33C80` = 1) and ends,
    /// budget back to 0 and the pause let go, once no room is pending to load and the LodManager's pending byte (+0x15c) is 0
    /// (0x005CA4C1..0x005CA51B). Paragon loads an area's rooms whole and the pending byte is never set here
    /// ([`LodManager::update`]), so the state ends in the same call that began it: the pause lasts no frame and the one
    /// thing left is the forced pass ([`LodManager::update`] with [`ChunkOrigin::JUMP_BUDGET_MS`]). A first copy has no old point to jump from.
    pub fn copy_focus(&mut self, focus: Vec3, explore: bool) -> bool {
        let old = self.0.replace(focus);
        explore
            && old.is_some_and(|o| {
                let d = o.distance_squared(focus);
                f64::from(d) > JUMP_DISTANCE_SQUARED
            })
    }

    /// The classify budget the jump's forced pass runs under (`_DAT_00C33C80` := 1, 0x005CA347), in milliseconds; 0 outside it.
    pub const JUMP_BUDGET_MS: u32 = 1;

    /// What the next pass measures from; `None` before any copy.
    pub fn point(&self) -> Option<Vec3> {
        self.0
    }
}

/// The band distance of an object not measured (`LodManager::BandDistance` 0x006170F0's start, the float 1000.0 at
/// 0x00ADDCB0): one in no area or another area than the controlled creature's, or with no model. It is returned as it is,
/// no factor on it (the jumps to 0x00617257).
pub const UNMEASURED_BAND_DISTANCE: f32 = 1000.0;

/// The factor on a dead creature's band distance where it is not an active party member (the double 1.2 at 0x00AFEBC0,
/// 0x00617229): a double, so the float distance is multiplied by 1.2 as a double has it and the product stored as a float
/// (`FMUL double ptr`, `FSTP float ptr` 0x0061722F), which is not always the float product by the float 1.2.
pub const DEAD_BAND_FACTOR: f64 = 1.2;

/// `LodManager::BandDistance` 0x006170F0, an object's distance for the band pass from the pass's point `eye`
/// ([`update_origin`]), `model` where its model is drawn (the model holder's slot 0x60 on +0x70 and `AnimBase::GetPosition`
/// 0x00A5D9B0; `None` for no model):
/// - [`UNMEASURED_BAND_DISTANCE`] for an object in no area (+0x254 -1, 0x0061711A), in another area than the controlled
///   creature's (`CCPlayer::GetControlledCreatureAreaId` 0x0069D320, 0x0061713A) or with no model (0x0061714D).
/// - Else the 3-D distance to the model (`Vector4f::Distance` 0x004519D0). A creature's (slot 0x10) is then scaled by its
///   size ([`size_factor`] of `size`, its appearance's, 0 for none known: [creature +0x7B0] +0x68), and by
///   [`DEAD_BAND_FACTOR`] where it is dead (slot 0x1D0) and not an active party member (`CCCreature::IsActivePartyMember`
///   0x006A2CE0, 0x0061721C: a follower left in the pool but not in the party gets it). A door's (`door`: a placeable,
///   slot 0x24, whose BaseType +0x638 is 1) is halved (0x00617240).
///
/// Not ported, as play does not reach them: the manager's own factor on the distance (+0x20, skipped where +0x29 is set,
/// 0x00617176) is the 1.0 the constructor stores (`FLD1`, 0x00618D0D) and nothing writes it after; the force argument that
/// skips the area tests (0x006170F9) is 0 from both ported callers (`RebuildBands` 0x00618E76, `UpdateObjectBand`
/// 0x00618AB3; `BandOfObject` 0x006173C0, the third, is not ported); and the world always has its player (0x0061712D).
pub fn band_distance(world: &World, id: u32, eye: Vec3, model: Option<Vec3>, size: f32, door: bool) -> f32 {
    let Some(o) = world.get(id) else {
        return UNMEASURED_BAND_DISTANCE;
    };
    if o.area == crate::scripting::value::OBJECT_INVALID || o.area != crate::game::party::player::controlled_area(world)
    {
        return UNMEASURED_BAND_DISTANCE;
    }
    let Some(model) = model else {
        return UNMEASURED_BAND_DISTANCE;
    };
    let mut d = eye.distance(model);
    if o.kind == crate::world::state::object::ObjectType::Creature {
        d *= size_factor(size);
        if world.creature_dead(id) && !crate::game::party::membership::is_active_party_member(world, id) {
            d = (f64::from(d) * DEAD_BAND_FACTOR) as f32;
        }
    }
    if door {
        d *= 0.5;
    }
    d
}

/// What an object adds to a band's tally (`CCObject` +0x244): 1.0, the `FLD1` the constructor stores (`CCObject::CCObject`
/// 0x00699670, at 0x00699A8F); only the copy constructor writes it after (0x00751959, the source's value).
pub const OBJECT_BAND_COST: f32 = 1.0;

/// Each of bands 0 to 2's cap on its tally (`LodBand` +8, `SetBandEdge` 0x00616FF0's third argument), the same in every mode
/// (`GameMode::SetLodBandEdges` 0x006942E0, `GameModeCutscene::SetLodBandEdges` 0x00691E70): the float 10.0 at 0x00AE72F8
/// for bands 0 and 2, 0 for band 1 (`FLDZ` at 0x006942FC and 0x00691E92). Band 3 has none (0x00618528).
pub const BAND_CAP: [f32; 3] = [10.0, 0.0, 10.0];

/// The outermost band, which has no cap: the band `UpdateObjectBand` (0x00618A90) puts an object beyond band 2's outer edge
/// in (`PutInBand(.., 3, ..)`), and the one `PutInBand` (0x006184E0) takes any object in (`CMP EBX, 0x3` at 0x00618528).
pub const FAR_BAND: i32 = 3;

/// What a band pass needs of the frame.
#[derive(Clone, Copy, Debug)]
pub struct PassContext {
    /// Game mode 0 (`GetGameMode` == 0, `UpdateObjectBand` 0x00618A90).
    pub explore: bool,
    /// The cutscene's band edges (0x00616FF0).
    pub cutscene: bool,
    /// The frame's real seconds and game seconds, for the fades `PutInBand` starts.
    pub dt: f32,
    pub game_dt: f32,
}

/// One object of the band pass as `RebuildBands` 0x00618DC0 meets it: its `BandDistance` ([`band_distance`]) and its LOD
/// class (`CCObject` +0x240: 0 a party member, 2 as constructed, 1 once removed from the party or given an appearance:
/// `CCObject::CCObject` 0x00699AB2, `CCParty::Add` 0x00637760, `CCParty::Remove` 0x0063791A,
/// `CCCreature::SetAppearance` 0x006C1551).
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub id: u32,
    pub distance: f32,
    pub class: usize,
}

/// The LodManager (`g_lodManager` 0x00C33B20) as the band pass uses it: the countdown, and the three queues (`+0x2C`, 16 bytes
/// apart, one per LOD class) of (object, distance) that `UpdateObjectBand` fills and `ClassifyDistancesTimed` empties.
/// The enable byte at +0x28 gates the rebuild; the constructor sets it (0x00618D1F) and nothing else in the exe writes it
/// (no reference to 0x00C33B48, none in the class's code), so it is always on and is not modelled. Each band's tally of the
/// objects put in it this pass (`LodBand` +0xC) holds it to its cap ([`LodManager::put_in_band`]). The bands' maps of
/// acquired objects (`LodBand` +0x1C, their cost +0x10, `LodBand::Add` 0x00618950), which `RebuildBands`' first loop
/// measures again and `LodBand::EvictOverBudget` 0x00618370 trims, are the model loader's and are not modelled.
#[derive(Debug, Clone, Default)]
pub struct LodManager {
    countdown: BandCountdown,
    queues: [Vec<(u32, f32)>; 3],
    /// Bands 0 to 3's tallies (`LodBand` +0xC, the bands 0x3C apart from `g_lodManager` +0x5C), zeroed at each rebuild.
    tallies: [f32; 4],
}

/// `LodManager::UpdateOrigin` 0x006170B0: the point a due pass measures from, the controlled creature's area's layout
/// point (`[area +0x658] + 0x550`, [`World::layout_origin`](crate::world::World::layout_origin)). None, and no rebuild, where there
/// is no controlled creature's area (`GetControlledCreatureArea` 0x005D6B30 null, the JZ at 0x006170C3) or it has no
/// layout (+0x658 null, the JZ at 0x006170CD).
pub fn update_origin(world: &crate::world::World) -> Option<Vec3> {
    crate::game::party::selection::get_controlled_creature_area(world)?;
    world.layout_origin
}

impl LodManager {
    /// The timer written -1: the next update's pass is due ([`BandCountdown::ask`]).
    pub fn ask(&mut self) {
        self.countdown.ask();
    }

    /// `LodManager::Update` 0x00619060 with `dt` seconds. When the countdown is due it reloads, and if `candidates` (the host's
    /// `UpdateOrigin` 0x006170B0 and `BandDistance` over the list of scene-controlled objects; `None` when the controlled
    /// creature has no area layout) gives them, rebuilds the queues from them; then `ClassifyDistancesTimed` runs either way.
    /// `budget_ms` is its time cap (+0x160, 0 for none) read against `clock`, real milliseconds (`GetTickCount`). Returns
    /// whether the pass was due. What the exe's not-due path adds (a 10 ms slice over each object's slot 0x14c, the
    /// model's LOD loading, and the pending byte +0x15c it sets while a model's LOD slot is loading) is the model loader's
    /// pump and has no counterpart here: Paragon's figures have every level built, so the byte stays 0.
    pub fn update(
        &mut self,
        world: &mut World,
        dt: f32,
        cx: PassContext,
        candidates: impl FnOnce(&World) -> Option<Vec<Candidate>>,
        budget_ms: u32,
        clock: &mut dyn FnMut() -> u64,
    ) -> bool {
        let due = self.countdown.update(dt);
        if due && let Some(list) = candidates(world) {
            self.rebuild_bands(world, &list, cx);
        }
        self.classify_distances_timed(world, cx, budget_ms, clock);
        due
    }

    /// `RebuildBands` 0x00618DC0 after its per-band tally: the queues cleared, each object through `UpdateObjectBand`
    /// 0x00618A90, and each queue sorted by distance ascending (`LodLess`: `a.second < b.second`; ties keep the list's order
    /// here, which the exe's introsort leaves unspecified).
    fn rebuild_bands(&mut self, world: &mut World, list: &[Candidate], cx: PassContext) {
        // Each of the four bands' tally (and count) zeroed first (0x00616F80 on each band, CALL at 0x00618DD9).
        self.tallies = [0.0; 4];
        for q in &mut self.queues {
            q.clear();
        }
        let (_, mid) = crate::rendering::lod_band::band_edges(cx.cutscene);
        for c in list {
            if world.get(c.id).is_none() {
                continue;
            }
            if c.distance > mid + crate::rendering::lod_band::BAND_HYSTERESIS {
                self.put_in_band(world, c.id, c.distance, FAR_BAND, cx);
            } else if c.class == 0 && cx.explore {
                self.put_in_band(world, c.id, c.distance, 0, cx);
            } else {
                self.queues[c.class.min(2)].push((c.id, c.distance));
            }
        }
        for q in &mut self.queues {
            q.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
    }

    /// `ClassifyDistancesTimed` 0x00618F80: each queue in turn, each entry through `BandOfDistance` 0x00618B60 (the band by its
    /// distance and the model's band, then `PutInBand`), the processed ones removed; with a budget the tick count is read
    /// after each entry and the work stops, there and in the queues after it, once more than `budget_ms` have passed since
    /// the call began. What is left waits for the next update.
    pub fn classify_distances_timed(
        &mut self,
        world: &mut World,
        cx: PassContext,
        budget_ms: u32,
        clock: &mut dyn FnMut() -> u64,
    ) {
        let start = clock();
        let mut stopped = false;
        for q in 0..3 {
            if stopped {
                return;
            }
            let mut done = 0;
            for i in 0..self.queues[q].len() {
                if stopped {
                    break;
                }
                let (id, distance) = self.queues[q][i];
                if world.get(id).is_some() {
                    let band = crate::rendering::lod_band::band_of(
                        distance,
                        crate::rendering::lod_band::band(world, id),
                        cx.cutscene,
                    );
                    self.put_in_band(world, id, distance, band, cx);
                }
                done += 1;
                if budget_ms != 0 {
                    stopped = clock().saturating_sub(start) > u64::from(budget_ms);
                }
            }
            self.queues[q].drain(..done);
        }
    }

    /// `LodManager::PutInBand` 0x006184E0 for one object, given its `BandDistance` and the band chosen. The object's cost
    /// ([`OBJECT_BAND_COST`]) is added to the band's tally; band 3 takes it whatever its tally, and a band of 0 to 2 takes
    /// it while the tally is at most its cap ([`BAND_CAP`], 0x0061856D), else the tally is put back and the next band is
    /// tried (0x00618572-0x00618587). So a pass puts at most 10 objects in band 0, none in band 1 and 10 in band 2, the
    /// rest further out. (Before the test, a tally over the cap less the acquired objects' cost trims those
    /// (`LodBand::EvictOverBudget` 0x00618370), which is the model loader's and changes no tally.)
    ///
    /// Then a creature has the band stored (slot 0x144, [`crate::rendering::lod_band::set_band`]), and the object is shown or hidden by
    /// the distance, unless it is bound to the dialogue or cutscene running (`IsObjectInDialogOrCutscene`): a hidden one
    /// fades out of the scene and raises no animation event ([`crate::world::objects::scene::set_visible`]). `cx.dt` is the frame's real
    /// seconds, `cx.game_dt` its game seconds.
    pub fn put_in_band(&mut self, world: &mut World, id: u32, distance: f32, band: i32, cx: PassContext) {
        let mut band = band;
        loop {
            let i = band as usize;
            let before = self.tallies[i];
            self.tallies[i] = OBJECT_BAND_COST + before;
            if band == FAR_BAND || self.tallies[i] <= BAND_CAP[i] {
                break;
            }
            self.tallies[i] = before;
            band += 1;
        }
        if world
            .get(id)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        {
            crate::rendering::lod_band::set_band(world, id, Some(band));
        }
        if world.get(id).is_some_and(|o| o.active) && !world.object_in_dialog_or_cutscene(id) {
            let shown = crate::world::objects::scene::shown_at(world, id, distance);
            crate::world::objects::scene::set_visible(world, id, shown, cx.dt, cx.game_dt);
        }
    }

    /// The entries still waiting, by class.
    pub fn waiting(&self) -> [usize; 3] {
        [self.queues[0].len(), self.queues[1].len(), self.queues[2].len()]
    }
}

/// Whether `SetCombatTrees` plays the current animation again after reordering (0x006A82DA): the name of the tree its clip is
/// found in (`AnimBase::GetClipRootTreeName` 0x00A5F440, none read as empty) differs, without case, from before.
pub fn combat_trees_replay(before: Option<&str>, after: Option<&str>) -> bool {
    !before.unwrap_or("").eq_ignore_ascii_case(after.unwrap_or(""))
}

/// The blend rate `SetCombatTrees` replays the current animation at (`Play(anim, 1.0, 2.5, 1)`: the float at 0x00B03B08 loaded at
/// 0x006A82DC, the call at 0x006A8301).
pub const COMBAT_TREES_REPLAY_BLEND: f32 = 2.5;

/// What `SetWeaponState` (0x007A4F90) is asked: a mode of 0 does nothing (0x007A4FBD), 2 sheathes and any other draws (0x007A4FC8).
/// The weapons wanted drawn, or none for the mode that does nothing.
pub fn weapon_state_wanted(mode: i32) -> Option<bool> {
    // `SetWeaponState` (0x007A4F90): the mode is tested for 0 (0x007A4FBD) and compared with 2 (0x007A4FC3).
    (mode != 0).then_some(mode != 2)
}

/// `SetWeaponState` with the weapons already as asked (0x007A4FDD taken): the combat flag (`CCCreature` +0xB29) already
/// `wanted` returns (0x007A509F), a weapon set record that is not `s_weaponSetNone` returns (0x007A50CC); otherwise
/// `SetCombatTrees(wanted)`: the argument, none if it makes no call.
pub fn as_asked_trees(combat_flag: bool, wanted: bool, has_weapon_set: bool) -> Option<bool> {
    (combat_flag != wanted && !has_weapon_set).then_some(wanted)
}

/// What `SetWeaponState`'s overlay path (0x007A4F90 with its overlay set, weapons not as asked) leaves the combat trees:
/// the argument of the last `SetCombatTrees` it makes, none if it makes none. With no animation for the draw or sheathe row
/// (`HasAnimation` false, 0x007A5002) the trees follow `wanted`; whether the overlay clip played or was declined inside
/// `PlayOverlayAnimation` changes nothing here. Then, unless in combat (`IsInCombat`, 0x007A502E) or sheathing (0x007A5036),
/// `SetCombatTrees(1)`.
pub fn overlay_path_trees(has_clip: bool, in_combat: bool, wanted: bool) -> Option<bool> {
    let after_clip = (!has_clip).then_some(wanted);
    if !in_combat && wanted { Some(true) } else { after_clip }
}

/// Which tree a row's clip comes from: the creature's own set's (one list, [`TreeSet`]), or the effect creator's lent override tree.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tree {
    Own,
    Lent,
}

/// The rows a creature about to begin a command must have clips for, first of each chain the exe's sub-action follows (a
/// PlayAnimation's row; an ability's conjure and cast rows, its CastAnim, the talents' `sw_tal_*` among them, which the
/// creature's load does not preload: #304's hurlocks stood still through Shield Bash and Assault).
pub fn start_rows(data: &dyn Data, play_animation: bool, first: i32) -> Vec<i32> {
    if play_animation {
        vec![first]
    } else {
        crate::game::combat::ability::AbilityRow::read(data, first)
            .map(|r| vec![r.conjure_anim, r.cast_anim])
            .unwrap_or_default()
    }
}

/// The lengths in milliseconds of the clips of a death's row and what its `TransitionTo`s lead on to (up to six rows), for
/// `AnimationStepLength` (0x006957A0, the sub-action's timer at 0x007AB1D4): `seconds` is a row's clip length, none for a row the
/// creature has no clip for.
pub fn death_chain_lengths(
    data: &dyn Data,
    shown: i32,
    mut seconds: impl FnMut(i32) -> Option<f32>,
) -> HashMap<i32, i32> {
    let mut lengths = HashMap::new();
    let mut at = shown;
    for _ in 0..6 {
        if let Some(seconds) = seconds(at) {
            lengths.insert(at, (seconds * 1000.0) as i32);
        }
        at = row_transition(data, at);
        if at <= 0 {
            break;
        }
    }
    lengths
}

/// A death clip's hand-over: its row's TransitionTo, the dead loop (3) where there is none. Not Done's own: a death row is State 1,
/// which 0x00696C50 sends to FadeOutFinishedAnimation (0x006AA8F0, 0x00694E90: weight 0, the clip stopped, nothing played). The dead
/// loop comes from the ExecuteEffect sub-action (`(3, 1.0, -2.0, loop)` at 0x007AB368, DAOLib COMBAT.md).
/// INFERRED: the hand over's blend is 3.0 (1/3 s) as Done's; the sub-action's own is 1000 / lead (0x007A47D3), the lead set at runtime.
pub fn death_transition(data: &dyn Data, row: i32) -> i32 {
    match row_transition(data, row) {
        0 => DEAD,
        n => n,
    }
}

/// Whether an object's model fade must be written to its materials: it is at an alpha other than the one last written, and not
/// the plain 1 that was never faded (`CCObject::UpdateFade` 0x00695A90 gives `ApplyFade` 0x00695060 the alpha).
pub fn scene_fade_needs_write(alpha: f32, last: Option<f32>) -> bool {
    !(alpha >= 1.0 && last.is_none() || last == Some(alpha))
}

/// The blend trees a creature's switched-off modes are to lose at once (`BlendTreeChange`), as `(tree, kind)`: kind 2, the
/// `ApplyAnimationTree(creature, 2, tree, 0)` of the switch-off of a creature under a command (0x006B9970). A mode's tree put on
/// or off through the queue is a play-animation command instead (`queue_blend_tree`, 0x0073D150).
pub fn due_blend_tree_changes(o: &mut Object) -> Vec<(String, i32)> {
    std::mem::take(&mut o.creature.blend_tree_changes)
        .into_iter()
        .map(|change| (change.tree, crate::animation::trees::REMOVE))
        .collect()
}

/// What the release of an effect's lent tree plays again (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, `ApplyAnimationTree` kind 2,
/// 0x006B5C3F to 0x006B5C77): where the clip playing is of that tree, its row if it loops, else the pause, at blend -2.0, none
/// where it is not.
pub fn lent_tree_replay(playing: Option<i32>, from_lent_tree: bool, loops: impl Fn(i32) -> bool) -> Option<i32> {
    from_lent_tree.then(|| playing.filter(|&row| loops(row)).unwrap_or(PAUSE_ROW))
}

/// The tree change a PlayAnimation command carries (`Commands::PlayAnimationStart` 0x00744870): where its data has a tree name (string
/// 0 not empty) and the kind (int 1, [`crate::game::combat::modal::TREE_KIND_INT`] here) is 0,
/// 1 or 2, sub-action 5 (0x007A2110, `ApplyAnimationTree(kind, name)`) is added, at the front of the sub-actions for kind 0 and 1
/// (the clip then plays with the tree on) and at the back for kind 2 (the tree comes off when the clip is done); any other kind
/// adds none. The order, and whether it is carried out as the command starts (else when its animation is done).
pub fn animation_tree_order(
    command: &crate::game::commands::CommandData,
) -> Option<(crate::world::properties::TreeOrder, bool)> {
    if command.kind != crate::game::commands::PLAY_ANIMATION {
        return None;
    }
    let name = command.strings.first().filter(|n| !n.is_empty())?;
    let kind = *command.ints.get(crate::game::combat::modal::TREE_KIND_INT)?;
    (crate::animation::trees::APPLY..=crate::animation::trees::REMOVE)
        .contains(&kind)
        .then(|| {
            (
                crate::world::properties::TreeOrder::Apply {
                    kind,
                    name: name.clone(),
                },
                kind != crate::animation::trees::REMOVE,
            )
        })
}

/// The animation trees a creature's abilities asked for (`CreatureData::tree_orders`: `ApplyAnimationTree(kind, name, 0)` 0x006B5B30 from
/// `AddAbility` 0x0071EAC0 and `RemoveAbility` 0x0071EF00), taken in order for the host to apply. `ApplyAnimationTree` does nothing for an
/// empty name (0x006B5B3E), so those are dropped here: every guitypes row of the install has an empty `BlendTree`, which makes an
/// ability's order empty unless an add-in gives one.
pub fn due_tree_orders(o: &mut Object) -> Vec<crate::world::properties::TreeOrder> {
    let mut orders = std::mem::take(&mut o.creature.tree_orders);
    orders.retain(|t| !matches!(t, crate::world::properties::TreeOrder::Apply { name, .. } if name.is_empty()));
    orders
}

/// A creature with no figure has nothing to show and its blend tree changes are dropped: every object not in `drawn`.
pub fn drop_undrawn_blend_trees(world: &mut World, drawn: &HashSet<u32>) {
    for id in world.ids() {
        if !drawn.contains(&id)
            && let Some(o) = world.get_mut(id)
        {
            o.creature.blend_tree_changes.clear();
            // What a figure made later is built by, its ability trees and wield trees included ([`crate::animation::trees::built_trees`]), is not kept:
            // but the last move of the trees at a draw or a sheathe is, as the arrangement the list is left in.
            let last = o
                .creature
                .tree_orders
                .iter()
                .rposition(|t| matches!(t, crate::world::properties::TreeOrder::WeaponTrees { .. }));
            let kept = last.map(|at| o.creature.tree_orders.swap_remove(at));
            o.creature.tree_orders.clear();
            o.creature.tree_orders.extend(kept);
        }
    }
}

/// `CCObject::IsAnimationActive` (0x00694E20): the row's clip has weight (`AnimBase::GetWeightById` above 0): the animation playing in the
/// main node, or the draw or sheathe overlay that has run any time (it rises from 0, as `performing::overlay_blocked` has it). The row 0
/// is never active: `GetWeightById` gives 0 for it without looking (0x00A5F817), though the movement controller records 0 as playing
/// while it walks.
pub fn is_animation_active(playing: Option<i32>, drawing: Option<(f32, i32, usize)>, row: i32, now: f32) -> bool {
    row != 0 && (playing == Some(row) || drawing.is_some_and(|(began, r, _)| r == row && now > began))
}

/// anim_base's conjure starts (Direct, Area), their loops (the starts' TransitionTo) and the casts
/// (Direct, Area): the clips a creature is given for its abilities (level.rs); and a ranged attack's shot, `Aim`
/// (249) and `Fire` (243).
pub const CASTS: [i32; 12] = [244, 264, 246, 245, 265, 247, 290, 291, AIM, AIM_LOOP, FIRE, WITHDRAW];

/// An ability's clip as the creature's own: core's lookup falls back to the creature's pause where its trees have
/// no clip for an animation (the rat's and the stone golem's have no cast), and the engine plays nothing then. A
/// clip of a cast row (`CASTS`) that is the pause itself is therefore none; any other row's is kept. So is an evade's
/// (rows 181 and 176): the wolf's and the ogre's trees have none, a target without the row never evades (HasAnimation(181),
/// 0x006AAE20 gate 2, DAOLib dev/ANIMATION.md "Evade / miss"), and its pause played as the evade cut its own swings short.
pub fn own_clip(row: i32, file: Option<String>, pause: Option<&str>) -> Option<String> {
    let own = !CASTS.contains(&row) && row != EVADE_V1 && row != EVADE_V2;
    file.filter(|f| own || Some(f.as_str()) != pause)
}

/// #277: which walks run (`run_flag`, `runs`, `is_long_path`: the move update and 0x00A62E00).
#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::clip_set::WeightTween;
    use crate::game::carry_out::{OVERLAY_DRAW, OVERLAY_SHEATHE};

    /// `CSSubActionHandler::SetWeaponState` (0x007A4F90): a mode of 0 returns at once (0x007A4FBD `JZ 0x007a50d9`), so
    /// nothing is asked of the weapons or the trees.
    #[test]
    fn set_weapon_state_mode_zero_does_nothing() {
        assert_eq!(weapon_state_wanted(0), None);
    }

    /// 0x007A4FC3-0x007A4FCA: `BL` is 1 unless the mode is 2, so 2 sheathes and every other mode draws, 3 and -1 too.
    #[test]
    fn set_weapon_state_mode_two_sheathes_and_any_other_draws() {
        assert_eq!(weapon_state_wanted(2), Some(false));
        for mode in [1, 3, -1, 48] {
            assert_eq!(weapon_state_wanted(mode), Some(true), "mode {mode}");
        }
    }

    /// 0x007A5099-0x007A509F: weapons as asked and the combat flag (+0xB29) already `wanted` returns, whatever the weapon set.
    #[test]
    fn set_weapon_state_as_asked_with_the_flag_as_asked_does_nothing() {
        for wanted in [true, false] {
            for has_weapon_set in [true, false] {
                assert_eq!(as_asked_trees(wanted, wanted, has_weapon_set), None);
            }
        }
    }

    /// 0x007A50A1-0x007A50D4: the flag not as asked, a weapon set record that is not `s_weaponSetNone` returns; none calls
    /// `SetCombatTrees(wanted)`, a draw's 1 and a sheathe's 0.
    #[test]
    fn set_weapon_state_as_asked_follows_wanted_only_without_a_weapon_set() {
        assert_eq!(as_asked_trees(false, true, true), None);
        assert_eq!(as_asked_trees(true, false, true), None);
        assert_eq!(as_asked_trees(false, true, false), Some(true));
        assert_eq!(as_asked_trees(true, false, false), Some(false));
    }

    /// 0x007A5043-0x007A5092: with the overlay clear and the weapons not as asked, sub-action 48 goes in front with its int 0 the
    /// wanted state; `DrawOrSheathe` (0x007A26E0) then runs its clip, its skip taking only where the weapons already are as asked
    /// or the same half's overlay is under way, not where the other half's is.
    #[test]
    fn set_weapon_state_overlay_clear_draw_or_sheathe_runs_where_not_as_asked() {
        // Not as asked, no overlay: the draw or sheathe runs.
        assert!(!stance_already(true, false, None));
        assert!(!stance_already(false, true, None));
        // The other half's overlay under way does not skip it.
        assert!(!stance_already(true, false, Some(OVERLAY_SHEATHE)));
        assert!(!stance_already(false, true, Some(OVERLAY_DRAW)));
        // The same half's overlay under way does.
        assert!(stance_already(true, false, Some(OVERLAY_DRAW)));
        assert!(stance_already(false, true, Some(OVERLAY_SHEATHE)));
    }

    /// 0x007A4FEC-0x007A4FF3: the overlay path's row is 108 to draw and 109 to sheathe; with no clip for it (`HasAnimation`
    /// false, 0x007A5002) `SetCombatTrees(wanted)` at once (0x007A5020), a creature in combat keeping that.
    #[test]
    fn set_weapon_state_overlay_set_plays_108_or_109_else_trees_follow() {
        assert_eq!(overlay_row(true), OVERLAY_DRAW);
        assert_eq!(overlay_row(false), OVERLAY_SHEATHE);
        assert_eq!(overlay_path_trees(false, true, true), Some(true));
        assert_eq!(overlay_path_trees(false, true, false), Some(false));
        assert_eq!(overlay_path_trees(false, false, false), Some(false));
    }

    /// 0x007A5025-0x007A503C: after the clip or the clipless change, a creature not in combat that draws gets
    /// `SetCombatTrees(1)`; in combat (0x007A502E) or sheathing (0x007A5036) nothing more, so a played clip leaves the trees.
    #[test]
    fn set_weapon_state_overlay_set_out_of_combat_draw_turns_the_trees_on() {
        assert_eq!(overlay_path_trees(true, false, true), Some(true));
        assert_eq!(overlay_path_trees(false, false, true), Some(true));
        assert_eq!(overlay_path_trees(true, true, true), None);
        assert_eq!(overlay_path_trees(true, false, false), None);
        assert_eq!(overlay_path_trees(true, true, false), None);
    }

    /// 0x007A5018: after the `PlayOverlayAnimation` call the exe jumps to 0x007A5025 and calls `IsInCombat`, with no test of
    /// `AL` between; whether the clip played or was declined (its layer weighted, or not an override clip), the trees are what
    /// the clip's presence (`HasAnimation`, 0x007A5000) and the combat state alone give.
    #[test]
    fn set_weapon_state_overlay_declined_or_played_changes_nothing_after() {
        for sampling in [Sampling::Override, Sampling::Additive] {
            assert!(play_overlay_animation(sampling, false, false));
            assert!(!play_overlay_animation(sampling, false, true));
        }
        for in_combat in [true, false] {
            for wanted in [true, false] {
                // `has_clip` is the HasAnimation answer, the only input from the overlay; no played/declined input exists.
                let trees = overlay_path_trees(true, in_combat, wanted);
                assert_eq!(trees, (!in_combat && wanted).then_some(true));
            }
        }
    }

    /// 0x007A5013 not forced: a draw's overlay already weighted is declined, the sheathe's row weighting does not decline it.
    #[test]
    fn set_weapon_state_overlay_declined_only_by_its_own_row() {
        assert!(overlay_blocked(Some((OVERLAY_DRAW, 0.1)), true));
        assert!(!overlay_blocked(Some((OVERLAY_SHEATHE, 0.1)), true));
        assert!(!overlay_blocked(None, false));
    }

    /// `CCObject::FadeOutFinishedAnimation` (0x00694E90): the finished row's weight is the 0.0 handed to `SetWeightById`
    /// (the `FLDZ` at 0x00694EB4), whatever weight the row had.
    #[test]
    fn fade_out_finished_animation_sets_the_finished_row_s_weight_to_zero() {
        for weight in [1.0, 0.4, 1e-6, 0.0] {
            let mut tween = WeightTween::at(weight);
            fade_out_finished_animation(&mut tween);
            assert_eq!(tween.weight(), FINISHED_WEIGHT, "from weight {weight}");
            assert_eq!(tween.weight(), 0.0, "from weight {weight}");
        }
    }

    /// The blend is the code -1.0 (0x00AE2E00, loaded at 0x00694E9D): the weight is set at once, not faded, and a fade the
    /// row was on (its rise, a BlendStart's fall at 3.0) is ended, so the weight stays at 0 as time passes.
    #[test]
    fn fade_out_finished_animation_is_immediate_and_ends_a_fade_under_way() {
        // Rising to 1 at the equip overlay's 3.0, a tenth of a second in.
        let mut rising = WeightTween::at(0.0);
        rising.set_weight(1.0, 3.0);
        rising.update(0.1);
        // Falling to the BlendStart's weight at 3.0.
        let mut falling = WeightTween::at(1.0);
        falling.set_weight(BLEND_START_WEIGHT, 3.0);
        falling.update(0.1);
        for mut tween in [rising, falling] {
            assert!(tween.weight() > 0.0);
            fade_out_finished_animation(&mut tween);
            assert_eq!(tween.weight(), 0.0, "at once, with no time stepped");
            assert!(tween.is_out());
            assert_eq!(tween.update(0.5), 0.0, "the fade it was on does not go on");
            assert_eq!(tween, WeightTween::at(0.0), "at rest at 0");
        }
    }

    /// The answer is always true (`MOV AL, 1` at 0x00694ECE), whatever `SetWeightById` answered: a row already at weight 0
    /// is handled as one with weight is.
    #[test]
    fn fade_out_finished_animation_always_answers_handled() {
        assert!(fade_out_finished_animation(&mut WeightTween::at(1.0)));
        assert!(fade_out_finished_animation(&mut WeightTween::at(0.0)));
        let mut fading = WeightTween::at(0.5);
        fading.set_weight(1.0, 5.0);
        assert!(fade_out_finished_animation(&mut fading));
    }

    /// The tables `PlayMissEvadeReaction` (0x006AAE20) reads through what it calls, a test's own: every appearance a combat
    /// humanoid, base item 10 a bow (bitm_base `Type` 6) and 13 a sword (2), and the two evade rows named one-shots.
    struct EvadeTables;

    /// Fixture: the base item rows of [`EvadeTables`].
    const BOW: i32 = 10;
    const SWORD: i32 = 13;

    impl Data for EvadeTables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (6, "Type", BOW) => Some(6),
                (6, "Type", SWORD) => Some(2),
                (0, "Type" | "TransitionTo", EVADE_V1 | EVADE_V2) => Some(0),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            match (table, column) {
                (2, "CombatModelTree") => Some("combat_humanoid".into()),
                (0, "AnimName") if row == EVADE_V1 || row == EVADE_V2 => Some("evade".into()),
                _ => None,
            }
        }
    }

    /// `PlayMissEvadeReaction` (0x006AAE20) over [`EvadeTables`], the target having Evade v1's clip.
    fn evades(
        w: &mut World,
        attacker: u32,
        target: u32,
        attack: Option<&crate::game::swing::AttackState>,
        random: impl FnOnce() -> u32,
    ) -> Option<i32> {
        let mut f = crate::scripting::commands::Functions::new(w);
        f.data = Some(&EvadeTables);
        play_miss_evade_reaction(&mut f, attacker, target, attack, true, random)
    }

    /// Puts an item of `base_item` in the creature's main hand.
    fn arm(w: &mut World, creature: u32, base_item: i32) {
        let item = w.add(
            crate::world::state::object::ObjectType::Item,
            "i",
            "i",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        w.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item,
            stack: 1,
            ..Default::default()
        }));
        w.get_mut(creature).unwrap().equipped.insert(0, item);
    }

    /// A PlayAnimation's step over [`EvadeTables`] on a creature with no model (`IsAnimationLooping` the table's Type bit), no
    /// deactivation pending, every clip and step `seconds` long.
    fn evade_step(
        playing: &mut crate::game::commands::animation::PlayingAnimation,
        seconds: f32,
    ) -> crate::game::commands::animation::AnimationStep {
        let length = move |_: i32| seconds;
        let loops = |a: i32| crate::animation::is_animation_looping(&EvadeTables, a, None);
        playing.step(
            &EvadeTables,
            &crate::game::commands::animation::PlayRows {
                length: &length,
                step_length: &length,
                loops: &loops,
                deactivating: false,
            },
        )
    }

    /// A target at the origin facing north (+y), its attacker a metre ahead of it, in reach: what `PlayMissEvadeReaction`
    /// (0x006AAE20) lets evade when the target is idle and the attacker's queue empty.
    fn evade_pair() -> (World, u32, u32) {
        let (mut w, area) = crate::test_support::world();
        let target = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(target).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        let attacker = crate::test_support::creature(&mut w, area, 0, Vec3::new(0.0, 1.0, 0.0));
        (w, attacker, target)
    }

    /// An odd rand() draw, so Evade v1.
    const ODD: u32 = 7;

    /// The target's attack at `at` with a clip playing, its two hands' results as given: the swing itself (sub-action 1) or,
    /// with `is_swing` false, the side turn attack's clip (sub-action 37).
    fn swinging_at(
        w: &mut World,
        target: u32,
        at: u32,
        is_swing: bool,
        results: [i32; 2],
    ) -> crate::game::swing::AttackState {
        let command = CommandData {
            kind: ATTACK,
            ..CommandData::default()
        };
        w.get_mut(target).unwrap().current = Some(command.clone());
        let mut attack = crate::game::swing::attack_start(
            &crate::scripting::commands::Functions::new(w),
            target,
            at,
            &command,
            0.0,
        )
        .expect("both creatures");
        let hand = |result| crate::game::combat::attack::combat_data::Hand {
            result,
            ..crate::game::combat::attack::combat_data::Hand::RESET
        };
        attack.swing = Some(crate::game::swing::SwingState {
            swing: crate::game::combat::attack::combat_data::Swing {
                hands: [hand(results[0]), hand(results[1])],
                ..crate::game::combat::attack::combat_data::Swing::default()
            },
            is_swing,
            melee: true,
            reacts: Vec::new(),
            impacts: Vec::new(),
            until: 1.0,
            steps: Vec::new(),
            aim_wait: None,
            shot: None,
            away: 0.0,
        });
        attack
    }

    /// 0x006AAEAC: without Evade v1's clip (`HasAnimation(0xB5)`) the target does not evade.
    #[test]
    fn play_miss_evade_reaction_needs_the_evade_clip() {
        let (mut w, attacker, target) = evade_pair();
        let mut f = crate::scripting::commands::Functions::new(&mut w);
        f.data = Some(&EvadeTables);
        assert_eq!(
            play_miss_evade_reaction(&mut f, attacker, target, None, false, || ODD),
            None
        );
        assert!(w.get(target).unwrap().commands.is_empty());
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), Some(EVADE_V1));
    }

    /// 0x006AAEC6: an idle target evades only while the attacker has nothing waiting behind its command under way.
    #[test]
    fn play_miss_evade_reaction_idle_target_needs_the_attackers_queue_empty() {
        let (mut w, attacker, target) = evade_pair();
        w.add_command(
            attacker,
            CommandData {
                kind: ATTACK,
                ..CommandData::default()
            },
        );
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), None);
        // The command under way is not in the count.
        w.start_next(attacker);
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), Some(EVADE_V1));
    }

    /// 0x006AAEDB to 0x006AAEFD: a busy target evades only in its own attack's Swing sub-action (1) at this attacker, whatever
    /// the attacker has queued; another command, an attack at another, an attack not yet swinging or the side turn attack's
    /// clip (sub-action 37) does not.
    #[test]
    fn play_miss_evade_reaction_busy_target_only_in_its_swing_at_the_attacker() {
        let (mut w, attacker, target) = evade_pair();
        w.add_command(
            attacker,
            CommandData {
                kind: ATTACK,
                ..CommandData::default()
            },
        );
        let attack = swinging_at(&mut w, target, attacker, true, [0, 0]);
        assert_eq!(evades(&mut w, attacker, target, Some(&attack), || ODD), Some(EVADE_V1));

        let (mut w, attacker, target) = evade_pair();
        let area = w.get(target).unwrap().area;
        let other = crate::test_support::creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let attack = swinging_at(&mut w, target, other, true, [0, 0]);
        assert_eq!(evades(&mut w, attacker, target, Some(&attack), || ODD), None);

        let (mut w, attacker, target) = evade_pair();
        let mut attack = swinging_at(&mut w, target, attacker, true, [0, 0]);
        attack.swing = None;
        assert_eq!(evades(&mut w, attacker, target, Some(&attack), || ODD), None);

        let (mut w, attacker, target) = evade_pair();
        let attack = swinging_at(&mut w, target, attacker, false, [0, 0]);
        assert_eq!(evades(&mut w, attacker, target, Some(&attack), || ODD), None);

        let (mut w, attacker, target) = evade_pair();
        let attack = swinging_at(&mut w, target, attacker, true, [0, 0]);
        w.get_mut(target).unwrap().current = Some(CommandData {
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        });
        assert_eq!(evades(&mut w, attacker, target, Some(&attack), || ODD), None);
    }

    /// 0x006AAF07 to 0x006AAF0E: a swinging target that has a ranged weapon now (`HasRangedWeapon` 0x006A2AD0) does not evade;
    /// one holding a sword does.
    #[test]
    fn play_miss_evade_reaction_not_with_a_ranged_weapon() {
        let (mut w, attacker, target) = evade_pair();
        arm(&mut w, target, BOW);
        let attack = swinging_at(&mut w, target, attacker, true, [0, 0]);
        assert_eq!(evades(&mut w, attacker, target, Some(&attack), || ODD), None);

        let (mut w, attacker, target) = evade_pair();
        arm(&mut w, target, SWORD);
        let attack = swinging_at(&mut w, target, attacker, true, [0, 0]);
        assert_eq!(evades(&mut w, attacker, target, Some(&attack), || ODD), Some(EVADE_V1));

        // The weapon is asked of a swinging target alone: an idle one holding a bow evades.
        let (mut w, attacker, target) = evade_pair();
        arm(&mut w, target, BOW);
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), Some(EVADE_V1));
    }

    /// 0x006AAF24 to 0x006AAF4E: both the swinging target's hands must be 0 (no result) or 3 (a miss); a hit on either stops it.
    #[test]
    fn play_miss_evade_reaction_swinging_hands_no_result_or_miss() {
        for (results, evade) in [
            ([0, 0], true),
            ([crate::game::combat::attack::RESULT_MISS, 0], true),
            ([0, crate::game::combat::attack::RESULT_MISS], true),
            (
                [
                    crate::game::combat::attack::RESULT_MISS,
                    crate::game::combat::attack::RESULT_MISS,
                ],
                true,
            ),
            ([1, 0], false),
            ([0, 1], false),
            ([crate::game::combat::attack::RESULT_MISS, 2], false),
        ] {
            let (mut w, attacker, target) = evade_pair();
            let attack = swinging_at(&mut w, target, attacker, true, results);
            assert_eq!(
                evades(&mut w, attacker, target, Some(&attack), || ODD).is_some(),
                evade,
                "{results:?}"
            );
        }
    }

    /// 0x006AAF5D: the attacker must have the target in striking reach (`InStrikingReach` 0x006A3DC0).
    #[test]
    fn play_miss_evade_reaction_needs_striking_reach() {
        let (mut w, attacker, target) = evade_pair();
        w.get_mut(attacker).unwrap().position = Vec3::new(0.0, 20.0, 0.0);
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), None);
        assert!(w.get(target).unwrap().commands.is_empty());
    }

    /// 0x006AAFA9: the target must face the attacker within 30 degrees on the ground; one on its own spot is at (1, 0, 0).
    #[test]
    fn play_miss_evade_reaction_needs_the_target_facing() {
        let (mut w, attacker, target) = evade_pair();
        w.get_mut(attacker).unwrap().position = Vec3::new(0.7, 0.7, 0.0);
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), None);
        // 20 degrees off, and well above: faced.
        let (x, y) = (20f32.to_radians().sin(), 20f32.to_radians().cos());
        w.get_mut(attacker).unwrap().position = Vec3::new(x, y, 1.0);
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), Some(EVADE_V1));

        let (mut w, attacker, target) = evade_pair();
        w.get_mut(attacker).unwrap().position = Vec3::ZERO;
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), None);
        w.get_mut(target).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), Some(EVADE_V1));
    }

    /// 0x006AAFBF: rand() is drawn only once every gate has passed, and its parity picks the row: even 176, odd 181.
    #[test]
    fn play_miss_evade_reaction_draws_only_when_it_evades() {
        let draws = std::cell::Cell::new(0);
        let draw = |n| {
            draws.set(draws.get() + 1);
            n
        };
        let (mut w, attacker, target) = evade_pair();
        w.get_mut(attacker).unwrap().position = Vec3::new(0.0, 20.0, 0.0);
        assert_eq!(evades(&mut w, attacker, target, None, || draw(ODD)), None);
        w.get_mut(attacker).unwrap().position = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(evades(&mut w, attacker, target, None, || draw(ODD)), None);
        assert_eq!(draws.get(), 0);

        let (mut w, attacker, target) = evade_pair();
        assert_eq!(evades(&mut w, attacker, target, None, || draw(4)), Some(EVADE_V2));
        let (mut w, attacker, target) = evade_pair();
        assert_eq!(evades(&mut w, attacker, target, None, || draw(ODD)), Some(EVADE_V1));
        assert_eq!(draws.get(), 2);
    }

    /// 0x006AAFE0 to 0x006AB004: the evade is a PlayAnimation in front of the target's queue, not static, the queue cleared
    /// first (add behaviour 2), so it is the target's one command.
    #[test]
    fn play_miss_evade_reaction_queues_the_row_in_front_of_a_cleared_queue() {
        let (mut w, attacker, target) = evade_pair();
        for _ in 0..2 {
            w.add_command(
                target,
                CommandData {
                    kind: MOVE_TO_LOCATION,
                    ..CommandData::default()
                },
            );
        }
        // An idle target: its commands wait, none under way.
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), Some(EVADE_V1));
        let o = w.get(target).unwrap();
        let queued: Vec<(i32, bool, i32)> = o.commands.iter().map(|c| (c.kind, c.is_static, c.ints[0])).collect();
        assert_eq!(queued, [(crate::game::commands::PLAY_ANIMATION, false, EVADE_V1)]);
    }

    /// 0x006AAFF8 and `QueuePlayAnimation` 0x0073D1A1 to 0x0073D1CA: the command's data is the row, no loops (int 2 unset), no
    /// play next (flag 4 unset) and the block's default kind 1 with no tree name, so no tree changes.
    #[test]
    fn play_miss_evade_reaction_queues_the_row_alone() {
        let (mut w, attacker, target) = evade_pair();
        assert_eq!(evades(&mut w, attacker, target, None, || 4), Some(EVADE_V2));
        let command = w.get(target).unwrap().commands.iter().next().unwrap().clone();
        // [animation, nLoops, play next, blend in, next, lead], then the tree kind.
        assert_eq!(command.ints[..7], [EVADE_V2, 0, 0, 1, 0, 0, 1]);
        assert!(command.strings.is_empty());
        assert_eq!(animation_tree_order(&command), None);
        // A one-shot: the clip once, then the command ends in success.
        let mut playing = crate::game::commands::animation::PlayingAnimation::new(&command);
        assert!(matches!(
            evade_step(&mut playing, 0.5),
            crate::game::commands::animation::AnimationStep::Run {
                play: Some(EVADE_V2),
                seconds,
                ..
            } if seconds == 0.5
        ));
        assert!(matches!(
            evade_step(&mut playing, 0.5),
            crate::game::commands::animation::AnimationStep::End {
                status: crate::game::commands::SUCCESSFUL,
                play: None,
                ..
            }
        ));
    }

    /// 0x006AAFFC: the block's +4 of 1 is the command's data int 7, which `CSSubActionHandler::PlayAnimation` (0x007A456B)
    /// plays at 3.0 where a script's blended-in command plays at 2.5.
    #[test]
    fn play_miss_evade_reaction_fades_the_evade_in_at_3() {
        let (mut w, attacker, target) = evade_pair();
        assert_eq!(evades(&mut w, attacker, target, None, || ODD), Some(EVADE_V1));
        let command = w.get(target).unwrap().commands.iter().next().unwrap().clone();
        let first_blend =
            |c: &CommandData| match evade_step(&mut crate::game::commands::animation::PlayingAnimation::new(c), 0.5) {
                crate::game::commands::animation::AnimationStep::Run { blend, .. } => blend,
                crate::game::commands::animation::AnimationStep::End { .. } => panic!("the clip plays"),
            };
        assert_eq!(
            first_blend(&command),
            crate::game::commands::animation::Blend::Rate(3.0)
        );
        let script = CommandData {
            kind: crate::game::commands::PLAY_ANIMATION,
            ints: vec![EVADE_V1, 0, 0, 1],
            ..CommandData::default()
        };
        assert_eq!(first_blend(&script), crate::game::commands::animation::Blend::Rate(2.5));
    }

    /// 0x006AAE98: a target that is not a creature (`GetCreatureById`) does not evade.
    #[test]
    fn play_miss_evade_reaction_only_for_a_creature_target() {
        let (mut w, attacker, target) = evade_pair();
        let area = w.get(target).unwrap().area;
        w.get_mut(target).unwrap().position = Vec3::new(9.0, 9.0, 0.0);
        let place = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::ZERO,
        );
        w.get_mut(place).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        let draws = std::cell::Cell::new(0);
        let draw = || {
            draws.set(draws.get() + 1);
            ODD
        };
        assert_eq!(evades(&mut w, attacker, place, None, draw), None);
        assert!(w.get(place).unwrap().commands.is_empty());
        assert_eq!(evades(&mut w, attacker, 0x7F00_0001, None, draw), None);
        assert_eq!(draws.get(), 0);
    }

    /// `OnAnimEventBlendStart` 0x00696BD0: an override clip's BlendStart (`GetAnimationState` 1, 0x00696BF4) fades it.
    #[test]
    fn on_anim_event_blend_start_fades_an_override_clip() {
        assert_eq!(on_anim_event_blend_start(Sampling::Override), BlendStart::Fade);
    }

    /// 0x00696C01: an additive clip's BlendStart (`GetAnimationState` 2) fades it too.
    #[test]
    fn on_anim_event_blend_start_fades_an_additive_clip() {
        assert_eq!(on_anim_event_blend_start(Sampling::Additive), BlendStart::Fade);
        // A clip with both flags is the additive list's (`Sampling::of`) and fades as either.
        assert_eq!(on_anim_event_blend_start(Sampling::of(true, true)), BlendStart::Fade);
    }

    /// 0x00696C3B: a normal clip's BlendStart is its Done (slot 0xCC, 0x00696C50), not a fade.
    #[test]
    fn on_anim_event_blend_start_is_a_normal_clips_done() {
        assert_eq!(on_anim_event_blend_start(Sampling::Normal), BlendStart::Done);
        assert_eq!(on_anim_event_blend_start(Sampling::of(false, false)), BlendStart::Done);
    }

    /// 0x00696C22: the fade is to 1e-6 (0x00B0EC30), not 0, so the layer stays on to its clip's end; it falls at the 3.0
    /// blend's rate (0x00AE7130), a third of a second from full weight.
    #[test]
    fn on_anim_event_blend_start_fades_to_a_millionth_not_to_zero() {
        // An upper layer at full weight when its BlendStart comes at 0.5 s.
        let at = 0.5;
        assert_eq!(layer_weight_fading(at, true, Some(at)), OVERRIDE_WEIGHT);
        // Halfway down after a sixth of a second.
        let half = layer_weight_fading(at + 1.0 / 6.0, true, Some(at));
        assert!((half - 0.5).abs() < 1e-4, "{half}");
        // Long after: held at the floor, never 0.
        let held = layer_weight_fading(at + 10.0, true, Some(at));
        assert_eq!(held, BLEND_START_WEIGHT);
        assert_eq!(held, 1e-6);
        assert!(held > 0.0);
    }

    /// The faded row still has weight (1e-6, not 0), so `PlayOverlayAnimation` 0x00696B50 unforced declines it until its
    /// Done (`FadeOutFinishedAnimation` 0x00694E90) takes the weight to 0 (`GetWeightById != 0.0` at 0x00696B8E).
    #[test]
    fn on_anim_event_blend_start_leaves_the_row_weighted_until_its_done() {
        let faded = layer_weight_fading(5.0, true, Some(0.5));
        assert_eq!(faded, BLEND_START_WEIGHT);
        assert!(!play_overlay_animation(Sampling::Override, false, faded != 0.0));
        assert!(play_overlay_animation(Sampling::Override, true, faded != 0.0));
        let mut tween = crate::animation::clip_set::WeightTween::at(faded);
        fade_out_finished_animation(&mut tween);
        assert!(play_overlay_animation(Sampling::Override, false, tween.weight() != 0.0));
    }

    /// `PlayOverlayAnimation` 0x00696B50: a clip its tree flags override (`GetAnimationState` 1, 0x00696B6A) is played.
    #[test]
    fn play_overlay_animation_plays_an_override_clip() {
        assert!(play_overlay_animation(Sampling::Override, false, false));
    }

    /// 0x00696B74: a clip flagged additive (`GetAnimationState` 2) is played.
    #[test]
    fn play_overlay_animation_plays_an_additive_clip() {
        assert!(play_overlay_animation(Sampling::Additive, false, false));
    }

    /// 0x00696B77: a normal clip (state 0) returns before the force byte is read: not played, forced or not, with weight or not.
    #[test]
    fn play_overlay_animation_never_plays_a_normal_clip_even_forced() {
        for force in [false, true] {
            for weighted in [false, true] {
                assert!(!play_overlay_animation(Sampling::Normal, force, weighted));
            }
        }
    }

    /// 0x00696B8E: unforced, an override or additive clip whose row has weight (`GetWeightById` not 0.0) is declined.
    #[test]
    fn play_overlay_animation_unforced_declines_a_row_with_weight() {
        assert!(!play_overlay_animation(Sampling::Override, false, true));
        assert!(!play_overlay_animation(Sampling::Additive, false, true));
    }

    /// 0x00696B99: the `JP` passes only a weight equal to 0.0, so unforced the weight alone decides an override or additive
    /// clip: the same clip is played without weight and declined with it.
    #[test]
    fn play_overlay_animation_unforced_turns_on_the_weight_alone() {
        for sampling in [Sampling::Override, Sampling::Additive] {
            assert!(play_overlay_animation(sampling, false, false));
            assert!(!play_overlay_animation(sampling, false, true));
        }
    }

    /// Forced, the `JNZ` at 0x00696B7E jumps past the `GetWeightById` call (0x00696B89) to the play: an override or additive
    /// clip with weight is played.
    #[test]
    fn play_overlay_animation_forced_plays_whatever_the_weight() {
        assert!(play_overlay_animation(Sampling::Override, true, true));
        assert!(play_overlay_animation(Sampling::Additive, true, true));
    }

    /// The flags are the clip's (`Sampling::of`, AnimationIsAdditive and AnimationIsOverride), whichever wins: a clip with
    /// both is played as with either (0x00A5E8F9 answers 1 before 0x00A5E913 is asked).
    #[test]
    fn play_overlay_animation_takes_a_clip_with_both_flags() {
        assert!(play_overlay_animation(Sampling::of(true, true), false, false));
        assert!(!play_overlay_animation(Sampling::of(false, false), true, false));
    }

    /// `IsAnimationActive` 0x00694E20: row 0 has no weight (`GetWeightById` 0x00A5F817), even as the movement controller's recorded 0.
    #[test]
    fn row_zero_is_never_active() {
        assert!(!is_animation_active(Some(0), None, 0, 1.0));
        assert!(!is_animation_active(Some(0), Some((0.0, 0, 0)), 0, 1.0));
    }

    /// The row playing in the main node has weight and is active.
    #[test]
    fn playing_row_is_active() {
        assert!(is_animation_active(
            Some(crate::game::carry_out::ENTER),
            None,
            crate::game::carry_out::ENTER,
            1.0
        ));
    }

    /// The overlay's row is active once begun, not at its start instant: weight strictly above 0 (0x00694E32 to 0x00694E3D).
    #[test]
    fn overlay_row_is_active_after_its_start_only() {
        let row = crate::game::carry_out::OVERLAY_SHEATHE;
        assert!(is_animation_active(None, Some((2.0, row, 0)), row, 2.5));
        assert!(!is_animation_active(None, Some((2.0, row, 0)), row, 2.0));
    }

    /// A row neither playing nor the overlay's has no weight.
    #[test]
    fn other_row_is_not_active() {
        let drawing = Some((0.0, crate::game::carry_out::OVERLAY_DRAW, 0));
        assert!(!is_animation_active(
            Some(crate::game::carry_out::ENTER),
            drawing,
            crate::game::carry_out::OVERLAY_SHEATHE,
            1.0
        ));
        assert!(!is_animation_active(None, None, crate::game::carry_out::ENTER, 1.0));
    }

    /// Fixture: a frame of no time outside explore and cutscenes.
    fn pass() -> PassContext {
        PassContext {
            explore: false,
            cutscene: false,
            dt: 0.0,
            game_dt: 0.0,
        }
    }

    /// Fixture: `n` creatures in the hero's area.
    fn creatures(w: &mut World, n: usize) -> Vec<u32> {
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        (0..n)
            .map(|_| {
                w.add(
                    crate::world::state::object::ObjectType::Creature,
                    "c",
                    "",
                    here,
                    Vec3::ZERO,
                )
            })
            .collect()
    }

    /// `LodManager::PutInBand` (0x006184E0): band 0 takes an object while its tally, the object's cost of 1.0 added, is at most
    /// its cap of 10 (0x0061856D): the 10th object of a pass stays in band 0, the 11th does not.
    #[test]
    fn put_in_band_0x006184e0_band_zero_takes_up_to_its_cap() {
        let mut w = World::default();
        let full = (BAND_CAP[0] / OBJECT_BAND_COST) as usize;
        let cs = creatures(&mut w, full + 1);
        let mut m = LodManager::default();
        for &c in &cs {
            m.put_in_band(&mut w, c, 5.0, 0, pass());
        }
        for &c in &cs[..full] {
            assert_eq!(crate::rendering::lod_band::band(&w, c), Some(0));
        }
        assert_ne!(crate::rendering::lod_band::band(&w, cs[full]), Some(0));
    }

    /// `LodManager::PutInBand` (0x006184E0): an object a full band turns away is tried in the next (0x00618572-0x00618587);
    /// band 1's cap is 0 (`FLDZ`, 0x006942FC), so one turned away from band 0, or asked for band 1, ends in band 2.
    #[test]
    fn put_in_band_0x006184e0_passes_an_object_on_past_band_one() {
        let mut w = World::default();
        let full = (BAND_CAP[0] / OBJECT_BAND_COST) as usize;
        let cs = creatures(&mut w, full + 2);
        let mut m = LodManager::default();
        let one = cs[full + 1];
        m.put_in_band(&mut w, one, 5.0, 1, pass());
        assert_eq!(
            crate::rendering::lod_band::band(&w, one),
            Some(2),
            "band 1 takes nothing"
        );
        for &c in &cs[..=full] {
            m.put_in_band(&mut w, c, 5.0, 0, pass());
        }
        assert_eq!(
            crate::rendering::lod_band::band(&w, cs[full]),
            Some(2),
            "past a full band 0 and band 1"
        );
    }

    /// `LodManager::PutInBand` (0x006184E0): band 2's cap is 10, so once 10 objects are in it the next for band 2 is band 3.
    #[test]
    fn put_in_band_0x006184e0_a_full_band_two_passes_on_to_band_three() {
        let mut w = World::default();
        let full = (BAND_CAP[2] / OBJECT_BAND_COST) as usize;
        let cs = creatures(&mut w, full + 1);
        let mut m = LodManager::default();
        for &c in &cs {
            m.put_in_band(&mut w, c, 20.0, 2, pass());
        }
        for &c in &cs[..full] {
            assert_eq!(crate::rendering::lod_band::band(&w, c), Some(2));
        }
        assert_eq!(crate::rendering::lod_band::band(&w, cs[full]), Some(3));
    }

    /// `LodManager::PutInBand` (0x006184E0): band 3 takes every object whatever its tally (0x00618528, 0x00618547).
    #[test]
    fn put_in_band_0x006184e0_band_three_takes_any_number() {
        let mut w = World::default();
        let cs = creatures(&mut w, 25);
        let mut m = LodManager::default();
        for &c in &cs {
            m.put_in_band(&mut w, c, 40.0, 3, pass());
        }
        for &c in &cs {
            assert_eq!(crate::rendering::lod_band::band(&w, c), Some(3));
        }
    }

    /// `RebuildBands` (0x00618DC0) zeroes each band's tally (0x00616F80, CALL at 0x00618DD9) before it files an object: a band
    /// filled in one pass takes as many again in the next.
    #[test]
    fn put_in_band_0x006184e0_tallies_count_only_the_pass() {
        let mut w = World::default();
        let full = (BAND_CAP[0] / OBJECT_BAND_COST) as usize;
        let cs = creatures(&mut w, full);
        // Class 0 in explore: `UpdateObjectBand` (0x00618A90) puts each in band 0 at once.
        let list: Vec<Candidate> = cs
            .iter()
            .map(|&id| Candidate {
                id,
                distance: 5.0,
                class: 0,
            })
            .collect();
        let cx = PassContext {
            explore: true,
            ..pass()
        };
        let mut m = LodManager::default();
        let mut clock = || 0;
        for _ in 0..2 {
            assert!(m.update(&mut w, 1.0, cx, |_| Some(list.clone()), 0, &mut clock));
            for &c in &cs {
                assert_eq!(crate::rendering::lod_band::band(&w, c), Some(0));
            }
        }
    }

    /// `LodManager::PutInBand` (0x006184E0) gives a creature the band it was finally put in (slot 0x144 with EBX after the
    /// loop, 0x00618599): asked for band 0 and turned away, it stores band 2, not 0.
    #[test]
    fn put_in_band_0x006184e0_stores_the_band_taken_not_the_band_asked() {
        let mut w = World::default();
        let full = (BAND_CAP[0] / OBJECT_BAND_COST) as usize;
        let cs = creatures(&mut w, full + 1);
        let mut m = LodManager::default();
        for &c in &cs[..full] {
            m.put_in_band(&mut w, c, 5.0, 0, pass());
        }
        let last = cs[full];
        assert_eq!(crate::rendering::lod_band::band(&w, last), None);
        m.put_in_band(&mut w, last, 5.0, 0, pass());
        assert_eq!(crate::rendering::lod_band::band(&w, last), Some(2));
    }

    /// `LodManager::PutInBand` (0x006184E0) shows or hides the object by its distance (slot 0x13C, 0x006186BA): a creature
    /// past every show distance and 60 m is hidden, a near one shown; one bound to the dialogue running is left as it is
    /// (`IsObjectInDialogOrCutscene`, 0x006185EE).
    #[test]
    fn put_in_band_0x006184e0_shows_or_hides_by_the_distance() {
        let mut w = World::default();
        let cs = creatures(&mut w, 3);
        let mut m = LodManager::default();
        let shown = |w: &World, c: u32| w.get(c).unwrap().scene.shown();
        m.put_in_band(&mut w, cs[0], 100.0, 3, pass());
        assert!(!shown(&w, cs[0]), "far: hidden");
        m.put_in_band(&mut w, cs[0], 5.0, 0, pass());
        assert!(shown(&w, cs[0]), "near: shown");
        m.put_in_band(&mut w, cs[1], 5.0, 0, pass());
        assert!(shown(&w, cs[1]));
        // Bound to the conversation running: left shown, though far.
        w.scene_bound.insert(cs[2]);
        w.interface.game_mode = crate::gui::GameMode::Dialog;
        assert!(w.object_in_dialog_or_cutscene(cs[2]));
        m.put_in_band(&mut w, cs[2], 100.0, 3, pass());
        assert!(shown(&w, cs[2]), "bound: left as it is");
    }

    /// A float `steps` units in the last place away from `code`, whose magnitude is in [2, 4) on the side away from zero
    /// (ulp 2^-22) and, for -2.0 toward zero, in [1, 2) (ulp 2^-23).
    fn off(code: f32, toward_zero: bool, steps: i32) -> f32 {
        let ulp = if toward_zero && code == BLEND_CODE_FIFTH {
            2f32.powi(-23)
        } else {
            2f32.powi(-22)
        };
        if toward_zero {
            code + steps as f32 * ulp
        } else {
            code - steps as f32 * ulp
        }
    }

    /// `Animation::BlendLength` (0x00694FE0): a blend within `BLEND_CODE_NEAR` of -2.0, the bounds inclusive (the compares
    /// at 0x00694FF9 and 0x00695006), fades over 20 per cent (`mov ecx, 0x14` at 0x00694FE4).
    #[test]
    fn blend_length_0x00694fe0_gives_20_per_cent_near_minus_2() {
        assert_eq!(BLEND_CODE_NEAR, 1.0e-6);
        assert_eq!(blend_length(1000, BLEND_CODE_FIFTH), 200);
        // 4 × 2^-22 ≈ 9.5e-7 below, 8 × 2^-23 ≈ 9.5e-7 above: within.
        assert_eq!(blend_length(1000, off(BLEND_CODE_FIFTH, false, 4)), 200);
        assert_eq!(blend_length(1000, off(BLEND_CODE_FIFTH, true, 8)), 200);
    }

    /// 0x00695036 and 0x00695043: a blend within `BLEND_CODE_NEAR` of -3.0, the bounds inclusive, fades over 5 per cent
    /// (`mov ecx, 0x5` at 0x0069504C).
    #[test]
    fn blend_length_0x00694fe0_gives_5_per_cent_near_minus_3() {
        assert_eq!(blend_length(1000, BLEND_CODE_TWENTIETH), 50);
        // 4 × 2^-22 ≈ 9.5e-7 either side: within.
        assert_eq!(blend_length(1000, off(BLEND_CODE_TWENTIETH, false, 4)), 50);
        assert_eq!(blend_length(1000, off(BLEND_CODE_TWENTIETH, true, 4)), 50);
    }

    /// Any blend that is neither code fades over 20 per cent: -3.0 off by more than `BLEND_CODE_NEAR` (5 × 2^-22 ≈
    /// 1.2e-6) is not -3.0, and other values take the 0x14 left in ECX.
    #[test]
    fn blend_length_0x00694fe0_gives_20_per_cent_for_any_other_blend() {
        assert_eq!(blend_length(1000, off(BLEND_CODE_TWENTIETH, false, 5)), 200);
        assert_eq!(blend_length(1000, off(BLEND_CODE_TWENTIETH, true, 5)), 200);
        assert_eq!(blend_length(1000, off(BLEND_CODE_FIFTH, false, 5)), 200);
        assert_eq!(blend_length(1000, off(BLEND_CODE_FIFTH, true, 9)), 200);
        for blend in [-2.5, -1.0, 0.0, 2.5, -7.0, f32::NEG_INFINITY, f32::INFINITY] {
            assert_eq!(blend_length(1000, blend), 200, "{blend}");
        }
    }

    /// A NaN blend: every compare is unordered, the -3.0 test's last (`TEST AH,1; JNZ` at 0x0069504A) jumps to the 20.
    #[test]
    fn blend_length_0x00694fe0_gives_20_per_cent_for_a_nan() {
        assert_eq!(blend_length(1000, f32::NAN), 200);
    }

    /// 0x00695015..0x00695029: the per cent of the length divided by a hundred in integers, truncated toward zero.
    #[test]
    fn blend_length_0x00694fe0_divides_in_integers_truncating() {
        assert_eq!(blend_length(1999, BLEND_CODE_FIFTH), 399);
        assert_eq!(blend_length(1999, BLEND_CODE_TWENTIETH), 99);
        assert_eq!(blend_length(19, BLEND_CODE_TWENTIETH), 0);
        assert_eq!(blend_length(0, BLEND_CODE_FIFTH), 0);
    }

    /// The `SHR EAX,0x1F; ADD EAX,EDX` fix-up at 0x00695026: a negative product truncates toward zero, not down.
    #[test]
    fn blend_length_0x00694fe0_truncates_a_negative_length_toward_zero() {
        assert_eq!(blend_length(-1999, BLEND_CODE_FIFTH), -399);
        assert_eq!(blend_length(-1999, BLEND_CODE_TWENTIETH), -99);
        assert_eq!(blend_length(-19, BLEND_CODE_TWENTIETH), 0);
    }

    /// `IMUL ECX,[ESP+4]` at 0x00695015 keeps the product's low 32 bits: 200 000 000 × 20 is 4 000 000 000, which wraps
    /// to -294 967 296, a hundredth of which is -2 949 672.
    #[test]
    fn blend_length_0x00694fe0_wraps_the_product_in_32_bits() {
        assert_eq!(blend_length(200_000_000, BLEND_CODE_FIFTH), -2_949_672);
    }

    /// Fixture: a looping row.
    const LOOP_ROW: i32 = 800;
    /// Fixture: a one-shot that hands to [`LOOP_ROW`].
    const ENTER_ROW: i32 = 801;
    /// Fixture: a one-shot with no TransitionTo.
    const GESTURE_ROW: i32 = 802;

    struct AnimRows;

    impl Data for AnimRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ANIMATIONS, "Type", LOOP_ROW) => Some(1),
                (TABLE_ANIMATIONS, "TransitionTo", ENTER_ROW) => Some(LOOP_ROW),
                _ => None,
            }
        }
        fn m2da_float(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<String> {
            None
        }
    }

    /// anim_base `State` cells for PLAYOVERLAYANIMATION's test: row 0 and row 3 State 1, row 2 State 2, row 4 State 0, row 5 none.
    struct StateRows;

    impl Data for StateRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ANIMATIONS, "State", 0 | 3) => Some(1),
                (TABLE_ANIMATIONS, "State", 2) => Some(2),
                (TABLE_ANIMATIONS, "State", 4) => Some(0),
                _ => None,
            }
        }
        fn m2da_float(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<String> {
            None
        }
    }

    /// anim_base `DisableLookAt` cells for `GetAnimDisableLookAt`'s tests: rows 0 and 10 set to 1, row 11 to 0, row 12
    /// to 2; row 13 has only a Type cell; row 14 has DisableLookAt 1 in table 1 alone.
    struct LookAtRows;

    impl Data for LookAtRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ANIMATIONS, "DisableLookAt", 0 | 10) => Some(1),
                (TABLE_ANIMATIONS, "DisableLookAt", 11) => Some(0),
                (TABLE_ANIMATIONS, "DisableLookAt", 12) => Some(2),
                (TABLE_ANIMATIONS, "Type", 13) => Some(1),
                (1, "DisableLookAt", 14) => Some(1),
                _ => None,
            }
        }
        fn m2da_float(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<String> {
            None
        }
    }

    /// 0x005CA668-0x005CA66E (`TEST ESI, ESI; JBE`): id 0 is no animation and answers false (AL zeroed at 0x005CA666),
    /// even when row 0's cell is set.
    #[test]
    fn get_anim_disable_look_at_0x005ca660_id_0_is_false_whatever_row_0_holds() {
        assert!(!disables_look_at(&LookAtRows, 0));
    }

    /// The byte the getter at slot +0x2C writes (0x005CA69A, read back at 0x005CA69C): a row with DisableLookAt 1 disables.
    #[test]
    fn get_anim_disable_look_at_0x005ca660_a_set_row_disables() {
        assert!(disables_look_at(&LookAtRows, 10));
    }

    /// A row with DisableLookAt 0 does not disable.
    #[test]
    fn get_anim_disable_look_at_0x005ca660_a_clear_row_does_not_disable() {
        assert!(!disables_look_at(&LookAtRows, 11));
    }

    /// `ResumeLookAt` tests the byte for non-zero (`TEST AL, AL` at 0x006A0061): 2 disables as 1 does.
    #[test]
    fn get_anim_disable_look_at_0x005ca660_any_non_zero_value_disables() {
        assert!(disables_look_at(&LookAtRows, 12));
    }

    /// No such row, or a row with another column's cell (Type) and no DisableLookAt: the getter writes nothing and the 0
    /// stored at 0x005CA66A comes back.
    #[test]
    fn get_anim_disable_look_at_0x005ca660_no_row_or_no_column_is_false() {
        assert!(!disables_look_at(&LookAtRows, 99));
        assert!(!disables_look_at(&LookAtRows, 13));
    }

    /// `FindTable(0)` (PUSH 0x0 at 0x005CA67D): the animation table is the one read, not another table's cell.
    #[test]
    fn get_anim_disable_look_at_0x005ca660_reads_the_animation_table() {
        assert_eq!(TABLE_ANIMATIONS, 0);
        assert!(!disables_look_at(&LookAtRows, 14));
    }

    /// 0x00659387 (`CMP EAX,1 / JZ` past the play): a playing animation of State 1 declines the overlay.
    #[test]
    fn play_overlay_animation_0x00659300_declines_while_the_playing_row_is_state_1() {
        assert!(!script_command_play_overlay_animation(&StateRows, 3));
        assert_eq!(crate::animation::rows::STATE_LYING, 1);
    }

    /// Any other State goes on to 0x00696B50: 2, 0, and a row with none (GetAnimState's -1).
    #[test]
    fn play_overlay_animation_0x00659300_any_other_state_goes_on() {
        for row in [2, 4, 5] {
            assert!(script_command_play_overlay_animation(&StateRows, row), "row {row}");
        }
    }

    /// No animation base: `GetPlayingAnimation` answers row 0 (0x006956C1), and row 0's State decides.
    #[test]
    fn play_overlay_animation_0x00659300_no_animation_base_reads_row_0() {
        let playing = crate::animation::play::get_playing_animation(None);
        assert_eq!(playing, 0);
        assert!(!script_command_play_overlay_animation(&StateRows, playing));
    }

    /// The 5.0 blend (0x00AE7308, pushed at 0x0065939F): the weight rises to 1 over 1/5 s and holds.
    #[test]
    fn play_overlay_animation_0x00659300_rises_at_a_blend_of_5() {
        assert!((OVERRIDE_RISE - 1.0 / 5.0).abs() < 1e-6);
        assert!((layer_weight(0.1, false) - 0.5).abs() < 1e-6);
        assert_eq!(layer_weight(0.2, false), OVERRIDE_WEIGHT);
        assert_eq!(layer_weight(1.0, false), OVERRIDE_WEIGHT);
    }

    /// `AnimBase::SetCurrentAnimation` (0x00A5FCC0) leaves +0x140 (`GetNextAnimation` 0x00695700): a looping row its own row,
    /// a one-shot its TransitionTo (`SetNextAnimationIfNotLooping` 0x00A5F480), a one-shot with none the next it found.
    #[test]
    fn set_current_animation_0x00a5fcc0_leaves_the_next_animation() {
        assert_eq!(next_animation(None, LOOP_ROW, &AnimRows), Some(LOOP_ROW));
        assert_eq!(next_animation(Some(PAUSE_ROW), ENTER_ROW, &AnimRows), Some(LOOP_ROW));
        assert_eq!(next_animation(Some(LOOP_ROW), GESTURE_ROW, &AnimRows), Some(LOOP_ROW));
        assert_eq!(next_animation(None, GESTURE_ROW, &AnimRows), None);
    }

    /// Rows for `GetAnimTransitionTo` (0x005CA6B0): TransitionTo cells, a row with other columns only, and other tables'
    /// TransitionTo cells that must not be read.
    struct TransitionRows;

    impl Data for TransitionRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_ANIMATIONS, "TransitionTo", 10) => Some(11),
                (TABLE_ANIMATIONS, "TransitionTo", 12) => Some(-3),
                (TABLE_ANIMATIONS, "TransitionTo", 13) => Some(0x10005),
                (TABLE_ANIMATIONS, "Replacement" | "State" | "Type", 20) => Some(21),
                (TABLE_ANIMATIONS, "TransitionTo", 30) => Some(0),
                (t, "TransitionTo", 20 | 30) if t != TABLE_ANIMATIONS => Some(99),
                _ => None,
            }
        }
        fn m2da_float(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<String> {
            None
        }
    }

    /// `GdaTables::GetAnimTransitionTo` (0x005CA6B0): a read cell is returned as it is, whatever its value (0x005CA6D4).
    #[test]
    fn get_anim_transition_to_0x005ca6b0_gives_the_cell_as_it_is() {
        assert_eq!(row_transition(&TransitionRows, 10), 11);
        assert_eq!(row_transition(&TransitionRows, 12), -3);
        assert_eq!(row_transition(&TransitionRows, 13), 0x10005);
    }

    /// No TransitionTo cell, or no such row, gives 0 (0x005CA6D9).
    #[test]
    fn get_anim_transition_to_0x005ca6b0_without_a_cell_is_zero() {
        assert_eq!(row_transition(&TransitionRows, 20), 0);
        assert_eq!(row_transition(&TransitionRows, 999), 0);
        assert_eq!(row_transition(&TransitionRows, 0), 0);
    }

    /// Only the Animations table's (worksheet 0, PUSH 0 at 0x005CA6C9) TransitionTo column (0xFFC372E7) is read: the row's
    /// other columns and another table's TransitionTo do not answer.
    #[test]
    fn get_anim_transition_to_0x005ca6b0_reads_only_the_animations_transition_to() {
        assert_eq!(row_transition(&TransitionRows, 20), 0);
        assert_eq!(row_transition(&TransitionRows, 30), 0);
    }

    /// The full cell goes to `SetNextAnimationIfNotLooping` (0x00A5F480), which keeps its low word (0x00A5F49F): the mask is
    /// the caller's, not `GetAnimTransitionTo`'s.
    #[test]
    fn the_transition_cell_is_masked_by_its_caller_not_by_get_anim_transition_to() {
        assert_eq!(row_transition(&TransitionRows, 13), 0x10005);
        assert_eq!(next_animation(None, 13, &TransitionRows), Some(5));
        // A 0 cell keeps the next the caller found.
        assert_eq!(next_animation(Some(7), 30, &TransitionRows), Some(7));
    }

    /// A creature that has switched to two weapons lands off-hand blows with off-hand rows: the mask follows its weapon style now
    /// (`GetSwingResults` 0x006A40D0), so an off-hand-only hit asks for the off hand's rows, and any other style takes any row.
    #[test]
    fn dual_weapons_swing_the_hand_that_landed() {
        assert_eq!(swing_hand_mask(2, [false, true]), 2);
        assert_eq!(swing_hand_mask(2, [true, false]), 1);
        assert_eq!(swing_hand_mask(2, [true, true]), 3);
        for style in [0, 1, 3] {
            assert_eq!(swing_hand_mask(style, [false, true]), 3);
        }
    }

    /// An ability's tree order with no name asks nothing (0x006B5B3E), the others come out in order and once; a creature with no
    /// figure drops what it asked.
    #[test]
    fn tree_orders_with_no_name_are_dropped() {
        use crate::world::properties::TreeOrder;
        use crate::world::state::object::ObjectType;
        let mut world = World::default();
        let module = world.module();
        let c = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let order = |kind, name: &str| TreeOrder::Apply {
            kind,
            name: name.into(),
        };
        world.get_mut(c).unwrap().creature.tree_orders = vec![order(0, ""), order(0, "a"), order(2, "a")];
        let due = due_tree_orders(world.get_mut(c).unwrap());
        assert_eq!(due, [order(0, "a"), order(2, "a")]);
        assert!(due_tree_orders(world.get_mut(c).unwrap()).is_empty());
        world.get_mut(c).unwrap().creature.tree_orders = vec![order(0, "a")];
        drop_undrawn_blend_trees(&mut world, &HashSet::new());
        assert!(world.get(c).unwrap().creature.tree_orders.is_empty());
    }

    fn command(kind: i32, run: bool) -> CommandData {
        let mut c = CommandData {
            kind,
            ..CommandData::default()
        };
        c.set_flag(FLAG_RUN, run);
        c
    }

    fn line(points: &[(f32, f32)]) -> Vec<Vec3> {
        points.iter().map(|&(x, y)| Vec3::new(x, y, 0.0)).collect()
    }

    /// The cache answers for the arrangement the list is in: a row loaded for one is not another's, and after a change a known
    /// row takes the clip already made for the file the new list finds it in.
    #[test]
    fn a_row_loaded_for_one_arrangement_is_not_anothers() {
        let mut cache = ClipCache::new([]);
        cache.arrange(|t| t.add("a"), |_, _| None);
        cache.insert_loaded(250, (5u32, 2.1));
        cache.insert_file("a.250.ani", (5, 2.1));
        assert_eq!(cache.get(&250), Some(&(5, 2.1)));
        cache.arrange(|t| t.add("b"), |_, _| None);
        assert_eq!(
            cache.get(&250),
            None,
            "the list changed and the row's file is not known"
        );
        cache.arrange(
            |t| t.move_tree("b", 0),
            |_, row| (row == 250).then(|| "a.250.ani".to_owned()),
        );
        assert_eq!(
            cache.get(&250),
            Some(&(5, 2.1)),
            "found again in the new order, its clip already made"
        );
        assert!(cache.iter().any(|(row, _)| *row == 250));
    }

    /// A list replaced by another (a figure drawn again keeps the animation set) finds the known rows again among the clips made,
    /// by the files the new list gives them.
    #[test]
    fn a_replaced_list_finds_the_known_rows_by_their_files() {
        let file_of = |set: &TreeSet, row: i32| set.ask("", |t| (row == 7).then(|| format!("{t}.7.ani")));
        let mut cache = ClipCache::new([]);
        cache.arrange(|t| t.add("a"), file_of);
        cache.insert(7, (3u32, 1.5));
        let mut other = TreeSet::default();
        other.add("a");
        other.add("b");
        // The new list's first tree is the same: the row's clip is its own; a list with a new first tree has none made.
        cache.replace_trees(other, file_of);
        assert_eq!(cache.get(&7), Some(&(3, 1.5)));
        let mut first_b = TreeSet::default();
        first_b.add("b");
        cache.replace_trees(first_b, file_of);
        assert_eq!(cache.get(&7), None);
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
        assert!(!run_flag(&command(crate::game::commands::INTERACT, false)));
    }

    /// `MovementPath::IsLongPath` (0x00A62E00): 5 waypoints or more is long at once (0x00A62E34 `CMP ESI, 5; JL`), the ends,
    /// the legs and the limit never read: five points 0.1 m apart ending on their goal, at a limit of 100 m.
    #[test]
    fn is_long_path_five_waypoints_or_more_is_long() {
        let five = line(&[(0.0, 0.0), (0.1, 0.0), (0.2, 0.0), (0.3, 0.0), (0.4, 0.0)]);
        assert!(is_long_path(Vec3::ZERO, Vec3::ZERO, &five, 100.0));
        let mut six = five.clone();
        six.push(Vec3::new(0.5, 0.0, 0.0));
        assert!(is_long_path(Vec3::ZERO, Vec3::ZERO, &six, 100.0));
        // Four is not enough on its own.
        assert!(!is_long_path(Vec3::ZERO, Vec3::ZERO, &five[..4], 100.0));
    }

    /// 0x00A62E19 (no vector) and 0x00A62E44 (`CMP ESI, 2; JL`): under two waypoints is short, however far the stored goal.
    #[test]
    fn is_long_path_under_two_waypoints_is_short() {
        let far = Vec3::new(50.0, 0.0, 0.0);
        assert!(!is_long_path::<Vec3>(Vec3::ZERO, far, &[], 2.0));
        assert!(!is_long_path(Vec3::ZERO, far, &line(&[(0.0, 0.0)]), 2.0));
    }

    /// 0x00A62E50-0x00A62E97: the stored start (+0x60) against the stored goal (+0x30) on the ground, not the waypoints' ends;
    /// height does not count.
    #[test]
    fn is_long_path_stored_ends_past_the_limit_on_the_ground_is_long() {
        let short_legs = line(&[(0.0, 0.0), (1.0, 0.0)]);
        assert!(is_long_path(Vec3::ZERO, Vec3::new(2.5, 0.0, 0.0), &short_legs, 2.0));
        assert!(is_long_path(Vec3::ZERO, Vec3::new(0.0, -2.5, 0.0), &short_legs, 2.0));
        // Waypoints whose ends are 2.1 m apart, but the stored ends 0.5 m: the legs' squares 1.44 + 0.81 = 2.25 under 4.
        let bent = line(&[(0.0, 0.0), (1.2, 0.0), (2.1, 0.0)]);
        assert!(!is_long_path(Vec3::ZERO, Vec3::new(0.5, 0.0, 0.0), &bent, 2.0));
        // Height ignored: 1.9 m on the ground, 5 m up.
        assert!(!is_long_path(Vec3::ZERO, Vec3::new(1.9, 0.0, 5.0), &short_legs, 2.0));
        assert!(!is_long_path(
            Vec3::new(0.0, 0.0, -9.0),
            Vec3::new(1.9, 0.0, 9.0),
            &short_legs,
            2.0
        ));
    }

    /// 0x00A62E90-0x00A62E97 (`FCOMPP; TEST AH, 5; JNP`): only strictly over the limit; the ends exactly 2 m apart are not long.
    #[test]
    fn is_long_path_ends_exactly_at_the_limit_are_short() {
        let path = line(&[(0.0, 0.0), (1.0, 0.0)]);
        assert!(!is_long_path(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), &path, 2.0));
        assert!(!is_long_path(Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0), &path, 5.0));
        assert!(is_long_path(Vec3::ZERO, Vec3::new(3.0, 4.1, 0.0), &path, 5.0));
    }

    /// 0x00A62EA8-0x00A62F16: the legs' squared ground lengths summed (sic, not their lengths), each added and tested in turn.
    #[test]
    fn is_long_path_sums_the_squares_of_the_legs() {
        let (o, near) = (Vec3::ZERO, Vec3::new(0.1, 0.0, 0.0));
        // 1.5^2 + 1.5^2 = 4.5 over 4.
        assert!(is_long_path(o, near, &line(&[(0.0, 0.0), (1.5, 0.0), (0.0, 0.0)]), 2.0));
        // Lengths 2.4 m, over 2, but squares 1.44 + 1.44 = 2.88 under 4: short.
        assert!(!is_long_path(
            o,
            near,
            &line(&[(0.0, 0.0), (1.2, 0.0), (0.0, 0.0)]),
            2.0
        ));
        // Three legs of 1.2 m: 4.32 over 4, reached at the last leg.
        assert!(is_long_path(
            o,
            near,
            &line(&[(0.0, 0.0), (1.2, 0.0), (0.0, 0.0), (1.2, 0.0)]),
            2.0
        ));
        // A leg's height ignored: a 1.9 m leg climbing 5 m, 3.61 under 4.
        assert!(!is_long_path(o, near, &[Vec3::ZERO, Vec3::new(1.9, 0.0, 5.0)], 2.0));
        // One leg past the limit alone: its square over 4.
        assert!(is_long_path(o, near, &line(&[(0.0, 0.0), (0.0, 2.1)]), 2.0));
    }

    /// 0x00A62F25: neither the ends nor the summed legs over the squared limit is short.
    #[test]
    fn is_long_path_neither_over_is_short() {
        let path = line(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
        assert!(!is_long_path(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), &path, 2.0));
    }

    /// 0x00A62E58 (`FMUL ST0`): the limit is squared before every compare, so its sign does not matter.
    #[test]
    fn is_long_path_limit_sign_does_not_matter() {
        let path = line(&[(0.0, 0.0), (1.0, 0.0)]);
        for goal in [Vec3::new(1.5, 0.0, 0.0), Vec3::new(2.5, 0.0, 0.0)] {
            assert_eq!(
                is_long_path(Vec3::ZERO, goal, &path, -2.0),
                is_long_path(Vec3::ZERO, goal, &path, 2.0)
            );
        }
        assert!(is_long_path(Vec3::ZERO, Vec3::new(2.5, 0.0, 0.0), &path, -2.0));
        assert!(!is_long_path(Vec3::ZERO, Vec3::new(1.5, 0.0, 0.0), &path, -2.0));
    }

    /// 0x00A62E97 and 0x00A62F16: an unordered compare sets C0 and C2 both, so `JNP` is not taken: a NaN is never long.
    #[test]
    fn is_long_path_nan_is_never_long() {
        let nan = Vec3::new(f32::NAN, 0.0, 0.0);
        let path = line(&[(0.0, 0.0), (1.0, 0.0)]);
        assert!(!is_long_path(Vec3::ZERO, nan, &path, 2.0));
        assert!(!is_long_path(
            Vec3::ZERO,
            Vec3::new(0.5, 0.0, 0.0),
            &[Vec3::ZERO, nan],
            2.0
        ));
        assert!(!is_long_path(Vec3::ZERO, Vec3::new(9.0, 0.0, 0.0), &path, f32::NAN));
    }

    /// `CSSubActionHandler::MoveUpdate` (0x007A9130) asks with 2.0 m (`LONG_PATH_LIMIT`): a two-point walk with its goal 2 m
    /// off does not run, 2.5 m off does, even with its flag set.
    #[test]
    fn is_long_path_move_update_asks_with_two_metres() {
        let path = line(&[(0.0, 0.0), (1.0, 0.0)]);
        assert!(!runs(
            true,
            false,
            Vec3::ZERO,
            Vec3::new(LONG_PATH_LIMIT, 0.0, 0.0),
            &path
        ));
        assert!(runs(true, false, Vec3::ZERO, Vec3::new(2.5, 0.0, 0.0), &path));
    }

    #[test]
    fn a_walk_runs_on_its_flag_or_in_combat_when_long() {
        let far = line(&[(0.0, 0.0), (10.0, 0.0)]);
        let near = line(&[(0.0, 0.0), (1.0, 0.0)]);
        let (o, to) = (Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0));
        assert!(runs(true, false, o, to, &far));
        assert!(runs(false, true, o, to, &far));
        assert!(!runs(false, false, o, to, &far));
        assert!(!runs(true, true, o, Vec3::new(1.0, 0.0, 0.0), &near));
    }

    /// Vanilla's quick draw (anim_combat 177, a 1.1333 s clip) ended its command 0.93 s after its start (Eluvian, Lyna, the
    /// basement), its exit (101, the same clip length) 0.92 s: the clip's length less a fifth (0x007A26E0 sets flag 3).
    #[test]
    fn a_draws_step_is_its_clip_less_a_fifth() {
        assert!((stance_step(1.13333) - 0.907).abs() < 1e-4);
        assert!((stance_step(1.0) - 0.8).abs() < 1e-6);
    }

    /// A BlendStart takes a layer's weight down at the 3.0 blend (a third of a second from full), to the floor and no lower; a
    /// clip with none holds to its end.
    #[test]
    fn a_blend_start_fades_the_layer_out() {
        assert_eq!(layer_weight_fading(0.8, true, None), 1.0);
        assert_eq!(layer_weight_fading(0.8, true, Some(0.9)), 1.0);
        assert!((layer_weight_fading(1.0, true, Some(0.7)) - 0.1).abs() < 1e-5);
        assert_eq!(layer_weight_fading(1.2, true, Some(0.7)), BLEND_START_WEIGHT);
        // Fired while still rising: it falls from where it was.
        let w = layer_weight_fading(0.2, true, Some(0.1));
        assert_eq!(w, BLEND_START_WEIGHT);
    }

    /// `DrawOrSheathe` 0x007A26E0: flag 0 and the combat state 1 end it (0x007A273A); a state that is set but not 1 does not.
    #[test]
    fn draw_or_sheathe_skips_on_flag_in_combat() {
        assert!(stance_skipped(true, 1));
        assert!(!stance_skipped(true, 2));
        assert!(!stance_skipped(false, 1));
    }

    /// `DrawOrSheathe` 0x007A26E0: any combat state but 0 makes the quick rows (0x007A2815), not only 1.
    #[test]
    fn draw_or_sheathe_quick_rows_on_a_nonzero_state() {
        let has = |_| true;
        assert_eq!(
            draw_or_sheathe_step(true, 2, has),
            StanceStep::Clip(QUICK_DRAW_ANIMATION)
        );
        assert_eq!(
            draw_or_sheathe_step(false, 3, has),
            StanceStep::Clip(QUICK_SHEATHE_ANIMATION)
        );
        assert_eq!(
            draw_or_sheathe_step(true, 1, has),
            StanceStep::Clip(QUICK_DRAW_ANIMATION)
        );
        assert_eq!(
            draw_or_sheathe_step(true, -1, has),
            StanceStep::Clip(QUICK_DRAW_ANIMATION)
        );
        assert_eq!(draw_or_sheathe_step(true, 0, has), StanceStep::Clip(DRAW_ANIMATION));
        assert_eq!(draw_or_sheathe_step(false, 0, has), StanceStep::Clip(SHEATHE_ANIMATION));
    }

    /// `DrawOrSheathe` 0x007A26E0: int 0 of 0 sheathes, 1 draws, any other toggles the drawn state (0x007A2745..0x007A2773).
    #[test]
    fn draw_or_sheathe_int_0_sheathes_draws_or_toggles() {
        let with = |mode: i32| CommandData {
            ints: vec![mode],
            ..CommandData::default()
        };
        assert!(!sheathing_drawn(&with(0), true));
        assert!(!sheathing_drawn(&with(0), false));
        assert!(sheathing_drawn(&with(1), false));
        assert!(sheathing_drawn(&with(1), true));
        assert!(sheathing_drawn(&with(2), false));
        assert!(!sheathing_drawn(&with(2), true));
        assert!(sheathing_drawn(&with(-1), false));
        assert!(!sheathing_drawn(&with(-1), true));
    }

    /// `DrawOrSheathe` 0x007A26E0: a draw with the weapons drawn, or a sheathe with them sheathed, ends at once (0x007A27DF,
    /// 0x007A27FB), whatever overlay is under way.
    #[test]
    fn draw_or_sheathe_done_at_once_where_already_as_asked() {
        assert!(stance_already(true, true, None));
        assert!(stance_already(false, false, None));
        assert!(stance_already(true, true, Some(OVERLAY_SHEATHE)));
        assert!(stance_already(false, false, Some(OVERLAY_DRAW)));
        assert!(!stance_already(true, false, None));
        assert!(!stance_already(false, true, None));
    }

    /// `DrawOrSheathe` 0x007A26E0: the draw is stopped by 108's weight alone (0x007A27E7), the sheathe by 109's alone (0x007A2803).
    #[test]
    fn draw_or_sheathe_stopped_by_its_own_halfs_overlay_only() {
        assert!(stance_already(true, false, Some(OVERLAY_DRAW)));
        assert!(!stance_already(true, false, Some(OVERLAY_SHEATHE)));
        assert!(stance_already(false, true, Some(OVERLAY_SHEATHE)));
        assert!(!stance_already(false, true, Some(OVERLAY_DRAW)));
    }

    /// `DrawOrSheathe` 0x007A26E0: a creature with the row's clip plays it (sub-action 37, 0x007A2883) with flag 3 set, so the
    /// step is the clip's length less a fifth in whole milliseconds; the hands are left to the clip.
    #[test]
    fn draw_or_sheathe_plays_the_rows_clip_for_its_length_less_a_fifth() {
        let has = |r| r == DRAW_ANIMATION || r == SHEATHE_ANIMATION;
        assert_eq!(draw_or_sheathe_step(true, 0, has), StanceStep::Clip(DRAW_ANIMATION));
        assert_eq!(draw_or_sheathe_step(false, 0, has), StanceStep::Clip(SHEATHE_ANIMATION));
        assert!((stance_step(1.5) - 1.2).abs() < 1e-6);
        assert!((stance_step(0.0101) - 0.008).abs() < 1e-6);
    }

    /// `DrawOrSheathe` 0x007A26E0: a quick row the creature lacks gets no fall back to 100 or 101, nor to the unarmed rows, even
    /// where it has them (EBP is 177 or 178 by 0x007A28EF): the hands change and the trees follow (0x007A296D).
    #[test]
    fn draw_or_sheathe_quick_row_without_clip_does_not_fall_back() {
        let plain = |r| {
            [
                DRAW_ANIMATION,
                SHEATHE_ANIMATION,
                UNARMED_DRAW_ANIMATION,
                UNARMED_SHEATHE_ANIMATION,
            ]
            .contains(&r)
        };
        assert_eq!(
            draw_or_sheathe_step(true, 1, plain),
            StanceStep::Hands { unarmed: None }
        );
        assert_eq!(
            draw_or_sheathe_step(false, 2, plain),
            StanceStep::Hands { unarmed: None }
        );
    }

    /// `DrawOrSheathe` 0x007A26E0: the clipless path's combat trees follow the new state (`SetCombatTrees(!was)`, 0x007A296D), the
    /// unarmed rows asking the same of `Play` (0x006AA7E0): on for a draw, off for a sheathe.
    #[test]
    fn draw_or_sheathe_unarmed_rows_ask_the_new_states_trees() {
        assert_eq!(combat_trees_asked_by(UNARMED_DRAW_ANIMATION), Some(true));
        assert_eq!(combat_trees_asked_by(UNARMED_SHEATHE_ANIMATION), Some(false));
        assert_eq!(combat_trees_asked_by(QUICK_DRAW_ANIMATION), None);
        assert_eq!(combat_trees_asked_by(QUICK_SHEATHE_ANIMATION), None);
    }

    /// `DrawOrSheathe` 0x007A26E0: with no clip for the row the hands are set and the unarmed 110 or 111 plays where the creature has
    /// it (0x007A28F4); for the quick rows the unarmed row is none (0x007A28F2), so the trees follow (0x007A296D).
    #[test]
    fn draw_or_sheathe_unarmed_rows() {
        let only_unarmed = |r| r == UNARMED_DRAW_ANIMATION || r == UNARMED_SHEATHE_ANIMATION;
        assert_eq!(
            draw_or_sheathe_step(true, 0, only_unarmed),
            StanceStep::Hands {
                unarmed: Some(UNARMED_DRAW_ANIMATION)
            }
        );
        assert_eq!(
            draw_or_sheathe_step(false, 0, only_unarmed),
            StanceStep::Hands {
                unarmed: Some(UNARMED_SHEATHE_ANIMATION)
            }
        );
        assert_eq!(
            draw_or_sheathe_step(true, 1, only_unarmed),
            StanceStep::Hands { unarmed: None }
        );
        assert_eq!(
            draw_or_sheathe_step(true, 0, |_| false),
            StanceStep::Hands { unarmed: None }
        );
    }

    /// A draw that must not be made.
    fn no_draw() -> u32 {
        panic!("rand() is not called here")
    }

    /// A swing table's rows: four for a main-hand hit (10 to 13), two for a main-hand miss (20, 21), one for an off-hand hit
    /// (30), none for an off-hand miss.
    fn swing_rows() -> Vec<crate::game::swing::AnimRow> {
        let row = |wield, result, animation| crate::game::swing::AnimRow {
            wield,
            result,
            animation,
        };
        vec![
            row(1, 1, 10),
            row(1, 3, 20),
            row(1, 1, 11),
            row(2, 1, 30),
            row(1, 1, 12),
            row(1, 3, 21),
            row(1, 1, 13),
        ]
    }

    /// [`swing_rows`] as a table 104 whose rows follow a row 0 with this AttackerAnimation.
    struct SwingData(Option<i32>);

    impl crate::world::game::Data for SwingData {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != crate::game::swing::SWING_TABLE {
                return None;
            }
            if row == crate::game::swing::NO_LIST_ANSWER {
                return if column == "AttackerAnimation" { self.0 } else { None };
            }
            let r = swing_rows().get(usize::try_from(row - 1).ok()?).copied()?;
            match column {
                "WeaponWield" => i32::try_from(r.wield).ok(),
                "AttackerResult" => i32::try_from(r.result).ok(),
                "AttackerAnimation" => Some(r.animation),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == crate::game::swing::SWING_TABLE).then(|| swing_rows().len() as i32 + 1)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == crate::game::swing::SWING_TABLE).then_some(index)
        }
    }

    /// `CombatAnimTable::PickNonRepeating` 0x00A3AFE0: a key with no rows (no list, or an empty one: 0x00A3AFF5..0x00A3B011)
    /// answers the table's row 0 (`XOR EAX, EAX` at 0x00A3B0C6) with no draw, and the attacker's kept pick stays. The swing
    /// reads that row's AttackerAnimation as any picked row's (0x007A8A47): here 55, and 0 where the row has none. It is not
    /// Attack v1.
    #[test]
    fn pick_non_repeating_0x00a3afe0_with_no_rows_answers_the_tables_row_0_and_keeps_the_last() {
        let table = crate::game::swing::CombatAnimTable::load(&SwingData(Some(55)));
        let mut p = SwingPick::default();
        assert_eq!(p.pick_non_repeating(&table, 1, 1, || 2), 12);
        assert_eq!(
            p.pick_non_repeating(&table, 3, 2, no_draw),
            55,
            "an off-hand miss has no rows"
        );
        assert_eq!(p.pick_non_repeating(&table, 1, 0, no_draw), 55, "no hand landed");
        // The kept pick is still index 2 of the main-hand hits: the same key steps past it, (2 + 1 + 0 % 2) % 4.
        assert_eq!(p.pick_non_repeating(&table, 1, 1, || 0), 13);

        let bare = crate::game::swing::CombatAnimTable::load(&SwingData(None));
        assert_eq!(
            SwingPick::default().pick_non_repeating(&bare, 3, 2, no_draw),
            0,
            "row 0 without an animation"
        );
        let made = crate::game::swing::CombatAnimTable::new(swing_rows());
        assert_eq!(SwingPick::default().pick_non_repeating(&made, 3, 2, no_draw), 0);
    }

    /// `CombatAnimTable::PickAnimation` 0x00A3B0D0: the answer is a row filed under the swing's key, its hands all among the
    /// ones that landed (0x00A3B5F4) and its result the swing's exactly (0x00A3B5FB): a miss plays no hit's row, a main-hand
    /// swing no off-hand row, and both hands (every creature that does not dual wield) the rows of either.
    #[test]
    fn pick_animation_0x00a3b0d0_answers_a_row_of_the_swings_result_and_hands() {
        let table = crate::game::swing::CombatAnimTable::new(swing_rows());
        let picks = |result: i32, mask: u8| -> Vec<i32> {
            (0..10)
                .map(|draw| SwingPick::default().pick_non_repeating(&table, result, mask, || draw))
                .collect()
        };
        assert!(picks(3, 1).iter().all(|a| [20, 21].contains(a)), "{:?}", picks(3, 1));
        assert!(picks(1, 1).iter().all(|a| [10, 11, 12, 13].contains(a)));
        assert!(picks(1, 2).iter().all(|a| *a == 30));
        let both = picks(1, 3);
        assert!(both.iter().all(|a| [10, 11, 12, 13, 30].contains(a)), "{both:?}");
        assert!(
            both.contains(&30) && both.contains(&10),
            "both hands take the rows of either: {both:?}"
        );
    }

    /// `PickAnimation` (0x00A3B0D0) packs the result list first and the wield list second (`PackKeyFromLists` 0x00A3A440):
    /// the hands sit above the result, so hands 1 with result 2 is not hands 2 with result 1.
    #[test]
    fn pick_animation_0x00a3b0d0_keys_the_hands_above_the_result() {
        let row = |wield, result, animation| crate::game::swing::AnimRow {
            wield,
            result,
            animation,
        };
        let table = crate::game::swing::CombatAnimTable::new(vec![row(1, 2, 40), row(2, 1, 50)]);
        assert_eq!(SwingPick::default().pick_non_repeating(&table, 2, 1, no_draw), 40);
        assert_eq!(SwingPick::default().pick_non_repeating(&table, 1, 2, no_draw), 50);
    }

    /// `PickAnimation` (0x00A3B0D0) hands the key to `PickNonRepeating` (0x00A3B0F1): with two or more rows, the same key
    /// twice running never answers the row it answered last, whatever `rand()` draws.
    #[test]
    fn pick_animation_0x00a3b0d0_never_repeats_the_last_row_for_the_same_key() {
        let table = crate::game::swing::CombatAnimTable::new(swing_rows());
        for (result, mask) in [(1, 1), (3, 1)] {
            for first in 0..8 {
                for second in 0..8 {
                    let mut p = SwingPick::default();
                    let a = p.pick_non_repeating(&table, result, mask, || first);
                    let b = p.pick_non_repeating(&table, result, mask, || second);
                    assert_ne!(a, b, "result {result}, mask {mask}, draws {first} then {second}");
                }
            }
        }
    }

    /// `PickAnimation` (0x00A3B0D0) passes the attacker's id, and the pick is kept per attacker (the map at +0x50): one
    /// attacker's swing leaves another's next pick a fresh one, which may be the row the first just played.
    #[test]
    fn pick_animation_0x00a3b0d0_keeps_the_last_pick_per_attacker() {
        let table = crate::game::swing::CombatAnimTable::new(swing_rows());
        let (mut one, mut other) = (SwingPick::default(), SwingPick::default());
        assert_eq!(one.pick_non_repeating(&table, 1, 1, || 2), 12);
        assert_eq!(
            other.pick_non_repeating(&table, 1, 1, || 2),
            12,
            "a fresh pick, rand() % 4"
        );
        assert_ne!(
            one.pick_non_repeating(&table, 1, 1, || 3),
            12,
            "the first still steps past its own"
        );
    }

    /// `CombatAnimTable::PickNonRepeating` 0x00A3AFE0: a key with one row answers that row with no draw and stores nothing (JBE
    /// at 0x00A3B047), so the pick kept for another key is still there.
    #[test]
    fn pick_non_repeating_0x00a3afe0_with_one_row_answers_it_and_keeps_the_last() {
        let table = crate::game::swing::CombatAnimTable::new(swing_rows());
        let mut p = SwingPick::default();
        assert_eq!(p.pick_non_repeating(&table, 1, 1, || 2), 12);
        assert_eq!(p.pick_non_repeating(&table, 1, 2, no_draw), 30);
        assert_eq!(
            p.pick_non_repeating(&table, 1, 1, || 0),
            13,
            "index 2 still stepped from"
        );
    }

    /// `CombatAnimTable::PickNonRepeating` 0x00A3AFE0: the answer is the row at the picked index of the key's list, in the
    /// list's order (0x00A3B0A6..0x00A3B0A9), which is the table's for one key.
    #[test]
    fn pick_non_repeating_0x00a3afe0_answers_the_row_at_the_index_in_the_lists_order() {
        let table = crate::game::swing::CombatAnimTable::new(swing_rows());
        let rows: Vec<i32> = (0..4)
            .map(|draw| SwingPick::default().pick_non_repeating(&table, 1, 1, || draw))
            .collect();
        assert_eq!(rows, [10, 11, 12, 13]);
        let mut p = SwingPick::default();
        assert_eq!(p.pick_non_repeating(&table, 3, 1, || 1), 21);
        assert_eq!(
            p.pick_non_repeating(&table, 3, 1, no_draw),
            20,
            "two rows: the other one"
        );
    }

    /// One row: that row, no draw, and the kept pick left as it was (JBE at 0x00A3B047 skips the draw and the store).
    #[test]
    fn pick_non_repeating_0x00a3afe0_with_one_row_takes_it_and_keeps_nothing() {
        let mut p = SwingPick::default();
        assert_eq!(p.pick(5, 1, 1, || 3), 3);
        assert_eq!(p.pick(1, 1, 1, no_draw), 0);
        assert_eq!(p.pick(5, 1, 1, || 0), 4, "still stepping from 3: (3 + 1 + 0) % 5");
    }

    /// A key other than the last (or nothing kept) takes one rand() modulo the count (0x00A3B06E, DIV at 0x00A3B079): the
    /// last index may come again.
    #[test]
    fn pick_non_repeating_0x00a3afe0_a_new_key_takes_one_draw_modulo_the_count() {
        let mut p = SwingPick::default();
        let mut draws = vec![7];
        assert_eq!(p.pick(4, 1, 1, || draws.remove(0)), 3, "7 % 4");
        assert!(draws.is_empty());
        let mut draws = vec![3];
        assert_eq!(
            p.pick(4, 3, 1, || draws.remove(0)),
            3,
            "another key: the same index may come"
        );
        assert!(draws.is_empty());
    }

    /// Two rows and the same key: the other row, (last + 1) % 2, with no draw (0x00A3B04F..0x00A3B066).
    #[test]
    fn pick_non_repeating_0x00a3afe0_with_two_rows_alternates_without_a_draw() {
        let mut p = SwingPick::default();
        assert_eq!(p.pick(2, 1, 1, || 1), 1);
        assert_eq!(p.pick(2, 1, 1, no_draw), 0);
        assert_eq!(p.pick(2, 1, 1, no_draw), 1);
    }

    /// More than two rows and the same key: (last + 1 + rand() % (n - 2)) % n (0x00A3B057..0x00A3B079), never the last
    /// index nor the one before it.
    #[test]
    fn pick_non_repeating_0x00a3afe0_with_more_rows_skips_the_last_and_the_one_before() {
        for (last, draw, want) in [(3, 0, 4), (3, 1, 0), (3, 2, 1), (3, 5, 1), (4, 2, 2), (0, 2, 3)] {
            let mut p = SwingPick::default();
            assert_eq!(p.pick(5, 1, 1, || last), last as usize);
            let got = p.pick(5, 1, 1, || draw);
            assert_eq!(got, want, "last {last}, draw {draw}");
            assert_ne!(got, last as usize);
            assert_ne!(got, (last as usize + 4) % 5);
        }
    }

    /// After a pick of two or more rows the attacker keeps (index, key) (0x00A3B08B..0x00A3B08D): another key replaces it and
    /// the earlier key is forgotten.
    #[test]
    fn pick_non_repeating_0x00a3afe0_keeps_one_pick_and_another_key_replaces_it() {
        let mut p = SwingPick::default();
        assert_eq!(p.pick(3, 1, 1, || 1), 1);
        assert_eq!(p.pick(3, 3, 1, || 1), 1);
        assert_eq!(
            p.pick(3, 1, 1, || 0),
            0,
            "key 1 forgotten: at random, 0 % 3, not stepped from 1"
        );
        assert_eq!(p.pick(3, 1, 1, || 0), 1, "now kept: (0 + 1 + 0) % 3");
    }

    /// The key is the packed hands and result (`PackKey` 0x00A3A340): the same result with other hands is another key.
    #[test]
    fn pick_non_repeating_0x00a3afe0_other_hands_are_another_key() {
        let mut p = SwingPick::default();
        assert_eq!(p.pick(2, 1, 1, || 0), 0);
        assert_eq!(p.pick(2, 1, 2, || 0), 0, "another key: drawn, not alternated");
        assert_eq!(p.pick(2, 1, 2, no_draw), 1);
    }

    /// The kept pick is per attacker (map +0x50 by attackerId): one attacker's picks leave another's alone.
    #[test]
    fn pick_non_repeating_0x00a3afe0_keeps_a_pick_per_attacker() {
        let (mut a, mut b) = (SwingPick::default(), SwingPick::default());
        assert_eq!(a.pick(2, 1, 1, || 1), 1);
        assert_eq!(b.pick(2, 1, 1, || 1), 1, "b has nothing kept: drawn");
        assert_eq!(a.pick(2, 1, 1, no_draw), 0);
        assert_eq!(b.pick(2, 1, 1, no_draw), 0);
    }

    /// The draws are the C runtime's `rand()` (0x008E6A8E), the shared stream: a pick that draws moves it once, one that does not
    /// leaves it.
    #[test]
    fn pick_non_repeating_0x00a3afe0_draws_from_the_shared_crt_stream() {
        let mut stream = crate::random::Randoms::default();
        let mut other = stream;
        let mut p = SwingPick::default();
        let want = other.crt_rand() as usize % 3;
        assert_eq!(p.pick(3, 1, 1, || stream.crt_rand()), want);
        assert_eq!(stream, other, "one draw");
        p.pick(1, 1, 1, || stream.crt_rand());
        assert_eq!(stream, other, "one row: no draw");
        let mut q = SwingPick::default();
        q.pick(2, 1, 1, || 0);
        q.pick(2, 1, 1, || stream.crt_rand());
        assert_eq!(stream, other, "two rows, the same key: no draw");
    }

    /// A world with an area, the hero in it and inactive, and `n` creatures in the area.
    fn lod_world(n: usize) -> (World, Vec<u32>) {
        use crate::world::state::object::ObjectType;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.get_mut(hero).unwrap().active = false;
        let ids = (0..n)
            .map(|_| w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO))
            .collect();
        (w, ids)
    }

    /// A pass outside explore and cutscenes, no fade time.
    fn lod_cx() -> PassContext {
        PassContext {
            explore: false,
            cutscene: false,
            dt: 0.0,
            game_dt: 0.0,
        }
    }

    /// Class 2 candidates, all within band 0's edge.
    fn near(ids: &[u32]) -> Vec<Candidate> {
        ids.iter()
            .enumerate()
            .map(|(i, &id)| Candidate {
                id,
                distance: 1.0 + i as f32,
                class: 2,
            })
            .collect()
    }

    /// A clock that moves `step` ms at each reading.
    fn ticking(step: u64) -> impl FnMut() -> u64 {
        let mut now = 0;
        move || {
            now += step;
            now
        }
    }

    /// `LodManager::Update` 0x00619060: dt is taken off the timer (0x00619070..0x0061907C) and the pass is due only when the
    /// result is strictly below 0 (FCOMPP, TEST AH,0x41, JNZ at 0x00619088): exactly 0 and NaN are not due.
    #[test]
    fn lod_manager_update_0x00619060_is_due_only_strictly_below_zero() {
        let mut timer = BandCountdown::default();
        assert!(!timer.update(0.0), "0 - 0 is 0, not below");
        assert!(timer.update(0.001), "below 0");
        assert!(
            !timer.update(crate::rendering::lod_band::BAND_PERIOD),
            "the reload less itself is exactly 0: not due"
        );
        assert!(timer.update(0.001), "then any time more is due");
        assert!(!timer.update(f32::NAN), "NaN compares unordered: not due");
    }

    /// When due the timer is written the third of a second at 0x00B03C10 (0x0061908E..0x00619094): what went below 0 is not
    /// carried over, so after a huge dt the next pass waits a whole interval.
    #[test]
    fn lod_manager_update_0x00619060_reload_drops_the_overshoot() {
        let mut timer = BandCountdown::default();
        assert!(timer.update(10.0));
        assert!(
            !timer.update(crate::rendering::lod_band::BAND_PERIOD / 2.0),
            "reloaded to the interval, not left at -10"
        );
        assert!(
            !timer.update(crate::rendering::lod_band::BAND_PERIOD / 2.0),
            "the interval taken exactly: 0 is not due"
        );
        assert!(timer.update(0.001));
    }

    /// The constructor 0x00618CC0 leaves the timer 0.0: a fresh manager's first call with time is due and rebuilds; a call
    /// with none is not.
    #[test]
    fn lod_manager_update_0x00619060_fresh_manager_is_due_at_the_first_call_with_time() {
        let (mut w, ids) = lod_world(1);
        let mut m = LodManager::default();
        let mut clock = ticking(0);
        assert!(!m.update(&mut w, 0.0, lod_cx(), |_| unreachable!("not due"), 0, &mut clock));
        assert!(m.update(&mut w, 0.01, lod_cx(), |_| Some(near(&ids)), 0, &mut clock));
        assert_eq!(crate::rendering::lod_band::band(&w, ids[0]), Some(0));
    }

    /// The timer written -1.0 (`CCObject::SetActive` 0x00698DD5, `CCParty::Add` 0x00637786): the next update is due with no
    /// time taken, the one after not.
    #[test]
    fn lod_manager_update_0x00619060_after_an_ask_is_due_with_no_time() {
        let (mut w, ids) = lod_world(1);
        let mut m = LodManager::default();
        let mut clock = ticking(0);
        assert!(m.update(&mut w, 0.01, lod_cx(), |_| None, 0, &mut clock));
        m.ask();
        assert!(m.update(&mut w, 0.0, lod_cx(), |_| Some(near(&ids)), 0, &mut clock));
        assert_eq!(crate::rendering::lod_band::band(&w, ids[0]), Some(0));
        assert!(!m.update(&mut w, 0.0, lod_cx(), |_| unreachable!("not due"), 0, &mut clock));
    }

    /// Due with an origin, `RebuildBands` 0x00618DC0 runs before `ClassifyDistancesTimed` 0x00618F80 (0x006190A4, 0x006190AB):
    /// the queues just built are classified in the same call.
    #[test]
    fn lod_manager_update_0x00619060_classifies_the_rebuilt_queues_in_the_same_call() {
        let (mut w, ids) = lod_world(3);
        let mut m = LodManager::default();
        let mut clock = ticking(0);
        assert!(m.update(&mut w, 0.5, lod_cx(), |_| Some(near(&ids)), 0, &mut clock));
        assert_eq!(m.waiting(), [0, 0, 0]);
        for &id in &ids {
            assert_eq!(crate::rendering::lod_band::band(&w, id), Some(0));
        }
    }

    /// `LodManager::UpdateOrigin` 0x006170B0: with the controlled creature in an area with a layout it answers the layout's
    /// point (+0x550, MOVAPS at 0x006170CF), and a due `LodManager::Update` rebuilds from it.
    #[test]
    fn update_origin_0x006170b0_answers_the_layout_point_and_the_pass_rebuilds() {
        let (mut w, ids) = lod_world(2);
        w.layout_origin = Some(Vec3::new(3.0, 4.0, 5.0));
        assert_eq!(update_origin(&w), Some(Vec3::new(3.0, 4.0, 5.0)));
        let mut m = LodManager::default();
        let mut clock = ticking(0);
        assert!(m.update(
            &mut w,
            0.5,
            lod_cx(),
            |w| update_origin(w).map(|_| near(&ids)),
            0,
            &mut clock
        ));
        assert_eq!(crate::rendering::lod_band::band(&w, ids[0]), Some(0));
        assert_eq!(crate::rendering::lod_band::band(&w, ids[1]), Some(0));
    }

    /// 0x006170C3: no controlled creature's area (no controlled creature, or its area id naming no area,
    /// `GetControlledCreatureArea` 0x005D6B30 null) answers false, layout point or not, and the due pass rebuilds nothing.
    #[test]
    fn update_origin_0x006170b0_without_a_controlled_creatures_area_is_none() {
        let (mut w, ids) = lod_world(1);
        w.layout_origin = Some(Vec3::new(1.0, 2.0, 3.0));
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = ids[0];
        assert_eq!(update_origin(&w), None, "an area id that names a creature is no area");
        let mut m = LodManager::default();
        let mut clock = ticking(0);
        assert!(m.update(
            &mut w,
            0.5,
            lod_cx(),
            |w| update_origin(w).map(|_| near(&ids)),
            0,
            &mut clock
        ));
        assert_eq!(crate::rendering::lod_band::band(&w, ids[0]), None, "nothing is rebuilt");

        let (mut w, _) = lod_world(0);
        w.layout_origin = Some(Vec3::new(1.0, 2.0, 3.0));
        w.party_state.selection.clear();
        assert_eq!(update_origin(&w), None, "no controlled creature");
    }

    /// 0x006170CD: the controlled creature's area with no layout point (+0x658 null) answers false.
    #[test]
    fn update_origin_0x006170b0_without_a_layout_is_none() {
        let (mut w, ids) = lod_world(1);
        w.layout_origin = None;
        assert!(crate::game::party::selection::get_controlled_creature_area(&w).is_some());
        assert_eq!(update_origin(&w), None);
        let mut m = LodManager::default();
        let mut clock = ticking(0);
        assert!(m.update(
            &mut w,
            0.5,
            lod_cx(),
            |w| update_origin(w).map(|_| near(&ids)),
            0,
            &mut clock
        ));
        assert_eq!(crate::rendering::lod_band::band(&w, ids[0]), None);
    }

    /// Due with no origin (`UpdateOrigin` 0x006170B0 false, JZ at 0x006190A0) nothing is rebuilt: the queues an earlier
    /// budget-capped pass left are kept and classified all the same.
    #[test]
    fn lod_manager_update_0x00619060_without_an_origin_classifies_the_queues_left() {
        let (mut w, ids) = lod_world(2);
        let mut m = LodManager::default();
        // A 1 ms budget with a clock moving 5 ms a reading lets one entry through.
        let mut slow = ticking(5);
        assert!(m.update(&mut w, 0.5, lod_cx(), |_| Some(near(&ids)), 1, &mut slow));
        assert_eq!(m.waiting(), [0, 0, 1]);
        assert_eq!(crate::rendering::lod_band::band(&w, ids[1]), None);
        m.ask();
        let mut clock = ticking(0);
        assert!(m.update(&mut w, 0.0, lod_cx(), |_| None, 0, &mut clock));
        assert_eq!(m.waiting(), [0, 0, 0], "the entry left is worked off, not dropped");
        assert_eq!(crate::rendering::lod_band::band(&w, ids[1]), Some(0));
    }

    /// Not due, the candidates are not asked for, and `ClassifyDistancesTimed` still runs (0x006190B8) on what waits.
    #[test]
    fn lod_manager_update_0x00619060_not_due_classifies_without_rebuilding() {
        let (mut w, ids) = lod_world(2);
        let mut m = LodManager::default();
        let mut slow = ticking(5);
        assert!(m.update(&mut w, 0.5, lod_cx(), |_| Some(near(&ids)), 1, &mut slow));
        assert_eq!(m.waiting(), [0, 0, 1]);
        let mut clock = ticking(0);
        assert!(!m.update(&mut w, 0.0, lod_cx(), |_| unreachable!("not due"), 0, &mut clock));
        assert_eq!(m.waiting(), [0, 0, 0]);
        assert_eq!(crate::rendering::lod_band::band(&w, ids[1]), Some(0));
    }

    /// `ClassifyDistancesTimed` runs once in every call, due or not (0x006190AB, 0x006190B8): under a budget that lets one entry
    /// through, each call works off exactly one.
    #[test]
    fn lod_manager_update_0x00619060_classifies_once_a_call() {
        let (mut w, ids) = lod_world(3);
        let mut m = LodManager::default();
        let mut slow = ticking(5);
        assert!(m.update(&mut w, 0.5, lod_cx(), |_| Some(near(&ids)), 1, &mut slow));
        assert_eq!(m.waiting(), [0, 0, 2], "the due call: one entry");
        assert!(!m.update(&mut w, 0.0, lod_cx(), |_| unreachable!("not due"), 1, &mut slow));
        assert_eq!(m.waiting(), [0, 0, 1], "a call not due: one more");
        assert!(!m.update(&mut w, 0.0, lod_cx(), |_| unreachable!("not due"), 1, &mut slow));
        assert_eq!(m.waiting(), [0, 0, 0]);
    }

    /// `CCCreature::FadeOutFinishedAnimation` 0x006AA8F0: the sheathe's 109 (0x6D) finished out of combat with the weapons
    /// sheathed turns the combat trees off (`SetCombatTrees(0)` at 0x006AA922).
    #[test]
    fn fade_out_finished_animation_ends_the_trees_for_a_sheathe_out_of_combat() {
        assert!(finished_animation_ends_stance(UNEQUIP_ROW, 0, false));
    }

    /// 0x006AA902: any other row's end, the draw's 108 `equip` among them, leaves the trees, whatever the combat state and the
    /// weapons say (#437).
    #[test]
    fn fade_out_finished_animation_keeps_the_trees_for_any_other_row() {
        for row in [108, UNEQUIP_ROW - 1, UNEQUIP_ROW + 1, 0] {
            for state in [0, 1, 2] {
                for drawn in [false, true] {
                    assert!(
                        !finished_animation_ends_stance(row, state, drawn),
                        "row {row}, state {state}, drawn {drawn}"
                    );
                }
            }
        }
    }

    /// `IsInCombat` 0x006A2580: in combat is the combat state exactly 1 (`SETZ` at 0x006A258B); there the trees stay, and any
    /// other state is out of combat.
    #[test]
    fn fade_out_finished_animation_keeps_the_trees_in_combat_state_1_only() {
        assert!(!finished_animation_ends_stance(UNEQUIP_ROW, 1, false));
        for state in [0, 2, -1] {
            assert!(
                finished_animation_ends_stance(UNEQUIP_ROW, state, false),
                "state {state}"
            );
        }
    }

    /// 0x006AA91C: with the weapons still drawn (`WeaponsDrawn` 0x007C34C0), the sheathe's end leaves the trees.
    #[test]
    fn fade_out_finished_animation_keeps_the_trees_with_the_weapons_drawn() {
        assert!(!finished_animation_ends_stance(UNEQUIP_ROW, 0, true));
    }

    /// The weapons' test is `WeaponsDrawn` 0x007C34C0 by the weapon-set record: a weapon and shield (record 1) with only the
    /// main hand drawn is not drawn, so the sheathe's end turns the trees off; a single weapon (record 0) with its main hand drawn
    /// keeps them.
    #[test]
    fn fade_out_finished_animation_reads_the_weapons_by_the_record() {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            module,
            Vec3::ZERO,
        );
        let o = w.get_mut(c).unwrap();
        crate::world::creature::drawn_weapons::set_weapons_drawn(
            o,
            true,
            crate::world::creature::drawn_weapons::DrawnHand::Main,
        );
        o.state.insert(crate::world::creature::drawn_weapons::WEAPON_RECORD, 1);
        assert!(finished_animation_ends_stance(
            UNEQUIP_ROW,
            0,
            crate::world::creature::drawn_weapons::weapons_drawn(o)
        ));
        o.state.insert(crate::world::creature::drawn_weapons::WEAPON_RECORD, 0);
        assert!(!finished_animation_ends_stance(
            UNEQUIP_ROW,
            0,
            crate::world::creature::drawn_weapons::weapons_drawn(o)
        ));
    }

    /// `SetCombatTrees` replays the animation playing only where the name of the tree its clip is found in changed, compared
    /// without case (0x006A82DA), and with a ModelTree or CombatModelTree empty leaves the trees as they were: no change, no replay.
    #[test]
    fn set_combat_trees_replays_only_for_a_changed_tree_0x006a82da() {
        use crate::animation::trees::{AppearanceTrees, TreeSet};
        assert!(!combat_trees_replay(Some("Humanoid"), Some("humanoid")));
        assert!(combat_trees_replay(Some("humanoid"), Some("combat_humanoid")));
        assert!(!combat_trees_replay(None, None));
        let full = AppearanceTrees {
            model: "humanoid.anb".into(),
            combat_model: "combat_humanoid.anb".into(),
            ..AppearanceTrees::default()
        };
        let mut set = TreeSet::for_appearance(&full, false, &|_| false);
        let before: Vec<String> = set.names().map(str::to_owned).collect();
        let no_combat_tree = AppearanceTrees {
            combat_model: String::new(),
            ..full
        };
        set.set_combat_trees(true, &no_combat_tree, &[]);
        assert_eq!(set.names().map(str::to_owned).collect::<Vec<_>>(), before);
    }

    /// `MovementController::SetCombatSpeed` (0x00A631D0): the byte +0xF9 takes the argument, on or off, from whatever it held
    /// (0x00A631D4), and readers see it.
    #[test]
    fn set_combat_speed_0x00a631d0_stores_the_flag_given() {
        let mut cache = ClipCache::<u32>::default();
        assert!(!cache.combat_trees(), "the constructor's flag is clear");
        cache.set_combat_flag(true);
        assert!(cache.combat_trees());
        cache.set_combat_flag(false);
        assert!(!cache.combat_trees());
    }

    /// 0x00A631D4 comes before the test of the anim controller (+0x70, 0x00A631DF): a creature with no movement clips, whose
    /// cache knows no row nor tree, still holds the flag.
    #[test]
    fn set_combat_speed_0x00a631d0_stores_the_flag_without_an_anim_controller() {
        let mut cache = ClipCache::<u32>::new([]);
        cache.set_combat_flag(true);
        assert!(cache.combat_trees());
        assert_eq!(cache.trees().names().count(), 0, "the flag alone touches no tree");
    }

    /// `SetCombatTrees` (0x006A7F30) calls `SetCombatSpeed` (0x006A7F97) and only then moves its trees: the flag set is kept
    /// through the list's change, and setting it moves no tree itself (the swap is `MovementAnimController::SetCombat`'s and
    /// `SetCombatTrees`' own).
    #[test]
    fn set_combat_speed_0x00a631d0_flag_outlives_set_combat_trees_reorder() {
        use crate::animation::trees::{AppearanceTrees, TreeSet};
        let a = AppearanceTrees {
            model: "humanoid.anb".into(),
            combat_model: "combat_humanoid.anb".into(),
            ..AppearanceTrees::default()
        };
        let mut cache = ClipCache::<u32>::default();
        cache.set_trees(TreeSet::for_appearance(&a, false, &|_| false));
        let before: Vec<String> = cache.trees().names().map(str::to_owned).collect();
        cache.set_combat_flag(true);
        assert_eq!(cache.trees().names().map(str::to_owned).collect::<Vec<_>>(), before);
        cache.arrange(|t| t.set_combat_trees(true, &a, &[]), |_, _| None);
        assert!(cache.combat_trees());
    }

    /// The same value again changes nothing: +0xF9 is rewritten as it was and `SetCombat` returns at once where its byte +0x6C
    /// already holds it (0x00A6BE48).
    #[test]
    fn set_combat_speed_0x00a631d0_same_value_changes_nothing() {
        for on in [false, true] {
            let mut cache = ClipCache::<u32>::new([(1, (7, 1.0))]);
            cache.set_combat_flag(on);
            let rows: Vec<_> = (0..3).map(|r| cache.get(&r).copied()).collect();
            cache.set_combat_flag(on);
            assert_eq!(cache.combat_trees(), on);
            assert_eq!((0..3).map(|r| cache.get(&r).copied()).collect::<Vec<_>>(), rows);
        }
    }

    /// The release of an effect's lent tree (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, `ApplyAnimationTree` kind 2): a clip
    /// playing from the tree is played again, its row if it loops, else the pause (row 1); one of the creature's own is left.
    #[test]
    fn on_sync_effect_removed_0x006b9330_replays_a_clip_of_the_lent_tree() {
        let loops = |row: i32| row == 2054;
        assert_eq!(lent_tree_replay(Some(2054), true, loops), Some(2054));
        assert_eq!(lent_tree_replay(Some(2019), true, loops), Some(1));
        assert_eq!(lent_tree_replay(None, true, loops), Some(1));
        assert_eq!(lent_tree_replay(Some(2054), false, loops), None);
    }

    #[test]
    fn a_cast_clip_that_is_the_pause_is_none() {
        let cast = CASTS[2];
        assert_eq!(
            own_clip(cast, Some("c_rat.pause.ani".into()), Some("c_rat.pause.ani")),
            None
        );
        assert_eq!(
            own_clip(cast, Some("c_golema.ua_acast.ani".into()), Some("c_golema.dormant.ani")).as_deref(),
            Some("c_golema.ua_acast.ani")
        );
        // Another row (a swing) is kept even where it is the pause's file.
        assert_eq!(
            own_clip(100, Some("c_rat.pause.ani".into()), Some("c_rat.pause.ani")).as_deref(),
            Some("c_rat.pause.ani")
        );
        assert_eq!(own_clip(cast, None, Some("p.ani")), None);
        // An evade that is the pause (the wolf's) is none.
        assert_eq!(
            own_clip(181, Some("c_wolf.pause.ani".into()), Some("c_wolf.pause.ani")),
            None
        );
    }

    /// Fixture: the finished clip's animation row.
    const DONE_ROW: i32 = 250;
    /// Fixture: another animation row, the one the object plays now.
    const OTHER_ROW: i32 = 251;

    /// A creature, active, its deactivation pending or not, lunging (its no-clip byte +0xEA set).
    fn done_creature(pending: bool) -> (World, u32) {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            module,
            Vec3::ZERO,
        );
        let o = w.get_mut(c).unwrap();
        o.active = true;
        o.deactivating = pending;
        o.creature.lunging = true;
        (w, c)
    }

    /// 0x00696C6C: a looping clip is handled with nothing done, even with a deactivation pending and current.
    #[test]
    fn on_anim_event_animation_done_0x00696c50_does_nothing_for_a_looping_clip() {
        let (mut w, c) = done_creature(true);
        let done = on_anim_event_animation_done(&mut w, c, DONE_ROW, true, Sampling::Normal, DONE_ROW);
        assert_eq!(done, AnimationDone::Handled);
        assert!(!done.clears_root_motion());
        let o = w.get(c).unwrap();
        assert!(o.active && o.deactivating, "the deactivation stays pending");
        assert!(o.creature.lunging, "the root motion is left");
    }

    /// 0x00696C6C comes before 0x00696C86: a looping clip its tree flags override or additive is not faded out.
    #[test]
    fn on_anim_event_animation_done_0x00696c50_tests_the_loop_before_the_clips_flags() {
        for sampling in [Sampling::Override, Sampling::Additive] {
            let (mut w, c) = done_creature(false);
            let done = on_anim_event_animation_done(&mut w, c, DONE_ROW, true, sampling, DONE_ROW);
            assert_eq!(done, AnimationDone::Handled, "{sampling:?}");
        }
    }

    /// 0x00696C86, 0x00696C93, 0x00696CA0: an override or additive clip goes to FadeOut (slot 0xD0), current or not,
    /// with a deactivation pending left pending and the root motion left.
    #[test]
    fn on_anim_event_animation_done_0x00696c50_fades_out_an_override_or_additive_clip() {
        for sampling in [Sampling::Override, Sampling::Additive] {
            for playing in [DONE_ROW, OTHER_ROW] {
                let (mut w, c) = done_creature(true);
                let done = on_anim_event_animation_done(&mut w, c, DONE_ROW, false, sampling, playing);
                assert_eq!(done, AnimationDone::FadeOut, "{sampling:?} {playing}");
                assert!(!done.clears_root_motion());
                let o = w.get(c).unwrap();
                assert!(o.active && o.deactivating, "{sampling:?} {playing}");
                assert!(o.creature.lunging, "{sampling:?} {playing}");
            }
        }
    }

    /// 0x00696CB2: a normal clip that is not the current animation is handled with nothing done.
    #[test]
    fn on_anim_event_animation_done_0x00696c50_does_nothing_for_a_clip_not_current() {
        for pending in [false, true] {
            let (mut w, c) = done_creature(pending);
            let done = on_anim_event_animation_done(&mut w, c, DONE_ROW, false, Sampling::Normal, OTHER_ROW);
            assert_eq!(done, AnimationDone::Handled);
            assert!(!done.clears_root_motion());
            let o = w.get(c).unwrap();
            assert!(o.active, "pending {pending}");
            assert_eq!(o.deactivating, pending);
            assert!(o.creature.lunging, "pending {pending}");
        }
    }

    /// 0x00696CB6, 0x00696CC7: a current normal clip with a deactivation pending deactivates the object (slot 0x140 with 0),
    /// the mark cleared, nothing played.
    #[test]
    fn on_anim_event_animation_done_0x00696c50_carries_out_a_pending_deactivation() {
        let (mut w, c) = done_creature(true);
        let done = on_anim_event_animation_done(&mut w, c, DONE_ROW, false, Sampling::Normal, DONE_ROW);
        assert_eq!(done, AnimationDone::Deactivated);
        let o = w.get(c).unwrap();
        assert!(!o.active && !o.deactivating);
    }

    /// 0x00696CCB-0x00696CEB: a current normal clip with no deactivation pending plays the next animation; the object stays
    /// active.
    #[test]
    fn on_anim_event_animation_done_0x00696c50_plays_the_next_with_none_pending() {
        let (mut w, c) = done_creature(false);
        let done = on_anim_event_animation_done(&mut w, c, DONE_ROW, false, Sampling::Normal, DONE_ROW);
        assert_eq!(done, AnimationDone::PlayNext);
        let o = w.get(c).unwrap();
        assert!(o.active && !o.deactivating);
    }

    /// 0x00696CF3-0x00696D0B: after the deactivation or the next play the root motion's end time and flags are cleared, the
    /// no-clip byte among them.
    #[test]
    fn on_anim_event_animation_done_0x00696c50_clears_the_root_motion_of_a_current_clip() {
        for pending in [false, true] {
            let (mut w, c) = done_creature(pending);
            let done = on_anim_event_animation_done(&mut w, c, DONE_ROW, false, Sampling::Normal, DONE_ROW);
            assert!(done.clears_root_motion(), "pending {pending}");
            assert!(!w.get(c).unwrap().creature.lunging, "pending {pending}");
        }
    }

    /// Slot 0x140 of a creature is `CCCreature::SetActive` (0x006B5D90): a member of the active party with a deactivation
    /// pending only has its mark cleared and stays active; its root motion is still cleared.
    #[test]
    fn on_anim_event_animation_done_0x00696c50_keeps_a_party_member_active() {
        let (mut w, c) = done_creature(true);
        w.get_mut(c)
            .unwrap()
            .state
            .insert("follower_state", crate::game::party::membership::ACTIVE);
        let done = on_anim_event_animation_done(&mut w, c, DONE_ROW, false, Sampling::Normal, DONE_ROW);
        assert_eq!(done, AnimationDone::Deactivated);
        let o = w.get(c).unwrap();
        assert!(o.active && !o.deactivating);
        assert!(!o.creature.lunging);
    }

    /// 0x00696D11 and FadeOutFinishedAnimation's 0x00694ECE: every path answers the event handled; the FadeOut's own answer
    /// is always 1.
    #[test]
    fn on_anim_event_animation_done_0x00696c50_answers_handled() {
        let (mut w, c) = done_creature(false);
        let done = on_anim_event_animation_done(&mut w, c, DONE_ROW, false, Sampling::Override, DONE_ROW);
        assert_eq!(done, AnimationDone::FadeOut);
        assert!(fade_out_finished_animation(&mut WeightTween::at(1.0)));
        for (looping, playing) in [(true, DONE_ROW), (false, OTHER_ROW), (false, DONE_ROW)] {
            let done = on_anim_event_animation_done(&mut w, c, DONE_ROW, looping, Sampling::Normal, playing);
            assert_ne!(done, AnimationDone::FadeOut, "the others are the function's own 1");
        }
    }

    /// `CCCreature::Play` (0x006AA7E0, 0x006AA854-0x006AA870): the enter rows 100 and 110 ask `SetCombatTrees(1)`, the exit
    /// rows 101 and 111 `SetCombatTrees(0)`, any other row nothing; the quick draw and sheathe ask nothing.
    #[test]
    fn a_play_asks_the_combat_trees_on_for_the_enter_rows_and_off_for_the_exit_rows() {
        assert_eq!(combat_trees_asked_by(DRAW_ANIMATION), Some(true));
        assert_eq!(combat_trees_asked_by(UNARMED_DRAW_ANIMATION), Some(true));
        assert_eq!(combat_trees_asked_by(SHEATHE_ANIMATION), Some(false));
        assert_eq!(combat_trees_asked_by(UNARMED_SHEATHE_ANIMATION), Some(false));
        for row in [
            PAUSE_ROW,
            0,
            QUICK_DRAW_ANIMATION,
            QUICK_SHEATHE_ANIMATION,
            102,
            112,
            99,
        ] {
            assert_eq!(combat_trees_asked_by(row), None, "row {row}");
        }
    }

    /// `CCCreature::Play` (0x006AA7E0): a creature without the row's animation returns after the let-go (`JZ 0x006AA889`),
    /// asking no combat trees. The stance's step plays only rows the creature has, so a creature with none of the draw's
    /// rows is given no row whose play would ask the trees.
    #[test]
    fn a_creature_without_the_draws_rows_is_given_no_row_that_asks_the_trees() {
        for drawn in [true, false] {
            assert_eq!(
                draw_or_sheathe_step(drawn, 0, |_| false),
                StanceStep::Hands { unarmed: None }
            );
        }
        // With only the unarmed rows, those are what is played, and they ask the trees as the drawn state goes.
        let unarmed = |r: i32| r == UNARMED_DRAW_ANIMATION || r == UNARMED_SHEATHE_ANIMATION;
        for drawn in [true, false] {
            let StanceStep::Hands { unarmed: Some(row) } = draw_or_sheathe_step(drawn, 0, unarmed) else {
                panic!("the unarmed row is played");
            };
            assert_eq!(combat_trees_asked_by(row), Some(drawn));
        }
    }
}

#[cfg(test)]
// Contracts of the LodManager's pass timing, queues and origin, through core's public API (DAOLib dev/PARTY.md, "The origin is
// ChunkManager +0x550"; the exe's address in each name).
mod lod_tests {
    use crate::game::performing::{BandCountdown, Candidate, ChunkOrigin, LodManager, PassContext};
    use crate::math::Vec3;
    use crate::rendering::lod_band::BAND_PERIOD;
    use crate::rendering::lod_band::band;
    use crate::test_support::{creature, world};

    fn cx(explore: bool) -> PassContext {
        PassContext {
            explore,
            cutscene: false,
            dt: 0.0,
            game_dt: 0.0,
        }
    }

    /// A clock that moves `step` ms at each reading.
    fn ticking(step: u64) -> impl FnMut() -> u64 {
        let mut now = 0;
        move || {
            now += step;
            now
        }
    }

    /// LodManager::Update 0x00619060: the timer takes dt off at each call and a pass is due when it is below 0, then it
    /// reloads from 0x00B03C10 (a third of a second). The constructor 0x00618CC0 stores 0.0, so the first call that takes time
    /// is due.
    #[test]
    fn lod_manager_update_is_due_when_the_timer_falls_below_zero_then_reloads() {
        let mut timer = BandCountdown::default();
        assert!(!timer.update(0.0), "0.0 is not below 0: a call with no time is not due");
        assert!(timer.update(0.01), "the first call that takes time is due");
        let step = BAND_PERIOD / 4.0;
        for _ in 0..3 {
            assert!(!timer.update(step), "not due inside the interval");
        }
        assert!(timer.update(step * 1.5), "due once the time taken passes the interval");
        assert!(!timer.update(step), "and reloaded");
    }

    /// CCObject::SetActive 0x00698DD5, CCParty::Add 0x00637786 and GameMode::Enter 0x00694B99 write -1.0 to the timer: the
    /// next update's pass is due, whatever time it takes.
    #[test]
    fn lod_manager_timer_set_to_minus_one_is_due_at_the_next_update() {
        let mut timer = BandCountdown::default();
        assert!(timer.update(0.01));
        timer.ask();
        assert!(timer.update(0.0), "-1 is below 0 with no time taken");
        assert!(!timer.update(0.0));
    }

    /// A cut's start and a conversation line's show call LodManager::Update with a thousand seconds (0x007E3EE4, 0x0068E714):
    /// due however fresh the timer.
    #[test]
    fn lod_manager_update_with_a_thousand_seconds_is_always_due() {
        let mut timer = BandCountdown::default();
        assert!(timer.update(0.01));
        assert!(!timer.update(0.0));
        assert!(timer.update(1000.0));
    }

    /// GameMode::Update 0x00694640 and ChunkManager::Update 0x005CA1B0: the camera sets this frame's focus, the LOD pass reads
    /// +0x550, then the module update copies the focus there. So a pass reads the focus of the frame before.
    #[test]
    fn game_mode_update_lod_pass_reads_the_previous_frames_focus() {
        let mut origin = ChunkOrigin::default();
        assert_eq!(origin.point(), None, "nothing copied yet");
        let mut frames = Vec::new();
        for x in [1.0, 2.0, 3.0] {
            // The pass first, the copy after.
            frames.push(origin.point());
            origin.copy_focus(Vec3::new(x, 0.0, 0.0), true);
        }
        assert_eq!(
            frames,
            vec![None, Some(Vec3::new(1.0, 0.0, 0.0)), Some(Vec3::new(2.0, 0.0, 0.0))]
        );
        assert_eq!(origin.point(), Some(Vec3::new(3.0, 0.0, 0.0)));
    }

    /// ChunkManager::Update 0x005CA1B0 (0x005CA329): in explore the viewer jumped when it moved more than 30 m (900 squared,
    /// 3-D) from the last copy; in combat or from nowhere it never did.
    #[test]
    fn chunk_manager_update_viewer_jump_is_over_thirty_metres_in_explore() {
        let mut origin = ChunkOrigin::default();
        assert!(
            !origin.copy_focus(Vec3::ZERO, true),
            "a first copy has nothing to jump from"
        );
        assert!(
            !origin.copy_focus(Vec3::new(30.0, 0.0, 0.0), true),
            "exactly 30 m is not over"
        );
        assert!(
            origin.copy_focus(Vec3::new(30.0, 0.0, 30.5), true),
            "3-D: over 30 m by the height"
        );
        assert!(
            !origin.copy_focus(Vec3::new(90.0, 0.0, 30.5), false),
            "game mode 0 only"
        );
        assert!(!origin.copy_focus(Vec3::new(95.0, 0.0, 30.5), true), "a short step");
    }

    /// ChunkManager::SetViewer 0x005C97F0 from SnapToTarget 0x0076FCE0: the snap writes the viewer's point (ctl+0xC0) to the
    /// new focus before registering it, and the one viewer is measured against itself, so a snap is no jump of its own; the
    /// jump is Update's, from the last copy (0x005CA329), at the next copy of the moved focus.
    #[test]
    fn set_viewer_snap_far_away_jumps_once_at_the_update_copy() {
        let mut origin = ChunkOrigin::default();
        let here = Vec3::new(10.0, 10.0, 0.0);
        let far = Vec3::new(100.0, 10.0, 0.0);
        assert!(!origin.copy_focus(here, true), "the area's first copy");
        assert!(
            origin.copy_focus(far, true),
            "the update's copy after a 90 m snap is the jump"
        );
        assert!(
            !origin.copy_focus(far, true),
            "the next frames' copies of the same point are not"
        );
    }

    /// LodManager::UpdateObjectBand 0x00618A90: beyond band 2's outer edge (29.5) an object is put in band 3 at once; a class 0
    /// object in explore is band 0 at once; any other is queued by its class and left to ClassifyDistancesTimed.
    #[test]
    fn lod_manager_update_object_band_puts_far_and_party_at_once_and_queues_the_rest() {
        let (mut w, area) = world();
        let far = creature(&mut w, area, 0, Vec3::ZERO);
        let party = creature(&mut w, area, 0, Vec3::ZERO);
        let near_a = creature(&mut w, area, 0, Vec3::ZERO);
        let near_b = creature(&mut w, area, 0, Vec3::ZERO);
        let list = [
            Candidate {
                id: far,
                distance: 40.0,
                class: 2,
            },
            Candidate {
                id: party,
                distance: 20.0,
                class: 0,
            },
            Candidate {
                id: near_a,
                distance: 12.0,
                class: 2,
            },
            Candidate {
                id: near_b,
                distance: 3.0,
                class: 2,
            },
        ];
        let mut m = LodManager::default();
        // A budget of 1 ms with a clock that moves 5 ms per reading lets one entry through.
        let mut slow = ticking(5);
        m.update(&mut w, 0.5, cx(true), |_| Some(list.to_vec()), 1, &mut slow);
        assert_eq!(band(&w, far), Some(3), "beyond 29.5 at once");
        assert_eq!(band(&w, party), Some(0), "class 0 in explore at once");
        assert_eq!(
            m.waiting(),
            [0, 0, 1],
            "one entry went through the budget, the other waits"
        );
        assert_eq!(
            band(&w, near_b),
            Some(0),
            "the nearer entry of the queue goes first (LodLess)"
        );
        assert_eq!(band(&w, near_a), None, "and the farther waits");
        // The next update, no countdown due, drains the rest with no budget.
        let mut clock = ticking(0);
        let due = m.update(&mut w, 0.0, cx(true), |_| unreachable!("not due"), 0, &mut clock);
        assert!(!due);
        assert_eq!(m.waiting(), [0, 0, 0]);
        assert_eq!(band(&w, near_a), Some(2), "12 m is band 2");
    }

    fn candidate(id: u32, distance: f32, class: usize) -> Candidate {
        Candidate { id, distance, class }
    }

    /// LodManager::UpdateObjectBand 0x00618A90: an id that names no object (GetObjectById null, JZ at 0x00618AAC) is put in
    /// no band and no queue. Were it queued, being nearer and of a lower class, it would take the one entry the budget lets
    /// through.
    #[test]
    fn update_object_band_0x00618a90_skips_an_id_that_names_no_object() {
        let (mut w, area) = world();
        let real = creature(&mut w, area, 0, Vec3::ZERO);
        let gone = 9999;
        assert!(w.get(gone).is_none());
        let list = [candidate(gone, 1.0, 1), candidate(real, 3.0, 2)];
        let mut m = LodManager::default();
        // A budget of 1 ms with a clock that moves 5 ms per reading lets one entry through.
        let mut slow = ticking(5);
        m.update(&mut w, 0.5, cx(false), |_| Some(list.to_vec()), 1, &mut slow);
        assert_eq!(m.waiting(), [0, 0, 0], "nothing of the missing id was queued");
        assert_eq!(band(&w, real), Some(0));
        assert_eq!(band(&w, gone), None);
    }

    /// 0x00618ADD..0x00618AF6: beyond band 2's outer edge (its edge + 0.5, +0xD8: 29.5 m, a cutscene's 39.5 m) an object is
    /// put in band 3 at once, a class 0 one in explore too; one on the edge is queued like any other.
    #[test]
    fn update_object_band_0x00618a90_beyond_band_twos_outer_edge_is_band_three_at_once() {
        for (cutscene, edge) in [(false, 29.5), (true, 39.5)] {
            let (mut w, area) = world();
            let first = creature(&mut w, area, 0, Vec3::ZERO);
            let on_edge = creature(&mut w, area, 0, Vec3::ZERO);
            let beyond = creature(&mut w, area, 0, Vec3::ZERO);
            let party = creature(&mut w, area, 0, Vec3::ZERO);
            let list = [
                candidate(first, 1.0, 2),
                candidate(on_edge, edge, 2),
                candidate(beyond, edge + 0.1, 2),
                candidate(party, edge + 0.1, 0),
            ];
            let mut m = LodManager::default();
            let mut slow = ticking(5);
            let pass = PassContext {
                cutscene,
                ..cx(!cutscene)
            };
            m.update(&mut w, 0.5, pass, |_| Some(list.to_vec()), 1, &mut slow);
            assert_eq!(band(&w, beyond), Some(3), "cutscene {cutscene}: past the edge, at once");
            assert_eq!(
                band(&w, party),
                Some(3),
                "cutscene {cutscene}: class 0 past the edge is band 3"
            );
            assert_eq!(
                band(&w, first),
                Some(0),
                "cutscene {cutscene}: the one entry the budget lets through"
            );
            assert_eq!(
                m.waiting(),
                [0, 0, 1],
                "cutscene {cutscene}: the object on the edge waits in its queue"
            );
            assert_eq!(band(&w, on_edge), None);
        }
    }

    /// 0x00618B05..0x00618B27: a class 0 object within band 2's outer edge in explore (game mode 0) is band 0 at once, even
    /// 20 m off; outside explore it is queued and classified by its distance like the rest.
    #[test]
    fn update_object_band_0x00618a90_class_zero_in_explore_is_band_zero_at_once() {
        for (explore, expected) in [(true, 0), (false, 2)] {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let mut m = LodManager::default();
            let mut clock = ticking(0);
            m.update(
                &mut w,
                0.5,
                cx(explore),
                |_| Some(vec![candidate(c, 20.0, 0)]),
                0,
                &mut clock,
            );
            assert_eq!(band(&w, c), Some(expected), "explore {explore}");
        }
    }

    /// 0x00618B36..0x00618B42: any other object is queued under its own class with its distance (no band yet), class 1 and 2
    /// in explore too; class 0 outside explore is queued under class 0.
    #[test]
    fn update_object_band_0x00618a90_queues_the_rest_by_class() {
        let (mut w, area) = world();
        let zero = creature(&mut w, area, 0, Vec3::ZERO);
        let one = creature(&mut w, area, 0, Vec3::ZERO);
        let two = creature(&mut w, area, 0, Vec3::ZERO);
        let list = [candidate(two, 1.0, 2), candidate(one, 1.0, 1), candidate(zero, 1.0, 0)];
        let mut m = LodManager::default();
        let mut slow = ticking(5);
        m.update(&mut w, 0.5, cx(false), |_| Some(list.to_vec()), 1, &mut slow);
        assert_eq!(
            m.waiting(),
            [0, 1, 1],
            "class 0's queue went first; classes 1 and 2 wait in their own"
        );
        assert_eq!((band(&w, one), band(&w, two)), (None, None));
        // In explore class 1 and 2 are not band 0 at once: queued, then classified by their distance.
        let (mut w, area) = world();
        let one = creature(&mut w, area, 0, Vec3::ZERO);
        let two = creature(&mut w, area, 0, Vec3::ZERO);
        let mut m = LodManager::default();
        let mut clock = ticking(0);
        let list = [candidate(one, 20.0, 1), candidate(two, 20.0, 2)];
        m.update(&mut w, 0.5, cx(true), |_| Some(list.to_vec()), 0, &mut clock);
        assert_eq!((band(&w, one), band(&w, two)), (Some(2), Some(2)));
    }

    /// ClassifyDistancesTimed 0x00618F80: the queues empty class 0 first, and a spent budget stops the queues after it too.
    #[test]
    fn lod_manager_classify_distances_timed_drains_class_0_before_the_others_and_stops_on_the_budget() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        let list = [
            Candidate {
                id: b,
                distance: 1.0,
                class: 2,
            },
            Candidate {
                id: a,
                distance: 15.0,
                class: 0,
            },
        ];
        let mut m = LodManager::default();
        // Not explore: class 0 is queued like the rest.
        let mut slow = ticking(5);
        m.update(&mut w, 0.5, cx(false), |_| Some(list.to_vec()), 1, &mut slow);
        assert_eq!(band(&w, a), Some(2), "class 0 went first, though farther");
        assert_eq!(band(&w, b), None, "the budget was spent before class 2");
        assert_eq!(m.waiting(), [0, 0, 1]);
    }

    /// LodManager::Update 0x00619060: with no area layout (UpdateOrigin false) nothing is rebuilt, but the timer reloads.
    #[test]
    fn lod_manager_update_without_an_origin_rebuilds_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut m = LodManager::default();
        let mut clock = ticking(0);
        assert!(m.update(&mut w, 0.5, cx(true), |_| None, 0, &mut clock));
        assert_eq!(band(&w, c), None);
        assert!(!m.update(&mut w, 0.0, cx(true), |_| unreachable!(), 0, &mut clock));
    }

    /// The pass's point and a model 5 m from it.
    const EYE: Vec3 = Vec3::new(0.0, 0.0, 0.0);
    const MODEL: Vec3 = Vec3::new(3.0, 4.0, 0.0);

    /// LodManager::BandDistance 0x006170F0: an object in no area (+0x254 -1, 0x0061711A) is not measured, even where the
    /// controlled creature is in no area either: the two -1s are not taken as the same area.
    #[test]
    fn band_distance_0x006170f0_an_object_in_no_area_is_unmeasured() {
        use crate::game::performing::{UNMEASURED_BAND_DISTANCE, band_distance};
        let (mut w, area) = world();
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        w.get_mut(c).unwrap().area = crate::scripting::value::OBJECT_INVALID;
        assert_eq!(
            band_distance(&w, c, EYE, Some(MODEL), 0.0, false),
            UNMEASURED_BAND_DISTANCE
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = crate::scripting::value::OBJECT_INVALID;
        assert_eq!(
            band_distance(&w, c, EYE, Some(MODEL), 0.0, false),
            UNMEASURED_BAND_DISTANCE
        );
    }

    /// 0x0061713A: an object in another area than the controlled creature's (GetControlledCreatureAreaId 0x0069D320) is not
    /// measured, and the 1000 is returned with no factor: a dead small creature's is not x1.5 nor x1.2, a door's not halved.
    #[test]
    fn band_distance_0x006170f0_another_area_is_unmeasured_with_no_factor() {
        use crate::game::performing::{UNMEASURED_BAND_DISTANCE, band_distance};
        let (mut w, _) = world();
        let elsewhere = w.add(
            crate::world::state::object::ObjectType::Area,
            "b",
            "b",
            w.module(),
            Vec3::ZERO,
        );
        let c = creature(&mut w, elsewhere, 1, Vec3::ZERO);
        crate::test_support::set_health(&mut w, c, 0.0);
        let door = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "d",
            "d",
            elsewhere,
            Vec3::ZERO,
        );
        assert_eq!(
            band_distance(&w, c, EYE, Some(MODEL), 1.0, false),
            UNMEASURED_BAND_DISTANCE
        );
        assert_eq!(
            band_distance(&w, door, EYE, Some(MODEL), 0.0, true),
            UNMEASURED_BAND_DISTANCE
        );
    }

    /// 0x0061714D: an object with no model is not measured, and no factor is put on the 1000.
    #[test]
    fn band_distance_0x006170f0_no_model_is_unmeasured() {
        use crate::game::performing::{UNMEASURED_BAND_DISTANCE, band_distance};
        let (mut w, area) = world();
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        crate::test_support::set_health(&mut w, c, 0.0);
        assert_eq!(band_distance(&w, c, EYE, None, 1.0, false), UNMEASURED_BAND_DISTANCE);
    }

    /// 0x00617164: the 3-D distance from the point to the model (z counts), not to the object's own position.
    #[test]
    fn band_distance_0x006170f0_is_the_3d_distance_to_the_model() {
        use crate::game::performing::band_distance;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 1, Vec3::new(100.0, 0.0, 0.0));
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::new(100.0, 0.0, 0.0),
        );
        assert_eq!(band_distance(&w, c, EYE, Some(MODEL), 0.0, false), 5.0);
        assert_eq!(
            band_distance(&w, p, EYE, Some(Vec3::new(0.0, 3.0, 4.0)), 0.0, false),
            5.0
        );
    }

    /// 0x0061719E..0x00617202: a creature's size over 1.8848 ([0x00C33B10]) scales it x1.5 under 0.7 and x0.5 over 2;
    /// a size between, and a size of 1e-6 or less (0x006171B8), leave it.
    #[test]
    fn band_distance_0x006170f0_scales_a_creature_by_its_size() {
        use crate::game::performing::band_distance;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        assert_eq!(band_distance(&w, c, EYE, Some(MODEL), 1.3, false), 7.5, "ratio 0.69");
        assert_eq!(band_distance(&w, c, EYE, Some(MODEL), 1.34, false), 5.0, "ratio 0.71");
        assert_eq!(band_distance(&w, c, EYE, Some(MODEL), 3.7, false), 5.0, "ratio 1.96");
        assert_eq!(band_distance(&w, c, EYE, Some(MODEL), 3.8, false), 2.5, "ratio 2.02");
        assert_eq!(band_distance(&w, c, EYE, Some(MODEL), 0.0, false), 5.0);
        assert_eq!(band_distance(&w, c, EYE, Some(MODEL), 1e-7, false), 5.0);
        // 0x006171F6: a ratio of exactly 2 is not over 2.
        assert_eq!(
            band_distance(&w, c, EYE, Some(MODEL), 2.0 * 1.8848, false),
            5.0,
            "ratio 2"
        );
    }

    /// 0x00617229, 0x0061722F: the dead factor is the double 1.2 (0x00AFEBC0), the product stored as a float: 3 m gives the
    /// float nearest 3.6, where the float product by the float 1.2 is one step above it.
    #[test]
    fn band_distance_0x006170f0_multiplies_the_dead_factor_as_a_double() {
        use crate::game::performing::band_distance;
        let (mut w, area) = world();
        let other = creature(&mut w, area, 1, Vec3::ZERO);
        crate::test_support::set_health(&mut w, other, 0.0);
        let got = band_distance(&w, other, EYE, Some(Vec3::new(3.0, 0.0, 0.0)), 0.0, false);
        assert_eq!(got, 3.6_f32);
        assert_ne!(got, 3.0_f32 * 1.2_f32);
    }

    /// 0x006170F0 only reads (it stores to its own stack alone): asked again it answers the same, and the object's area,
    /// position, LOD class and death are as they were.
    #[test]
    fn band_distance_0x006170f0_changes_nothing() {
        use crate::game::performing::band_distance;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 1, Vec3::new(9.0, 0.0, 0.0));
        crate::test_support::set_health(&mut w, c, 0.0);
        let before = (w.get(c).unwrap().position, w.get(c).unwrap().lod_class);
        let first = band_distance(&w, c, EYE, Some(MODEL), 1.0, false);
        assert_eq!(band_distance(&w, c, EYE, Some(MODEL), 1.0, false), first);
        let o = w.get(c).unwrap();
        assert_eq!((o.position, o.lod_class), before);
        assert_eq!(o.area, area);
        assert!(w.creature_dead(c));
    }

    /// 0x0061720A..0x00617229: a dead creature that is not an active party member (IsActivePartyMember 0x006A2CE0) is
    /// x1.2, on top of its size's factor; a living one and a dead active party member are as they are.
    #[test]
    fn band_distance_0x006170f0_scales_the_dead_who_are_not_active_party_members() {
        use crate::game::performing::{DEAD_BAND_FACTOR, band_distance};
        let (mut w, area) = world();
        let hero = w.hero();
        let other = creature(&mut w, area, 1, Vec3::ZERO);
        assert_eq!(band_distance(&w, other, EYE, Some(MODEL), 0.0, false), 5.0);
        crate::test_support::set_health(&mut w, other, 0.0);
        crate::test_support::set_health(&mut w, hero, 0.0);
        assert_eq!(
            band_distance(&w, other, EYE, Some(MODEL), 0.0, false),
            (5.0 * DEAD_BAND_FACTOR) as f32
        );
        assert_eq!(
            band_distance(&w, other, EYE, Some(MODEL), 1.0, false),
            (5.0 * 1.5 * DEAD_BAND_FACTOR) as f32
        );
        assert_eq!(
            band_distance(&w, hero, EYE, Some(MODEL), 0.0, false),
            5.0,
            "a dead active party member keeps its distance"
        );
    }

    /// 0x00617240: a door (BaseType +0x638 1) has its distance halved; another placeable's is as it is.
    #[test]
    fn band_distance_0x006170f0_halves_a_doors() {
        use crate::game::performing::band_distance;
        let (mut w, area) = world();
        let door = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "d",
            "d",
            area,
            Vec3::ZERO,
        );
        assert_eq!(band_distance(&w, door, EYE, Some(MODEL), 0.0, true), 2.5);
        assert_eq!(band_distance(&w, door, EYE, Some(MODEL), 0.0, false), 5.0);
    }
}
