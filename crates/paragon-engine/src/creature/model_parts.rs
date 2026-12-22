//! What level.rs marks on a creature's model nodes for the effects that play on it: a node's crust hook, and a part's
//! physics file; read by render/vfx, the scripting that holds a projectile at a hook and the camera fade.

use bevy::prelude::*;

/// A crust hook of a creature's model: its MMHNodeCrustHookID (crusts.gda's ids: 1 Default,
/// 2 Right Cast, 3 Left Cast, 4 Root, 5 Head ...), set where level.rs spawns the node.
#[derive(Component, Clone, Copy, Debug)]
#[component(storage = "SparseSet")]
pub struct CrustHook(pub u8);

/// A crust hook of the face model a full-face helmet took off the figure, which nothing else on the figure has (5,
/// Head). Kept apart from [`CrustHook`] because only visual effects may see it: the look-at, the projectiles and the
/// posed model read the hooks the exe's model has.
///
/// INTENTIONAL IMPROVEMENT OVER VANILLA (documented in `docs/DIFFERENCES.md`, #628 -- do not revert for vanilla parity):
/// `CAppearance::HeadModels` (0x0074B010) loads only the eyes under such a helmet, so the exe's model has no hook 5 and
/// an effect on it (War Cry's ring) makes no copy (`ObjectNodeCrustBlueprint::Instantiate` 0x005B3080).
#[derive(Component, Clone, Copy, Debug)]
#[component(storage = "SparseSet")]
pub struct HiddenFaceHook(pub u8);

/// The hooks a visual effect attaches to: the model's own and those of a face hidden by a full-face helmet.
pub type EffectHooks = AnyOf<(&'static CrustHook, &'static HiddenFaceHook)>;

/// Root entity of a held weapon or shield attached to a creature's bone (`AttachWeaponToNode`
/// 0x00A66B70). A weapon is an `Object` of its own with its own `CrustHookMap`: its crust hooks
/// belong only to effects placed on the weapon itself (where the effect's `owner` is this holder),
/// never to the wearer's crust effects or posed `ModelState::crust_nodes`.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct WeaponHolder;

/// Collects every [`CrustHook`] belonging to `owner`'s own `Object` hierarchy (depth-first
/// pre-order), stopping at any strict descendant [`WeaponHolder`] so a held weapon's hooks
/// (such as a staff's `CrustHook1`) never leak into the wearer's crust effects while effects placed
/// directly on a [`WeaponHolder`] still collect the weapon's own hooks.
pub fn collect_owner_hooks(
    collected: &mut Vec<(u8, Entity)>,
    owner: Entity,
    children: &Query<&Children>,
    hooks: &Query<&CrustHook>,
    weapon_holders: &Query<(), With<WeaponHolder>>,
) {
    collect_hooks(collected, owner, children, weapon_holders, |entity| {
        hooks.get(entity).ok().map(|hook| hook.0)
    });
}

/// [`collect_owner_hooks`] for a visual effect, which also attaches to a [`HiddenFaceHook`].
pub fn collect_effect_hooks(
    collected: &mut Vec<(u8, Entity)>,
    owner: Entity,
    children: &Query<&Children>,
    hooks: &Query<EffectHooks>,
    weapon_holders: &Query<(), With<WeaponHolder>>,
) {
    collect_hooks(collected, owner, children, weapon_holders, |entity| {
        let (own, hidden) = hooks.get(entity).ok()?;
        own.map(|hook| hook.0).or(hidden.map(|hook| hook.0))
    });
}

fn collect_hooks(
    collected: &mut Vec<(u8, Entity)>,
    owner: Entity,
    children: &Query<&Children>,
    weapon_holders: &Query<(), With<WeaponHolder>>,
    hook_of: impl Fn(Entity) -> Option<u8>,
) {
    collected.clear();
    let mut stack = Vec::new();
    if let Ok(direct) = children.get(owner) {
        stack.extend(direct.iter().rev());
    }
    while let Some(entity) = stack.pop() {
        if weapon_holders.contains(entity) {
            continue;
        }
        if let Some(hook) = hook_of(entity) {
            collected.push((hook, entity));
        }
        if let Ok(kids) = children.get(entity) {
            stack.extend(kids.iter().rev());
        }
    }
}

/// A model part's physics file (`<model>.phy`), where level.rs spawns the part: what an effect's emitters with an
/// attachment ("emat") are born on is the shapes of the owner's parts (`bind_shapes`; lib-agent-2's emat notes,
/// 0x0054DD80). `scope` is the entity whose descendants are the part's nodes; `order` the part's place in the
/// merge (a later part's shapes replace an earlier part's under the same bone, 0x00571670); `item` a weapon or shield,
/// an object of its own, not in its wielder's list.
#[derive(Component, Clone, Debug)]
pub struct PhysicsPart {
    pub model: String,
    pub scope: Entity,
    pub order: u32,
    pub item: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_owner_hooks_excludes_held_weapon_hooks_from_wearer_and_keeps_them_for_weapon() {
        let mut world = World::new();
        let wearer = world.spawn(Name::new("wearer")).id();
        let body = world.spawn((Name::new("body"), ChildOf(wearer))).id();
        let chest_hook = world.spawn((Name::new("CrustHook1"), CrustHook(1), ChildOf(body))).id();
        let hand_bone = world.spawn((Name::new("RightHand"), ChildOf(body))).id();
        let weapon = world
            .spawn((Name::new("w_stf_st01a_0 held"), WeaponHolder, ChildOf(hand_bone)))
            .id();
        let staff_hook = world
            .spawn((Name::new("CrustHook2"), CrustHook(1), ChildOf(weapon)))
            .id();

        let mut system_state: bevy::ecs::system::SystemState<(
            Query<&Children>,
            Query<&CrustHook>,
            Query<(), With<WeaponHolder>>,
        )> = bevy::ecs::system::SystemState::new(&mut world);
        let (children, hooks, weapon_holders) = system_state.get(&world).unwrap();

        let mut wearer_hooks = Vec::new();
        collect_owner_hooks(&mut wearer_hooks, wearer, &children, &hooks, &weapon_holders);
        assert_eq!(wearer_hooks, vec![(1, chest_hook)]);

        let mut weapon_hooks = Vec::new();
        collect_owner_hooks(&mut weapon_hooks, weapon, &children, &hooks, &weapon_holders);
        assert_eq!(weapon_hooks, vec![(1, staff_hook)]);
    }

    /// Improvement over the exe (#628): effects find the hook of a face hidden by a full-face helmet; the other
    /// readers of the figure's hooks do not.
    #[test]
    fn only_effects_see_a_hidden_faces_hook() {
        let mut world = World::new();
        let wearer = world.spawn_empty().id();
        let neck = world.spawn((CrustHook(6), ChildOf(wearer))).id();
        let face = world.spawn((HiddenFaceHook(5), ChildOf(wearer))).id();

        let mut system_state: bevy::ecs::system::SystemState<(
            Query<&Children>,
            Query<&CrustHook>,
            Query<EffectHooks>,
            Query<(), With<WeaponHolder>>,
        )> = bevy::ecs::system::SystemState::new(&mut world);
        let (children, own, effect, weapon_holders) = system_state.get(&world).unwrap();

        let mut hooks = Vec::new();
        collect_owner_hooks(&mut hooks, wearer, &children, &own, &weapon_holders);
        assert_eq!(hooks, vec![(6, neck)]);
        collect_effect_hooks(&mut hooks, wearer, &children, &effect, &weapon_holders);
        assert_eq!(hooks, vec![(6, neck), (5, face)]);
    }
}
