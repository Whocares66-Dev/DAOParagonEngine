//! Script functions of the game's state (dev/plan.md, workstream 3): the hero and the party, the
//! plot flags, a creature's properties and death, the data tables, the game mode, and logging.
//! Taken in the census's order (the scripts calling each, most first) as the spawn path reaches
//! them.

use std::sync::Arc;

use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::Value;

/// The game's data tables, as `GetM2DA*` read them: a cell of a table by its m2da_base number
/// (with a table file's name for one of a group), its column and its row's id.
pub trait Data {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32>;
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32>;
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String>;
}

/// Functions whose systems Paragon does not have yet (sound, ...), by number and argument
/// count: they take their arguments and do nothing, and return nothing.
const NOTHING_YET: &[(u16, u8)] = &[
    (479, 3), // PlaySoundSet
    (748, 4), // SetQuickslot: the interface
    (773, 3), // SetNumTactics: the tactics are not played yet
    (769, 2), // SetFollowPartyLeader: no followers yet
    (702, 1), // SetCreaturesGlobalMaxTimeBeforeDecay: bodies do not decay yet
];

/// script.ldf's `GM_EXPLORE`: the mode while nothing else is.
const GM_EXPLORE: i32 = 0;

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
            502 | 624 => m.push(Value::Object(self.world.hero())),
            150 => {
                let o = m.pop_object()?;
                m.push(Value::Int(self.world.get(o).map_or(0, |o| o.appearance)));
            }
            275 => {
                // The object's name: its tag until names are read from the talk table.
                let o = m.pop_object()?;
                m.push(Value::String(Arc::from(
                    self.world.get(o).map(|o| o.tag.clone()).unwrap_or_default(),
                )));
            }
            500 => {
                let o = m.pop_object()?;
                m.push(Value::Int((o == self.world.hero()).into()));
            }
            129 => {
                // A follower is a party member other than the hero; the party is the hero alone
                // until followers are recruited.
                m.pop_object()?;
                m.push(Value::Int(0));
            }
            399 => {
                // FOLLOWER_STATE_INVALID for all but a recruited follower.
                m.pop_object()?;
                m.push(Value::Int(0));
            }
            83 => {
                m.pop_object()?;
                m.push(Value::Object(self.world.party()));
            }
            504 => {
                m.pop_object()?;
                m.push(Value::Array(0x43, vec![Value::Object(self.world.hero())]));
            }
            // GetPartyPoolList: the party and the followers who could join it; the hero alone.
            395 => m.push(Value::Array(0x43, vec![Value::Object(self.world.hero())])),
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
            529 => m.push(Value::Int(GM_EXPLORE)),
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
            742 | 665 => {
                // A plot's resref and its journal entry's name: the plot as named, the toolset's
                // GUIDs not being resolved here yet.
                let plot = m.pop_string()?;
                m.push(Value::String(plot));
            }
            743 => {
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                m.push(Value::String(Arc::from(format!("{plot}:{flag}"))));
            }
            660 => {
                m.pop_object()?;
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                m.pop_int()?; // nCallScript: the plot's script is not run yet
                let set = self.world.plot_flag(&plot, flag);
                m.push(Value::Int(set.into()));
            }
            661 => {
                m.pop_object()?;
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let value = m.pop_int()?;
                m.pop_int()?;
                self.world.set_plot_flag(&plot, flag, value != 0);
            }
            738 => {
                let o = m.pop_object()?;
                let property = m.pop_int()?;
                let kind = m.pop_int()?;
                let v = self
                    .world
                    .get(o)
                    .and_then(|o| o.properties.get(&(property, kind)))
                    .copied()
                    .unwrap_or(0.0);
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
                if let Some(o) = self.world.get_mut(o) {
                    o.properties.insert((property, kind), value);
                }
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
        9 | 13 | 138 | 667 => 4, // GetM2DAString, Float, Int
        _ => return None,
    })
}
