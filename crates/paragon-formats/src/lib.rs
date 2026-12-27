//! The game's file formats, read in Rust with no dependencies: Paragon's own readers, which take over from DAOLib's
//! C++ core and the native shim family by family (the user's decision, 2026-12-04: Paragon stands on its own).
//!
//! A reader here takes bytes and gives plain values: no file is opened, no install is needed, so each is tested alone
//! on bytes made in the test. Until a family is switched over, DAOLib's reader of it (through paragon-assets) is the
//! oracle: paragon-data's tests read the same files of the player's install both ways and compare every value. An item
//! is named by its path, and nothing is re-exported here.
//!
//! - [`bytes`]: little-endian reads over a byte slice, each bounds-checked, with the error every reader returns.
//! - [`crt`]: MSVC 2005 CRT integer parsers (`wcstol`, `wcstoul`) shared by the text and XML readers.
//! - [`hash`]: 64-bit FNV-1a hashing for cache keys and arrangement stamps.
//! - [`erf`]: the resource archive (`.erf`, and `.rim`, the same file): its header, its directory, an entry's bytes.
//! - [`resources`]: which copy of a resource the game takes: the resource manager's sources, their order and its walk.
//! - [`fev`]: an FMOD Designer event project (`.fev`): categories, groups, events with their layers, parameters and
//!   envelopes, sound definitions, reverb presets.
//! - [`fsb`]: an FMOD sample bank's headers (`.fsb`): each sample's name, length, rate, codec and place, and IMA ADPCM
//!   decoded.
//! - [`gff4`]: GFF version 4, the container of the tables, talk tables, conversations, cutscenes, models, layouts and
//!   saves: structs by template, fields by numeric label.
//! - [`gff3`]: GFF version 3.2, the container of the toolset's templates: structs whose fields carry their own labels.
//! - [`plot`]: a plot (`.plo`): its GUID, script, stored state and flags with their journal texts and map assists.
//! - [`conversation`]: a conversation (`.dlg`): its lines with their speakers, checks, actions, cuts and children, its
//!   starts, its end action and its voice bank.
//! - [`template`]: the toolset's templates (`.utc`, `.uti`, `.utp`, `.utm`, `.utt`, all GFF3): typed views of the
//!   fields the exe reads, each none where the template lacks it, and every other field by its label.
//! - [`gda`]: a data table (`.gda`): its columns by hash, its rows, a cell read as the exe reads it or by its type.
//! - [`m2da`]: the merged tables as the game's table store builds them from the `.gda` files, and its tables by id and
//!   by name.
//! - [`tlk`]: a talk table (`.tlk`): its slots and the exe's hashed search for a string id.
//! - [`talk_tables`]: the game's list of talk tables: a name's tables loaded, the gender's reorder, an id's text.
//! - [`save`]: a saved game (`.das`) read whole into plain records, and its metadata (`.das.met`).
//! - [`xml`]: an XML document as the exe's TinyXML reads one: elements, attributes and texts.
//! - [`addins`]: the settings' `AddIns.xml`, each item as the add-in manager reads it.
//! - [`mesh`]: a model's mesh (`.msh`): its chunks with their vertex declarations, a vertex element's values decoded,
//!   the indices.
//! - [`model`]: a model's hierarchy (`.mmh`): its nodes with their transforms, bones, meshes, weapon trails and cloths.
//! - [`mao`]: a material object (`.mao`, XML): its definition, textures and parameters, as the engine files them.
//! - [`clip`]: an animation clip (`.ani`): its channels and their keys, the rotations decoded; and its events (`.evt`).
//! - [`gad`]: a clip's root motion (`.gad`): its travel's and turn's keys.
//! - [`anb`]: a blend tree (`.anb`): a creature's (GFF4), its named nodes and their clips; a room's (XML).
//! - [`level`]: a level's layout (`.arl`), its rooms' definitions (`.rml`) and its rooms' lights (`_ll.mmh`,
//!   `_lc.mmh`).
//! - [`walk_grid`]: the walk grid, a level's (in its `.arl`) and a placeable's patches (`.pwk`): cells, heights,
//!   sounds, light subsets, the coarse levels and the static collision as written.
//! - [`xds`]: an Xbox 360 texture (`.xds`), the console interface's atlases, untiled into a plain picture.
//! - [`wind`]: a level's wind (`.wnd`): what the trees and the cloth are blown with.
//! - [`area`]: an area (`.are`): its own fields and variables, and every object placed in it with its kind's fields.
//! - [`cutscene`]: a cutscene (`.cut`), and one a conversation's line holds: its clock, end script, area, stage and
//!   actors, each with its actions on the cutscene's clock and the curves that move them, as the exe's constructors
//!   keep them.
//! - [`stage`]: a stage (`.stg`): the places a cutscene's actors are put at and the cameras it cuts to.
//! - [`campaign`]: a campaign's info (`.cif`): its module script, entry area, script variables, tree of areas and
//!   packages.

pub mod addins;
pub mod anb;
pub mod area;
pub mod bytes;
pub mod campaign;
pub mod character;
pub mod clip;
pub mod collision;
pub mod conversation;
pub mod crt;
pub mod ctab;
pub mod cutscene;
pub mod dds;
pub mod effect;
pub mod erf;
pub mod face_fx;
pub mod fev;
pub mod frame_effect;
pub mod fsb;
pub mod gad;
pub mod gda;
pub mod gff3;
pub mod gff4;
pub mod gff4_writer;
pub mod hash;
pub mod head_preset;
pub mod ldf;
pub mod level;
pub mod m2da;
pub mod mao;
pub mod material_definition;
pub mod material_state;
pub mod mesh;
pub mod model;
pub mod morph;
pub mod ncs;
pub mod plot;
pub mod profile;
pub mod resources;
pub mod save;
pub mod speedtree;
pub mod stage;
pub mod submission_program;
mod tags;
pub mod talk_tables;
pub mod template;
pub mod tlk;
pub mod walk_grid;
pub mod wind;
pub mod xds;
pub mod xml;

/// A name with its ASCII letters lowered (`ECString::ToLowerAscii` 0x004C3970), borrowed where it has no capital: the
/// one fold the resource keys are made with.
pub fn ascii_lowercase(name: &str) -> std::borrow::Cow<'_, str> {
    if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        std::borrow::Cow::Owned(name.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(name)
    }
}
