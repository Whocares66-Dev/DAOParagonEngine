//! Live area resources and arrival preparation.
use bevy::ecs::{entity_disabling::Disabled, query::Allow};
use bevy::prelude::*;
use paragon_core::gui::Interface;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;

pub use paragon_data::save::area::*;

/// The areas of the list in memory (`CSAreaList`, module +0x2CC), by area object: each as its load read it (its file,
/// with what the save tree kept laid over) and the outlines of its script triggers by their objects (the rooms seen in
/// it are the area's own, core's `World::rooms_ever_seen`). Every area of the list is built at the list's load
/// (`CSAreaList::LoadAreas` 0x006FABB0) and kept until the list is dropped (`CSAreaList::~CSAreaList` 0x006FBEE0), so
/// an area entered again within the list is shown from its objects as they are, not built again.
#[derive(Resource, Default)]
pub struct KeptAreas(pub std::collections::HashMap<u32, KeptArea>);

impl KeptAreas {
    pub(super) fn find<'a>(
        &self,
        table: &Objects,
        tag: &str,
        object: impl Fn(Entity) -> Option<&'a Object>,
    ) -> Option<(u32, &KeptArea)> {
        // Select the lowest matching ID before consulting the kept list, even for duplicate tags.
        let (id, _) = table.iter().find(|&(_, entity)| {
            object(entity).is_some_and(|o| o.kind == ObjectType::Area && o.tag.eq_ignore_ascii_case(tag))
        })?;
        self.0.get(&id).map(|area| (id, area))
    }
}

/// Resolve an arrival from the areas in memory, the already-overlaid background area, the saved area,
/// or its templates, in that order.
pub(super) fn prepare_arrival(
    In(mut area): In<Area>,
    interface: Res<Interface>,
    table: Res<Objects>,
    objects: Query<&Object, Allow<Disabled>>,
    kept: Res<KeptAreas>,
    saves: Res<crate::save::savegame::SaveTree>,
) -> Area {
    if let Some((_, kept)) = kept.find(&table, &area.tag, |e| objects.get(e).ok()) {
        info!("area {} entered as the list in memory keeps it", kept.area.tag);
        return kept.area.clone();
    }
    // Background area prep already applied the save overlay or graphics-detail creature filter
    // (`apply_saved_or_select` always sets `min_importance`), avoiding a second main-thread overlay pass.
    if area.min_importance.is_some() {
        if area.saved_id.is_some() {
            info!("area {} built from the save tree", area.tag);
        }
        return area;
    }
    if area.apply_saved_or_select(
        saves.area_ref(&area.tag),
        saves.raw_file().cloned(),
        interface.graphics_detail_level,
    ) {
        info!("area {} built from the save tree", area.tag);
    }
    area
}

/// One area of the list in memory ([`KeptAreas`]).
pub struct KeptArea {
    pub area: Area,
    /// Its script triggers' outlines, by their objects: the regions a creature is sought in (`World::trigger_outline`)
    /// while it is shown.
    pub outlines: Vec<(u32, Vec<paragon_core::math::Vec2>)>,
    /// The objects its load made of its own sound list (`area.sounds`), in the list's order: what the scripts' sound
    /// commands change and a save writes Active and the id from (`CCArea::ReadSoundList` 0x0067DA40).
    pub sounds: Vec<u32>,
}

#[test]
fn first_area_wins_before_kept_lookup_and_visibility_depends_on_the_caller() {
    use crate::save::savegame::SaveTree;
    let mut rules = paragon_core::world::World::default();
    let low = rules.add(ObjectType::Area, "first", "", rules.module(), default());
    let high = rules.add(ObjectType::Area, "FIRST", "", rules.module(), default());
    let world = rules.ecs_mut();
    let table = world.resource::<Objects>();
    let first = table.entity(low).unwrap();
    let mut kept = KeptAreas::default();
    kept.0.insert(
        high,
        KeptArea {
            area: Area {
                tag: "kept".into(),
                ..default()
            },
            outlines: vec![],
            sounds: vec![],
        },
    );
    world.insert_resource(kept);
    world.init_resource::<SaveTree>();
    let arrival = |world: &mut World| {
        world
            .run_system_cached_with(
                prepare_arrival,
                Area {
                    tag: "First".into(),
                    ..default()
                },
            )
            .unwrap()
            .tag
    };
    assert_eq!(arrival(world), "First");
    world.entity_mut(first).insert(Disabled);
    assert_eq!(arrival(world), "First");
    let visible = world.query::<&Object>();
    let table = world.resource::<Objects>();
    let kept = world.resource::<KeptAreas>();
    assert!(kept.find(table, "first", |e| world.get(e)).is_none());
    assert_eq!(
        kept.find(table, "first", |e| visible.get_manual(world, e).ok())
            .unwrap()
            .0,
        high
    );
}
