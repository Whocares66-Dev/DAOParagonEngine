//! What a playing cutscene drives on its actors each frame: gore, cloth, links to other actors, weapons.

use crate::conversation::cutscene::{Cutscenes, Playing, SET_GORE};
use crate::scripting::ObjectDrawings;
use crate::vector::ToGlam;
use bevy::ecs::system::SystemParam;
use bevy::mesh::MeshTag;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::player::{Attachment, attach_to_object_node, link_node};
use paragon_core::math::Quat as CoreQuat;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::{Cell, Tables};

/// SetGore (45; `ActionSetGore::Update` 0x007CFCA0, core's `action_set_gore_update`, which says what takes the level):
/// a mapped creature's appearance through its setter (`World::set_gore`, `CAppearance::SetGore` 0x00747C40, called at
/// 0x007CFCC3: within 0 and 1), the creature's own level being what its model then draws (`CCCreature::ApplyGoreLevel`
/// 0x006B73C0, `creature/gore.rs`); or, for an actor with no creature, the figure assembled from its creature template
/// (the model `Actor::GetEntity` 0x007CF410 gives), its meshes straight (`SetModelGoreThreshold` 0x006B1BC0 at
/// 0x007CFCEF: unclamped, and with no `ShowGore` test). Every live update, so here whenever the cut's value reaches the
/// actor, and on a figure every update after, which also reaches a mesh it draws later.
///
/// At the cut's end `Actor::Reset` (0x007D8920) calls every action's slot 2, updated or not: the SetGore action's
/// (0x007CFD00, at 0x007CFD10) sets 0.0 through the same setter, so every creature bound to an actor with a SetGore
/// action is clean after, whatever it had before the cut and whether or not its action ran (DAOLib dev/CUTSCENES.md).
/// Its 0.0 on an unmapped actor's figure (0x007CFD4B) falls on a model the cut's end then despawns.
pub(super) fn drive_gore(
    mut scene: GoreScene,
    objects: Option<Res<Objects>>,
    mut appearances: Query<(&Object, &mut ModelState)>,
) {
    let Some(objects) = objects else { return };
    let mut set_gore = |object, gore: f32| {
        let gore = if gore.is_nan() { 1.0 } else { gore.clamp(0.0, 1.0) };
        if let Some(entity) = objects.entity(object)
            && let Ok((object, mut model)) = appearances.get_mut(entity)
            && object.kind == ObjectType::Creature
            && model.gore.to_bits() != gore.to_bits()
        {
            model.gore = gore;
        }
    };

    scene.reset_due.clear();
    if let Some(playing) = scene.cutscenes.playing.as_ref() {
        for (acted, actor) in playing.actors.iter().zip(&playing.cut.actors) {
            if !super::has_action(actor, SET_GORE) {
                continue;
            }
            if let Some(object) = acted.object {
                scene.reset_due.insert(object);
                if let Some(gore) = acted.gore {
                    set_gore(object, gore);
                }
            } else if let (Some(model), Some(gore)) = (acted.entity, acted.gore)
                && actor.model.is_empty()
                && !actor.creature.is_empty()
            {
                for mesh in std::iter::once(model).chain(scene.children.iter_descendants(model)) {
                    if scene
                        .paths
                        .get(mesh)
                        .is_ok_and(|p| matches!(p.vanilla, crate::render::render_path::Vanilla::Character(_)))
                    {
                        // Compare when the command runs so multiple actors driving one mesh keep their order.
                        scene
                            .commands
                            .entity(mesh)
                            .queue_silenced(move |mut entity: EntityWorldMut| {
                                let tag = crate::creature::gore::mesh_tag(gore);
                                if entity.get::<MeshTag>() != Some(&tag) {
                                    entity.insert(tag);
                                }
                            });
                    }
                }
            }
        }
    }
    // The cut ended (or the actor let its object go): each SetGore action's Reset (0x007CFD00).
    for &object in scene.driven.gore.difference(&scene.reset_due) {
        set_gore(object, 0.0);
    }
    std::mem::swap(&mut scene.driven.gore, &mut *scene.reset_due);
}

/// What SetGore reads of the app beside the rules: the cut, the creatures it drove, a figure's meshes, and the commands
/// that tag them.
#[derive(SystemParam)]
pub(super) struct GoreScene<'w, 's> {
    commands: Commands<'w, 's>,
    cutscenes: Res<'w, Cutscenes>,
    driven: ResMut<'w, super::CutsceneDrives>,
    reset_due: Local<'s, HashSet<u32>>,
    children: Query<'w, 's, &'static Children>,
    paths: Query<'w, 's, &'static crate::render::render_path::PathMaterials>,
}

/// TogglePhysics (36; `ActionTogglePhysics::Update` 0x007CFC90, core's `action_toggle_physics_update`): the switch the
/// cut's latest live update gave the actor put on its model's cloth, `Actor::SetClothPhysics` (0x007CF800): on the
/// model `Actor::GetEntity` (0x007CF410) gives (a mapped actor's bound creature's, or the figure of its creature
/// template), else on the plain model its model's name made (the actor's +0x154, at 0x007CF816). Both are what the
/// actor draws here, its creature or its figure ([`crate::render::cloth::set_cloth_simulation_in_tree`]); an actor that
/// draws nothing has neither in the exe (the JZ at 0x007CF81D). Nothing switches it back at the cut's end.
pub(super) fn drive_cloth_physics(
    cutscenes: Res<Cutscenes>,
    children: Query<&Children>,
    mut cloths: Query<&mut crate::render::cloth::ClothNode>,
) {
    let Some(playing) = cutscenes.playing.as_ref() else {
        return;
    };
    for acted in &playing.actors {
        if let (Some(entity), Some(enable)) = (acted.entity, acted.cloth_physics) {
            crate::render::cloth::set_cloth_simulation_in_tree(entity, enable, &children, &mut cloths);
        }
    }
}

/// `weaponparts.gda` (table 91): its `AttachNode` column names the node of the target's skeleton an ActionLinkToActor
/// row hangs on.
const WEAPON_PARTS: i32 = 91;

/// ActionLinkToActor (0x007D3CF0 Update, 0x007D1150 Unlink): the linked actor's model is attached to a node of the
/// target actor's, `Object::AttachToObjectNode` (0x0054D860, the model's virtual 0xF0) making an
/// `ObjectAttachDependency` that, each frame, puts the model at the node's place plus the node's turn of the offset
/// translation, turned by the node's orientation times the offset rotation (0x00568DB0): a Bevy child of the node's
/// entity with the offset as its local transform. The node is the target's default node (its own entity) when the name
/// is empty (`NodeID` -1, or a table cell left empty), the first crust hook of the id on the target's model when
/// `IsTargetCrust` (`CrustHookMap::FindSlot`, the hook node's name), else the bone `weaponparts.gda`'s `AttachNode`
/// names for the row (0x007D3D2F: table 0x5B, column 0x90028895). A target without the node attaches nothing. Unlink
/// (also Reset and the end of the action) detaches it: the model goes back under the parent it had.
///
/// `AttachToObjectNode` keeps the model's dependency on the same node of the same target (0x0054D950) and only then
/// leaves its emitters be; a new attachment, or one moved to another node of the target (the old dependency detached
/// and deleted, 0x0054D928), has every emitter's motion frames reset once the model is in place
/// (`UpdateMotionFrames(1)`, 0x0054DA2C), so no particle is born along the jump to the node: a
/// [`crate::render::vfx::PlaceTeleport`] of the model. The offset is written only where the link gives one (0x0054D9D1,
/// 0x0054D9F2; a link without UseOffset gives none): a kept dependency then keeps the offset it had, and a new one has
/// its constructor's (0x00542DD0: no translation, no turn), the model on its node.
///
/// The engine's state-5 branch, which writes the node's pose into the actor's own place and orientation
/// (0x007D3EAA..0x007D3F90, its test at 0x007D3EEF), never runs: the player enters state 5 only behind +0x99 bit 4
/// (0x007E3FA3), which none of its writers sets.
pub(super) fn drive_links(
    mut cutscenes: ResMut<Cutscenes>,
    install: Res<crate::world::level::Install>,
    mut commands: Commands,
    children: Query<&Children>,
    names: Query<&Name>,
    hooks: Query<&crate::creature::model_parts::CrustHook>,
    parents: Query<&ChildOf>,
    mut transforms: Query<&mut Transform>,
    mut wanted: Local<Vec<(Entity, Entity, Option<(paragon_core::math::Vec3, CoreQuat)>)>>,
    mut teleports: MessageWriter<crate::render::vfx::PlaceTeleport>,
) {
    let Some(playing) = cutscenes.bypass_change_detection().playing.as_mut() else {
        return;
    };
    wanted.clear();
    for acted in &playing.actors {
        let (Some(entity), Some(link)) = (acted.entity, acted.link) else {
            continue;
        };
        let Some(target) = playing
            .cut
            .actors
            .iter()
            .position(|a| i32::try_from(a.id).unwrap_or(-1) == link.target)
            .and_then(|i| playing.actors.get(i))
            .and_then(|t| t.entity)
            .filter(|t| *t != entity)
        else {
            continue;
        };
        let node = link_node(
            &link,
            target,
            children.iter_descendants(target),
            |e| hooks.get(e).ok().map(|h| i32::from(h.0)),
            |e, name| names.get(e).is_ok_and(|n| n.as_str().eq_ignore_ascii_case(name)),
            |row| {
                let Ok(Cell::Text(mut name)) = install.0.worksheet_cell(WEAPON_PARTS, row, "AttachNode") else {
                    return String::new();
                };
                name.truncate(name.trim_end().len());
                name.drain(..name.len() - name.trim_start().len());
                name
            },
        );
        if let Some(node) = node {
            wanted.push((entity, node, link.offset));
        }
    }
    playing.unlink(&mut commands, |entity| wanted.iter().any(|w| w.0 == entity));
    for &(entity, node, offset) in &*wanted {
        let parent = parents.get(entity).ok().map(ChildOf::parent);
        let (attachment, place) = attach_to_object_node(&mut playing.links, entity, node, parent, offset);
        if attachment != Attachment::Kept {
            commands.entity(entity).try_insert(ChildOf(node));
        }
        if attachment.resets_motion_frames() {
            teleports.write(crate::render::vfx::PlaceTeleport(entity));
        }
        if let Some((translation, rotation)) = place
            && let Ok(mut at) = transforms.get_mut(entity)
        {
            let (translation, rotation) = (translation.glam(), rotation.glam());
            if at.translation.to_array().map(f32::to_bits) != translation.to_array().map(f32::to_bits)
                || at.rotation.to_array().map(f32::to_bits) != rotation.to_array().map(f32::to_bits)
            {
                at.translation = translation;
                at.rotation = rotation;
            }
        }
    }
}

impl Playing {
    /// Restore the hierarchy when a track ends or the whole cut is released.
    pub(super) fn unlink(&mut self, commands: &mut Commands, linked: impl Fn(Entity) -> bool) {
        for (entity, parent) in rules::player::action_link_to_actor_unlink(&mut self.links, linked) {
            match parent {
                Some(parent) => commands.entity(entity).try_insert(ChildOf(parent)),
                None => commands.entity(entity).try_remove::<ChildOf>(),
            };
        }
    }
}

/// The weapons of the creatures a cut has bound, hung where the cut says. A bound creature's weapons go to their
/// sheathed nodes (BindLookAt's equip events 5 and 6, 0x007F2460); an ActionDrawWeapon (41, update 0x007D1210) then
/// attaches each hand's to its drawn node or back to its sheathed one, every live update, so here whenever the ask
/// changes. The cut's teardown sheathes them again (`ActionDrawWeapon::Reset` 0x007D1260,
/// [`rules::player::action_draw_weapon_reset`]), so a creature the conversation keeps bound between two line cuts holds
/// them sheathed. The release does not re-attach them (0x007F2800): the creature's own drawn state hangs them again
/// once the cut lets go (inferred, #169: what RebuildAppearanceFromEquipment, 0x006C1BF0, does to them was not read).
/// `stance` leaves them be while a creature acts.
pub(super) fn drive_weapons(
    cutscenes: Res<Cutscenes>,
    dialogue: Res<crate::conversation::dialogue::open_conversation::Dialogue>,
    table: Res<Objects>,
    creatures: Query<&paragon_core::game::combat::CreatureData>,
    mut commands: Commands,
    objects: ObjectDrawings,
    weapons: crate::creature::figure::Figured<&crate::world::level::Weapons>,
    parents: Query<&ChildOf>,
    mut drives: ResMut<super::CutsceneDrives>,
    mut bound_objects: Local<Vec<u32>>,
    mut wanted: Local<Vec<(u32, (bool, bool))>>,
) {
    let driven = &mut drives.weapons;
    wanted.clear();
    if let Some(playing) = cutscenes.playing.as_ref() {
        for acted in &playing.actors {
            let Some(entity) = acted.entity else { continue };
            if let Some(object) = acted.object {
                wanted.push((
                    object,
                    acted.weapons.unwrap_or_else(rules::player::action_draw_weapon_reset),
                ));
            } else if acted.figure
                && let Some(ask) = acted.weapons
                && let Some(equipment) = weapons.of(entity)
            {
                // A template figure has its own skeleton but no rules object. It leaves
                // with the cut, so there is no world equipment state to restore.
                for w in &equipment.0 {
                    let drawn = w.of_hands(ask);
                    let node = if drawn { w.drawn } else { Some(w.sheathed) };
                    if let Some((node, _)) = node
                        && !parents.get(w.holder).is_ok_and(|p| p.parent() == node)
                    {
                        attach_slot(&mut commands, w, drawn);
                    }
                }
            }
        }
    }
    if dialogue.is_changed() {
        *bound_objects = dialogue.bound_objects();
    }
    // Between line cuts, participants that are still bound keep their weapons sheathed.
    for &object in &*bound_objects {
        if !wanted.iter().any(|&(id, _)| id == object) {
            wanted.push((object, rules::player::action_draw_weapon_reset()));
        }
    }
    // The entity the cut bound the object to (the last actor bound to it), else its drawing.
    let bound = |object: u32| {
        cutscenes
            .playing
            .as_ref()?
            .actors
            .iter()
            .rev()
            .find_map(|acted| acted.entity.filter(|_| acted.object == Some(object)))
    };
    // Let go: hung by the creature's own drawn state.
    driven.retain(|object, (entity, _)| {
        if wanted.iter().any(|(o, _)| o == object) {
            return true;
        }
        let hands = table
            .entity(*object)
            .and_then(|entity| creatures.get(entity).ok())
            .map_or((false, false), |o| {
                (o.combat.main_hand_drawn(), o.combat.off_hand_drawn())
            });
        for w in weapons.of(*entity).iter().flat_map(|w| &w.0) {
            hang(&mut commands, w, w.of_hands(hands));
        }
        false
    });
    for &(object, ask) in &*wanted {
        let Some(entity) = bound(object).or_else(|| objects.entity(object)) else {
            continue;
        };
        if driven.get(&object).is_some_and(|(_, last)| *last == ask) {
            continue;
        }
        for w in weapons.of(entity).iter().flat_map(|w| &w.0) {
            // The hand is the appearance slot's: slot 3 takes the first ask (+0x28, PUSH 0x3 at 0x007D1225), slot 4 the
            // second (+0x29, PUSH 0x4 at 0x007D1239), whichever hand the drawn node is in (a bow in slot 3 is held
            // left).
            attach_slot(&mut commands, w, w.of_hands(ask));
        }
        driven.insert(object, (entity, ask));
    }
}

/// A weapon as `ActionDrawWeapon` attaches it (`AttachSlot` 0x007CFDB0, the node from table 6's column
/// `paragon_core::conversation::cutscene::weapon_node_column`): on its drawn node, or its sheathed one; a weapon whose
/// base item has no drawn node is left where it hangs.
fn attach_slot(commands: &mut Commands, w: &crate::world::level::Wielded, drawn: bool) {
    let node = if drawn { w.drawn } else { Some(w.sheathed) };
    if let Some((node, at)) = node {
        commands.entity(w.holder).insert((ChildOf(node), at));
    }
}

/// A weapon on its drawn node, or its sheathed one, as the creature's own drawn state hangs it once the cut lets go.
fn hang(commands: &mut Commands, w: &crate::world::level::Wielded, drawn: bool) {
    let (node, at) = if drawn {
        w.drawn.unwrap_or(w.sheathed)
    } else {
        w.sheathed
    };
    commands.entity(w.holder).insert((ChildOf(node), at));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::Acted;
    use crate::conversation::cutscene::tests_support::{
        acting, blank_actor, blank_kind, cut_of, play, timed, wielded_world,
    };
    use crate::vector::ToCore;
    use paragon_core::conversation::cutscene::actions::ActionKind;
    use paragon_core::world::state::object::ObjectType;
    use paragon_formats::cutscene::{Actor, Cutscene};

    fn parent_of(world: &World, entity: Entity) -> Option<Entity> {
        world.get::<ChildOf>(entity).map(ChildOf::parent)
    }

    #[test]
    fn wynne_draws_and_returns_the_staff_on_her_cutscene_figure() {
        use crate::creature::figure::FigureOf;
        use crate::world::level::{Weapons, Wielded};

        let Some(index) = crate::test_support::install() else {
            return;
        };
        let cut = Cutscene::parse(&index.read("cir200cs_wynnes_intro.cut").unwrap()).unwrap();
        let i = cut.actors.iter().position(|a| a.creature == "gen00fl_wynne").unwrap();
        let mut app = App::new();
        paragon_core::world::World::default().move_into(app.world_mut());
        app.init_resource::<crate::conversation::dialogue::open_conversation::Dialogue>()
            .init_resource::<Cutscenes>()
            .init_resource::<super::super::CutsceneDrives>()
            .add_systems(Update, drive_weapons);
        let world = app.world_mut();
        let actor = world.spawn_empty().id();
        let back = world.spawn_empty().id();
        let hand = world.spawn_empty().id();
        let holder = world.spawn(ChildOf(back)).id();
        world.spawn((
            FigureOf(actor),
            Weapons(vec![Wielded {
                slot: 3,
                holder,
                sheathed: (back, Transform::IDENTITY),
                drawn: Some((hand, Transform::IDENTITY)),
            }]),
        ));
        let mut playing = play(cut);
        playing.actors[i].entity = Some(actor);
        playing.actors[i].figure = true;
        world.resource_mut::<Cutscenes>().playing = Some(playing);
        for (seconds, expected) in [(0.1, hand), (7.5, hand), (9.0, back)] {
            let mut cuts = app.world_mut().resource_mut::<Cutscenes>();
            let playing = cuts.playing.as_mut().unwrap();
            playing.run_to(seconds);
            assert_eq!(playing.actors[i].weapons.map(|hands| hands.0), Some(expected == hand));
            app.update();
            assert_eq!(parent_of(app.world(), holder), Some(expected), "at {seconds}");
        }
    }

    /// `ActionDrawWeapon::AttachSlot` (0x007CFDB0): a base item whose row has no cell in the column (GetInt false, the
    /// JZ at 0x007CFE30) attaches nothing: a weapon with no drawn node, asked drawn, stays on the node it hangs from.
    #[test]
    fn action_draw_weapon_attach_slot_0x007cfdb0_leaves_a_weapon_with_no_cell_where_it_hangs() {
        let (mut world, w) = wielded_world(3, false);
        attach_slot(&mut world.commands(), &w, false);
        world.flush();
        assert_eq!(parent_of(&world, w.holder), Some(w.sheathed.0));
        attach_slot(&mut world.commands(), &w, true);
        world.flush();
        assert_eq!(
            parent_of(&world, w.holder),
            Some(w.sheathed.0),
            "no drawn cell: not moved"
        );
        let (mut world, w) = wielded_world(3, true);
        attach_slot(&mut world.commands(), &w, true);
        world.flush();
        assert_eq!(parent_of(&world, w.holder), w.drawn.map(|(n, _)| n));
        assert_eq!(world.get::<Transform>(w.holder), w.drawn.map(|(_, at)| at).as_ref());
    }

    /// `ActionSetGore::Update` (0x007CFCA0) gives the bound creature its gore through `CAppearance::SetGore` (the CALL
    /// at 0x007CFCC8, within 0 and 1), and at the cut's end every SetGore action's `Reset` (0x007CFD00, at 0x007CFD10)
    /// sets it to 0, the creature of an actor whose action never ran included.
    #[test]
    fn action_set_gore_0x007cfd00_resets_every_actor_with_the_action_at_the_cuts_end() {
        /// Fixture: a gore past the top, which the setter takes as 1.
        const PAST_THE_TOP: f32 = 2.0;
        /// Fixture: the gore the second creature had before the cut.
        const BEFORE: f32 = 0.4;
        /// Fixture: the cut's run time, the actions' stop.
        const RUN: f32 = 100.0;
        let (mut world, ids) = creatures(2);
        let (ran, waiting) = (ids[0], ids[1]);
        world.model_state_mut(waiting).unwrap().gore = BEFORE;
        let gore = || timed(blank_kind(SET_GORE), 0.0, RUN);
        let mut app = gore_app_with(world, cut_of(RUN, vec![acting(vec![gore()]), acting(vec![gore()])]));
        gore_actor(&mut app, 0).object = Some(ran);
        gore_actor(&mut app, 0).gore = Some(PAST_THE_TOP);
        gore_actor(&mut app, 1).object = Some(waiting);
        app.update();
        assert_eq!(gore_of(&app, ran), 1.0, "clamped by the setter");
        assert_eq!(
            gore_of(&app, waiting),
            BEFORE,
            "nothing until the action runs or the cut ends"
        );
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        assert_eq!(gore_of(&app, ran), 0.0);
        assert_eq!(gore_of(&app, waiting), 0.0, "reset though its action never ran");
    }

    /// `ActionSetGore::Reset` (0x007CFD00) is a SetGore action's own: at the cut's end the creature of an actor with no
    /// SetGore action keeps its gore, while the one beside it with the action is cleared.
    #[test]
    fn action_set_gore_reset_0x007cfd00_leaves_an_actor_without_the_action_be() {
        let (mut world, ids) = creatures(2);
        let (with, without) = (ids[0], ids[1]);
        world.model_state_mut(with).unwrap().gore = 0.4;
        world.model_state_mut(without).unwrap().gore = 0.6;
        let cut = cut_of(
            100.0,
            vec![acting(vec![timed(blank_kind(SET_GORE), 0.0, 100.0)]), blank_actor()],
        );
        let mut app = gore_app_with(world, cut);
        gore_actor(&mut app, 0).object = Some(with);
        gore_actor(&mut app, 1).object = Some(without);
        app.update();
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        assert_eq!(gore_of(&app, with), 0.0, "reset by its action");
        assert_eq!(gore_of(&app, without), 0.6, "no SetGore action, no reset");
    }

    /// A load in the middle of a cut ends the session (`end_session`, the load's teardown): the creatures a SetGore
    /// action drove are gone with their world, and the loaded world's creature of the same id keeps the gore it was
    /// loaded with, as the exe's actions go with their destroyed actors before the load's world is made.
    #[test]
    fn a_load_mid_cut_leaves_the_loaded_worlds_creature_of_the_same_id_as_loaded() {
        /// Fixture: the gore the loaded game's creature was saved with.
        const SAVED: f32 = 0.6;
        let (world, ids) = creatures(1);
        let c = ids[0];
        let mut app = gore_app(world);
        gore_actor(&mut app, 0).object = Some(c);
        gore_actor(&mut app, 0).gore = Some(0.25);
        app.update();
        assert_eq!(gore_of(&app, c), 0.25);
        super::super::end_session(app.world_mut());
        let (mut loaded, loaded_ids) = creatures(1);
        assert_eq!(
            loaded_ids,
            [c],
            "the loaded game's creature has the id of the one the cut drove"
        );
        loaded.model_state_mut(c).unwrap().gore = SAVED;
        crate::scripting::rules::unload_module(app.world_mut(), loaded);
        app.update();
        assert_eq!(gore_of(&app, c), SAVED);
    }

    /// Fixture: a rules' world of `n` creatures in the module, and their ids.
    fn creatures(n: usize) -> (paragon_core::world::World, Vec<u32>) {
        let mut world = paragon_core::world::World::default();
        let area = world.module();
        let ids = (0..n)
            .map(|i| {
                let tag = format!("c{i}");
                world.add(ObjectType::Creature, &tag, &tag, area, Vec3::ZERO.core())
            })
            .collect();
        (world, ids)
    }

    /// An app running [`drive_gore`] over `cut`, playing, with `world` as the script world.
    fn gore_app_with(world: paragon_core::world::World, cut: Cutscene) -> App {
        let mut app = App::new();
        world.move_into(app.world_mut());
        app.init_resource::<Cutscenes>()
            .init_resource::<super::super::CutsceneDrives>()
            .add_systems(Update, drive_gore);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(play(cut));
        app
    }

    /// A mesh drawn on the vanilla path in `app`, a character mesh's material where `character`, else a standard one.
    fn spawn_mesh(app: &mut App, character: bool) -> Entity {
        use crate::render::render_path::{PathMaterials, Vanilla};
        let vanilla = if character {
            Vanilla::Character(Handle::default())
        } else {
            Vanilla::Standard(Handle::default())
        };
        app.world_mut().spawn(PathMaterials::new(vanilla, None)).id()
    }

    /// [`gore_app_with`] a cut of one actor with a SetGore action. The actor names a creature template and no model, as
    /// one `Actor::Bind` (0x007E36B0) assembles a figure for.
    fn gore_app(world: paragon_core::world::World) -> App {
        let actor = Actor {
            creature: "template".into(),
            ..acting(vec![timed(blank_kind(SET_GORE), 0.0, 100.0)])
        };
        gore_app_with(world, cut_of(100.0, vec![actor]))
    }

    /// An actor's state in the playing cut of [`gore_app_with`].
    fn gore_actor(app: &mut App, actor: usize) -> Mut<'_, Acted> {
        app.world_mut()
            .resource_mut::<Cutscenes>()
            .map_unchanged(|c| &mut c.playing.as_mut().unwrap().actors[actor])
    }

    /// The gore of object `o` in the app's rules' world.
    fn gore_of(app: &App, o: u32) -> f32 {
        let entity = app
            .world()
            .resource::<paragon_core::world::state::object_table::Objects>()
            .entity(o)
            .unwrap();
        app.world().get::<ModelState>(entity).unwrap().gore
    }

    /// 0x007CFCA0 hands the action's level to `CAppearance::SetGore` (0x00747C40): one within 0 and 1 is stored as
    /// given, one below 0 as 0.
    #[test]
    fn action_set_gore_update_0x007cfca0_stores_a_level_within_the_range_as_given_and_one_below_as_zero() {
        let (world, ids) = creatures(1);
        let c = ids[0];
        let mut app = gore_app(world);
        gore_actor(&mut app, 0).object = Some(c);
        gore_actor(&mut app, 0).gore = Some(0.25);
        app.update();
        assert_eq!(gore_of(&app, c), 0.25);
        gore_actor(&mut app, 0).gore = Some(-0.5);
        app.update();
        assert_eq!(gore_of(&app, c), 0.0, "clamped at 0 by the setter");
    }

    /// 0x007CFCA0 runs every live update: a later level replaces the one before, lower or higher.
    #[test]
    fn action_set_gore_update_0x007cfca0_each_update_replaces_the_level() {
        let (world, ids) = creatures(1);
        let c = ids[0];
        let mut app = gore_app(world);
        gore_actor(&mut app, 0).object = Some(c);
        gore_actor(&mut app, 0).gore = Some(0.75);
        app.update();
        assert_eq!(gore_of(&app, c), 0.75);
        gore_actor(&mut app, 0).gore = Some(0.1);
        app.update();
        assert_eq!(gore_of(&app, c), 0.1);
        gore_actor(&mut app, 0).gore = Some(0.5);
        app.update();
        assert_eq!(gore_of(&app, c), 0.5);
    }

    /// An unmapped actor that names a model has the bare model at +0x154 (`Actor::Bind` 0x007E38B5), which `GetEntity`
    /// (0x007CF410) does not answer (the JZ at 0x007CFCE5): what it draws takes no gore, template or not.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actor_drawn_from_a_model_name_takes_no_gore() {
        let mut app = gore_app(paragon_core::world::World::default());
        app.world_mut()
            .resource_mut::<Cutscenes>()
            .playing
            .as_mut()
            .unwrap()
            .cut
            .actors[0]
            .model = "model".into();
        let mesh = spawn_mesh(&mut app, true);
        let figure = app.world_mut().spawn_empty().add_child(mesh).id();
        gore_actor(&mut app, 0).figure = true;
        gore_actor(&mut app, 0).entity = Some(figure);
        gore_actor(&mut app, 0).gore = Some(0.5);
        app.update();
        assert!(app.world().get::<bevy::mesh::MeshTag>(mesh).is_none());
    }

    /// An actor with no mapped creature has its own model (`GetEntity` 0x007CF410: the figure of its creature template)
    /// take the level through `SetModelGoreThreshold` (0x006B1BC0, at 0x007CFCEF): no appearance's getter is asked, so
    /// the `ShowGore` option off does not hide it, and only the character meshes of its tree carry it.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actors_model_takes_the_level_straight() {
        let mut world = paragon_core::world::World::default();
        world.interface_mut().show_gore = false;
        let mut app = gore_app(world);
        let mesh = spawn_mesh(&mut app, true);
        let other = spawn_mesh(&mut app, false);
        let figure = app.world_mut().spawn_empty().add_children(&[mesh, other]).id();
        gore_actor(&mut app, 0).figure = true;
        gore_actor(&mut app, 0).entity = Some(figure);
        gore_actor(&mut app, 0).gore = Some(0.25);
        app.update();
        let tag = app.world().get::<bevy::mesh::MeshTag>(mesh).map(|t| t.value);
        assert_eq!(
            tag,
            Some(paragon_core::world::creature::gore::tag(0.25)),
            "the level as given, ShowGore off"
        );
        assert_ne!(tag, Some(paragon_core::world::creature::gore::tag(0.0)));
        assert!(
            app.world().get::<bevy::mesh::MeshTag>(other).is_none(),
            "not a character mesh"
        );
        let late_mesh = spawn_mesh(&mut app, true);
        let world = app.world_mut();
        world.entity_mut(figure).add_child(late_mesh);
        world.clear_trackers();
        world.run_schedule(Update);
        let original = world.entity(mesh).get_ref::<MeshTag>().unwrap();
        assert!(!original.is_changed());
        assert_eq!(world.get::<MeshTag>(late_mesh), Some(&*original));

        gore_actor(&mut app, 0).gore = Some(0.1);
        app.update();
        let tag = app.world().get::<bevy::mesh::MeshTag>(mesh).map(|t| t.value);
        assert_eq!(
            tag,
            Some(paragon_core::world::creature::gore::tag(0.1)),
            "every live update"
        );
    }

    /// An unmapped actor with no model (`GetEntity` null, the JZ at 0x007CFCE5) changes nothing; nor does one whose
    /// action has not updated.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actor_without_a_model_or_a_level_changes_nothing() {
        let mut app = gore_app(paragon_core::world::World::default());
        let mesh = spawn_mesh(&mut app, true);
        let figure = app.world_mut().spawn_empty().add_child(mesh).id();
        gore_actor(&mut app, 0).figure = true;
        gore_actor(&mut app, 0).gore = Some(0.5);
        app.update();
        assert!(app.world().get::<bevy::mesh::MeshTag>(mesh).is_none(), "no model");
        gore_actor(&mut app, 0).entity = Some(figure);
        gore_actor(&mut app, 0).gore = None;
        app.update();
        assert!(app.world().get::<bevy::mesh::MeshTag>(mesh).is_none(), "no level yet");
    }

    /// `ActionTogglePhysics::Update` (0x007CFC90) switches the cloth of its own actor's model alone (the one
    /// `Actor::GetEntity` 0x007CF410 gives, else the actor's +0x154), through `SetClothPhysics` (0x007CF800); nothing
    /// switches it back when the cut is let go.
    #[test]
    fn action_toggle_physics_update_0x007cfc90_switches_its_own_actors_model_and_keeps_after_the_cut() {
        let cloth = || paragon_assets::Cloth {
            material: String::new(),
            stretching_stiffness: 1.0,
            bending_stiffness: 0.1,
            damping: 0.0,
            density: 1.0,
            solver_iterations: 5,
            external_acceleration: [0.0; 3],
            flags: paragon_assets::Cloth::GRAVITY,
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
            uvs: vec![[0.0, 0.0]; 3],
            indices: vec![0, 1, 2],
            attachments: Vec::new(),
        };
        let mut app = App::new();
        app.init_resource::<Cutscenes>()
            .add_systems(Update, drive_cloth_physics);
        let switched = app.world_mut().spawn_empty().id();
        let cape = app
            .world_mut()
            .spawn((
                crate::render::cloth::ClothNode::new(&cloth(), Handle::default()),
                ChildOf(switched),
            ))
            .id();
        let other = app.world_mut().spawn_empty().id();
        let banner = app
            .world_mut()
            .spawn((
                crate::render::cloth::ClothNode::new(&cloth(), Handle::default()),
                ChildOf(other),
            ))
            .id();
        let toggle = || timed(blank_kind(ActionKind::TogglePhysics as u8), 0.0, 10.0);
        let mut playing = play(cut_of(
            10.0,
            vec![acting(vec![toggle()]), acting(vec![toggle()]), acting(vec![toggle()])],
        ));
        playing.actors[0].entity = Some(switched);
        playing.actors[0].cloth_physics = Some(false);
        playing.actors[1].entity = Some(other);
        // An actor with no model (neither arm of `SetClothPhysics`, the JZ at 0x007CF81D): its switch falls on nothing.
        playing.actors[2].cloth_physics = Some(false);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        app.update();
        let simulating = |app: &App, e: Entity| {
            app.world()
                .get::<crate::render::cloth::ClothNode>(e)
                .expect("cloth")
                .simulating()
        };
        assert!(!simulating(&app, cape));
        assert!(
            simulating(&app, banner),
            "an actor whose action has not updated keeps its cloth's own"
        );
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        assert!(!simulating(&app, cape), "no reset at the cut's end");
    }
}
