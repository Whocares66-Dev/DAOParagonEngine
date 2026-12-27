//! A creature's animation clips by its trees, and its models as the engine assembles them: DAOLib's `anb::ClipOf` over
//! the trees apr_base names and `character::Resolve` over its template and items, read over `paragon_formats`.

use crate::{Index, Result, profile};
use paragon_formats::character::{self, Item};
use paragon_formats::{anb, gda, gff3, m2da};
use std::borrow::Cow;
use std::collections::{HashMap, hash_map::Entry};
use std::sync::{Arc, Mutex, PoisonError};

// The merged tables by their numbers in m2da_base: the animations (anim_base and its kin), apr_base, bitm_base.
const ANIMATIONS: i32 = 0;
const APPEARANCES: i32 = 2;
const ITEMS: i32 = 6;

/// The apr_base tree columns a creature's own rows are found in ([`tree_columns`]): the seven `BuildModel`
/// (0x006BDC70) loads less its `OverrideTree`.
const TREE_SLOTS: usize = 6;

/// The animation trees read of one install, kept on it ([`Index::kept`]): each by its file's name in lower case, none
/// where there is none or it is no tree.
#[derive(Default)]
struct Trees(Mutex<HashMap<String, Option<Arc<anb::Tree>>>>);

/// An animation tree by its file's name (any case), kept on the index once read; none where there is none. A read that
/// fails is asked for again, not kept as absent.
fn tree_named(index: &Index, name: &str) -> Option<Arc<anb::Tree>> {
    let name = if name.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(name.to_ascii_lowercase())
    } else {
        Cow::Borrowed(name)
    };
    let trees = index.kept(Trees::default);
    if let Some(found) = trees
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(name.as_ref())
    {
        return found.clone();
    }
    let bytes = if index.has(&name) {
        Some(index.read(&name).ok()?)
    } else {
        None
    };
    let slot = bytes.and_then(|bytes| anb::read(&bytes).ok()).map(Arc::new);
    trees
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(name.into_owned())
        .or_insert(slot)
        .clone()
}

/// A row of a merged table by its ID (core's `m2da::Taken`).
fn taken(table: &m2da::Merged, id: i64) -> Option<usize> {
    table.find_row(i32::try_from(id).ok()?)
}

/// A cell of a merged table's row by its column's name (core's `m2da::CellOf`).
fn cell_of(table: &m2da::Merged, row: usize, column: &str) -> Option<gda::Cell> {
    table.cell(row, table.find_column(gda::hash(column))?)
}

/// A text cell of a merged table's row by its ID; empty for none (the shim's `MergedText`).
fn merged_text(table: &m2da::Merged, row: i64, column: &str) -> String {
    match taken(table, row).and_then(|row| cell_of(table, row, column)) {
        Some(gda::Cell::Text(text)) => text,
        _ => String::new(),
    }
}

/// The node of an animation's row in the first of some trees that has its AnimName (core's `anb::ClipOf` without
/// replacements); none where the row is missing or no tree has the node.
fn clip_of<'t>(
    animations: &m2da::Merged,
    animation: i64,
    trees: &'t [Option<Arc<anb::Tree>>],
) -> Option<&'t anb::Node> {
    let row = taken(animations, animation)?;
    let Some(gda::Cell::Text(name)) = cell_of(animations, row, "AnimName") else {
        return None;
    };
    trees.iter().flatten().find_map(|tree| tree.find(&name))
}

/// The clip `CCObject::Play` (0x0069B3D0) shows for a row asked of a creature: the row's own node in its trees
/// (`HasAnimation` 0x00694E70), else, once, its Replacement's (`GetAnimReplacement` 0x005CA6E0, the row masked to 16
/// bits first) where the trees have that; the replacement's own Replacement is not followed. `own` stops at the first.
fn play_clip_of<'t>(
    animations: &m2da::Merged,
    animation: i64,
    trees: &'t [Option<Arc<anb::Tree>>],
    own: bool,
) -> Option<&'t anb::Node> {
    if let Some(node) = clip_of(animations, animation, trees) {
        return Some(node);
    }
    if own {
        return None;
    }
    let row = taken(animations, animation & 0xffff)?;
    match cell_of(animations, row, "Replacement") {
        Some(gda::Cell::Int(replacement)) if replacement != 0 => clip_of(animations, replacement, trees),
        _ => None,
    }
}

/// The apr_base columns whose trees a creature's own rows are found in, in the order they are looked in (provisional,
/// as the shim had it), the combat trees first where `combat`. The row's seventh tree column, `OverrideTree`, is not
/// among them: `BuildModel` (0x006BDC70) loads it marked as an override tree (`LoadAppearanceTree` 0x006A1470 adds it
/// with flags 0x1F, `AnimBase::AddTree` 0x00A61B10 keeping bit 4), and `AnimBase::FindTreeNameForClip` (0x00A5E730)
/// passes over a tree so marked when it finds a row's clip. It is the tree the creature lends the one it holds in a
/// sync animation (`GetSyncTreeName` 0x006A51C0, an ogre's `*_humovr.anb` of humanoid clips), read by its name where
/// it is lent. `OverrideTree` is also omitted from effect-length lookup: vanilla `GetNodeById` includes it, but only
/// monster effects 1028/1042 appear in override trees and their victims are always humanoids (and 1042 is permanent).
const fn tree_columns(combat: bool) -> [&'static str; TREE_SLOTS] {
    if combat {
        [
            "CombatModelTree",
            "CombatMoveTree",
            "ModelTree",
            "MovementTree",
            "OverlayTree",
            "AmbientOverride",
        ]
    } else {
        [
            "AmbientOverride",
            "ModelTree",
            "MovementTree",
            "OverlayTree",
            "CombatModelTree",
            "CombatMoveTree",
        ]
    }
}

/// The trees of an appearance's row as a creature plays from them ([`tree_columns`]); a female's own tree in place of
/// one where there is one.
fn anim_trees_of(
    index: &Index,
    appearances: &m2da::Merged,
    appearance: i32,
    gender: i32,
    combat: bool,
) -> [Option<Arc<anb::Tree>>; TREE_SLOTS] {
    let Some(row) = taken(appearances, i64::from(appearance)) else {
        return Default::default();
    };
    tree_columns(combat).map(|column| {
        let Some(gda::Cell::Text(name)) = cell_of(appearances, row, column) else {
            return None;
        };
        if name.is_empty() {
            return None;
        }
        let female = if gender == 2 {
            anb::female_tree(&name).and_then(|fem| tree_named(index, &fem))
        } else {
            None
        };
        female.or_else(|| tree_named(index, &name))
    })
}

fn clip_file(node: &anb::Node) -> Option<String> {
    (!node.file.is_empty()).then(|| node.file.clone())
}

impl Index {
    /// The cached tree with the original node names, including their case.
    pub fn animation_tree(&self, name: &str) -> Option<Arc<anb::Tree>> {
        tree_named(self, name)
    }

    /// An animation's clip file in one named tree (a placeable's BlendTree), without the Replacement fallback.
    pub fn anim_clip_in_tree(&self, tree: &str, animation: i32) -> Option<String> {
        let _phase = profile::phase("core anim_clip_in_tree");
        if tree.contains('\0') {
            return None;
        }
        let tables = super::Tables::of(self);
        let animations = tables.worksheet(self, ANIMATIONS)?;
        let trees = [Some(tree_named(self, tree)?)];
        clip_file(clip_of(animations, i64::from(animation), &trees)?)
    }

    /// A node's clip file in one named tree by the node's name, in any case (a cutscene's animation in its own blend
    /// tree, its `.cub`).
    pub fn tree_node_clip(&self, tree: &str, node: &str) -> Option<String> {
        if tree.contains('\0') || node.contains('\0') {
            return None;
        }
        clip_file(tree_named(self, tree)?.find(node)?)
    }

    /// A node's clip file by node name across a creature's own non-override blend trees
    /// (`AnimBase::PlayAnimationByName` 0x00A5F860 -> `AnimBase::FindTreeNameForClip` 0x00A5E730): used for
    /// `ApplyFollowerAniHack`'s `IdleAnimation` (e.g. Shale's `"humanpause"` in `C_SHALE_exp.anb`, which is a blend
    /// tree node rather than an `anim_base` row).
    pub fn anim_node_clip(&self, appearance: i32, gender: i32, node: &str) -> Option<String> {
        let _phase = profile::phase("core anim_node_clip");
        if node.is_empty() || node.contains('\0') {
            return None;
        }
        let tables = super::Tables::of(self);
        let appearances = tables.worksheet(self, APPEARANCES)?;
        let trees = anim_trees_of(self, appearances, appearance, gender, false);
        trees.into_iter().flatten().find_map(|tree| clip_file(tree.find(node)?))
    }

    /// An animation's clip as a creature's trees give it, the combat trees first where `combat` (the shim's
    /// `AnimClipOf`).
    fn anim_clip_of(&self, appearance: i32, gender: i32, animation: i32, combat: bool, own: bool) -> Option<String> {
        let tables = super::Tables::of(self);
        let appearances = tables.worksheet(self, APPEARANCES)?;
        let animations = tables.worksheet(self, ANIMATIONS)?;
        let trees = anim_trees_of(self, appearances, appearance, gender, combat);
        clip_file(play_clip_of(animations, i64::from(animation), &trees, own)?)
    }

    /// The same with the creature's combat trees first: its stance and moves in combat.
    pub fn anim_clip_combat(&self, appearance: i32, gender: i32, animation: i32) -> Option<String> {
        let _phase = profile::phase("core anim_clip_combat");
        self.anim_clip_of(appearance, gender, animation, true, false)
    }

    /// [`Index::anim_clip`] with no replacement: the row's own node alone (`HasAnimation` 0x00694E70).
    pub fn anim_clip_exact(&self, appearance: i32, gender: i32, animation: i32) -> Option<String> {
        let _phase = profile::phase("core anim_clip_exact");
        self.anim_clip_of(appearance, gender, animation, false, true)
    }

    /// An animation's clip file for a creature of an appearance and gender, as `CCObject::Play` (0x0069B3D0) finds it
    /// (core's anb::ClipOf over the trees apr_base gives it; the order they are looked in is provisional): the row's
    /// own, or once its `Replacement`'s (`GetAnimReplacement` 0x005CA6E0) where the creature's trees lack the row.
    pub fn anim_clip(&self, appearance: i32, gender: i32, animation: i32) -> Option<String> {
        let _phase = profile::phase("core anim_clip");
        self.anim_clip_of(appearance, gender, animation, false, false)
    }

    /// The flags of the node an animation's clip is in a creature's trees (the .anb's 4027: 1 plays once, as
    /// `ModelAnimationTree::IsLooping` 0x00813CA0 reads it), found as `anim_clip` finds it: `None`
    /// where there are no trees (no model), `Some(None)` for a clip with no node.
    pub fn anim_clip_flags(&self, appearance: i32, gender: i32, animation: i32) -> Option<Option<u32>> {
        let _phase = profile::phase("core anim_clip_flags");
        let tables = super::Tables::of(self);
        let appearances = tables.worksheet(self, APPEARANCES)?;
        let animations = tables.worksheet(self, ANIMATIONS)?;
        let trees = anim_trees_of(self, appearances, appearance, gender, false);
        if trees.iter().all(Option::is_none) {
            return None;
        }
        Some(play_clip_of(animations, i64::from(animation), &trees, false).map(|node| node.flags))
    }

    /// The flags of the node an animation's clip is in one named tree (a placeable's BlendTree): `None` where the tree
    /// is missing, `Some(None)` for a clip with no node.
    pub fn anim_clip_flags_in_tree(&self, tree: &str, animation: i32) -> Option<Option<u32>> {
        if tree.contains('\0') {
            return None;
        }
        let tables = super::Tables::of(self);
        let animations = tables.worksheet(self, ANIMATIONS)?;
        let trees = [Some(tree_named(self, tree)?)];
        Some(clip_of(animations, i64::from(animation), &trees).map(|node| node.flags))
    }

    /// Whether a creature first made as apr_base row `first` can take the appearance of row `target` (core's
    /// `character::CanTakeAppearance` over `KindMask` of the first row's ModelType, as `SETAPPEARANCETYPE` 0x00674C80
    /// tests it); `None` where either row is missing.
    pub fn model_takes_appearance(&self, first: i32, target: i32) -> Option<bool> {
        let tables = super::Tables::of(self);
        let appearances = tables.worksheet(self, APPEARANCES)?;
        taken(appearances, i64::from(first))?;
        taken(appearances, i64::from(target))?;
        // A first row of no kind (an empty or unknown ModelType) gets no animation base (AnimBase::Create 0x00A61770 of
        // kind 0 is null), and SETAPPEARANCETYPE tests only a creature that has one.
        let mask = character::kind_mask(&merged_text(appearances, i64::from(first), "ModelType"));
        if mask == 0 {
            return None;
        }
        Some(character::can_take_appearance(
            mask,
            &merged_text(appearances, i64::from(target), "ModelType"),
        ))
    }
}

/// A weapon or shield as core's resolver hangs it: its model, its nodes sheathed and drawn, and its
/// push off the body along the creature's +y where its node asks for one.
#[derive(Clone, Debug)]
pub struct ResolvedWeapon {
    pub model: String,
    pub sheathed: String,
    pub drawn: String,
    /// The push sheathed (0 where the sheathed node asks for none).
    pub sheathed_offset: f32,
    pub drawn_offset: f32,
    /// Its item's material (a row of materialtypes.gda) and tint override (tint_override.gda).
    pub material: i32,
    pub tint_override: i32,
    /// The appearance slot: 3 the main hand, 4 the off hand.
    pub slot: i32,
    /// Its item's heraldry, a row of the heraldry table; 0 for none.
    pub heraldry: i32,
    /// Its item's `.uti` name in lower case, without its extension; empty for one made without a template.
    pub template: String,
}

/// An item a creature wears as its looks take it: its inventory slot (INVENTORY_SLOT_*), its .uti name without its
/// extension (empty for ammunition the engine made, which has none), and what the item object holds over the template.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LookItem {
    pub slot: i32,
    pub template: String,
    /// Above 0: in place of the template's.
    pub base_item: i32,
    /// From 0: in place of the template's.
    pub variation: i32,
    /// Above 0: in place of the template's.
    pub material: i32,
    /// From 0: in place of the template's.
    pub heraldry: i32,
}

impl LookItem {
    /// An item as its template has it.
    pub fn of_template(slot: i32, template: impl Into<String>) -> Self {
        Self {
            slot,
            template: template.into(),
            base_item: 0,
            variation: -1,
            material: 0,
            heraldry: -1,
        }
    }
}

/// What a creature template says of how the creature looks (core's character::Template), for
/// resolving one the scripts have changed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    pub appearance: i32,
    pub gender: i32,
    /// A .mor with its extension, or empty.
    pub head_morph: String,
    /// Only the hero in their own form may use the player's saved head if the named morph fails to load.
    pub player_form: bool,
    pub hair_color: i32,
    pub skin_tint: i32,
    pub eyes_color: i32,
    pub body_tint: i32,
    pub body_tint_mask: i32,
    pub tattoo_tint: i32,
    pub tattoo: i32,
    /// Face, eyes, hair, beard, neck and lashes' rows of their worksheets; 0xFF for none.
    pub head_rows: [u8; 6],
    pub equipment: Vec<LookItem>,
}

/// A creature's models as the engine assembles them (core's character::Resolve, DAOLib #161):
/// names lower case, without the level of detail's "_0".
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    /// A humanoid built from parts; else `model` is the creature's one model.
    pub parts: bool,
    pub appearance: i32,
    /// 1 male, 2 female, 3 other.
    pub gender: i32,
    pub model: String,
    pub prefix: String,
    pub head_morph: String,
    /// Chest, gloves and boots, as many as are drawn (the chest first).
    pub body: Vec<String>,
    /// Each body part's item's material and tint override; None for a bare part.
    pub body_items: Vec<Option<(i32, i32)>>,
    pub neck: String,
    /// A creature without a head morph: its face, eyes, hair and beard models ("" for none).
    pub head_models: [String; 4],
    pub helmet: String,
    /// The helmet's item's material and tint override, as a body part's; None with no helmet.
    pub helmet_item: Option<(i32, i32)>,
    pub full_face: bool,
    pub face: bool,
    pub hair: bool,
    pub beard: bool,
    pub lashes: bool,
    /// Active main and off hand base items, even when a model has no mesh.
    /// A quiver can occupy the offhand attachment without being an offhand weapon.
    pub hand_bases: [Option<i32>; 2],
    pub weapons: Vec<ResolvedWeapon>,
    /// The tint files a morph-less head and body are drawn with (core's Character::tints): skin,
    /// hair, eyes, tattoo, tattoo mask, body, body mask; empty for none.
    pub tints: [String; 7],
}

/// The two forms of an item template shared by the inventory and equipment model loaders.
pub enum ItemFile<'a> {
    Template(paragon_formats::template::Template<'a>),
    Placement { base_item: i32, stack: i32, variation: i32 },
}

impl Index {
    /// `CCItem::LoadTemplate` (0x00755820) dispatches a GFF4 image to `LoadPlacementFromStruct` (0x007545F0).
    /// The placement needs a valid bitm_base row and supplies only the item's base, stack and model variation.
    pub fn with_item_file<T>(&self, name: &str, read: impl FnOnce(ItemFile<'_>) -> T) -> Result<Option<T>> {
        let name = format!("{name}.uti");
        let Some(bytes) = self.read_optional_with_campaign_fallback(&name)? else {
            return Ok(None);
        };
        let file = if let Ok(image) = paragon_formats::gff4::File::parse(&bytes) {
            let Some(root) = image.root() else { return Ok(None) };
            let base_item = i32::from(root.read_dword(1000).unwrap_or(0) as u16);
            let tables = super::Tables::of(self);
            if tables
                .read_worksheet(self, ITEMS)?
                .and_then(|t| t.find_row(base_item))
                .is_none()
            {
                return Ok(None);
            }
            ItemFile::Placement {
                base_item,
                stack: root
                    .read_dword(paragon_formats::save::labels::ITEM_STACK_SIZE)
                    .unwrap_or(1) as i32,
                variation: i32::from(root.read_byte(1007).unwrap_or(0)),
            }
        } else {
            ItemFile::Template(
                paragon_formats::template::Template::parse(&bytes).map_err(|e| crate::Error(format!("{name}: {e}")))?,
            )
        };
        Ok(Some(read(file)))
    }
}

fn read_item(index: &Index, name: &str) -> Result<Option<Item>> {
    index
        .with_item_file(name, |file| match file {
            ItemFile::Template(template) => character::item_of(template.file())
                .ok_or_else(|| crate::Error(format!("{name}.uti: expected an item template"))),
            ItemFile::Placement {
                base_item, variation, ..
            } => Ok(Item {
                base_item,
                variation,
                ..Item::default()
            }),
        })?
        .transpose()
}

impl Resolved {
    /// The creature a template's bytes (.utc) describe, its items and tables read from `index`.
    pub fn resolve(index: &Index, utc: &[u8]) -> Result<Self> {
        let file = gff3::File::parse(utc).map_err(|_| super::error("not a GFF3 file"))?;
        let creature = character::template_of(&file).ok_or_else(|| super::error("not a creature template"))?;
        Self::of(index, creature, None)
    }

    /// The same from a template's fields, for a creature the scripts have changed (the hero after
    /// character creation).
    pub fn resolve_look(index: &Index, look: &Look) -> Result<Self> {
        if look.head_morph.contains('\0') || look.equipment.iter().any(|item| item.template.contains('\0')) {
            return Err(super::error("a name with a NUL"));
        }
        let creature = character::Template {
            appearance: look.appearance,
            gender: look.gender as u8,
            head_morph: look.head_morph.clone(),
            hair_color: look.hair_color,
            skin_tint: look.skin_tint,
            eyes_color: look.eyes_color,
            body_tint: look.body_tint,
            body_tint_mask: look.body_tint_mask,
            tattoo_tint: look.tattoo_tint,
            tattoo: look.tattoo,
            head_rows: look.head_rows,
            ..character::Template::default()
        };
        Self::of(index, creature, Some(&look.equipment))
    }

    fn of(index: &Index, mut creature: character::Template, looks: Option<&[LookItem]>) -> Result<Self> {
        let tables = super::Tables::of(index);
        let mut templates = HashMap::new();
        let mut equipment = Vec::new();
        let entries = looks
            .unwrap_or_default()
            .iter()
            .map(|look| (look.slot, look.template.as_str(), Some(look)))
            .chain(
                creature
                    .equipment
                    .iter()
                    .map(|entry| (entry.inventory_slot, entry.item.as_str(), None)),
            );
        let mut slots = entries.clone().map(|(slot, _, _)| slot);
        let main = slots.clone().position(|slot| slot == character::INVENTORY_MAIN);
        let has_ammo = slots.any(|slot| slot == character::INVENTORY_AMMO);
        let mut launcher = None;
        for (at, (slot, name, look)) in entries.enumerate() {
            let mut item = if name.is_empty() {
                None
            } else {
                let cached = match templates.entry(name) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => entry.insert(read_item(index, name)?),
                };
                cached.clone().map(|item| Item {
                    template: name.to_ascii_lowercase(),
                    ..item
                })
            };

            // SetSlotFromItem (0x00748DA0) takes the live item's fields even when it
            // was made without a template (MakeAmmunition) or the template is missing.
            // A template reference alone supplies no item in that case.
            if item.is_none() && look.is_some_and(|look| look.base_item > 0) {
                item = Some(Item::default());
            }
            if let (Some(item), Some(look)) = (&mut item, look) {
                if look.base_item > 0 {
                    item.base_item = look.base_item;
                }
                if look.variation >= 0 {
                    item.variation = look.variation;
                }
                if look.material > 0 {
                    item.material = look.material;
                }
                if look.heraldry >= 0 {
                    item.heraldry = look.heraldry;
                }
            }
            if let Some(item) = item {
                if Some(at) == main {
                    launcher = Some(equipment.len());
                }
                equipment.push((slot, item));
            }
        }

        let number_of = |table: i32, row: i32, column: &str| -> Result<Option<i32>> {
            let Some(merged) = tables.read_worksheet(index, table)? else {
                return Ok(None);
            };
            Ok(
                match merged.find_row(row).and_then(|row| cell_of(merged, row, column)) {
                    Some(gda::Cell::Int(n)) => Some(n as i32),
                    Some(gda::Cell::Float(f)) => Some(f as i32),
                    _ => None,
                },
            )
        };
        // A launcher in hand with nothing in RANGEDAMMO has ammunition made (Equipment::OnItemAdded 0x00797D10).
        if !has_ammo && let Some(at) = launcher {
            let launcher = &equipment[at].1;
            let ammo = number_of(ITEMS, launcher.base_item, "Ammo")?.unwrap_or(0);
            if ammo > 0 {
                let variation = match number_of(ITEMS, launcher.base_item, "Variation_Worksheet")? {
                    Some(sheet) => number_of(sheet, launcher.variation, "DefaultAmmoVariation")?.unwrap_or(1),
                    None => 1,
                };
                equipment.push((
                    character::INVENTORY_AMMO,
                    Item {
                        base_item: ammo,
                        variation,
                        ..Item::default()
                    },
                ));
            }
        }
        // In a live look, CAppearance::SetSlotFromItem also copies the body tint of the last masked item.
        if looks.is_some()
            && let Some((_, item)) = equipment
                .iter()
                .filter(|(_, item)| item.body_tint_mask != 0)
                .max_by_key(|(slot, _)| *slot)
        {
            creature.body_tint = item.body_tint;
            creature.body_tint_mask = item.body_tint_mask;
        }
        let resolved = character::resolve_equipment(&creature, &equipment, |table| {
            let Ok(table) = i32::try_from(table) else {
                return Ok(None);
            };
            tables.read_worksheet(index, table)
        })?
        .ok_or_else(|| super::error("the template's appearance has no row of apr_base"))?;
        let head = resolved.head;
        let tints = resolved.tints;
        let pair = |item: &Item| (item.material, item.tint_override);
        let (body, body_items) = resolved
            .body
            .into_iter()
            .map(|part| (part.model, part.item.as_ref().map(pair)))
            .unzip();
        Ok(Self {
            parts: resolved.parts,
            appearance: creature.appearance,
            gender: i32::from(creature.gender),
            model: resolved.model,
            prefix: resolved.prefix,
            head_morph: resolved.head_morph,
            body,
            body_items,
            neck: head.neck,
            head_models: [head.face_model, head.eyes_model, head.hair_model, head.beard_model],
            helmet: head.helmet,
            helmet_item: head.helmet_item.as_ref().map(pair),
            full_face: head.full_face,
            face: head.face,
            hair: head.hair,
            beard: head.beard,
            lashes: head.lashes,
            tints: [
                tints.skin,
                tints.hair,
                tints.eyes,
                tints.tattoo,
                tints.tattoo_mask,
                tints.body,
                tints.body_mask,
            ],
            hand_bases: [character::INVENTORY_MAIN, character::INVENTORY_OFFHAND].map(|slot| {
                equipment
                    .iter()
                    .find(|(s, _)| *s == slot)
                    .map(|(_, item)| item.base_item)
            }),
            weapons: resolved
                .weapons
                .into_iter()
                .map(|weapon| ResolvedWeapon {
                    model: weapon.model,
                    sheathed: weapon.sheathed,
                    drawn: weapon.drawn,
                    sheathed_offset: if weapon.sheathed_offset { weapon.offset } else { 0.0 },
                    drawn_offset: if weapon.drawn_offset { weapon.offset } else { 0.0 },
                    material: weapon.item.material,
                    tint_override: weapon.item.tint_override,
                    slot: weapon.slot as i32,
                    heraldry: weapon.item.heraldry,
                    template: weapon.item.template,
                })
                .collect(),
        })
    }

    /// The eyes a full-face helmet swaps in for an eyes model (core's FullFaceEyes).
    pub fn full_face_eyes(eyes: &str) -> Option<String> {
        (!eyes.contains('\0')).then(|| character::full_face_eyes(eyes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The apr_base tree columns `BuildModel` (0x006BDC70) loads as a creature's own, in its order of loading.
    const PLAYED_FROM: [&str; TREE_SLOTS] = [
        "ModelTree",
        "AmbientOverride",
        "MovementTree",
        "CombatModelTree",
        "CombatMoveTree",
        "OverlayTree",
    ];

    #[test]
    fn a_failed_chest_worksheet_reaches_the_resolver() {
        let Some(game) = std::env::var_os("PARAGON_GAME") else {
            return;
        };
        let cache = std::env::temp_dir().join("paragon-index");
        let index = Index::build(std::path::Path::new(&game), None, Some(&cache)).unwrap();
        let alistair = index.read("gen00fl_alistair.utc").unwrap();
        let file = index.prefix_files("armor_medium_variation").unwrap().remove(0);
        index.add_virtual_file("issue-525", &file, b"invalid GDA".to_vec());
        let error = Resolved::resolve(&index, &alistair).unwrap_err();
        assert!(error.0.contains(&file), "{error}");

        assert!(index.remove_virtual_file("issue-525", &file));
        assert_eq!(Resolved::resolve(&index, &alistair).unwrap().body[0], "hm_arm_medd");
    }

    /// When a creature's own row is looked up, its appearance's `OverrideTree` shall not be among the trees searched,
    /// exploring or fighting, and each of the appearance's six other tree columns shall be. [BuildModel 0x006BDC70
    /// loads column 0xD56E6E09 as an override tree; AnimBase::FindTreeNameForClip 0x00A5E730 skips `isOverrideTree`]
    #[test]
    fn a_creatures_own_rows_are_never_found_in_its_override_tree() {
        for combat in [false, true] {
            let columns = tree_columns(combat);
            assert!(!columns.contains(&"OverrideTree"), "combat {combat}");
            for column in PLAYED_FROM {
                assert_eq!(
                    columns.iter().filter(|&&c| c == column).count(),
                    1,
                    "{column}, combat {combat}"
                );
            }
        }
        // The combat trees lead only where the creature fights.
        assert_eq!(tree_columns(true)[0], "CombatModelTree");
        assert_ne!(tree_columns(false)[0], "CombatModelTree");
    }

    /// When a creature whose appearance names an `OverrideTree` is asked for a row of its own, the install shall never
    /// answer with the clip that tree alone gives the row, exploring or fighting. [AnimBase::FindTreeNameForClip
    /// 0x00A5E730; the tree is the one lent to a sync animation's other creature, GetSyncTreeName 0x006A51C0]
    #[test]
    fn an_installs_creature_never_plays_a_clip_only_its_override_tree_gives_a_row() {
        let Some(game) = std::env::var_os("PARAGON_GAME") else {
            return;
        };
        let cache = std::env::temp_dir().join("paragon-index");
        let index = Index::build(std::path::Path::new(&game), None, Some(&cache)).unwrap();
        let tables = super::super::Tables::of(&index);
        let appearances = tables.worksheet(&index, APPEARANCES).unwrap();
        let animations = tables.worksheet(&index, ANIMATIONS).unwrap();
        let mut checked = 0;
        for appearance in appearances.rows().iter().map(|row| row.id) {
            let tree_of = |column: &str| {
                let name = merged_text(appearances, i64::from(appearance), column);
                if name.is_empty() {
                    return None;
                }
                tree_named(&index, &name)
            };
            let Some(lent) = tree_of("OverrideTree") else {
                continue;
            };
            let own: Vec<_> = PLAYED_FROM.into_iter().filter_map(tree_of).collect();
            for row in animations.rows().iter().map(|row| row.id) {
                let name = merged_text(animations, i64::from(row), "AnimName");
                let Some(lent_file) = lent.find(&name).and_then(clip_file) else {
                    continue;
                };
                let an_own_tree_gives_it = own
                    .iter()
                    .filter_map(|tree| tree.find(&name).and_then(clip_file))
                    .any(|file| file == lent_file);
                if an_own_tree_gives_it {
                    continue;
                }
                for combat in [false, true] {
                    assert_ne!(
                        index.anim_clip_of(appearance, 1, row, combat, true),
                        Some(lent_file.clone()),
                        "appearance {appearance} row {row} combat {combat}"
                    );
                }
                checked += 1;
            }
        }
        assert!(
            checked > 0,
            "the install has creatures whose override tree has clips of its own"
        );
    }

    #[test]
    fn full_face_eyes_puts_a_two_before_the_last_letter() {
        assert_eq!(Resolved::full_face_eyes("cn_eye_glka").as_deref(), Some("cn_eye_glk2a"));
        assert_eq!(Resolved::full_face_eyes("").as_deref(), Some(""));
        assert_eq!(Resolved::full_face_eyes("a\0b"), None);
    }

    #[test]
    fn a_look_item_of_its_template_overrides_nothing() {
        let item = LookItem::of_template(4, "gen_im_arm_cht_lgt_r0");
        assert_eq!(
            (item.base_item, item.variation, item.material, item.heraldry),
            (0, -1, 0, -1)
        );
    }
}
