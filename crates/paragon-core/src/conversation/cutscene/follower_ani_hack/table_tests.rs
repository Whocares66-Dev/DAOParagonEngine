use super::*;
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

/// FindFollowerAniHackEntry (0x007E2210) keys rows as written (0x007E2389), then folds the mapped tag (0x007E25CC).
#[test]
fn follower_lookup_lowercases_the_creature_tag_only() {
    for (row, tag, idle) in [
        (Some("gen00fl_alistair"), None, None),
        (Some("gen00fl_alistair"), Some("gen00fl_alistair"), Some("idle")),
        (Some("gen00fl_alistair"), Some("GEN00FL_Alistair"), Some("idle")),
        (Some("Gen00fl_Alistair"), Some("Gen00fl_Alistair"), None),
        (Some("Gen00fl_Alistair"), Some("gen00fl_alistair"), None),
        (Some("Gen00fl_Alistair"), Some("GEN00FL_ALISTAIR"), None),
        (Some("gen00fl_alistair"), Some("gen00fl_morrigan"), None),
        (None, Some("gen00fl_alistair"), None),
    ] {
        let rows = row.into_iter().map(|name| hack_row(name, "list", "idle")).collect();
        let map = hacks(rows, &[]);
        assert_eq!(
            map.find_follower_ani_hack_entry(tag).map(|e| e.idle.as_str()),
            idle,
            "{row:?}, {tag:?}"
        );
    }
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

/// FindFollowerAniHackEntry (0x007E2210) skips blanks and strips a terminal star or appends .ani (0x007E2410–0x007E2505).
#[test]
fn animation_cells_distinguish_names_prefixes_and_blanks() {
    for (cells, kept, rejected) in [
        (&["Dog_Sit"][..], &["dog_sit.ani"][..], &["dog_sit", "dog_sit_long.ani"]),
        (
            &["Dog_Bark*"],
            &["dog_bark_01.ani", "dog_bark.ani"],
            &["dog_sit.ani", "dog_bar.ani"],
        ),
        (&["", "sit"], &["sit.ani"], &[".ani", "bark.ani"]),
    ] {
        let map = hacks(vec![hack_row("dog", "list", "idle")], &[("list", cells)]);
        let entry = map.find_follower_ani_hack_entry(Some("dog")).unwrap();
        for clip in kept {
            assert!(entry.keeps(clip), "{clip}");
        }
        for clip in rejected {
            assert!(!entry.keeps(clip), "{clip}");
        }
    }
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

/// ApplyFollowerAniHack (0x007E33C0) matches exact list entries case-sensitively and prefixes without case.
#[test]
fn allowed_animations_match_lowercase_exact_names_or_prefixes() {
    for (exact, prefix, names) in [
        ("MH.Wave", "zz", ["mh.wave.ani", "MH.Wave.ani", "mh.wave"]),
        ("zz", "cs_", ["CS_shale.ani", "cs", "x_cs_a.ani"]),
    ] {
        let entry = hack_entry(exact, prefix, "idle");
        let applied = apply_follower_ani_hack(Some(&entry), false, false, None, clips(&names.map(Some)));
        assert_eq!(applied.unwrap().removed, vec![false, true, true], "{names:?}");
    }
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
