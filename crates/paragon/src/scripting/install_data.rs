//! The install's data for the scripts: `InstallData`, the data tables as `GetM2DA*` reads them and the talk tables, given
//! to the script functions; a template's and a placeable's items; an appearance's body states; and an item's value.

use crate::vector::{ToCore, ToGlam};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{ItemInt, ItemText};
use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};
use paragon_core::world::World;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// What a creature's appearance says about its body: `humanoid`, what the scripts' IsHumanoid answers
/// (`ForScript_IsHumanoid`, 0x006A25A0, DAOLib dev/script_commands/item_prop.md): apr_base's `CombatModelTree` contains
/// "combat_humanoid", with its case (`CAppearance::IsCombatHumanoid` 0x0069F030). It gates the scripts' SetAttackDuration and SetAimLoopDuration (combat_h), the weapon style and the
/// draw and sheathe (DAOLib dev/ANIMATION.md). A genlock or a hurlock is one (ModelType H). The deathblow's row filter does
/// not use the appearance's ModelType: its `Partsbased` is the gore option with a non-empty `Neck_Model` and its `Appearance`
/// column apr_base's `ValidDeathBlows` (`deathblow_choice`, `Commands::DeathblowStart` 0x00745E10), so no such state is kept.
pub(crate) fn body_states(install: &daolib_sys::Index, appearance: i32) -> [(&'static str, i32); 1] {
    let text = |column: &str| {
        install
            .table_cell("apr_base.gda", appearance, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    // `CAppearance::IsCombatHumanoid` (0x0069F030), core's rule: the name searched with its case.
    let humanoid = text("CombatModelTree").is_some_and(|combat_model| {
        paragon_core::animation::trees::AppearanceTrees {
            combat_model,
            ..Default::default()
        }
        .is_combat_humanoid()
    });
    [("humanoid", i32::from(humanoid))]
}

/// The data tables as `GetM2DA*` read them: core's merged tables by their m2da_base number (a
/// group's file named, the table -1, is not read yet); and the talk tables.
pub(crate) struct InstallData<'a> {
    install: &'a daolib_sys::Index,
    talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    /// Each table's row IDs in order, as asked for (`GetM2DARowIdFromRowIndex` walks a table
    /// index by index).
    rows: RefCell<HashMap<(i32, String), Option<Rc<[i32]>>>>,
}

/// The ModuleOverrides table's rows, each (ModuleName 0xC9112DDA, the column 0x4612C7F7: the overrides the module allows),
/// as `SaveLoadProxy::RefreshHeroes` (0x006CFB60) finds the table by its name (`GdaStore::FindTableByName` 0x004E0590);
/// none where the install has no such table. Only an add-in has one: its m2da_base_<tag>.gda gives a row labelled
/// "ModuleOverrides", whose ID names the worksheet; the table is that worksheet as core merges it (`Index::Worksheet`, DAOLib
/// 0206a7e: every m2da_base file the game merges, an add-in's among them; of one ID the first file's row, the rows by ID).
#[cfg(feature = "gui")]
pub(crate) fn module_overrides(install: &daolib_sys::Index) -> Option<Vec<(String, String)>> {
    const OVERRIDES: u32 = 0x4612_C7F7;
    module_overrides_column(install, OVERRIDES)
}

/// The ModuleOverrides table's rows as (ModuleName, the tag column 0x634D845D), which `GetModuleOverrideListWithCurrent`
/// (0x0062A560) adds to a save's override list.
#[cfg(feature = "gui")]
pub(crate) fn module_override_tags(install: &daolib_sys::Index) -> Option<Vec<(String, String)>> {
    const TAG: u32 = 0x634D_845D; // the tag column read at 0x0062A560's loop
    module_overrides_column(install, TAG)
}

#[cfg(feature = "gui")]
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

/// `GdaStore::FindTableByName` (0x004E0590): the merged table whose m2da_base row has the name as its label, in any case;
/// none where no m2da_base file has such a row.
#[cfg(feature = "gui")]
pub(crate) fn worksheet_named(install: &daolib_sys::Index, name: &str) -> Option<i32> {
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

/// Functions over the world with the install's data tables and no scripts: what the host's own work
/// (a save's restore) needs to ask the game's tables.
pub fn with_install_data<T>(
    world: &mut World,
    install: &daolib_sys::Index,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> T {
    let data = InstallData::new(install, None);
    let mut functions = paragon_core::scripting::commands::Functions::new(world);
    functions.data = Some(&data);
    let answer = call(&mut functions);
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    answer
}

/// A placeable given its template's items as its load gives them (paragon_core's give_placeable_items).
/// No script runs.
pub fn give_placeable_items(world: &mut World, install: &daolib_sys::Index, placeable: u32, utp: &str) {
    let data = InstallData::new(install, None);
    let mut functions = paragon_core::scripting::commands::Functions::new(world);
    functions.data = Some(&data);
    paragon_core::game::items::give_placeable_items(&mut functions, placeable, utp);
}

/// A dead creature's lootable body bag ([`paragon_core::game::items::loot::lootable_body_bag`]) with the install's state controllers.
pub(crate) fn lootable_body_bag(world: &World, install: &daolib_sys::Index, creature: u32) -> Option<u32> {
    let data = InstallData::new(install, None);
    paragon_core::game::items::loot::lootable_body_bag(world, Some(&data), creature)
}

/// Whether a placeable's state blocks sight (its state controller's BlockVis): none where it has no
/// controller. A door's collision follows it (0x0074D350, ground.rs).
pub(crate) fn placeable_blocks(install: &daolib_sys::Index, appearance: i32, state: i32) -> Option<bool> {
    use paragon_core::world::game::Data;
    InstallData::new(install, None)
        .placeable_state(appearance, state)
        .map(|r| r[6] != 0)
}

impl<'a> InstallData<'a> {
    /// The length and the width of a prj_base row's model (`CProjectile::LoadModel` 0x007E7390).
    fn projectile_box(&self, projectile: i32) -> Option<(f32, f32)> {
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
        let model = daolib_sys::Model::parse(&self.install.read(&format!("{name}.mmh")).ok()?).ok()?;
        let mut file = model.mesh_file().trim().to_ascii_lowercase();
        if !file.ends_with(".msh") {
            file.push_str(".msh");
        }
        let mesh = daolib_sys::Mesh::parse(&self.install.read(&file).ok()?).ok()?;
        let nodes = model.nodes();
        let bounds = |chunk: &str| {
            let c = (0..mesh.chunk_count()).find(|&c| mesh.chunk_name(c).eq_ignore_ascii_case(chunk))?;
            mesh.bounds(c)
        };
        Some((model_length(&nodes, bounds), model_width(&nodes, bounds)))
    }

    pub(crate) fn new(
        install: &'a daolib_sys::Index,
        talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    ) -> Self {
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
        crate::creature::anim::read_clip(self.install, &file)
            .ok()
            .map(|clip| clip.length)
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
    /// (`declared_locals`, scripting.rs). So `SetLocalInt`/`Float`/`String`/`Object` of a name no table declares do nothing, as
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

    /// The state controller table's row count (`[table + 0x20]` of `PlaceableStateTable`), none for a type with no controller.
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        let (table, _) = crate::world::doors::controller_of(self.install, appearance)?;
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
        let patches = crate::world::doors::patches_of(self.install, appearance)?;
        patches.get(paragon_core::world::doors::patch_index(state)?).cloned()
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
        let (controller, tree) = crate::world::doors::controller_of(self.install, appearance)?;
        let animation = crate::world::doors::animation_of(self.install, &controller, from, to)?;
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
    /// drawn as, `crate::world::area::placeable_model`), its `.mmh`'s nodes in the file's order, placed by core's rule.
    fn use_points(&self, appearance: i32) -> Vec<CoreVec3> {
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
                translation: CoreVec3::from_array(node.translation),
                rotation: paragon_core::math::Quat::from_array(node.rotation),
                scale: node.scale,
            })
            .collect();
        paragon_core::world::objects::placeables::use_points_of_model(&nodes)
    }

    fn plot(&self, plot: &str) -> Option<Arc<paragon_core::world::plots::PlotData>> {
        super::plots::plot(self.install, plot)
    }

    fn ini_value(&self, section: &str, key: &str) -> Option<String> {
        crate::ui::options::game_ini_value(section, key)
    }

    fn addin_whole(&self, uid: &str) -> bool {
        self.install.whole(uid)
    }

    fn addin_count(&self) -> usize {
        self.install.addin_count() as usize
    }

    fn line_of_sight(&self, from: CoreVec3, to: CoreVec3) -> Option<bool> {
        crate::movement::ground::sight().map(|g| g.line_of_sight(from.to_array(), to.to_array()))
    }

    fn attack_line_of_sight(
        &self,
        from: CoreVec3,
        to: CoreVec3,
        ignore: u32,
        end: CoreVec3,
        mask: u32,
    ) -> Option<bool> {
        crate::movement::ground::sight()
            .map(|g| g.attack_sight(from.to_array(), to.to_array(), ignore, end.to_array(), mask))
    }

    fn room_views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.views(world, a, b))
    }

    fn rooms_seen(&self, world: &paragon_core::world::World, id: u32) -> Option<paragon_core::world::rooms::RoomMask> {
        crate::movement::ground::current().map(|g| g.rooms_seen(world, id))
    }

    fn ground_height(&self, at: CoreVec3) -> Option<f32> {
        crate::movement::ground::current().map(|g| g.height(at.to_array()))
    }

    fn free_formation_spot(&self, spot: CoreVec3, toward: CoreVec3) -> Option<CoreVec3> {
        // `SlotLocation`'s cleanup as the follow makes it: `IsFree` (`CircleClear`, CALL 0x00A46FC0 at 0x00A62AD4) then `NearestFree`.
        crate::movement::walk::current().and_then(|grid| crate::movement::follow::free_toward(&grid, spot, toward)) // CALL 0x0073E7F0 at 0x00760703
    }

    fn walk_straight(&self, from: CoreVec3, to: CoreVec3, mover: paragon_core::ai::pathfinding::Mover) -> Option<bool> {
        // `MovementPath::Direct(1, 1)` (0x00A626F0 over `CanWalkStraight` 0x00A46710): both flags set.
        crate::movement::walk::current().map(|grid| grid.direct_flagged(from, to, mover, true, true))
    }

    fn safe_search_beyond(
        &self,
        at: CoreVec3,
        min_radius: f32,
        max_radius: f32,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<paragon_core::world::placement::SafeSearch> {
        // `PartyFollow::SlotLocation`'s call (0x007607CD): reachable 1, snap 0; IsFree's radius the default mover's, as
        // `safe_spot` takes it.
        crate::movement::walk::current().map(|grid| {
            crate::movement::walk::safe_location::get_safe_location_from(
                &grid,
                at.to_array(),
                min_radius,
                max_radius,
                paragon_core::ai::pathfinding::Mover::default().stamp_radius(),
                true,
                false,
                probe,
            )
        })
    }

    fn safe_location(
        &self,
        at: CoreVec3,
        max_radius: f32,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<Option<CoreVec3>> {
        match self.safe_search(at, max_radius, probe)? {
            paragon_core::world::placement::SafeSearch::Found(spot) => Some(Some(spot)),
            paragon_core::world::placement::SafeSearch::Stopped(_)
            | paragon_core::world::placement::SafeSearch::Nothing => Some(None),
        }
    }

    fn safe_search(
        &self,
        at: CoreVec3,
        max_radius: f32,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<paragon_core::world::placement::SafeSearch> {
        // Reachable 1: the callers through here are a safe SetPosition, a jump and GETSAFELOCATION.
        crate::movement::walk::current().map(|grid| {
            crate::movement::walk::safe_location::get_safe_location(
                &grid,
                at.to_array(),
                max_radius,
                probe.half,
                true,
                probe,
            )
        })
    }

    fn snap_location(
        &self,
        at: CoreVec3,
        max_radius: f32,
        toward: Option<CoreVec2>,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<Option<CoreVec3>> {
        crate::movement::walk::current().map(|grid| {
            crate::movement::walk::safe_location::safe_spot(
                &grid,
                at.to_array(),
                max_radius,
                false,
                toward.glam(),
                probe,
            )
            .map(CoreVec3::from_array)
        })
    }

    fn location_safe(&self, at: CoreVec3, probe: &paragon_core::world::placement::SafeProbe) -> Option<bool> {
        crate::movement::walk::current()
            .map(|grid| crate::movement::walk::safe_location::is_location_safe(&grid, at.to_array(), probe))
    }

    fn capsule_overlaps(&self, feet: CoreVec3, radius: f32, height: f32, above: f32) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.overlaps_capsule(feet.to_array(), radius, height, above))
    }

    fn controllers_overlap(
        &self,
        a: paragon_core::world::placement::Placed,
        b: paragon_core::world::placement::Placed,
    ) -> Option<bool> {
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

    /// `CProjectile::LoadModel` (0x007E7390) keeps the model's bounding box's length (+0x46C) and width (+0x470), for a
    /// projectile a script fires as for an arrow: both are `CProjectile`s of a prj_base row, and `UpdateFlying`
    /// (0x007E9170) stops either by `ComputeStuckPosition` (0x007E6A80). See [`model_length`] for the box.
    fn projectile_length(&self, projectile: i32) -> Option<f32> {
        self.projectile_box(projectile).map(|(length, _)| length)
    }

    /// The model's width (+0x470, 0x007E7633), see [`model_width`].
    fn projectile_width(&self, projectile: i32) -> Option<f32> {
        self.projectile_box(projectile).map(|(_, width)| width)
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

    // Names are the interface's text: a build without it has none (the trait's default).
    #[cfg(feature = "gui")]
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

    fn m2da_columns(&self, table: i32) -> Option<i32> {
        i32::try_from(self.install.worksheet_columns(table).ok()?.len()).ok()
    }

    // -- Objects' templates (paragon-core's CreateObject; added for runtime-created objects).

    /// `Conversation::Open` (0x007EF310): a name, its `.dlg` (the name with `.dlg` added where it has none) read from the
    /// install, and the conversation's header (`Conversation::HasConvHeader` 0x007EF150).
    fn conversation_opens(&self, name: &str) -> bool {
        paragon_core::conversation::open(name, |file| self.install.read(file).ok()).is_some()
    }

    /// A `.utc`'s or `.utp`'s script, VarTable, state, abilities and conversation as an area's
    /// spawn reads them (area.rs's `template_script`), with its Tag, its appearance (a creature's
    /// Appearance Data/Appearance_Type, a placeable's Appearance) and its perception range
    /// (ranges.gda's PrimaryRange at its PerceptionClass); a creature's `humanoid`
    /// state as `body_states` gives a placed one's.
    fn object_template(&self, resref: &str) -> Option<paragon_core::world::game::ObjectTemplate> {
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
        // A placeable's BaseType, kept at its template's load in the byte +0x638 (`GetPlaceableBaseType` 0x0065EFC0).
        if !creature && let Some(base) = crate::movement::ground::base_type(self.install, appearance) {
            state.push(("base_type", base));
        }
        if creature && appearance > 0 {
            state.extend(body_states(self.install, appearance));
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

    /// A store's `.utm`: its values and stock (area.rs reads it; paragon-core's store.rs makes the store from it).
    fn store_template(&self, resref: &str) -> Option<paragon_core::game::store::StoreTemplate> {
        crate::world::area::store_template(self.install, resref)
    }

    // -- Items' templates (paragon-core's items.rs).

    /// An item's `.uti`: its base item, material type, stack, tag, cost, flags, ability, script
    /// and VarTable (its name, a LocString, not read yet).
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
            locals: crate::world::area::template_script(self.install, &name)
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
/// A projectile model's length, what `CProjectile::LoadModel` (0x007E7390) keeps at +0x46C: the distance between two
/// corners of the model's bounding box that differ along Y (`Object::GetWorldBoundingBoxCorners`, 0x00543010, the object's
/// slot 0xB0: corner 0 the box's most, corner 1 its x most, y least, z most), so the box's extent along Y, the axis a
/// projectile flies along, at the object's scale of 1. The box is `Object::ComputeBoundsFromMeshNodes` (0x00549140, cached
/// by `Object::GetBounds` 0x00549B80): the union over the mesh nodes of each chunk's stored box (`MeshChunk::GetBounds`
/// 0x0057E640, the file's, not the vertices') moved by the node's place (the translation of its composed transform,
/// the object's own taken off; not its rotation or scale), and of a model with no mesh node that has a box, zero (the
/// out-parameters' initial 0). `bounds_of` gives a chunk's box by its name. The corners read the object's cached box
/// (+0x13C min, +0x14C max) without computing it (`GetWorldBoundingBoxCorners` 0x00543010); the cache holds the constructor's
/// empty box (0x0054FB5F) until `GetBounds` (0x00549B80, its only writer, 0x00549C0C) runs, and its only caller is the shadow
/// casters' cull (`CShadowCasterCuller::TestObject` 0x00A24E57, slot 0x14 of the object's second vtable). INFERRED (#169): that the cache is filled when
/// `LoadModel` reads it (the arrow's measured stop depth, 0.68 to 0.46 m, says it is: a model copied from one the cull has
/// measured would carry its box) and the object's orientation at
/// that moment is the identity (a projectile is placed before it turns).
fn model_length(nodes: &[daolib_sys::Node], bounds_of: impl Fn(&str) -> Option<([f32; 3], [f32; 3])>) -> f32 {
    model_extent(nodes, bounds_of, LENGTH_AXIS)
}

/// A projectile model's width, what `CProjectile::LoadModel` keeps at +0x470 (0x007E7633): the distance between corner 1 and
/// corner 2 of the same box (`GetWorldBoundingBoxCorners` 0x00543010: corner 1 the box's x most, y least, z most, corner 2 its
/// x least, y least, z most), the box's extent along X, across the flight. See [`model_length`] for the box.
fn model_width(nodes: &[daolib_sys::Node], bounds_of: impl Fn(&str) -> Option<([f32; 3], [f32; 3])>) -> f32 {
    model_extent(nodes, bounds_of, WIDTH_AXIS)
}

/// The axes of `LoadModel`'s two box differences: the length's corners (0 and 1) differ in y, the width's (1 and 2) in x.
const LENGTH_AXIS: usize = 1;
const WIDTH_AXIS: usize = 0;

fn model_extent(
    nodes: &[daolib_sys::Node],
    bounds_of: impl Fn(&str) -> Option<([f32; 3], [f32; 3])>,
    axis: usize,
) -> f32 {
    let mut places: Vec<Mat4> = Vec::with_capacity(nodes.len());
    let mut boxes: Vec<paragon_core::rendering::scene_object::NodeBox> = Vec::new();
    for node in nodes {
        let local = Mat4::from_scale_rotation_translation(
            Vec3::splat(node.scale),
            Quat::from_xyzw(node.rotation[0], node.rotation[1], node.rotation[2], node.rotation[3]).normalize(),
            Vec3::from_array(node.translation),
        );
        let place = node
            .parent
            .and_then(|p| places.get(p).copied())
            .unwrap_or(Mat4::IDENTITY)
            * local;
        places.push(place);
        // Only a mesh node takes part (its slot 0x1C answers 1, 0x0054927D); one with no box is passed over.
        if let Some(mesh) = node.mesh.as_ref() {
            boxes.push(paragon_core::rendering::scene_object::NodeBox {
                bounds: bounds_of(&mesh.chunk)
                    .map(|(low, high)| (CoreVec3::from_array(low), CoreVec3::from_array(high))),
                world_translation: place.w_axis.truncate().core(),
            });
        }
    }
    // The model's own frame: the object's place is its origin.
    let (low, high) = paragon_core::rendering::scene_object::bounds_from_mesh_nodes(CoreVec3::ZERO, &boxes);
    high.to_array()[axis] - low.to_array()[axis]
}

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

#[cfg(test)]
mod model_length_tests {
    use super::{model_length, model_width};

    fn node(parent: Option<usize>, at: [f32; 3], chunk: Option<&str>) -> daolib_sys::Node {
        daolib_sys::Node {
            name: String::new(),
            kind: String::new(),
            parent,
            translation: at,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone: None,
            mesh: chunk.map(|c| daolib_sys::MeshRef {
                chunk: c.to_owned(),
                material: String::new(),
                part: String::new(),
                bones_used: Vec::new(),
                cut_away: false,
                use_variation_tint: false,
                casts_shadow: false,
            }),
            trail: None,
        }
    }

    /// An arrow embeds by a part of what `LoadModel` keeps as its length (`ComputeStuckPosition` 0x007E6A80), the box of
    /// its chunks along the way it flies (Y): the chunk's stored box, wherever its vertices lie in it, and a mesh node
    /// moved off its parent's origin moves its box. A node that draws nothing adds nothing; a model with no box is 0.
    #[test]
    fn a_projectiles_length_is_its_boxs_extent_along_y() {
        let shaft = ([-0.02, -0.5, -0.02], [0.02, 0.4, 0.02]);
        let head = ([-0.05, -0.1, -0.05], [0.05, 0.1, 0.05]);
        let boxes = |c: &str| match c {
            "shaft" => Some(shaft),
            "head" => Some(head),
            _ => None,
        };
        let one = [node(None, [0.0; 3], Some("shaft"))];
        assert!((model_length(&one, boxes) - 0.9).abs() < 1e-6);
        // A head 0.6 along from the shaft's node reaches past the shaft's end: the union, from -0.5 to 0.7.
        let two = [
            node(None, [0.0; 3], Some("shaft")),
            node(Some(0), [0.0, 0.6, 0.0], Some("head")),
            node(Some(0), [0.0, 9.0, 0.0], None),
        ];
        assert!((model_length(&two, boxes) - 1.2).abs() < 1e-6);
        assert_eq!(model_length(&[node(None, [0.0; 3], Some("unknown"))], boxes), 0.0);
        assert_eq!(model_length(&[], boxes), 0.0);
    }

    /// Fixture: a shaft chunk's stored box, low and high corners.
    const SHAFT: ([f32; 3], [f32; 3]) = ([-0.02, -0.5, -0.02], [0.02, 0.4, 0.02]);
    /// Fixture: a fin chunk's stored box.
    const FIN: ([f32; 3], [f32; 3]) = ([-0.3, -0.1, -0.05], [0.3, 0.1, 0.05]);
    /// Fixture: how far out along x the fin's node sits, m.
    const FIN_OUT: f32 = 0.5;
    /// Fixture: the tolerance of the sums compared, m.
    const EPSILON: f32 = 1e-6;

    /// `LoadModel` (0x007E7390) keeps the distance of corners 1 and 2 of the same box at +0x470 (0x007E7633): corner 1 the
    /// box's x most, corner 2 its x least, both y least and z most (`GetWorldBoundingBoxCorners` 0x00543010), so its extent
    /// along X, moved by a node's place as the length is.
    #[test]
    fn a_projectiles_width_is_its_boxs_extent_along_x() {
        let (shaft, fin) = (SHAFT, FIN);
        let boxes = |c: &str| match c {
            "shaft" => Some(shaft),
            "fin" => Some(fin),
            _ => None,
        };
        let one = [node(None, [0.0; 3], Some("shaft"))];
        assert!((model_width(&one, boxes) - (SHAFT.1[0] - SHAFT.0[0])).abs() < EPSILON);
        // A fin out along x from the shaft's node: the union, from the shaft's low edge to the fin's high edge moved out.
        let two = [
            node(None, [0.0; 3], Some("shaft")),
            node(Some(0), [FIN_OUT, 0.0, 0.0], Some("fin")),
        ];
        assert!((model_width(&two, boxes) - (FIN.1[0] + FIN_OUT - SHAFT.0[0])).abs() < EPSILON);
        assert_eq!(model_width(&[], boxes), 0.0);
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
        use paragon_core::world::game::Data as _;
        let Some(index) = crate::test_support::install() else {
            return;
        };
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

    /// The arrow's embedding in vanilla was measured at 0.6845 m (roll 0) to 0.4584 m (roll 99): 0.75 and 0.5 of a model
    /// length of 0.9126 m, the box of its chunks along Y (`LoadModel` 0x007E7390). The value is the point.
    #[test]
    fn the_arrows_length_is_what_vanilla_embeds_it_by() {
        use paragon_core::world::game::Data as _;
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let arrow = InstallData::new(&index, None)
            .projectile_length(1)
            .expect("prj_base row 1's model");
        assert!((arrow - 0.9126).abs() < 1e-3, "{arrow}");
    }

    #[test]
    fn a_table_named_by_a_script_is_its_gda_file() {
        assert_eq!(
            InstallData::file_of("TS_DarkspawnCreNormal"),
            "ts_darkspawncrenormal.gda"
        );
        assert_eq!(InstallData::file_of("ts_x.GDA"), "ts_x.gda");
    }
}
