//! The rings under the creatures and at the aim, which the engine makes effects of: a selection ring is an effect on
//! the creature it stands under (`selection_rings`, 0x006AAC50), the aimed ability's mark one placed at its location
//! (`aim_ring`).

use crate::creature::figure::HasFigure;
use crate::creature::update_gate::UpdateGate;
use crate::render::vfx::asset::EffectLibrary;
use crate::render::vfx::materials::VfxAssets;
use crate::render::vfx::playing::{VisualEffect, end, kept_life_of, spawn_visual};
use crate::render::vfx::start::{LocationAnchor, spawn_effect, spawn_location_anchor};
use crate::scripting::Draws;
use crate::scripting::objects::Drawings;
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::{abilities::held::Abilities, combat::CreatureData, party::PartyData};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::world::creature::selection_ring::Located;
use paragon_core::world::properties::set::CreatureProperties;
use paragon_core::world::state::{
    activity::Activity,
    object::{Object, ObjectType, model_state::ModelState},
    object_table::Objects,
    standing::Standing,
    timer::WorldClock,
};
use paragon_core::{gui::GameMode, world::creature::selection_ring};

/// On the effect that draws a creature's selection ring: the creature it stands under. The creature's [`Ring`] is the
/// other end, so it goes with the effect (the effect's nodes are the creature's children, and a shape change takes them
/// with the figure: the ring is drawn again for the new one).
#[derive(Component)]
#[relationship(relationship_target = Ring)]
pub(crate) struct RingOf {
    #[relationship]
    creature: Entity,
}

#[cfg(test)]
impl RingOf {
    pub(crate) fn new(creature: Entity) -> Self {
        Self { creature }
    }
}

/// The selection ring a creature stands in: the effect drawing it (a [`RingOf`]).
#[derive(Component)]
#[relationship_target(relationship = RingOf)]
pub(crate) struct Ring(Entity);

impl Ring {
    /// The effect drawing the ring.
    pub(crate) fn effect(&self) -> Entity {
        self.0
    }
}

/// What a creature keeps of its selection ring (`CCCreature` +0xA0C its row, the mode-and-activity it last saw) and of
/// the cursor (+0xA10): the engine's rings change only when a caller of the chooser runs, so these are what a run is
/// compared with.
#[derive(Component, Default)]
pub(crate) struct SelectionRing {
    held: Option<i64>,
    active: bool,
    targeted: bool,
    /// `SetLocation` was told on the creature since the rings last ran ([`ring_located`]): its held row is placed
    /// again.
    located: bool,
}

/// Part of `CCCreature::SetLocation` (0x006B6BC0), told on a creature ([`Located`]): the rings of its drawings marked for
/// [`selection_rings`] to place the held row again (0x006B6DE3) at the rings' point of the frame. A drawing with no
/// ring state yet is passed over, as the rings pass over a creature they meet first.
pub(crate) fn ring_located(located: On<Located>, objects: Query<&Drawings>, mut rings: Query<&mut SelectionRing>) {
    let Ok(drawings) = objects.get(located.entity) else {
        return;
    };
    for drawing in drawings.iter() {
        if let Ok(mut ring) = rings.get_mut(drawing)
            && !ring.located
        {
            ring.located = true;
        }
    }
}

/// The rings under the creatures: a creature's ring is the engine's own effect (`CCCreature` +0xA08 its handle, +0xA0C
/// its row), placed by 0x006A5F90 (the old one removed through `VfxManager::Remove`, the new made by
/// `VfxManager::Place` on the creature with no location) with the row 0x006AAC50 chooses (core's `selection_ring`,
/// whose tests are the contracts). 0x006AAC50's first test is the current game mode's slot 0x40 (the client's +0x114,
/// its +0x74), which takes every ring away where it answers no: `GameModeCombat`'s answers yes (0x004137C0);
/// `GameModeExplore`'s (0x0070B540) yes in combat (its +0x5C 1), or with the explore camera in the tactical view
/// (`CameraControllerExplore` slot 0x3C, 0x0076EF50: its +0x90, the view flag zc < 0.5, CAMERA.md), or with input state
/// 0x3A held; every other mode's (dialog, cutscene, GUI, ...) is the base's no (0x005C5E80). Input state 0x3A is
/// `RadialPartySelectMode`, read from [`crate::input::Inputs`]. The ring's cursor flag (+0xA10) is the party's common
/// attack target and its hostile flag (+0x4E8) the cached IsHostile, as below. The engine re-chooses only when a caller
/// asks (below), and `SetLocation` places the held row again after a move (0x006B6DE3, core's
/// `selection_ring::set_location`, told as [`Located`] and marked by [`ring_located`]). The slot 0x1D0 is
/// `CCCreature::IsDead` (0x006A3660: no stats, or the health at slot 0x120 below 1). The mode's slot 0x40 and each
/// creature's inputs are read over the rules by [`ring_creatures`].
pub(crate) fn selection_rings(
    In(seen): In<RingsSeen>,
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    mut objects: Query<(
        Entity,
        &Draws,
        Option<&Ring>,
        Option<&mut SelectionRing>,
        Option<&UpdateGate>,
        Option<Ref<HasFigure>>,
    )>,
    ids: Query<&paragon_core::world::state::object_table::ObjectId>,
    time: Res<Time>,
    roots: Query<Entity, With<LevelRoot>>,
) {
    let Ok(level_root) = roots.single() else { return };
    let RingsSeen {
        shown,
        paused_pass,
        creatures,
    } = &seen;
    for (entity, draws, ring, mut state, gate, figure) in &mut objects {
        // The creatures `CCCreature::SetLocation` was called on (0x006B6BC0) since the last run: each places its held
        // row again (0x006B6DE3). The mark is taken whether or not the creature's ring is chosen this frame.
        let located = match state.as_mut() {
            Some(s) if s.located => {
                s.located = false;
                true
            }
            _ => false,
        };
        let Some((id, creature)) = draws.id_in(&ids).and_then(|id| Some((id, creatures.get(&id)?))) else {
            continue;
        };
        let Some(mut state) = state else {
            commands.entity(entity).insert(SelectionRing::default());
            continue;
        };
        let inputs = creature.inputs;
        // The callers of `UpdateSelectionRing` (EFFECTS.md): the creature's update (`AIUpdate` 0x006BD4D0, 0x006BD6C7:
        // one the throttle let through, and not a `Combatant` +0xBD4), the paused pass, a model's build (force 1,
        // 0x006BE1CA) and the cursor coming onto or off the creature (`SetCursorTargeted` 0x006AAE00, 0x006AAE12).
        let updated = UpdateGate::dt(gate, time.delta_secs()).is_some() && creature.not_combatant;
        let built = figure.is_some_and(|f| f.is_changed());
        let cursor = state.targeted != inputs.targeted;
        if cursor {
            state.targeted = inputs.targeted;
        }
        // `SetActive` (0x006B5D90, 0x006B5E67) places the held row again or takes it away as the creature's activity
        // turns.
        let placement = if located {
            selection_ring::set_location(state.held)
        } else if inputs.active != state.active {
            state.active = inputs.active;
            selection_ring::set_active(state.held, state.active, *shown)
        } else if updated || *paused_pass || built || cursor {
            selection_ring::set_selection_vfx(state.held, selection_ring::update_selection_ring(inputs), built)
        } else {
            continue;
        };
        if state.held != placement.held {
            state.held = placement.held;
        }
        if placement.remove
            && let Some(r) = ring
        {
            end(&mut commands, r.0);
        }
        let Some(row) = placement.place else { continue };
        let size = library.space_of(&install.0, creature.appearance);
        let Some((asset, scale)) = library.effect(&install.0, &definitions.0, &mut assets, row, size) else {
            continue;
        };
        // `SetSelectionVfx` (0x006A5F90) places the ring through `VfxManager::Place` on the creature: not crust-bound,
        // it follows the creature (its rows are `FixedOrientation`, so it does not turn with it).
        let follows = (!crate::render::vfx::remote::crust_attached(&asset)).then_some(asset.row.fixed_orientation);
        let mut effect = spawn_effect(
            &mut commands,
            &mut assets.meshes,
            asset,
            entity,
            &[],
            level_root,
            None,
            scale,
            assets.settings.as_deref(),
        );
        effect.life = kept_life_of(&effect.asset);
        effect.follows = follows;
        spawn_visual(
            &mut commands,
            (Name::new(format!("ring {row} on {id}")), RingOf { creature: entity }),
            effect,
        );
    }
}

/// A creature as its ring is chosen, read over the rules for [`selection_rings`]: the chooser's inputs, its appearance,
/// and whether it is no `Combatant` (+0xBD4), whose update asks the chooser.
pub(crate) struct RingCreature {
    inputs: selection_ring::RingInputs,
    appearance: i32,
    not_combatant: bool,
}

/// What [`selection_rings`] reads of the rules in a frame: the mode's slot 0x40, whether the pass is a paused or held
/// world's, and each drawn creature by its id.
pub(crate) struct RingsSeen {
    shown: bool,
    paused_pass: bool,
    creatures: HashMap<u32, RingCreature>,
}

#[derive(SystemParam)]
pub(crate) struct RingInputs<'w, 's> {
    table: Res<'w, Objects>,
    mode: Res<'w, GameModeController>,
    clock: Res<'w, WorldClock>,
    party: Res<'w, PartyData>,
    abilities: Query<'w, 's, &'static Abilities>,
    creatures: Query<
        'w,
        's,
        (
            &'static Object,
            &'static CreatureData,
            Option<&'static ModelState>,
            Option<&'static CreatureProperties>,
            Option<&'static Standing>,
        ),
    >,
    activity: Query<'w, 's, (&'static Object, Option<&'static Activity>)>,
}

/// [`RingsSeen`] read over the rules: the mode's slot 0x40 (0x0070B540), the paused pass, and the inputs of
/// `UpdateSelectionRing` (0x006AAC50) for each creature drawn.
pub(crate) fn ring_creatures(
    objects: Query<&Draws>,
    read: RingInputs,
    camera: Option<Res<crate::camera::GameCamera>>,
    inputs: Res<crate::input::Inputs>,
) -> RingsSeen {
    // The mode's slot 0x40: combat, or explore with the camera in the tactical view (0x0070B540).
    let mode = read.mode.mode();
    let shown = matches!(mode, GameMode::Combat | GameMode::Explore)
        && paragon_core::world::creature::selection_ring::explore_mode_shows_rings(
            mode == GameMode::Combat,
            camera.is_some_and(|c| c.is_on() && c.controller.is_tactical_view()),
            // `Input::IsDown(0x3A)` (0x0070B573), input 58.
            inputs.is_down(paragon_core::input::tables::NumberedInput::RadialPartySelectMode),
        );
    let party = &read.party;
    let members = party.membership.active();
    let controlled = paragon_core::game::party::selection::controlled(party);
    // `CCParty::IsSelected` (0x006316D0) at 0x006AACBA: the party's whole selection, not the controlled creature alone.
    let selection = party.selection.ids();
    let controlled_has_ability = read
        .table
        .entity(controlled)
        .and_then(|entity| read.abilities.get(entity).ok())
        .is_some_and(|c| c.holds(selection_ring::ABILITY));
    // The pass of a world whose clocks are stopped (`UpdateObjectsPaused` 0x0064A100, 0x0064A18A, which
    // `ClientAIMaster::Update` 0x0064A2D0 runs on the app's byte +0x100 alone, 0x0064A2FC) chooses for every creature.
    let paused_pass = read.clock.world_clocks_stopped();
    let mut creatures = HashMap::default();
    for draws in &objects {
        let Ok((o, c, model, properties, standing)) = read.creatures.get(draws.0) else {
            continue;
        };
        let id = o.id;
        let bevy::platform::collections::hash_map::Entry::Vacant(entry) = creatures.entry(id) else {
            continue;
        };
        let state = read.table.entity(id).and_then(|entity| read.activity.get(entity).ok());
        let activity = state.and_then(|(_, activity)| activity);
        let dead = paragon_core::world::properties::health_from_properties(properties) <= 0;
        let active = activity.is_some_and(Activity::is_active);
        let interactive =
            activity.is_some_and(|a| a.active) && standing.is_some_and(paragon_core::world::interact::interactive);
        let inputs = selection_ring::RingInputs {
            mode_shows: shown,
            dead,
            active,
            party: members.contains(&id),
            selected: selection.contains(&id) && state.is_some_and(|(o, _)| o.kind == ObjectType::Creature),
            seen: c.seen_by_party,
            interactive,
            // The cached IsHostile byte (+0x4E8, 0x006AAD81): the relation (`GetGroupHostility` 0x0064B9A0, as
            // RestoreState 0x006A8AC0 calls it at 0x006A8BC8 and `OnGroupChanged` 0x006B8250) of the party's group
            // (party+0x1E4) to the creature's, read as 1, and 0 with no party (0x006A8BF1); a reaction override
            // (0x0064B900) is not part of it. A group not given is the constructor's -1 (0x00699670). Core keeps the
            // byte (`cache_hostility`).
            hostile: c.hostility.is_hostile,
            in_combat: c.combat.state().is_in_combat(),
            // The byte +0xA10 (0x006AAD8A) `SetCursorTargeted` (0x006AAE00) sets from `UpdateSelectedTargetMarker`
            // (0x00712700, core's `update_selected_target_marker`) on the party's common attack target and clears on
            // the one before.
            targeted: c.cursor_targeted,
            controlled_has_ability,
        };
        entry.insert(RingCreature {
            inputs,
            appearance: model.map_or(0, |m| m.appearance),
            not_combatant: c.profile.combatant == 0,
        });
    }
    RingsSeen {
        shown,
        paused_pass,
        creatures,
    }
}

/// The aimed ability's mark (aim.rs [`crate::input::aim::Mark`]; `UpdateAim` 0x00710F80): the engine's effect
/// `g_aimRing` (0x00C0679C), made by `VfxManager::Place` at a location with the model's scale (the record's +8) when
/// its row changes or a new aim begins (0x00C35E74), else moved there (`CCObject::SetPosition`) and, a cone's, turned
/// to its direction (slot 0x1C0); taken away (`VfxManager::Remove`) when there is none. Its rows have no size models
/// (Size1 0), so the owner's size changes nothing. The direction is the location's orientation (from the point back to
/// the caster): the model's +y laid along it, so that the cone (fxg_cone_p, opening along its -y) opens toward the
/// point. INFERRED: the slot 0x1C0's turn is not read; the cone was seen opening toward the cursor in vanilla, as here.
pub(crate) fn aim_ring(
    mut commands: Commands,
    area: Res<crate::input::aim::AimArea>,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    effects: Query<&VisualEffect>,
    mut anchors: Query<&mut Transform, With<LocationAnchor>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut placed: Local<Option<(Entity, Entity, i64, u32)>>,
) {
    let wanted = area.mark;
    let same = |p: &(Entity, Entity, i64, u32)| wanted.is_some_and(|m| (m.row, m.generation) == (p.2, p.3));
    if let Some(p) = placed.as_ref().filter(|p| !same(p)).copied() {
        if effects.contains(p.0) {
            end(&mut commands, p.0);
        } else if let Ok(mut e) = commands.get_entity(p.1) {
            e.try_despawn();
        }
        *placed = None;
    }
    let Some(mark) = wanted else { return };
    let rotation = mark.direction.filter(|d| *d != Vec2::ZERO).map_or(Quat::IDENTITY, |d| {
        Quat::from_rotation_z(f64::from(-d.x).atan2(f64::from(d.y)) as f32)
    });
    if let Some((_, anchor, _, _)) = *placed {
        if let Ok(mut place) = anchors.get_mut(anchor)
            && (place.translation != mark.at || place.rotation != rotation)
        {
            place.translation = mark.at;
            place.rotation = rotation;
        }
        return;
    }
    let Ok(level_root) = roots.single() else { return };
    let Some((asset, ratio)) = library.effect(&install.0, &definitions.0, &mut assets, mark.row, 0.0) else {
        return;
    };
    let anchor = spawn_location_anchor(
        &mut commands,
        format!("aim mark {}", mark.row),
        mark.at,
        rotation,
        level_root,
    );
    let mut effect = spawn_effect(
        &mut commands,
        &mut assets.meshes,
        asset,
        anchor,
        &[],
        level_root,
        None,
        mark.scale * ratio,
        assets.settings.as_deref(),
    );
    effect.life = kept_life_of(&effect.asset);
    effect.anchor = Some(anchor);
    let entity = spawn_visual(&mut commands, Name::new(format!("vfx {} aim", mark.row)), effect);
    *placed = Some((entity, anchor, mark.row, mark.generation));
}

/// Renders mod-requested [`paragon_plugin::world_draw::GroundDecalKind::MoveTarget`] overlays using the
/// game's own animated Movement Indicator VFX (`vfx_base` row `30000`, `SR_MOV`), untinted gold when
/// affordable and crimson-multiplied when beyond reach or unreachable.
pub(crate) fn mod_move_targets(
    mut commands: Commands,
    draw: Option<Res<paragon_plugin::world_draw::ModWorldDraw>>,
    install: Option<Res<Install>>,
    definitions: Option<Res<MaterialDefinitions>>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    effects: Query<&VisualEffect>,
    mut anchors: Query<&mut Transform, With<LocationAnchor>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut placed: Local<Option<(Entity, Entity, bool)>>,
) {
    let wanted = draw.as_deref().and_then(|d| {
        d.overlays().iter().find_map(|overlay| match overlay {
            paragon_plugin::world_draw::WorldOverlay::GroundDecal {
                center,
                kind: paragon_plugin::world_draw::GroundDecalKind::MoveTarget,
                color,
                ..
            } => {
                let s = color.to_srgba();
                let red = s.red > 0.5 && s.green < 0.45;
                Some((Vec3::new(center.x, center.y, center.z), red))
            }
            _ => None,
        })
    });

    // Clear when hidden, when tone switches (gold <-> red), or if the spawned VFX entity vanished (area change).
    let keep = placed
        .as_ref()
        .is_some_and(|&(ent, _, was_red)| wanted.is_some_and(|(_, red)| red == was_red) && effects.contains(ent));
    if !keep && let Some((ent, anchor, _)) = placed.take() {
        if effects.contains(ent) {
            end(&mut commands, ent);
        } else if let Ok(mut e) = commands.get_entity(anchor) {
            e.try_despawn();
        }
    }

    let Some((at, red)) = wanted else { return };
    if let Some((_, anchor, _)) = *placed {
        if let Ok(mut place) = anchors.get_mut(anchor)
            && place.translation != at
        {
            place.translation = at;
        }
        return;
    }

    let (Ok(level_root), Some(install), Some(definitions)) = (roots.single(), install, definitions) else {
        return;
    };
    let row = i64::from(paragon_core::game::move_marker::MOVEMENT_INDICATOR);
    let loaded = if red {
        library.effect_color_multiplied(
            &install.0,
            &definitions.0,
            &mut assets,
            row,
            0.0,
            Vec4::new(1.0, 0.16, 0.12, 1.0),
        )
    } else {
        library.effect(&install.0, &definitions.0, &mut assets, row, 0.0)
    };
    let Some((asset, ratio)) = loaded else { return };
    let anchor = spawn_location_anchor(
        &mut commands,
        "mod move target".to_owned(),
        at,
        Quat::IDENTITY,
        level_root,
    );
    let mut effect = spawn_effect(
        &mut commands,
        &mut assets.meshes,
        asset,
        anchor,
        &[],
        level_root,
        None,
        ratio,
        assets.settings.as_deref(),
    );
    effect.life = kept_life_of(&effect.asset);
    effect.anchor = Some(anchor);
    let entity = spawn_visual(&mut commands, Name::new("vfx mod move target"), effect);
    *placed = Some((entity, anchor, red));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A creature's ring is the other end of its effect's relationship: the effect gone (its root a child of the
    /// creature, so taken by a shape change), the creature has no ring left to keep, and the ring system draws it for
    /// the new figure.
    #[test]
    fn a_ring_goes_with_its_effect() {
        let mut world = World::new();
        let creature = world.spawn_empty().id();
        let effect = world.spawn(RingOf { creature }).id();
        assert_eq!(world.get::<Ring>(creature).map(|r| r.0), Some(effect));
        world.entity_mut(effect).despawn();
        assert!(world.get::<Ring>(creature).is_none());
    }

    /// The pass that chooses a ring for every creature is `UpdateObjectsPaused` (0x0064A100), the branch
    /// `ClientAIMaster::Update` (0x0064A2D0) takes on the stopped byte (app +0x100, the test at 0x0064A2FC): taken while
    /// the pause stops the clocks, and not once a cut's leave has let them go (`GameModeCutscene::Leave` 0x00692450 at
    /// 0x006925F5) with the pause flag still set.
    #[test]
    fn the_paused_pass_is_taken_by_the_stopped_byte_and_not_by_the_pause_flag() {
        use bevy::ecs::system::RunSystemOnce;

        fn paused_pass(world: &mut World) -> bool {
            world.run_system_once(ring_creatures).unwrap().paused_pass
        }

        let mut world = World::new();
        paragon_core::world::World::install(&mut world);
        world.init_resource::<crate::input::Inputs>();
        assert!(!paused_pass(&mut world), "the clocks running");

        assert!(paragon_core::world::World::from_ecs_mut(&mut world).set_paused(true, false));
        assert!(paused_pass(&mut world), "paused: the clocks stopped");

        // A cut entered and left under the pause: its leave starts the clocks, the pause flag standing.
        let mut clock = world.resource_mut::<WorldClock>();
        clock.set_held(true);
        assert!(clock.world_clocks_stopped());
        clock.set_held(false);
        assert!(clock.paused() && !clock.world_clocks_stopped());
        assert!(!paused_pass(&mut world), "the clocks run under the pause flag");
    }
}
