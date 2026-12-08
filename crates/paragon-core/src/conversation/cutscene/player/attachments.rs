use crate::conversation::cutscene::step;
use crate::math::{Quat, Vec3};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::Hash;

/// The node of `target` (its `descendants`) a link hangs its model on (0x007D3CF0): the target itself for `NodeID` -1
/// or an empty `AttachNode` (`attach_node` of the row), the first descendant whose crust hook is the id for a crust
/// link, else the first named as the row's `AttachNode` (`named`, in any case). None where the target has no such node:
/// then `Object::AttachToObjectNode` (0x0054D860) attaches nothing (its test of the node at 0x0054D898).
pub fn link_node<E: Copy>(
    link: &step::Link,
    target: E,
    descendants: impl IntoIterator<Item = E>,
    hook: impl Fn(E) -> Option<i32>,
    named: impl Fn(E, &str) -> bool,
    attach_node: impl FnOnce(i32) -> String,
) -> Option<E> {
    if link.node == -1 {
        return Some(target);
    }
    let mut descendants = descendants.into_iter();
    if link.crust {
        return descendants.find(|e| hook(*e) == Some(link.node));
    }
    let name = attach_node(link.node);
    if name.is_empty() {
        return Some(target);
    }
    descendants.find(|e| named(*e, &name))
}

/// What `Object::AttachToObjectNode` (0x0054D860) does with a model's attach dependency on its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attachment {
    /// The dependency on the same node of the target is kept (0x0054D950).
    Kept,
    /// The dependency on another node of the target is detached and deleted (0x0054D928..0x0054D94C) and a new one
    /// made.
    Moved,
    /// A new dependency is made, there being none (0x0054D973..0x0054D9CB).
    Made,
}

impl Attachment {
    /// Whether the model's emitters have their motion frames reset (`UpdateMotionFrames(1)`, skipped when the
    /// dependency was kept: 0x0054DA2C).
    pub fn resets_motion_frames(self) -> bool {
        self != Self::Kept
    }
}

/// `Object::AttachToObjectNode` (0x0054D860) of the model `entity` on `node`: the links held (each model's parent
/// before it was linked, which Unlink puts back, and the node it hangs on) take the node, and the answer is what became
/// of the model's dependency and the local place to write for it on the node, if any. An offset given is written
/// (`SetOffsetTranslation` 0x00542EA0, `SetOffsetRotation` 0x00542ED0); with none given (0x0054D9D1 and 0x0054D9F2 skip
/// the setters) a new dependency has its constructor's offset (0x00542DD0: no translation, no turn, the model on its
/// node) and a kept one keeps the offset it had, so nothing is written. `parent` is the model's parent now, kept only
/// for a new link.
///
/// Left to the engine's own bookkeeping, which a host's hierarchy has no need of: `CanAcquire` before each setter
/// (0x0054D9DE, 0x0054D9FF), the kept dependency's applied-this-frame flag (0x0054D954), the transforms' dirty marks
/// (0x0054DA20), and the target's note of the attached object (0x0054DA88). The search stops at the first dependency on
/// the target (0x0054D8D7) and leaves those on other targets, where a host's child has one parent and Unlink
/// (0x007D1150) drops each link made.
pub fn attach_to_object_node<E: Copy + Eq + Hash>(
    active: &mut HashMap<E, (Option<E>, E)>,
    entity: E,
    node: E,
    parent: Option<E>,
    offset: Option<(Vec3, Quat)>,
) -> (Attachment, Option<(Vec3, Quat)>) {
    let attachment = match active.entry(entity) {
        Entry::Occupied(entry) if entry.get().1 == node => Attachment::Kept,
        Entry::Occupied(mut entry) => {
            entry.get_mut().1 = node;
            Attachment::Moved
        }
        Entry::Vacant(entry) => {
            entry.insert((parent, node));
            Attachment::Made
        }
    };
    let place = match attachment {
        Attachment::Kept => offset,
        Attachment::Moved | Attachment::Made => Some(offset.unwrap_or((Vec3::ZERO, Quat::IDENTITY))),
    };
    (attachment, place)
}

/// `EC::Cutscene::Actor::ActionLinkToActor::Unlink` (0x007D1150), which Reset (0x007D35F0) and the destructor run: the
/// model of each link held (`active`, as [`attach_to_object_node`] keeps them) whose link is no longer updated
/// (`linked` false) is detached from the target's node it hangs on (slot 0xF8 at 0x007D11D2), its dependency gone: the
/// answer is each such model with the parent it had before the link, which it goes back under (none, none). A link
/// still updated is kept, and a model never linked has nothing to detach (no node, the test at 0x007D11C4).
///
/// The exe finds the node again as Update (0x007D3CF0) found it: the target's default node while the name Update kept
/// (+0x2C, its length at +0x40 tested at 0x007D1194) is empty, else the node of that name (slot 0x10 at 0x007D11BA).
/// That is the node the links held remember, so it is not looked up twice here. Left out, as nothing a link that was
/// attached can meet: a target no longer among the cut's actors (0x007D116A), a target or an actor without its model
/// (0x007D1185, 0x007D1192, 0x007D11C0); Update attached only past the same tests, and the cut's actors keep their
/// objects and models while the cut plays.
pub fn action_link_to_actor_unlink<E: Copy + Eq + Hash>(
    active: &mut HashMap<E, (Option<E>, E)>,
    linked: impl Fn(E) -> bool,
) -> Vec<(E, Option<E>)> {
    let mut unlinked = Vec::new();
    active.retain(|&entity, &mut (parent, _)| {
        if linked(entity) {
            return true;
        }
        unlinked.push((entity, parent));
        false
    });
    unlinked
}
