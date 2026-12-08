//! The properties every creature is made with: one per row of properties.gda (ids below 1000) and of HeroicStats
//! (ids 1000 up), read once when the engine starts, and the party-wide set of HeroicPartyStats (ids 2000 up), read once
//! the hero is set up.
//!
//! What happens, in order: each row makes a property of its Type's kind with its Min, Max, EngineLink and, for
//! properties.gda, its two regeneration columns (`CreatureProperty::Create` 0x00796230, `SetLimitsFromRow` 0x0079C390,
//! `CreatureProperties::LoadDefinitions` 0x007964F0, `LoadHeroicDefinitions` 0x007966D0). A creature's own properties
//! are the prototypes as a template load leaves them (`CloneDefaultProperties` 0x00796170, then `ResetToDefaults`
//! 0x00795C10 and `ClearAllModified` 0x00795DA0 from `CCCreatureStats::LoadFromTemplate` 0x0071F520, which every
//! template load runs, `CCCreature::LoadTemplate` 0x006A27B0); its heroic ones as `Create` makes them, never cleared. A
//! creature copies them when its properties are first written ([`super::set`]); until then it reads them here, as
//! `CreatureProperties::GetProperty` (0x00642E20) answers the shared default element.
//!
//! Without the tables (a world built by a test, or a host with no data), every id is held: health and mana or stamina
//! as depletables from 1 and 0, every other own and heroic id an unbounded attribute, every party-wide id an unbounded
//! simple one ([`Definitions::without_tables`]).

use std::collections::HashMap;

use super::property::{Kind, Property, Regeneration};
use super::set::{CreatureProperties, List};
use crate::world::game::Data;

/// properties.gda's number among the m2da tables.
pub(super) const TABLE: i32 = 98;
/// HeroicStats, the creature's own statistics (ids 1000 and up), and HeroicPartyStats, the party-wide ones (ids 2000
/// and up) (`LoadHeroicDefinitions` 0x007966D0, 0x00796817 to 0x00796844).
pub(super) const TABLE_HEROIC: i32 = 269;
pub(super) const TABLE_HEROIC_PARTY: i32 = 270;

/// A row of a definitions table, as a property is made from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Row {
    pub kind: Kind,
    pub min: f32,
    pub max: f32,
    /// Which of the engine's formulas adds to its total (0 none).
    pub link: i32,
    /// A depletable's regeneration properties, out of combat and in it (0 none).
    pub regen: i32,
    pub regen_combat: i32,
}

impl Row {
    fn property(&self) -> Property {
        let regeneration = Regeneration {
            out_of_combat: self.regen,
            in_combat: self.regen_combat,
        };
        Property::created(self.kind, self.min, self.max, self.link, regeneration)
    }
}

/// Definitions rows by property id, as a test or the table read gives them.
pub(crate) type Rows = HashMap<i32, Row>;

/// The prototypes of a creature's own and heroic properties, by index in their list.
#[derive(Clone, Debug)]
pub(crate) struct Definitions {
    own: Vec<Option<Property>>,
    heroic: Vec<Option<Property>>,
    /// Precomputed own property ids present in `own`, in ascending index order.
    own_ids: Vec<i32>,
    /// Precomputed own depletable property ids present in `own`, in ascending index order.
    depletable_own_ids: Vec<i32>,
    /// Whether these are the install's tables, not [`Definitions::without_tables`].
    tables_read: bool,
}

fn own_index_lists(own: &[Option<Property>]) -> (Vec<i32>, Vec<i32>) {
    let mut own_ids = Vec::with_capacity(own.len());
    let mut depletable_own_ids = Vec::new();
    for (id, prop) in own.iter().enumerate() {
        if let Some(prop) = prop {
            let id = id as i32;
            own_ids.push(id);
            if prop.kind() == Kind::Depletable {
                depletable_own_ids.push(id);
            }
        }
    }
    (own_ids, depletable_own_ids)
}

impl Default for Definitions {
    fn default() -> Self {
        Self::without_tables()
    }
}

/// How many ids each list holds where no table was read: every id of the list's range.
const IDS_A_LIST: usize = 1000;

impl Definitions {
    /// The definitions of a world with no tables: every id held (see the module's head).
    pub(crate) fn without_tables() -> Self {
        // Taken as unmodified, so a save writes only what changed.
        let unbounded = |kind| {
            let mut p = Property::created(kind, f32::MIN, f32::MAX, 0, Regeneration::default());
            p.clear_modified();
            p
        };
        let own = (0..IDS_A_LIST as i32)
            .map(|id| match id {
                crate::game::combat::HEALTH => {
                    Property::created(Kind::Depletable, 1.0, f32::MAX, 0, Regeneration::default())
                }
                crate::game::combat::MANA_STAMINA => unbounded(Kind::Depletable),
                _ => unbounded(Kind::Attribute),
            })
            .map(Some)
            .collect();
        let own = as_template_leaves_them(own);
        let (own_ids, depletable_own_ids) = own_index_lists(&own);
        Self {
            own,
            heroic: vec![Some(unbounded(Kind::Attribute)); IDS_A_LIST],
            own_ids,
            depletable_own_ids,
            tables_read: false,
        }
    }

    /// The definitions of the rows given: ids below 1000 the own properties, 1000 to 1999 the heroic ones, each list
    /// with a gap where an id has no row.
    pub(crate) fn from_rows(rows: &Rows) -> Self {
        let own = as_template_leaves_them(list_of(rows, List::Own));
        let (own_ids, depletable_own_ids) = own_index_lists(&own);
        Self {
            own,
            heroic: list_of(rows, List::Heroic),
            own_ids,
            depletable_own_ids,
            tables_read: true,
        }
    }

    /// No prototypes: a set that holds its own list from the start.
    pub(super) fn none() -> Self {
        Self {
            own: Vec::new(),
            heroic: Vec::new(),
            own_ids: Vec::new(),
            depletable_own_ids: Vec::new(),
            tables_read: false,
        }
    }

    pub(crate) fn tables_read(&self) -> bool {
        self.tables_read
    }

    /// The prototypes of a list (the party-wide set is the world's, [`party_list`]).
    pub(super) fn list(&self, list: List) -> &[Option<Property>] {
        match list {
            List::Own => &self.own,
            List::Heroic => &self.heroic,
            List::Party => &[],
        }
    }

    /// The ids of the own properties, in order.
    pub(crate) fn own_ids_slice(&self) -> &[i32] {
        &self.own_ids
    }

    /// The ids of the own depletable properties, in order.
    pub(super) fn depletable_own_ids(&self) -> &[i32] {
        &self.depletable_own_ids
    }
}

/// The definitions of a world with no tables, made once and shared.
pub(crate) fn without_tables() -> std::sync::Arc<Definitions> {
    static WITHOUT_TABLES: std::sync::OnceLock<std::sync::Arc<Definitions>> = std::sync::OnceLock::new();
    WITHOUT_TABLES
        .get_or_init(|| std::sync::Arc::new(Definitions::without_tables()))
        .clone()
}

/// The party-wide set made from the rows of ids 2000 and up (`Create` into `s_partyProperties`, 0x007968CC), with a gap
/// where an id has no row.
pub(crate) fn party_list(rows: &Rows) -> Vec<Option<Property>> {
    list_of(rows, List::Party)
}

/// The party-wide set of a world with no tables: every id held, an unbounded simple property.
pub(crate) fn party_list_without_tables() -> Vec<Option<Property>> {
    let mut unbounded = Property::created(Kind::Simple, f32::MIN, f32::MAX, 0, Regeneration::default());
    unbounded.clear_modified();
    vec![Some(unbounded); IDS_A_LIST]
}

/// The rows of one list's range, each at its index.
fn list_of(rows: &Rows, list: List) -> Vec<Option<Property>> {
    let first = list.first_id();
    let count = rows
        .keys()
        .filter(|&&id| list.holds_id(id))
        .map(|&id| (id - first) as usize + 1)
        .max()
        .unwrap_or(0);
    (0..count)
        .map(|index| rows.get(&(first + index as i32)).map(Row::property))
        .collect()
}

/// The own prototypes as a template load leaves them: reset to their defaults in index order, then cleared.
fn as_template_leaves_them(created: Vec<Option<Property>>) -> Vec<Option<Property>> {
    let mut set = CreatureProperties::over(created);
    set.reset_to_defaults();
    set.clear_all_modified();
    set.into_own()
}

/// The property `CreatureProperty::Create` (0x00796230) makes of a definitions table's row and `SetLimitsFromRow`
/// (0x0079C390) limits: its `Type` string giving the class (any other string, an empty cell too, a simple one), its
/// `EngineLink`, its Min and Max, and where `regenerates`, its NonCombatEffect and CombatEffect (both 0 leaves the
/// constructor's 0, 0x0079CA4E).
pub(super) fn made_row(data: &dyn Data, table: i32, id: i32, regenerates: bool) -> Row {
    let kind = match data.m2da_string(table, "Type", id, "").as_deref() {
        Some(s) if s.eq_ignore_ascii_case("DEPLETABLE") => Kind::Depletable,
        Some(s) if s.eq_ignore_ascii_case("ATTRIBUTE") => Kind::Attribute,
        Some(s) if s.eq_ignore_ascii_case("DERIVED") => Kind::Derived,
        _ => Kind::Simple,
    };
    let int = |column| data.m2da_int(table, column, id, "").unwrap_or(0);
    Row {
        kind,
        min: data.m2da_float(table, "Min", id, "").unwrap_or(f32::MIN),
        max: data.m2da_float(table, "Max", id, "").unwrap_or(f32::MAX),
        link: int("EngineLink"),
        regen: if regenerates { int("NonCombatEffect") } else { 0 },
        regen_combat: if regenerates { int("CombatEffect") } else { 0 },
    }
}

/// A row for each of a table's rows up to its row count, at `first` plus the row's index: the order `Create` pushes
/// them in (0x007965CC, 0x007967C2, 0x007968CC), a row's cells read by its ID.
fn read_rows(data: &dyn Data, table: i32, first: i32, regenerates: bool, rows: &mut Rows) {
    for index in 0..data.m2da_rows(table, "").unwrap_or(0) {
        let id = data.m2da_row_id(table, index, "").unwrap_or(index);
        rows.insert(first + index, made_row(data, table, id, regenerates));
    }
}

/// properties.gda's and HeroicStats' rows (`LoadDefinitions` 0x007964F0; `LoadHeroicDefinitions` 0x007966D0, its table
/// 0x10D loop from 0x00796720).
pub(super) fn read_creature_rows(data: &dyn Data) -> Rows {
    let mut rows = Rows::new();
    read_rows(data, TABLE, List::Own.first_id(), true, &mut rows);
    read_rows(data, TABLE_HEROIC, List::Heroic.first_id(), false, &mut rows);
    rows
}

/// HeroicPartyStats' rows (`LoadHeroicDefinitions` 0x007966D0, its second half, run only for the hero: `CMP byte
/// [ESP+0xA4], 1` at 0x00796809).
pub(super) fn read_party_rows(data: &dyn Data) -> Rows {
    let mut rows = Rows::new();
    read_rows(data, TABLE_HEROIC_PARTY, List::Party.first_id(), false, &mut rows);
    rows
}
