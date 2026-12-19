//! A campaign's info file (`.cif`): the module script its own events go to, the area a new game starts in, the
//! module's script variables, the campaign's tree of areas and the packages it lists. The single player campaign's is
//! `modules\single player\singleplayer.cif`; an add-in's is its module folder's `<uid>.cif`.
//!
//! Sources: the game's files (the install's 49 `.cif`: the campaign's, 40 add-ins' and 8 offers', every one GFF `V4.0`
//! of type `CIF `); DAOLib's reading (`src/dao/core/Campaign.cpp`, `Campaign.h` at daa5266, DAOLib #168); and the exe's
//! readers, which this follows where they differ: `CCModule::LoadCampaignCif` (0x00604E30) and
//! `ScriptVariableTable::ReadFromListField17000` (0x00704F60, DAODecomp `src/Scripting/ScriptVariableTable.cpp`).
//!
//! # The file
//!
//! A GFF4 ([`crate::gff4`]) whose top struct (CMPN) holds:
//!
//! | Label | Type | What |
//! |---|---|---|
//! | 3290 | struct | the tree of areas: a node (3293 its tag, String; 3294 its area's resref, String, empty for a group; 3292 its children, a list of nodes) |
//! | 17000 | list of VARS | the module's script variables: 17001 the name (String), 17002 the kind (U8), 17003 the value (generic) |
//! | 17100 | String | the area list a new game's area is in (CampaignCIFEntryAreaList) |
//! | 17101 | String | the area a new game starts in |
//! | 17104 | String | the module's script |
//! | 17105 | String | the module's client script (CampaignCIFEntryClientScript) |
//! | 17124 | list of String | the packages it lists; most files list none |
//!
//! # The variables
//!
//! `ReadFromListField17000` reads each element's kind as a byte and its value, a generic field, as the kind asks: an
//! int's or a player's value its dword, a float's its float, a string's or a resource's its string, and an object's its
//! dword where the value is a U32 and OBJECT_INVALID (-1) otherwise; it sets nothing for another kind. Over the 49
//! files (3,828 variables: 3,247 ints, 233 strings, 261 objects, 87 resources), every int's value is an S32, every
//! string's and resource's a String, and every object's unset, so an object reads OBJECT_INVALID; no file has a float
//! or a player. A value that is not of the type its kind reads (none in those files) is read here as the kind's zero.

use crate::bytes::ReadError;
use crate::gff4;

const TREE: u32 = 3290;
const CHILDREN: u32 = 3292;
const TAG: u32 = 3293;
const AREA: u32 = 3294;
const VARIABLES: u32 = 17000;
const VARIABLE_NAME: u32 = 17001;
const VARIABLE_KIND: u32 = 17002;
const VARIABLE_VALUE: u32 = 17003;
const ENTRY_AREA_LIST: u32 = 17100;
const ENTRY_AREA: u32 = 17101;
const ENTRY_POSITION: u32 = 17102;
const ENTRY_ORIENTATION: u32 = 17103;
const SCRIPT: u32 = 17104;
const CLIENT_SCRIPT: u32 = 17105;
const PACKAGES: u32 = 17124;

/// The file's type (`"CIF "`, without its trailing space).
const FILE_TYPE: &str = "CIF";

/// The deepest node of the tree read: a deeper one is a loop in the file (DAOLib's `kDeepest`; a struct may refer to
/// itself, [`crate::gff4`]). The install's trees are four deep at most.
const DEEPEST: usize = 32;
/// Total nodes visited in a campaign's area tree, bounding non-cyclic DAG fan-out.
const MAX_VISITED: usize = 65_536;

/// The id of no object, which an object variable holds where its value is no U32.
const OBJECT_INVALID: u32 = u32::MAX;

/// The kinds of a variable (17002), the scripts' types (`ReadFromListField17000`'s switch).
const KIND_INT: u8 = 1;
const KIND_FLOAT: u8 = 2;
const KIND_STRING: u8 = 3;
const KIND_OBJECT: u8 = 4;
const KIND_PLAYER: u8 = 6;
const KIND_RESOURCE: u8 = 12;

/// A campaign's info.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Campaign {
    /// The module's script (17104); empty for an add-in that extends another campaign.
    pub script: String,
    /// The module's client script (17105, CampaignCIFEntryClientScript), which `CCModule::LoadCampaignCif` (0x00604E30)
    /// keeps beside the module's script and runs on the controlled creature once the file is read
    /// (`RunScriptOnControlledCreature`), the campaign's own first and then each extending add-in's; empty where the
    /// file names none.
    pub client_script: String,
    /// The area list the starting area is in (17100, CampaignCIFEntryAreaList): the arrival's area resref in
    /// `CCModule::LoadCampaignCif` (0x00604E30), which reads it apart from `entry_area` (the arrival's area tag); empty
    /// where absent.
    pub entry_area_list: String,
    /// The area a new game starts in (17101); empty for an add-in that extends another campaign.
    pub entry_area: String,
    /// The starting position in `entry_area` (17102, Vector3); none where absent.
    pub entry_position: Option<[f32; 3]>,
    /// The starting facing vector in `entry_area` (17103, Vector3); none where absent.
    pub entry_orientation: Option<[f32; 3]>,
    /// The module's script variables (17000), in the file's order.
    pub variables: Vec<(String, Variable)>,
    /// Every area of the tree, in the order of a walk of it (a node, then its children in order).
    pub areas: Vec<Area>,
    /// The packages it lists (17124), as written.
    pub packages: Vec<String>,
}

/// A script variable as `ScriptVariableTable::ReadFromListField17000` (0x00704F60) sets it, by its kind.
#[derive(Clone, Debug, PartialEq)]
pub enum Variable {
    /// Kind 1: the value's dword.
    Int(i32),
    /// Kind 2: the value's float.
    Float(f32),
    /// Kind 3: the value's string.
    String(String),
    /// Kind 4: the value's dword where its type is U32, else OBJECT_INVALID (`ty == 4 ? ReadDword() : -1`).
    Object(u32),
    /// Kind 6: the value's dword, a player's handle.
    Player(u32),
    /// Kind 12: the value's string, a resource's name.
    Resource(String),
}

/// An area of the tree: its resref, its node's tag, and the tag of the tree's top-level group it is under, its area
/// list (the single player campaign's `"pre01al_kings_camp"`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub resref: String,
    pub tag: String,
    pub list: String,
}

impl Campaign {
    /// The campaign of a `.cif` file's bytes. An error for bytes that are no GFF4, for one of another type than
    /// `CIF`, and for one with no top struct.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        let file = gff4::File::parse(bytes)?;
        if file.file_type() != FILE_TYPE {
            return Err(ReadError {
                at: 12,
                what: "not a campaign's info: its type is not CIF",
            });
        }
        let root = file.root().ok_or(ReadError {
            at: 20,
            what: "a campaign's info with no struct template",
        })?;
        let mut areas = Vec::new();
        if let Some(tree) = root.child(TREE) {
            let mut ancestors = vec![tree.offset()];
            let mut visited = 0;
            for top in tree.structs_iter(CHILDREN) {
                let list = text(&top, TAG);
                walk(&top, &list, 1, &mut ancestors, &mut visited, &mut areas);
            }
        }
        Ok(Self {
            script: text(&root, SCRIPT),
            client_script: text(&root, CLIENT_SCRIPT),
            entry_area_list: text(&root, ENTRY_AREA_LIST),
            entry_area: text(&root, ENTRY_AREA),
            entry_position: root.vector3(ENTRY_POSITION),
            entry_orientation: root.vector3(ENTRY_ORIENTATION),
            variables: variables(&root),
            areas,
            packages: root.strings(PACKAGES),
        })
    }
}

fn text(s: &gff4::Struct<'_>, label: u32) -> String {
    s.string(label).unwrap_or_default()
}

/// A node of the tree and those under it, each that names an area added to `out` under `list`; `depth` the node's.
fn walk(
    node: &gff4::Struct<'_>,
    list: &str,
    depth: usize,
    ancestors: &mut Vec<usize>,
    visited: &mut usize,
    out: &mut Vec<Area>,
) {
    let at = node.offset();
    if *visited >= MAX_VISITED || ancestors.contains(&at) {
        return;
    }
    *visited += 1;
    let resref = text(node, AREA);
    if !resref.is_empty() {
        out.push(Area {
            resref,
            tag: text(node, TAG),
            list: list.to_owned(),
        });
    }
    if depth < DEEPEST {
        ancestors.push(at);
        for child in node.structs_iter(CHILDREN) {
            if *visited >= MAX_VISITED {
                break;
            }
            walk(&child, list, depth + 1, ancestors, visited, out);
        }
        ancestors.pop();
    }
}

/// The variables of the top struct's list as `ReadFromListField17000` reads them: each element's name (17001, "" where
/// it has none), its kind (17002, its slot's first byte whatever the field's type, `ReadByte`; 0 where it has none) and
/// its value (17003) as the kind asks. An element of a kind the exe sets nothing for is left out.
fn variables(root: &gff4::Struct<'_>) -> Vec<(String, Variable)> {
    root.structs(VARIABLES)
        .iter()
        .filter_map(|v| {
            let kind = v.read_byte(VARIABLE_KIND).unwrap_or(0);
            let dword = || {
                v.i32(VARIABLE_VALUE)
                    .map(|i| i as u32)
                    .or_else(|| v.u32(VARIABLE_VALUE))
                    .unwrap_or(0)
            };
            let string = || text(v, VARIABLE_VALUE);
            let value = match kind {
                KIND_INT => Variable::Int(dword() as i32),
                KIND_FLOAT => Variable::Float(v.f32(VARIABLE_VALUE).unwrap_or(0.0)),
                KIND_STRING => Variable::String(string()),
                KIND_OBJECT => Variable::Object(v.u32(VARIABLE_VALUE).unwrap_or(OBJECT_INVALID)),
                KIND_PLAYER => Variable::Player(dword()),
                KIND_RESOURCE => Variable::Resource(string()),
                _ => return None,
            };
            Some((text(v, VARIABLE_NAME), value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::test_file::{At, Gff4, S32, STRING, U8, U32};
    use crate::gff4::{GENERIC, REFERENCE, STRUCT};

    /// A list of structs held in place: (the template, these flags).
    const STRUCTS: u16 = gff4::LIST | STRUCT;
    /// A generic value's type and flags where the writer left it unset: every byte 0xFF.
    const UNSET: u32 = u32::MAX;

    /// A node of the test tree: its tag, its area's resref ([`gff4::NULL`] where empty, a group's), and no children
    /// until a list is laid for them.
    fn node(b: &mut Gff4, at: At, tag: &str, area: &str) {
        b.string(at, TAG, tag);
        if area.is_empty() {
            b.u32(at, AREA, gff4::NULL);
        } else {
            b.string(at, AREA, area);
        }
        b.u32(at, CHILDREN, gff4::NULL);
    }

    /// A variable of the test file: its name, its kind, and its value's type word and value word.
    fn variable(b: &mut Gff4, at: At, name: &str, kind: u8, value: (u32, u32)) {
        b.string(at, VARIABLE_NAME, name);
        b.u8(at, VARIABLE_KIND, kind);
        b.generic_value(at, VARIABLE_VALUE, value.0, value.1);
    }

    /// A campaign file: a script, an entry area, a package, a tree of two lists (one with a group under it), and
    /// variables of every kind the exe sets and one it does not, laid out as the install's: the top's variables and
    /// each node's children in place, each value a generic by reference, a group's resref and a leaf's children
    /// [`gff4::NULL`] (`singleplayer.cif`'s; a 0 there is the data's first offset, the top struct). The tree is by
    /// reference where the install's is in place: the builder lays no struct in a struct.
    fn campaign() -> Vec<u8> {
        let mut b = Gff4::new(*b"CIF ", *b"V0.1");
        let top_t = b.template(
            *b"CMPN",
            &[
                (TREE, 1, STRUCT | REFERENCE),
                (VARIABLES, 2, STRUCTS),
                (ENTRY_AREA, STRING, 0),
                (SCRIPT, STRING, 0),
                (PACKAGES, STRING, gff4::LIST),
            ],
        );
        let node_t = b.template(*b"RIMN", &[(TAG, STRING, 0), (AREA, STRING, 0), (CHILDREN, 1, STRUCTS)]);
        let var_t = b.template(
            *b"VARS",
            &[
                (VARIABLE_NAME, STRING, 0),
                (VARIABLE_VALUE, GENERIC, REFERENCE),
                (VARIABLE_KIND, U8, 0),
            ],
        );
        assert_eq!((top_t, node_t, var_t), (0, 1, 2));
        let top = b.add(top_t);
        b.string(top, SCRIPT, "sp_module");
        b.string(top, ENTRY_AREA, "default_start_area");
        let package = b.text("pkg_a");
        b.words(top, PACKAGES, &[package]);

        let root = b.add(node_t);
        node(&mut b, root, "single player", "");
        let lists = b.inline_list(root, CHILDREN, node_t, 2);
        let (camp, night) = (lists[0], lists[1]);
        node(&mut b, camp, "pre01al_kings_camp", "");
        let group = b.inline_list(camp, CHILDREN, node_t, 1)[0];
        node(&mut b, group, "group", "");
        let area = b.inline_list(group, CHILDREN, node_t, 1)[0];
        node(&mut b, area, "pre100ar_kings_camp", "pre100ar_kings_camp");
        node(&mut b, night, "pre04al_kings_camp_night", "pre110ar_night_camp");
        b.u32(top, TREE, root.offset);

        let vars = b.inline_list(top, VARIABLES, var_t, 7);
        let seven = b.data_word(7);
        variable(&mut b, vars[0], "LOG_ACTIVE", KIND_INT, (u32::from(S32), seven));
        let words = b.text("words");
        variable(
            &mut b,
            vars[1],
            "PARTY_TRIGGER_PLOT",
            KIND_STRING,
            (u32::from(STRING), words),
        );
        variable(
            &mut b,
            vars[2],
            "RUNSCRIPT_VAR",
            KIND_STRING,
            (u32::from(STRING), gff4::NULL),
        );
        variable(&mut b, vars[3], "PARTY_STORE_SLOT_1", KIND_OBJECT, (UNSET, UNSET));
        let id = b.data_word(0x42);
        variable(&mut b, vars[4], "HELD", KIND_OBJECT, (u32::from(U32), id));
        let dialog = b.text("gen00fl_banter");
        variable(
            &mut b,
            vars[5],
            "PARTY_BANTER_DIALOG_FILE",
            KIND_RESOURCE,
            (u32::from(STRING), dialog),
        );
        variable(&mut b, vars[6], "A_LOCATION", 5, (UNSET, UNSET));
        b.bytes()
    }

    /// A campaign's script, entry area and packages shall be read as written.
    #[test]
    fn load_campaign_cif_0x00604e30_reads_the_script_entry_area_and_packages() {
        let c = Campaign::parse(&campaign()).expect("a campaign");
        assert_eq!(
            (c.script.as_str(), c.entry_area.as_str(), c.packages),
            ("sp_module", "default_start_area", vec!["pkg_a".to_owned()])
        );
    }

    /// `CCModule::LoadCampaignCif` (0x00604E30) shall read the entry area list (17100) and the entry area (17101) as two
    /// fields, each as written, and the client script (17105) beside the module's script (17104); a file with neither
    /// 17100 nor 17105 shall give both empty (`ReadWStringById`'s defaults).
    #[test]
    fn load_campaign_cif_0x00604e30_reads_the_entry_area_list_and_the_client_script() {
        let mut b = Gff4::new(*b"CIF ", *b"V0.1");
        let top_t = b.template(
            *b"CMPN",
            &[
                (ENTRY_AREA_LIST, STRING, 0),
                (ENTRY_AREA, STRING, 0),
                (SCRIPT, STRING, 0),
                (CLIENT_SCRIPT, STRING, 0),
            ],
        );
        let top = b.add(top_t);
        b.string(top, ENTRY_AREA_LIST, "mod01al_harbour");
        b.string(top, ENTRY_AREA, "mod100ar_docks");
        b.string(top, SCRIPT, "mod_module");
        b.string(top, CLIENT_SCRIPT, "mod_client");
        let c = Campaign::parse(&b.bytes()).expect("a campaign");
        assert_eq!(
            (c.entry_area_list.as_str(), c.entry_area.as_str()),
            ("mod01al_harbour", "mod100ar_docks")
        );
        assert_eq!(
            (c.script.as_str(), c.client_script.as_str()),
            ("mod_module", "mod_client")
        );

        let plain = Campaign::parse(&campaign()).expect("a campaign");
        assert_eq!(plain.entry_area, "default_start_area");
        assert_eq!((plain.entry_area_list.as_str(), plain.client_script.as_str()), ("", ""));
    }

    /// Every area of the tree shall be given with its node's tag and the tag of the top-level group it is under,
    /// however deep under it; a group that names no area gives none.
    #[test]
    fn every_area_of_the_tree_is_given_under_its_top_level_group() {
        let c = Campaign::parse(&campaign()).expect("a campaign");
        let areas: Vec<(&str, &str, &str)> = c
            .areas
            .iter()
            .map(|a| (a.resref.as_str(), a.tag.as_str(), a.list.as_str()))
            .collect();
        assert_eq!(
            areas,
            [
                ("pre100ar_kings_camp", "pre100ar_kings_camp", "pre01al_kings_camp"),
                (
                    "pre110ar_night_camp",
                    "pre04al_kings_camp_night",
                    "pre04al_kings_camp_night"
                ),
            ]
        );
    }

    /// `ScriptVariableTable::ReadFromListField17000` (0x00704F60) shall read each variable's value as its kind asks,
    /// in the file's order: an int's dword, a string's string ("" for a null one), a resource's string, an object's
    /// dword where the value is a U32 and OBJECT_INVALID where it is unset (`ty == 4 ? ReadDword() : -1`, :1396); and
    /// set nothing for a kind the switch has no case for (5, a location).
    #[test]
    fn read_from_list_field_17000_0x00704f60_reads_each_value_as_its_kind_asks() {
        let c = Campaign::parse(&campaign()).expect("a campaign");
        assert_eq!(
            c.variables,
            [
                ("LOG_ACTIVE".to_owned(), Variable::Int(7)),
                ("PARTY_TRIGGER_PLOT".to_owned(), Variable::String("words".into())),
                ("RUNSCRIPT_VAR".to_owned(), Variable::String(String::new())),
                ("PARTY_STORE_SLOT_1".to_owned(), Variable::Object(u32::MAX)),
                ("HELD".to_owned(), Variable::Object(0x42)),
                (
                    "PARTY_BANTER_DIALOG_FILE".to_owned(),
                    Variable::Resource("gen00fl_banter".into())
                ),
            ]
        );
    }

    /// A GFF4 of another type than CIF shall not be read as a campaign.
    #[test]
    fn a_file_of_another_type_is_no_campaign() {
        let mut b = Gff4::new(*b"PLTS", *b"V0.1");
        let top = b.template(*b"TOP ", &[(SCRIPT, STRING, 0)]);
        b.add(top);
        assert!(Campaign::parse(&b.bytes()).is_err());
    }

    /// A self-referencing area node listing `[self, self]` terminates cleanly instead of blowing up exponentially.
    #[test]
    fn self_referencing_area_node_terminates_cleanly() {
        use crate::gff4::test_file::STRUCT_REFS;

        let mut b = Gff4::new(*b"CIF ", *b"V0.1");
        let top_t = b.template(*b"CMPN", &[(TREE, 1, STRUCT | REFERENCE)]);
        let node_t = b.template(
            *b"RIMN",
            &[(TAG, STRING, 0), (AREA, STRING, 0), (CHILDREN, 1, STRUCT_REFS)],
        );
        let top = b.add(top_t);
        let root = b.add(node_t);
        node(&mut b, root, "root", "");
        let looper = b.add(node_t);
        node(&mut b, looper, "camp", "camp_area");
        b.structs(looper, CHILDREN, &[looper, looper]);
        b.structs(root, CHILDREN, &[root, looper]);
        b.u32(top, TREE, root.offset);

        let c = Campaign::parse(&b.bytes()).expect("cyclic campaign terminates cleanly");
        assert_eq!(
            c.areas,
            [Area {
                resref: "camp_area".to_owned(),
                tag: "camp".to_owned(),
                list: "camp".to_owned(),
            }]
        );
    }
}
