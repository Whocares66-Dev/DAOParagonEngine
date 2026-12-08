use super::*;
use crate::conversation::cutscene::actor_list::{actor_dependencies, actor_kept, keep_created_actions};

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
            .map_or_else(Vec::new, |(_, a)| a.iter().map(ToString::to_string).collect())
    })
}

/// Fixture: a table 289 entry keeping `exact` (its AllowedList name), any clip under `prefix*`, and idling on
/// `idle`.
fn hack_entry(exact: &str, prefix: &str, idle: &str) -> AniHack {
    let mut entry = AniHack::default();
    entry.add(exact);
    entry.add(&format!("{prefix}*"));
    entry.idle = idle.to_owned();
    entry
}

/// Fixture: the actions' clips as `apply_follower_ani_hack` takes them, None for an action that is not an
/// animation.
fn clips(list: &[Option<&str>]) -> Vec<Option<String>> {
    list.iter().map(|c| c.map(str::to_owned)).collect()
}

/// 0x007E25BF: with no mapped creature (`GetMappedCreature` 0x007CDD10 null) there is no entry, even where the map
/// has rows.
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

/// 0x007E2389: a row is keyed by its Tag as written; the lookup's key is lower case, so a tag with a capital is
/// never found, whatever case the creature's tag has.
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

/// 0x007E244F..0x007E24A0: a name ending in `*` is lower-cased and kept without it as a prefix: any clip beginning
/// so stays.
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

/// 0x007E2410: an empty Animation cell adds nothing, so no clip named `.ani` is kept and nothing is a prefix of
/// all.
#[test]
fn find_follower_ani_hack_entry_0x007e2210_an_empty_animation_adds_nothing() {
    let map = hacks(vec![hack_row("dog", "list", "idle")], &[("list", &["", "sit"])]);
    let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
    assert!(!entry.keeps(".ani"));
    assert!(!entry.keeps("bark.ani"));
    assert!(entry.keeps("sit.ani"));
}

/// 0x007E232E, 0x007E234E, 0x007E236E: a row whose Tag, AllowedList or IdleAnimation gives no string makes no
/// entry.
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
        AniHackRow { idle: None, ..full },
    ];
    for row in missing {
        let map = hacks(vec![row.clone()], &[("list", &["sit"])]);
        assert!(map.find_follower_ani_hack_entry(Some("dog")).is_none(), "{row:?}");
    }
}

/// 0x007E2389 before 0x007E23AF: a row whose AllowedList table is not there still makes its entry, with its idle
/// and nothing kept.
#[test]
fn find_follower_ani_hack_entry_0x007e2210_an_absent_list_table_still_makes_the_entry() {
    let map = hacks(vec![hack_row("dog", "missing", "idle")], &[]);
    let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
    assert_eq!(entry.idle, "idle");
    assert!(!entry.keeps("sit.ani"));
}

/// `Actor::AddAction` 0x007DEAC0 pushes only what `CreateAction` 0x007DDAA0 made (0x007DEAD6): an actor's list
/// drops each action of a type the switch has no case for, wherever it stands, and keeps the others in the file's
/// order.
#[test]
fn create_action_0x007ddaa0_an_actors_list_keeps_only_made_actions_in_order() {
    let mut list: Vec<(u8, char)> = vec![(4, 'a'), (5, 'x'), (25, 'b'), (0, 'y'), (47, 'c'), (48, 'z'), (13, 'd')];
    keep_created_actions(&mut list, |x| x.0);
    assert_eq!(list, [(4, 'a'), (25, 'b'), (47, 'c'), (13, 'd')]);
    let mut none: Vec<u8> = vec![5, 12, 26];
    keep_created_actions(&mut none, |x| *x);
    assert!(none.is_empty());
}

/// `Actor::CollectDependencies` (0x007D7180): a shared id is the first actor of it (`FindActorById` 0x007D0470),
/// and each reference is pushed, none merged (`push_back` at 0x007D71AF and 0x007D7232), so an actor can be listed
/// twice.
#[test]
fn collect_dependencies_takes_the_first_of_an_id_and_keeps_repeats() {
    let ids = [1, 2, 2];
    let deps = actor_dependencies(&ids, &[Some(2), None, None], &[vec![2], vec![], vec![]]);
    assert_eq!(deps[0], vec![1, 1]);
}

/// 0x007E0D7D, 0x007E0D8A: any other id is pushed onto the list (as `Load` adds them, so in the file's order), 0
/// and other negatives too.
#[test]
fn add_actor_0x007e0d20_keeps_every_other_id() {
    for id in [0, 1, 7, -2, i32::MIN, i32::MAX] {
        assert!(actor_kept(id), "{id}");
    }
}

/// 0x007E0D8A: the kept actors are pushed back as `Load` adds them, so they keep the file's order, each dropped one
/// gone.
#[test]
fn add_actor_0x007e0d20_keeps_the_files_order() {
    let mut ids = vec![4, -1, 2, 0, -1, -3, 9];
    ids.retain(|&id| actor_kept(id));
    assert_eq!(ids, [4, 2, 0, -3, 9]);
}

/// `ApplyFollowerAniHack` (0x007E33C0): an entry found (0x007E3403) strips the actor whatever its pose flags.
#[test]
fn apply_follower_ani_hack_0x007e33c0_strips_an_actor_with_an_entry_whatever_its_pose() {
    let entry = hack_entry("a", "b", "idle");
    let applied = apply_follower_ani_hack(Some(&entry), false, false, None, clips(&[Some("x.ani")]));
    assert_eq!(applied.map(|h| h.removed), Some(vec![true]));
}

/// `ApplyFollowerAniHack` (0x007E33C0): with no entry, only an actor with a pose (+0x450), PoseHumanoid (+0x451)
/// and an appearance whose PlayHumanoidAnimations is clear is stripped (0x007E340E-0x007E3456); else nothing
/// changes.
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

/// `ApplyFollowerAniHack` (0x007E33C0): an entry keeps an animation whose clip is exactly an allowed name,
/// lower-cased with `.ani` (`StringList::Contains` 0x004C5B30 at 0x007E34FA, a case-sensitive compare).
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

/// `ApplyFollowerAniHack` (0x007E33C0): an entry keeps an animation whose clip begins with one of its prefixes in
/// any case (`substr` + `EqualsNoCase` 0x004C0A50, 0x007E3581-0x007E3596); a clip shorter than the prefix does not
/// match (0x007E3574), nor one holding it further in.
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

/// `ApplyFollowerAniHack` (0x007E33C0): with an entry, every other animation is removed (0x007E35DB to `RemoveAt`),
/// and the actions of other types and the kept ones stay, in their order.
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

/// `ApplyFollowerAniHack` (0x007E33C0): the stripped actor's loop (+0x478) is its entry's IdleAnimation, else
/// `pause` (0x00B23674, 0x007E361D-0x007E3647).
#[test]
fn apply_follower_ani_hack_0x007e33c0_plays_the_entry_idle_else_pause() {
    let entry = hack_entry("a", "b", "fidget");
    let with = apply_follower_ani_hack(Some(&entry), false, false, None, clips(&[]));
    assert_eq!(with.unwrap().idle, "fidget");
    let without = apply_follower_ani_hack(None, true, true, Some(false), clips(&[]));
    assert_eq!(without.unwrap().idle, FOLLOWER_ANI_HACK_DEFAULT_IDLE);
}
