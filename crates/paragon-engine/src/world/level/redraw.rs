//! A creature drawn again where it stands: an appearance changed, a cut's clothes, the hero's looks.

use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::scripting::objects::Draws;
use crate::scripting::performer::{Performer, Stance};
use crate::world::level::Install;
use crate::world::level::creature_spawn::{ClipTree, DrawnAs};
use crate::world::level::hero::{Player, Walker, redraw_character};
use bevy::prelude::*;
use paragon_core::animation::{playing::PlayingRows, trees::TreeSet};
use paragon_core::game::combat::CreatureData;
use paragon_core::game::items::list_item_location::Holdings;
use paragon_core::game::items::{ItemData, preserves_animation};
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::{ObjectId, Objects};

impl DrawnAs {
    /// Whether this non-player drawing will be replaced at the end of the world pass.
    pub(crate) fn needs_redraw(&self, appearance: i32) -> bool {
        appearance > 0 && appearance != self.0
    }
}

/// A move found a stale drawing. Schedule the redraw check even if this drawing was
/// bound after the last change to the object's model. The drawing takes this tag with it.
#[derive(Component)]
pub(crate) struct MoveAfterRedraw;

/// A creature whose appearance or gender the scripts changed (`SetAppearanceType` 0x00674C80, `SetCreatureGender`
/// 0x0065A470 -> `CCCreature::SetAppearance` 0x006C1400) let go, for `draw_made` to draw again from its appearance;
/// the hero is redrawn in place (`redraw_hero`). Skip the scan when no object, model, or creature changed and no move
/// requested a redraw.
pub fn redraw_changed(
    mut commands: Commands,
    objects: Query<(&Object, &ModelState, Option<&CreatureData>)>,
    changed: Query<
        (),
        Or<(
            Changed<Object>,
            Changed<ModelState>,
            Changed<CreatureData>,
            Changed<MoveAfterRedraw>,
        )>,
    >,
    creatures: Query<(Entity, &Draws, &DrawnAs, Option<&ClipTree>), Without<Player>>,
) {
    if changed.is_empty() {
        return;
    }
    for (entity, object, drawn, tree) in &creatures {
        let Ok((o, m, creature)) = objects.get(object.0) else {
            continue;
        };
        let gender = paragon_core::world::creature::appearance::gender(creature);
        let gender_changed = tree.is_some_and(|t| gender > 0 && t.gender > 0 && gender != t.gender);
        if drawn.needs_redraw(m.appearance) || gender_changed {
            info!(
                "{} changes shape: appearance {} to {} (gender {:?} to {})",
                o.tag,
                drawn.0,
                m.appearance,
                tree.map(|t| t.gender),
                gender,
            );
            commands.entity(entity).despawn();
        }
    }
}

/// The inventory byte of the cut a creature is drawn for (`CreatureData::cut_worn`); absent for one drawn in
/// everything.
#[derive(Component)]
pub struct DrawnWorn(Option<i32>);

/// The same item can be recoloured without changing slots or IDs. Holdings is
/// already sorted by slot. Stack counts do not affect the model.
type WornSlot = (i32, u32, Option<(i32, u8)>);

#[derive(Component, PartialEq, Eq, Debug)]
pub struct DrawnEquipped(Vec<WornSlot>);

/// What an area's creature wore when its template's read had equipped it, for a figure drawn from that template alone
/// before the creature was made, or when a save (or the save tree of an area left before) restored it, for a figure
/// drawn as saved (`area_contents::creatures::make_creatures`): the figure's clothes. A script that runs between that
/// read and the figure's first frame can leave the creature in other things (an area's load event that equips it, its
/// SPAWN's scaling of its items' materials), which `redraw_worn`'s first snapshot would take as what is drawn. Checked
/// against what it wears then, once, and let go.
#[derive(Component)]
pub struct DrawnIn(pub(super) Vec<paragon_assets::LookItem>);

/// How `draw_figures` carries out a queued [`Redress`] for a non-player creature.
pub(super) enum RedressMode {
    /// Full body/skeleton rebuild (armor, appearance, gender, or cutscene clothing changed, or no live figure yet).
    Full(Option<KeptBody>),
    /// Weapon-only swap (`BuildModel` 0x006BDC70 -> `0x006B19B0`): replace weapon holders in place on the live
    /// skeleton without tearing down the figure, `AnimationGraph`, `AnimationPlayer`, or `ClipSet`.
    WeaponsOnly,
}

/// A creature to be drawn again where it stands (`redraw_worn`), its entity kept, as a cut holds it: `draw_figures`
/// dresses it, in these looks.
#[derive(Component)]
pub struct Redress(pub(super) paragon_assets::Look, pub(super) RedressMode);

impl Redress {
    pub(super) fn is_weapons_only(&self) -> bool {
        matches!(self.1, RedressMode::WeaponsOnly)
    }

    pub(super) fn take_kept(&mut self) -> Option<KeptBody> {
        match &mut self.1 {
            RedressMode::Full(kept) => kept.take(),
            RedressMode::WeaponsOnly => None,
        }
    }
}

/// Whether `entity` already has a live figure whose skeleton bones and LOD table support an in-place weapon swap.
fn can_swap_weapons_in_place(world: &World, entity: Entity) -> bool {
    let Some(figure) = world.get::<crate::creature::figure::HasFigure>(entity) else {
        return false;
    };
    let figure = figure.entity();
    world
        .get::<crate::world::level::creature_spawn::WeaponBones>(figure)
        .is_some()
        && world.get::<crate::creature::model_lod::ModelLods>(figure).is_some()
}

/// Replaces only the weapon-attachment holders on `entity`'s live figure (`BuildModel` 0x006BDC70 ->
/// `0x006B19B0` -> `EquipWeaponModel` 0x006A6940), keeping the skeleton, body/head meshes, `AnimationGraph`,
/// `AnimationPlayer`, `ClipSet`, `LookAt`, `FaceRig`, and `BodyShapes` untouched so active animation blends
/// continue smoothly without snapping.
///
/// Returns `true` if the weapon swap was applied in place, or `false` if the caller should fall back to a full
/// figure rebuild.
pub(super) fn swap_weapons_in_place(
    In((entity, look)): In<(Entity, paragon_assets::Look)>,
    mut batch: crate::world::level::drawing::DrawBatch,
    install: Option<Res<Install>>,
    settings: Option<Res<crate::settings::Settings>>,
    roots: Query<Entity, With<crate::world::level::LevelRoot>>,
    mut creatures: Query<(
        &Transform,
        &crate::creature::figure::HasFigure,
        Option<&Draws>,
        Option<&mut Performer>,
        Has<Player>,
        Has<crate::conversation::cutscene::Acting>,
    )>,
    mut figures: Query<(
        &crate::world::level::creature_spawn::WeaponBones,
        Option<&crate::world::level::creature_spawn::Weapons>,
        &mut crate::creature::model_lod::ModelLods,
    )>,
    objects: Query<&CreatureData>,
) -> bool {
    let Some(install) = install else {
        return false;
    };
    let Ok(root) = roots.single() else {
        return false;
    };
    let Ok((at, has_figure, draws, performer, is_player, acting)) = creatures.get_mut(entity) else {
        return false;
    };
    if is_player && settings.as_deref().is_some_and(|s| s.startup.character.is_some()) {
        return false;
    }
    let figure_entity = has_figure.entity();
    let Ok((weapon_bones, old_weapons, mut model_lods)) = figures.get_mut(figure_entity) else {
        return false;
    };
    let Ok(weapons) = crate::creature::character::assemble_weapons(&install.0, &look) else {
        return false;
    };
    let drawn_hands = if acting {
        (false, false)
    } else {
        draws.and_then(|d| objects.get(d.0).ok()).map_or((false, false), |c| {
            (c.combat.main_hand_drawn(), c.combat.off_hand_drawn())
        })
    };
    batch.with_drawing(&install.0, root, |d| {
        // Mid-gameplay weapon swaps load synchronously so the new weapons appear on the swap frame without popping.
        d.loader.stream_async = false;
        if let Some(old_weapons) = old_weapons {
            for w in &old_weapons.0 {
                d.commands.entity(w.holder).despawn();
            }
            d.commands
                .entity(figure_entity)
                .remove::<crate::world::level::creature_spawn::Weapons>();
        }
        let lighting = match d.lights {
            Some(lights) => lights.for_figure(d.ground, at.translation + Vec3::Z, d.ambient, d.fills_from),
            None => crate::world::level::lights::ObjectLighting {
                ambient: d.ambient,
                ..default()
            },
        };
        let mut new_weapon_lods = Vec::new();
        let (wielded, _) = crate::world::level::creature_spawn::spawn_weapon_holders(
            d.loader,
            d.commands,
            d.bindposes,
            &lighting,
            weapon_bones,
            weapons,
            drawn_hands,
            &mut new_weapon_lods,
        );
        let drawn_lod = model_lods.replace_weapon_meshes(new_weapon_lods.clone());
        for &(mesh, levels) in &new_weapon_lods {
            if levels & paragon_core::rendering::model_node::level_bit(drawn_lod) == 0 {
                d.commands.entity(mesh).insert(Visibility::Hidden);
            }
        }
        if !wielded.is_empty() {
            d.commands
                .entity(figure_entity)
                .insert(crate::world::level::creature_spawn::Weapons(wielded));
        }
        if !acting && let Some(mut performer) = performer {
            performer.hung = drawn_hands;
        }
        if is_player {
            d.commands.entity(entity).insert(HeroDrawnFrom(Some(look)));
        }
    });
    true
}

/// Whether two [`paragon_assets::Look`] values differ only in weapon slots (`SLOT_MAIN`, `SLOT_OFFHAND`,
/// `SLOT_RANGEDAMMO`), allowing an in-place weapon swap without rebuilding the skeleton or body meshes.
fn look_weapons_only(old: &paragon_assets::Look, new: &paragon_assets::Look) -> bool {
    old.appearance == new.appearance
        && old.gender == new.gender
        && old.head_morph == new.head_morph
        && old.player_form == new.player_form
        && old.hair_color == new.hair_color
        && old.skin_tint == new.skin_tint
        && old.eyes_color == new.eyes_color
        && old.body_tint == new.body_tint
        && old.body_tint_mask == new.body_tint_mask
        && old.tattoo_tint == new.tattoo_tint
        && old.tattoo == new.tattoo
        && old.head_rows == new.head_rows
        && preserves_animation(&old.equipment, &new.equipment, |item| item.slot)
}

/// A rebuilt graph has different node indices. Keep the animation base and, for a hand change,
/// the playhead of its current clip, never the node index of the old graph.
pub(super) struct KeptBody {
    rows: PlayingRows,
    preserve: bool,
    active: Option<bevy::animation::ActiveAnimation>,
}

impl KeptBody {
    fn capture(world: &World, entity: Entity, preserve: bool) -> Option<Self> {
        let rows = crate::creature::clipset::rows_in(world, entity)?.clone();
        let active = world
            .get::<ClipSet>(entity)?
            .main()
            .and_then(|node| world.get::<AnimationPlayer>(entity)?.animation(node).copied());
        Some(Self { rows, preserve, active })
    }

    pub(super) fn restore(mut self, world: &mut World, entity: Entity) {
        let Some(&Draws(holder)) = world.get::<Draws>(entity) else {
            return;
        };
        let Some(&ObjectId(object)) = world.get::<ObjectId>(holder) else {
            return;
        };
        let Some(performer) = world.get::<Performer>(entity) else {
            return;
        };
        *self.rows.trees_mut() = performer.clips.trees().clone();
        let row = self.rows.current();
        world.entity_mut(holder).insert(self.rows);
        if self.preserve
            && let Some(active) = self.active
        {
            world
                .run_system_cached_with(resume_clip, (entity, row, active))
                .expect("restore a rebuilt figure");
        }
        crate::scripting::rules::with_tables(world, |game| {
            paragon_core::animation::playing::model_rebuilt(game, object, self.preserve);
        });
        world
            .run_system_cached(crate::scripting::performer::play_rows::show_played)
            .expect("show a rebuilt figure");
    }
}

fn resume_clip(
    In((entity, row, active)): In<(Entity, i32, bevy::animation::ActiveAnimation)>,
    install: Res<Install>,
    mut assets: crate::scripting::performer::clips::RowAssets,
    mut figures: Query<
        (
            &mut Performer,
            &mut ClipSet,
            &mut AnimationPlayer,
            &mut AnimationGraphHandle,
            &crate::world::level::ClipRest,
        ),
        With<ClipTree>,
    >,
) {
    let Ok((mut performer, mut set, mut player, mut graph, rest)) = figures.get_mut(entity) else {
        return;
    };
    let found = assets
        .load_row_into(
            &install.0,
            &mut graph,
            rest,
            &mut performer,
            row,
            Some(&mut set),
            crate::scripting::performer::clips::RowLookup::WithReplacement,
        )
        .map(|(node, _)| node);
    let Some(node) = resumed_node(found, row, performer.pause) else {
        return; // The movement tree has no row clip. The walker supplies its cycles.
    };
    *set.show(&mut player, row, node, std::time::Duration::ZERO, true) = active;
}

/// The node a rebuilt figure takes its playing row up on: `found`, the row's clip over the figure's trees as they are
/// now, the pause's like any other row's (`AnimBase::PlayAnimationById` 0x00A5E670 finds every row's tree by
/// `FindTreeNameForClip` 0x00A5E730, so a tree put before the appearance's that has a `pause` node, as a mode's
/// `ShieldWall.anb`, gives the pause its clip); where no tree has the row, the figure's own pause node for the pause
/// and none for any other row.
fn resumed_node(found: Option<AnimationNodeIndex>, row: i32, pause: AnimationNodeIndex) -> Option<AnimationNodeIndex> {
    found.or_else(|| (row == PAUSE_ROW).then_some(pause))
}

/// A creature other than the hero whose cut or equipment changed what it wears, drawn again in place where that
/// changes its looks (Actor::Bind's IsDifferentFrom 0x00747EF0, then SetAppearance; `OnItemEquipped` 0x006C16E0 for
/// armour/robes/weapons). The hero's is `redraw_hero`. Its looks are core's read of the creature's equipment over the
/// rules' world ([`crate::creature::character::worn_items`]); its writes are commands. The initial snapshot is taken once,
/// and with it a figure drawn from its template alone is checked against what its creature wears by then ([`DrawnIn`]):
/// the exe builds a creature's model from its equipment as it is and tells the appearance of every equip
/// (`OnItemEquipped` 0x006C16E0), whenever a script makes it. Later frames check changes to holdings, equipped items
/// and cut state.
pub fn redraw_worn(
    mut commands: Commands,
    install: Res<Install>,
    objects: Query<(
        &Object,
        &ModelState,
        Ref<Holdings>,
        Option<Ref<CreatureData>>,
        Option<&paragon_core::world::properties::set::CreatureProperties>,
    )>,
    table: Res<Objects>,
    items: Query<(&Object, &ItemData)>,
    changed: Query<(), Or<(Changed<CreatureData>, Changed<Holdings>)>>,
    changed_items: Query<(), Changed<ItemData>>,
    untracked: Query<(), (With<DrawnAs>, Without<Player>, Without<DrawnEquipped>)>,
    creatures: Query<
        (
            Entity,
            &Draws,
            Option<&DrawnWorn>,
            Option<&DrawnEquipped>,
            Option<&DrawnIn>,
        ),
        (With<DrawnAs>, Without<Player>),
    >,
) {
    use crate::creature::character::template_look;
    use paragon_core::animation::character::{cut_keeps, wears_otherwise};
    let items_changed = !changed_items.is_empty();
    if !items_changed && changed.is_empty() && untracked.is_empty() {
        return;
    }
    for (entity, object, drawn, prev_equipped, drawn_in) in &creatures {
        let Ok((o, model, worn, creature, properties)) = objects.get(object.0) else {
            continue;
        };
        let needs_snapshot = prev_equipped.is_none();
        let holdings_changed = worn.is_changed()
            || (items_changed
                && worn
                    .equipped
                    .values()
                    .any(|&id| table.entity(id).is_some_and(|e| changed_items.contains(e))));
        let creature_changed = creature.as_ref().is_some_and(DetectChanges::is_changed);
        if !needs_snapshot && !holdings_changed && !creature_changed {
            continue;
        }
        let slot_looks = creature.as_deref().map(|c| &c.slot_looks);
        let now = creature.as_deref().and_then(|c| c.cut_worn);
        let was = drawn.and_then(|d| d.0);
        let equipped_now: Vec<_> = crate::creature::character::visual_equipped(&worn)
            .map(|(slot, id)| {
                let colours = table
                    .entity(id)
                    .and_then(|entity| items.get(entity).ok())
                    .map(|(_, item)| {
                        (
                            item.material,
                            crate::creature::character::slot_heraldry(slot_looks, slot, item.heraldry) as u8,
                        )
                    });
                (slot, id, colours)
            })
            .collect();
        let snapshot = DrawnEquipped(equipped_now);
        let equipment_changed = prev_equipped.is_some_and(|prev| *prev != snapshot);
        let cut_only_weapons = now != was
            && snapshot.0.iter().all(|&(slot, _, _)| {
                let kept_now = now.is_none_or(|i| cut_keeps(i, slot));
                let kept_was = was.is_none_or(|i| cut_keeps(i, slot));
                kept_now == kept_was
                    || matches!(
                        slot,
                        paragon_core::game::items::SLOT_MAIN
                            | paragon_core::game::items::SLOT_OFFHAND
                            | paragon_core::game::items::SLOT_RANGEDAMMO
                    )
            });
        let preserve = if equipment_changed {
            (now == was || cut_only_weapons)
                && prev_equipped.is_some_and(|prev| preserves_animation(&prev.0, &snapshot.0, |item| item.0))
        } else {
            cut_only_weapons
        };
        if needs_snapshot || equipment_changed {
            commands.entity(entity).insert(snapshot);
        }
        // Its first snapshot: the figure is in its template's clothes, the creature in what the scripts left it.
        let outgrown = needs_snapshot
            && drawn_in.is_some_and(|drawn_in| {
                commands.entity(entity).remove::<DrawnIn>();
                drawn_in.0
                    != crate::creature::character::worn_items_with_looks(Some(&worn), slot_looks, |id| {
                        items.get(table.entity(id)?).ok()
                    })
            });
        let equipment_changed = equipment_changed || outgrown;
        if now == was && !equipment_changed {
            continue;
        }
        // Looting a corpse (`fill_body_bag`) moves its equipped droppable items into its body bag.
        // Do not strip or rebuild a dead creature's figure on equipment changes (which flashes the
        // corpse into standing A-pose/PAUSE_ROW for a frame and strips its armor).
        if now == was && paragon_core::world::properties::is_dead_creature(o, properties) {
            continue;
        }
        commands.entity(entity).insert(DrawnWorn(now));
        // Its template in what it has equipped, keeping any overridden appearance and live gender
        // (`CAppearance::CopyFrom` 0x0074A610 -> `SetAppearance` 0x006C1400).
        let equipment = crate::creature::character::worn_items_with_looks(Some(&worn), slot_looks, |id| {
            items.get(table.entity(id)?).ok()
        });
        let Some(mut look) = template_look(&install.0, &o.resref, Some(equipment)) else {
            continue;
        };
        if model.appearance > 0 && model.appearance != look.appearance {
            look.appearance = model.appearance;
            look.head_morph.clear();
        }
        let gender = paragon_core::world::creature::appearance::gender(creature.as_deref());
        if gender > 0 {
            look.gender = gender;
        }
        if !equipment_changed && !wears_otherwise(look.equipment.iter().map(|item| item.slot), now, was) {
            continue;
        }
        look.equipment
            .retain(|item| now.is_none_or(|i| cut_keeps(i, item.slot)));
        info!("{} wears otherwise (cut or equipment changed): drawn again", o.tag);
        commands.queue(move |world: &mut World| {
            if preserve && can_swap_weapons_in_place(world, entity) {
                if let Ok(mut e) = world.get_entity_mut(entity) {
                    e.insert(Redress(look, RedressMode::WeaponsOnly));
                }
                return;
            }
            let body = KeptBody::capture(world, entity, preserve);
            crate::creature::figure::take_away(world, entity);
            if let Ok(mut e) = world.get_entity_mut(entity) {
                e.insert(Redress(look, RedressMode::Full(body)));
            }
        });
    }
}

fn restore_stance(performer: &mut Performer) -> Option<Stance> {
    let stance = performer.fighting.filter(|_| performer.in_combat())?;
    performer.apply_stance(stance, None);
    Some(stance)
}

/// The new body starts in pause with the trees and combat flag the retained performer uses (`AnimBase::AnimBase`, 0x00A60B50).
fn paused_body(
    mut transitions: ClipSet,
    trees: TreeSet,
    combat_trees: bool,
    appearance: i32,
    pause: AnimationNodeIndex,
) -> (AnimationPlayer, ClipSet, PlayingRows) {
    let mut player = AnimationPlayer::default();
    let mut rows = PlayingRows::default();
    *rows.trees_mut() = trees;
    rows.set_combat_trees_flag(combat_trees);
    rows.set_appearance(appearance);
    transitions
        .play(&mut rows, &mut player, PAUSE_ROW, pause, std::time::Duration::ZERO)
        .repeat();
    (player, transitions, rows)
}

/// A creature drawn again with a performer and walker already made for the new figure (`build_creature_body`): the old
/// ones take the new figure's clips and cycles (`refigure`), keeping its commands, its walk and its combat stance, and
/// its new player starts in the pause it should be in.
pub(super) fn keep_through_redress(world: &mut World, entity: Entity, old: Performer, old_walk: Walker) {
    let install = world.get_resource::<Install>().cloned();
    let Ok(mut e) = world.get_entity_mut(entity) else {
        return;
    };
    let Some(mut performer) = e.get_mut::<Performer>() else {
        return;
    };
    let new = std::mem::replace(&mut *performer, old);
    // The rows the animation set's list finds in the files, for the clips the figure made to be the list's.
    let shape_changed = performer.refigure(new, |set, row| {
        install
            .as_ref()
            .and_then(|i| crate::scripting::performer::clips::own_tree_file(&i.0, set, row))
    });
    let stance = restore_stance(&mut performer);
    let fallback_pause = performer.pause;
    // `BuildModel` ends with `SetupMovementPath` (0x006BE2C7): the controller takes the model's level now.
    let level = e
        .get::<Draws>()
        .map(|draws| draws.0)
        .filter(|&object| {
            e.world().contains_resource::<paragon_core::world::ActiveModule>()
                && e.world().get::<ObjectId>(object).is_some()
        })
        .map(|object| {
            let band = e
                .world()
                .get::<CreatureData>(object)
                .and_then(|creature| creature.model_levels.level);
            paragon_core::rendering::model_node::lod_of_band(band) as i32
        });
    if let Some(mut walker) = e.get_mut::<Walker>() {
        let new = std::mem::replace(&mut *walker, old_walk);
        walker.refigure(new, stance);
        walker.model_lod = level;
    }
    // A new appearance row stops the movement controller hard (`SetAppearanceType` 0x00A63D10 → `HardStop` 0x00A63AF0);
    // a cut's clothes or other weapons keep the row, and the walk goes on.
    if shape_changed && let Some(mut walker) = e.take::<Walker>() {
        let entity = e.id();
        e.world_scope(|world| {
            crate::scripting::performer::stops::hard_stop(&mut world.commands(), entity, &mut walker);
            world.entity_mut(entity).insert(walker);
            world.flush();
        });
    }
    // Resolve `PAUSE_ROW` against the creature's live `TreeSet` (not just the binary exploring/fighting stance) so
    // `combat_sheathed` and mode trees start in their own pause clip immediately on redress.
    let pause =
        crate::scripting::performer::clips::resolve_pause_node_in_world(world, entity).unwrap_or(fallback_pause);
    let Ok(mut e) = world.get_entity_mut(entity) else {
        return;
    };
    let mut transitions = install
        .as_ref()
        .map_or_else(ClipSet::new, |i| ClipSet::of_install(&i.0));
    if let (Some(install), Some(performer)) = (install.as_ref(), e.get::<Performer>())
        && let Some((_, _, tree_name)) =
            crate::scripting::performer::clips::row_file_with_tree(&install.0, performer, PAUSE_ROW)
    {
        transitions.set_node_tree(pause, tree_name);
    }
    let (trees, combat_trees, appearance) = e.get::<Performer>().map_or_else(Default::default, |p| {
        (p.clips.trees().clone(), p.in_combat(), p.appearance_row)
    });
    e.insert(paused_body(transitions, trees, combat_trees, appearance, pause));
    // Flush `ClipSet::bodied` so initial rows are settled on the object before any subsequent `KeptBody::restore`,
    // and hang the rebuilt figure's weapons on their drawn/sheathed sockets on the redress frame itself.
    world.flush();
    let _ = world.run_system_cached(crate::scripting::performer::weapons::hang_weapons);
    world.flush();
}

/// The hero redrawn where it stands when its looks change: its appearance (a shape taken) or what
/// it has equipped.
pub fn redraw_hero(
    mut commands: Commands,
    hero: Option<Res<paragon_core::world::ActiveHero>>,
    table: Option<Res<Objects>>,
    hero_parts: Query<(&Object, Option<&CreatureData>, Option<&ModelState>, Option<&Holdings>)>,
    items: Query<(&Object, &ItemData)>,
    walked: Query<(Entity, Option<&Draws>, Option<&HeroDrawnFrom>), With<Player>>,
    hero_morphs: Option<Res<crate::creature::character::HeroMorphs>>,
    #[cfg(feature = "gui")] stage: Option<Res<crate::ui::stage::Stage>>,
) {
    let Some(hero) = hero else { return };
    // A hero made again or a loaded hero under the same id can have a new object entity.
    let hero = hero.0;
    let object = table.as_deref().and_then(|table| table.entity(hero));
    for (entity, draws, _) in &walked {
        if draws.map(|d| d.0) != object {
            commands
                .entity(entity)
                .queue(crate::scripting::objects::drawing_of(hero));
        }
    }
    // While character creation is open, the visible figure is `Paperdoll` on `char_stage`, not the off-camera
    // `Player` entity. Skip rebuilding `Player` until the stage closes.
    #[cfg(feature = "gui")]
    if stage.as_deref().is_some_and(crate::ui::stage::Stage::is_open) {
        return;
    }
    let Some((entity, _, drawn)) = walked.iter().next() else {
        return;
    };
    let look = object
        .and_then(|e| hero_parts.get(e).ok())
        .and_then(|(_, creature, model, holdings)| {
            let creature = creature?;
            let appearance = model?.appearance;
            let equipment =
                crate::creature::character::worn_items_with_looks(holdings, Some(&creature.slot_looks), |id| {
                    items.get(table.as_deref()?.entity(id)?).ok()
                });
            crate::creature::character::hero_look_from_parts(creature, appearance, equipment, hero_morphs.as_deref())
        });
    if !hero_needs_redraw(drawn.and_then(|d| d.0.as_ref()), look.as_ref()) {
        return;
    }
    let weapons_only = drawn
        .and_then(|d| d.0.as_ref())
        .zip(look.as_ref())
        .is_some_and(|(old, new)| look_weapons_only(old, new));
    let preserve = weapons_only
        || drawn
            .and_then(|d| d.0.as_ref())
            .zip(look.as_ref())
            .is_some_and(|(old, new)| {
                old.appearance == new.appearance
                    && old.gender == new.gender
                    && preserves_animation(&old.equipment, &new.equipment, |item| item.slot)
            });
    info!(
        "the hero's looks change: {}",
        if weapons_only {
            "swapping weapons in place"
        } else {
            "drawn again"
        }
    );
    // Weapon-only swaps replace only the weapon holders on the live skeleton (`BuildModel` 0x006BDC70 ->
    // `0x006B19B0`), preserving active animations and blends; full changes rebuild the figure in place.
    commands.queue(move |world: &mut World| {
        if weapons_only
            && let Some(next_look) = look
            && matches!(
                world.run_system_cached_with(swap_weapons_in_place, (entity, next_look)),
                Ok(true)
            )
        {
            return;
        }
        let body = KeptBody::capture(world, entity, preserve);
        crate::creature::figure::take_away(world, entity);
        if let Err(e) = world.run_system_cached_with(redraw_character, entity) {
            warn!("the hero drawn again: {e}");
        }
        if let Some(body) = body {
            body.restore(world, entity);
        }
    });
}

/// The looks the hero was drawn from: none where it was drawn before the scripts made it (a game begun directly in an
/// area is made a second in, after the level's stand-in figure, which has no appearance and so no pause clip: a
/// creature the scripts' commands cannot move, issue #129).
#[derive(Component)]
pub struct HeroDrawnFrom(pub Option<paragon_assets::Look>);

/// Whether the hero is drawn again: its looks now are not what it was drawn from (a stand-in, a shape taken, an
/// item changed). Never for no looks (a level shown without scripts keeps its figure).
fn hero_needs_redraw(drawn: Option<&paragon_assets::Look>, now: Option<&paragon_assets::Look>) -> bool {
    now.is_some() && drawn != now
}

#[cfg(test)]
mod resumed_node_tests {
    use super::resumed_node;
    use crate::creature::clipset::PAUSE_ROW;
    use bevy::prelude::*;

    /// Fixture: the figure's own pause node, the node of a clip its trees have for the asked row, and a row that is
    /// not the pause.
    const OWN_PAUSE: usize = 1;
    const FOUND: usize = 7;
    const OTHER_ROW: i32 = 152;

    /// When a rebuilt figure takes up its playing row, it shall play the row's clip from its trees as they are now,
    /// the pause's too; if no tree has the row, then it shall play its own pause node for the pause and nothing for
    /// any other row. [AnimBase::PlayAnimationById 0x00A5E670 -> FindTreeNameForClip 0x00A5E730, row 1 as any row]
    #[test]
    fn a_rebuilt_figure_resumes_the_pause_from_its_trees_like_any_row() {
        let (own, found) = (AnimationNodeIndex::new(OWN_PAUSE), AnimationNodeIndex::new(FOUND));
        // A mode's tree before the appearance's gives the pause its clip (ShieldWall.anb's `pause` node).
        assert_eq!(resumed_node(Some(found), PAUSE_ROW, own), Some(found));
        assert_eq!(resumed_node(Some(found), OTHER_ROW, own), Some(found));
        assert_eq!(resumed_node(None, PAUSE_ROW, own), Some(own));
        assert_eq!(resumed_node(None, OTHER_ROW, own), None);
    }

    #[test]
    fn hero_and_npc_redress_keep_combat_cycles_speeds_and_looping_pause() {
        use super::keep_through_redress;
        use crate::creature::clipset::ClipSet;
        use crate::scripting::performer::{Performer, Stance};
        use crate::world::level::hero::{Player, Walker};
        use bevy::animation::RepeatAnimation;
        use paragon_core::animation::{playing::PlayingRows, trees::TreeSet};

        let node = AnimationNodeIndex::new;
        let combat = Stance {
            pause: node(2),
            walk: Some((node(3), 1.5)),
            run: Some((node(4), 2.5)),
            speed: 3.0,
            clip_speed: 4.0,
            run_speed: 5.0,
            run_clip_speed: 6.0,
        };
        let mut trees = TreeSet::default();
        trees.add("retained");
        let retained = || {
            let mut p = Performer::new(node(0), default());
            p.clips.follow(&trees, |_, _| None);
            p.clips.set_combat_flag(true);
            p
        };
        for has_walk in [true, false] {
            let figure = || {
                let mut p = Performer::new(node(1), default());
                p.walk = has_walk.then_some((node(5), 1.0));
                p.fighting = Some(combat);
                p
            };
            let mut world = World::new();
            let hero = world.spawn((Player, figure(), Walker::default())).id();
            let npc = world.spawn((figure(), Walker::default())).id();
            keep_through_redress(&mut world, hero, retained(), default());
            keep_through_redress(&mut world, npc, retained(), default());
            for entity in [hero, npc] {
                let e = world.entity(entity);
                let p = e.get::<Performer>().unwrap();
                assert!(p.in_combat());
                assert_eq!(p.pause, combat.pause);
                assert_eq!(
                    (p.walk, p.run),
                    if has_walk {
                        (combat.walk, combat.run)
                    } else {
                        (None, None)
                    }
                );
                let w = e.get::<Walker>().unwrap();
                assert_eq!((w.pause, w.walk, w.run), (Some(node(2)), Some(node(3)), Some(node(4))));
                assert_eq!(
                    (w.walk_speed, w.clip_speed, w.run_speed, w.run_clip_speed),
                    (3.0, 4.0, 5.0, 6.0)
                );
                assert_eq!(e.get::<PlayingRows>().unwrap().trees(), &trees);
                assert_eq!(e.get::<PlayingRows>().unwrap().current(), PAUSE_ROW);
                assert_eq!(e.get::<ClipSet>().unwrap().main(), Some(combat.pause));
                let active = e.get::<AnimationPlayer>().unwrap().animation(combat.pause).unwrap();
                assert_eq!(active.repeat_mode(), RepeatAnimation::Forever);
            }
        }
    }
}

#[cfg(test)]
mod hero_redraw_tests {
    use super::hero_needs_redraw;
    use paragon_assets::Look;

    fn look(appearance: i32) -> Look {
        Look {
            appearance,
            gender: 1,
            head_morph: String::new(),
            player_form: false,
            hair_color: 0,
            skin_tint: 0,
            eyes_color: 0,
            body_tint: 0,
            body_tint_mask: 0,
            tattoo_tint: 0,
            tattoo: 0,
            head_rows: [1, 1, 1, 0xFF, 0xFF, 0xFF],
            equipment: Vec::new(),
        }
    }

    /// Issue #129: a hero drawn as the level's stand-in (no looks) before the scripts made it is drawn again once they
    /// have; one drawn from its looks is not, until they change; a level with no scripts keeps its figure.
    #[test]
    fn the_hero_is_redrawn_when_its_looks_differ_from_what_it_was_drawn_from() {
        let made = look(15);
        assert!(
            hero_needs_redraw(None, Some(&made)),
            "a stand-in gives way to the made hero"
        );
        assert!(
            !hero_needs_redraw(Some(&made), Some(&made)),
            "drawn from these looks already"
        );
        assert!(hero_needs_redraw(Some(&made), Some(&look(16))), "a shape taken");
        assert!(!hero_needs_redraw(None, None), "no scripts, no looks");
    }
}

#[cfg(test)]
mod redraw_changed_tests {
    use super::redraw_changed;
    use crate::world::level::creature_spawn::DrawnAs;
    use bevy::prelude::*;
    use paragon_core::world::state::object::ObjectType;
    use paragon_core::world::state::object::model_state::ModelState;
    use paragon_core::world::state::object_table::Objects;

    /// The appearance a creature was drawn as, and the one the scripts give it after.
    const DRAWN: i32 = 1;
    const TAKEN: i32 = 2;

    /// A creature drawn as its appearance, and a first frame that saw it so.
    fn drawn_creature() -> (App, u32, Entity) {
        let mut app = App::new();
        let mut rules = paragon_core::world::World::default();
        let here = rules.place(rules.hero()).unwrap().area;
        let object = rules.add(ObjectType::Creature, "shifter", "", here, Default::default());
        rules.model_state_mut(object).unwrap().appearance = DRAWN;
        rules.move_into(app.world_mut());
        app.add_systems(Update, redraw_changed);
        let entity = crate::scripting::objects::spawn_drawing(app.world_mut(), object, DrawnAs(DRAWN));
        app.update();
        assert!(app.world().get_entity(entity).is_ok(), "drawn as its appearance: kept");
        (app, object, entity)
    }

    /// When no object changed in a frame, the redraw shall let no creature go, even one drawn otherwise than its
    /// object now is; when a script changed a creature's appearance in a frame, the creature drawn otherwise shall be
    /// let go in that frame.
    #[test]
    fn a_frame_with_no_object_changed_redraws_none_and_one_with_an_appearance_changed_does() {
        let (mut app, object, entity) = drawn_creature();
        // Its appearance made to differ from its figure's with no change marked: no object changed since the last
        // frame.
        let held = app.world().resource::<Objects>().entity(object).unwrap();
        app.world_mut()
            .get_mut::<ModelState>(held)
            .unwrap()
            .bypass_change_detection()
            .appearance = TAKEN;
        app.update();
        assert!(
            app.world().get_entity(entity).is_ok(),
            "a frame with no object changed lets none go"
        );
        // A script sets its appearance (SetAppearanceType's write through core): the object changed in this frame.
        app.world_mut().get_mut::<ModelState>(held).unwrap().appearance = TAKEN;
        app.update();
        assert!(
            app.world().get_entity(entity).is_err(),
            "let go in the frame its appearance changed"
        );
    }

    /// `SetCreatureGender` (0x0065A470 -> `CCCreature::SetAppearance` 0x006C1400) changes `CreatureData::identity`
    /// without altering `ModelState::appearance`: `redraw_changed` must despawn the stale figure when `ClipTree.gender`
    /// disagrees with the creature's live gender.
    #[test]
    fn changing_a_creatures_gender_triggers_redraw_changed() {
        let mut app = App::new();
        let mut rules = paragon_core::world::World::default();
        let here = rules.place(rules.hero()).unwrap().area;
        let object = rules.add(ObjectType::Creature, "npc", "", here, Default::default());
        rules.model_state_mut(object).unwrap().appearance = DRAWN;
        rules.creature_mut(object).unwrap().identity.gender = 1;
        rules.move_into(app.world_mut());
        app.add_systems(Update, redraw_changed);
        let entity = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            object,
            (
                DrawnAs(DRAWN),
                crate::world::level::ClipTree {
                    appearance: DRAWN,
                    gender: 1,
                },
            ),
        );
        app.update();
        assert!(app.world().get_entity(entity).is_ok(), "matching gender kept");

        let held = app.world().resource::<Objects>().entity(object).unwrap();
        app.world_mut()
            .get_mut::<paragon_core::game::combat::CreatureData>(held)
            .unwrap()
            .identity
            .gender = 2;
        app.update();
        assert!(
            app.world().get_entity(entity).is_err(),
            "gender change must despawn stale figure"
        );
    }
}

#[cfg(test)]
mod redraw_worn_tests {
    use super::{DrawnEquipped, Redress, redraw_worn};
    use crate::world::level::creature_spawn::DrawnAs;
    use bevy::prelude::*;
    use paragon_core::game::items::{SLOT_CHEST, SLOT_MAIN};
    use paragon_core::world::state::object::ObjectType;

    /// The appearance the creature is drawn as.
    const DRAWN: i32 = 1;

    /// The equipped snapshot a drawn creature's figure was last seen with, none before its first frame.
    fn equipped(app: &App, entity: Entity) -> Option<&[super::WornSlot]> {
        app.world().get::<DrawnEquipped>(entity).map(|worn| worn.0.as_slice())
    }

    #[test]
    fn same_item_heraldry_redresses_npc_once() {
        use paragon_core::scripting::commands::names::SET_ITEM_HERALDRY;

        check_shield_change(SET_ITEM_HERALDRY, 2, |shield| {
            assert_eq!(shield.heraldry.as_deref(), Some("H_TOGWARENa_0.dds"));
        });
    }

    /// SetItemMaterialType reloads the worn slot (0x00756629) even if the shield and heraldry stay the same.
    #[test]
    fn same_item_material_redresses_npc_once() {
        use paragon_core::scripting::commands::names::SET_ITEM_MATERIAL_TYPE;

        check_shield_change(SET_ITEM_MATERIAL_TYPE, 51, |shield| {
            assert_eq!(shield.tint.as_deref(), Some("T3_SHD_HST.tnt"));
        });
    }

    fn check_shield_change(command: u16, value: i32, check: impl FnOnce(&crate::creature::character::WeaponPart)) {
        use crate::scripting::{install_data::with_install_data, rules::rules_mut};
        use paragon_core::game::items::{ItemData, ItemTemplate, SLOT_OFFHAND};
        use paragon_core::scripting::{
            commands::names::SET_ITEM_HERALDRY,
            machine::{Machine, Op, Script},
            value::Value,
        };
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        app.insert_resource(crate::world::level::Install(install.clone()));
        let mut rules = paragon_core::world::World::default();
        let here = rules.place(rules.hero()).unwrap().area;
        let npc = rules.add(ObjectType::Creature, "guard", "pre100cr_daveth", here, default());
        let shield = rules.add(ObjectType::Item, "shield", "", here, default());
        let mut item = ItemData::of(&ItemTemplate {
            base_item: 6,
            variation: 2,
            material: 50,
            heraldry: 1,
            ..default()
        });
        item.owner = npc;
        rules.insert_part(shield, item);
        rules.holdings_mut(npc).unwrap().equipped.insert(SLOT_OFFHAND, shield);
        rules.move_into(app.world_mut());
        app.add_systems(Update, redraw_worn);
        let entity = crate::scripting::objects::spawn_drawing(app.world_mut(), npc, DrawnAs(DRAWN));
        app.update();
        assert!(app.world().get::<Redress>(entity).is_none());
        let script = std::sync::Arc::new(Script::assemble(
            "change_shield",
            vec![
                Op::Const(Value::Int(value)),
                Op::Const(Value::Object(shield)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
        ));
        let expected = if command == SET_ITEM_HERALDRY {
            (50, value)
        } else {
            (value, 1)
        };
        with_install_data(rules_mut(app.world_mut()), &install, |f| {
            let mut vm = Machine::default();
            vm.caller = npc;
            vm.run(&script, f).unwrap();
            let item = f.game.world.item(shield).unwrap();
            assert_eq!((item.material, item.heraldry), expected);
        });
        app.update();
        let look = &app
            .world()
            .get::<Redress>(entity)
            .expect("same shield, changed appearance")
            .0;
        let worn = &look.equipment[0];
        assert_eq!((worn.material, worn.heraldry), expected);
        let weapons = crate::creature::character::assemble_weapons(&install, look).unwrap();
        check(&weapons[0]);
        app.world_mut().entity_mut(entity).remove::<Redress>();
        app.update();
        assert!(app.world().get::<Redress>(entity).is_none());
    }

    /// The old graph may have a different numbering. A switched weapon keeps the animation
    /// clock on the new node, armour plays the next animation (0x006BDC70).
    #[test]
    fn equipment_rebuild_keeps_the_hand_playhead_but_armour_plays_next() {
        use super::{ClipSet, ClipTree, Install, KeptBody, Performer, PlayingRows};
        use crate::scripting::performer::play_rows::{Shown, show_played};
        use crate::world::level::ClipRest;
        use paragon_core::game::items::{SLOT_OFFHAND, SLOT_RANGEDAMMO, preserves_animation};

        // The pose tree has a one-second rise (152) that hands on to a two-second death clip (364).
        let install = std::sync::Arc::new(crate::scripting::performer::tests_support::pose_install());
        for slot in [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO, SLOT_CHEST] {
            let mut app = App::new();
            let rules = paragon_core::world::World::default();
            let id = rules.hero();
            rules.move_into(app.world_mut());
            app.insert_resource(Install(install.clone()))
                .init_resource::<Assets<AnimationGraph>>()
                .init_resource::<Assets<AnimationClip>>()
                .init_resource::<crate::audio::creature_sound::ClipNames>()
                .init_resource::<crate::creature::anim::ClipCache>()
                .init_resource::<Shown>()
                .add_systems(Update, show_played);
            let node = AnimationNodeIndex::new;
            let mut rows = PlayingRows::default();
            rows.trees_mut().add("pose");
            let mut player = AnimationPlayer::default();
            let mut set = ClipSet::new();
            set.play(&mut rows, &mut player, 152, node(9), std::time::Duration::ZERO)
                .set_seek_time(0.75)
                .set_speed(1.2);
            rows.set_next(364);
            let entity = crate::scripting::objects::spawn_drawing(app.world_mut(), id, (set, rows, player));
            let preserve = preserves_animation(&[], &[slot], |slot| *slot);
            let body = KeptBody::capture(app.world(), entity, preserve).unwrap();
            crate::creature::figure::take_away(app.world_mut(), entity);
            let mut performer = Performer::new(node(1), default());
            performer.clips.follow(body.rows.trees(), |_, _| None);
            performer.clips.insert(152, (node(2), 1.0));
            performer.clips.insert(364, (node(3), 2.0));
            app.world_mut().entity_mut(entity).insert((
                performer,
                ClipSet::new(),
                AnimationPlayer::default(),
                AnimationGraphHandle::default(),
                ClipRest(default(), Vec3::ONE, default()),
                ClipTree {
                    appearance: 0,
                    gender: 0,
                },
            ));
            app.world_mut().flush();
            body.restore(app.world_mut(), entity);
            let rows = crate::creature::clipset::rows_in(app.world(), entity).unwrap();
            let node = if slot == SLOT_CHEST {
                assert_eq!((rows.previous(), rows.current(), rows.plays()), (152, 364, 2));
                node(3)
            } else {
                assert_eq!((rows.current(), rows.next(), rows.plays()), (152, 364, 1));
                node(2)
            };
            let mut player = app.world_mut().get_mut::<AnimationPlayer>(entity).unwrap();
            let active = player.animation_mut(node).unwrap();
            if slot != SLOT_CHEST {
                assert_eq!((active.seek_time(), active.speed()), (0.75, 1.2));
            }
            active.set_seek_time(0.85);
            app.update();
            assert_eq!(
                app.world()
                    .get::<AnimationPlayer>(entity)
                    .unwrap()
                    .animation(node)
                    .unwrap()
                    .seek_time(),
                0.85
            );
        }
    }

    /// When a creature is given another item in its weapon hands or has chest armor unequipped in a frame in which
    /// none of its object's own fields changed (an equip/unequip writes only `Holdings`), `redraw_worn` shall detect
    /// the change and schedule a `Redress` with its live equipment (including empty equipment when naked).
    #[test]
    fn an_equip_or_armor_unequip_is_seen_by_redraw_worn_in_its_frame() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        app.insert_resource(crate::world::level::Install(install));
        let mut rules = paragon_core::world::World::default();
        let here = rules.place(rules.hero()).unwrap().area;
        let creature = rules.add(
            ObjectType::Creature,
            "lily",
            "pre100cr_daveth",
            here,
            Default::default(),
        );
        let sword = rules.add(ObjectType::Item, "sword", "", here, Default::default());
        let robe = rules.add(ObjectType::Item, "robe", "", here, Default::default());
        rules.holdings_mut(creature).unwrap().equipped.insert(SLOT_CHEST, robe);
        rules.move_into(app.world_mut());
        app.add_systems(Update, redraw_worn);
        let entity = crate::scripting::objects::spawn_drawing(app.world_mut(), creature, DrawnAs(DRAWN));
        app.update();
        assert_eq!(equipped(&app, entity), Some([(SLOT_CHEST, robe, None)].as_slice()));
        assert!(app.world().get::<Redress>(entity).is_none());

        // Unequip the robe (leaving no equipment at all): must trigger a Redress with empty equipment.
        let creature_entity = app.world().resource::<super::Objects>().entity(creature).unwrap();
        app.world_mut()
            .get_mut::<super::Holdings>(creature_entity)
            .unwrap()
            .equipped
            .remove(&SLOT_CHEST);
        app.update();
        assert_eq!(equipped(&app, entity), Some([].as_slice()));
        let redress = app
            .world()
            .get::<Redress>(entity)
            .expect("unequipping robes must redress companion");
        assert!(
            redress.0.equipment.is_empty(),
            "naked companion must not fall back to template starting gear"
        );
        app.world_mut().entity_mut(entity).remove::<Redress>();

        // Equip a weapon: also triggers Redress.
        app.world_mut()
            .get_mut::<super::Holdings>(creature_entity)
            .unwrap()
            .equipped
            .insert(SLOT_MAIN, sword);
        app.update();
        assert_eq!(equipped(&app, entity), Some([(SLOT_MAIN, sword, None)].as_slice()));
        assert!(app.world().get::<Redress>(entity).is_some());
    }

    /// `SetItemHeraldry` (0x0065D7D0) writes `CreatureData::slot_looks.heraldry[slot]` even when called on a
    /// non-equipped item: `redraw_worn` must detect the `slot_looks` change and redress with the updated heraldry,
    /// live gender, and overridden appearance (`CAppearance::CopyFrom` 0x0074A610).
    #[test]
    fn slot_looks_heraldry_and_overridden_appearance_redress_npc() {
        use crate::test_support::fixture::{F, gff3};
        use paragon_core::game::items::{ItemData, ItemTemplate, SLOT_OFFHAND};
        let dir = std::env::temp_dir().join(format!("paragon-redraw-slot-looks-{}", std::process::id()));
        let install = std::sync::Arc::new(paragon_assets::Index::build(&dir, None, None).unwrap());
        let utc = gff3(
            *b"UTC ",
            vec![(
                "Appearance Data",
                F::Struct(vec![
                    ("Appearance_Type", F::Int(1)),
                    ("Gender", F::Byte(1)),
                    ("HeadMorph", F::Str("hm_orig")),
                ]),
            )],
        );
        install.add_virtual_file("fixture", "guard.utc", utc);
        let mut app = App::new();
        app.insert_resource(crate::world::level::Install(install));
        let mut rules = paragon_core::world::World::default();
        let here = rules.place(rules.hero()).unwrap().area;
        let npc = rules.add(ObjectType::Creature, "guard", "guard", here, default());
        rules.model_state_mut(npc).unwrap().appearance = 2;
        rules.creature_mut(npc).unwrap().identity.gender = 2;
        let shield = rules.add(ObjectType::Item, "shield", "", here, default());
        let mut item = ItemData::of(&ItemTemplate {
            base_item: 6,
            variation: 2,
            material: 50,
            heraldry: 1,
            ..default()
        });
        item.owner = npc;
        rules.insert_part(shield, item);
        rules.holdings_mut(npc).unwrap().equipped.insert(SLOT_OFFHAND, shield);
        rules.move_into(app.world_mut());
        app.add_systems(Update, redraw_worn);
        let entity = crate::scripting::objects::spawn_drawing(app.world_mut(), npc, DrawnAs(2));
        app.update();
        assert!(app.world().get::<Redress>(entity).is_none());

        // Mutate only `CreatureData::slot_looks.heraldry[4]` (without touching `Holdings` or `ItemData`).
        let npc_entity = app.world().resource::<super::Objects>().entity(npc).unwrap();
        let offhand_slot = usize::from(paragon_core::animation::character::slot_of_inventory_slot(SLOT_OFFHAND));
        app.world_mut()
            .get_mut::<super::CreatureData>(npc_entity)
            .unwrap()
            .slot_looks
            .heraldry[offhand_slot] = Some(9);
        app.update();
        let look = &app
            .world()
            .get::<Redress>(entity)
            .expect("slot_looks heraldry change must redress creature even when appearance != template")
            .0;
        assert_eq!(look.appearance, 2);
        assert_eq!(look.gender, 2);
        assert!(look.head_morph.is_empty());
        assert_eq!(look.equipment[0].heraldry, 9);
    }

    /// A live figure with `WeaponBones` and `ModelLods` swaps weapons in place (`RedressMode::WeaponsOnly`) without
    /// tearing down the figure, skeleton, `AnimationPlayer`, or `ClipSet`, whereas armor changes still perform a full
    /// rebuild and non-visual accessories (rings, amulets, belts) trigger no redraw at all.
    #[test]
    fn weapon_swap_uses_in_place_redress_and_accessories_do_not_redraw() {
        use paragon_core::game::items::{ItemData, ItemTemplate};
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        app.insert_resource(crate::world::level::Install(install));
        let mut rules = paragon_core::world::World::default();
        let here = rules.place(rules.hero()).unwrap().area;
        let npc = rules.add(ObjectType::Creature, "guard", "pre100cr_daveth", here, default());
        let make_item = |rules: &mut paragon_core::world::World, tag: &str, base_item: i32| {
            let id = rules.add(ObjectType::Item, tag, "", here, default());
            let mut item = ItemData::of(&ItemTemplate {
                base_item,
                variation: 1,
                ..default()
            });
            item.owner = npc;
            rules.insert_part(id, item);
            id
        };
        let sword = make_item(&mut rules, "sword", 1);
        let dagger = make_item(&mut rules, "dagger", 3);
        let ring = make_item(&mut rules, "ring", 18);
        let chest = make_item(&mut rules, "chest", 20);
        rules.holdings_mut(npc).unwrap().equipped.insert(SLOT_MAIN, sword);
        rules.move_into(app.world_mut());
        app.add_systems(Update, redraw_worn);

        let entity = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            npc,
            (
                DrawnAs(1),
                AnimationPlayer::default(),
                crate::creature::clipset::ClipSet::new(),
            ),
        );
        let figure = app
            .world_mut()
            .spawn((
                ChildOf(entity),
                crate::creature::figure::FigureOf(entity),
                crate::world::level::creature_spawn::WeaponBones::default(),
                crate::creature::model_lod::ModelLods::new(Vec::new()),
            ))
            .id();
        // Initial frame takes the equipment snapshot without redressing.
        app.update();
        assert!(app.world().get::<Redress>(entity).is_none());

        // 1. Equipping a non-visual accessory (ring, slot 9) must not trigger any Redress or teardown.
        let npc_entity = app.world().resource::<super::Objects>().entity(npc).unwrap();
        app.world_mut()
            .get_mut::<paragon_core::game::items::list_item_location::Holdings>(npc_entity)
            .unwrap()
            .equipped
            .insert(9, ring);
        app.update();
        assert!(
            app.world().get::<Redress>(entity).is_none(),
            "equipping a ring must not trigger a figure rebuild or animation reset"
        );
        assert!(app.world().get_entity(figure).is_ok());

        // 2. Swapping a weapon in SLOT_MAIN schedules WeaponsOnly without despawning the figure.
        app.world_mut()
            .get_mut::<paragon_core::game::items::list_item_location::Holdings>(npc_entity)
            .unwrap()
            .equipped
            .insert(SLOT_MAIN, dagger);
        app.update();
        let redress = app
            .world()
            .get::<Redress>(entity)
            .expect("weapon swap schedules Redress");
        assert!(redress.is_weapons_only(), "weapon swap must use in-place WeaponsOnly");
        assert!(
            app.world().get_entity(figure).is_ok(),
            "in-place weapon swap must keep the live figure and skeleton alive"
        );
        app.world_mut().entity_mut(entity).remove::<Redress>();

        // 3. Equipping chest armor triggers a full rebuild and tears down the old figure.
        app.world_mut()
            .get_mut::<paragon_core::game::items::list_item_location::Holdings>(npc_entity)
            .unwrap()
            .equipped
            .insert(SLOT_CHEST, chest);
        app.update();
        let redress = app
            .world()
            .get::<Redress>(entity)
            .expect("armor equip schedules Redress");
        assert!(!redress.is_weapons_only(), "armor equip must perform a full rebuild");
        assert!(
            app.world().get_entity(figure).is_err(),
            "full rebuild tears down the old figure"
        );
    }
}

#[cfg(test)]
mod drawn_in_tests {
    use super::{DrawnEquipped, DrawnIn, Redress, redraw_worn};
    use crate::world::level::creature_spawn::DrawnAs;
    use bevy::prelude::*;
    use paragon_core::game::items::{ItemData, ItemTemplate, SLOT_CHEST};
    use paragon_core::world::state::object::ObjectType;

    /// The appearance the creatures are drawn as.
    const DRAWN: i32 = 1;
    /// The clothes a template's read equips, and the armour a script equips in their place.
    const DRESS: &str = "gen_im_cth_nob_af0";
    const LEATHERS: &str = "gen_im_arm_cht_lgt_rlr";

    /// When a script equipped an area's creature otherwise between its template's read and its figure's first frame
    /// (bhn200ar_castle_after_siege's load event takes Teyrna Eleanor's dress and equips the leathers of her pack,
    /// EquipItem at 0x06e5, 0x070c and 0x0733 of the script), that first frame shall draw the figure again in what
    /// the creature wears; a creature still in what its template's read gave it shall be left as drawn; and the
    /// record of what the figures were drawn in shall be let go once checked.
    #[test]
    fn a_figure_drawn_from_its_template_is_redressed_where_a_script_equipped_its_creature_first() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut app = App::new();
        app.insert_resource(crate::world::level::Install(install));
        let mut rules = paragon_core::world::World::default();
        let here = rules.place(rules.hero()).unwrap().area;
        let wear = |rules: &mut paragon_core::world::World, creature: u32, template: &str| {
            let item = rules.add(ObjectType::Item, template, template, here, default());
            let mut data = ItemData::of(&ItemTemplate::default());
            data.owner = creature;
            rules.insert_part(item, data);
            rules.holdings_mut(creature).unwrap().equipped.insert(SLOT_CHEST, item);
        };
        let [equipped_by_script, as_its_template] =
            ["eleanor", "bryce"].map(|tag| rules.add(ObjectType::Creature, tag, "pre100cr_daveth", here, default()));
        // The template's read: each in the dress, which their figures are drawn in.
        let drawn_in = [equipped_by_script, as_its_template].map(|creature| {
            wear(&mut rules, creature, DRESS);
            crate::creature::character::worn_items(&rules, creature)
        });
        assert_eq!(drawn_in[0][0].template, DRESS);
        // The area's load event, before any frame: the leathers in the dress's place.
        wear(&mut rules, equipped_by_script, LEATHERS);
        rules.move_into(app.world_mut());
        app.add_systems(Update, redraw_worn);
        let [changed, kept] = [(equipped_by_script, 0), (as_its_template, 1)].map(|(creature, i)| {
            crate::scripting::objects::spawn_drawing(
                app.world_mut(),
                creature,
                (DrawnAs(DRAWN), DrawnIn(drawn_in[i].clone())),
            )
        });
        app.update();
        let look = &app
            .world()
            .get::<Redress>(changed)
            .expect("equipped by a script before its first frame: drawn again")
            .0;
        assert_eq!(
            look.equipment
                .iter()
                .map(|item| item.template.as_str())
                .collect::<Vec<_>>(),
            [LEATHERS],
            "in what it wears now"
        );
        assert!(
            app.world().get::<Redress>(kept).is_none(),
            "still in what its template's read gave it: left as drawn"
        );
        for figure in [changed, kept] {
            assert!(app.world().get::<DrawnIn>(figure).is_none(), "checked once, let go");
            assert!(app.world().get::<DrawnEquipped>(figure).is_some(), "its snapshot taken");
        }
        // No frame after draws either again.
        app.world_mut().entity_mut(changed).remove::<Redress>();
        app.update();
        assert!(app.world().get::<Redress>(changed).is_none());
        assert!(app.world().get::<Redress>(kept).is_none());
    }
}

#[cfg(test)]
mod hero_made_again_tests {
    use super::redraw_hero;
    use crate::scripting::objects::{Draws, despawn_gone, drawing_in, mark_gone, spawn_drawing};
    use crate::world::level::Player;
    use bevy::prelude::*;
    use paragon_core::world::ActiveHero;

    /// The hero deleted and a new creature made the hero in its place, as character creation's reset does
    /// (`ResetForCharGen` 0x0069E120; `CCPlayer::CreateHero` 0x0069D910), its template laid over with nothing to
    /// change.
    fn make_the_hero_again(world: &mut World) {
        let w = paragon_core::world::World::from_ecs_mut(world);
        let old = w.hero();
        w.destroy(old);
        paragon_core::game::party::player::create_hero(w, |_, _| true);
    }

    /// When the hero is destroyed and made again in a frame, the drawing that walked the old hero shall walk the new
    /// one at that frame's end: the same entity, drawing the new hero, found by the new hero's id and by the old one's
    /// no longer.
    #[test]
    fn the_hero_made_again_is_walked_by_the_same_drawing() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_observer(mark_gone)
            .add_systems(Update, (make_the_hero_again, redraw_hero).chain())
            .add_systems(Last, despawn_gone);
        let old = app.world().resource::<ActiveHero>().0;
        let walked = spawn_drawing(app.world_mut(), old, Player);
        app.update();
        let new = app.world().resource::<ActiveHero>().0;
        assert_ne!(new, old, "a new creature is the hero");
        let new_entity = app
            .world()
            .resource::<paragon_core::world::state::object_table::Objects>()
            .entity(new)
            .expect("the new hero's entity");
        assert_eq!(app.world().get::<Draws>(walked), Some(&Draws(new_entity)));
        assert_eq!(drawing_in(app.world(), new), Some(walked));
        assert_eq!(drawing_in(app.world(), old), None);
    }

    /// While `Stage::is_open()` (character creation is up), `redraw_hero` skips rebuilding the off-camera `Player`
    /// figure and resumes once the stage closes.
    #[cfg(feature = "gui")]
    #[test]
    fn redraw_hero_skips_figure_rebuild_while_stage_is_open() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<crate::ui::stage::Stage>()
            .add_systems(Update, redraw_hero);
        let hero = app.world().resource::<ActiveHero>().0;
        let hero_entity = app
            .world()
            .resource::<paragon_core::world::state::object_table::Objects>()
            .entity(hero)
            .expect("hero entity");
        app.world_mut()
            .get_mut::<paragon_core::world::state::object::model_state::ModelState>(hero_entity)
            .unwrap()
            .appearance = 15;
        let walked = spawn_drawing(app.world_mut(), hero, (Player, super::HeroDrawnFrom(None)));
        let figure_part = app.world_mut().spawn(ChildOf(walked)).id();

        app.world_mut().resource_mut::<crate::ui::stage::Stage>().set_open(true);
        app.update();
        assert!(
            app.world().get_entity(figure_part).is_ok(),
            "off-camera Player figure must not be torn down while CharGen stage is open"
        );

        app.world_mut()
            .resource_mut::<crate::ui::stage::Stage>()
            .set_open(false);
        app.update();
        assert!(
            app.world().get_entity(figure_part).is_err(),
            "Player figure rebuild must resume once CharGen stage closes"
        );
    }
}
