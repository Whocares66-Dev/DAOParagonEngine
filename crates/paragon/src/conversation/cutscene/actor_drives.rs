//! What a playing cutscene drives on its actors each frame: gore, cloth, links to other actors, weapons.

use crate::conversation::cutscene::{Cutscenes, SET_GORE};
use crate::scripting::{Objects, rules as seam};
use crate::vector::ToGlam;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::player::{
    Attachment, action_link_to_actor_unlink, attach_to_object_node, link_node,
};
use paragon_core::math::Quat as CoreQuat;
use paragon_data::tables::Tables;

/// SetGore (45; `ActionSetGore::Update` 0x007CFCA0, core's `action_set_gore_update`, which says what takes the level): a
/// mapped creature's appearance through its setter (`Object::set_gore`, `CAppearance::SetGore` 0x00747C40, called at
/// 0x007CFCC3: within 0 and 1), the creature's own level being what its model then draws (`CCCreature::ApplyGoreLevel`
/// 0x006B73C0, `creature/gore.rs`); or, for an actor with no creature, the figure assembled from its creature template
/// (the model `Actor::GetEntity` 0x007CF410 gives), its meshes straight (`SetModelGoreThreshold` 0x006B1BC0 at
/// 0x007CFCEF: unclamped, and with no `ShowGore` test). Every live update, so here whenever the cut's value reaches the
/// actor, and on a figure every update after, which also reaches a mesh it draws later.
///
/// At the cut's end `Actor::Reset` (0x007D8920) calls every action's slot 2, updated or not: the SetGore action's
/// (0x007CFD00, at 0x007CFD10) sets 0.0 through the same setter, so every creature bound to an actor with a SetGore
/// action is clean after, whatever it had before the cut and whether or not its action ran (DAOLib dev/CUTSCENES.md).
/// Its 0.0 on an unmapped actor's figure (0x007CFD4B) falls on a model the cut's end then despawns. Exclusive: the gore
/// is set on the creatures' objects in the rules.
pub(super) fn drive_gore(world: &mut World, scene: &mut SystemState<GoreScene>) {
    if !seam::has_rules(world) {
        return;
    }
    let (asked, gone) = {
        let Ok(mut s) = scene.get(world) else {
            return;
        };
        let rules = seam::rules(world);
        let mut asked: HashMap<u32, f32> = HashMap::new();
        let mut reset_due: std::collections::HashSet<u32> = std::collections::HashSet::new();
        if let Some(playing) = s.cutscenes.playing.as_ref() {
            for (acted, actor) in playing.actors.iter().zip(&playing.cut.actors) {
                if !actor.actions.iter().any(|x| x.kind_type == SET_GORE) {
                    continue;
                }
                if let Some(object) = acted.object {
                    reset_due.insert(object);
                }
                let Some(gore) = acted.gore else { continue };
                match paragon_core::conversation::cutscene::actions::action_set_gore_update(
                    rules,
                    acted.object,
                    &actor.model,
                    &actor.creature,
                ) {
                    Some(paragon_core::conversation::cutscene::actions::GoreTaker::Appearance(object)) => {
                        asked.insert(object, gore);
                    }
                    Some(paragon_core::conversation::cutscene::actions::GoreTaker::Model) => {
                        if let Some(model) = acted.entity {
                            crate::creature::gore::set_model_gore_threshold(
                                &mut s.commands,
                                model,
                                gore,
                                &s.children,
                                &s.paths,
                            );
                        }
                    }
                    None => {}
                }
            }
        }
        // The cut ended (or the actor let its object go): each SetGore action's Reset (0x007CFD00).
        let gone: Vec<u32> = s.driven.difference(&reset_due).copied().collect();
        *s.driven = reset_due;
        (asked, gone)
    };
    if !asked.is_empty() || !gone.is_empty() {
        let rules = seam::rules_mut(world);
        for (&object, &gore) in &asked {
            if let Some(o) = rules.get_mut(object) {
                o.set_gore(gore);
            }
        }
        for object in gone {
            if let Some(o) = rules.get_mut(object) {
                o.set_gore(0.0);
            }
        }
    }
    scene.apply(world);
}

/// What SetGore reads of the app beside the rules: the cut, the creatures it drove, a figure's meshes, and the commands
/// that tag them.
#[derive(SystemParam)]
pub(super) struct GoreScene<'w, 's> {
    commands: Commands<'w, 's>,
    cutscenes: Res<'w, Cutscenes>,
    driven: Local<'s, std::collections::HashSet<u32>>,
    children: Query<'w, 's, &'static Children>,
    paths: Query<'w, 's, &'static crate::render::render_path::PathMaterials>,
}

/// TogglePhysics (36; `ActionTogglePhysics::Update` 0x007CFC90, core's `action_toggle_physics_update`): the switch the cut's
/// latest live update gave the actor put on its model's cloth, `Actor::SetClothPhysics` (0x007CF800): on the model
/// `Actor::GetEntity` (0x007CF410) gives (a mapped actor's bound creature's, or the figure of its creature template), else
/// on the plain model its model's name made (the actor's +0x154, at 0x007CF816). Both are what the actor draws here, its
/// creature or its figure ([`crate::render::cloth::set_cloth_simulation_in_tree`]); an actor that draws nothing has neither
/// in the exe (the JZ at 0x007CF81D). Nothing switches it back at the cut's end.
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

/// `weaponparts.gda` (table 91): its `AttachNode` column names the node of the target's skeleton an ActionLinkToActor row hangs on.
const WEAPON_PARTS: i32 = 91;

/// ActionLinkToActor (0x007D3CF0 Update, 0x007D1150 Unlink): the linked actor's model is attached to a node of the target actor's,
/// `Object::AttachToObjectNode` (0x0054D860, the model's virtual 0xF0) making an `ObjectAttachDependency` that, each frame,
/// puts the model at the node's place plus the node's turn of the offset translation, turned by the node's orientation times the
/// offset rotation (0x00568DB0): a Bevy child of the node's entity with the offset as its local transform. The node is the target's
/// default node (its own entity) when the name is empty (`NodeID` -1, or a table cell left empty), the first crust hook of the id
/// on the target's model when `IsTargetCrust` (`CrustHookMap::FindSlot`, the hook node's name), else the bone `weaponparts.gda`'s
/// `AttachNode` names for the row (0x007D3D2F: table 0x5B, column 0x90028895). A target without the node attaches nothing. Unlink
/// (also Reset and the end of the action) detaches it: the model goes back under the parent it had.
///
/// `AttachToObjectNode` keeps the model's dependency on the same node of the same target (0x0054D950) and only then leaves its
/// emitters be; a new attachment, or one moved to another node of the target (the old dependency detached and deleted,
/// 0x0054D928), has every emitter's motion frames reset once the model is in place (`UpdateMotionFrames(1)`, 0x0054DA2C), so
/// no particle is born along the jump to the node: a [`crate::render::vfx::PlaceTeleport`] of the model. The offset is written
/// only where the link gives one (0x0054D9D1, 0x0054D9F2; a link without UseOffset gives none): a kept dependency then keeps
/// the offset it had, and a new one has its constructor's (0x00542DD0: no translation, no turn), the model on its node.
///
/// The engine's state-5 branch, which writes the node's pose into the actor's own place and orientation (0x007D3EAA..0x007D3F90,
/// its test at 0x007D3EEF), never runs: the player enters state 5 only behind +0x99 bit 4 (0x007E3FA3), which none of its
/// writers sets.
pub(super) fn drive_links(
    cutscenes: Res<Cutscenes>,
    install: Res<crate::world::level::Install>,
    mut commands: Commands,
    children: Query<&Children>,
    names: Query<&Name>,
    hooks: Query<&crate::creature::model_parts::CrustHook>,
    parents: Query<&ChildOf>,
    mut transforms: Query<&mut Transform>,
    mut active: Local<std::collections::HashMap<Entity, (Option<Entity>, Entity)>>,
    mut teleports: MessageWriter<crate::render::vfx::PlaceTeleport>,
) {
    let mut wanted: Vec<(Entity, Entity, Option<(paragon_core::math::Vec3, CoreQuat)>)> = Vec::new();
    if let Some(playing) = cutscenes.playing.as_ref() {
        let ids: Vec<i32> = playing
            .cut
            .actors
            .iter()
            .map(|a| i32::try_from(a.id).unwrap_or(-1))
            .collect();
        for acted in &playing.actors {
            let (Some(entity), Some(link)) = (acted.entity, acted.link) else {
                continue;
            };
            let Some(target) = paragon_core::conversation::cutscene::actor_list::find_actor_by_id(&ids, link.target)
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
                    install
                        .0
                        .worksheet_cell(WEAPON_PARTS, row, "AttachNode")
                        .ok()
                        .and_then(|c| c.text().map(|t| t.trim().to_owned()))
                        .unwrap_or_default()
                },
            );
            if let Some(node) = node {
                wanted.push((entity, node, link.offset));
            }
        }
    }
    for (entity, prev) in action_link_to_actor_unlink(&mut active, |e| wanted.iter().any(|w| w.0 == e)) {
        match prev {
            Some(parent) => commands.entity(entity).try_insert(ChildOf(parent)),
            None => commands.entity(entity).try_remove::<ChildOf>(),
        };
    }
    for (entity, node, offset) in wanted {
        let parent = parents.get(entity).ok().map(ChildOf::parent);
        let (attachment, place) = attach_to_object_node(&mut active, entity, node, parent, offset);
        if attachment != Attachment::Kept {
            commands.entity(entity).try_insert(ChildOf(node));
        }
        if attachment.resets_motion_frames() {
            teleports.write(crate::render::vfx::PlaceTeleport(entity));
        }
        if let Some((translation, rotation)) = place
            && let Ok(mut at) = transforms.get_mut(entity)
        {
            at.translation = translation.glam();
            at.rotation = rotation.glam();
        }
    }
}

/// The weapons of the creatures a cut has bound, hung where the cut says. A bound creature's weapons go to their sheathed
/// nodes (BindLookAt's equip events 5 and 6, 0x007F2460); an ActionDrawWeapon (41, update 0x007D1210) then attaches each hand's
/// to its drawn node or back to its sheathed one, every live update, so here whenever the ask changes. The cut's teardown
/// sheathes them again (`ActionDrawWeapon::Reset` 0x007D1260, [`rules::player::action_draw_weapon_reset`]), so a creature the
/// conversation keeps bound between two line cuts holds them sheathed. The release does not
/// re-attach them (0x007F2800): the creature's own drawn state hangs them again once the cut lets go (inferred, #169: what
/// RebuildAppearanceFromEquipment, 0x006C1BF0, does to them was not read). `stance` leaves them be while a creature acts.
pub(super) fn drive_weapons(
    cutscenes: Res<Cutscenes>,
    dialogue: Res<crate::conversation::dialogue::open_conversation::Dialogue>,
    world: seam::Rules,
    mut commands: Commands,
    objects: Objects,
    weapons: crate::creature::figure::Figured<&crate::world::level::Weapons>,
    mut driven: Local<HashMap<u32, (Entity, (bool, bool))>>,
) {
    let mut asks: Vec<(u32, (bool, bool))> = Vec::new();
    let mut entities: HashMap<u32, Entity> = HashMap::new();
    if let Some(playing) = cutscenes.playing.as_ref() {
        for acted in &playing.actors {
            if let (Some(entity), Some(object)) = (acted.entity, acted.object) {
                asks.push((object, acted.weapons.unwrap_or((false, false))));
                entities.insert(object, entity);
            }
        }
    }
    let wanted = rules::player::wanted_weapons(&asks, &dialogue.bound_objects());
    // Let go: hung by the creature's own drawn state.
    driven.retain(|object, (entity, _)| {
        if wanted.iter().any(|(o, _)| o == object) {
            return true;
        }
        let hands = world.creature(*object).map_or((false, false), |o| {
            (o.combat.main_hand_drawn(), o.combat.off_hand_drawn())
        });
        for w in weapons.of(*entity).iter().flat_map(|w| &w.0) {
            hang(&mut commands, w, w.of_hands(hands));
        }
        false
    });
    for (object, ask) in wanted {
        let Some(entity) = entities.get(&object).copied().or_else(|| objects.entity(object)) else {
            continue;
        };
        if driven.get(&object).is_some_and(|(_, last)| *last == ask) {
            continue;
        }
        for w in weapons.of(entity).iter().flat_map(|w| &w.0) {
            // The hand is the appearance slot's: slot 3 takes the first ask (+0x28, PUSH 0x3 at 0x007D1225), slot 4 the
            // second (+0x29, PUSH 0x4 at 0x007D1239), whichever hand the drawn node is in (a bow in slot 3 is held left).
            attach_slot(&mut commands, w, w.of_hands(ask));
        }
        driven.insert(object, (entity, ask));
    }
}

/// A weapon as `ActionDrawWeapon` attaches it (`AttachSlot` 0x007CFDB0, the node from table 6's column
/// `paragon_core::conversation::cutscene::weapon_node_column`): on its drawn node, or its sheathed one; a weapon whose base item has no drawn
/// node is left where it hangs.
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
    use crate::conversation::cutscene::tests_support::wielded_world;
    use crate::conversation::cutscene::{Acted, Playing};
    use crate::vector::ToCore;
    use daolib_sys::{Cutscene, CutsceneAction, CutsceneActor};
    use paragon_core::conversation::cutscene::actions::ActionKind;

    fn parent_of(world: &World, entity: Entity) -> Option<Entity> {
        world.get::<ChildOf>(entity).map(ChildOf::parent)
    }

    /// `ActionDrawWeapon::AttachSlot` (0x007CFDB0): a base item whose row has no cell in the column (GetInt false, the JZ at
    /// 0x007CFE30) attaches nothing: a weapon with no drawn node, asked drawn, stays on the node it hangs from.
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

    /// `ActionSetGore::Update` (0x007CFCA0) gives the bound creature its gore through `CAppearance::SetGore` (the CALL at
    /// 0x007CFCC8, within 0 and 1), and at the cut's end every SetGore action's `Reset` (0x007CFD00, at 0x007CFD10) sets it to 0,
    /// the creature of an actor whose action never ran included.
    #[test]
    fn action_set_gore_0x007cfd00_resets_every_actor_with_the_action_at_the_cuts_end() {
        /// Fixture: a gore past the top, which the setter takes as 1.
        const PAST_THE_TOP: f32 = 2.0;
        /// Fixture: the gore the second creature had before the cut.
        const BEFORE: f32 = 0.4;
        /// Fixture: the cut's run time, the actions' stop.
        const RUN: f32 = 100.0;
        let mut world = paragon_core::world::World::default();
        let area = world.module();
        let ran = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "a",
            "a",
            area,
            Vec3::ZERO.core(),
        );
        let waiting = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "b",
            "b",
            area,
            Vec3::ZERO.core(),
        );
        world.get_mut(waiting).unwrap().gore = BEFORE;
        let mut app = App::new();
        seam::rules_into(app.world_mut(), world);
        app.init_resource::<Cutscenes>()
            .add_systems(Update, drive_gore);
        let gore = || CutsceneAction {
            kind_type: SET_GORE,
            stop: RUN,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: RUN,
            actors: vec![
                CutsceneActor {
                    actions: vec![gore()],
                    ..Default::default()
                },
                CutsceneActor {
                    actions: vec![gore()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.actors[0].object = Some(ran);
        playing.actors[0].gore = Some(PAST_THE_TOP);
        playing.actors[1].object = Some(waiting);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        app.update();
        let gore_of = |app: &App, o: u32| {
            seam::rules(app.world()).get(o).unwrap().gore
        };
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
        let mut world = paragon_core::world::World::default();
        let area = world.module();
        let with = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "a",
            "a",
            area,
            Vec3::ZERO.core(),
        );
        let without = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "b",
            "b",
            area,
            Vec3::ZERO.core(),
        );
        world.get_mut(with).unwrap().gore = 0.4;
        world.get_mut(without).unwrap().gore = 0.6;
        let mut app = App::new();
        seam::rules_into(app.world_mut(), world);
        app.init_resource::<Cutscenes>()
            .add_systems(Update, drive_gore);
        let cut = Cutscene {
            run_time: 100.0,
            actors: vec![
                CutsceneActor {
                    actions: vec![CutsceneAction {
                        kind_type: SET_GORE,
                        stop: 100.0,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                CutsceneActor::default(),
            ],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.actors[0].object = Some(with);
        playing.actors[1].object = Some(without);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        app.update();
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        assert_eq!(gore_of_object(&app, with), 0.0, "reset by its action");
        assert_eq!(gore_of_object(&app, without), 0.6, "no SetGore action, no reset");
    }

    /// An app running [`drive_gore`] over a cut of one actor with a SetGore action, playing, with `world` as the script world.
    /// The actor names a creature template and no model, as one `Actor::Bind` (0x007E36B0) assembles a figure for.
    fn gore_app(world: paragon_core::world::World) -> App {
        let mut app = App::new();
        seam::rules_into(app.world_mut(), world);
        app.init_resource::<Cutscenes>()
            .add_systems(Update, drive_gore);
        let cut = Cutscene {
            run_time: 100.0,
            actors: vec![CutsceneActor {
                creature: "template".into(),
                actions: vec![CutsceneAction {
                    kind_type: SET_GORE,
                    stop: 100.0,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        app
    }

    /// The actor's state in the playing cut of [`gore_app`].
    fn gore_actor(app: &mut App) -> Mut<'_, Acted> {
        app.world_mut()
            .resource_mut::<Cutscenes>()
            .map_unchanged(|c| &mut c.playing.as_mut().unwrap().actors[0])
    }

    fn gore_of_object(app: &App, o: u32) -> f32 {
        seam::rules(app.world()).get(o).unwrap().gore
    }

    /// 0x007CFCA0 hands the action's level to `CAppearance::SetGore` (0x00747C40): one within 0 and 1 is stored as given,
    /// one below 0 as 0.
    #[test]
    fn action_set_gore_update_0x007cfca0_stores_a_level_within_the_range_as_given_and_one_below_as_zero() {
        let mut world = paragon_core::world::World::default();
        let area = world.module();
        let c = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "a",
            "a",
            area,
            Vec3::ZERO.core(),
        );
        let mut app = gore_app(world);
        gore_actor(&mut app).object = Some(c);
        gore_actor(&mut app).gore = Some(0.25);
        app.update();
        assert_eq!(gore_of_object(&app, c), 0.25);
        gore_actor(&mut app).gore = Some(-0.5);
        app.update();
        assert_eq!(gore_of_object(&app, c), 0.0, "clamped at 0 by the setter");
    }

    /// 0x007CFCA0 runs every live update: a later level replaces the one before, lower or higher.
    #[test]
    fn action_set_gore_update_0x007cfca0_each_update_replaces_the_level() {
        let mut world = paragon_core::world::World::default();
        let area = world.module();
        let c = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "a",
            "a",
            area,
            Vec3::ZERO.core(),
        );
        let mut app = gore_app(world);
        gore_actor(&mut app).object = Some(c);
        gore_actor(&mut app).gore = Some(0.75);
        app.update();
        assert_eq!(gore_of_object(&app, c), 0.75);
        gore_actor(&mut app).gore = Some(0.1);
        app.update();
        assert_eq!(gore_of_object(&app, c), 0.1);
        gore_actor(&mut app).gore = Some(0.5);
        app.update();
        assert_eq!(gore_of_object(&app, c), 0.5);
    }

    /// An unmapped actor that names a model has the bare model at +0x154 (`Actor::Bind` 0x007E38B5), which `GetEntity`
    /// (0x007CF410) does not answer (the JZ at 0x007CFCE5): what it draws takes no gore, template or not.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actor_drawn_from_a_model_name_takes_no_gore() {
        use crate::render::render_path::{PathMaterials, Vanilla};
        let mut app = gore_app(paragon_core::world::World::default());
        app.world_mut()
            .resource_mut::<Cutscenes>()
            .playing
            .as_mut()
            .unwrap()
            .cut
            .actors[0]
            .model = "model".into();
        let mesh = app
            .world_mut()
            .spawn(PathMaterials {
                vanilla: Vanilla::Character(Handle::default()),
                instance: None,
            })
            .id();
        let figure = app.world_mut().spawn_empty().add_child(mesh).id();
        gore_actor(&mut app).figure = true;
        gore_actor(&mut app).entity = Some(figure);
        gore_actor(&mut app).gore = Some(0.5);
        app.update();
        assert!(app.world().get::<bevy::mesh::MeshTag>(mesh).is_none());
    }

    /// An actor with no mapped creature has its own model (`GetEntity` 0x007CF410: the figure of its creature template) take
    /// the level through `SetModelGoreThreshold` (0x006B1BC0, at 0x007CFCEF): no appearance's getter is asked, so the
    /// `ShowGore` option off does not hide it, and only the character meshes of its tree carry it.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actors_model_takes_the_level_straight() {
        use crate::render::render_path::{PathMaterials, Vanilla};
        let mut world = paragon_core::world::World::default();
        world.interface.show_gore = false;
        let mut app = gore_app(world);
        let mesh = app
            .world_mut()
            .spawn(PathMaterials {
                vanilla: Vanilla::Character(Handle::default()),
                instance: None,
            })
            .id();
        let other = app
            .world_mut()
            .spawn(PathMaterials {
                vanilla: Vanilla::Standard(Handle::default()),
                instance: None,
            })
            .id();
        let figure = app.world_mut().spawn_empty().add_children(&[mesh, other]).id();
        gore_actor(&mut app).figure = true;
        gore_actor(&mut app).entity = Some(figure);
        gore_actor(&mut app).gore = Some(0.25);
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
        gore_actor(&mut app).gore = Some(0.1);
        app.update();
        let tag = app.world().get::<bevy::mesh::MeshTag>(mesh).map(|t| t.value);
        assert_eq!(
            tag,
            Some(paragon_core::world::creature::gore::tag(0.1)),
            "every live update"
        );
    }

    /// An unmapped actor with no model (`GetEntity` null, the JZ at 0x007CFCE5) changes nothing; nor does one whose action
    /// has not updated.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actor_without_a_model_or_a_level_changes_nothing() {
        use crate::render::render_path::{PathMaterials, Vanilla};
        let mut app = gore_app(paragon_core::world::World::default());
        let mesh = app
            .world_mut()
            .spawn(PathMaterials {
                vanilla: Vanilla::Character(Handle::default()),
                instance: None,
            })
            .id();
        let figure = app.world_mut().spawn_empty().add_child(mesh).id();
        gore_actor(&mut app).figure = true;
        gore_actor(&mut app).gore = Some(0.5);
        app.update();
        assert!(app.world().get::<bevy::mesh::MeshTag>(mesh).is_none(), "no model");
        gore_actor(&mut app).entity = Some(figure);
        gore_actor(&mut app).gore = None;
        app.update();
        assert!(app.world().get::<bevy::mesh::MeshTag>(mesh).is_none(), "no level yet");
    }

    /// `ActionTogglePhysics::Update` (0x007CFC90) switches the cloth of its own actor's model alone (the one
    /// `Actor::GetEntity` 0x007CF410 gives, else the actor's +0x154), through `SetClothPhysics` (0x007CF800); nothing
    /// switches it back when the cut is let go.
    #[test]
    fn action_toggle_physics_update_0x007cfc90_switches_its_own_actors_model_and_keeps_after_the_cut() {
        let cloth = || daolib_sys::Cloth {
            material: String::new(),
            stretching_stiffness: 1.0,
            bending_stiffness: 0.1,
            damping: 0.0,
            density: 1.0,
            solver_iterations: 5,
            external_acceleration: [0.0; 3],
            flags: daolib_sys::Cloth::GRAVITY,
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
        let toggle = || CutsceneAction {
            kind_type: ActionKind::TogglePhysics as u8,
            stop: 10.0,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![
                CutsceneActor {
                    actions: vec![toggle()],
                    ..Default::default()
                },
                CutsceneActor {
                    actions: vec![toggle()],
                    ..Default::default()
                },
                CutsceneActor {
                    actions: vec![toggle()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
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
