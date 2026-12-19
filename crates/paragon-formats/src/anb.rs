//! Blend trees (`.anb`): a creature's animation tree, GFF4, whose named nodes the engine plays an animation by, each
//! its clip's file; and a room's animation tree, XML, the nodes a level's placed models play.
//!
//! Sources: the game's files (DAOLib's reading of all 1,112 creature trees the game takes, 2026-10-17, and of the 21
//! room trees of hrt000d, lak100c/d/n, lak300d and lak400d, 2026-10-24); DAOLib's reading (`src/dao/core/Anb.cpp`,
//! `Anb.h` at daa5266), which this follows and which is its oracle; and the exe's loop test as DAOLib cites it
//! (`AnimBase::IsAnimationLooping` 0x00A5E940 to `ModelAnimationTree::IsLooping` 0x00813CA0, which answers
//! `~flags & 1` of the node found, 0x00813CD2 to 0x00813CDE).
//!
//! # A creature's tree
//!
//! GFF4 ([`crate::gff4`]) of type `"ANBT"`. Its top struct holds the tree's name (4022) and a list of nodes
//! (AnimationTree, 4021), each:
//!
//! | Label | What |
//! |---|---|
//! | 4024 | its name: an animation's AnimName (`"pause"`, `"attk_v1"`) |
//! | 4025 | its clip's file, whole, its creature's prefix in it (`"mh_m.p.ani"`); empty for a node that only holds others |
//! | 4026 | a weight, an F32: 1 or 0 in the game's; 1 where absent |
//! | 4027 | flags, a U32: bit 0 set, the clip plays once (an attack, an idle twitch); clear, it loops |
//! | 4028, 4029 | its children: the first's index and the count, a node's children one after another |
//! | 4030 | its parent's index, an S32: -1 for the root (every tree's last node); -1 where absent |
//!
//! apr_base names a creature's trees, and an animation's row of the animation tables names its node by AnimName; which
//! of a creature's trees is looked in first, and the replacement rows, are the engine's rules and are not here. The
//! female tree's name is ([`female_tree`]).
//!
//! # A room's tree
//!
//! `<room>.anb` in a level's archive: XML an editor writes, a `ModelAnimationTree` named for its room holding an
//! `AnimationTree` whose `RootAnimationNode` holds the nodes with a clip, each an `AnimationNode` with a Name (what a
//! placed model's EnvModelDefaultAnimation names), an Animation (the `.ani`), a Speed and NoLoop (`"False"` in all the
//! game's). It is read a tag at a time as DAOLib reads it (the crate's tag reader): the last `ModelAnimationTree` tag
//! begins the tree, and each `AnimationNode` after it that names an Animation is a node; one without (the root) is
//! left out.

use crate::bytes::ReadError;
use crate::gff4;
use crate::tags;

const NODES: u32 = 4021;
const TREE_NAME: u32 = 4022;
const NAME: u32 = 4024;
const FILE: u32 = 4025;
const WEIGHT: u32 = 4026;
const FLAGS: u32 = 4027;
const FIRST_CHILD: u32 = 4028;
const CHILDREN: u32 = 4029;
const PARENT: u32 = 4030;

/// The flag of a node whose clip plays once; clear, it loops.
pub const PLAYS_ONCE: u32 = 1;

/// Looping is encoded by the absence of the play-once bit in field 4027.
pub fn flags_loop(flags: u32) -> bool {
    flags & PLAYS_ONCE == 0
}

/// A node of a creature's tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// An animation's AnimName: `"pause"`.
    pub name: String,
    /// Its clip: `"mh_m.p.ani"`; empty for a node holding others.
    pub file: String,
    /// 1 where absent.
    pub weight: f32,
    /// Bit 0 ([`PLAYS_ONCE`]): the clip plays once.
    pub flags: u32,
    pub first_child: u32,
    pub children: u32,
    /// -1 for the root, and where absent.
    pub parent: i32,
}

impl Node {
    /// Whether its clip loops, as `ModelAnimationTree::IsLooping` (0x00813CA0) answers it: [`PLAYS_ONCE`] is clear.
    pub fn loops(&self) -> bool {
        flags_loop(self.flags)
    }
}

/// A creature's animation tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    pub name: String,
    /// In the file's order.
    pub nodes: Vec<Node>,
}

/// The first of some nodes whose name is `wanted` but for ASCII letters' case.
fn first_named<'n, N>(nodes: &'n [N], wanted: &str, name: impl Fn(&N) -> &str) -> Option<&'n N> {
    nodes.iter().find(|n| name(n).eq_ignore_ascii_case(wanted))
}

impl Tree {
    /// The first node of a name, in any case.
    pub fn find(&self, node: &str) -> Option<&Node> {
        first_named(&self.nodes, node, |n| n.name.as_str())
    }
}

/// Reads a creature's animation tree. Refuses bytes that are no GFF4 or not of type `"ANBT"`.
pub fn read(bytes: &[u8]) -> Result<Tree, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let root = file.root().filter(|_| file.file_type() == "ANBT").ok_or(ReadError {
        at: 0,
        what: "an animation tree: a GFF4 of type ANBT",
    })?;
    Ok(Tree {
        name: root.string(TREE_NAME).unwrap_or_default(),
        nodes: root
            .structs(NODES)
            .iter()
            .map(|n| Node {
                name: n.string(NAME).unwrap_or_default(),
                file: n.string(FILE).unwrap_or_default(),
                weight: n.f32(WEIGHT).unwrap_or(1.0),
                flags: n.u32(FLAGS).unwrap_or(0),
                first_child: n.u32(FIRST_CHILD).unwrap_or(0),
                children: n.u32(CHILDREN).unwrap_or(0),
                parent: n.i32(PARENT).unwrap_or(-1),
            })
            .collect(),
    })
}

/// A node of a room's tree.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomNode {
    /// What a placed model's default animation names: `"fhec_windmillwhl_0.wind"`.
    pub name: String,
    /// Its clip: `"fhec_windmillwhl_0.wind.ani"`.
    pub file: String,
    /// Speed, read as a number from the start of its text; 1 where absent or no number.
    pub speed: f32,
    /// NoLoop is `"true"` in any case.
    pub no_loop: bool,
}

/// A room's animation tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoomTree {
    /// The ModelAnimationTree's Name: the room's.
    pub name: String,
    /// The nodes with a clip, in the file's order.
    pub nodes: Vec<RoomNode>,
}

impl RoomTree {
    /// The first node of a name, in any case.
    pub fn find(&self, node: &str) -> Option<&RoomNode> {
        first_named(&self.nodes, node, |n| n.name.as_str())
    }
}

/// Reads a room's animation tree from its file's text. Refuses a text with no `ModelAnimationTree` tag. A text that is
/// not UTF-8 is read with its bad bytes replaced.
pub fn read_room(bytes: &[u8]) -> Result<RoomTree, ReadError> {
    let text = String::from_utf8_lossy(bytes);
    let mut tree: Option<RoomTree> = None;
    for tag in tags::tags(&text) {
        match tags::element_of(tag) {
            "ModelAnimationTree" => {
                tree = Some(RoomTree {
                    name: tags::attribute(tag, "Name").unwrap_or_default(),
                    nodes: Vec::new(),
                });
            }
            "AnimationNode" => {
                let (Some(tree), Some(file)) = (tree.as_mut(), tags::attribute(tag, "Animation")) else {
                    continue;
                };
                let speed = tags::attribute(tag, "Speed").unwrap_or_else(|| "1".to_owned());
                tree.nodes.push(RoomNode {
                    name: tags::attribute(tag, "Name").unwrap_or_default(),
                    file,
                    speed: tags::from_chars(&speed).map_or(1.0, |(v, _)| v),
                    no_loop: tags::attribute(tag, "NoLoop").is_some_and(|l| l.eq_ignore_ascii_case("true")),
                });
            }
            _ => {}
        }
    }
    tree.ok_or(ReadError {
        at: 0,
        what: "a room's animation tree: a ModelAnimationTree tag",
    })
}

/// The tree a female creature takes in place of `tree` where the install has it (`AnimBase::LoadAppearanceTree`
/// 0x006A1470): the name up to its first dot, then `_fem.anb` (`movement.anb` becoming `movement_fem.anb`). A name
/// without a dot has none, and the creature keeps the name.
pub fn female_tree(tree: &str) -> Option<String> {
    tree.split_once('.').map(|(stem, _)| format!("{stem}_fem.anb"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::test_file::{F32, Gff4, S32, STRING, STRUCT_REFS, U32};

    /// A tree of three nodes: a root holding two, "pause" looping and "Attk_V1" once, the latter of weight 0.
    fn tree_file() -> Vec<u8> {
        let mut g = Gff4::new(*b"ANBT", *b"V0.1");
        let top = g.template(*b"anbt", &[(TREE_NAME, STRING, 0), (NODES, 1, STRUCT_REFS)]);
        let node = g.template(
            *b"node",
            &[
                (NAME, STRING, 0),
                (FILE, STRING, 0),
                (WEIGHT, F32, 0),
                (FLAGS, U32, 0),
                (FIRST_CHILD, U32, 0),
                (CHILDREN, U32, 0),
                (PARENT, S32, 0),
            ],
        );
        let root = g.add(top);
        g.string(root, TREE_NAME, "humanoid");
        let mut made = Vec::new();
        for (name, file, weight, flags, parent) in [
            ("pause", "mh_m.p.ani", 1.0, 0, 2),
            ("Attk_V1", "mh_m.attk.ani", 0.0, 1, 2),
            ("root", "", 1.0, 0, u32::MAX),
        ] {
            let n = g.add(node);
            g.string(n, NAME, name);
            g.string(n, FILE, file);
            g.floats(n, WEIGHT, &[weight]);
            g.u32(n, FLAGS, flags);
            g.u32(n, PARENT, parent);
            made.push(n);
        }
        g.u32(made[2], CHILDREN, 2);
        g.structs(root, NODES, &made);
        g.bytes()
    }

    /// A creature's tree shall give its nodes in order with their names, clips, weights, flags, children and parents;
    /// a node shall be found by its name in any case, the first of a name; its clip loops unless bit 0 is set.
    #[test]
    fn a_creature_tree_reads_and_finds_its_nodes() {
        let tree = read(&tree_file()).unwrap();
        assert_eq!(tree.name, "humanoid");
        assert_eq!(tree.nodes.len(), 3);
        let attack = tree.find("attk_v1").unwrap();
        assert_eq!(
            (attack.file.as_str(), attack.weight, attack.parent),
            ("mh_m.attk.ani", 0.0, 2)
        );
        assert!(!attack.loops() && tree.find("PAUSE").unwrap().loops());
        let root = &tree.nodes[2];
        assert_eq!((root.file.as_str(), root.children, root.parent), ("", 2, -1));
        assert!(tree.find("missing").is_none());
    }

    /// A file of another type, or cut short, shall be refused.
    #[test]
    fn other_files_are_refused() {
        let file = tree_file();
        assert!(read(&file[..24]).is_err());
        let mut other = file;
        other[12..16].copy_from_slice(b"ANI ");
        assert!(read(&other).is_err());
    }

    const WINDMILL: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<!-- Exported by EditorLvl --><ModelAnimationTree Name="lak100c_1_3_0">
	<AnimationTree Name="VectorBlend" Type="Vector3">
		<AnimationNode Name="RootAnimationNode" WeightType="Dynamic" StartWeight="1.0" EndWeight="1.0" Speed="1.0">
			<AnimationNode Name="fhec_windmillwhl_0.wind" Speed="0.5" NoLoop="TRUE" Animation="fhec_windmillwhl_0.wind.ani"/>
			<AnimationNode Name="second" Animation="b.ani" Speed="fast"/>
		</AnimationNode>
	</AnimationTree>
</ModelAnimationTree>"#;

    /// A room's tree shall be named for its room and hold the nodes that name an Animation, in order, each with its
    /// speed (1 where it is no number) and NoLoop in any case; a node shall be found by its name in any case.
    #[test]
    fn a_room_tree_reads_its_nodes_with_clips() {
        let tree = read_room(WINDMILL.as_bytes()).unwrap();
        assert_eq!(tree.name, "lak100c_1_3_0");
        assert_eq!(
            tree.nodes,
            vec![
                RoomNode {
                    name: "fhec_windmillwhl_0.wind".into(),
                    file: "fhec_windmillwhl_0.wind.ani".into(),
                    speed: 0.5,
                    no_loop: true,
                },
                RoomNode {
                    name: "second".into(),
                    file: "b.ani".into(),
                    speed: 1.0,
                    no_loop: false,
                },
            ]
        );
        assert_eq!(tree.find("SECOND").map(|n| n.file.as_str()), Some("b.ani"));
    }

    /// A text with no ModelAnimationTree shall be refused, and an AnimationNode before it is no node.
    #[test]
    fn a_text_without_a_tree_is_refused() {
        assert!(read_room(b"<AnimationNode Name='a' Animation='a.ani'/>").is_err());
        let tree = read_room(b"<AnimationNode Name='a' Animation='a.ani'/><ModelAnimationTree Name='r'/>").unwrap();
        assert!(tree.nodes.is_empty());
    }

    /// 0x006A1470 cuts the name at its first dot (`find(L'.', 0)`) and tries no female tree for a name without one.
    #[test]
    fn a_female_tree_cuts_the_name_at_its_first_dot_and_a_name_without_one_has_none() {
        assert_eq!(female_tree("movement.anb").as_deref(), Some("movement_fem.anb"));
        assert_eq!(female_tree("a.b.anb").as_deref(), Some("a_fem.anb"));
        assert_eq!(female_tree("plain"), None);
    }
}
