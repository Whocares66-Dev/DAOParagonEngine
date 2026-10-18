//! Script functions of the game's state (dev/plan.md, workstream 3): the hero and the party, the
//! plot flags, a creature's properties and death, the data tables, the game mode, and logging.
//! Taken in the census's order (the scripts calling each, most first) as the spawn path reaches
//! them.

use std::sync::Arc;

use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{OBJECT_INVALID, Value};

/// The game's data tables, as `GetM2DA*` read them: a cell of a table by its m2da_base number
/// (with a table file's name for one of a group), its column and its row's id.
pub trait Data {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32>;
    /// A plot by its GUID or its resref (core's plot::PlotOf over its plt_<resref>.plo); none
    /// where the host has no plots or no such plot.
    fn plot(&self, _plot: &str) -> Option<std::sync::Arc<crate::plots::PlotData>> {
        None
    }
    /// A placeable's state controller row for a state (placeable_types' StateController table, by
    /// the placeable's appearance): Action0, Success0, Success0a, Action1, Success1, Success1a,
    /// BlockVis.
    fn placeable_state(&self, _appearance: i32, _state: i32) -> Option<[i32; 7]> {
        None
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32>;
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String>;
    /// A string of the talk table by its id (`GetStringByStringId`); none where there is no
    /// talk table or no such string.
    fn string(&self, _id: i32) -> Option<String> {
        None
    }
    /// How many rows a table has (`GetM2DARows`).
    fn m2da_rows(&self, _table: i32, _file: &str) -> Option<i32> {
        None
    }
    /// The ID of a table's row by its index from 0 (`GetM2DARowIdFromRowIndex`).
    fn m2da_row_id(&self, _table: i32, _index: i32, _file: &str) -> Option<i32> {
        None
    }
    /// An int cell by its column's hashed name (`GetHashedM2DAInt`; the hash as the scripts'
    /// constants give it, e.g. ai_main_h_2's HASH_USECHANCE for "UseChance").
    fn m2da_int_hashed(&self, _table: i32, _column_hash: i32, _row: i32) -> Option<i32> {
        None
    }
    /// How many columns a table has, its ID column too (`GetM2DAColumns`).
    fn m2da_columns(&self, _table: i32) -> Option<i32> {
        None
    }
    /// A string of the talk table in a gender's variant (`GetTlkTableString`'s `GENDER_*`); none
    /// where the talk table has no such variant, the string then being `string`'s.
    fn string_of_gender(&self, _id: i32, _gender: i32) -> Option<String> {
        None
    }
    /// An item template (`<resref>.uti`) as an item is made from it (items.rs); none where there
    /// is no such template.
    fn item_template(&self, _resref: &str) -> Option<crate::items::ItemTemplate> {
        None
    }
    /// A creature template's items (`<resref>.utc`'s Equip_ItemList and ItemList, items.rs); none
    /// where there is no such template.
    fn creature_items(&self, _resref: &str) -> Option<crate::items::TemplateItems> {
        None
    }
    /// A creature's or placeable's template (`<resref>.utc`, `<resref>.utp`, its extension given)
    /// as `CreateObject` reads it, as an area's spawn reads a placed one; none where there is no
    /// such template.
    fn object_template(&self, _resref: &str) -> Option<ObjectTemplate> {
        None
    }
}

/// What an object takes of its template when it is made (`CreateObject`; an area's spawn reads
/// the same fields of a placed one): its tag, its EventScript, its VarTable, its state (GroupId,
/// TeamId, Rank, Plot, Immortal, ... as creature.rs keys them), its abilities (TalentList,
/// SpellList, SkillList), its perception range (ranges.gda's PrimaryRange at its PerceptionClass),
/// its appearance (apr_base's row, a creature's) and its conversation.
#[derive(Clone, Debug, Default)]
pub struct ObjectTemplate {
    pub tag: String,
    pub script: String,
    pub locals: crate::world::Locals,
    pub state: Vec<(&'static str, i32)>,
    pub abilities: Vec<i32>,
    pub perception_range: Option<f32>,
    pub appearance: i32,
    /// Its DialogResRef; empty for none.
    pub dialog: String,
}

/// Functions whose systems Paragon does not have yet (sound, ...), by number and argument
/// count: they take their arguments and do nothing, and return nothing.
const NOTHING_YET: &[(u16, u8)] = &[
    (479, 3), // PlaySoundSet
    (702, 1), // SetCreaturesGlobalMaxTimeBeforeDecay: bodies do not decay yet
];

impl Functions<'_> {
    /// A game-state function by its number (one `arity` lists).
    pub(crate) fn game_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
            for _ in 0..args {
                m.pop()?;
            }
            return Ok(());
        }
        match command {
            502 => m.push(Value::Object(self.world.hero())),
            // GetPartyLeader (0x0066AC20, DAOLib dev/script_commands/Party.md): the party's leader
            // attribute, which SetPartyLeader sets; else the creature the player controls (party.rs).
            624 => m.push(Value::Object(crate::party::leader(self.world))),
            150 => {
                let o = m.pop_object()?;
                m.push(Value::Int(self.world.get(o).map_or(0, |o| o.appearance)));
            }
            275 => {
                // The object's name: as `SetName` gave it, else its tag until names are read
                // from the talk table.
                let o = m.pop_object()?;
                m.push(Value::String(Arc::from(
                    self.world
                        .get(o)
                        .map(|o| o.strings.get("name").unwrap_or(&o.tag).clone())
                        .unwrap_or_default(),
                )));
            }
            500 => {
                let o = m.pop_object()?;
                m.push(Value::Int((o == self.world.hero()).into()));
            }
            129 => {
                // A member of the player's party, the hero too (core_h's IsPartyMember is this):
                // party.rs.
                let o = m.pop_object()?;
                m.push(Value::Int(crate::party::in_party(self.world, o).into()));
            }
            399 => {
                // As SetFollowerState set it; FOLLOWER_STATE_INVALID until then, but for the hero,
                // FOLLOWER_STATE_ACTIVE (1): inferred, not read in the exe. sys_rewards_h's RewardXP
                // gives XP only to a creature whose state is not INVALID ("is party member"), and
                // the hero, who is in the party from the start, gets its XP in the game.
                let o = m.pop_object()?;
                let state = self.world.get(o).and_then(|o| o.state.get("follower_state")).copied();
                let hero = o == self.world.hero() && o != OBJECT_INVALID;
                m.push(Value::Int(state.unwrap_or(if hero { 1 } else { 0 })));
            }
            83 => {
                m.pop_object()?;
                m.push(Value::Object(self.world.party()));
            }
            504 => {
                // The player's party (party.rs), whichever creature is asked about.
                m.pop_object()?;
                let party = crate::party::members(self.world)
                    .into_iter()
                    .map(Value::Object)
                    .collect();
                m.push(Value::Array(0x43, party));
            }
            // GetPartyPoolList: the party and every follower in its pool (party.rs).
            395 => {
                let pool = crate::party::pool(self.world).into_iter().map(Value::Object).collect();
                m.push(Value::Array(0x43, pool));
            }
            149 => {
                let v = m.pop()?;
                let s = match v {
                    Value::Int(i) => i.to_string(),
                    Value::Float(f) => format!("{f:.9}"),
                    Value::String(s) | Value::Resource(s) => s.to_string(),
                    Value::Object(o) => format!("{o:x}"),
                    other => format!("{other:?}"),
                };
                m.push(Value::String(Arc::from(s)));
            }
            143 => {
                let channel = m.pop_int()?;
                let entry = m.pop_string()?;
                m.pop_object()?;
                self.log.push(format!("[{channel}] {entry}"));
            }
            81 => {
                // DEBUG_PrintToScreen: to the log.
                let text = m.pop_string()?;
                m.pop_int()?;
                m.pop_float()?;
                self.log.push(format!("screen: {text}"));
            }
            674 => {
                let s = m.pop_string()?;
                self.log.push(format!("warning: {s}"));
            }
            104 => {
                let s = m.pop_string()?;
                m.push(Value::Int(s.is_empty().into()));
            }
            175 => {
                // SendGameEventRunDatabase: the game's telemetry, nothing to play.
                for _ in 0..8 {
                    m.pop()?;
                }
            }
            708 => match m.pop()? {
                Value::Array(_, elements) => m.push(Value::Int(elements.len() as i32)),
                v => return Err(format!("an array wanted, {v:?} found")),
            },
            // GetGameMode: as SetGameMode (interface.rs) last set it, GM_EXPLORE at first.
            529 => m.push(Value::Int(self.world.interface.game_mode)),
            // GetGameDifficulty: GAME_DIFFICULTY_NORMAL (1) until the options are kept.
            15 => m.push(Value::Int(1)),
            719 => {
                let o = m.pop_object()?;
                m.push(Value::Float(self.world.get(o).map_or(0.0, |o| o.gore)));
            }
            720 => {
                let o = m.pop_object()?;
                let g = m.pop_float()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.gore = g;
                }
            }
            // GetLowResTimer: the game's clock in milliseconds.
            176 => m.push(Value::Int((self.world.now * 1000.0) as i32)),
            237 => {
                let o = m.pop_object()?;
                m.push(Value::Int(self.world.get(o).is_some_and(|o| o.dead).into()));
            }
            742 => {
                // GetPlotResRef: the plot's resref; "" for a plot not known (wrappers_h then
                // names it by what it was given).
                let plot = m.pop_string()?;
                let resref = self.plot(&plot).map(|p| p.resref.clone()).unwrap_or_default();
                m.push(Value::String(Arc::from(resref)));
            }
            665 => {
                // GetPlotEntryName: the plot's name, its id in the talk table; -1 for none.
                let plot = m.pop_string()?;
                let name = self.plot(&plot).map_or(-1, |p| p.name as i32);
                m.push(Value::Int(name));
            }
            743 => {
                // GetPlotFlagName: the flag's constant as the plot names it; "" for none.
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let name = self
                    .plot(&plot)
                    .and_then(|p| p.flag(flag).map(|f| f.name.clone()))
                    .unwrap_or_default();
                m.push(Value::String(Arc::from(name)));
            }
            660 => {
                // GetPartyPlotFlag(oParty, strPlot, nFlag, nCallScript): there is one party.
                let owner = m.pop_object()?;
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let call_script = m.pop_int()? != 0;
                let set = self.plot_flag(&plot, flag, owner, call_script);
                m.push(Value::Int(set.into()));
            }
            661 => {
                let owner = m.pop_object()?;
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let value = m.pop_int()? != 0;
                let call_script = m.pop_int()? != 0;
                self.set_plot_flag(&plot, flag, value, owner, call_script);
            }
            738 => {
                let o = m.pop_object()?;
                let property = m.pop_int()?;
                let kind = m.pop_int()?;
                // As the engine answers it, the total worked out (properties.rs).
                let v = self.property(o, property, kind).unwrap_or(0.0);
                m.push(Value::Float(v));
            }
            739 => {
                // A property's type by properties.gda's Type (table 98): PROPERTY_TYPE_*.
                m.pop_object()?;
                let property = m.pop_int()?;
                let kind = self.data.and_then(|d| d.m2da_string(98, "Type", property, ""));
                m.push(Value::Int(match kind.as_deref() {
                    Some("ATTRIBUTE") => 1,
                    Some("SIMPLE") => 2,
                    Some("DEPLETABLE") => 3,
                    Some("DERIVED") => 4,
                    _ => 0,
                }));
            }
            740 => {
                let o = m.pop_object()?;
                let property = m.pop_int()?;
                let value = m.pop_float()?;
                let kind = m.pop_int()?;
                self.set_property(o, property, kind, value);
            }
            9 | 13 | 138 | 667 => {
                let table = m.pop_int()?;
                let column = m.pop_string()?;
                let row = m.pop_int()?;
                let file = m.pop_string()?;
                let data = self.data.ok_or("GetM2DA with no data tables")?;
                m.push(match command {
                    667 => Value::Int(data.m2da_int(table, &column, row, &file).unwrap_or(0)),
                    138 => Value::Float(data.m2da_float(table, &column, row, &file).unwrap_or(0.0)),
                    13 => Value::Resource(Arc::from(
                        data.m2da_string(table, &column, row, &file).unwrap_or_default(),
                    )),
                    _ => Value::String(Arc::from(
                        data.m2da_string(table, &column, row, &file).unwrap_or_default(),
                    )),
                });
            }
            // GetM2DAColumns: 0 where the table is not there.
            12 => {
                let table = m.pop_int()?;
                let columns = self.data.and_then(|d| d.m2da_columns(table));
                m.push(Value::Int(columns.unwrap_or(0)));
            }
            // GetTlkTableString: the gender's variant, else the string; empty where there is none.
            14 => {
                let id = m.pop_int()?;
                let gender = m.pop_int()?;
                let s = self
                    .data
                    .and_then(|d| d.string_of_gender(id, gender).or_else(|| d.string(id)));
                m.push(Value::String(Arc::from(s.unwrap_or_default())));
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the game-state functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
        return Some(args);
    }
    Some(match command {
        502 | 624 | 529 | 176 | 15 | 395 => 0,
        719 => 1, // GetCreatureGoreLevel
        720 => 2, // SetCreatureGoreLevel                                   // GetHero, GetPartyLeader, GetGameMode
        500 | 129 | 399 | 83 | 504 | 149 | 674 | 104 | 708 | 237 | 150 | 275 => 1,
        742 | 665 => 1,          // GetPlotResRef, GetPlotEntryName
        743 => 2,                // GetPlotFlagName
        143 => 3,                // LogTrace
        81 => 3,                 // DEBUG_PrintToScreen
        738 => 3,                // GetCreatureProperty
        739 => 2,                // GetCreaturePropertyType
        740 => 4,                // SetCreatureProperty
        660 => 4,                // GetPartyPlotFlag
        661 => 5,                // SetPartyPlotFlag
        175 => 8,                // SendGameEventRunDatabase
        12 => 1,                 // GetM2DAColumns
        14 => 2,                 // GetTlkTableString
        9 | 13 | 138 | 667 => 4, // GetM2DAString, Float, Int
        _ => return None,
    })
}
