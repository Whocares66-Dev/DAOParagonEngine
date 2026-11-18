//! `EC::Cutscene::Actor`'s follower animation hack and pose machinery.

use crate::conversation::cutscene::actor_realign::Realign;

/// How an animation action the follower animation hack strips is decided (`ApplyFollowerAniHack` 0x007E33C0): the actor has
/// a pose (+0x450), `CutsceneActorPoseHumanoid` (+0x451) and an appearance (+0x3E0) whose `PlayHumanoidAnimations` is clear.
pub fn strips_with_no_entry(has_pose: bool, pose_humanoid: bool, plays_humanoid: Option<bool>) -> bool {
    has_pose && pose_humanoid && plays_humanoid == Some(false)
}

/// The pose loop a stripped follower with no table 289 entry plays: the literal `L"pause"` at 0x00B23674, which
/// `ApplyFollowerAniHack` (0x007E3621) assigns to the loop's name (+0x478).
pub const FOLLOWER_ANI_HACK_DEFAULT_IDLE: &str = "pause";

/// What `ApplyFollowerAniHack` does to an actor it strips: which of its actions it takes off the list, and the loop it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct FollowerAniHack {
    /// For each action in the list's order, whether it is taken off (`RemoveAt` 0x004A62E0 at 0x007E35E6).
    pub removed: Vec<bool>,
    /// The pose loop's name (+0x478, 0x007E3641): the entry's `IdleAnimation`, else [`FOLLOWER_ANI_HACK_DEFAULT_IDLE`].
    pub idle: String,
}

/// `EC::Cutscene::Actor::ApplyFollowerAniHack` (0x007E33C0), at the end of `Actor::Bind`: an actor whose creature has an entry
/// in table 289 (`entry`, `FindFollowerAniHackEntry` 0x007E2210), or that [`strips_with_no_entry`] (0x007E340E-0x007E3456),
/// is stripped; else nothing changes (None). A stripped actor loses each animation action (type 4, 0x007E34B6) its entry
/// does not keep ([`AniHack::keeps`], 0x007E34F3-0x007E35A3), every one where it has no entry, and plays the entry's idle,
/// or `pause` with none (0x007E361D-0x007E3647); its pose timer is [`PoseTimer::strip`]ped. `animation_clips` gives each
/// action in the list's order: its clip file for an animation action, None for any other.
pub fn apply_follower_ani_hack(
    entry: Option<&AniHack>,
    has_pose: bool,
    pose_humanoid: bool,
    plays_humanoid: Option<bool>,
    animation_clips: impl IntoIterator<Item = Option<String>>,
) -> Option<FollowerAniHack> {
    if entry.is_none() && !strips_with_no_entry(has_pose, pose_humanoid, plays_humanoid) {
        return None;
    }
    let removed = animation_clips
        .into_iter()
        .map(|clip| clip.is_some_and(|c| !entry.is_some_and(|e| e.keeps(&c))))
        .collect();
    let idle = entry
        .map_or(FOLLOWER_ANI_HACK_DEFAULT_IDLE, |e| e.idle.as_str())
        .to_owned();
    Some(FollowerAniHack { removed, idle })
}

/// What `UpdatePoseTransition` (0x007CE490) reads and writes of a conversation participant's record: its +8, the pose its last
/// cut actor had (-1 for none), and its +0xC, the time that actor's pose loop last played at. `AddParticipant` (0x007F19E0),
/// `BindParticipant` (0x007F1E90, on a first bind) and `ReleaseParticipant` (0x007F0790) each make them -1 and 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseRecord {
    pub pose: i32,
    pub time: f32,
}

impl Default for PoseRecord {
    fn default() -> Self {
        Self { pose: -1, time: 0.0 }
    }
}

/// The pose loop's rate a stripped follower plays its idle at: `ApplyFollowerAniHack` (0x007E33C0) stores 1.0 at +0x4D4
/// (0x007E368A), whatever the file's `CutsceneActorPoseSpeed`.
const HACKED_POSE_RATE: f32 = 1.0;

/// An actor's pose machinery (`EC::Cutscene::Actor` +0x450 to +0x4D8): the pose it holds, the one before, and the timing of the
/// three clips `UpdateFollowerAniHack` (0x007D6140) plays: the entering clip `pose_<previous>` (+0x494), the transition clip
/// `transition_<previous>_<pose>` (+0x4B0) and the pose loop `pose_<pose>` (+0x478), or a stripped follower's idle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoseTimer {
    /// +0x454: its pose (`CutsceneActorPose`, 5211); None for -1.
    pub pose: Option<i32>,
    /// +0x458: the pose before (`CutsceneActorPreviousPose`, 5219, or the participant's); None for -1.
    pub previous: Option<i32>,
    /// +0x4D8: when the transition begins (`CutsceneActorTransitionDelay`, 5218), 0 where there is none.
    pub start: f32,
    /// +0x4D0: the transition clip's length, 0 until `UpdateFollowerAniHack` takes it from the clip (0x007D61CC).
    pub length: f32,
    /// +0x4D4: the loop's rate (`CutsceneActorPoseSpeed`, 5212).
    pub rate: f32,
    /// +0x4CC: where the loop's time begins: the participant's last loop time, so a creature's pose runs on from line to line.
    pub offset: f32,
    /// The entering clip is named (+0x494's size, +0x4A8, not 0).
    pub entering: bool,
    /// The transition clip is named (+0x4B0's size, +0x4C4, not 0).
    pub transition: bool,
    /// +0x4DF: `ApplyFollowerAniHack` stripped the actor ([`Self::strip`]).
    pub stripped: bool,
}

impl PoseTimer {
    /// As `EC::Cutscene::Actor::Actor` (0x007DFC60) reads them: the pose (0x007E0272), its rate (0x007E0291), the transition's
    /// start (0x007E02F7) and the pose before (0x007E032A); the offset and length 0 (0x007DFEA0, 0x007DFEAD), no clip named but
    /// the loop.
    pub fn constructed(pose: Option<i32>, previous: Option<i32>, start: f32, rate: f32) -> Self {
        Self {
            pose,
            previous,
            start,
            rate,
            ..Self::default()
        }
    }

    /// `ApplyFollowerAniHack` (0x007E33C0) for an actor it strips: no pose and none before (0x007E360C, 0x007E3612), the
    /// entering and transition clips' names emptied (0x007E366B, 0x007E367B), the length and start 0 (0x007E3682, 0x007E3690) and
    /// the rate [`HACKED_POSE_RATE`]; its loop is the entry's idle. It also sets +0x4DF (0x007E345C), which leaves the bind's
    /// transition out ([`Self::update_pose_transition`]).
    pub fn strip(&mut self) {
        *self = Self {
            rate: HACKED_POSE_RATE,
            offset: self.offset,
            stripped: true,
            ..Self::default()
        };
    }

    /// `UpdatePoseTransition` (0x007CE490), at the end of `Actor::Bind` (0x007E3CF4): the transition clip's name emptied
    /// (0x007CE4A2); with a participant `record`, the pose before is the record's where it has one (0x007CE4BC), the record takes
    /// this actor's pose (0x007CE4CB) and the loop's offset is the record's time (0x007CE4CE). Then, unless `ApplyFollowerAniHack`
    /// stripped the actor (+0x4DF, 0x007CE4E4), the length is 0 (0x007CE4F1), and with no pose before or the same one
    /// the transition's start is 0 (0x007CE4F9, 0x007CE549); with another, the entering and transition clips are named
    /// (0x007CE51B, 0x007CE534) and the record's time is 0 (0x007CE542), so the next line's loop starts afresh.
    pub fn update_pose_transition(&mut self, mut record: Option<&mut PoseRecord>) {
        self.transition = false;
        if let Some(r) = record.as_deref_mut() {
            if r.pose != -1 {
                self.previous = Some(r.pose);
            }
            r.pose = self.pose.unwrap_or(-1);
            self.offset = r.time;
        }
        if self.stripped {
            return;
        }
        self.length = 0.0;
        if self.previous.is_none() || self.pose == self.previous {
            self.start = 0.0;
        } else {
            self.entering = true;
            self.transition = true;
            if let Some(r) = record {
                r.time = 0.0;
            }
        }
    }

    /// The entering clip's name (`pose_%d` of the pose before, 0x007CE51B), where it is named.
    pub fn entering_clip(&self) -> Option<String> {
        self.entering.then(|| format!("pose_{}", self.previous.unwrap_or(-1)))
    }

    /// The transition clip's name (`transition_%d_%d` of the pose before and the pose, 0x007CE534), where it is named.
    pub fn transition_clip(&self) -> Option<String> {
        self.transition
            .then(|| format!("transition_{}_{}", self.previous.unwrap_or(-1), self.pose.unwrap_or(-1)))
    }
}

/// What `Actor::UpdateFollowerAniHack` (0x007D6140) plays in a frame for an actor with a pose (+0x450): each clip's
/// `(weight, time)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PoseStep {
    /// Before the transition begins (an entering clip is named and `t < start`, 0x007D6282-0x007D6297): the entering clip.
    Before { enter: (f32, f32) },
    /// While the transition clip runs: the entering clip fading out over its first half second (none past it, when it is
    /// removed, 0x007D63C2) and the transition clip fading in, at its own time since the start.
    Crossfade {
        enter: Option<(f32, f32)>,
        transition: (f32, f32),
    },
    /// The transition has run its length, or there is none: the entering and transition clips removed (0x007D6436,
    /// 0x007D6445) and the loop played.
    Idle { idle: (f32, f32) },
}

/// The fade's length in seconds: the entering clip is weighted down by twice the time since the start (`FADD` 0x007D6347) and
/// removed once that time passes 0.5 (the float at 0x00AE7104, `FCOM` 0x007D6336).
const POSE_FADE: f32 = 0.5;

/// The clips' weights and times (`UpdateFollowerAniHack` 0x007D6140): `blend` (+0x4E4) is the share of the pose the cut's other
/// animations take, each clip weighted from what is left, clamped at 0. The loop's time is `((t - length) - start) * rate +
/// offset` (0x007D64CB-0x007D64E7), the offset 0 once an entering clip is named (0x007D6460); the entering clip plays at
/// `t + offset` (0x007D6299, 0x007D638D), the transition clip at `t - start` (0x007D631C).
///
/// Not ported: for an actor whose creature has an entry in table 289 (+0x4E0, set by `ApplyFollowerAniHack` 0x007E33C0 when
/// the entry is found) the loop's branch also weighs the entity's own roots against the cut's tree, root 1 at `1 - min(blend, 1)` and the
/// cut's tree at `min(blend, 1)` (`AnimBase::SetRootWeightById`, the entity's slot 35: 0x007D652C-0x007D65F2). Paragon plays
/// the cut's clips on the creature's one graph, stopping what it played when the cut prepares it, so it has no second root to
/// weigh (#516).
pub fn follower_pose_step(t: f32, timer: &PoseTimer, blend: f32) -> PoseStep {
    let rest = (1.0 - blend).max(0.0);
    if timer.entering && t < timer.start {
        return PoseStep::Before {
            enter: (rest, t + timer.offset),
        };
    }
    if timer.start + timer.length <= t || !timer.transition {
        let offset = if timer.entering { 0.0 } else { timer.offset };
        return PoseStep::Idle {
            idle: (rest, ((t - timer.length) - timer.start) * timer.rate + offset),
        };
    }
    let d = t - timer.start;
    // `d < 0.5 == (d == 0.5)` holds only past 0.5 (or for NaN): the entering clip is removed.
    let (enter, fade) = if (d < POSE_FADE) == (d == POSE_FADE) {
        (None, 1.0)
    } else {
        let fade = d + d;
        (Some(((rest * (1.0 - fade)).max(0.0), t + timer.offset)), fade)
    };
    PoseStep::Crossfade {
        enter,
        transition: ((rest * fade).max(0.0), d),
    }
}

/// The look-at flags `UpdateFollowerAniHack` (0x007D6140) leaves for the crossing of category 20 after it: once the transition
/// is over (or there is none), +0x15E and +0x161 say whether the loop is played for the first time (0x007D6479, 0x007D647F),
/// and that first time, with no transition named and another pose before, an actor with a look-at is reset to neutral and
/// +0x15F set (0x007D6485-0x007D64C4); while the transition runs, +0x15E is set (0x007D6418). Answers whether the look-at is
/// reset. `loop_begun` is +0x4DC, which the loop's
/// first play sets (`PlayOrUpdateAnimation` 0x007CE330).
pub fn follower_realign(t: f32, timer: &PoseTimer, loop_begun: bool, has_look_at: bool, realign: &mut Realign) -> bool {
    if timer.entering && t < timer.start {
        return false;
    }
    if timer.start + timer.length <= t || !timer.transition {
        let first = !loop_begun;
        realign.offset = first;
        realign.start = first;
        let reset = first && !timer.transition && timer.pose != timer.previous && has_look_at;
        if reset {
            realign.skip_test = true;
        }
        return reset;
    }
    realign.offset = true;
    false
}

/// The rows a release (`Conversation::ReleaseLookAt` 0x007F2800, [`crate::conversation::release_look_at`](crate::scripting::commands::Functions::release_look_at)) has the creature play, in order:
/// its current row applied again at once (`ReapplyCurrentAnimation` 0x00A5FDA0: the pause where the release made it current,
/// else the row it had, `before` where known, else `now`, the row it plays now), then the row `ReplayEffectAnimation` asks.
pub fn release_rows(
    shown: crate::conversation::scene_objects::ReleaseShown,
    before: Option<i32>,
    now: i32,
) -> Vec<i32> {
    let current = if shown.pause {
        crate::game::performing::PAUSE_ROW
    } else {
        before.unwrap_or(now)
    };
    std::iter::once(current).chain(shown.replay).collect()
}

/// The follower animation hack's entry for a tag (table 289 follower_ani_hack_tags, its AllowedList's table, filled once at
/// first use into the map 0x00C38E10: FindFollowerAniHackEntry 0x007E2210). Names ending in `*` are prefixes, the rest
/// get `.ani`; each lower-cased.
#[derive(Clone, Debug, Default)]
pub struct AniHack {
    allowed: Vec<String>,
    prefixes: Vec<String>,
    pub idle: String,
}

impl AniHack {
    /// Whether an animation action of this clip file stays (0x007E34B0-0x007E35A3): the exact name, as StringList::Contains
    /// compares, else a prefix in any case.
    pub fn keeps(&self, clip: &str) -> bool {
        self.allowed.iter().any(|a| a == clip)
            || self
                .prefixes
                .iter()
                .any(|p| clip.get(..p.len()).is_some_and(|c| c.eq_ignore_ascii_case(p)))
    }

    pub fn add(&mut self, animation: &str) {
        let lower = animation.to_ascii_lowercase();
        match lower.strip_suffix('*') {
            Some(prefix) => self.prefixes.push(prefix.to_owned()),
            None => self.allowed.push(lower + ".ani"),
        }
    }
}

/// The table `FindFollowerAniHackEntry` (0x007E2210) reads its tags, allowed lists and idles from: `FindTable` of 0x121 at
/// 0x007E2270.
pub const FOLLOWER_ANI_HACK_TABLE: i32 = 289;

/// One row of [`FOLLOWER_ANI_HACK_TABLE`] as `FindFollowerAniHackEntry` (0x007E2210) reads it: its Tag (column 0x88578372),
/// AllowedList (0x30420C44, the name of the table of animations) and IdleAnimation (0x60B54BC5), each as the row writes it,
/// none where the row's cell gives no string (the slot +0x30 read false).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AniHackRow {
    pub tag: Option<String>,
    pub allowed_list: Option<String>,
    pub idle: Option<String>,
}

/// The map 0x00C38E10 `FindFollowerAniHackEntry` (0x007E2210) fills once, at its first call (+0x00C38E08 set at 0x007E25AD
/// whatever it found): an entry by each row's tag **as written** (no lower-casing at 0x007E2389), its idle the row's last
/// (`operator=` 0x007E2390, so a tag of two rows keeps the later idle and gathers both lists), and each non-empty Animation
/// (column 0x43C8D895, 0x007E2410) of the row's AllowedList table [`AniHack::add`]ed (0x007E2449..0x007E2505). A row missing
/// any of its three cells is skipped (0x007E232E..0x007E236E); one whose list table is not there (`FindTableByName` 0x004E0590
/// null, 0x007E23AF) still makes its entry with its idle. `animations` reads a list table's Animation cells in row order, an
/// absent table's as none.
#[derive(Clone, Debug, Default)]
pub struct AniHacks(std::collections::HashMap<String, AniHack>);

impl AniHacks {
    /// The map from the table's rows, in row order.
    pub fn load(rows: impl IntoIterator<Item = AniHackRow>, mut animations: impl FnMut(&str) -> Vec<String>) -> Self {
        let mut map: std::collections::HashMap<String, AniHack> = std::collections::HashMap::new();
        for row in rows {
            let (Some(tag), Some(list), Some(idle)) = (row.tag, row.allowed_list, row.idle) else {
                continue;
            };
            let entry = map.entry(tag).or_default();
            entry.idle = idle;
            for animation in animations(&list).iter().filter(|a| !a.is_empty()) {
                entry.add(animation);
            }
        }
        Self(map)
    }

    /// `EC::Cutscene::Actor::FindFollowerAniHackEntry` (0x007E2210), past the load: the entry of the actor's mapped creature's
    /// tag (+0xB8) in lower case (`ToLowerAscii` 0x004C3970 at 0x007E25CC, then `find`); none with no mapped creature
    /// (`GetMappedCreature` 0x007CDD10 null, 0x007E25BF) or no entry of that key, so a row whose tag has a capital is never
    /// found.
    pub fn find_follower_ani_hack_entry(&self, creature_tag: Option<&str>) -> Option<&AniHack> {
        self.0.get(&creature_tag?.to_ascii_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::actor_list::actor_dependencies;
    use crate::conversation::cutscene::actor_list::actor_kept;
    use crate::conversation::cutscene::actor_list::keep_created_actions;

    /// Fixture: a row of table 289 with all three cells.
    fn hack_row(tag: &str, list: &str, idle: &str) -> AniHackRow {
        AniHackRow {
            tag: Some(tag.into()),
            allowed_list: Some(list.into()),
            idle: Some(idle.into()),
        }
    }

    /// Fixture: the map from rows, the list tables `lists` gives by name (an absent one as none).
    fn hacks(rows: Vec<AniHackRow>, lists: &[(&str, &[&str])]) -> AniHacks {
        AniHacks::load(rows, |name| {
            lists
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, a)| a.iter().map(|s| s.to_string()).collect())
                .unwrap_or_default()
        })
    }

    /// 0x007E25BF: with no mapped creature (`GetMappedCreature` 0x007CDD10 null) there is no entry, even where the map has rows.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_no_mapped_creature_has_no_entry() {
        let map = hacks(vec![hack_row("gen00fl_alistair", "list", "idle")], &[]);
        assert!(map.find_follower_ani_hack_entry(None).is_none());
        assert!(map.find_follower_ani_hack_entry(Some("gen00fl_alistair")).is_some());
    }

    /// 0x007E25CC: the creature's tag is lower-cased (`ToLowerAscii` 0x004C3970) before the find.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_lowercases_the_creatures_tag() {
        let map = hacks(vec![hack_row("gen00fl_alistair", "list", "idle")], &[]);
        let entry = map.find_follower_ani_hack_entry(Some("GEN00FL_Alistair"));
        assert_eq!(entry.map(|e| e.idle.as_str()), Some("idle"));
    }

    /// 0x007E2389: a row is keyed by its Tag as written; the lookup's key is lower case, so a tag with a capital is never found,
    /// whatever case the creature's tag has.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_a_row_tagged_with_a_capital_is_never_found() {
        let map = hacks(vec![hack_row("Gen00fl_Alistair", "list", "idle")], &[]);
        for tag in ["Gen00fl_Alistair", "gen00fl_alistair", "GEN00FL_ALISTAIR"] {
            assert!(map.find_follower_ani_hack_entry(Some(tag)).is_none(), "{tag}");
        }
    }

    /// 0x007E260A: a creature whose tag has no row has no entry.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_a_tag_with_no_row_has_no_entry() {
        let map = hacks(vec![hack_row("gen00fl_alistair", "list", "idle")], &[]);
        assert!(map.find_follower_ani_hack_entry(Some("gen00fl_morrigan")).is_none());
        assert!(
            hacks(vec![], &[])
                .find_follower_ani_hack_entry(Some("gen00fl_alistair"))
                .is_none()
        );
    }

    /// 0x007E2390: two rows of one tag fill one entry: the later row's idle, both rows' lists.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_rows_of_one_tag_share_an_entry_with_the_later_idle() {
        let map = hacks(
            vec![hack_row("dog", "first", "idle_a"), hack_row("dog", "second", "idle_b")],
            &[("first", &["sit"]), ("second", &["bark"])],
        );
        let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
        assert_eq!(entry.idle, "idle_b");
        assert!(entry.keeps("sit.ani") && entry.keeps("bark.ani"));
    }

    /// 0x007E24BC..0x007E2505: a name without `*` is lower-cased and given `.ani`, and only that exact clip is kept.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_a_plain_name_keeps_its_ani_exactly() {
        let map = hacks(vec![hack_row("dog", "list", "idle")], &[("list", &["Dog_Sit"])]);
        let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
        assert!(entry.keeps("dog_sit.ani"));
        assert!(!entry.keeps("dog_sit"), "the name is given .ani");
        assert!(!entry.keeps("dog_sit_long.ani"), "a plain name is no prefix");
    }

    /// 0x007E244F..0x007E24A0: a name ending in `*` is lower-cased and kept without it as a prefix: any clip beginning so stays.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_a_starred_name_is_a_prefix() {
        let map = hacks(vec![hack_row("dog", "list", "idle")], &[("list", &["Dog_Bark*"])]);
        let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
        assert!(entry.keeps("dog_bark_01.ani"));
        assert!(entry.keeps("dog_bark.ani"));
        assert!(!entry.keeps("dog_sit.ani"));
        assert!(
            !entry.keeps("dog_bar.ani"),
            "the whole prefix, without the star, must begin the clip"
        );
    }

    /// 0x007E2410: an empty Animation cell adds nothing, so no clip named `.ani` is kept and nothing is a prefix of all.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_an_empty_animation_adds_nothing() {
        let map = hacks(vec![hack_row("dog", "list", "idle")], &[("list", &["", "sit"])]);
        let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
        assert!(!entry.keeps(".ani"));
        assert!(!entry.keeps("bark.ani"));
        assert!(entry.keeps("sit.ani"));
    }

    /// 0x007E232E, 0x007E234E, 0x007E236E: a row whose Tag, AllowedList or IdleAnimation gives no string makes no entry.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_a_row_missing_a_cell_makes_no_entry() {
        let full = hack_row("dog", "list", "idle");
        let missing = [
            AniHackRow {
                tag: None,
                ..full.clone()
            },
            AniHackRow {
                allowed_list: None,
                ..full.clone()
            },
            AniHackRow {
                idle: None,
                ..full.clone()
            },
        ];
        for row in missing {
            let map = hacks(vec![row.clone()], &[("list", &["sit"])]);
            assert!(map.find_follower_ani_hack_entry(Some("dog")).is_none(), "{row:?}");
        }
    }

    /// 0x007E2389 before 0x007E23AF: a row whose AllowedList table is not there still makes its entry, with its idle and
    /// nothing kept.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_an_absent_list_table_still_makes_the_entry() {
        let map = hacks(vec![hack_row("dog", "missing", "idle")], &[]);
        let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
        assert_eq!(entry.idle, "idle");
        assert!(!entry.keeps("sit.ani"));
    }

    /// `Actor::AddAction` 0x007DEAC0 pushes only what `CreateAction` 0x007DDAA0 made (0x007DEAD6): an actor's list drops each
    /// action of a type the switch has no case for, wherever it stands, and keeps the others in the file's order.
    #[test]
    fn create_action_0x007ddaa0_an_actors_list_keeps_only_made_actions_in_order() {
        let mut list: Vec<(u8, char)> = vec![(4, 'a'), (5, 'x'), (25, 'b'), (0, 'y'), (47, 'c'), (48, 'z'), (13, 'd')];
        keep_created_actions(&mut list, |x| x.0);
        assert_eq!(list, [(4, 'a'), (25, 'b'), (47, 'c'), (13, 'd')]);
        let mut none: Vec<u8> = vec![5, 12, 26];
        keep_created_actions(&mut none, |x| *x);
        assert!(none.is_empty());
    }

    /// `Actor::CollectDependencies` (0x007D7180): a shared id is the first actor of it (`FindActorById` 0x007D0470), and each
    /// reference is pushed, none merged (`push_back` at 0x007D71AF and 0x007D7232), so an actor can be listed twice.
    #[test]
    fn collect_dependencies_takes_the_first_of_an_id_and_keeps_repeats() {
        let ids = [1, 2, 2];
        let deps = actor_dependencies(&ids, &[Some(2), None, None], &[vec![2], vec![], vec![]]);
        assert_eq!(deps[0], vec![1, 1]);
    }

    /// 0x007E0D7D, 0x007E0D8A: any other id is pushed onto the list, 0 and other negatives too.
    #[test]
    fn add_actor_0x007e0d20_keeps_every_other_id() {
        for id in [0, 1, 7, -2, i32::MIN, i32::MAX] {
            assert!(actor_kept(id), "{id}");
        }
    }

    /// 0x007E0D8A: the kept actors are pushed back as `Load` adds them, so they keep the file's order, each dropped one gone.
    #[test]
    fn add_actor_0x007e0d20_keeps_the_files_order() {
        let mut ids = vec![4, -1, 2, 0, -1, -3, 9];
        ids.retain(|&id| actor_kept(id));
        assert_eq!(ids, [4, 2, 0, -3, 9]);
    }

    /// A pose timer with a transition from pose 2 to pose 4, starting at `start`, of `length`, `rate` and `offset`.
    fn transition_timer(start: f32, length: f32, rate: f32, offset: f32) -> PoseTimer {
        PoseTimer {
            pose: Some(4),
            previous: Some(2),
            start,
            length,
            rate,
            offset,
            entering: true,
            transition: true,
            stripped: false,
        }
    }

    /// `UpdateFollowerAniHack` (0x007D6140): before the transition's start the entering clip at `t + offset`; through its first
    /// half second the entering clip fades out by twice the time since the start as the transition clip fades in at that time;
    /// past 0.5 the entering clip is gone (at exactly 0.5 it is still weighted, at 0); once the transition's length has run, the
    /// loop at `((t - length) - start) * rate`, its offset zeroed by the entering clip. Each weight is out of `1 - blend`.
    #[test]
    fn update_follower_ani_hack_0x007d6140_plays_entering_transition_then_loop() {
        let timer = transition_timer(1.0, 2.0, 2.0, 7.0);
        assert_eq!(
            follower_pose_step(0.5, &timer, 0.25),
            PoseStep::Before { enter: (0.75, 7.5) }
        );
        match follower_pose_step(1.25, &timer, 0.0) {
            PoseStep::Crossfade {
                enter: Some((w, at)),
                transition: (p, d),
            } => {
                assert!((w - 0.5).abs() < 1e-6 && (p - 0.5).abs() < 1e-6, "{w} {p}");
                assert_eq!((at, d), (8.25, 0.25));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            follower_pose_step(1.5, &timer, 0.0),
            PoseStep::Crossfade {
                enter: Some((0.0, _)),
                transition: (1.0, _)
            }
        ));
        assert!(matches!(
            follower_pose_step(2.0, &timer, 0.0),
            PoseStep::Crossfade {
                enter: None,
                transition: (1.0, _)
            }
        ));
        assert_eq!(
            follower_pose_step(5.0, &timer, 0.25),
            PoseStep::Idle { idle: (0.75, 4.0) },
            "(t - length - start) * rate, the entering clip zeroing the offset"
        );
        // With no transition the loop plays at once, its offset kept, the blend's rest clamped at 0.
        let still = PoseTimer {
            transition: false,
            entering: false,
            ..timer
        };
        assert_eq!(
            follower_pose_step(1.5, &still, 1.5),
            PoseStep::Idle { idle: (0.0, 4.0) }
        );
    }

    /// `UpdatePoseTransition` (0x007CE490): the participant's record gives the pose before and the loop's offset and takes this
    /// actor's pose; another pose before names the entering and transition clips and zeroes the record's time; the same one, or
    /// none, zeroes the transition's start; a stripped follower (+0x4DF) keeps the record's part only.
    #[test]
    fn update_pose_transition_0x007ce490_carries_the_pose_from_line_to_line() {
        /// Fixture: the poses.
        const POSE: i32 = 4;
        const BEFORE: i32 = 2;
        let constructed = PoseTimer::constructed(Some(POSE), None, 1.5, 0.75);
        let mut record = PoseRecord {
            pose: BEFORE,
            time: 3.25,
        };
        let mut timer = constructed;
        timer.update_pose_transition(Some(&mut record));
        assert_eq!((timer.previous, timer.offset, timer.start), (Some(BEFORE), 3.25, 1.5));
        assert!(timer.entering && timer.transition);
        assert_eq!(timer.entering_clip().as_deref(), Some("pose_2"));
        assert_eq!(timer.transition_clip().as_deref(), Some("transition_2_4"));
        assert_eq!(record, PoseRecord { pose: POSE, time: 0.0 });
        // The next line in the same pose: no transition, the start zeroed, the record's time kept as the offset.
        record.time = 6.0;
        let mut same = constructed;
        same.update_pose_transition(Some(&mut record));
        assert_eq!((same.previous, same.offset, same.start), (Some(POSE), 6.0, 0.0));
        assert!(!same.entering && !same.transition && same.transition_clip().is_none());
        assert_eq!(record.time, 6.0);
        // No record and no pose before (a script's cut): the start zeroed, nothing named.
        let mut alone = constructed;
        alone.update_pose_transition(None);
        assert_eq!((alone.previous, alone.start, alone.offset), (None, 0.0, 0.0));
        assert!(!alone.transition);
        // A record of -1 leaves the file's pose before.
        let mut fresh = PoseRecord::default();
        let mut from_file = PoseTimer::constructed(Some(POSE), Some(BEFORE), 1.5, 0.75);
        from_file.update_pose_transition(Some(&mut fresh));
        assert_eq!((from_file.previous, from_file.transition), (Some(BEFORE), true));
        // Stripped: the record's part only.
        let mut record = PoseRecord {
            pose: BEFORE,
            time: 2.0,
        };
        let mut stripped = constructed;
        stripped.strip();
        stripped.update_pose_transition(Some(&mut record));
        assert_eq!(
            (stripped.previous, stripped.offset, stripped.rate, stripped.start),
            (Some(BEFORE), 2.0, 1.0, 0.0)
        );
        assert!(!stripped.transition && !stripped.entering && stripped.pose.is_none());
        assert_eq!(record, PoseRecord { pose: -1, time: 2.0 });
    }

    /// `UpdateFollowerAniHack` (0x007D6140): the loop's first play sets +0x15E and +0x161 and later ones clear them; that first
    /// play resets the look-at to neutral (and sets +0x15F) only with no transition named, another pose before and a look-at;
    /// the transition sets +0x15E; before it nothing is touched.
    #[test]
    fn update_follower_ani_hack_0x007d6140_leaves_the_look_at_flags() {
        let still = PoseTimer {
            pose: Some(4),
            previous: Some(2),
            rate: 1.0,
            ..PoseTimer::default()
        };
        let mut r = Realign::default();
        assert!(follower_realign(0.0, &still, false, true, &mut r));
        assert!(r.offset && r.start && r.skip_test);
        let mut r = Realign {
            offset: true,
            start: true,
            ..Realign::default()
        };
        assert!(!follower_realign(0.5, &still, true, true, &mut r));
        assert!(!r.offset && !r.start && !r.skip_test);
        let same = PoseTimer {
            previous: Some(4),
            ..still
        };
        assert!(!follower_realign(0.0, &same, false, true, &mut Realign::default()));
        assert!(!follower_realign(0.0, &still, false, false, &mut Realign::default()));
        let timer = transition_timer(1.0, 2.0, 1.0, 0.0);
        let mut r = Realign::default();
        assert!(!follower_realign(0.5, &timer, false, true, &mut r));
        assert_eq!(r, Realign::default());
        assert!(!follower_realign(1.5, &timer, false, true, &mut r));
        assert!(r.offset && !r.start);
    }

    #[test]
    fn the_hack_keeps_exact_clips_and_prefixes_and_strips_a_humanoid_pose_from_a_creature_that_plays_none() {
        let mut hack = AniHack::default();
        hack.add("cs*");
        hack.add("MH.dg_tk_up");
        assert!(hack.keeps("mh.dg_tk_up.ani"));
        // The exact list compares as it is, and a prefix in any case.
        assert!(!hack.keeps("MH.dg_tk_up.ani"));
        assert!(hack.keeps("CS_shale.awaken.ani"));
        assert!(!hack.keeps("mh.po_body_01.ani"));
        assert!(!hack.keeps("c"));
        assert!(strips_with_no_entry(true, true, Some(false)));
        assert!(!strips_with_no_entry(true, true, Some(true)));
        assert!(!strips_with_no_entry(true, true, None));
        assert!(!strips_with_no_entry(false, true, Some(false)));
        assert!(!strips_with_no_entry(true, false, Some(false)));
    }

    /// Fixture: a table 289 entry keeping `exact` (its AllowedList name), any clip under `prefix*`, and idling on `idle`.
    fn hack_entry(exact: &str, prefix: &str, idle: &str) -> AniHack {
        let mut entry = AniHack::default();
        entry.add(exact);
        entry.add(&format!("{prefix}*"));
        entry.idle = idle.to_owned();
        entry
    }

    /// Fixture: the actions' clips as `apply_follower_ani_hack` takes them, None for an action that is not an animation.
    fn clips(list: &[Option<&str>]) -> Vec<Option<String>> {
        list.iter().map(|c| c.map(str::to_owned)).collect()
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): an entry found (0x007E3403) strips the actor whatever its pose flags.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_strips_an_actor_with_an_entry_whatever_its_pose() {
        let entry = hack_entry("a", "b", "idle");
        let applied = apply_follower_ani_hack(Some(&entry), false, false, None, clips(&[Some("x.ani")]));
        assert_eq!(applied.map(|h| h.removed), Some(vec![true]));
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): with no entry, only an actor with a pose (+0x450), PoseHumanoid (+0x451) and an
    /// appearance whose PlayHumanoidAnimations is clear is stripped (0x007E340E-0x007E3456); else nothing changes.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_strips_with_no_entry_only_a_humanoid_pose_that_plays_none() {
        let list = || clips(&[Some("x.ani")]);
        assert!(apply_follower_ani_hack(None, true, true, Some(false), list()).is_some());
        assert_eq!(apply_follower_ani_hack(None, false, true, Some(false), list()), None);
        assert_eq!(apply_follower_ani_hack(None, true, false, Some(false), list()), None);
        assert_eq!(
            apply_follower_ani_hack(None, true, true, None, list()),
            None,
            "no appearance (-1)"
        );
        assert_eq!(apply_follower_ani_hack(None, true, true, Some(true), list()), None);
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): with no entry, every animation action (type 4, 0x007E34B6) is removed
    /// (0x007E34ED to `RemoveAt` 0x007E35E6), and no action of another type.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_with_no_entry_removes_every_animation() {
        let applied = apply_follower_ani_hack(
            None,
            true,
            true,
            Some(false),
            clips(&[Some("a.ani"), None, Some("cs_b.ani")]),
        );
        assert_eq!(applied.unwrap().removed, vec![true, false, true]);
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): an entry keeps an animation whose clip is exactly an allowed name, lower-cased with
    /// `.ani` (`StringList::Contains` 0x004C5B30 at 0x007E34FA, a case-sensitive compare).
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_keeps_an_exact_allowed_clip() {
        let entry = hack_entry("MH.Wave", "zz", "idle");
        let applied = apply_follower_ani_hack(
            Some(&entry),
            false,
            false,
            None,
            clips(&[Some("mh.wave.ani"), Some("MH.Wave.ani"), Some("mh.wave")]),
        );
        assert_eq!(applied.unwrap().removed, vec![false, true, true]);
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): an entry keeps an animation whose clip begins with one of its prefixes in any case
    /// (`substr` + `EqualsNoCase` 0x004C0A50, 0x007E3581-0x007E3596); a clip shorter than the prefix does not match (0x007E3574),
    /// nor one holding it further in.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_keeps_a_clip_under_a_prefix_in_any_case() {
        let entry = hack_entry("zz", "cs_", "idle");
        let applied = apply_follower_ani_hack(
            Some(&entry),
            false,
            false,
            None,
            clips(&[Some("CS_shale.ani"), Some("cs"), Some("x_cs_a.ani")]),
        );
        assert_eq!(applied.unwrap().removed, vec![false, true, true]);
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): with an entry, every other animation is removed (0x007E35DB to `RemoveAt`), and the
    /// actions of other types and the kept ones stay, in their order.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_with_an_entry_removes_the_rest_of_the_animations() {
        let entry = hack_entry("wave", "cs_", "idle");
        let applied = apply_follower_ani_hack(
            Some(&entry),
            false,
            false,
            None,
            clips(&[
                Some("other.ani"),
                None,
                Some("cs_a.ani"),
                Some("wave.ani"),
                Some("more.ani"),
            ]),
        );
        assert_eq!(applied.unwrap().removed, vec![true, false, false, false, true]);
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): the stripped actor's loop (+0x478) is its entry's IdleAnimation, else `pause`
    /// (0x00B23674, 0x007E361D-0x007E3647).
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_plays_the_entry_idle_else_pause() {
        let entry = hack_entry("a", "b", "fidget");
        let with = apply_follower_ani_hack(Some(&entry), false, false, None, clips(&[]));
        assert_eq!(with.unwrap().idle, "fidget");
        let without = apply_follower_ani_hack(None, true, true, Some(false), clips(&[]));
        assert_eq!(without.unwrap().idle, FOLLOWER_ANI_HACK_DEFAULT_IDLE);
    }

    /// Fixture: a pose timer mid-transition, every field set.
    fn posed_timer() -> PoseTimer {
        PoseTimer {
            pose: Some(4),
            previous: Some(2),
            start: 1.5,
            length: 2.0,
            rate: 0.5,
            offset: 3.0,
            entering: true,
            transition: true,
            stripped: false,
        }
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): a stripped actor has no pose and none before (+0x454, +0x458 = -1, 0x007E360C,
    /// 0x007E3612), and its entering and transition clips are emptied (0x007E366B, 0x007E367B).
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_clears_the_poses_and_the_clips() {
        let mut timer = posed_timer();
        timer.strip();
        assert_eq!((timer.pose, timer.previous), (None, None));
        assert_eq!((timer.entering_clip(), timer.transition_clip()), (None, None));
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): the length (+0x4D0) and start (+0x4D8) are 0 and the rate (+0x4D4) 1.0, whatever the
    /// file's PoseSpeed (0x007E3680-0x007E3690).
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_zeroes_the_length_and_start_and_plays_at_rate_one() {
        let mut timer = posed_timer();
        timer.strip();
        assert_eq!((timer.length, timer.start, timer.rate), (0.0, 0.0, HACKED_POSE_RATE));
    }

    /// `ApplyFollowerAniHack` (0x007E33C0) sets +0x4DF (0x007E345C), so the bind's `UpdatePoseTransition` (0x007CE490, the test
    /// at 0x007CE4E4) names no entering or transition clip and leaves the length, the start and the record's time, even
    /// where the record's pose differs.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_marks_the_actor_so_the_bind_names_no_transition() {
        let mut timer = posed_timer();
        timer.strip();
        assert!(timer.stripped);
        let mut record = PoseRecord { pose: 7, time: 5.0 };
        timer.update_pose_transition(Some(&mut record));
        assert!(!timer.entering && !timer.transition);
        assert_eq!((timer.length, timer.start), (0.0, 0.0));
        assert_eq!(record, PoseRecord { pose: -1, time: 5.0 });
    }

    /// `ApplyFollowerAniHack` (0x007E33C0) does not write the loop's offset (+0x4CC): the participant's last loop time stands.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_keeps_the_loop_offset() {
        let mut timer = posed_timer();
        timer.strip();
        assert_eq!(timer.offset, 3.0);
    }
}

/// Contracts of the cutscene player, through core's public API (the exe's address in each name).
#[cfg(test)]
mod cutscene_tests {

    /// `ReapplyCurrentAnimation` (0x00A5FDA0) after the ambient choice (`test al, 1` at 0x007F298A): a release that made the
    /// pause current reapplies the pause; one that handed the creature to its ambient behaviour reapplies the row it had (the
    /// row it plays now where that is not known); `ReplayEffectAnimation`'s row follows either way.
    #[test]
    fn a_release_reapplies_the_pause_or_the_row_it_had() {
        use crate::conversation::scene_objects::ReleaseShown;
        let pause_row = crate::game::performing::PAUSE_ROW;
        let pause = ReleaseShown {
            pause: true,
            replay: Some(3),
        };
        let ambient = ReleaseShown {
            pause: false,
            replay: None,
        };
        assert_eq!(super::release_rows(pause, Some(640), 7), [pause_row, 3]);
        assert_eq!(super::release_rows(ambient, Some(640), 7), [640]);
        assert_eq!(super::release_rows(ambient, None, 7), [7]);
    }
}
