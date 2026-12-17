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
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

mod module_overrides;
mod placeables;
mod table_lookup;
mod templates;

pub use module_overrides::{module_override_tags, module_overrides, worksheet_named};

/// Cached model metadata for a `prj_base` projectile row: whether its `.mmh` loads (`AnimBase::LoadModel` 0x00A5CEB0)
/// and, when its `.msh` also loads, its `(length, width)` bounding-box extents along Y and X
/// (`CProjectile::LoadModel` 0x007E7390).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileModel {
    pub loads: bool,
    pub length_and_width: Option<(f32, f32)>,
}

pub(crate) type RowSlots<T> = Mutex<HashMap<i32, Arc<OnceLock<T>>>>;

/// Share one slot per row, releasing the map lock before the caller loads the row.
pub(crate) fn row_slot<T>(slots: &RowSlots<T>, id: i32) -> Arc<OnceLock<T>> {
    slots
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .entry(id)
        .or_default()
        .clone()
}

#[derive(Default)]
struct ProjectileModelCache(RowSlots<Option<ProjectileModel>>);

/// The data tables as `GetM2DA*` read them: core's merged tables by their m2da_base number, or for the table -1 the
/// table file named; and the talk tables.
pub struct InstallData<'a> {
    install: &'a paragon_assets::Index,
    tables: Arc<paragon_assets::GdaTables>,
    talks: Option<&'a Talks>,
}

impl<'a> InstallData<'a> {
    pub fn new(install: &'a paragon_assets::Index, talks: Option<&'a Talks>) -> Self {
        Self {
            install,
            tables: paragon_assets::GdaTables::of(install),
            talks,
        }
    }

    /// Cached model load status and `(length, width)` bounding-box extents for a `prj_base` row.
    pub fn projectile_model(&self, projectile: i32) -> Option<ProjectileModel> {
        projectile_model_in(self.install, &self.tables, projectile)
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
            for id in self.install.file_rows(&file).unwrap_or_default() {
                if rows.iter().any(|r| r.0 == id) {
                    continue;
                }
                let text = |column| self.install.file_cell(&file, id, column).ok().and_then(Cell::into_text);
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
        placeables::placeable_state(self.install, &self.tables, appearance, state)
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
        crate::placeable_types::patches_of(self.install, appearance)?
            .get(index)
            .cloned()
    }

    /// The groups mask of a placeable type's model as `CCPlaceable::AddToScene` (0x0074F7A0) takes it
    /// ([`crate::placeable_types::groups_mask`]).
    fn placeable_groups_mask(&self, appearance: i32) -> Option<u32> {
        crate::placeable_types::groups_mask(self.install, appearance)
    }

    fn placeable_animation_length(&self, appearance: i32, row: i32) -> Option<f32> {
        let mut tree = crate::placeable_types::blend_tree_of(self.install, appearance)?;
        if !tree.ends_with(".anb") {
            tree.push_str(".anb");
        }
        let file = self.install.anim_clip_in_tree(&tree, row)?;
        Some(crate::animation_clips::read_clip(self.install, &file).ok()?.length)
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

    fn prc(&self) -> Option<Arc<paragon_core::app::add_ins::Prc>> {
        Some(crate::add_ins::prc(self.install))
    }

    /// apr_base's `DecayBehaviour` (0x006A3A80): 0 and 3 decay, 1 and 2 never.
    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        tables::worksheet_cell_in(
            &self.tables,
            self.install,
            paragon_core::tables::apr_base::ID,
            appearance,
            gda::hash("DecayBehaviour"),
        )?
        .number()
        .map(|n| n as i32)
    }

    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.script_table(table, file)?
            .cell(&self.tables, self.install, row, column)?
            .number()
            .map(|n| n as i32)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.script_table(table, file)?
            .cell(&self.tables, self.install, row, column)?
            .number()
            .map(|n| n as f32)
    }

    /// How a number cell is kept, for the scripts' reads at another type (core's `tables::by_script`): in a merged
    /// table a float or not (`M2DA::GetCellTypeByIndices` tells a float apart from every other number, the ints and the
    /// one-byte bools together); in a table file named by a script, by its column's type there, a float, a 32-bit int,
    /// or neither, which is not said. A cell that is not there, or is text, is no float.
    fn m2da_cell_is_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<bool> {
        self.script_table(table, file)?.cell_is_float(
            &self.tables,
            self.install,
            row,
            paragon_formats::gda::hash(column),
        )
    }

    fn m2da_cell_is_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<bool> {
        Some(tables::worksheet_cell_is_float_in(
            &self.tables,
            self.install,
            table,
            row,
            column_hash as u32,
        ))
    }

    /// A projectile model's length (+0x46C in `CProjectile::LoadModel` 0x007E7390), cached per install.
    fn projectile_length(&self, projectile: i32) -> Option<f32> {
        self.projectile_model(projectile)
            .and_then(|model| model.length_and_width)
            .map(|(length, _)| length)
    }

    /// A projectile model's width (+0x470 in `CProjectile::LoadModel` 0x007E7390), cached per install.
    fn projectile_width(&self, projectile: i32) -> Option<f32> {
        self.projectile_model(projectile)
            .and_then(|model| model.length_and_width)
            .map(|(_, width)| width)
    }

    /// Whether the row's model loads: `AnimBase::LoadModel` (0x00A5CEB0, the CALL in `CProjectile::LoadModel` before
    /// its branch at 0x007E746D) reads the ModelName's `.mmh`, cached per install alongside its box extents.
    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        self.projectile_model(projectile).map(|model| model.loads)
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.script_table(table, file)?
            .cell(&self.tables, self.install, row, column)?
            .into_text()
    }

    fn string(&self, id: i32) -> Option<String> {
        self.talks?.string(u32::try_from(id).ok()?)
    }

    fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
        i32::try_from(self.script_table(table, file)?.row_count(&self.tables, self.install)?).ok()
    }

    fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
        self.script_table(table, file)?
            .row_id(&self.tables, self.install, usize::try_from(index).ok()?)
    }

    /// The row is the row's ID, as `GetM2DAInt`'s is, whatever script.ldf says ("the 0 based index
    /// of the row"): the command calls the same getter of the table (its slot 10, 0x00654700 as
    /// 0x006544F0), and ai_main_h_2 asks the AI packages' tactics 1 to `GetM2DARows`.
    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        tables::worksheet_cell_in(&self.tables, self.install, table, row, column_hash as u32)?
            .number()
            .map(|n| n as i32)
    }

    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        tables::worksheet_cell_in(&self.tables, self.install, table, row, column_hash as u32)?
            .number()
            .map(|n| n as f32)
    }

    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        tables::worksheet_cell_in(&self.tables, self.install, table, row, column_hash as u32)?.into_text()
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

    /// The cut read from the install as `CutscenePlayer::CutscenePlayer` (0x007E26E0) reads it: `<stem>.cut`, its
    /// header (core's `loads`, asked here of the header alone), then the file parsed for its area-required byte.
    fn cutscene_area_required(&self, name: &str) -> Option<bool> {
        let stem = name.strip_suffix(".cut").unwrap_or(name);
        let bytes = self.install.read(&format!("{stem}.cut")).ok()?;
        if !paragon_core::conversation::cutscene::cutscene_player::loads(Some(&bytes), || true, true) {
            return None;
        }
        paragon_formats::cutscene::Cutscene::parse(&bytes)
            .ok()
            .map(|cut| cut.area_required)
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

/// Cached model load status and `(length, width)` bounding-box extents for a `prj_base` row.
pub fn projectile_model(install: &paragon_assets::Index, projectile: i32) -> Option<ProjectileModel> {
    let tables = paragon_assets::GdaTables::of(install);
    projectile_model_in(install, &tables, projectile)
}

fn projectile_model_in(
    install: &paragon_assets::Index,
    tables: &paragon_assets::GdaTables,
    projectile: i32,
) -> Option<ProjectileModel> {
    let cache = install.kept(ProjectileModelCache::default);
    let slot = row_slot(&cache.0, projectile);
    *slot.get_or_init(|| {
        let name = tables::worksheet_cell_in(
            tables,
            install,
            paragon_core::game::combat::ability::TABLE_PROJECTILES,
            projectile,
            gda::hash("ModelName"),
        )?
        .into_text()?;
        let name = tables::ascii_lowercase(name.trim());
        let Ok(bytes) = install.read(&format!("{name}.mmh")) else {
            return Some(ProjectileModel {
                loads: false,
                length_and_width: None,
            });
        };
        let Ok(model) = paragon_assets::Model::parse(&bytes) else {
            return Some(ProjectileModel {
                loads: false,
                length_and_width: None,
            });
        };
        let mut mesh_file = model.mesh_file().trim().to_ascii_lowercase();
        if !mesh_file.ends_with(".msh") {
            mesh_file.push_str(".msh");
        }
        let length_and_width = install
            .read(&mesh_file)
            .ok()
            .and_then(|mesh_bytes| paragon_assets::Mesh::parse(&mesh_bytes).ok())
            .map(|mesh| {
                let nodes = model.nodes();
                model_length_and_width(&nodes, |chunk| {
                    let c = (0..mesh.chunk_count()).find(|&c| mesh.chunk_name(c).eq_ignore_ascii_case(chunk))?;
                    mesh.bounds(c)
                })
            });
        Some(ProjectileModel {
            loads: true,
            length_and_width,
        })
    })
}

/// A projectile model's `(length, width)` extents along Y and X from its mesh chunks' stored bounding boxes
/// (`CProjectile::LoadModel` 0x007E7390; `Object::ComputeBoundsFromMeshNodes` 0x00549140).
fn model_length_and_width(
    nodes: &[paragon_assets::Node],
    bounds_of: impl Fn(&str) -> Option<([f32; 3], [f32; 3])>,
) -> (f32, f32) {
    let mut places: Vec<glam::Mat4> = Vec::with_capacity(nodes.len());
    let mut boxes: Vec<paragon_core::rendering::scene_object::NodeBox> = Vec::new();
    for node in nodes {
        let local = glam::Mat4::from_scale_rotation_translation(
            glam::Vec3::splat(node.scale),
            glam::Quat::from_xyzw(node.rotation[0], node.rotation[1], node.rotation[2], node.rotation[3]).normalize(),
            glam::Vec3::from_array(node.translation),
        );
        let place = node
            .parent
            .and_then(|p| places.get(p).copied())
            .unwrap_or(glam::Mat4::IDENTITY)
            * local;
        places.push(place);
        if let Some(mesh) = node.mesh.as_ref() {
            boxes.push(paragon_core::rendering::scene_object::NodeBox {
                bounds: bounds_of(&mesh.chunk).map(|(low, high)| (Vec3::from_array(low), Vec3::from_array(high))),
                world_translation: Vec3::from_array(place.w_axis.truncate().to_array()),
            });
        }
    }
    let (low, high) = paragon_core::rendering::scene_object::bounds_from_mesh_nodes(Vec3::ZERO, &boxes);
    let (low, high) = (low.to_array(), high.to_array());
    (high[1] - low[1], high[0] - low[0])
}

/// Whether an appearance is a humanoid's, what the scripts' IsHumanoid answers (`ForScript_IsHumanoid`, 0x006A25A0,
/// DAOLib dev/script_commands/item_prop.md): apr_base's `CombatModelTree` contains "combat_humanoid", with its case
/// (`CAppearance::IsCombatHumanoid` 0x0069F030). The exe asks the appearance each time and keeps no such state on the
/// creature.
pub fn is_combat_humanoid(install: &paragon_assets::Index, appearance: i32) -> bool {
    // `CAppearance::IsCombatHumanoid` (0x0069F030), core's rule: the name searched with its case.
    install
        .worksheet_cell(paragon_core::tables::apr_base::ID, appearance, "CombatModelTree")
        .ok()
        .and_then(Cell::into_text)
        .is_some_and(|combat_model| {
            paragon_core::animation::trees::AppearanceTrees {
                combat_model,
                ..Default::default()
            }
            .is_combat_humanoid()
        })
}

#[cfg(test)]
mod tests {
    use super::{RowSlots, model_length_and_width, row_slot};

    #[test]
    fn proof_prc_script_parts_require_id_in_column_zero() {
        // CSAreaList::CollectPRCScripts (0x006FBA00) merges PRCSCR_ via M2DA::MergePart
        // (0x004ECA10). A part with ID in the second column contributes no rows.
        use paragon_core::world::game::Data;
        use paragon_formats::gda;
        use paragon_formats::gff4::{LIST, Type};
        use paragon_formats::gff4_writer::{FieldSpec as F, Writer};

        let mut w = Writer::new("G2DA", "V0.2");
        let cols = w.add_template("colm", &[F::scalar(10001, Type::U32)]);
        let row_fields = [
            F::scalar(10005, Type::String),
            F::scalar(10006, Type::S32),
            F::scalar(10007, Type::String),
        ];
        let rows = w.add_template("rows", &row_fields);
        let root = w.root("gtop", &[F::of_struct(10002, cols, LIST), F::of_struct(10003, rows, LIST)]);
        let columns = w.structs(root, 10002, 3);
        w.u32(columns[0], 10001, gda::hash("AreaListName"));
        w.u32(columns[1], 10001, gda::ID);
        w.u32(columns[2], 10001, gda::hash("Script"));
        let row = w.structs(root, 10003, 1)[0];
        w.string(row, 10005, "any");
        w.i32(row, 10006, 12);
        w.string(row, 10007, "grant_reward");
        let game = std::env::temp_dir().join("proof_prcscr");
        let index = paragon_assets::Index::build(&game, None, None).unwrap();
        index.add_virtual_file("test", "prcscr_extra.gda", w.save());
        let scripts = super::InstallData::new(&index, None).list_scripts();
        assert!(scripts.is_empty(), "unexpected PRC scripts {scripts:?}");
    }

    #[test]
    fn proof_uti_uses_the_objects_event_script() {
        // CCItem::ReadFields (0x007572D0) calls CCObject::ReadFields (0x0069AAD0).
        // Only the nonempty EventScript ResRef sets the object's event script.
        let mut uti = b"UTI V3.2".to_vec();
        let words: &[u32] = &[
            56, 1, 68, 3, 104, 3, 152, 12, 164, 12, 176, 0, // sections
            u32::MAX, 0, 3, 5, 0, 27, 11, 1, 0, 11, 2, 6, // root and fields
        ];
        uti.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        for label in ["BaseItem", "EventScript", "Script"] {
            uti.extend(label.bytes().chain(std::iter::repeat(0)).take(16));
        }
        uti.extend_from_slice(b"\x05event\x05other");
        uti.extend([0u32, 1, 2].into_iter().flat_map(u32::to_le_bytes));
        let game = std::env::temp_dir().join("proof_uti_event");
        let index = paragon_assets::Index::build(&game, None, None).unwrap();
        index.add_virtual_file("test", "probe.uti", uti);
        let t = super::templates::item_template(&index, "probe").unwrap();
        assert_eq!(t.script, "event");
    }

    #[test]
    fn proof_missing_item_cannot_come_from_another_campaign() {
        // CCItem::LoadTemplate (0x00755820) returns 0 on a resource miss. LoadModuleResources
        // (0x005FCE80) mounts the current campaign and unloads the previous campaign.
        let game = std::env::temp_dir().join(format!("proof_campaign_item_{}", std::process::id()));
        let other = game.join("modules/other/data");
        std::fs::create_dir_all(&other).unwrap();
        let mut uti = b"UTI V3.2".to_vec();
        let words: &[u32] = &[56, 1, 68, 1, 80, 1, 96, 0, 96, 0, 96, 0, u32::MAX, 0, 1, 5, 0, 27];
        uti.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        uti.extend_from_slice(b"BaseItem");
        uti.resize(96, 0);
        std::fs::write(other.join("probe.uti"), uti).unwrap();
        let index = paragon_assets::Index::build_for_campaign(&game, None, None, "Single Player").unwrap();
        let found = super::templates::item_template(&index, "probe");
        std::fs::remove_dir_all(game).unwrap();
        assert_eq!(found.map(|t| t.base_item), None);
    }

    #[test]
    fn proof_uti_load_template_accepts_gff4_placement() {
        // CCItem::LoadTemplate (0x00755820) dispatches valid GFF4 to LoadPlacementFromStruct
        // (0x007545F0). Base 27 exists in worksheet 6 and the placement supplies stack and variation.
        use paragon_formats::gff4::Type;
        use paragon_formats::gff4_writer::{FieldSpec, Writer};

        let mut writer = Writer::new("UTI ", "V0.1");
        let fields = [
            FieldSpec::scalar(1000, Type::U32),
            FieldSpec::scalar(1002, Type::U32),
            FieldSpec::scalar(1007, Type::U8),
        ];
        let root = writer.root("ITEM", &fields);
        writer.u32(root, 1000, 27);
        writer.u32(root, 1002, 7);
        writer.u8(root, 1007, 2);
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let index = paragon_assets::Index::build(&game, None, None).unwrap();
        assert!(crate::tables::Tables::worksheet_row(&index, 6, 27).is_ok());
        index.add_virtual_file("test", "probe.uti", writer.save());
        let found = super::templates::item_template(&index, "probe");
        assert_eq!(found.map(|t| (t.base_item, t.stack, t.variation)), Some((27, 7, 2)));
    }

    #[test]
    fn proof_uti_read_fields_preserves_stack_and_on_hit() {
        // CCItem::ReadFields (0x007572D0) reads StackSize and appends the on-hit pair
        // after PropertiesList, including when the list exists but has zero entries.
        use paragon_core::game::items::ItemData;

        let mut uti = b"UTI V3.2".to_vec();
        let words: &[u32] = &[
            56, 1, 68, 5, 128, 5, 208, 0, 208, 20, 228, 4, // section offsets and lengths
            u32::MAX, 0, 5, // root
            5, 0, 27, 5, 1, 7, 5, 2, 4001, 5, 3, 4, 15, 4, 0, // fields
        ];
        uti.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        for label in ["BaseItem", "StackSize", "OnHitEffectID", "OnHitPower", "PropertiesList"] {
            uti.extend(label.bytes().chain(std::iter::repeat(0)).take(16));
        }
        uti.extend([0u32, 1, 2, 3, 4, 0].into_iter().flat_map(u32::to_le_bytes));
        let game = std::env::temp_dir().join("proof_uti_fields");
        let index = paragon_assets::Index::build(&game, None, None).unwrap();
        index.add_virtual_file("test", "probe.uti", uti);
        let template = super::templates::item_template(&index, "probe").unwrap();
        let item = ItemData::of(&template);
        assert_eq!((item.stack, item.props.properties, item.props.powers), (7, vec![4001], vec![4]));
    }

    #[test]
    fn concurrent_lookups_initialize_each_row_once_even_when_missing() {
        use std::sync::{
            Barrier,
            atomic::{AtomicUsize, Ordering},
        };

        let slots = RowSlots::default();
        let loads = AtomicUsize::new(0);
        let start = Barrier::new(4);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    start.wait();
                    let slot = row_slot(&slots, 1);
                    let result = slot.get_or_init(|| {
                        loads.fetch_add(1, Ordering::Relaxed);
                        None
                    });
                    assert_eq!(*result, None);
                });
            }
        });
        assert_eq!(loads.load(Ordering::Relaxed), 1);
        assert_eq!(*row_slot(&slots, 2).get_or_init(|| Some(0)), Some(0));
        assert_eq!(*row_slot(&slots, 1).get_or_init(|| Some(1)), None);
    }

    #[test]
    fn overlay_changes_discard_cached_projectile_misses() {
        use super::{ProjectileModelCache, projectile_model};

        let game = std::env::temp_dir().join(format!("paragon-projectiles-{}", std::process::id()));
        let index = paragon_assets::Index::build(&game, None, None).unwrap();
        let slot = || row_slot(&index.kept(ProjectileModelCache::default).0, 7);
        assert_eq!(projectile_model(&index, 7), None);
        assert_eq!(slot().get(), Some(&None));
        index.add_virtual_file("mod", "prj_base.gda", Vec::new());
        assert!(slot().get().is_none());
        assert_eq!(projectile_model(&index, 7), None);
        assert_eq!(slot().get(), Some(&None));
        assert!(index.remove_virtual_file("mod", "prj_base.gda"));
        assert!(slot().get().is_none());
    }

    fn node(parent: Option<usize>, at: [f32; 3], chunk: Option<&str>) -> paragon_assets::Node {
        paragon_assets::Node {
            name: String::new(),
            kind: paragon_assets::NodeKind::Node,
            parent,
            translation: at,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone: None,
            crust_hook: None,
            mesh: chunk.map(|c| paragon_assets::MeshRef {
                chunk: c.to_owned(),
                material: String::new(),
                part: String::new(),
                bones_used: Vec::new(),
                cut_away: false,
                use_variation_tint: false,
                casts_shadow: false,
                is_vfx_mesh: false,
            }),
            trail: None,
        }
    }

    #[test]
    fn model_length_and_width_computes_y_and_x_extents_once() {
        let shaft = ([-0.02, -0.5, -0.02], [0.02, 0.4, 0.02]);
        let head = ([-0.3, -0.1, -0.05], [0.3, 0.1, 0.05]);
        let boxes = |c: &str| match c {
            "shaft" => Some(shaft),
            "head" => Some(head),
            _ => None,
        };
        let nodes = [
            node(None, [0.0; 3], Some("shaft")),
            node(Some(0), [0.5, 0.6, 0.0], Some("head")),
        ];
        let (length, width) = model_length_and_width(&nodes, boxes);
        assert!((length - 1.2).abs() < 1e-6, "length={length}");
        assert!((width - (0.3 + 0.5 - (-0.02))).abs() < 1e-6, "width={width}");
        assert_eq!(model_length_and_width(&[], boxes), (0.0, 0.0));
    }
}
