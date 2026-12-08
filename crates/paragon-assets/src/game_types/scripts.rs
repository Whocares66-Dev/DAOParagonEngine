//! Talk tables, campaigns, compiled scripts (`.ncs`), and `script.ldf` declarations, read in pure Rust over
//! `paragon_formats`.

use crate::{Error, Index, Result, profile};
use paragon_formats::{campaign, gff4, ldf, ncs, tlk};

/// The talk tables of an install in the order the game searches them (core's `install::Strings`, DAOLib
/// #106): the core's, the add-ins' and offers' and the campaign's, with the female tables ahead for a female hero.
/// Built from an [`Index`], which it does not keep.
pub struct Strings {
    tables: Vec<(String, bool, tlk::Table)>,
}

impl std::fmt::Debug for Strings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Strings")
    }
}

/// Which tables a lookup may answer from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableKind {
    /// The first table that holds the id, as the game answers.
    Any,
    /// The first table that is not a `_f` one.
    Plain,
    /// The first `_f` table.
    Female,
}

impl Strings {
    /// Reads the tables for a hero of this gender (the `_f` tables are searched first for a female hero).
    pub fn build(index: &Index, female: bool) -> Result<Self> {
        let _phase = profile::phase("core Strings::build");
        let mut order = index.talk_table_order();
        // SetGender (0x004E5CF0): walk front to back and move each matching entry to index 0.
        for i in 0..order.len() {
            if order[i].1 == female {
                order[..=i].rotate_right(1);
            }
        }
        let mut tables = Vec::with_capacity(order.len());
        for (name, is_female) in order {
            let bytes = match index.read_text_copy(&name) {
                Ok(b) => b,
                Err(err) if err.is_read_error() => return Err(err),
                Err(_) => continue,
            };
            if let Ok(table) = tlk::Table::parse(bytes) {
                tables.push((name, is_female, table));
            }
        }
        Ok(Self { tables })
    }

    /// The tables read, in the order searched: a name in lower case ("core_en-us.tlk") and whether it is a `_f` one.
    pub fn tables(&self) -> Vec<(String, bool)> {
        self.tables
            .iter()
            .map(|(name, female, _)| (name.clone(), *female))
            .collect()
    }

    /// An id's text and its table's place in [`Strings::tables`], from the first table of this kind that holds it.
    pub fn lookup_in(&self, id: u32, kind: TableKind) -> Option<(String, usize)> {
        for (at, (_, female, table)) in self.tables.iter().enumerate() {
            let ok = match kind {
                TableKind::Any => true,
                TableKind::Plain => !*female,
                TableKind::Female => *female,
            };
            if !ok {
                continue;
            }
            if let Some(found) = table.find_string(id) {
                return Some((found, at));
            }
        }
        None
    }

    /// An id's text from the first table that holds it, as the game shows it.
    pub fn lookup(&self, id: u32) -> Option<String> {
        self.lookup_in(id, TableKind::Any).map(|(s, _)| s)
    }
}

/// A module variable's value as a campaign writes it.
#[derive(Clone, Debug, PartialEq)]
pub enum CampaignValue {
    None,
    Int(i32),
    Float(f32),
    Text(String),
}

/// A campaign's info (core's campaign::CampaignOf, a .cif): the module's script, where a new game
/// starts (its area, position and facing direction), and the module's variables (name, the
/// scripts' type: 1 int, 2 float, 3 string, 12 resource; value), and its tree's areas.
#[derive(Clone, Debug)]
pub struct Campaign {
    pub script: String,
    pub entry_area: String,
    pub entry_position: [f32; 3],
    pub entry_orientation: [f32; 3],
    pub variables: Vec<(String, u8, CampaignValue)>,
    /// Each area of the tree: its resref, its tag, and its area list, the tag of the top-level
    /// group it is under (the single player campaign's "pre01al_kings_camp", whose RIM is
    /// al_pre01al_kings_camp).
    pub areas: Vec<CampaignArea>,
    /// The packages its .cif lists (`CampaignCIFPackagesList`, as written): what `IsPackageLoaded` answers from. Most
    /// files list none.
    pub packages: Vec<String>,
}

/// An area of a campaign's tree (`Campaign::areas`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignArea {
    pub resref: String,
    pub tag: String,
    pub list: String,
}

const ENTRY_POSITION: u32 = 17102;
const ENTRY_ORIENTATION: u32 = 17103;

fn three(s: &gff4::Struct<'_>, label: u32) -> [f32; 3] {
    let Some(v) = s.floats(label) else {
        return [0.0; 3];
    };
    [
        v.first().copied().unwrap_or(0.0),
        v.get(1).copied().unwrap_or(0.0),
        v.get(2).copied().unwrap_or(0.0),
    ]
}

impl Campaign {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Campaign::parse");
        let parsed = campaign::Campaign::parse(bytes).map_err(|e| Error(format!("not a campaign file: {e}")))?;
        let (entry_position, entry_orientation) = gff4::File::parse(bytes)
            .ok()
            .and_then(|f| {
                f.root()
                    .map(|r| (three(&r, ENTRY_POSITION), three(&r, ENTRY_ORIENTATION)))
            })
            .unwrap_or_default();
        let variables = parsed
            .variables
            .into_iter()
            .map(|(name, var)| match var {
                campaign::Variable::Int(i) => (name, 1u8, CampaignValue::Int(i)),
                campaign::Variable::Float(f) => (name, 2u8, CampaignValue::Float(f)),
                campaign::Variable::String(s) => (name, 3u8, CampaignValue::Text(s)),
                campaign::Variable::Object(_) => (name, 4u8, CampaignValue::None),
                campaign::Variable::Player(_) => (name, 6u8, CampaignValue::None),
                campaign::Variable::Resource(s) => (name, 12u8, CampaignValue::Text(s)),
            })
            .collect();
        let areas = parsed
            .areas
            .into_iter()
            .map(|a| CampaignArea {
                resref: a.resref,
                tag: a.tag,
                list: a.list,
            })
            .collect();
        Ok(Self {
            script: parsed.script,
            entry_area: parsed.entry_area,
            entry_position,
            entry_orientation,
            variables,
            areas,
            packages: parsed.packages,
        })
    }
}

/// A compiled script's instruction (core's ncs::Instruction), as decoded: its offset in the
/// file (the code starts at 13), opcode, type byte, length, and operands (all others 0), with
/// CONST's string or resource.
#[derive(Clone, Debug, Default)]
pub struct NcsInstruction {
    pub offset: u32,
    pub opcode: u8,
    pub kind: u8,
    pub length: u32,
    pub value: i32,
    pub second: i32,
    pub third: i32,
    pub real: f32,
    pub text: String,
}

/// A compiled script (core's ncs::ScriptOf): its instructions, whether every byte decoded (else
/// where it stopped), and its disassembly.
#[derive(Clone, Debug)]
pub struct Ncs {
    pub code: Vec<NcsInstruction>,
    pub whole: bool,
    pub stopped: u32,
    pub disassembly: String,
}

impl Ncs {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Ncs::parse");
        let parsed = ncs::read(bytes).ok_or_else(|| Error("not a compiled script".into()))?;
        let disassembly = ncs::disassemble(&parsed);
        let code = parsed
            .code
            .into_iter()
            .map(|inst| NcsInstruction {
                offset: inst.offset,
                opcode: inst.opcode as u8,
                kind: inst.op_type,
                length: inst.length,
                value: inst.value,
                second: inst.second,
                third: inst.third,
                real: inst.real,
                text: inst.text,
            })
            .collect();
        Ok(Self {
            code,
            whole: parsed.whole,
            stopped: parsed.stopped,
            disassembly,
        })
    }
}

/// One engine function as script.ldf declares it (core's ldf::Function): its command number,
/// name, return type, and parameters as written ("int nType = 0").
#[derive(Clone, Debug, Default)]
pub struct LdfFunction {
    pub number: i32,
    pub name: String,
    pub returns: String,
    pub parameters: Vec<String>,
}

/// script.ldf's declarations (core's ldf::LdfOf): the engine functions, in the file's order.
pub fn ldf_functions(source: &[u8]) -> Result<Vec<LdfFunction>> {
    let text = String::from_utf8_lossy(source);
    let parsed = ldf::read(&text);
    Ok(parsed
        .functions
        .into_iter()
        .map(|f| LdfFunction {
            number: f.number,
            name: f.name,
            returns: f.returns,
            parameters: f
                .parameters
                .into_iter()
                .map(|p| {
                    if p.default_value.is_empty() {
                        format!("{} {}", p.param_type, p.name)
                    } else {
                        format!("{} {} = {}", p.param_type, p.name, p.default_value)
                    }
                })
                .collect(),
        })
        .collect())
}
