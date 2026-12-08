use super::attachments::*;
use crate::conversation::cutscene::step;
use crate::math::{Quat, Vec3};
use std::collections::HashMap;

/// Fixture: a link's `NodeID` that names no node in particular, the target's default node.
const DEFAULT_NODE: i32 = -1;
/// Fixture: a crust hook id or a `weaponparts.gda` row.
const NODE_ID: i32 = 3;

fn link_of(node: i32, crust: bool) -> step::Link {
    step::Link {
        target: 1,
        node,
        crust,
        offset: None,
    }
}

/// `ActionLinkToActor::Update` (0x007D3CF0): a row whose `AttachNode` cell is empty leaves the node's name empty
/// (0x007D3D83..0x007D3DAA), and an empty name takes the target's default node (virtual +0x68, 0x007D3DF3); the row
/// asked for is the link's NodeID.
#[test]
fn action_link_to_actor_update_0x007d3cf0_an_empty_attach_node_is_the_default_node() {
    let target = 1u32;
    let bone = 2u32;
    let mut asked = None;
    assert_eq!(
        link_node(
            &link_of(NODE_ID, false),
            target,
            [bone],
            |_| None,
            |_, _: &str| true,
            |row| {
                asked = Some(row);
                String::new()
            }
        ),
        Some(target)
    );
    assert_eq!(asked, Some(NODE_ID), "the row read is the link's NodeID");
}

/// `ActionLinkToActor::Update` (0x007D3CF0): NodeID -1 reads no table (0x007D3D29) and is the target's default
/// node, even for a crust link.
#[test]
fn action_link_to_actor_update_0x007d3cf0_node_minus_one_is_the_default_node() {
    let target = 1u32;
    let bone = 2u32;
    for crust in [false, true] {
        assert_eq!(
            link_node(
                &link_of(DEFAULT_NODE, crust),
                target,
                [bone],
                |_| Some(DEFAULT_NODE),
                |_, _: &str| true,
                |_| panic!("no row is read for NodeID -1")
            ),
            Some(target)
        );
    }
}

/// `ActionLinkToActor::Update` (0x007D3CF0): without IsTargetCrust the node is the target's node named by the row's
/// `AttachNode` (0x007D3D83..0x007D3DAA, found by name at 0x007D3DFE), not a crust hook of the same id.
#[test]
fn action_link_to_actor_update_0x007d3cf0_a_row_names_the_node() {
    let (target, hooked, bone) = (1u32, 2u32, 3u32);
    assert_eq!(
        link_node(
            &link_of(NODE_ID, false),
            target,
            [hooked, bone],
            |e| (e == hooked).then_some(NODE_ID),
            |e, n: &str| e == bone && n == "Prop01",
            |row| if row == NODE_ID { "Prop01".into() } else { String::new() }
        ),
        Some(bone)
    );
}

/// `ActionLinkToActor::Update` (0x007D3CF0): with IsTargetCrust the node is the target's crust hook of the id
/// (`CrustHookMap::FindSlot`, 0x007D3D35..0x007D3D7C), and no table row is read.
#[test]
fn action_link_to_actor_update_0x007d3cf0_a_crust_link_takes_the_hook_of_its_id() {
    let (target, other, hooked) = (1u32, 2u32, 3u32);
    assert_eq!(
        link_node(
            &link_of(NODE_ID, true),
            target,
            [other, hooked],
            |e| Some(if e == hooked { NODE_ID } else { NODE_ID + 1 }),
            |_, _: &str| true,
            |_| panic!("a crust link reads no row")
        ),
        Some(hooked)
    );
}

/// `ActionLinkToActor::Update` (0x007D3CF0): a target with no node of the name or the hook gives no node, and
/// nothing is attached or detached (0x007D3E0E; `Object::AttachToObjectNode` 0x0054D860 returns false for a null
/// node, 0x0054D898).
#[test]
fn action_link_to_actor_update_0x007d3cf0_a_target_without_the_node_gives_none() {
    let (target, bone) = (1u32, 2u32);
    for crust in [false, true] {
        assert_eq!(
            link_node(
                &link_of(NODE_ID, crust),
                target,
                [bone],
                |_| None,
                |_, _: &str| false,
                |_| "Prop01".into()
            ),
            None
        );
    }
}

/// `Object::AttachToObjectNode` (0x0054D860): the dependency on the same node of the same target is kept
/// (0x0054D950), and the model's emitters keep their motion frames (0x0054DA2C skips `UpdateMotionFrames`).
#[test]
fn attach_to_object_node_0x0054d860_keeps_the_dependency_on_the_same_node() {
    let model = 1u32;
    let node = 2u32;
    let parent = 3u32;
    let mut active = HashMap::new();
    assert_eq!(
        attach_to_object_node(&mut active, model, node, Some(parent), None).0,
        Attachment::Made
    );
    let (kept, _) = attach_to_object_node(&mut active, model, node, Some(node), None);
    assert_eq!(kept, Attachment::Kept);
    assert!(!kept.resets_motion_frames());
    assert_eq!(
        active.get(&model),
        Some(&(Some(parent), node)),
        "the parent it had before the link stays the one Unlink puts back"
    );
}

/// `Object::AttachToObjectNode` (0x0054D860): a dependency on another node of the target is detached and deleted
/// (0x0054D928..0x0054D94C) and a new one made on the node asked for, whose emitters' motion frames are reset
/// (0x0054DA2C).
#[test]
fn attach_to_object_node_0x0054d860_moves_the_model_to_another_node() {
    let model = 1u32;
    let first = 2u32;
    let second = 3u32;
    let parent = 4u32;
    let mut active = HashMap::new();
    attach_to_object_node(&mut active, model, first, Some(parent), None);
    let (moved, _) = attach_to_object_node(&mut active, model, second, Some(first), None);
    assert_eq!(moved, Attachment::Moved);
    assert!(moved.resets_motion_frames());
    assert_eq!(
        active.get(&model),
        Some(&(Some(parent), second)),
        "one dependency, on the new node; the old one is gone"
    );
    assert_eq!(active.len(), 1);
}

/// `Object::AttachToObjectNode` (0x0054D860) with no dependency: a new one is made (0x0054D973..0x0054D9CB) and the
/// attach succeeds (0x0054DAA4: true), its emitters' motion frames reset (`UpdateMotionFrames(1)`, 0x0054DA2C).
#[test]
fn attach_to_object_node_0x0054d860_makes_a_dependency_where_there_is_none() {
    let model = 1u32;
    let node = 2u32;
    let mut active = HashMap::new();
    let (made, _) = attach_to_object_node(&mut active, model, node, None, None);
    assert_eq!(made, Attachment::Made);
    assert!(made.resets_motion_frames());
    assert_eq!(active.get(&model), Some(&(None, node)));
}

/// `Object::AttachToObjectNode` (0x0054D860): the offset translation and rotation given (`SetOffsetTranslation`
/// 0x00542EA0, `SetOffsetRotation` 0x00542ED0) are written to the dependency, new or kept (0x0054D9CD..0x0054DA18):
/// the model's place on its node.
#[test]
fn attach_to_object_node_0x0054d860_places_the_model_by_its_offset() {
    let model = 1u32;
    let node = 2u32;
    let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
    let other = (Vec3::new(-4.0, 0.5, 2.0), Quat::from_rotation_x(1.25));
    let mut active = HashMap::new();
    assert_eq!(
        attach_to_object_node(&mut active, model, node, None, Some(offset)),
        (Attachment::Made, Some(offset)),
        "a new dependency takes the offset given"
    );
    assert_eq!(
        attach_to_object_node(&mut active, model, node, None, Some(other)),
        (Attachment::Kept, Some(other)),
        "a kept dependency takes the offset given, in place of the one it had"
    );
}

/// `Object::AttachToObjectNode` (0x0054D860): given no offset (0x0054D9D3 and 0x0054D9F4 skip the setters), a new
/// dependency has its constructor's (0x00542DD0: no translation, no turn), the model on its node, whether it is the
/// first or one moved to another node of the target, and whatever offset the dropped one had.
#[test]
fn attach_to_object_node_0x0054d860_a_new_attachment_given_no_offset_sits_on_its_node() {
    let model = 1u32;
    let first = 2u32;
    let second = 3u32;
    let on_the_node = Some((Vec3::ZERO, Quat::IDENTITY));
    let mut active = HashMap::new();
    assert_eq!(
        attach_to_object_node(&mut active, model, first, None, None),
        (Attachment::Made, on_the_node)
    );
    let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
    attach_to_object_node(&mut active, model, first, None, Some(offset));
    assert_eq!(
        attach_to_object_node(&mut active, model, second, Some(first), None),
        (Attachment::Moved, on_the_node),
        "the dependency moved to another node is new: the old one's offset went with it"
    );
}

/// `Object::AttachToObjectNode` (0x0054D860): a kept dependency (0x0054D950) given no offset keeps the one it had:
/// the setters are skipped on null (0x0054D9D3, 0x0054D9F4), so nothing is written to the model's place on its
/// node.
#[test]
fn attach_to_object_node_0x0054d860_a_kept_attachment_given_no_offset_keeps_its_offset() {
    let model = 1u32;
    let node = 2u32;
    let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
    let mut active = HashMap::new();
    attach_to_object_node(&mut active, model, node, None, Some(offset));
    assert_eq!(
        attach_to_object_node(&mut active, model, node, Some(node), None),
        (Attachment::Kept, None),
        "no offset is written: the one it had stays"
    );
}

/// `Object::AttachToObjectNode` (0x0054D860): the emitters' motion frames are reset (`UpdateMotionFrames(1)`,
/// 0x0054DA33..0x0054DA86) after a first attachment and after one moved to another node, and not after a kept one
/// (the flag set at 0x0054D958, tested at 0x0054DA2C), with or without an offset.
#[test]
fn attach_to_object_node_0x0054d860_resets_motion_frames_only_for_a_new_attachment() {
    let model = 1u32;
    let first = 2u32;
    let second = 3u32;
    let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
    let mut active = HashMap::new();
    let mut resets = |node, offset| {
        attach_to_object_node(&mut active, model, node, None, offset)
            .0
            .resets_motion_frames()
    };
    assert!(resets(first, None), "the first attachment");
    assert!(!resets(first, None), "the same node: kept");
    assert!(!resets(first, Some(offset)), "the same node with an offset: kept");
    assert!(resets(second, Some(offset)), "another node: new");
    assert!(!resets(second, None), "kept again");
}

/// `ActionLinkToActor::Unlink` (0x007D1150): a link no longer updated (reset, or past its length) has its model
/// detached from the target's node (slot 0xF8 at 0x007D11D2): its dependency is gone.
#[test]
fn action_link_to_actor_unlink_0x007d1150_detaches_the_model_from_its_node() {
    let model = 1u32;
    let node = 2u32;
    let mut active = HashMap::new();
    attach_to_object_node(&mut active, model, node, None, None);
    assert_eq!(action_link_to_actor_unlink(&mut active, |_| false), vec![(model, None)]);
    assert!(active.is_empty(), "no dependency is left on the node");
}

/// `ActionLinkToActor::Unlink` (0x007D1150): the detached model goes back under the parent it had before the link
/// was made, not the node it hung on, even after the link moved it to another node of the target.
#[test]
fn action_link_to_actor_unlink_0x007d1150_puts_the_model_back_under_its_parent() {
    let model = 1u32;
    let first = 2u32;
    let second = 3u32;
    let parent = 4u32;
    let mut active = HashMap::new();
    attach_to_object_node(&mut active, model, first, Some(parent), None);
    attach_to_object_node(&mut active, model, second, Some(first), None);
    assert_eq!(
        action_link_to_actor_unlink(&mut active, |_| false),
        vec![(model, Some(parent))]
    );
}

/// `ActionLinkToActor::Unlink` (0x007D1150): a model that was never linked has no node to detach from (the test at
/// 0x007D11C4 skips slot 0xF8), so nothing is answered and the links held are left as they are.
#[test]
fn action_link_to_actor_unlink_0x007d1150_leaves_a_model_never_linked() {
    let mut active: HashMap<u32, (Option<u32>, u32)> = HashMap::new();
    assert!(action_link_to_actor_unlink(&mut active, |_| false).is_empty());
    let linked = 1u32;
    let node = 2u32;
    attach_to_object_node(&mut active, linked, node, None, None);
    assert!(action_link_to_actor_unlink(&mut active, |e| e == linked).is_empty());
    assert_eq!(active.get(&linked), Some(&(None, node)));
}

/// `ActionLinkToActor::Unlink` (0x007D1150) is each action's own: Reset (0x007D35F0) of one link detaches only its
/// model, and another actor's link, still updated, stays on its node.
#[test]
fn action_link_to_actor_unlink_0x007d1150_detaches_only_the_link_reset() {
    let (done, live) = (1u32, 2u32);
    let (node, other_node, parent) = (3u32, 4u32, 5u32);
    let mut active = HashMap::new();
    attach_to_object_node(&mut active, done, node, Some(parent), None);
    attach_to_object_node(&mut active, live, other_node, None, None);
    assert_eq!(
        action_link_to_actor_unlink(&mut active, |e| e == live),
        vec![(done, Some(parent))]
    );
    assert_eq!(active.len(), 1);
    assert_eq!(active.get(&live), Some(&(None, other_node)));
}

/// `ActionLinkToActor::Update` (0x007D3CF0) and Unlink (0x007D1150): a link inside its length is updated and stays
/// attached, kept across updates (no motion-frame reset); at its length (0x007D4015) it is no longer updated and
/// Unlink detaches it.
#[test]
fn action_link_to_actor_unlink_0x007d1150_runs_only_once_the_link_is_no_longer_updated() {
    let model = 1u32;
    let node = 2u32;
    let parent = 3u32;
    let (start, stop) = (1.0, 3.0);
    let mut active = HashMap::new();
    let mut detached = Vec::new();
    for t_local in [0.0, 1.0, 1.9, 2.0] {
        let live = crate::conversation::cutscene::actions::link_attached(start, stop, t_local);
        if live {
            let now = active.get(&model).map(|&(_, at)| at).or(Some(parent));
            attach_to_object_node(&mut active, model, node, now, None);
        }
        detached.extend(action_link_to_actor_unlink(&mut active, |_| live));
        assert_eq!(active.contains_key(&model), live, "at {t_local}");
    }
    assert_eq!(
        detached,
        vec![(model, Some(parent))],
        "detached once, at the link's length"
    );
}
