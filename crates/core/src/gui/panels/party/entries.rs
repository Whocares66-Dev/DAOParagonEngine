use crate::world::World;

/// The picker table's Tag column, by its hash: the 0x88578372 pushed at 0x007679BA for the row's string (slot +0x40).
pub const ENTRY_TAG_COLUMN: u32 = 0x8857_8372;
/// The picker table's AddAnimation column (0xA1A48550, pushed at 0x007679F4), read into the entry's +0x14.
pub const ENTRY_ADD_ANIMATION_COLUMN: u32 = 0xA1A4_8550;
/// The RemoveAnimation column (0xFCA8F41D, pushed at 0x00767A0F), read into the entry's +0x18.
pub const ENTRY_REMOVE_ANIMATION_COLUMN: u32 = 0xFCA8_F41D;
/// The AddSound column (0x50853E6B, pushed at 0x00767A2A), read into the entry's +0x1C.
pub const ENTRY_ADD_SOUND_COLUMN: u32 = 0x5085_3E6B;
/// The RemoveSound column (0xFD7493A7, pushed at 0x00767A45), read into the entry's +0x20.
pub const ENTRY_REMOVE_SOUND_COLUMN: u32 = 0xFD74_93A7;

/// What `GameModePartyPicker::ReadEntryRows` (0x00767830) writes into a stage entry: its AddAnimation (+0x14),
/// RemoveAnimation (+0x18), AddSound (+0x1C) and RemoveSound (+0x20).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EntryRow {
    pub add_animation: i32,
    pub remove_animation: i32,
    pub add_sound: i32,
    pub remove_sound: i32,
}

/// `GameModePartyPicker::ReadEntryRows` (0x00767830), for one entry: the row of the picker table (the module's,
/// `GetPartyPicker` 0x0062EE20, found by name) whose Tag ([`ENTRY_TAG_COLUMN`]) is the entry creature's tag (+0xB8;
/// empty where the entry's id is no creature, 0x00767990), compared as wide strings, so in its case (`std::operator==`
/// 0x004C0DE0). The rows are walked by index from 0 to the table's row count (slot +0x14; `tags`, each row's Tag string
/// as slot +0x40 writes it, none where it writes nothing) and the first equal one is taken; with none equal, row 0 (EBP
/// left at 0, 0x00767987). The string the rows are read into is one for the entry, made empty (0x0076795B): a row whose
/// read writes nothing is compared as the string the row before it left. The four columns are then read from that row
/// by index (`int`, the table's slot +0x48 of row index and column hash, none where it writes nothing). A read that
/// writes nothing leaves the one stack slot all four share ([ESP+0x14], 0x007679EF to 0x00767A4F) as the read before it
/// left it, and the entry takes that.
///
/// The table is the one of the module's name (`table`, the world's `party_picker_table`), which `find` answers as its
/// `tags` and `int` (`GdaStore::FindTableByName` 0x004E0590 at 0x007678D5). The exe does this for every entry of the
/// picker's list (+0x8C, 0x34 each) in one call, and for none where no table has the name (0x007678DE): none here, and
/// the caller, which asks for each entry it poses, leaves the entry as it is.
///
/// Left: a first read that writes nothing. The slot is not set before it, so it holds the previous entry's last column
/// or, for the first entry, whatever the stack had; here it starts at 0. Every row of partypicker.gda has the four
/// columns as ints, and no shipped module names another table (dev/ledger_notes.csv, 0x00767830).
pub fn read_entry_rows<T, I>(
    table: &str,
    tag: Option<&str>,
    find: impl FnOnce(&str) -> Option<(T, I)>,
) -> Option<EntryRow>
where
    T: IntoIterator<Item = Option<String>>,
    I: Fn(usize, u32) -> Option<i32>,
{
    let (tags, int) = find(table)?;
    let tag = tag.unwrap_or("");
    let mut text = String::new();
    let row = tags
        .into_iter()
        .position(|read| {
            if let Some(read) = read {
                text = read;
            }
            text == tag
        })
        .unwrap_or(0);
    let mut last = 0;
    let mut read = |column| {
        if let Some(v) = int(row, column) {
            last = v;
        }
        last
    };
    Some(EntryRow {
        add_animation: read(ENTRY_ADD_ANIMATION_COLUMN),
        remove_animation: read(ENTRY_REMOVE_ANIMATION_COLUMN),
        add_sound: read(ENTRY_ADD_SOUND_COLUMN),
        remove_sound: read(ENTRY_REMOVE_SOUND_COLUMN),
    })
}

/// The picker table's ID column (0x66FBC936, pushed at 0x0076C38B), read into the entry's sort key (+0xC).
pub const STAGE_KEY_COLUMN: u32 = 0x66FB_C936;
/// The Stature column (0xF495CE71, pushed at 0x0076C39F), read into the entry's +0x28.
pub const STAGE_STATURE_COLUMN: u32 = 0xF495_CE71;
/// The BlendTree column (0x70F463FA, pushed at 0x0076C3B3), the string handed to `CCCreature::ApplyAnimationTree`.
pub const STAGE_BLEND_TREE_COLUMN: u32 = 0x70F4_63FA;
/// The VFX column (0x9512145E, pushed at 0x0076C3C7), read into the entry's effect row (+0x2C).
pub const STAGE_VFX_COLUMN: u32 = 0x9512_145E;
/// The stature an entry has where no row of the table reads one: the `MOV [ESP + 0x2C], 0x1` at 0x0076C2F6 (medium).
pub const STAGE_DEFAULT_STATURE: i32 = 1;

/// A stage entry as `GameModePartyPicker::BuildEntries` (0x0076C170) makes it (`PartyPickerEntry::PartyPickerEntry`
/// 0x00765390): the pool creature (+0x0), whether it is the party's leader (the hero byte +0x10), its sort key (+0xC),
/// its stature (+0x28), the blend tree its clone is given (`ApplyAnimationTree` at 0x0076C3FB) and its effect row
/// (+0x2C, 0 for none). Its state (+0x8, the follower state as built) is
/// [`crate::game_modes::screens::picker_state`]'s, its slot (+0x24) its place in the chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerStageEntry {
    pub creature: u32,
    pub hero: bool,
    pub key: i32,
    pub stature: i32,
    pub blend_tree: String,
    pub vfx: i32,
}

/// What `BuildEntries` (0x0076C170) leaves on the mode: its entries (+0x88, in the pool's order), the four slots
/// (+0x124) in order and the locked list (+0x190).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuiltEntries {
    pub entries: Vec<PickerStageEntry>,
    pub chosen: Vec<u32>,
    pub locked: Vec<u32>,
}

/// `GameModePartyPicker::BuildEntries` (0x0076C170): nothing where no table has the module's picker table's name
/// (`table`, the world's `party_picker_table`, `CCModule::GetPartyPicker` 0x0062EE20, `GdaStore::FindTableByName`
/// 0x004E0590, the `JZ` at 0x0076C235). Else an entry for each creature of the party's pool in its order but a summoned
/// one ([`crate::game_modes::screens::picker_pool`], the `IsSummonedCreature` byte +0x610 at 0x0076C2A9), the leader's
/// marked the hero's (`GetPartyLeader` +0x1E8 compared at 0x0076C2DC). Its key starts at
/// [`crate::game::party::picker_stage::STAGE_NO_ROW_KEY`], its stature at
/// [`STAGE_DEFAULT_STATURE`], its blend tree empty and its effect row 0; the table's rows are walked by index (`find`'s
/// tags, each row's Tag string as slot +0x40 writes it, none where it writes nothing) and the first whose Tag is the
/// creature's (+0xB8) as a wide string, so in its case (`std::operator==` 0x004C0DE0), gives the four (the ints by slot
/// +0x48, the blend tree by slot +0x40, `find`'s `int` and `text` of row index and column hash). Each row's Tag is read
/// into a string made empty for it (0x0076C326), so a row whose read writes nothing is compared as the empty string; a
/// read that writes nothing leaves its field as it was. The slots and the locks are then
/// [`crate::game_modes::screens::picker_start`]'s (0x0076C479 to 0x0076C5DE).
///
/// Left: the clone each entry is given (`CreateStageClone` 0x007662A0 at 0x0076C3E9, [`super::create_stage_clone`]) and its
/// blend tree (`ApplyAnimationTree` 0x006B5B30), which the host makes from the entry; and `RefreshCreatureAttributes`
/// (0x0071E300 at 0x0076C2BC), whose mirror Paragon reads from the properties as it asks
/// ([`crate::world::properties::refresh_creature_attribute`]).
pub fn build_entries<I, S>(
    world: &World,
    table: &str,
    find: impl FnOnce(&str) -> Option<(Vec<Option<String>>, I, S)>,
) -> Option<BuiltEntries>
where
    I: Fn(usize, u32) -> Option<i32>,
    S: Fn(usize, u32) -> Option<String>,
{
    let (tags, int, text) = find(table)?;
    let leader = crate::game::party::membership::leader(world.party_state());
    let entries = crate::game_modes::screens::picker_pool(world)
        .into_iter()
        .map(|creature| {
            let tag = world.get(creature).map_or("", |c| c.tag.as_str());
            let mut entry = PickerStageEntry {
                creature,
                hero: creature == leader,
                key: crate::game::party::picker_stage::STAGE_NO_ROW_KEY,
                stature: STAGE_DEFAULT_STATURE,
                blend_tree: String::new(),
                vfx: 0,
            };
            if let Some(row) = tags.iter().position(|t| t.as_deref().unwrap_or("") == tag) {
                if let Some(key) = int(row, STAGE_KEY_COLUMN) {
                    entry.key = key;
                }
                if let Some(stature) = int(row, STAGE_STATURE_COLUMN) {
                    entry.stature = stature;
                }
                if let Some(tree) = text(row, STAGE_BLEND_TREE_COLUMN) {
                    entry.blend_tree = tree;
                }
                if let Some(vfx) = int(row, STAGE_VFX_COLUMN) {
                    entry.vfx = vfx;
                }
            }
            entry
        })
        .collect();
    let (chosen, locked) = crate::game_modes::screens::picker_start(world);
    Some(BuiltEntries {
        entries,
        chosen,
        locked,
    })
}

#[cfg(test)]
#[path = "entries_tests.rs"]
mod tests;
