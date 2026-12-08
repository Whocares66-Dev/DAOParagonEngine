//! The install's data for the game's rules: [`InstallData`], core's data trait (`paragon_core::world::game::Data`)
//! answered from the player's install.
//!
//! The data trait reads installation files for rules that can run outside a game. The app wraps these readers and
//! supplies live data such as sight and ground queries, plots, and the player's settings.

use crate::tables::{self, Cell, File, Tables};
use crate::talk_tables::Talks;
use paragon_core::math::Vec3;
use paragon_core::world::game::Data;
use paragon_formats::gda;
use std::sync::Arc;

mod module_overrides;
mod placeables;
mod table_lookup;
mod templates;

pub use module_overrides::{module_override_tags, module_overrides, worksheet_named};

/// The data tables as `GetM2DA*` read them: core's merged tables by their m2da_base number, or for the table -1 the
/// table file named; and the talk tables.
pub struct InstallData<'a> {
    install: &'a paragon_assets::Index,
    talks: Option<&'a Talks>,
}

impl<'a> InstallData<'a> {
    pub fn new(install: &'a paragon_assets::Index, talks: Option<&'a Talks>) -> Self {
        Self { install, talks }
    }
}

impl Data for InstallData<'_> {
    /// The add-ins' list scripts table (`M2DA::M2DA(L"PRCSCR_")`, 0x006FBA00): every prcscr_*.gda the game has, in the
    /// order it lists them (core's SortFiles, through the shim), merged as the engine merges a table (DAOLib
    /// dev/FILES.md, "Which row"): of one ID the first file's row, a file without an ID column taking no part
    /// (0x004ECA10), the rows one vector sorted by ID. A row whose AreaListName or Script cannot be read is left out,
    /// as the walk skips a failed read (0x006FBBCC, 0x006FBC1F).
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
                        .and_then(Cell::into_text)
                };
                if let (Some(area), Some(script)) = (text("AreaListName"), text("Script")) {
                    rows.push((id, area, script));
                }
            }
        }
        rows.sort_by_key(|r| r.0);
        rows
    }

    /// The length of the clip an animation row plays in a creature's own tree (the exe's 0x00A5F7A0): its apr_base
    /// tree's clip for the row, as the creature plays it, read from the clip file.
    fn animation_length(&self, appearance: i32, gender: i32, row: i32) -> Option<f32> {
        let file = self.install.anim_clip(appearance, gender, row)?;
        crate::animation_clips::read_clip(self.install, &file)
            .ok()
            .map(|clip| clip.length)
    }

    /// The lengths of the clips a visual effects row's visual plays, by phase, from the row's tree and its clips'
    /// files ([`crate::visual_clips::seconds`]).
    fn visual_clip_seconds(&self, row: i32) -> Option<paragon_core::rendering::visual_effect::phases::ClipLengths> {
        crate::visual_clips::seconds(self.install, row)
    }

    /// What a body's trees say of the row's own clip (core's `animation::is_animation_looping` decides): none for an
    /// empty set (no model loaded); none inside where no tree of the set has the row's own clip (`FindTreeNameForClip`
    /// 0x00A5E730 asks by the row's name, so a clip found only by its Replacement is none); else the `~flags & 1` of
    /// the node in the first tree, in the set's order, that has it. A tree the install lacks has no node.
    fn clip_loops(
        &self,
        trees: &paragon_core::animation::trees::TreeSet,
        row: i32,
    ) -> paragon_core::animation::ClipNodeLoops {
        let mut names = trees.names().peekable();
        names.peek()?;
        let node = names.find_map(|tree| {
            self.install
                .anim_clip_flags_in_tree(&format!("{tree}.anb"), row)
                .flatten()
        });
        Some(paragon_core::animation::trees::is_looping(node))
    }

    /// Whether a creature first made as this apr_base row can take the other's appearance (`SETAPPEARANCETYPE`
    /// 0x00674C80: the kind mask of the first row's ModelType, `character::CanTakeAppearance`).
    fn model_takes_appearance(&self, first: i32, new: i32) -> Option<bool> {
        self.install.model_takes_appearance(first, new)
    }

    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        placeables::placeable_state(self.install, appearance, state)
    }

    /// The state controller table's row count (`[table + 0x20]` of `PlaceableStateTable`), none for a type with no
    /// controller ([`crate::placeable_types::state_controller_of`]: a type with no blend tree has its table all the
    /// same, #586).
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        let table = crate::placeable_types::state_controller_of(self.install, appearance)?;
        i32::try_from(File::gda(self.install, &table)?.row_ids()?.len()).ok()
    }

    /// A placeable's patch for a state, from its appearance's `.pwk` (no stamps test: `CCPlaceable::Covers` 0x0074DC40
    /// reads +0x690 whatever +0x6D8 holds).
    fn walk_patch(
        &self,
        appearance: i32,
        state: i32,
    ) -> Option<paragon_core::ai::pathfinding::placeable_patch::WalkPatch> {
        let index = paragon_core::world::doors::patch_index(state)?;
        let patches = crate::placeable_types::patches_of(self.install, appearance)?;
        match Arc::try_unwrap(patches) {
            Ok(patches) => patches.into_iter().nth(index),
            Err(patches) => patches.get(index).cloned(),
        }
    }

    /// The groups mask of a placeable type's model as `CCPlaceable::AddToScene` (0x0074F7A0) takes it
    /// ([`crate::placeable_types::groups_mask`]).
    fn placeable_groups_mask(&self, appearance: i32) -> Option<u32> {
        crate::placeable_types::groups_mask(self.install, appearance)
    }

    fn placeable_transition(
        &self,
        appearance: i32,
        from: i32,
        to: i32,
    ) -> Option<paragon_core::world::game::PlaceableTransition> {
        placeables::placeable_transition(self.install, appearance, from, to)
    }

    fn use_points(&self, appearance: i32) -> Vec<Vec3> {
        placeables::use_points(self.install, appearance)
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
        self.script_table(table, file)?
            .cell(self.install, row, column)?
            .number()
            .map(|n| n as i32)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.script_table(table, file)?
            .cell(self.install, row, column)?
            .number()
            .map(|n| n as f32)
    }

    /// How a number cell is kept, for the scripts' reads at another type (core's `tables::by_script`): in a merged
    /// table a float or not (`M2DA::GetCellTypeByIndices` tells a float apart from every other number, the ints and the
    /// one-byte bools together); in a table file named by a script, by its column's type there, a float, a 32-bit int,
    /// or neither, which is not said. A cell that is not there, or is text, is no float.
    fn m2da_cell_is_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<bool> {
        self.script_table(table, file)?
            .cell_is_float(self.install, row, paragon_formats::gda::hash(column))
    }

    fn m2da_cell_is_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<bool> {
        Some(self.install.worksheet_cell_is_float(table, row, column_hash as u32))
    }

    /// Whether the row's model loads: `AnimBase::LoadModel` (0x00A5CEB0, the CALL in `CProjectile::LoadModel` before
    /// its branch at 0x007E746D) reads the ModelName's .mmh, as [`Self::projectile_box`] does first.
    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        let name = self.m2da_string(
            paragon_core::game::combat::ability::TABLE_PROJECTILES,
            "ModelName",
            projectile,
            "",
        )?;
        let name = tables::ascii_lowercase(name.trim());
        Some(
            self.install
                .read(&format!("{name}.mmh"))
                .ok()
                .is_some_and(|bytes| paragon_assets::Model::parse(&bytes).is_ok()),
        )
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.script_table(table, file)?
            .cell(self.install, row, column)?
            .into_text()
    }

    fn string(&self, id: i32) -> Option<String> {
        self.talks?.string(u32::try_from(id).ok()?)
    }

    fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
        i32::try_from(self.script_table(table, file)?.row_count(self.install)?).ok()
    }

    fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
        self.script_table(table, file)?
            .row_id(self.install, usize::try_from(index).ok()?)
    }

    /// The row is the row's ID, as `GetM2DAInt`'s is, whatever script.ldf says ("the 0 based index
    /// of the row"): the command calls the same getter of the table (its slot 10, 0x00654700 as
    /// 0x006544F0), and ai_main_h_2 asks the AI packages' tactics 1 to `GetM2DARows`.
    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        tables::worksheet_cell(self.install, table, row, column_hash as u32)?
            .number()
            .map(|n| n as i32)
    }

    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        tables::worksheet_cell(self.install, table, row, column_hash as u32)?
            .number()
            .map(|n| n as f32)
    }

    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        tables::worksheet_cell(self.install, table, row, column_hash as u32)?.into_text()
    }

    /// A merged table's column count is its first merged part's (`M2DA::MergePart` 0x004ECA10 takes the part's count
    /// only while its own is 0, and merges a part only where its ID column, hash 0x66FBC936, is its first), so the
    /// columns a later part adds are not counted.
    fn m2da_columns(&self, table: i32) -> Option<i32> {
        table_lookup::column_count(self.install, table)
    }

    /// `Conversation::Open` (0x007EF310): a name, its `.dlg` (the name with `.dlg` added where it has none) read from
    /// the install, and the conversation's header (`Conversation::HasConvHeader` 0x007EF150).
    fn conversation_opens(&self, name: &str) -> bool {
        paragon_core::conversation::file::open(name, |file| self.install.read(file).ok()).is_some()
    }

    /// A template's fields by name ([`crate::fields::with_template_fields`]).
    fn with_template_fields(
        &self,
        resref: &str,
        read: &mut dyn FnMut(&dyn paragon_core::world::state::record::Source),
    ) -> bool {
        crate::fields::with_template_fields(self.install, resref, read)
    }

    fn object_template(&self, resref: &str) -> Option<paragon_core::world::game::ObjectTemplate> {
        templates::object_template(self.install, resref)
    }

    /// A store's `.utm`: its values and stock (templates.rs reads it; paragon-core's store.rs makes the store from it).
    fn store_template(&self, resref: &str) -> Option<paragon_core::game::store::StoreTemplate> {
        crate::templates::store_template(self.install, resref)
    }

    fn item_template(&self, resref: &str) -> Option<paragon_core::game::items::ItemTemplate> {
        templates::item_template(self.install, resref)
    }

    fn creature_items(&self, resref: &str) -> Option<paragon_core::game::items::TemplateItems> {
        templates::creature_items(self.install, resref)
    }

    fn placeable_items(&self, resref: &str) -> Vec<paragon_core::game::items::TemplateItem> {
        templates::placeable_items(self.install, resref)
    }
}

/// The install's tables, owned, for a clip set to keep.
pub struct InstallTable(pub Arc<paragon_assets::Index>);

impl Data for InstallTable {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        InstallData::new(&self.0, None).m2da_int(table, column, row, file)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        InstallData::new(&self.0, None).m2da_float(table, column, row, file)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        InstallData::new(&self.0, None).m2da_string(table, column, row, file)
    }
    /// The body's trees asked of a row's clip, for `AnimBase::IsAnimationLooping` (0x00A5E940), as [`InstallData`]
    /// answers.
    fn clip_loops(
        &self,
        trees: &paragon_core::animation::trees::TreeSet,
        row: i32,
    ) -> paragon_core::animation::ClipNodeLoops {
        InstallData::new(&self.0, None).clip_loops(trees, row)
    }
}

/// Whether an appearance is a humanoid's, what the scripts' IsHumanoid answers (`ForScript_IsHumanoid`, 0x006A25A0,
/// DAOLib dev/script_commands/item_prop.md): apr_base's `CombatModelTree` contains "combat_humanoid", with its case
/// (`CAppearance::IsCombatHumanoid` 0x0069F030). The exe asks the appearance each time and keeps no such state on the
/// creature.
pub fn is_combat_humanoid(install: &paragon_assets::Index, appearance: i32) -> bool {
    // `CAppearance::IsCombatHumanoid` (0x0069F030), core's rule: the name searched with its case.
    File::gda(install, "apr_base")
        .and_then(|file| file.cell(appearance, gda::hash("CombatModelTree")))
        .and_then(Cell::into_text)
        .is_some_and(|combat_model| {
            paragon_core::animation::trees::AppearanceTrees {
                combat_model,
                ..Default::default()
            }
            .is_combat_humanoid()
        })
}
