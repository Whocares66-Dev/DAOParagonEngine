//! `GFxMovieRoot::SetVariable` (0x0095A3B0) and the variables it keeps for a clip that is not there yet, with no player
//! behind it.
//!
//! The exe: `SetVariable(path, value, setType)` (0 normal, 1 pending, 2 permanent) tries the set (0x0093DA90, which
//! logs an error for an unresolved path only when `setType` is 0, 0x0095A4AA) and answers whether it took. When it
//! failed and `setType` is not 0, or when `setType` is 2, `FUN_00958090` keeps the value (0x0095A4AE, 0x0095A4B3). The
//! kept variables are a hash from a clip's path to a list of nodes {name, value, permanent} (+0xA14); when a clip is
//! made at that path (`FUN_00958480`, called from the clip's creation, 0x00958BE3 and the others) each node is set on
//! it, the nodes not permanent are dropped, and the permanent ones stay for the next clip made there.
//!
//! The path normalisation is `FUN_00958090`'s: the full path is split at the first ':' or else the last '.'
//! (`FUN_00933870`) into the clip's path and the variable's name; a "_root" prefix becomes "_level0"; a path not
//! starting "_level" gets "_level0." in front.
//!
//! Containers: the path hash's order is never seen (it is looked up by a path, never walked), a `HashMap`. A path's
//! node list is applied in its order, which a setter on the clip could see: new nodes are linked right after the list's
//! head (0x0095839F), so the order is the first node, then the newest to the oldest, and the list keeps it (a `Vec`, a
//! new node inserted at 1). A name is compared as the exe's interned string pointers are: exactly, case included
//! (0x00958363).

use std::collections::HashMap;

/// `setType` of `SetVariable`: how long the movie keeps a value for a clip that is not there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetType {
    /// 0: set now; a failure is logged (0x0095A4AA's flag is `setType == 0`) and not kept.
    Normal,
    /// 1: set now; kept, for the clip's creation, if it did not take.
    Pending,
    /// 2: set now, and kept for every clip made at the path (0x0095A4B3).
    Permanent,
}

impl SetType {
    /// The value the exe's callers pass.
    pub fn from_code(code: i32) -> Self {
        match code {
            0 => Self::Normal,
            // `setType == 2` makes a node permanent (0x00958090: 0x0095837F, 0x009583CE, 0x00958406; 0x0095A3B0:
            // 0x0095A4B3).
            2 => Self::Permanent,
            _ => Self::Pending,
        }
    }
}

/// `FUN_00933870`: the clip's path and the variable's name of a full path. The first ':' splits it, else the last '.';
/// the text before it (less a trailing '/', 0x0093392A) is the path and the text after it the name. A path with neither
/// but a '/' is a path with no name; with none of the three there is no split (false, both empty).
pub fn split_path(full: &str) -> Option<(String, String)> {
    let at = full.find(':').or_else(|| full.rfind('.'));
    match at {
        Some(at) => {
            let mut end = at;
            if end > 0 && full.as_bytes()[end - 1] == b'/' {
                end -= 1;
            }
            Some((full[..end].to_owned(), full[at + 1..].to_owned()))
        }
        None if full.contains('/') => Some((full.to_owned(), String::new())),
        None => None,
    }
}

/// `FUN_00958090`'s key: the path and name a variable is kept under, or none when nothing is kept (0x009580EE: no split
/// and so an empty name).
pub fn sticky_key(full: &str) -> Option<(String, String)> {
    let Some((mut path, name)) = split_path(full) else {
        // 0x009580E4 not taken: the name is empty, nothing is stored.
        return None;
    };
    // 0x0095812D, 0x009581AD: a path of 5 bytes or more starting "_root" is "_level0" and the rest after those 5 bytes.
    // The five bytes of "_root" (0x00958090: `MOV EAX, 0x5` at 0x00958125, `PUSH 0x5` at 0x009581C3).
    if path.len() >= 5 && path.as_bytes().starts_with(b"_root") {
        path = format!("_level0{}", &path[5..]);
    }
    // 0x009582AD: no "_level" at the front (a path under 5 bytes is not tested, 0x0095812D) puts "_level0." there.
    if !path.as_bytes().starts_with(b"_level") {
        path = format!("_level0.{path}");
    }
    Some((path, name))
}

#[derive(Clone, Debug, PartialEq)]
struct Node<V> {
    name: String,
    value: V,
    permanent: bool,
}

/// The variables kept for clips not yet made (`GFxMovieRoot` +0xA14).
#[derive(Clone, Debug)]
pub struct Sticky<V> {
    by_path: HashMap<String, Vec<Node<V>>>,
}

impl<V> Default for Sticky<V> {
    fn default() -> Self {
        Self {
            by_path: HashMap::new(),
        }
    }
}

impl<V> Sticky<V> {
    /// `FUN_00958090(path, value, setType)` (0x00958433, the node store; 0x0095A4B5, called by `SetVariable` after a
    /// failed set or a permanent one): keeps the value under its clip's path. A name already kept there takes the new
    /// value (0x00958363, `FUN_00983480`) and is permanent from then on if this is a permanent set (0x009583CC: a flag
    /// already set stays); else a new node (permanent when `setType` is 2) goes in right after the list's head
    /// (0x0095839F), or alone for a new path.
    pub fn keep(&mut self, full: &str, value: V, set_type: SetType) {
        let Some((path, name)) = sticky_key(full) else {
            return;
        };
        let permanent = set_type == SetType::Permanent;
        let list = self.by_path.entry(path).or_default();
        if let Some(node) = list.iter_mut().find(|n| n.name == name) {
            node.value = value;
            if !node.permanent {
                node.permanent = permanent;
            }
            return;
        }
        let node = Node { name, value, permanent };
        if list.is_empty() {
            list.push(node);
        } else {
            list.insert(1, node);
        }
    }

    /// `FUN_00958480(path)`, a clip made at `path` (a normalised path: "_level0.mc"): the variables kept for it in
    /// their order, for the caller to set on it. A node not permanent is dropped as it is taken (0x00958480's free);
    /// the permanent ones stay in their order, and a path left with none is forgotten (`FUN_00953720`).
    pub fn resolve(&mut self, path: &str) -> Vec<(String, V)>
    where
        V: Clone,
    {
        let Some(list) = self.by_path.get_mut(path) else {
            return Vec::new();
        };
        let taken = list.iter().map(|n| (n.name.clone(), n.value.clone())).collect();
        list.retain(|n| n.permanent);
        if list.is_empty() {
            self.by_path.remove(path);
        }
        taken
    }

    /// Whether no variables are currently kept.
    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }

    /// The paths that have variables kept (their order is not seen: the hash is only looked up).
    pub fn paths(&self) -> Vec<String> {
        self.by_path.keys().cloned().collect()
    }
}

/// What `SetVariable` (0x0095A3B0) does after the set was tried: whether the value is kept (0x0095A4AA, 0x0095A4AE,
/// 0x0095A4B3).
pub fn keeps(took: bool, set_type: SetType) -> bool {
    if took {
        set_type == SetType::Permanent
    } else {
        set_type != SetType::Normal
    }
}

/// Whether a set of `path` needs a clip to resolve: a path with a ':', a '/' or a '.' does (`FUN_00930D20`,
/// 0x0093DA90's branch); the rest is a plain variable set that cannot fail.
pub fn needs_clip(path: &str) -> bool {
    path.contains([':', '/', '.'])
}

/// What `SetVariable` (0x0095A3B0) answers and logs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetResult {
    /// Whether the set took: the answer (the success byte, 0x0095A4AA).
    pub took: bool,
    /// The error logged for a normal set that did not take (0x0093DA90's text).
    pub log: Option<String>,
    /// Whether the value was kept for a clip made later.
    pub kept: bool,
}

/// `SetVariable(path, value, setType)` (0x0095A3B0): `resolves` says whether the clip a path names is there, `set` sets
/// the value (0x0093DA90). A path needing a clip that does not resolve does not take; a plain name always does
/// (`needs_clip`). The path is never null here: a Rust string cannot be (the exe's 0x0095A3CC test logs "NULL pathToVar
/// passed to SetVariable/SetDouble()"), and the movie being there (0x0095A3BA) is the caller's, which has no movie to
/// call it on without one.
pub fn set_variable<V: Clone>(
    store: &mut Sticky<V>,
    path: &str,
    value: V,
    set_type: SetType,
    resolves: impl FnOnce(&str) -> bool,
    set: impl FnOnce(&str, &V),
) -> SetResult {
    let took = match split_path(path) {
        Some((target, _)) if needs_clip(path) => resolves(&target),
        _ => true,
    };
    let mut log = None;
    if took {
        set(path, &value);
    } else if set_type == SetType::Normal {
        log = Some(format!("Error: SetVariable failed: can't resolve the path \"{path}\""));
    }
    let kept = keeps(took, set_type);
    if kept {
        store.keep(path, value, set_type);
    }
    SetResult { took, log, kept }
}
