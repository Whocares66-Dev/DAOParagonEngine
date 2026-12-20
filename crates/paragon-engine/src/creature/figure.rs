//! A creature's figure as one entity (issue #283).
//!
//! A creature that changes shape (a shapeshift, the Fade's forms, an item changing its looks: `level::redraw_hero`,
//! `level::redraw_changed`) has its figure drawn again: the meshes, the skeleton, what hangs on its bones. Whatever
//! names a part of the figure (a bone, a weapon's holder, a mesh) would dangle once that is gone, and three crashes
//! came of it (97950c7, b51639c, 6855be8), each patched on the one component that crashed.
//!
//! The rule: **state that holds entities of the figure is a component of the figure's entity**, the node
//! `spawn_creature` hangs the models from (the [`Body`](crate::creature::tilt::Body) node), related to its creature by
//! [`FigureOf`]. Despawning that entity is the whole of taking the figure away; there is no list of components to
//! remember. What a creature does (its commands, its walk, its pose) stays on the creature and names animations by row,
//! never entities.
//!
//! The components of a figure: `level::Weapons` (the holders), `model_lod::ModelLods` (the meshes), `lookat::LookAt`
//! and `face::FaceRig` (the bones they move), `body_shapes::BodyShapes` (the nodes of its physics shapes),
//! `pose_gate::PoseGate` (the bones it holds). A new one that holds an entity goes on the figure the same way;
//! `tests::nothing_holds_an_entity_of_a_figure_taken_away` scans for the ones that do not.

use bevy::ecs::error::{BevyError, ErrorContext};
use bevy::ecs::query::QueryData;
use bevy::ecs::system::SystemParam;
use bevy::ecs::world::error::EntityMutableFetchError;
use bevy::prelude::*;

/// On a figure's entity: the creature it is the figure of. A figure is despawned with its creature.
#[derive(Component)]
#[relationship(relationship_target = HasFigure)]
pub struct FigureOf(pub Entity);

/// On a creature: its figure's entity (one at a time: a new figure takes the place of the old, which loses its
/// [`FigureOf`]). The entity goes from here when the figure is despawned.
#[derive(Component)]
#[relationship_target(relationship = FigureOf, linked_spawn)]
pub struct HasFigure(Entity);

impl HasFigure {
    pub fn entity(&self) -> Entity {
        self.0
    }
}

/// What a figure's entity has that a creature's systems read, found from the creature's entity: a figure's `D` by the
/// creature that has it.
#[derive(SystemParam)]
pub struct Figured<'w, 's, D: QueryData + 'static> {
    creatures: Query<'w, 's, &'static HasFigure>,
    figures: Query<'w, 's, D>,
}

impl<D: QueryData + 'static> Figured<'_, '_, D> {
    /// The creature's figure's `D`, none for a creature with no figure or whose figure has none.
    pub fn of(&self, creature: Entity) -> Option<<D::ReadOnly as QueryData>::Item<'_, '_>> {
        let figure = self.creatures.get(creature).ok()?.entity();
        self.figures.get(figure).ok()
    }
}

/// A creature's figure taken away: the figure (and any non-VFX children, such as a stand-in mesh) goes, and the
/// animation that played on it goes with it. Owner-attached visual effects (`PartOf`) stay attached to the creature
/// across redraws (such as cutscene helmet hiding or equipment changes).
pub fn take_away(world: &mut World, creature: Entity) {
    let to_despawn: Vec<Entity> = world.get::<Children>(creature).map_or_default(|children| {
        children
            .iter()
            .filter(|&child| world.get::<crate::render::vfx::playing::PartOf>(child).is_none())
            .collect()
    });
    for child in to_despawn {
        if let Ok(entity) = world.get_entity_mut(child) {
            entity.despawn();
        }
    }
    if let Ok(mut entity) = world.get_entity_mut(creature) {
        entity.remove::<Animation>();
        if let Some(mut overlay) = entity.get_mut::<crate::scripting::body_overlay::BodyOverlay>() {
            overlay.reset();
        }
    }
}

/// The app's error handler: a command queued for an entity that is gone by the time it applies is logged, and anything
/// else is as Bevy's default has it (a panic unless the error says otherwise). A system that queued a command on a
/// creature (or on a part of its figure) earlier in the frame than the creature's shape change despawned it has nothing
/// to keep alive: the command is dropped, not the game (b51639c, 6855be8). This is the one rule for those; the systems
/// do not each carry a `try_` form.
pub fn entity_gone_is_not_fatal(err: BevyError, ctx: ErrorContext) {
    if matches!(
        err.downcast_ref::<EntityMutableFetchError>(),
        Some(EntityMutableFetchError::NotSpawned(_))
    ) {
        bevy::ecs::error::warn(err, ctx);
    } else {
        bevy::ecs::error::match_severity(err, ctx);
    }
}

/// On an actor of a cutscene whose clips were added to its animation graph (cutscene.rs's `prepare`): they are nodes of
/// that graph, so the mark goes with it ([`Animation`]) and the actor is prepared again on the next.
#[derive(Component)]
pub struct CutPrepared;

/// What plays a figure's animation, on the creature (Bevy finds the player above the bones): it names the nodes of the
/// figure's graph, so goes with the figure though it holds no entity.
pub type Animation = (
    AnimationPlayer,
    AnimationGraphHandle,
    crate::world::level::creature_spawn::ClipRest,
    crate::creature::clipset::ClipSet,
    CutPrepared,
);

/// What a component of a figure holds, for the scan of the tests.
#[cfg(test)]
pub trait Holds {
    fn held(&self) -> Vec<Entity>;
}

/// A creature drawn, as the tests of the systems that read a figure have it.
#[cfg(test)]
pub mod fixture {
    use super::*;
    use crate::world::level::{creature_spawn::Weapons, creature_spawn::Wielded};

    /// A figure's parts.
    pub struct Drawn {
        pub figure: Entity,
        pub bones: Vec<Entity>,
        pub holders: Vec<Entity>,
    }

    /// A creature's figure made: its root, two bones (a head and a hand) and a mesh, and its components, a weapon's
    /// holder under the hand node where `armed`.
    pub fn draw(world: &mut World, creature: Entity, armed: bool) -> Drawn {
        let figure = world
            .spawn((
                Name::new("body"),
                FigureOf(creature),
                ChildOf(creature),
                Transform::IDENTITY,
            ))
            .id();
        let bone = |world: &mut World, name: &'static str| {
            world
                .spawn((Name::new(name), Transform::IDENTITY, ChildOf(figure)))
                .id()
        };
        let (head, hand) = (bone(world, "head"), bone(world, "prop01"));
        let mesh = world
            .spawn((Name::new("mesh"), Visibility::Inherited, ChildOf(figure)))
            .id();
        world.entity_mut(figure).insert((
            crate::creature::model_lod::ModelLods::new(vec![(mesh, 1)]),
            crate::creature::lookat::LookAt::for_test(&[head]),
        ));
        let mut holders = Vec::new();
        if armed {
            let holder = world.spawn((Name::new("sword held"), ChildOf(hand))).id();
            holders.push(holder);
            world.entity_mut(figure).insert(Weapons(vec![Wielded {
                holder,
                slot: 3,
                sheathed: (hand, Transform::IDENTITY),
                drawn: Some((head, Transform::from_xyz(0.0, 0.1, 0.0))),
            }]));
        }
        Drawn {
            figure,
            bones: vec![head, hand],
            holders,
        }
    }

    /// The creature changes shape as `redraw_hero` has it: the figure taken away and another drawn.
    pub fn change_shape(world: &mut World, creature: Entity, armed: bool) -> Drawn {
        take_away(world, creature);
        draw(world, creature, armed)
    }

    fn scan<T: Component + Holds>(world: &mut World, found: &mut Vec<String>) {
        let mut query = world.query::<(Entity, &T)>();
        let held: Vec<(Entity, Vec<Entity>)> = query.iter(world).map(|(e, c)| (e, c.held())).collect();
        for (on, entities) in held {
            for e in entities {
                if world.get_entity(e).is_err() {
                    found.push(format!(
                        "{} on {on} holds {e}, which is gone",
                        core::any::type_name::<T>()
                    ));
                }
            }
        }
    }

    /// Every component that holds an entity, of the kinds that can hold one of a figure, whose entity is gone.
    pub fn dangling(world: &mut World) -> Vec<String> {
        let mut found = Vec::new();
        scan::<Weapons>(world, &mut found);
        scan::<crate::world::level::creature_spawn::WeaponBones>(world, &mut found);
        scan::<crate::creature::model_lod::ModelLods>(world, &mut found);
        scan::<crate::creature::lookat::LookAt>(world, &mut found);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{change_shape, dangling, draw};
    use super::*;
    use crate::world::level::creature_spawn::Weapons;

    #[derive(Component)]
    struct Marks(Entity);

    /// A figure under a creature, with a component of its own naming its bone.
    fn creature_with_figure(world: &mut World) -> (Entity, Entity, Entity) {
        let creature = world.spawn_empty().id();
        let figure = world.spawn((FigureOf(creature), ChildOf(creature))).id();
        let bone = world.spawn(ChildOf(figure)).id();
        world.entity_mut(figure).insert(Marks(bone));
        (creature, figure, bone)
    }

    #[test]
    fn a_figure_is_found_from_its_creature_and_goes_from_it_when_despawned() {
        let mut world = World::new();
        let (creature, figure, bone) = creature_with_figure(&mut world);
        assert_eq!(world.get::<HasFigure>(creature).map(HasFigure::entity), Some(figure));
        assert_eq!(world.get::<Marks>(figure).map(|marks| marks.0), Some(bone));
        take_away(&mut world, creature);
        assert!(world.get_entity(figure).is_err());
        assert!(world.get_entity(bone).is_err());
        assert!(
            world.get::<HasFigure>(creature).is_none(),
            "the creature points at nothing"
        );
    }

    #[test]
    fn a_new_figure_takes_the_place_of_the_old() {
        let mut world = World::new();
        let (creature, ..) = creature_with_figure(&mut world);
        let second = world.spawn((FigureOf(creature), ChildOf(creature))).id();
        assert_eq!(world.get::<HasFigure>(creature).map(HasFigure::entity), Some(second));
    }

    /// The scan the other tests end on: a figure's components hold entities of that figure only, so none holds one that
    /// is gone after the shape changes, whether the new shape wields something (a sword) or not (the Fade's mouse), and
    /// the scan finds the old layout's fault (the list on the creature, not on the figure) when it is put back.
    #[test]
    fn nothing_holds_an_entity_of_a_figure_taken_away() {
        let mut world = World::new();
        let creature = world.spawn(Transform::IDENTITY).id();
        let before = draw(&mut world, creature, true);
        assert!(dangling(&mut world).is_empty());
        for armed in [false, true, false] {
            let now = change_shape(&mut world, creature, armed);
            assert!(world.get_entity(before.figure).is_err());
            assert_eq!(dangling(&mut world), Vec::<String>::new());
            assert_eq!(world.get::<Weapons>(now.figure).is_some(), armed);
        }
        // The fault of 6855be8 as it was: the list on the creature, past the figure.
        let held = draw(&mut world, creature, true);
        let list = world.get::<Weapons>(held.figure).unwrap().clone();
        world.entity_mut(creature).insert(list);
        change_shape(&mut world, creature, false);
        let found = dangling(&mut world);
        assert!(
            !found.is_empty() && found.iter().all(|f| f.contains("Weapons")),
            "the scan sees a list left on the creature: {found:?}"
        );
    }

    /// What a figure takes with it: the nodes of an effect on its bones, the effect's root a child of the creature, and
    /// the cutscene's mark on its animation.
    #[test]
    fn what_hangs_on_a_figure_goes_with_it() {
        let mut world = World::new();
        let creature = world.spawn(Transform::IDENTITY).id();
        let drawn = draw(&mut world, creature, true);
        let root = world.spawn(ChildOf(creature)).id();
        let on_bone = world.spawn(ChildOf(drawn.bones[0])).id();
        world.entity_mut(creature).insert(CutPrepared);
        change_shape(&mut world, creature, false);
        assert!(world.get_entity(root).is_err());
        assert!(world.get_entity(on_bone).is_err());
        assert!(world.get::<CutPrepared>(creature).is_none());
        assert!(world.get_entity(drawn.holders[0]).is_err());
    }

    /// A command queued on an entity before its despawn is applied is dropped under the app's handler (b51639c,
    /// 6855be8).
    #[test]
    fn a_command_for_a_figure_that_is_gone_is_dropped() {
        use bevy::ecs::error::FallbackErrorHandler;
        use bevy::ecs::world::CommandQueue;
        let mut world = World::new();
        world.insert_resource(FallbackErrorHandler(entity_gone_is_not_fatal));
        let creature = world.spawn(Transform::IDENTITY).id();
        let drawn = draw(&mut world, creature, true);
        let mut queue = CommandQueue::default();
        {
            let mut commands = Commands::new(&mut queue, &world);
            commands
                .entity(drawn.holders[0])
                .insert((ChildOf(drawn.bones[0]), Transform::IDENTITY));
            commands.entity(drawn.figure).insert(Visibility::Hidden);
        }
        let replacement = change_shape(&mut world, creature, false);
        queue.apply(&mut world);
        assert!(world.get_entity(drawn.figure).is_err());
        assert!(world.get_entity(drawn.holders[0]).is_err());
        assert!(world.get_entity(replacement.figure).is_ok());
        assert_ne!(world.get::<Visibility>(replacement.figure), Some(&Visibility::Hidden));
    }

    /// Where a component that holds entities lives, and so what takes its references away.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Home {
        /// A component of a figure's entity: despawned with it, the rule of this module.
        Figure,
        /// A component of a node of a figure: despawned with the figure, and naming nodes of it.
        Part,
        /// A relationship: the end that holds the other is removed by Bevy when the other goes.
        Relationship,
        /// An entity of its own that ends when the thing it follows is gone (its owner checks, with the end that drops
        /// it).
        Own,
    }

    /// Every component of the program that holds an entity, directly or in a struct it holds, and where it lives. A new
    /// one that is not here fails the test below: it is to be put on the figure if it names a part of one.
    const HOLDERS: &[(&str, Home)] = &[
        ("Weapons", Home::Figure),
        ("WeaponBones", Home::Figure),
        ("ModelLods", Home::Figure),
        ("LookAt", Home::Figure),
        ("FaceRig", Home::Figure),
        ("BodyShapes", Home::Figure),
        ("PoseGate", Home::Figure),
        ("FaceHead", Home::Part),
        ("LiveMaterial", Home::Part),
        ("WeaponTrail", Home::Part),
        ("PhysicsPart", Home::Part),
        // An Object of a figure (render/lights.rs): on its body node or a held weapon's holder, its root a bone under
        // it.
        ("FigureObject", Home::Part),
        ("Ring", Home::Relationship),
        ("RingOf", Home::Relationship),
        ("EffectParts", Home::Relationship),
        ("PartOf", Home::Relationship),
        // A drawing's object and an object's drawings (scripting/objects.rs).
        ("Draws", Home::Relationship),
        ("Drawings", Home::Relationship),
        // A room mesh's room node and a room node's meshes (world/rooms.rs).
        ("RoomMember", Home::Relationship),
        ("RoomMembers", Home::Relationship),
        ("VisualEffect", Home::Own),
        ("TrailRibbon", Home::Own),
        // A party picker clone's held crust effect (picker_stage.rs): placed on the clone's hooks and taken away by
        // the crust system or with the clone.
        ("PickerPose", Home::Own),
        // A paperdoll's cloned figure (ui/paperdoll/view.rs): holds the source figure entity so it rebuilds whenever
        // the source creature's figure is replaced (e.g. companion equipment change).
        ("ClonedFrom", Home::Own),
        // A cutscene actor's pending VFX/light spawn (render/vfx/start/scene.rs): consumed by `start_effects` once
        // its optional crust target figure is drawn, and despawned with the cutscene actor on release.
        ("CutsceneEffect", Home::Own),
        // An owner entity's winning remote-material effect state (render/vfx/remote.rs): cleared when the winning
        // VisualEffect disappears or another eligible effect takes over.
        ("RemoteOn", Home::Own),
    ];

    /// The words of a struct's fields, comments left out.
    fn words(body: &str) -> Vec<String> {
        let code: String = body
            .lines()
            .map(|l| l.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");
        code.split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// Every `.rs` file under `dir`, its folders included.
    fn sources(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files.extend(sources(&path));
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
        files
    }

    /// (name, component?, the words of its fields) of every struct in the program's sources but this file's.
    fn structs() -> Vec<(String, bool, Vec<String>)> {
        let mut found = Vec::new();
        for path in sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")) {
            if path.file_name().is_some_and(|n| n == "figure.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let lines: Vec<&str> = text.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                let t = line.trim_start();
                let Some(rest) = t
                    .strip_prefix("pub struct ")
                    .or_else(|| t.strip_prefix("pub(crate) struct "))
                    .or_else(|| t.strip_prefix("pub(super) struct "))
                    .or_else(|| t.strip_prefix("struct "))
                else {
                    continue;
                };
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                // Its attributes: the lines above that are attributes or documentation.
                let mut component = false;
                for above in lines[..i].iter().rev() {
                    let a = above.trim_start();
                    if a.starts_with("#[") {
                        component |= a.contains("derive") && a.contains("Component");
                    } else if !a.starts_with("///") {
                        break;
                    }
                }
                // Its body: from the first bracket to the one that closes it.
                let tail: String = lines[i..].join("\n");
                let after = &tail[tail.find(&name).unwrap() + name.len()..];
                let Some(open) = after.find(['{', '(', ';']) else {
                    continue;
                };
                let (open_c, close_c) = match after.as_bytes()[open] {
                    b'{' => ('{', '}'),
                    b'(' => ('(', ')'),
                    _ => continue,
                };
                let mut depth = 0;
                let mut end = after.len();
                for (at, c) in after[open..].char_indices() {
                    if c == open_c {
                        depth += 1;
                    } else if c == close_c {
                        depth -= 1;
                        if depth == 0 {
                            end = open + at;
                            break;
                        }
                    }
                }
                found.push((name, component, words(&after[open..end])));
            }
        }
        found
    }

    /// The scan of the sources: a component that holds an entity is on the list above, which says where it lives. The
    /// list is the program's whole account of what a shape change must not leave dangling.
    #[test]
    fn every_component_that_holds_an_entity_is_accounted_for() {
        let all = structs();
        let mut holders: Vec<String> = all
            .iter()
            .filter(|(_, _, w)| w.iter().any(|w| w == "Entity"))
            .map(|(n, ..)| n.clone())
            .collect();
        let direct = holders.clone();
        holders.extend(
            all.iter()
                .filter(|(_, component, w)| *component && w.iter().any(|w| direct.contains(w)))
                .map(|(n, ..)| n.clone()),
        );
        let mut components: Vec<&str> = all
            .iter()
            .filter(|(n, component, _)| *component && holders.contains(n))
            .map(|(n, ..)| n.as_str())
            .collect();
        components.sort_unstable();
        components.dedup();
        let known: Vec<&str> = HOLDERS.iter().map(|(n, _)| *n).collect();
        let unknown: Vec<&&str> = components.iter().filter(|c| !known.contains(c)).collect();
        assert!(
            unknown.is_empty(),
            "components that hold an entity, not accounted for in figure.rs (a part of a figure's goes on its entity): {unknown:?}"
        );
        let stale: Vec<&&str> = known.iter().filter(|k| !components.contains(k)).collect();
        assert!(
            stale.is_empty(),
            "figure.rs lists components that hold no entity: {stale:?}"
        );
    }

    /// Taking a creature's figure away for a redraw (e.g. hiding a helmet for dialog or changing equipment) despawns
    /// the figure while preserving owner-attached visual effects (`PartOf`, such as Spell Wisp).
    #[test]
    fn take_away_despawns_figure_but_preserves_attached_vfx() {
        let mut world = World::new();
        let creature = world.spawn_empty().id();
        let drawn = fixture::draw(&mut world, creature, false);
        let vfx_owner = world.spawn_empty().id();
        let vfx_root = world
            .spawn((
                Name::new("vfx fxa_spi_spl_wsp_c"),
                crate::render::vfx::playing::PartOf(vfx_owner),
                ChildOf(creature),
            ))
            .id();

        take_away(&mut world, creature);

        assert!(world.get_entity(drawn.figure).is_err(), "figure must be despawned");
        assert!(
            world.get_entity(vfx_root).is_ok(),
            "owner-attached VFX child must survive figure redraw"
        );
    }
}
