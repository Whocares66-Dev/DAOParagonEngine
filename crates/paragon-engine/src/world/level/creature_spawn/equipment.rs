use super::lod::draw_lower_lods;
use crate::convert;
use crate::creature::character::WeaponPart;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::{DrawModel, Loader};
use crate::world::level::model_tree::{Assembly, spawn_draw_model};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::animation::trees::TreeSet;
use paragon_core::game::combat::combat_data::WeaponSet;
use paragon_core::rendering::model_node::LodUndrawn;
use paragon_data::tables::Tables;

/// A weapon's holder and its two places: the node and push it hangs at sheathed, and drawn.
#[derive(Clone, Copy, Debug)]
pub struct Wielded {
    pub holder: Entity,
    /// The appearance slot it is in: 3 the main hand, 4 the off hand.
    pub slot: i32,
    pub sheathed: (Entity, Transform),
    pub drawn: Option<(Entity, Transform)>,
}

/// The appearance slot of the main hand (`ActionDrawWeapon::Update`'s first `AttachSlot`, PUSH 0x3 at 0x007D1225).
pub const MAIN_HAND_SLOT: i32 = 3;

impl Wielded {
    /// Of a (main hand, off hand) pair, this weapon's: by its appearance slot, slot 3 the main hand's and slot 4 the
    /// off hand's (0x007D1225, 0x007D1239), whatever hand its drawn node is in (a bow in slot 3 is held in the left):
    /// `AttachSlot` hands `AttachWeaponToNode` the slot (PUSH EDX at 0x007CFE5E, CALL 0x007CFE5F), not a hand.
    pub fn of_hands(&self, (main, off): (bool, bool)) -> bool {
        if self.slot == MAIN_HAND_SLOT { main } else { off }
    }
}

/// The base item of the item in a slot of a creature's equipment (its `.uti`'s BaseItem).
fn base_item_of(install: &Index, equipment: &[paragon_assets::LookItem], slot: i32) -> Option<i32> {
    let item = equipment.iter().find(|i| i.slot == slot)?;
    install
        .with_item_file(&item.template, |file| match file {
            paragon_assets::ItemFile::Template(template) => template.item().base_item(),
            paragon_assets::ItemFile::Placement { base_item, .. } => Some(base_item),
        })
        .ok()??
}

/// The weapon set record a figure's equipment makes, the creature's own rule (core's `WeaponSet::of_hands`,
/// `RefreshWeaponStyleTrees` 0x006B8D40): the figure is built from its look, whose items no creature of the rules may
/// hold yet, so the record is worked from the look's main and off hand (their templates' base items) rather than read
/// from a creature's combat data. None for a figure with no appearance row or one that is no combat humanoid, the
/// record a creature is made with.
fn weapon_record(
    install: &Index,
    appearance: Option<i32>,
    main: Option<i32>,
    offhand: Option<i32>,
) -> paragon_core::game::combat::combat_data::WeaponSet {
    let data = crate::scripting::install_data::InstallData::new(install, None);
    appearance
        .and_then(|a| paragon_core::game::combat::combat_data::WeaponSet::of_hands(&data, a, main, offhand))
        .unwrap_or(paragon_core::game::combat::combat_data::WeaponSet::None)
}

/// The trees of a creature's animation set as `BuildModel` builds it (`paragon_core::animation::trees::built_trees`),
/// for its appearance, gender and equipment, its weapons sheathed and the combat trees off, and the four arrangements
/// the list takes from there: the first is the built list, then the combat trees on and off with the weapons drawn and
/// sheathed.
fn built_arrangements(
    install: &Index,
    appearance: Option<i32>,
    gender: i32,
    main: Option<i32>,
    record: paragon_core::game::combat::combat_data::WeaponSet,
) -> [TreeSet; 5] {
    use paragon_core::animation::trees::{AppearanceTrees, WieldModel, WieldTrees, built_trees};
    let data = crate::scripting::install_data::InstallData::new(install, None);
    let a = AppearanceTrees::of(&data, appearance.unwrap_or(1));
    let main = main.map(|base| WieldModel::of(&data, base));
    let base = built_trees(
        &a,
        gender == 2,
        &crate::creature::trees::has_resource(install),
        false,
        &[],
        record,
        main.as_ref(),
    );
    let wield = WieldTrees::of(record, main.as_ref());
    let [combat_drawn, combat_sheathed, drawn, sheathed] = [(true, true), (true, false), (false, true), (false, false)]
        .map(|(on, equip)| {
            let mut set = base.clone();
            set.set_combat_trees(on, &a, &[]);
            set.update_weapon_trees(equip, &a, &wield);
            set
        });
    [base, combat_drawn, combat_sheathed, drawn, sheathed]
}

/// A creature template's equipment in its active weapon set (its Equip_ItemList: each entry's slot
/// its struct ID, its set its SetNumber, -1 for all): the slot and the item's `.uti` (its TemplateResRef, else its
/// InventoryRes, as `CCItem::LoadFromListEntry` 0x00753800 takes it).
fn template_equipment(install: &Index, utc: &str) -> Vec<paragon_assets::LookItem> {
    let Ok(file) = install.read(&paragon_core::world::area::creature_file(utc)) else {
        return Vec::new();
    };
    let Ok(template) = paragon_formats::template::Template::parse(&file) else {
        return Vec::new();
    };
    let items = template.creature().equip_item_list();
    let mut equipment = Vec::with_capacity(items.len());
    equipment.extend(items.into_iter().filter_map(|entry| {
        if entry.set_number().unwrap_or(-1) > 0 {
            return None;
        }
        let item = entry.resource().filter(|name| !name.is_empty())?;
        Some(paragon_assets::LookItem::of_template(entry.id() as i32, item))
    }));
    equipment
}

/// A creature's weapons, for drawing and sheathing them.

#[derive(Component, Clone, Debug)]
pub struct Weapons(pub Vec<Wielded>);

#[cfg(test)]
impl crate::creature::figure::Holds for Weapons {
    fn held(&self) -> Vec<Entity> {
        self.0
            .iter()
            .flat_map(|w| [w.holder, w.sheathed.0].into_iter().chain(w.drawn.map(|d| d.0)))
            .collect()
    }
}

/// Spawn the weapon holders and build the tree arrangements for their equipment.
pub(super) fn draw_weapons(
    loader: &mut Loader,
    commands: &mut Commands,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    body_node: Entity,
    file: &str,
    look: Option<&paragon_assets::Look>,
    lighting: &ObjectLighting,
    assembly: &Assembly,
    appearance: Option<i32>,
    gender: i32,
    weapons: Vec<WeaponPart>,
    lods: &mut Vec<(Entity, u8)>,
) -> (WeaponSet, [TreeSet; 5], usize) {
    const CHEST: i32 = 4;
    let install = loader.install;
    let no_undrawn = LodUndrawn::default();
    let mut drawn = 0;
    // Weapons, sheathed: each model's tree under the body's prop node it hangs from.
    // Each weapon held by a holder under its sheathed node, and moved to its drawn node in combat
    // (scripting/commands.rs's `stance`).
    let mut wielded = Vec::with_capacity(weapons.len());
    let template_items;
    let equipment = if let Some(look) = look {
        look.equipment.as_slice()
    } else {
        template_items = template_equipment(install, file);
        &template_items
    };
    let main = base_item_of(install, equipment, 0);
    let offhand = appearance.and_then(|_| base_item_of(install, equipment, 1));
    // A table's cell as a number: apr_base 2, bitm_base 6 and weaponparts 91, as the exe numbers them.
    let cell = |table: i32, row: Option<i32>, column: &str| {
        install
            .worksheet_cell(table, row?, column)
            .ok()
            .and_then(|c| c.number())
    };
    // The base item in a slot of the equipment (0 the main hand, 1 the off hand, 4 the chest): the look's own where it
    // gives one, else its template's.
    let base_of = |slot: i32| {
        equipment
            .iter()
            .find(|i| i.slot == slot && i.base_item > 0)
            .map(|i| i.base_item)
            .or_else(|| match slot {
                0 => main,
                1 if appearance.is_some() => offhand,
                _ => base_item_of(install, equipment, slot),
            })
    };
    let offset = |table: i32, row: Option<i32>| cell(table, row, "WeaponOffset");
    let appearance_offset = (!weapons.is_empty())
        .then(|| offset(2, appearance))
        .flatten()
        .map(|v| v as f32);
    let chest_offset = (!weapons.is_empty())
        .then(|| offset(6, base_of(CHEST)))
        .flatten()
        .map(|v| v as f32);
    let mut weapon_meshes = Vec::new();
    for weapon in weapons {
        // The push off the body on a node (`weapon_offset`): the node's row of weaponparts is its base item's Wear or
        // Wield cell of its hand, as AttachWeaponPart's callers read it (DAOLib dev/CHARACTERS.md, "Where a weapon
        // hangs").
        let weapon_base = base_of(weapon.slot - MAIN_HAND_SLOT);
        let weapon_offset = offset(6, weapon_base).map(|v| v as f32);
        let push_on = |column: &str| {
            let part = cell(6, weapon_base, column).map(|row| row as i32);
            paragon_core::animation::character::weapon_offset(
                offset(91, part).map(|flag| flag != 0.0),
                gender,
                appearance_offset,
                chest_offset,
                weapon_offset,
            )
        };
        let (wear, wield) = if weapon.slot == MAIN_HAND_SLOT {
            ("WearR", "WieldR")
        } else {
            ("WearL", "WieldL")
        };
        // A body without the node (the revenant's cn_bdy_reva_0 has no prop10 or prop11: its sword and shield are its
        // own RightSpawn and LeftSpawn meshes): AttachWeaponToNode (0x00A66B70) finds no node and attaches nothing, no
        // fallback, its callers going on (DAOLib dev/CHARACTERS.md, "A node the body lacks", 44788f4). Inferred
        // (#169): a weapon attached nowhere is not drawn.
        // The node and the push along the creature's +y, in the node's own frame, a translation only
        // (`attach_weapon_to_node`): the node's turn is its rest's in the model's space, where the creature's is none.
        let push = |node: &str, push: f32| {
            let bone = assembly.bones.get(node).copied();
            let turn = bone.map(|_| {
                let rest = assembly
                    .rest
                    .get(node)
                    .map_or(Quat::IDENTITY, |m| m.to_scale_rotation_translation().1);
                paragon_core::math::Quat::from_array(rest.to_array())
            });
            let at = paragon_core::animation::character::attach_weapon_to_node(
                turn,
                paragon_core::math::Quat::IDENTITY,
                push,
            )?;
            Some((bone?, Transform::from_translation(Vec3::from_array(at.to_array()))))
        };
        let Some((sheathed, at_sheathed)) = push(&weapon.sheathed, push_on(wear)) else {
            debug!(
                "{}: the body has no {}, so it is not attached",
                weapon.model, weapon.sheathed
            );
            continue;
        };
        let holder = commands
            .spawn((
                Name::new(format!("{} held", weapon.model)),
                crate::creature::model_parts::WeaponHolder,
                at_sheathed,
                Visibility::default(),
                ChildOf(sheathed),
            ))
            .id();
        // Its tint and heraldry, its slot's (EquipWeaponModel 0x006A6940), at each of its models.
        let weapon_tint = weapon
            .tint
            .as_ref()
            .and_then(|tint| install.read(tint).and_then(|b| convert::tint(&b)).ok());
        commands.spawn((
            crate::creature::model_parts::PhysicsPart {
                model: weapon.model.clone(),
                scope: holder,
                order: 0,
                item: true,
            },
            ChildOf(holder),
        ));
        let bounds = loader.object_bounds(std::slice::from_ref(&weapon.model));
        let owner_flags = bounds.as_ref().map(|bounds| bounds.flags);
        let mut own = Assembly {
            owner_flags,
            weapon_tint,
            heraldry: weapon.heraldry.as_deref(),
            meshes: std::mem::take(&mut weapon_meshes),
            ..Assembly::default()
        };
        let mut draw =
            |loader: &mut Loader, commands: &mut Commands, file: &str, model: Option<&DrawModel>, lods: &mut Vec<_>| {
                let is_lower = model.is_some();
                own.lower_lod = is_lower;
                drawn += spawn_draw_model(
                    loader, commands, bindposes, holder, file, lighting, None, &mut own, !is_lower, model,
                );
                lods.extend(own.meshes.drain(..).map(|mesh| (mesh, 0)));
                own.root
            };
        let start = lods.len();
        let root = draw(loader, commands, &weapon.model, None, lods);
        let base = start..lods.len();
        // A weapon is an Object of its own, attached to the body's node (`AttachWeaponToNode` 0x00A66B70), lit apart.
        if let Some(bounds) = bounds {
            commands
                .entity(holder)
                .insert(crate::render::lights::FigureObject { bounds, root });
        }
        // Its model changes with the body's (AnimBaseWield's slot 0x44, 0x00A669C0).
        draw_lower_lods(
            loader,
            &no_undrawn,
            &weapon.model,
            base,
            lods,
            |loader, file, model, lods| {
                draw(loader, commands, file, Some(model), lods);
            },
        );
        weapon_meshes = own.meshes;
        let drawn_at = push(&weapon.drawn, push_on(wield));
        wielded.push(Wielded {
            holder,
            slot: weapon.slot,
            sheathed: (sheathed, at_sheathed),
            drawn: drawn_at,
        });
    }
    let record = weapon_record(install, appearance, main, offhand);
    let arrangements = built_arrangements(install, appearance, gender, main, record);
    if !wielded.is_empty() {
        debug!("{file}: fights in the weapon set record {record:?}");
        commands.entity(body_node).insert(Weapons(wielded));
    }

    (record, arrangements, drawn)
}

#[cfg(test)]
mod switch_tests {
    use super::*;
    use paragon_core::game::combat::combat_data::{WeaponSet, WeaponStyle};

    /// #429: Daveth (`pre100cr_daveth`), made from his template with his bow in set 0 and his daggers in set 1, switched
    /// by the swap's handler (`HandleMessage_SwitchWeaponSetMessage` 0x006AB380 → `ForScript_SwitchWeaponSet`
    /// 0x006A8FA0 → `Equipment::SwitchToSet` 0x007977D0, which equips the daggers), shall then fight as a dual wielder:
    /// his weapon style is two weapons (`GetWeaponStyle` 0x006A3C30), so a swing's rows are keyed by the hands that struck
    /// (`GetSwingResults` 0x006A40D0); the figure drawn again in what he wears (`redraw_worn`) is built for that record
    /// (`RefreshWeaponStyleTrees` 0x006B8D40), its trees not the bow's, and its swing row's clip is found in them.
    #[test]
    fn a_bow_wielder_switched_to_daggers_is_built_and_swings_as_a_dual_wielder() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut rules = paragon_core::world::World::default();
        let hero = rules.hero();
        // CreateObject makes it in the controlled creature's area (0x00669550): the hero's.
        let module = rules.module();
        let area = rules.add(
            paragon_core::world::state::object::ObjectType::Area,
            "a",
            "a",
            module,
            paragon_core::math::Vec3::ZERO,
        );
        rules.place_mut(hero).unwrap().area = area;
        let daveth = crate::scripting::install_data::with_install_data(&mut rules, &install, |f| {
            let l = paragon_core::game::commands::Location {
                area,
                position: paragon_core::math::Vec3::ZERO,
                facing: 0.0,
                orientation: None,
            };
            paragon_core::world::objects::create::create_object(&mut f.game, 32, "pre100cr_daveth", l, "", true, 0)
        });
        assert_ne!(daveth, paragon_core::scripting::value::OBJECT_INVALID, "Daveth is made");
        let appearance = rules.model_state(daveth).map(|m| m.appearance);
        let figure = |rules: &paragon_core::world::World| {
            let worn = crate::creature::character::worn_items(rules, daveth);
            let main = base_item_of(&install, &worn, 0);
            let off = base_item_of(&install, &worn, 1);
            let record = weapon_record(&install, appearance, main, off);
            (record, built_arrangements(&install, appearance, 1, main, record))
        };
        let (bow, bow_trees) = figure(&rules);
        assert_ne!(bow, WeaponSet::DualWield, "drawn with his bow");
        crate::scripting::install_data::with_install_data(&mut rules, &install, |f| {
            paragon_core::gui::quickbar::handle_message_switch_weapon_set_message(&mut f.game, daveth);
        });
        let style = rules.creature(daveth).unwrap().combat.weapon_style();
        assert_eq!(style, WeaponStyle::DualWield, "his swings are keyed by hand");
        let (daggers, dagger_trees) = figure(&rules);
        assert_eq!(daggers, WeaponSet::DualWield, "drawn again with his daggers");
        // Fighting: the combat trees on, the weapons drawn.
        let fighting = &dagger_trees[1];
        assert_ne!(fighting, &bow_trees[1], "his fighting trees are the daggers'");
        let tree = daggers.trees().0.trim_end_matches(".anb");
        assert!(
            fighting.names().any(|n| n.eq_ignore_ascii_case(tree)),
            "the dual wield tree {tree} is in {:?}",
            fighting.names().collect::<Vec<_>>()
        );
    }
}
