use crate::game::combat::gui_ability_record_exists;
use crate::world::game::Data;

/// abi_base, and guitypes, by their numbers among the m2da tables (DAOLib dev/gda_tables.csv).
pub(super) const ABI_BASE: i32 = 1;
pub(super) const GUI_TYPES: i32 = 111;

/// `AbilityChains::Build` (0x0062E050): the records it lists for its three trees, as abilities' ids in abi_base's
/// order: talents (AbilityType 1), spells (2), skills (3). It reads abi_base (table 1) row by row in the table's order
/// (0x0062E120..0x0062E1D6), each row's ID (hash 0x66FBC936), GUIType (0xDE32796D) and UseType (0xACEFC4C2) cells
/// (0x0062E13A, 0x0062E152, 0x0062E16A), and stops at the first row where one of the reads answers false (`XOR BL, BL`
/// at 0x0062E1B4, tested at 0x0062E120), the rows after it in no list. A row read is listed when its ID is above 0
/// (0x0062E178), its UseType is not 0 (0x0062E17F) and it has a GUI record (`GuiAbilityRecords::Find` 0x0062C730 at
/// 0x0062E182, [`crate::game::combat::gui_ability_record_exists`]); the record's AbilityType (+0x68) picks the list,
/// any other than 1, 2 or 3 none (0x0062E19A..0x0062E1A7), and the row goes to its back (0x0062E1CC). Each list is then
/// given to `AddNodeRecursive` (0x0062DB40) from its tree's root with depth 1 (0x0062E1DC..0x0062E20A): the depths are
/// `combat.rs`'s `ability_depth`, the walk of the tree [`super::ability_chains`].
///
/// Left: the exe builds once (the flag 0x00C340D8, tested at 0x0062E077 and set at 0x0062E213) and keeps the trees in
/// three static roots and the depths in the records; the tables do not change while the game runs, so the lists are
/// read again where they are asked for. A record's depth before the first `AbilityChains::Find` (0x0062E9C0), the
/// constructor's 0, is not modelled.
pub(crate) fn build(d: &dyn Data) -> [Vec<i32>; 3] {
    let mut lists: [Vec<i32>; 3] = Default::default();
    for (id, kind, _) in listed_abilities(d) {
        lists[kind as usize - 1].push(id);
    }
    lists
}

/// IDs, ability types and GUI types in table order, ending at the first incomplete row.
pub(super) fn listed_abilities(d: &dyn Data) -> impl Iterator<Item = (i32, i32, i32)> + '_ {
    (0..d.m2da_rows(ABI_BASE, "").unwrap_or(0))
        .map_while(|index| {
            let id = d.m2da_row_id(ABI_BASE, index, "")?;
            let gui_type = d.m2da_int(ABI_BASE, "GUIType", id, "")?;
            let use_type = d.m2da_int(ABI_BASE, "UseType", id, "")?;
            Some((id, gui_type, use_type))
        })
        .filter_map(|(id, gui_type, use_type)| {
            if id <= 0 || use_type == 0 || !gui_ability_record_exists(d, id) {
                return None;
            }
            let kind = d
                .m2da_int(ABI_BASE, "AbilityType", id, "")
                .filter(|k| (1..=3).contains(k))?;
            Some((id, kind, gui_type))
        })
}
