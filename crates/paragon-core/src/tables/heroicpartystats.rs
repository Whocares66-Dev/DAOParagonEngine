//! heroicpartystats (m2da_base 270, HeroicPartyStats): one row a party-wide heroic property (ids 2000 up,
//! `CreatureProperties::LoadHeroicDefinitions` 0x007966D0 at 0x007BA070) and its character-record label.

use super::table;
use crate::world::game::Data;

table! { heroicpartystats = 270 {
    /// The statistic's label in the character record (0x007BA095). A missing cell keeps the previous label.
    stat: Text "Stat" 0x1F872A59 via hash, absent by reader;
    /// The property's kind string (`DEPLETABLE`, `ATTRIBUTE`, `DERIVED`, else simple); empty where absent
    /// (`CreatureProperty::Create` 0x00796230).
    type_: Text "Type" 0x12A02374, absent "";
    /// The least a property may be; `f32::MIN` where absent (`SetLimitsFromRow` 0x0079C390).
    min: Float "Min" 0xB8F84387, absent f32::MIN;
    /// The most a property may be; `f32::MAX` where absent (`SetLimitsFromRow` 0x0079C390).
    max: Float "Max" 0x61D4DEBF, absent f32::MAX;
    /// Which engine formula adds to the property's total; 0 where absent, none (`CreatureProperty::Create`
    /// 0x00796230).
    engine_link: Int "EngineLink" 0x106CCDD5, absent 0;
} }

/// The row ids in order from index 1. A missing id keeps the preceding row's id in the character record.
pub fn stat_ids(tables: &dyn Data) -> impl Iterator<Item = i32> + '_ {
    super::heroic_stat_ids(tables, ID)
}

/// The rows' ids in index order, defaulting to the index where `m2da_row_id` answers none; empty where there is no
/// table.
pub fn row_ids_or_index(tables: &dyn Data) -> Vec<i32> {
    super::row_ids_or_index(tables, ID)
}
