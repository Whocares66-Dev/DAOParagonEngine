//! item_sets (m2da_base 184, Item Sets): one row per equipment set with its required slot mask and up to two property
//! modifier bonuses.

use super::table;
use crate::world::game::Data;

table! { item_sets = 184 {
    /// Designer label of the item set; empty where absent.
    label: Text "Label" 0xB49CA166, absent "";
    /// Bitmask of equipment slots required to complete the set; 0 where absent.
    slots: Int "Slots" 0x605D4368, absent 0;
    /// First property ID granted when the set is complete; 0 where absent.
    prop1: Int "Prop1" 0xAF7661A2, absent 0;
    /// First property modifier value; 0.0 where absent.
    prop1_value: Float "Prop1Value" 0x02A8497A, absent 0.0;
    /// Second property ID granted when the set is complete; 0 where absent.
    prop2: Int "Prop2" 0x845B3261, absent 0;
    /// Second property modifier value; 0.0 where absent.
    prop2_value: Float "Prop2Value" 0x75369B8A, absent 0.0;
} }

/// Row IDs in table order; none where the table is absent.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}
