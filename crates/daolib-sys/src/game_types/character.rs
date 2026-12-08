//! A creature's animation clips by its trees, and its models as the engine assembles them: DAOLib's `anb::ClipOf` over
//! the trees apr_base names and `character::Resolve` over its template and items, read over `paragon_formats`.

use crate::{Index, Result, profile};
use paragon_formats::character::{self, Item, Slot};
use paragon_formats::{anb, gda, gff3, m2da, template};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

// The merged tables by their numbers in m2da_base: the animations (anim_base and its kin), apr_base, bitm_base.
const ANIMATIONS: i32 = 0;
const APPEARANCES: i32 = 2;
const ITEMS: i32 = 6;

/// The most bytes a clip's file name had through the shim's buffer, its NUL included.
const CLIP_CAPACITY: usize = 256;

/// The animation trees read of one install, kept on it ([`Index::kept`]): each by its file's name in lower case, none
/// where there is none or it is no tree.
#[derive(Default)]
struct Trees(Mutex<HashMap<String, Option<Arc<anb::Tree>>>>);

/// An animation tree by its file's name (any case), kept on the index once read; none where there is none. A read that
/// fails is asked for again, not kept as absent.
fn tree_named(index: &Index, name: &str) -> Option<Arc<anb::Tree>> {
    let name = name.to_ascii_lowercase();
    let trees = index.kept(Trees::default);
    if let Some(found) = trees.0.lock().unwrap_or_else(PoisonError::into_inner).get(&name) {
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
        .entry(name)
        .or_insert(slot)
        .clone()
}

/// The tree a female creature takes in place of one (core's `anb::FemaleTree`, 0x006A1470): its name up to its last dot,
/// then `"_fem.anb"`.
fn female_tree(tree: &str) -> String {
    let stem = tree.rfind('.').map_or(tree, |dot| &tree[..dot]);
    format!("{stem}_fem.anb")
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
fn clip_of<'t>(animations: &m2da::Merged, animation: i64, trees: &'t [Arc<anb::Tree>]) -> Option<&'t anb::Node> {
    let row = taken(animations, animation)?;
    let Some(gda::Cell::Text(name)) = cell_of(animations, row, "AnimName") else {
        return None;
    };
    trees.iter().find_map(|tree| tree.find(&name))
}

/// The clip `CCObject::Play` (0x0069B3D0) shows for a row asked of a creature: the row's own node in its trees
/// (`HasAnimation` 0x00694E70), else, once, its Replacement's (`GetAnimReplacement` 0x005CA6E0, the row masked to 16
/// bits first) where the trees have that; the replacement's own Replacement is not followed. `own` stops at the first.
fn play_clip_of<'t>(
    animations: &m2da::Merged,
    animation: i64,
    trees: &'t [Arc<anb::Tree>],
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

/// The trees of an appearance's row as a creature plays from them, in the order they are looked in (provisional, as
/// the shim had it), the combat trees first where `combat`; a female's own tree in place of one where there is one.
fn anim_trees_of(
    index: &Index,
    appearances: &m2da::Merged,
    appearance: i32,
    gender: i32,
    combat: bool,
) -> Vec<Arc<anb::Tree>> {
    const EXPLORING: [&str; 7] = [
        "OverrideTree",
        "AmbientOverride",
        "ModelTree",
        "MovementTree",
        "OverlayTree",
        "CombatModelTree",
        "CombatMoveTree",
    ];
    const FIGHTING: [&str; 7] = [
        "OverrideTree",
        "CombatModelTree",
        "CombatMoveTree",
        "ModelTree",
        "MovementTree",
        "OverlayTree",
        "AmbientOverride",
    ];
    let columns = if combat { FIGHTING } else { EXPLORING };
    columns
        .iter()
        .filter_map(|column| {
            let name = merged_text(appearances, i64::from(appearance), column);
            if name.is_empty() {
                return None;
            }
            let female = if gender == 2 {
                tree_named(index, &female_tree(&name))
            } else {
                None
            };
            female.or_else(|| tree_named(index, &name))
        })
        .collect()
}

/// A clip's file as the shim handed it out: none for a node without one, or one too long for its buffer.
fn clip_file(node: &anb::Node) -> Option<String> {
    (!node.file.is_empty() && node.file.len() < CLIP_CAPACITY).then(|| node.file.clone())
}

impl Index {
    /// An animation's clip file in one named tree (a placeable's BlendTree), without the Replacement fallback.
    pub fn anim_clip_in_tree(&self, tree: &str, animation: i32) -> Option<String> {
        let _phase = profile::phase("core anim_clip_in_tree");
        if tree.contains('\0') {
            return None;
        }
        let tables = super::Tables::of(self);
        let animations = tables.worksheet(self, ANIMATIONS)?;
        let trees = [tree_named(self, tree)?];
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
        if trees.is_empty() {
            return None;
        }
        // The shim answered the flags as an int: -2 for no trees, a negative one for no node.
        match play_clip_of(animations, i64::from(animation), &trees, false).map_or(-1, |node| node.flags as i32) {
            -2 => None,
            flags if flags < 0 => Some(None),
            flags => Some(Some(flags as u32)),
        }
    }

    /// The flags of the node an animation's clip is in one named tree (a placeable's BlendTree): `None` where the tree
    /// is missing, `Some(None)` for a clip with no node.
    pub fn anim_clip_flags_in_tree(&self, tree: &str, animation: i32) -> Option<Option<u32>> {
        if tree.contains('\0') {
            return None;
        }
        let tables = super::Tables::of(self);
        let animations = tables.worksheet(self, ANIMATIONS)?;
        let trees = [tree_named(self, tree)?];
        // The shim answered the flags as an int: -1 for a missing tree, i32::MIN for no node.
        match clip_of(animations, i64::from(animation), &trees).map_or(i32::MIN, |node| node.flags as i32) {
            -1 => None,
            i32::MIN => Some(None),
            flags => Some(Some(flags as u32)),
        }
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
    pub weapons: Vec<ResolvedWeapon>,
    /// The tint files a morph-less head and body are drawn with (core's Character::tints): skin,
    /// hair, eyes, tattoo, tattoo mask, body, body mask; empty for none.
    pub tints: [String; 7],
}

/// The name the resolver is given for ammunition made for a launcher, which has no template.
const MADE_AMMO: &str = "made ammunition";

/// An item template's bytes by its name without its extension: the copy the game takes.
fn uti_of(index: &Index, item: &str) -> Option<Vec<u8>> {
    index.read(&format!("{item}.uti")).ok()
}

/// What an item template says of the item's looks (core's `character::ItemOf`).
fn item_named(index: &Index, item: &str) -> Option<Item> {
    let bytes = uti_of(index, item)?;
    character::item_of(&gff3::File::parse(&bytes).ok()?)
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
        // Core asks for an item by its equipment entry's name, which is its place in `equipment`, as two entries may
        // share a template and differ (a material scaled, CAppearance::SetSlotFromItem 0x00748DA0 takes the item
        // object's).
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
            equipment: look
                .equipment
                .iter()
                .enumerate()
                .map(|(at, item)| character::Equipped {
                    inventory_slot: item.slot,
                    item: at.to_string(),
                })
                .collect(),
        };
        Self::of(index, creature, Some(&look.equipment))
    }

    /// A template's models resolved, its items read from the install and the merged tables (the shim's `ResolvedOf`).
    /// With `looks`, one for each of the creature's equipment, each entry names its place in `looks`, whose
    /// template is the item's and whose fields go over it.
    fn of(index: &Index, mut creature: character::Template, looks: Option<&[LookItem]>) -> Result<Self> {
        let tables = super::Tables::of(index);
        let look_of = |item: &str| -> Option<&LookItem> {
            let looks = looks.filter(|_| item != MADE_AMMO)?;
            looks.get(item.parse::<usize>().ok()?)
        };
        let item_of = |item: &str, made_ammo: &Option<Item>| -> Option<Item> {
            if item == MADE_AMMO {
                return made_ammo.clone();
            }
            let Some(look) = look_of(item) else {
                return item_named(index, item);
            };
            let mut made = item_named(index, &look.template);
            // Made ammunition is an item of a base item alone (CCItem::CCItem in MakeAmmunition 0x006A0750).
            if made.is_none() && look.template.is_empty() && look.base_item > 0 {
                made = Some(Item::default());
            }
            let mut made = made?;
            if look.base_item > 0 {
                made.base_item = look.base_item;
            }
            if look.variation >= 0 {
                made.variation = look.variation;
            }
            if look.material > 0 {
                made.material = look.material;
            }
            Some(made)
        };
        let number_of = |table: i32, row: i32, column: &str| -> Option<i32> {
            let merged = tables.worksheet(index, table)?;
            match cell_of(merged, merged.find_row(row)?, column)? {
                gda::Cell::Int(n) => Some(n as i32),
                gda::Cell::Float(f) => Some(f as i32),
                _ => None,
            }
        };
        // A launcher in hand with nothing in RANGEDAMMO has ammunition made (Equipment::OnItemAdded 0x00797D10): of its
        // bitm_base Ammo base item, and its variation row's DefaultAmmoVariation, 1 where it has none (MakeAmmunition
        // 0x006A0750): the quiver on an archer's back.
        let mut made_ammo = None;
        let in_slot = |creature: &character::Template, slot: i32| {
            creature
                .equipment
                .iter()
                .position(|equipped| equipped.inventory_slot == slot)
        };
        if let Some(main) = in_slot(&creature, character::INVENTORY_MAIN)
            && in_slot(&creature, character::INVENTORY_AMMO).is_none()
            && let Some(launcher) = item_of(&creature.equipment[main].item, &made_ammo)
        {
            let ammo = number_of(ITEMS, launcher.base_item, "Ammo").unwrap_or(0);
            if ammo > 0 {
                let sheet = number_of(ITEMS, launcher.base_item, "Variation_Worksheet");
                made_ammo = Some(Item {
                    base_item: ammo,
                    variation: sheet
                        .and_then(|sheet| number_of(sheet, launcher.variation, "DefaultAmmoVariation"))
                        .unwrap_or(1),
                    ..Item::default()
                });
                creature.equipment.push(character::Equipped {
                    inventory_slot: character::INVENTORY_AMMO,
                    item: MADE_AMMO.to_owned(),
                });
            }
        }
        // A weapon's heraldry (0x00748DA0 copies the item's +0x46C into the appearance's slot): of the entry core took
        // for the slot, an off-hand item before ammunition (core's EquippedIn).
        let heraldry_of = |slot: Slot| -> i32 {
            let mut found: Option<&character::Equipped> = None;
            for equipped in &creature.equipment {
                if character::slot_of(equipped.inventory_slot) == Some(slot)
                    && item_of(&equipped.item, &made_ammo).is_some()
                    && (found.is_none() || equipped.inventory_slot == character::INVENTORY_OFFHAND)
                {
                    found = Some(equipped);
                }
            }
            let Some(found) = found else { return 0 };
            let look = look_of(&found.item);
            if let Some(look) = look.filter(|look| look.heraldry >= 0) {
                return look.heraldry;
            }
            let bytes = uti_of(index, look.map_or(&found.item, |look| &look.template));
            let item = bytes.as_deref().and_then(|bytes| template::Template::parse(bytes).ok());
            item.and_then(|item| item.item().heraldry()).map_or(0, i32::from)
        };
        let resolved = character::resolve(
            &creature,
            |item| item_of(item, &made_ammo),
            |table| tables.worksheet(index, i32::try_from(table).ok()?),
        )
        .ok_or_else(|| super::error("the template's appearance has no row of apr_base"))?;
        let head = &resolved.head;
        let tints = &resolved.tints;
        let pair = |item: &Item| (item.material, item.tint_override);
        Ok(Self {
            parts: resolved.parts,
            appearance: creature.appearance,
            gender: i32::from(creature.gender),
            model: resolved.model.clone(),
            prefix: resolved.prefix.clone(),
            head_morph: resolved.head_morph.clone(),
            body: resolved.body.iter().map(|part| part.model.clone()).collect(),
            body_items: resolved.body.iter().map(|part| part.item.as_ref().map(pair)).collect(),
            neck: head.neck.clone(),
            head_models: [
                head.face_model.clone(),
                head.eyes_model.clone(),
                head.hair_model.clone(),
                head.beard_model.clone(),
            ],
            helmet: head.helmet.clone(),
            helmet_item: head.helmet_item.as_ref().map(pair),
            full_face: head.full_face,
            face: head.face,
            hair: head.hair,
            beard: head.beard,
            lashes: head.lashes,
            tints: [
                tints.skin.clone(),
                tints.hair.clone(),
                tints.eyes.clone(),
                tints.tattoo.clone(),
                tints.tattoo_mask.clone(),
                tints.body.clone(),
                tints.body_mask.clone(),
            ],
            weapons: resolved
                .weapons
                .iter()
                .map(|weapon| ResolvedWeapon {
                    model: weapon.model.clone(),
                    sheathed: weapon.sheathed.clone(),
                    drawn: weapon.drawn.clone(),
                    sheathed_offset: if weapon.sheathed_offset { weapon.offset } else { 0.0 },
                    drawn_offset: if weapon.drawn_offset { weapon.offset } else { 0.0 },
                    material: weapon.item.material,
                    tint_override: weapon.item.tint_override,
                    slot: weapon.slot as i32,
                    heraldry: heraldry_of(weapon.slot),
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

    #[test]
    fn female_tree_cuts_at_the_last_dot() {
        assert_eq!(female_tree("movement.anb"), "movement_fem.anb");
        assert_eq!(female_tree("a.b.anb"), "a.b_fem.anb");
        assert_eq!(female_tree("plain"), "plain_fem.anb");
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
