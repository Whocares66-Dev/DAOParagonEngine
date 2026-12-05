//! The install's data for the game's rules: [`InstallData`], core's data trait (`paragon_core::world::game::Data`)
//! answered from the player's install.
//!
//! In the file's order: `InstallData` and how it finds a table (by its m2da_base number, or for -1 by the table file a
//! script names); the trait's answers, each a read of the install made core's plain value (the data tables as `GetM2DA*`
//! reads them, the add-ins' list scripts, a clip's length and looping, a visual's clips' lengths, a placeable's state
//! controller and patches, the talk tables' strings, a creature's, placeable's, store's and item's template and the items a template carries);
//! [`InstallTable`], the same tables owned, for what keeps them; then the readers that need no `InstallData`: an
//! appearance's body states, whether a placeable's state blocks sight, a table found by its name, and the
//! ModuleOverrides table's rows.
//!
//! What only a running game answers is left as the trait's default (none): sight and the ground of the level being
//! played, the walk grid's free spots, the plots, the player's DragonAge.ini and a projectile model's box. The app's
//! `InstallData` (crates/paragon/src/scripting/install_data.rs) wraps this one and adds them.

use crate::tables::{Cell, Tables};
use crate::talk_tables::Talks;
use daolib_sys::{ItemInt, ItemText};
use paragon_core::math::Vec3;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The data tables as `GetM2DA*` read them: core's merged tables by their m2da_base number, or for the table -1 the
/// table file named; and the talk tables.
pub struct InstallData<'a> {
    install: &'a daolib_sys::Index,
    talks: Option<&'a Talks>,
    /// Each table's row IDs in order, as asked for (`GetM2DARowIdFromRowIndex` walks a table
    /// index by index).
    rows: RefCell<HashMap<(i32, String), Option<Rc<[i32]>>>>,
    /// m2da_base's worksheets, each row's ID and its worksheet's name as a key ([`Self::name_key`]), by ID; read when
    /// first asked for ([`Self::sheets`]).
    sheets: RefCell<Option<Rc<[(i32, String)]>>>,
}

/// The m2da_base IDs whose worksheet is one file of its own name, not a prefix (`GdaStore::Load` 0x004E0BF0:
/// `id - 0x2711 <= 0x3E6`).
const ONE_FILE_SHEETS: std::ops::RangeInclusive<i32> = 10001..=10999;

/// The table a script names when its table number is -1 (`GdaStore::FindTableByName` 0x004E0590).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Named {
    /// A worksheet of m2da_base by its ID: the merged table, as its number would give it.
    Worksheet(i32),
    /// A table file, alone.
    File(String),
}

impl<'a> InstallData<'a> {
    pub fn new(install: &'a daolib_sys::Index, talks: Option<&'a Talks>) -> Self {
        Self {
            install,
            talks,
            rows: RefCell::default(),
            sheets: RefCell::default(),
        }
    }

    /// A table's name as `GdaStore::FindTableByName` (0x004E0590) keys it: trimmed of spaces and tabs, in lower case
    /// (`Trim(L" \t").ToLowerAscii()`, then its CRC). The store keys a worksheet by its name so (`BuildTable`
    /// 0x004E0690) and a table file by its name less its last four characters, the extension
    /// (`LoadEnvironmentTables` 0x004E0EA0).
    fn name_key(name: &str) -> String {
        name.trim_matches([' ', '\t']).to_ascii_lowercase()
    }

    /// The table file of a name's key: the key is a file's stem, so a name given with its extension is no file's.
    fn file_of(key: &str) -> String {
        format!("{key}.gda")
    }

    /// The table GetM2DA* name when their table number is -1 (any other number goes to the m2da_base table and the
    /// name is ignored, DAOLib dev/script_commands/actionsys.md). `GdaStore::FindTableByName` (0x004E0590) looks the
    /// name's key up twice:
    /// - among m2da_base's worksheets (`nameMap`, filled by `BuildTable` for each row whose table was built): the
    ///   merged table, the same one the row's ID gives. Of two rows with one worksheet name the later built stands
    ///   (`nameMap.entries[key] = table`), the rows going by ID;
    /// - else among the table files kept one by one (`LoadEnvironmentTables` 0x004E0EA0): every GDA the resource
    ///   manager lists from the sources whose name does not hold "ENV:" (`ResMan::ListNames` 0x004C56B0 passes a
    ///   source over where it finds the filter in its name, the `JGE` at 0x004C5742), each by its stem. The treasure
    ///   scripts read their item tables so (`TS_DarkspawnCreNormal`).
    ///
    /// Left: a table file that only an `ENV:` source holds is found here and not by the exe.
    fn named(&self, name: &str) -> Named {
        let key = Self::name_key(name);
        // Of two rows with one name the later built stands.
        let worksheet = self
            .sheets()
            .iter()
            .rev()
            .find(|(_, sheet)| *sheet == key)
            .map(|(id, _)| *id);
        worksheet.map_or_else(|| Named::File(Self::file_of(&key)), Named::Worksheet)
    }

    /// m2da_base's rows that name a worksheet, by ID: the table `GdaStore::Load` (0x004E0BF0) builds first, merged from
    /// the files of the prefix `M2DA_`, of one ID the first file's row (`M2DA::MergePart` 0x004ECA10), and walks to
    /// build a table for each row whose `Worksheet` is not empty.
    fn sheets(&self) -> Rc<[(i32, String)]> {
        self.sheets
            .borrow_mut()
            .get_or_insert_with(|| {
                let mut rows: Vec<(i32, String)> = Vec::new();
                for file in self.install.prefix_files("m2da_").unwrap_or_default() {
                    for id in self.install.table_rows(&file).unwrap_or_default() {
                        if rows.iter().any(|(held, _)| *held == id) {
                            continue;
                        }
                        let sheet = self
                            .install
                            .table_cell(&file, id, "Worksheet")
                            .ok()
                            .and_then(|c| c.text().map(Self::name_key))
                            .unwrap_or_default();
                        rows.push((id, sheet));
                    }
                }
                rows.retain(|(_, sheet)| !sheet.is_empty());
                rows.sort_by_key(|(id, _)| *id);
                Rc::from(rows)
            })
            .clone()
    }

    /// The files a worksheet's table is built of, in the order they are merged (`GdaStore::Load` 0x004E0BF0): for an
    /// ID of [`ONE_FILE_SHEETS`] the one file of the worksheet's name, else every table file whose name starts with it.
    fn parts(&self, worksheet: i32) -> Vec<String> {
        let sheets = self.sheets();
        let Some((_, name)) = sheets.iter().find(|(id, _)| *id == worksheet) else {
            return Vec::new();
        };
        if ONE_FILE_SHEETS.contains(&worksheet) {
            vec![Self::file_of(name)]
        } else {
            self.install.prefix_files(name).unwrap_or_default()
        }
    }

    /// A cell of a table by its m2da_base number, or, for -1, of the table named ([`Self::named`]).
    fn cell(&self, table: i32, column: &str, row: i32, file: &str) -> Option<Cell> {
        if table != -1 {
            return self.install.worksheet_cell(table, row, column).ok();
        }
        match self.named(file) {
            Named::Worksheet(id) => self.install.worksheet_cell(id, row, column).ok(),
            Named::File(file) => self.install.table_cell(&file, row, column).ok(),
        }
    }

    /// A table's row IDs, by its m2da_base number or, for -1, the table named ([`Self::named`]); kept.
    fn rows_of(&self, table: i32, file: &str) -> Option<Rc<[i32]>> {
        let named = (table == -1).then(|| self.named(file));
        let key = (
            table,
            match &named {
                Some(Named::File(file)) => file.clone(),
                Some(Named::Worksheet(id)) => format!("#{id}"),
                None => String::new(),
            },
        );
        self.rows
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| match named {
                Some(Named::File(file)) => self.install.table_rows(&file).ok().map(Rc::from),
                Some(Named::Worksheet(id)) => self.install.worksheet_rows(id).ok().map(Rc::from),
                None => self.install.worksheet_rows(table).ok().map(Rc::from),
            })
            .clone()
    }
}

impl paragon_core::world::game::Data for InstallData<'_> {
    /// The add-ins' list scripts table (`M2DA::M2DA(L"PRCSCR_")`, 0x006FBA00): every prcscr_*.gda the game has, in the
    /// order it lists them (core's SortFiles, through the shim), merged as the engine merges a table (DAOLib dev/FILES.md,
    /// "Which row"): of one ID the first file's row, a file without an ID column taking no part (0x004ECA10), the rows
    /// one vector sorted by ID. A row whose AreaListName or Script cannot be read is left out, as the walk skips a
    /// failed read (0x006FBBCC, 0x006FBC1F).
    fn list_scripts(&self) -> Vec<(i32, String, String)> {
        let mut rows: Vec<(i32, String, String)> = Vec::new();
        for file in self.install.prefix_files("prcscr_").unwrap_or_default() {
            for id in self.install.table_rows(&file).unwrap_or_default() {
                if rows.iter().any(|r| r.0 == id) {
                    continue;
                }
                let text = |column| {
                    self.install
                        .table_cell(&file, id, column)
                        .ok()
                        .and_then(|c| c.text().map(str::to_owned))
                };
                if let (Some(area), Some(script)) = (text("AreaListName"), text("Script")) {
                    rows.push((id, area, script));
                }
            }
        }
        rows.sort_by_key(|r| r.0);
        rows
    }

    /// The length of the clip an animation row plays in a creature's own tree (the exe's 0x00A5F7A0): its apr_base tree's
    /// clip for the row, as the creature plays it, read from the clip file.
    fn animation_length(&self, appearance: i32, gender: i32, row: i32) -> Option<f32> {
        let file = self.install.anim_clip(appearance, gender, row)?;
        crate::animation_clips::read_clip(self.install, &file)
            .ok()
            .map(|clip| clip.length)
    }

    /// The lengths of the clips a visual effects row's visual plays, by phase, from the row's tree and its clips'
    /// files ([`crate::visual_clips::seconds`]).
    fn visual_clip_seconds(&self, row: i32) -> Option<paragon_core::game::effects::visuals::Clips> {
        crate::visual_clips::seconds(self.install, row)
    }

    /// What the creature's trees say of the row's own clip (core's `animation::is_animation_looping` decides): none with no
    /// trees at all (no model loaded); none inside where no tree has the row's own clip (`FindTreeNameForClip` 0x00A5E730
    /// asks by the row's name, so a clip found only by its Replacement is none); else the node's `~flags & 1`.
    ///
    /// The native lookup follows the row's Replacement once (as `CCObject::Play` does, the row masked to its low word), so
    /// the node it answers is the row's own where the row has no Replacement to follow, or where the trees have the row's
    /// own clip. A node of the row's own name that holds no clip file (one that only holds others) in a row that has a
    /// Replacement too cannot be told from the Replacement's here, and is taken as none.
    fn clip_loops(&self, appearance: i32, gender: i32, row: i32) -> paragon_core::animation::ClipNodeLoops {
        let node = self.install.anim_clip_flags(appearance, gender, row)?;
        let replacement = paragon_core::animation::rows::get_anim_replacement(self, row & i32::from(u16::MAX));
        let own = replacement == 0 || self.install.anim_clip_exact(appearance, gender, row).is_some();
        Some(paragon_core::animation::trees::is_looping(node.filter(|_| own)))
    }

    /// Whether a creature first made as this apr_base row can take the other's appearance (`SETAPPEARANCETYPE` 0x00674C80:
    /// the kind mask of the first row's ModelType, `character::CanTakeAppearance`).
    fn model_takes_appearance(&self, first: i32, new: i32) -> Option<bool> {
        self.install.model_takes_appearance(first, new)
    }

    /// Every object's declarations are loaded before a script runs: a creature's, item's, placeable's, store's and trigger's
    /// template `VarTable` (`template_script`), an area's and a waypoint's own and the module's campaign variables
    /// (`declared_locals`, crates/paragon's scripting.rs). So `SetLocalInt`/`Float`/`String`/`Object` of a name no table declares do nothing, as
    /// the exe's setters do (create 0: 0x00703DB0, 0x00703DF0, 0x00703E30, 0x00703E70; only the template loader creates).
    fn locals_declared_first(&self) -> bool {
        true
    }

    /// A placeable state controller's row (`PlaceableStateTable::GetBlockVis` 0x00A3BAC0 is its BlockVis; the table by name is
    /// `PlaceableStateTableCache::Acquire` 0x00A3BE40): placeable_types' StateController names the table
    /// (statecnt_door, ...), read by its file as the exe reads it by name.
    ///
    /// The state's row is read whole, its columns asked by their hashes, made once: perception asks it of every door
    /// for every sight test (`blocks_sight`), the most asked of the tables (#93).
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        static COLUMNS: std::sync::LazyLock<[u32; 7]> = std::sync::LazyLock::new(|| {
            [
                "Action0",
                "Success0",
                "Success0a",
                "Action1",
                "Success1",
                "Success1a",
                "BlockVis",
            ]
            .map(paragon_formats::gda::hash)
        });
        let name = self.install.worksheet_cell(93, appearance, "StateController").ok()?;
        let table = format!("{}.gda", name.text()?.to_ascii_lowercase());
        let row = self.install.table_row(&table, state).ok()?;
        let cell = |at: usize| {
            row.hashed(COLUMNS[at])
                .and_then(Cell::number)
                .map(|n| n as i32)
        };
        Some([
            cell(0)?,
            cell(1)?,
            cell(2)?,
            cell(3)?,
            cell(4)?,
            cell(5)?,
            cell(6).unwrap_or(0),
        ])
    }

    /// The state controller table's row count (`[table + 0x20]` of `PlaceableStateTable`), none for a type with no controller.
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        let (table, _) = crate::placeable_types::controller_of(self.install, appearance)?;
        let table = format!("{table}.gda");
        i32::try_from(self.install.table_rows(&table).ok()?.len()).ok()
    }

    /// A placeable's patch for a state, from its appearance's `.pwk` (no stamps test: `CCPlaceable::Covers` 0x0074DC40 reads
    /// +0x690 whatever +0x6D8 holds).
    fn walk_patch(
        &self,
        appearance: i32,
        state: i32,
    ) -> Option<paragon_core::ai::pathfinding::placeable_patch::WalkPatch> {
        let patches = crate::placeable_types::patches_of(self.install, appearance)?;
        patches.get(paragon_core::world::doors::patch_index(state)?).cloned()
    }

    /// The groups mask of a placeable type's model as `CCPlaceable::AddToScene` (0x0074F7A0) takes it
    /// ([`crate::placeable_types::groups_mask`]).
    fn placeable_groups_mask(&self, appearance: i32) -> Option<u32> {
        crate::placeable_types::groups_mask(self.install, appearance)
    }

    /// The transition animation [from][to] of a placeable's state controller (`GetTransitionAnimation`, asked by
    /// `ForScript_SetPlaceableState` 0x0074F9D0) and whether its clip loops by the node's flag in the placeable's own blend tree
    /// (`~flags & 1`; a clip it has no node for, `Some(None)`); core's `animation::is_animation_looping` decides from it.
    fn placeable_transition(
        &self,
        appearance: i32,
        from: i32,
        to: i32,
    ) -> Option<paragon_core::world::game::PlaceableTransition> {
        let (controller, tree) = crate::placeable_types::controller_of(self.install, appearance)?;
        let animation = crate::placeable_types::animation_of(self.install, &controller, from, to)?;
        let tree = if tree.ends_with(".anb") {
            tree
        } else {
            format!("{tree}.anb")
        };
        Some(paragon_core::world::game::PlaceableTransition {
            animation,
            tree_loops: self
                .install
                .anim_clip_flags_in_tree(&tree, animation)
                .map(paragon_core::animation::trees::is_looping),
        })
    }

    /// The use-point nodes of the type's model, read from its file: placeable_types' ModelName (the model a placeable is
    /// drawn as, crates/paragon's `world::area::placeable_model`), its `.mmh`'s nodes in the file's order, placed by core's rule.
    fn use_points(&self, appearance: i32) -> Vec<Vec3> {
        let Some(name) = self
            .install
            .table_cell("placeable_types.gda", appearance, "ModelName")
            .ok()
            .and_then(|c| c.text().map(|m| m.trim().to_ascii_lowercase()))
            .filter(|m| !m.is_empty())
        else {
            return Vec::new();
        };
        let Some(model) = self
            .install
            .read(&format!("{name}.mmh"))
            .ok()
            .and_then(|bytes| daolib_sys::Model::parse(&bytes).ok())
        else {
            return Vec::new();
        };
        let nodes: Vec<paragon_core::world::objects::placeables::ModelNode> = model
            .nodes()
            .iter()
            .map(|node| paragon_core::world::objects::placeables::ModelNode {
                parent: node.parent,
                use_point: node.kind == paragon_core::world::objects::placeables::USE_POINT_NODE,
                translation: Vec3::from_array(node.translation),
                rotation: paragon_core::math::Quat::from_array(node.rotation),
                scale: node.scale,
            })
            .collect();
        paragon_core::world::objects::placeables::use_points_of_model(&nodes)
    }

    fn addin_whole(&self, uid: &str) -> bool {
        self.install.whole(uid)
    }

    fn addin_count(&self) -> usize {
        self.install.addin_count() as usize
    }

    /// apr_base's `DecayBehaviour` (0x006A3A80): 0 and 3 decay, 1 and 2 never.
    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        self.install
            .table_number("apr_base.gda", appearance, "DecayBehaviour")
            .ok()
            .map(|n| n as i32)
    }

    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.cell(table, column, row, file)?.number().map(|n| n as i32)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.cell(table, column, row, file)?.number().map(|n| n as f32)
    }

    /// How a number cell is kept, for the scripts' reads at another type (core's `tables::by_script`): in a merged
    /// table a float or not (`M2DA::GetCellTypeByIndices` tells a float apart from every other number, the ints and the
    /// one-byte bools together); in a table file named by a script, by its column's type there, a float, a 32-bit int,
    /// or neither, which is not said. A cell that is not there, or is text, is no float.
    fn m2da_cell_is_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<bool> {
        const FLOAT: u16 = paragon_formats::gff4::Type::F32 as u16;
        const INT: u16 = paragon_formats::gff4::Type::S32 as u16;
        let hash = paragon_formats::gda::hash(column);
        let worksheet = match table {
            -1 => match self.named(file) {
                Named::Worksheet(id) => id,
                Named::File(file) => {
                    let (_, kind) = self
                        .install
                        .worksheet_column_types(&file)
                        .ok()?
                        .into_iter()
                        .find(|(column, _)| *column == hash)?;
                    return match kind {
                        Some(FLOAT) => Some(true),
                        Some(INT) => Some(false),
                        _ => None,
                    };
                }
            },
            id => id,
        };
        Some(self.install.worksheet_cell_is_float(worksheet, row, hash))
    }

    fn m2da_cell_is_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<bool> {
        Some(self.install.worksheet_cell_is_float(table, row, column_hash as u32))
    }

    /// Whether the row's model loads: `AnimBase::LoadModel` (0x00A5CEB0, the CALL in `CProjectile::LoadModel` before its branch
    /// at 0x007E746D) reads the ModelName's .mmh, as [`Self::projectile_box`] does first.
    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        let name = self
            .cell(
                paragon_core::game::combat::ability::PROJECTILES_TABLE,
                "ModelName",
                projectile,
                "",
            )?
            .text()?
            .trim()
            .to_ascii_lowercase();
        Some(
            self.install
                .read(&format!("{name}.mmh"))
                .ok()
                .is_some_and(|bytes| daolib_sys::Model::parse(&bytes).is_ok()),
        )
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.cell(table, column, row, file)?.text().map(str::to_owned)
    }

    fn creature_name(&self, resref: &str) -> Option<String> {
        let file = daolib_sys::Creature::parse(&self.install.read(&format!("{resref}.utc")).ok()?).ok()?;
        self.talks?.text_of(|strings| file.name_text(strings))
    }

    fn string(&self, id: i32) -> Option<String> {
        self.talks?.string(u32::try_from(id).ok()?)
    }

    fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
        i32::try_from(self.rows_of(table, file)?.len()).ok()
    }

    fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
        self.rows_of(table, file)?.get(usize::try_from(index).ok()?).copied()
    }

    /// The row is the row's ID, as `GetM2DAInt`'s is, whatever script.ldf says ("the 0 based index
    /// of the row"): the command calls the same getter of the table (its slot 10, 0x00654700 as
    /// 0x006544F0), and ai_main_h_2 asks the AI packages' tactics 1 to `GetM2DARows`.
    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        self.install
            .worksheet_cell_hashed(table, row, column_hash as u32)
            .ok()?
            .number()
            .map(|n| n as i32)
    }

    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        self.install
            .worksheet_cell_hashed(table, row, column_hash as u32)
            .ok()?
            .number()
            .map(|n| n as f32)
    }

    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        self.install
            .worksheet_cell_hashed(table, row, column_hash as u32)
            .ok()?
            .text()
            .map(str::to_owned)
    }

    /// A merged table's column count is its first merged part's (`M2DA::MergePart` 0x004ECA10 takes the part's count
    /// only while its own is 0, and merges a part only where its ID column, hash 0x66FBC936, is its first), so the
    /// columns a later part adds are not counted.
    fn m2da_columns(&self, table: i32) -> Option<i32> {
        let id_column = paragon_formats::gda::ID;
        self.parts(table).iter().find_map(|file| {
            let columns = self.install.worksheet_column_types(file).ok()?;
            if columns.first().is_some_and(|(hash, _)| *hash == id_column) {
                i32::try_from(columns.len()).ok()
            } else {
                None
            }
        })
    }

    // -- Objects' templates (paragon-core's CreateObject; added for runtime-created objects).

    /// `Conversation::Open` (0x007EF310): a name, its `.dlg` (the name with `.dlg` added where it has none) read from the
    /// install, and the conversation's header (`Conversation::HasConvHeader` 0x007EF150).
    fn conversation_opens(&self, name: &str) -> bool {
        paragon_core::conversation::file::open(name, |file| self.install.read(file).ok()).is_some()
    }

    /// A template's fields by name, over the file as DAOLib's GFF3 reader reads it ([`crate::fields::TemplateFields`]).
    fn with_template_fields(
        &self,
        resref: &str,
        read: &mut dyn FnMut(&dyn paragon_core::world::state::record::Source),
    ) -> bool {
        let Some(file) = self
            .install
            .read(resref)
            .ok()
            .and_then(|b| daolib_sys::Gff3::parse(&b).ok())
        else {
            return false;
        };
        read(&crate::fields::TemplateFields(&file));
        true
    }

    /// A `.utc`'s or `.utp`'s script, VarTable, state, abilities and conversation as an area's
    /// spawn reads them (templates.rs's `template_script`), with its Tag, its appearance (a creature's
    /// Appearance Data/Appearance_Type, a placeable's Appearance) and its perception range
    /// (ranges.gda's PrimaryRange at its PerceptionClass).
    fn object_template(&self, resref: &str) -> Option<paragon_core::world::game::ObjectTemplate> {
        let t = crate::templates::template_script(self.install, resref)?;
        let bytes = self.install.read(resref).ok()?;
        let creature = resref.ends_with(".utc");
        // Each kind by core's typed view.
        let (tag, appearance) = if creature {
            let file = daolib_sys::Creature::parse(&bytes).ok()?;
            (
                file.text(daolib_sys::CreatureText::Tag),
                file.int(daolib_sys::CreatureInt::AppearanceType),
            )
        } else if resref.ends_with(".utp") {
            let file = daolib_sys::Placeable::parse(&bytes).ok()?;
            (
                file.text(daolib_sys::PlaceableText::Tag),
                file.int(daolib_sys::PlaceableInt::Appearance),
            )
        } else {
            // CreateObject's factory makes creatures and placeables only (0x006861F0).
            return None;
        };
        let appearance = appearance.map_or(0, |v| v as i32);
        let mut state = t.state;
        // A placeable's BaseType, kept at its template's load in the byte +0x638 (`GetPlaceableBaseType` 0x0065EFC0).
        if !creature && let Some(base) = crate::placeable_types::base_type(self.install, appearance) {
            state.push(("placeable.base_type", base));
        }
        Some(paragon_core::world::game::ObjectTemplate {
            tag: tag.unwrap_or_default(),
            script: t.script,
            locals: t.locals,
            state,
            abilities: t.abilities,
            perception_range: t
                .perception_class
                .and_then(|c| self.install.worksheet_cell(134, c, "PrimaryRange").ok()?.number())
                .map(|r| r as f32),
            appearance,
            dialog: t.dialog,
            sound_set: t.sound_set,
            head_morph: t.head_morph,
        })
    }

    /// A store's `.utm`: its values and stock (templates.rs reads it; paragon-core's store.rs makes the store from it).
    fn store_template(&self, resref: &str) -> Option<paragon_core::game::store::StoreTemplate> {
        crate::templates::store_template(self.install, resref)
    }

    // -- Items' templates (paragon-core's items.rs).

    /// An item's `.uti`: its base item, material type, stack, tag, cost, flags, ability, script
    /// and VarTable (its name, a LocString, is not among them).
    fn item_template(&self, resref: &str) -> Option<paragon_core::game::items::ItemTemplate> {
        let name = format!("{resref}.uti");
        let file = self
            .install
            .read(&name)
            .and_then(|b| daolib_sys::Item::parse(&b))
            .ok()?;
        let int = |field| file.int(field).map(|v| v as i32);
        // `CCItem::ReadFields` (0x007572D0) reads the on-hit property's id with the default 200000 (`PUSH 0x30d40` at
        // 0x00757626) and its power with the default 0 (`PUSH 0x0` at 0x0075763D), by the labels at 0x00B1C840 and
        // 0x00B1C834, strings its code does not hold. The template is given those two defaults, for which the load adds
        // no property (0x00757657), whatever the file has (left: `make_item`'s doc, crates/core/src/game/items/inventory.rs).
        let on_hit = (paragon_core::game::items::NO_ON_HIT_PROPERTY, 0);
        // Each entry's PropertyID and PropertyPower read with the default -1 (`PUSH -0x1` at 0x0075775E and 0x00757776 in
        // `CCItem::ReadFields` 0x007572D0): an entry without either is passed over by the load (0x007577A0).
        let properties: Vec<(i32, i32)> = file
            .properties()
            .into_iter()
            .map(|(id, power)| (id.map_or(-1, |v| v as i32), power.map_or(-1, |p| p as i32)))
            .collect();
        let base_item = int(ItemInt::BaseItem).unwrap_or(0);
        let material = int(ItemInt::Material).unwrap_or(0);
        Some(paragon_core::game::items::ItemTemplate {
            base_item,
            variation: int(ItemInt::ModelVariation).unwrap_or(0),
            material,
            material_progress: int(ItemInt::MaterialProgress).unwrap_or(0),
            // No item template of the install has a StackSize: one.
            stack: 1,
            tag: file.text(ItemText::Tag).unwrap_or_default(),
            cost: int(ItemInt::Cost).unwrap_or(0),
            plot: int(ItemInt::Plot).unwrap_or(0) != 0,
            unique: int(ItemInt::Unique).unwrap_or(0) != 0,
            damaged: int(ItemInt::Damaged).unwrap_or(0) != 0,
            heraldry: int(ItemInt::Heraldry).unwrap_or(0),
            ability: int(ItemInt::AbilityID).unwrap_or(-1),
            script: file.text(ItemText::Script).unwrap_or_default(),
            locals: crate::templates::template_script(self.install, &name)
                .map(|t| t.locals)
                .unwrap_or_default(),
            properties,
            on_hit,
            crafting_recipe: int(ItemInt::CraftingRecipeID).unwrap_or(0),
            sub_group: int(ItemInt::InvSubgroup).unwrap_or(0),
        })
    }

    /// A creature's `.utc` items: each Equip_ItemList entry's slot its struct ID, its set its
    /// SetNumber; the ItemList's in the backpack. An entry's `.uti` is its TemplateResRef, else
    /// its InventoryRes.
    fn creature_items(&self, resref: &str) -> Option<paragon_core::game::items::TemplateItems> {
        let file = self
            .install
            .read(&format!("{resref}.utc"))
            .and_then(|b| daolib_sys::Creature::parse(&b))
            .ok()?;
        Some(paragon_core::game::items::TemplateItems {
            equipped: template_item_list(file.equipped()),
            backpack: template_item_list(file.carried()),
        })
    }

    /// A placeable's `.utp` items: its ItemList, read as a creature's is (the exe's one list loader,
    /// 0x00761ec0, serves both).
    fn placeable_items(&self, resref: &str) -> Vec<paragon_core::game::items::TemplateItem> {
        self.install
            .read(&format!("{resref}.utp"))
            .and_then(|b| daolib_sys::Placeable::parse(&b))
            .map(|file| template_item_list(file.items()))
            .unwrap_or_default()
    }
}

/// A creature's or placeable's list of items (`ItemList`, `Equip_ItemList`; the entry reader `CCItem::LoadFromListEntry`
/// 0x00753800: TemplateResRef, else InventoryRes, then its StackSize, Droppable and Stealable 0x00753710), through the typed view: each entry's `.uti`
/// its TemplateResRef (no creature or placeable template of the install has an InventoryRes); its slot its GFF3 struct
/// ID, its set its SetNumber, its StackSize, Droppable and Stealable (a placeable's entry has the schema's TemplateResRef
/// and StackSize only, and none of the install's has the others: crates/daolib-sys/tests/templates.rs).
fn template_item_list(entries: Vec<daolib_sys::ItemEntry>) -> Vec<paragon_core::game::items::TemplateItem> {
    entries
        .into_iter()
        .filter_map(|e| {
            let resref = e.template.filter(|r| !r.is_empty())?;
            Some(paragon_core::game::items::TemplateItem {
                resref: resref.to_ascii_lowercase(),
                stack: e.stack_size.map(|v| v as i32),
                slot: e.id as i32,
                set: e.set_number.map_or(-1, |v| v as i32),
                // An entry without the field leaves the item as its template made it (`CCItem::ReadEntryFields`
                // 0x00753710 reads each with the item's own as the default).
                droppable: e.droppable.map(|v| v as u8 != 0),
                stealable: e.stealable.map(|v| v as u8 != 0),
                // The schema's entry has no Infinite.
                infinite: None,
            })
        })
        .collect()
}

/// The install's tables, owned, for a clip set to keep.
pub struct InstallTable(pub std::sync::Arc<daolib_sys::Index>);

impl paragon_core::world::game::Data for InstallTable {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        InstallData::new(&self.0, None).m2da_int(table, column, row, file)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        InstallData::new(&self.0, None).m2da_float(table, column, row, file)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        InstallData::new(&self.0, None).m2da_string(table, column, row, file)
    }
}

/// Whether an appearance is a humanoid's, what the scripts' IsHumanoid answers (`ForScript_IsHumanoid`, 0x006A25A0, DAOLib
/// dev/script_commands/item_prop.md): apr_base's `CombatModelTree` contains "combat_humanoid", with its case
/// (`CAppearance::IsCombatHumanoid` 0x0069F030). The exe asks the appearance each time and keeps no such state on the
/// creature.
pub fn is_combat_humanoid(install: &daolib_sys::Index, appearance: i32) -> bool {
    let text = |column: &str| {
        install
            .table_cell("apr_base.gda", appearance, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    // `CAppearance::IsCombatHumanoid` (0x0069F030), core's rule: the name searched with its case.
    text("CombatModelTree").is_some_and(|combat_model| {
        paragon_core::animation::trees::AppearanceTrees {
            combat_model,
            ..Default::default()
        }
        .is_combat_humanoid()
    })
}

/// Whether a placeable's state blocks sight (its state controller's BlockVis): none where it has no
/// controller. A door's collision follows it (0x0074D350, crates/paragon's ground.rs).
pub fn placeable_blocks(install: &daolib_sys::Index, appearance: i32, state: i32) -> Option<bool> {
    use paragon_core::world::game::Data;
    InstallData::new(install, None)
        .placeable_state(appearance, state)
        .map(|r| r[6] != 0)
}

/// `GdaStore::FindTableByName` (0x004E0590): the merged table whose m2da_base row has the name as its label, in any case;
/// none where no m2da_base file has such a row.
pub fn worksheet_named(install: &daolib_sys::Index, name: &str) -> Option<i32> {
    install.prefix_files("m2da_base").ok()?.into_iter().find_map(|file| {
        install.table_rows(&file).ok()?.into_iter().find(|&id| {
            install
                .table_cell(&file, id, "Label")
                .ok()
                .and_then(|c| c.text().map(|l| l.eq_ignore_ascii_case(name)))
                .unwrap_or(false)
        })
    })
}

/// The ModuleOverrides table's rows, each (ModuleName 0xC9112DDA, the column 0x4612C7F7: the overrides the module allows),
/// as `SaveLoadProxy::RefreshHeroes` (0x006CFB60) finds the table by its name (`GdaStore::FindTableByName` 0x004E0590);
/// none where the install has no such table. Only an add-in has one: its m2da_base_<tag>.gda gives a row labelled
/// "ModuleOverrides", whose ID names the worksheet; the table is that worksheet as core merges it (`Index::Worksheet`, DAOLib
/// 0206a7e: every m2da_base file the game merges, an add-in's among them; of one ID the first file's row, the rows by ID).
pub fn module_overrides(install: &daolib_sys::Index) -> Option<Vec<(String, String)>> {
    const OVERRIDES: u32 = 0x4612_C7F7;
    module_overrides_column(install, OVERRIDES)
}

/// The ModuleOverrides table's rows as (ModuleName, the tag column 0x634D845D), which `GetModuleOverrideListWithCurrent`
/// (0x0062A560) adds to a save's override list.
pub fn module_override_tags(install: &daolib_sys::Index) -> Option<Vec<(String, String)>> {
    const TAG: u32 = 0x634D_845D; // the tag column read at 0x0062A560's loop
    module_overrides_column(install, TAG)
}

fn module_overrides_column(install: &daolib_sys::Index, column: u32) -> Option<Vec<(String, String)>> {
    const MODULE_NAME: u32 = 0xC911_2DDA; // ModuleName, 0x0062A560's and 0x006CFB60's tests
    let worksheet = worksheet_named(install, "ModuleOverrides")?;
    let rows = install.worksheet_rows(worksheet).ok()?;
    Some(
        rows.into_iter()
            .filter_map(|id| {
                let row = install.worksheet_row(worksheet, id).ok()?;
                let module = row.hashed(MODULE_NAME)?.text()?.to_owned();
                let value = row.hashed(column)?.text()?.to_owned();
                Some((module, value))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::InstallData;

    /// When a script names a table (table number -1), the engine shall look it up by the name trimmed of spaces and
    /// tabs, without regard to case, and a table file by that as its stem: so a name given with its extension names
    /// no file. [GdaStore::FindTableByName 0x004E0590; LoadEnvironmentTables 0x004E0EA0]
    #[test]
    fn a_table_named_by_a_script_is_found_by_its_trimmed_name_without_case() {
        let file = |name: &str| InstallData::file_of(&InstallData::name_key(name));
        assert_eq!(file("TS_DarkspawnCreNormal"), "ts_darkspawncrenormal.gda");
        assert_eq!(file(" \tTS_DarkspawnCreNormal "), "ts_darkspawncrenormal.gda");
        assert_ne!(file("ts_x.GDA"), "ts_x.gda");
    }
}
