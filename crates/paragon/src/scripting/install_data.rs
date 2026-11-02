//! The install's data for the scripts: `InstallData`, the data tables as `GetM2DA*` reads them and the talk tables, given
//! to the script functions; a template's and a placeable's items; an appearance's body states; and an item's value.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{ItemInt, ItemText};
use paragon_script::World;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// The two things a creature's appearance says about its body, which are not one:
/// - `humanoid`, what the scripts' IsHumanoid answers (`ForScript_IsHumanoid`, 0x006A25A0, DAOLib
///   dev/script_commands/item_prop.md): apr_base's `CombatModelTree` contains "combat_humanoid". It gates the
///   scripts' SetAttackDuration and SetAimLoopDuration (combat_h), the weapon style and the draw and sheathe
///   (DAOLib dev/ANIMATION.md). A genlock or a hurlock is one (ModelType H).
/// - `parts_built`, apr_base's `ModelType` starting with P: the body is assembled from parts (head, armour). Only
///   the deathblow's row filter reads it (`Appearance` of syncdeathanimations; inferred: the exe's source for that
///   column was not read).
pub(crate) fn body_states(install: &daolib_sys::Index, appearance: i32) -> [(&'static str, i32); 2] {
    let text = |column: &str| {
        install
            .table_cell("apr_base.gda", appearance, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    let humanoid = text("CombatModelTree").is_some_and(|t| t.to_ascii_lowercase().contains("combat_humanoid"));
    let parts_built = text("ModelType").is_some_and(|t| t.to_ascii_lowercase().starts_with('p'));
    [
        ("humanoid", i32::from(humanoid)),
        ("parts_built", i32::from(parts_built)),
    ]
}

/// The data tables as `GetM2DA*` read them: core's merged tables by their m2da_base number (a
/// group's file named, the table -1, is not read yet); and the talk tables.
pub(crate) struct InstallData<'a> {
    install: &'a daolib_sys::Index,
    talks: Option<&'a crate::conversation::dialogue::Talks>,
    /// Each table's row IDs in order, as asked for (`GetM2DARowIdFromRowIndex` walks a table
    /// index by index).
    rows: RefCell<HashMap<(i32, String), Option<Rc<[i32]>>>>,
}

/// Functions over the world with the install's data tables and no scripts: what the host's own work
/// (a save's restore) needs to ask the game's tables.
pub fn with_install_data<T>(
    world: &mut World,
    install: &daolib_sys::Index,
    call: impl FnOnce(&mut paragon_script::Functions<'_>) -> T,
) -> T {
    let data = InstallData::new(install, None);
    let mut functions = paragon_script::Functions::new(world);
    functions.data = Some(&data);
    let answer = call(&mut functions);
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    answer
}

/// A creature given its template's items as its spawn gives them (paragon_script's
/// give_template_items): its weapons and armour equipped, its backpack's. No script runs.
pub fn give_template_items(world: &mut World, install: &daolib_sys::Index, creature: u32, utc: &str) {
    let data = InstallData::new(install, None);
    let mut functions = paragon_script::Functions::new(world);
    functions.data = Some(&data);
    paragon_script::give_template_items(&mut functions, creature, utc);
}

/// A placeable given its template's items as its load gives them (paragon_script's give_placeable_items).
/// No script runs.
pub fn give_placeable_items(world: &mut World, install: &daolib_sys::Index, placeable: u32, utp: &str) {
    let data = InstallData::new(install, None);
    let mut functions = paragon_script::Functions::new(world);
    functions.data = Some(&data);
    paragon_script::give_placeable_items(&mut functions, placeable, utp);
}

/// Whether a placeable's state blocks sight (its state controller's BlockVis): none where it has no
/// controller. A door's collision follows it (0x0074D350, ground.rs).
pub(crate) fn placeable_blocks(install: &daolib_sys::Index, appearance: i32, state: i32) -> Option<bool> {
    use paragon_script::Data;
    InstallData::new(install, None)
        .placeable_state(appearance, state)
        .map(|r| r[6] != 0)
}

impl<'a> InstallData<'a> {
    pub(crate) fn new(install: &'a daolib_sys::Index, talks: Option<&'a crate::conversation::dialogue::Talks>) -> Self {
        Self {
            install,
            talks,
            rows: RefCell::default(),
        }
    }

    /// The table file GetM2DA* name when their table number is -1 (DAOLib dev/script_commands/actionsys.md: the
    /// by-name fallback is used only for -1; any other number goes to the m2da_base table and the name is ignored).
    fn file_of(file: &str) -> String {
        let name = file.to_ascii_lowercase();
        if name.ends_with(".gda") {
            name
        } else {
            format!("{name}.gda")
        }
    }

    /// A cell of a table by its m2da_base number, or, for -1, of the table file named.
    fn cell(&self, table: i32, column: &str, row: i32, file: &str) -> Option<daolib_sys::Cell> {
        if table == -1 {
            return self.install.table_cell(&Self::file_of(file), row, column).ok();
        }
        self.install.worksheet_cell(table, row, column).ok()
    }

    /// A table's row IDs, by its m2da_base number or, for -1, the file named; kept.
    fn rows_of(&self, table: i32, file: &str) -> Option<Rc<[i32]>> {
        let key = (
            table,
            if table == -1 {
                Self::file_of(file)
            } else {
                String::new()
            },
        );
        self.rows
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                if table == -1 {
                    self.install.table_rows(&Self::file_of(file)).ok().map(Rc::from)
                } else {
                    self.install.worksheet_rows(table).ok().map(Rc::from)
                }
            })
            .clone()
    }
}

impl paragon_script::Data for InstallData<'_> {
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
        crate::creature::anim::read_clip(self.install, &file)
            .ok()
            .map(|clip| clip.length)
    }

    /// Whether the module has an area of this tag (command 745's check, 0x00600A40). The engine's area map is keyed by the
    /// area's tag; here a `<tag>.are` resource stands for it, the tag taken as the resref (inferred, #169).
    fn area_known(&self, tag: &str) -> Option<bool> {
        Some(self.install.read(&format!("{tag}.are")).is_ok())
    }

    /// A placeable state controller's row: placeable_types' StateController names the table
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
            .map(daolib_sys::gda_column_hash)
        });
        let name = self.install.worksheet_cell(93, appearance, "StateController").ok()?;
        let table = format!("{}.gda", name.text()?.to_ascii_lowercase());
        let row = self.install.table_row(&table, state).ok()?;
        let cell = |at: usize| {
            row.hashed(COLUMNS[at])
                .and_then(daolib_sys::Cell::number)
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

    fn plot(&self, plot: &str) -> Option<Arc<paragon_script::PlotData>> {
        super::plots::plot(self.install, plot)
    }

    fn addin_whole(&self, uid: &str) -> bool {
        self.install.whole(uid)
    }

    fn line_of_sight(&self, from: [f32; 3], to: [f32; 3]) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.line_of_sight(from, to))
    }

    fn attack_line_of_sight(&self, from: [f32; 3], to: [f32; 3], ignore: u32, feet: [f32; 3]) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.attack_sight(from, to, ignore, feet))
    }

    fn room_views(&self, world: &paragon_script::World, a: u32, b: u32) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.views(world, a, b))
    }

    fn ground_height(&self, at: [f32; 3]) -> Option<f32> {
        crate::movement::ground::current().map(|g| g.height(at))
    }

    fn safe_location(
        &self,
        at: [f32; 3],
        max_radius: f32,
        probe: &paragon_script::SafeProbe,
    ) -> Option<Option<[f32; 3]>> {
        crate::movement::walk::current()
            .map(|grid| crate::movement::walk::safe_spot(&grid, at, max_radius, true, None, probe))
    }

    fn snap_location(
        &self,
        at: [f32; 3],
        max_radius: f32,
        toward: Option<[f32; 2]>,
        probe: &paragon_script::SafeProbe,
    ) -> Option<Option<[f32; 3]>> {
        crate::movement::walk::current().map(|grid| {
            crate::movement::walk::safe_spot(&grid, at, max_radius, false, toward.map(Vec2::from_array), probe)
        })
    }

    fn capsule_overlaps(&self, feet: [f32; 3], radius: f32, height: f32, above: f32) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.overlaps_capsule(feet, radius, height, above))
    }

    fn controllers_overlap(&self, a: paragon_script::Placed, b: paragon_script::Placed) -> Option<bool> {
        Some(crate::movement::ground::controller_geometry(a).overlaps(crate::movement::ground::controller_geometry(b)))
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

    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.cell(table, column, row, file)?.text().map(str::to_owned)
    }

    fn string(&self, id: i32) -> Option<String> {
        self.talks?.string(u32::try_from(id).ok()?)
    }

    /// GetTlkTableString's gender: read by no lookup. The game answers from the one list of tables, the hero's
    /// gender having ordered it (`Talks::set_female`; DAOLib dev/FILES.md "Talk tables": the argument "changed
    /// nothing"), so there is no variant of its own and the caller falls back to `string`.
    fn string_of_gender(&self, _id: i32, _gender: i32) -> Option<String> {
        None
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

    fn m2da_columns(&self, table: i32) -> Option<i32> {
        i32::try_from(self.install.worksheet_columns(table).ok()?.len()).ok()
    }

    // -- Objects' templates (paragon-script's CreateObject; added for runtime-created objects).

    /// A `.utc`'s or `.utp`'s script, VarTable, state, abilities and conversation as an area's
    /// spawn reads them (area.rs's `template_script`), with its Tag, its appearance (a creature's
    /// Appearance Data/Appearance_Type, a placeable's Appearance) and its perception range
    /// (ranges.gda's PrimaryRange at its PerceptionClass); a creature's `humanoid` and `parts_built`
    /// states as `body_states` gives a placed one's.
    fn object_template(&self, resref: &str) -> Option<paragon_script::ObjectTemplate> {
        let t = crate::world::area::template_script(self.install, resref)?;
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
        if creature && appearance > 0 {
            state.extend(body_states(self.install, appearance));
        }
        Some(paragon_script::ObjectTemplate {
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
        })
    }

    /// A store's `.utm`: its values and stock (area.rs reads it; paragon-script's store.rs makes the store from it).
    fn store_template(&self, resref: &str) -> Option<paragon_script::StoreTemplate> {
        crate::world::area::store_template(self.install, resref)
    }

    // -- Items' templates (paragon-script's items.rs).

    /// An item's `.uti`: its base item, material type, stack, tag, cost, flags, ability, script
    /// and VarTable (its name, a LocString, not read yet).
    fn item_template(&self, resref: &str) -> Option<paragon_script::ItemTemplate> {
        let name = format!("{resref}.uti");
        let file = self
            .install
            .read(&name)
            .and_then(|b| daolib_sys::Item::parse(&b))
            .ok()?;
        let int = |field| file.int(field).map(|v| v as i32);
        let properties: Vec<(i32, i32)> = file
            .properties()
            .into_iter()
            .filter_map(|(id, power)| Some((id? as i32, power.map_or(1, |p| p as i32))))
            .collect();
        let base_item = int(ItemInt::BaseItem).unwrap_or(0);
        let material = int(ItemInt::Material).unwrap_or(0);
        let value = item_value(
            self.install,
            int(ItemInt::Cost).unwrap_or(0),
            material,
            base_item,
            &properties,
        );
        Some(paragon_script::ItemTemplate {
            base_item,
            variation: int(ItemInt::ModelVariation).unwrap_or(0),
            material,
            material_progress: int(ItemInt::MaterialProgress).unwrap_or(0),
            // No item template of the install has a StackSize: one.
            stack: 1,
            tag: file.text(ItemText::Tag).unwrap_or_default(),
            value,
            plot: int(ItemInt::Plot).unwrap_or(0) != 0,
            unique: int(ItemInt::Unique).unwrap_or(0) != 0,
            damaged: int(ItemInt::Damaged).unwrap_or(0) != 0,
            heraldry: int(ItemInt::Heraldry).unwrap_or(0),
            ability: int(ItemInt::AbilityID).unwrap_or(-1),
            script: file.text(ItemText::Script).unwrap_or_default(),
            locals: crate::world::area::template_script(self.install, &name)
                .map(|t| t.locals)
                .unwrap_or_default(),
            properties,
            crafting_recipe: int(ItemInt::CraftingRecipeID).unwrap_or(0),
        })
    }

    /// A creature's `.utc` items: each Equip_ItemList entry's slot its struct ID, its set its
    /// SetNumber; the ItemList's in the backpack. An entry's `.uti` is its TemplateResRef, else
    /// its InventoryRes.
    fn creature_items(&self, resref: &str) -> Option<paragon_script::TemplateItems> {
        let file = self
            .install
            .read(&format!("{resref}.utc"))
            .and_then(|b| daolib_sys::Creature::parse(&b))
            .ok()?;
        Some(paragon_script::TemplateItems {
            equipped: template_item_list(file.equipped()),
            backpack: template_item_list(file.carried()),
        })
    }

    /// A placeable's `.utp` items: its ItemList, read as a creature's is (the exe's one list loader,
    /// 0x00761ec0, serves both).
    fn placeable_items(&self, resref: &str) -> Vec<paragon_script::TemplateItem> {
        self.install
            .read(&format!("{resref}.utp"))
            .and_then(|b| daolib_sys::Placeable::parse(&b))
            .map(|file| template_item_list(file.items()))
            .unwrap_or_default()
    }
}

/// A creature's or placeable's list of items (`ItemList`, `Equip_ItemList`), through the typed view: each entry's `.uti`
/// its TemplateResRef (no creature or placeable template of the install has an InventoryRes); its slot its GFF3 struct
/// ID, its set its SetNumber, its StackSize, Droppable and Stealable (a placeable's entry has the schema's TemplateResRef
/// and StackSize only, and none of the install's has the others: crates/daolib-sys/tests/templates.rs).
fn template_item_list(entries: Vec<daolib_sys::ItemEntry>) -> Vec<paragon_script::TemplateItem> {
    entries
        .into_iter()
        .filter_map(|e| {
            let resref = e.template.filter(|r| !r.is_empty())?;
            Some(paragon_script::TemplateItem {
                resref: resref.to_ascii_lowercase(),
                stack: e.stack_size.map_or(1, |v| v as i32),
                slot: e.id as i32,
                set: e.set_number.map_or(-1, |v| v as i32),
                droppable: e.droppable.is_none_or(|v| v != 0),
                stealable: e.stealable.is_some_and(|v| v != 0),
            })
        })
        .collect()
}

/// An item's value (`ItemCost`, +0x5A8) as its template load computes it (0x00755430, read by lib-agent-2): the
/// template's `Cost` times materialrules' `CostMultiplier` for the material type's `Material` (1.0 where none), truncated,
/// plus itemprps' `BaseCost` times the power for each property, then for ammunition (bitm_base `Type` 7) `max(1, trunc(v *
/// 0.33))`. The runes' own values are added too in the exe; no template names a rune here. It is a per-unit value, the
/// stack no factor. A saved item keeps the value the save gave (the loader copies field 1001 as it is).
fn item_value(
    install: &daolib_sys::Index,
    cost: i32,
    material_type: i32,
    base_item: i32,
    properties: &[(i32, i32)],
) -> i32 {
    let number =
        |table: i32, row: i32, column: &str| install.worksheet_cell(table, row, column).ok().and_then(|c| c.number());
    let multiplier = number(89, material_type, "Material")
        .and_then(|m| number(159, m as i32, "CostMultiplier"))
        .unwrap_or(1.0);
    let costs: Vec<(i32, i32)> = properties
        .iter()
        .map(|&(id, power)| (number(107, id, "BaseCost").unwrap_or(0.0) as i32, power))
        .collect();
    value_of(cost, multiplier, &costs, number(6, base_item, "Type") == Some(7.0))
}

/// The arithmetic of [`item_value`]: `costs` are (BaseCost, power) of the properties.
fn value_of(cost: i32, multiplier: f64, costs: &[(i32, i32)], ammunition: bool) -> i32 {
    let mut value = (f64::from(cost) * multiplier) as i32;
    for &(base, power) in costs {
        value = value.saturating_add(base.saturating_mul(power));
    }
    if ammunition && value > 0 {
        value = ((f64::from(value) * 0.33) as i32).max(1);
    }
    value
}

#[cfg(test)]
mod item_value_tests {
    use super::value_of;

    #[test]
    fn an_items_value_follows_the_template_loads_formula() {
        // lib-agent-2's check: Cost 3000, Drakeskin x18, one property of BaseCost 2500 at power 5.
        assert_eq!(value_of(3000, 18.0, &[(2500, 5)], false), 66500);
        // 34 arrows in a save: 4000 x 0.33 = 1320; the stack is no factor. A cheap arrow is worth at least 1.
        assert_eq!(value_of(0, 1.0, &[(4000, 1)], true), 1320);
        assert_eq!(value_of(1, 1.0, &[], true), 1);
        assert_eq!(value_of(0, 1.0, &[], true), 0);
    }
}

#[cfg(test)]
mod death_loot_tests {
    use super::InstallData;

    /// GetM2DA*'s table number -1 names a table file (DAOLib dev/script_commands/actionsys.md): the treasure
    /// scripts read their item tables so (`TS_DarkspawnCreNormal`), lower case with the extension.
    /// The install's own values the fight rules read (skipped where there is no install): the difficulty table's bonuses
    /// for the party (Normal +5 attack and defence, applied to CREATURE_RANK_PLAYER alone: core_difficulty_h), and the clips
    /// the engine's animation lengths give (DAOLib COMBAT.md, "An instant effect with an animation becomes temporary"; PARTY.md,
    /// "Activating with an animation queues a Wait").
    #[test]
    fn the_installs_difficulty_and_animation_lengths() {
        use paragon_script::Data as _;
        let path = std::env::var("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                std::path::PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins")
            });
        if !path.join("bin_ship").exists() {
            return;
        }
        let cache = std::env::temp_dir().join("paragon-index");
        let index = daolib_sys::Index::build(&path, None, Some(&cache)).expect("index");
        let data = InstallData::new(&index, None);
        assert_eq!(data.m2da_float(211, "DefenseBonus", 1, ""), Some(5.0));
        assert_eq!(data.m2da_float(211, "AttackBonus", 1, ""), Some(5.0));
        // The Harrowing's demon (apr_base 27) appears over 4.1667 s (row 648); a male human's knockdown clip is 1.367 s.
        let appear = data.animation_length(27, 1, 648).expect("the demon's appear clip");
        assert!((appear - 4.1667).abs() < 0.01, "{appear}");
        let fall = data.animation_length(1, 1, 148).expect("a human's knockdown clip");
        assert!((fall - 1.367).abs() < 0.01, "{fall}");
        // The Harrowing's rage demon is knocked down for 1.166 s in the original (Eluvian, ability 90019): its own tree's clip.
        let demon_fall = data.animation_length(27, 1, 148).expect("the demon's knockdown clip");
        assert!((demon_fall - 7.0 / 6.0).abs() < 0.01, "{demon_fall}");
        // The Harrowing bear's Rage (CastAnim 2023): its cast impact is the clip's event (1.25 s in Eluvian).
        let file = index.anim_clip(9, 1, 2023).expect("the bear's rage file");
        let impact =
            crate::scripting::abilities::cast_events(&index, &file)[0].expect("the rage clip's cast impact event");
        assert!((impact - 1.25).abs() < 0.1, "{impact}");
    }

    #[test]
    fn a_table_named_by_a_script_is_its_gda_file() {
        assert_eq!(
            InstallData::file_of("TS_DarkspawnCreNormal"),
            "ts_darkspawncrenormal.gda"
        );
        assert_eq!(InstallData::file_of("ts_x.GDA"), "ts_x.gda");
    }

    #[test]
    fn a_cast_clip_that_is_the_pause_is_none() {
        use crate::scripting::abilities::CASTS;
        use crate::scripting::performer::own_clip;
        let cast = CASTS[2];
        assert_eq!(
            own_clip(cast, Some("c_rat.pause.ani".into()), Some("c_rat.pause.ani")),
            None
        );
        assert_eq!(
            own_clip(cast, Some("c_golema.ua_acast.ani".into()), Some("c_golema.dormant.ani")).as_deref(),
            Some("c_golema.ua_acast.ani")
        );
        // Another row (a swing) is kept even where it is the pause's file.
        assert_eq!(
            own_clip(100, Some("c_rat.pause.ani".into()), Some("c_rat.pause.ani")).as_deref(),
            Some("c_rat.pause.ani")
        );
        assert_eq!(own_clip(cast, None, Some("p.ani")), None);
    }
}
