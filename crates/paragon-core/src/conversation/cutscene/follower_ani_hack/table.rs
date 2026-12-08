//! Follower animation hack table (`follower_ani_hack_tags`, table 289) and `Actor::ApplyFollowerAniHack`.

use std::collections::HashMap;

/// The pose loop a stripped follower with no table 289 entry plays: the literal `L"pause"` at 0x00B23674, which
/// `ApplyFollowerAniHack` (0x007E3621) assigns to the loop's name (+0x478).
pub const FOLLOWER_ANI_HACK_DEFAULT_IDLE: &str = "pause";

/// The table `FindFollowerAniHackEntry` (0x007E2210) reads its tags, allowed lists and idles from: `FindTable` of 0x121
/// at 0x007E2270.
pub const FOLLOWER_ANI_HACK_TABLE: i32 = 289;

/// Stack buffer size for zero-allocation ASCII lowercasing during creature tag lookups.
const TAG_LOWER_STACK_LEN: usize = 64;

/// How an animation action the follower-animation pass strips is decided (`ApplyFollowerAniHack` 0x007E33C0): the actor
/// has a pose (+0x450), `CutsceneActorPoseHumanoid` (+0x451) and an appearance (+0x3E0) whose `PlayHumanoidAnimations`
/// is clear.
pub fn strips_with_no_entry(has_pose: bool, pose_humanoid: bool, plays_humanoid: Option<bool>) -> bool {
    has_pose && pose_humanoid && plays_humanoid == Some(false)
}

/// What `ApplyFollowerAniHack` does to an actor it strips: which of its actions it takes off the list, and the loop it
/// plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowerAniHack {
    /// For each action in the list's order, whether it is taken off (`RemoveAt` 0x004A62E0 at 0x007E35E6).
    pub removed: Vec<bool>,
    /// The pose loop's name (+0x478, 0x007E3641): the entry's `IdleAnimation`, else [`FOLLOWER_ANI_HACK_DEFAULT_IDLE`].
    pub idle: String,
}

/// `EC::Cutscene::Actor::ApplyFollowerAniHack` (0x007E33C0), at the end of `Actor::Bind`: an actor whose creature has
/// an entry in table 289 (`entry`, `FindFollowerAniHackEntry` 0x007E2210), or that [`strips_with_no_entry`]
/// (0x007E340E-0x007E3456), is stripped; else nothing changes (None). A stripped actor loses each animation action
/// (type 4, 0x007E34B6) its entry does not keep ([`AniHack::keeps`], 0x007E34F3-0x007E35A3), every one where it has no
/// entry, and plays the entry's idle, or `pause` with none (0x007E361D-0x007E3647); its pose timer is
/// [`super::PoseTimer::strip`]ped. `animation_clips` gives each action in the list's order: its clip file for an
/// animation action, None for any other.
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

/// The follower-animation table's entry for a tag (table 289 follower_ani_hack_tags, its AllowedList's table, filled
/// once at first use into the map 0x00C38E10: FindFollowerAniHackEntry 0x007E2210). Names ending in `*` are prefixes,
/// the rest get `.ani`; each lower-cased.
#[derive(Clone, Debug, Default)]
pub struct AniHack {
    allowed: Vec<String>,
    prefixes: Vec<String>,
    pub idle: String,
}

impl AniHack {
    /// Whether an animation action of this clip file stays (0x007E34B0-0x007E35A3): the exact name, as
    /// StringList::Contains compares, else a prefix in any case.
    pub fn keeps(&self, clip: &str) -> bool {
        self.allowed.iter().any(|a| a == clip)
            || self
                .prefixes
                .iter()
                .any(|p| clip.get(..p.len()).is_some_and(|c| c.eq_ignore_ascii_case(p)))
    }

    pub fn add(&mut self, animation: &str) {
        if let Some(prefix) = animation.strip_suffix('*') {
            self.prefixes.push(prefix.to_ascii_lowercase());
        } else {
            let mut name = String::with_capacity(animation.len() + 4);
            name.push_str(animation);
            name.make_ascii_lowercase();
            name.push_str(".ani");
            self.allowed.push(name);
        }
    }
}

/// One row of [`FOLLOWER_ANI_HACK_TABLE`] as `FindFollowerAniHackEntry` (0x007E2210) reads it: its Tag (column
/// 0x88578372), AllowedList (0x30420C44, the name of the table of animations) and IdleAnimation (0x60B54BC5), each as
/// the row writes it, none where the row's cell gives no string (the slot +0x30 read false).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AniHackRow {
    pub tag: Option<String>,
    pub allowed_list: Option<String>,
    pub idle: Option<String>,
}

/// The map 0x00C38E10 `FindFollowerAniHackEntry` (0x007E2210) fills once, at its first call (+0x00C38E08 set at
/// 0x007E25AD whatever it found): an entry by each row's tag **as written** (no lower-casing at 0x007E2389), its idle
/// the row's last (`operator=` 0x007E2390, so a tag of two rows keeps the later idle and gathers both lists), and each
/// non-empty Animation (column 0x43C8D895, 0x007E2410) of the row's AllowedList table [`AniHack::add`]ed
/// (0x007E2449..0x007E2505). A row missing any of its three cells is skipped (0x007E232E..0x007E236E); one whose list
/// table is not there (`FindTableByName` 0x004E0590 null, 0x007E23AF) still makes its entry with its idle. `animations`
/// reads a list table's Animation cells in row order, an absent table's as none.
#[derive(Clone, Debug, Default)]
pub struct AniHacks(HashMap<String, AniHack>);

impl AniHacks {
    /// The map from the table's rows, in row order.
    pub fn load(rows: impl IntoIterator<Item = AniHackRow>, mut animations: impl FnMut(&str) -> Vec<String>) -> Self {
        let mut map: HashMap<String, AniHack> = HashMap::new();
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

    /// `EC::Cutscene::Actor::FindFollowerAniHackEntry` (0x007E2210), past the load: the entry of the actor's mapped
    /// creature's tag (+0xB8) in lower case (`ToLowerAscii` 0x004C3970 at 0x007E25CC, then `find`); none with no mapped
    /// creature (`GetMappedCreature` 0x007CDD10 null, 0x007E25BF) or no entry of that key, so a row whose tag has a
    /// capital is never found.
    pub fn find_follower_ani_hack_entry(&self, creature_tag: Option<&str>) -> Option<&AniHack> {
        let tag = creature_tag?;
        if !tag.bytes().any(|b| b.is_ascii_uppercase()) {
            return self.0.get(tag);
        }
        if tag.len() <= TAG_LOWER_STACK_LEN {
            let mut buf = [0u8; TAG_LOWER_STACK_LEN];
            for (dst, src) in buf.iter_mut().zip(tag.bytes()) {
                *dst = src.to_ascii_lowercase();
            }
            if let Ok(lower) = std::str::from_utf8(&buf[..tag.len()]) {
                return self.0.get(lower);
            }
        }
        self.0.get(&tag.to_ascii_lowercase())
    }
}
