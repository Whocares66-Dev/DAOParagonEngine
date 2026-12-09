//! Pair crust hook copies and attach effects to their owner's model.
use super::bindings::is_followed_actor_emitter;
use crate::creature::model_parts::CrustHook;
use crate::render::vfx::asset::EffectAsset;
use crate::render::vfx::playing::VisualEffect;
use bevy::prelude::*;

fn item_crust_hook(items: &[paragon_assets::EffectItem], item: &paragon_assets::EffectItem) -> Option<u8> {
    std::iter::successors(Some(item), |i| i.parent.and_then(|p| items.get(p))).find_map(|i| i.crust_hook)
}

/// By item and then by copy, the bone a crust effect's type-4 emitters are born on (0x0054B760): the parent of the
/// owner's hook node that the copy is paired with (the copy's own, as [`super::spawn_effect`] pairs them), by its name in
/// lower case; none where the pairing was refused ([`hooks_pair`]: no copy has an attach dependency to read the hook
/// from).
pub(super) fn hook_bones(
    asset: &EffectAsset,
    owner_hooks: &[(u8, Entity)],
    parents: &Query<&ChildOf>,
    names: &Query<&Name>,
) -> Vec<Vec<Option<String>>> {
    if !asset.row.crust {
        return Vec::new();
    }
    let items = &asset.effect.items;
    if !items.iter().any(is_followed_actor_emitter) {
        return Vec::new();
    }
    if !hooks_pair(items, owner_hooks) {
        return Vec::new();
    }
    items
        .iter()
        .map(|item| {
            let Some(hook_id) = is_followed_actor_emitter(item)
                .then(|| item_crust_hook(items, item))
                .flatten()
            else {
                return Vec::new();
            };
            hooks_of(owner_hooks, hook_id)
                .map(|hook| {
                    let bone = parents.get(hook).ok()?.parent();
                    Some(names.get(bone).ok()?.as_str().to_ascii_lowercase())
                })
                .collect()
        })
        .collect()
}

/// `Object::AttachEffectObject` (0x00543BD0), the owner model's slot 0xDC, which `AttachToOwnerModel` (0x0079D690)
/// calls for a crust-attached effect ([`crate::render::vfx::remote::crust_attached`]): the effect's root is moved from
/// the owner to the owner's node named GOB
/// ([`paragon_core::rendering::visual_effect::placement::attach_effect_object`], over the owner's nodes depth first,
/// each before its children), a child of it with no offset; where the owner has no such node the effect is attached to
/// nothing and stays in the level's space. Its hooks are already paired with the owner's by [`super::spawn_effect`].
pub(super) fn attach_effect_object(
    commands: &mut Commands,
    effect: &VisualEffect,
    children: &Query<&Children>,
    names: &Query<&Name>,
    level_root: Entity,
) {
    use paragon_core::rendering::visual_effect::placement::EFFECT_OBJECT_NODE;
    let parent = children
        .iter_descendants_depth_first(effect.owner)
        .find(|&node| {
            names
                .get(node)
                .is_ok_and(|name| name.as_str().eq_ignore_ascii_case(EFFECT_OBJECT_NODE))
        })
        .unwrap_or(level_root);
    commands.entity(effect.root).insert(ChildOf(parent));
}

/// The owner's hooks of an id, in the order the owner holds them (the crust map's vector for the id, 0x00563450).
pub(super) fn hooks_of(owner_hooks: &[(u8, Entity)], id: u8) -> impl Iterator<Item = Entity> + '_ {
    owner_hooks.iter().filter(move |h| h.0 == id).map(|h| h.1)
}

/// Whether a crust effect's hook copies are paired with the owner's hooks: `CrustHookMap::AttachObject` (0x00562FE0)
/// pairs none where `HasSameNodeCounts` (0x00562E50,
/// [`paragon_core::rendering::visual_effect::placement::has_same_node_counts`]) refuses, the effect's map asked about
/// the owner's (0x00543C10-0x00543C27). The effect's map holds every copy made of every hook item, under the item's id
/// (`ObjectNodeCrustBlueprint::InstantiateHook` 0x005B3180 files each copy with `Object::AddCrustNode` 0x0054EA50; the
/// node `Instantiate` 0x005B3080 hangs the copies on is filed nowhere), so two hook items of one id hold twice the
/// owner's hooks of it and the whole pairing is refused, every id's.
pub(super) fn hooks_pair(items: &[paragon_assets::EffectItem], owner_hooks: &[(u8, Entity)]) -> bool {
    if owner_hooks.is_empty() {
        return true;
    }
    let mut seen = [false; 256];
    items
        .iter()
        .filter_map(|item| item.crust_hook)
        .all(|id| !std::mem::replace(&mut seen[usize::from(id)], true) || !owner_hooks.iter().any(|h| h.0 == id))
}

/// By item, how many copies of it the effect makes: a crust hook's subtree is made once per hook of its id on the owner
/// (`ObjectNodeCrustBlueprint::Instantiate` 0x005B3080: one copy per `CrustHookMap::GetNodeCount`, 0x00562E10), so none
/// where the owner has no hook of the id; any other node, one. A copy pairs with the owner's hook of its own index
/// (`CrustHookMap::AttachObject` 0x00562FE0: the parent's node i with the child's node i, unless [`hooks_pair`]
/// refuses; `DetachObject` 0x00563270 and `Tidy` 0x005633C0 are the entities' despawn).
pub(super) fn copy_counts(
    items: &[paragon_assets::EffectItem],
    crust: bool,
    hooks: impl Fn(u8) -> usize,
) -> Vec<usize> {
    items
        .iter()
        .map(|item| {
            if !crust {
                return 1;
            }
            item_crust_hook(items, item).map_or(1, &hooks)
        })
        .collect()
}

pub(super) fn collect_owner_hooks(
    collected: &mut Vec<(u8, Entity)>,
    owner: Entity,
    children: &Query<&Children>,
    hooks: &Query<&CrustHook>,
) {
    collected.clear();
    collected.extend(
        children
            .iter_descendants(owner)
            .filter_map(|e| hooks.get(e).ok().map(|h| (h.0, e))),
    );
}
