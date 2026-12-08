//! Clip lookup, animation rows, and transition timing.

use super::reactions::{EVADE_V1, EVADE_V2};
use crate::animation::trees::TreeSet;
use crate::game::swing::{AIM, AIM_LOOP, FIRE, WITHDRAW};
use crate::math::TOLERANCE;
use crate::world::game::Data;
use std::collections::{HashMap, HashSet};

/// The pause's twitches, anim_base rows 640 to 644 (pausetwitch_v1 to v5): one-shot clips the engine
/// picks among at random, not the trees.
pub const TWITCHES: [i32; 5] = [640, 641, 642, 643, 644];

/// anim_base's pause.
pub const PAUSE_ROW: i32 = 1;

/// anim_base's Die and Dead (the loop it ends in).
pub const DEATHS: [i32; 2] = [DIE, DEAD];
pub const DIE: i32 = 250;
pub const DEAD: i32 = 3;

/// The attacker's animation where no row of table 102 fits (anim_base 107, Attack v1).
pub const DEATHBLOW_DEFAULT_CAST: i32 = 107;

/// A creature's clips by animation row, as its animation set finds them: the set's trees are one list in an order
/// ([`TreeSet`], the body's [`crate::animation::playing::PlayingRows::trees`], the only record of it), which the exe's
/// functions change (`CCCreature::SetCombatTrees` 0x006A7F30, `UpdateWeaponTrees` 0x006A56B0, `ApplyAnimationTree`
/// 0x006B5B30), and with it the clip a row names. A row's clip is kept for the list's arrangement it was found in
/// ([`TreeSet::stamp`]), so the cache cannot answer for an order the list is no longer in. The cache keeps the
/// arrangement its rows answer for and changes it only by following the body's list ([`ClipCache::follow`]), after
/// which it finds again each row it knows, among the clips it has made. The exe's other half of `SetCombatTrees` is the
/// movement controller's combat-speed flag (`SetCombatSpeed`, the controller's +0xF9), kept here as
/// [`ClipCache::combat_trees`]. `N` is the host's handle for a clip, which the rules never look into.
#[derive(Clone, Debug)]
pub struct ClipCache<N> {
    trees: TreeSet,
    /// Rows for the current `trees.stamp()` arrangement (direct `i32` lookup and O(current) iteration).
    current: HashMap<i32, (N, f32)>,
    /// Rows cached for other `TreeSet::stamp()` arrangements (excluding `trees.stamp()`).
    other_stamps: HashMap<u64, HashMap<i32, (N, f32)>>,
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
            current: HashMap::new(),
            other_stamps: HashMap::new(),
            known: HashSet::new(),
            files: HashMap::new(),
            combat_trees: false,
        }
    }
}

impl<N: Copy> ClipCache<N> {
    pub fn new(rows: impl IntoIterator<Item = (i32, (N, f32))>) -> Self {
        let iter = rows.into_iter();
        let (lower, _) = iter.size_hint();
        let mut cache = Self {
            current: HashMap::with_capacity(lower),
            known: HashSet::with_capacity(lower),
            ..Self::default()
        };
        for (row, clip) in iter {
            cache.insert(row, clip);
        }
        cache
    }

    /// The arrangement the cache's rows answer for: the body's trees as last followed.
    pub fn trees(&self) -> &TreeSet {
        &self.trees
    }

    /// Whether the combat trees are on: the combat flag `SetCombatTrees` last set (`CCCreature` +0xB29, the
    /// controller's +0xF9).
    pub fn combat_trees(&self) -> bool {
        self.combat_trees
    }

    /// The flag alone, set where the trees are already as the exe leaves them (a figure built in its state).
    pub fn set_combat_flag(&mut self, on: bool) {
        self.combat_trees = on;
    }

    /// The body's list followed where it changed (its making, an order of the exe's functions, a figure drawn again
    /// keeping the set it had), after which each row the cache knows that has no clip for the new arrangement takes the
    /// clip of the file `file_of` finds for it in the new list, where that clip has been made; a row whose file has not
    /// been made waits for its first load.
    pub fn follow(&mut self, trees: &TreeSet, file_of: impl Fn(&TreeSet, i32) -> Option<String>) {
        let old_stamp = self.trees.stamp();
        let new_stamp = trees.stamp();
        if old_stamp == new_stamp && *trees == self.trees {
            return;
        }
        self.learn_files(&file_of);
        if new_stamp != old_stamp {
            let prev = std::mem::take(&mut self.current);
            if !prev.is_empty() {
                self.other_stamps.insert(old_stamp, prev);
            }
            if let Some(next) = self.other_stamps.remove(&new_stamp) {
                self.current = next;
            }
        }
        self.trees = trees.clone();
        self.find_rows(&file_of);
    }

    /// The clips the list now gives its known rows, by the files they are of.
    fn learn_files(&mut self, file_of: &impl Fn(&TreeSet, i32) -> Option<String>) {
        for (&row, &clip) in &self.current {
            if let Some(file) = file_of(&self.trees, row) {
                self.files.entry(file).or_insert(clip);
            }
        }
    }

    /// Each known row without a clip for the arrangement now takes the clip of the file the list finds it in, where
    /// that has been made; a row whose file has not been waits for its first load.
    fn find_rows(&mut self, file_of: &impl Fn(&TreeSet, i32) -> Option<String>) {
        if self.files.is_empty() || self.current.len() == self.known.len() {
            return;
        }
        for &row in &self.known {
            if self.current.contains_key(&row) {
                continue;
            }
            if let Some(clip) = file_of(&self.trees, row).and_then(|file| self.files.get(&file)) {
                self.current.insert(row, *clip);
            }
        }
    }

    /// A row's clip in the list's arrangement now.
    pub fn get(&self, row: &i32) -> Option<&(N, f32)> {
        self.current.get(row)
    }

    pub fn contains_key(&self, row: &i32) -> bool {
        self.current.contains_key(row)
    }

    /// A row's clip for the arrangement now (a row loaded, `load_row`, or given by the host).
    pub fn insert(&mut self, row: i32, clip: (N, f32)) {
        self.known.insert(row);
        self.current.insert(row, clip);
    }

    /// A row's clip for an arrangement the list can be in (`TreeSet::stamp`): the figure's build makes each row's clip
    /// for the arrangements a draw, a sheathe and the combat trees put the list in.
    pub fn insert_for(&mut self, stamp: u64, row: i32, clip: (N, f32)) {
        self.known.insert(row);
        if stamp == self.trees.stamp() {
            self.current.insert(row, clip);
        } else {
            self.other_stamps.entry(stamp).or_default().insert(row, clip);
        }
    }

    /// A clip made from a file, for whatever rows find that file.
    pub fn insert_file(&mut self, file: &str, clip: (N, f32)) {
        if let Some(existing) = self.files.get_mut(file) {
            *existing = clip;
        } else {
            self.files.insert(file.to_owned(), clip);
        }
    }

    /// The clip made from a file, if it has been.
    pub fn file_clip(&self, file: &str) -> Option<&(N, f32)> {
        self.files.get(file)
    }

    /// The rows of the arrangement now.
    pub fn iter(&self) -> impl Iterator<Item = (&i32, &(N, f32))> {
        self.current.iter()
    }
}

/// Whether the animation table's row has DisableLookAt set (`GdaTables::GetAnimDisableLookAt` 0x005CA660, read by
/// `CCCreature::ResumeLookAt` 0x006A0040): draw and sheathe, the damage and death rows and most reactions. Row 0 is no
/// animation and disables nothing, its row unread (`TEST ESI, ESI; JBE` at 0x005CA66E). The cell is read as a byte by
/// the table's slot +0x2C (`CALL EDX` at 0x005CA69A, column hash 0x7EF3CC0) and any non-zero byte disables it (`TEST
/// AL, AL` at 0x006A0061); a row or column the table lacks leaves the 0 the answer starts at (0x005CA66A).
///
/// Left: the exe reaches its table store through the global at 0x00C1D090 (0x005CA670) and `FindTable` (0x004DF580)
/// loads the worksheet on its first use; here the tables are the host's `Data`.
pub fn disables_look_at(data: &dyn Data, row: i32) -> bool {
    row != 0
        && data
            .m2da_int(crate::tables::anim_base::ID, "DisableLookAt", row, "")
            .is_some_and(|v| v != 0)
}

/// A row's TransitionTo (the next clip, AnimBase +0x140 when the creature's trees have the row, 0x00A5FCC0); 0 for
/// none.
pub fn row_transition(data: &dyn Data, row: i32) -> i32 {
    data.m2da_int(crate::tables::anim_base::ID, "TransitionTo", row, "")
        .unwrap_or(0)
}

/// The play call's blend code for a fade over a fifth of the step (the float at 0x00AFF63C).
pub const BLEND_CODE_FIFTH: f32 = -2.0;
/// The play call's blend code for a fade over a twentieth of the step (the float at 0x00AF553C).
pub const BLEND_CODE_TWENTIETH: f32 = -3.0;

/// `Animation::BlendLength` (0x00694FE0): the fade of a play call whose blend is a code, in whole milliseconds of the
/// step `step_ms`. A code within [`TOLERANCE`] (the double at 0x00AE09B0) of -2.0 (the double at 0x00AF2660) fades over
/// 0x14 per cent of the step; one within it of -3.0 (the double at 0x00AFEBB0) over 5 per cent (`mov ecx, 0x5` at
/// 0x0069504C); any other code over 0x14 per cent. The per cent is `imul ecx, [esp+4]`, then the signed division by a
/// hundred the exe makes as `imul 0x51EB851F; sar edx, 5` (0x00695015..0x00695029), which truncates toward zero as
/// Rust's does.
pub fn blend_length(step_ms: i32, code: f32) -> i32 {
    let near = |c: f32| (f64::from(code) - f64::from(c)).abs() <= TOLERANCE;
    // `mov ecx, 0x14`, or `mov ecx, 0x5` for -3.0, in `Animation::BlendLength` (0x00694FE0).
    let percent = if !near(BLEND_CODE_FIFTH) && near(BLEND_CODE_TWENTIETH) {
        0x5
    } else {
        0x14
    };
    // The hundred the magic multiply divides by, as 0x14 * 5 (0x00694FE0).
    step_ms.wrapping_mul(percent) / (0x14 * 0x5)
}

/// The rows a creature about to begin a command must have clips for, first of each chain the exe's sub-action follows
/// (a PlayAnimation's row; an ability's conjure and cast rows, its CastAnim, the talents' `sw_tal_*` among them, which
/// the creature's load does not preload: #304's hurlocks stood still through Shield Bash and Assault).
pub fn start_rows(data: &dyn Data, play_animation: bool, first: i32) -> Vec<i32> {
    if play_animation {
        vec![first]
    } else {
        crate::game::combat::ability::AbilityRow::read(data, first)
            .map_or_default(|r| vec![r.conjure_anim, r.cast_anim])
    }
}

/// The lengths in milliseconds of the clips of a death's row and what its `TransitionTo`s lead on to (up to six rows),
/// for `AnimationStepLength` (0x006957A0, the sub-action's timer at 0x007AB1D4): `seconds` is a row's clip length, none
/// for a row the creature has no clip for.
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

/// A death clip's hand-over: its row's TransitionTo, the dead loop (3) where there is none. Not Done's own: a death row
/// is State 1, which 0x00696C50 sends to FadeOutFinishedAnimation (0x006AA8F0, 0x00694E90: weight 0, the clip stopped,
/// nothing played). The dead loop comes from the ExecuteEffect sub-action (`(3, 1.0, -2.0, loop)` at 0x007AB368, DAOLib
/// COMBAT.md). INFERRED: the hand over's blend is 3.0 (1/3 s) as Done's; the sub-action's own is 1000 / lead
/// (0x007A47D3), the lead set at runtime.
pub fn death_transition(data: &dyn Data, row: i32) -> i32 {
    match row_transition(data, row) {
        0 => DEAD,
        n => n,
    }
}

/// anim_base's conjure starts (Direct, Area), their loops (the starts' TransitionTo) and the casts
/// (Direct, Area): the clips a creature is given for its abilities (level.rs); and a ranged attack's shot, `Aim`
/// (249) and `Fire` (243).
pub const CASTS: [i32; 12] = [244, 264, 246, 245, 265, 247, 290, 291, AIM, AIM_LOOP, FIRE, WITHDRAW];

/// An ability's clip as the creature's own: core's lookup falls back to the creature's pause where its trees have no
/// clip for an animation (the rat's and the stone golem's have no cast), and the engine plays nothing then. A clip of a
/// cast row (`CASTS`) that is the pause itself is therefore none; any other row's is kept. So is an evade's (rows 181
/// and 176): the wolf's and the ogre's trees have none, a target without the row never evades (HasAnimation(181),
/// 0x006AAE20 gate 2, DAOLib dev/ANIMATION.md "Evade / miss"), and its pause played as the evade cut its own swings
/// short.
pub fn own_clip(row: i32, file: Option<String>, pause: Option<&str>) -> Option<String> {
    let file = file?;
    if Some(file.as_str()) == pause && (row == EVADE_V1 || row == EVADE_V2 || CASTS.contains(&row)) {
        None
    } else {
        Some(file)
    }
}
