//! A trigger's own fields (`CCTrigger` and the classes `CCTrigger::Create` 0x0067A690 makes): its key, its first entry,
//! and what its class adds, a trap trigger's trap and a music-volume trigger's enter state. Only a trigger holds one
//! (a component of its entity, [`World::trigger`](crate::world::World::trigger)).
//!
//! The key, a trap trigger's trap and the trap class itself are the exe's shape and are read from no file here: the
//! shipped game has none of them (lib-agent's count of the install, DAOLib dev/gff3_schema_utt.csv: the 773 `.utt` hold
//! only Tag, TemplateResRef, EventScript, GroupId and VarTable; the 4,230 trigger instances of the 297 areas have no
//! KeyName, AutoRemoveKey or Trap* field, and none is of type 2: 1,738 with no Type, 437 of type 3, 1,772 of type 4,
//! 283 of type 5). They hold their constructors' values, and a save's class 2 makes a trap trigger as
//! `CCTrigger::Create` would.

use crate::math::Vec2;
use crate::world::objects::placeable::{Key, TrapChecks};
use crate::world::state::object::Lifecycle;
use crate::world::state::record;
use bevy_ecs::entity::Entity;
use bevy_ecs::query::With;

/// A trigger's own fields: the class it was made as, its key and its first-entry flag.
#[derive(Clone, Debug, PartialEq, bevy_ecs::component::Component)]
pub struct Trigger {
    /// The class it was made as, with that class's own fields.
    pub class: TriggerClass,
    /// The key that opens it (`CCTrigger` +0x460, +0x47C).
    pub key: Key,
    /// Its first entry (`CCTrigger` +0x500, `spawnHandled`): 0 as made (0x0079B1F9).
    pub lifecycle: Lifecycle,
}

/// A script trigger's outline in x and y, as the host read it from its area's layout, on each trigger of the area shown
/// that the creatures cross (the area's +0x1C0 triggers, `CCTrigger::SetLocation` 0x0079B6B0; the containment
/// 0x00799130): what a creature's regions are sought among (aoe.rs `regions_at`), each frame and inside `SetActive`
/// (`RefreshTriggerMembership` 0x006B2F70). The host gives the area's as it is entered, and a trigger of another area
/// has none ([`World::set_trigger_outlines`](crate::world::World::set_trigger_outlines)).
#[derive(Clone, Debug, PartialEq, bevy_ecs::component::Component)]
pub struct TriggerOutline {
    points: Vec<Vec2>,
    bounds: [f32; 4],
}

/// A retained area's polygon while another area owns the walked outlines. It remains
/// available for logical creature crossings until the trigger is shown again or destroyed.
#[derive(bevy_ecs::component::Component)]
pub struct RetainedTriggerOutline(pub TriggerOutline);

impl TriggerOutline {
    pub fn new(points: Vec<Vec2>) -> Self {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &p in &points {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
        Self {
            points,
            bounds: [min_x, min_y, max_x, max_y],
        }
    }

    pub fn points(&self) -> &[Vec2] {
        &self.points
    }

    /// O(1) AABB reject before the exact even-odd polygon test (`contains_point`).
    pub fn contains_point(&self, point: Vec2) -> bool {
        let [min_x, min_y, max_x, max_y] = self.bounds;
        if point.x < min_x || point.x > max_x || point.y < min_y || point.y > max_y {
            return false;
        }
        crate::world::interact::contains_point(point, &self.points)
    }
}

/// The class `CCTrigger::Create` (0x0067A690) makes a trigger as, by the type an area's list or a save gives (the
/// .are's Type, a save's SavegameAreaTriggerType 16112), with the fields that class adds where this port keeps them.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum TriggerClass {
    /// `CCTrigger` (type 0, and any type past 5: the switch's default case).
    #[default]
    Plain,
    /// `CCTriggerAreaTransition` (type 1).
    Transition,
    /// `CCTriggerTrap` (type 2), with its trap.
    Trap(Trap),
    /// `CCTriggerAudioReverb` (type 3).
    Reverb,
    /// `CCTriggerAudioVolume` (type 4), a reverb region with sounds.
    Sounds,
    /// `CCTriggerAudioMusicVolume` (type 5), with its enter state.
    MusicVolume(MusicVolume),
}

/// The type `CCTrigger::Create` switches on for each class it makes.
const PLAIN: i32 = 0;
const TRANSITION: i32 = 1;
const TRAP: i32 = 2;
const REVERB: i32 = 3;
const SOUNDS: i32 = 4;
const MUSIC_VOLUME: i32 = 5;

impl TriggerClass {
    /// The class `CCTrigger::Create` (0x0067A690) makes for `kind`, each with its constructor's fields: 0 to 5 their
    /// own class, any other the plain trigger (its default case).
    pub fn made(kind: i32) -> Self {
        match kind {
            TRANSITION => Self::Transition,
            TRAP => Self::Trap(Trap::default()),
            REVERB => Self::Reverb,
            SOUNDS => Self::Sounds,
            MUSIC_VOLUME => Self::MusicVolume(MusicVolume::default()),
            _ => Self::Plain,
        }
    }

    /// The type the class is made by and saved as (SavegameAreaTriggerType 16112).
    pub fn kind(&self) -> i32 {
        match self {
            Self::Plain => PLAIN,
            Self::Transition => TRANSITION,
            Self::Trap(_) => TRAP,
            Self::Reverb => REVERB,
            Self::Sounds => SOUNDS,
            Self::MusicVolume(_) => MUSIC_VOLUME,
        }
    }
}

/// A trap trigger's trap (`CCTriggerTrap`): whether it can be found and disarmed, and how hard each is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trap {
    /// TrapDetectable (+0x510, the byte `CCTriggerTrap::ReadFields` 0x007998C0 reads): on as made (0x0079B23D).
    pub detectable: bool,
    /// TrapDisarmable (+0x514): on as made (0x0079B243).
    pub disarmable: bool,
    /// Its checks (TrapDetection +0x518, TrapDisarm +0x51C: 0 as made, 0x0079B24B and 0x0079B251).
    pub checks: TrapChecks,
}

impl Default for Trap {
    fn default() -> Self {
        Self {
            detectable: true,
            disarmable: true,
            checks: TrapChecks::default(),
        }
    }
}

crate::record! { Trap {
    detectable: Flag;
    disarmable: Flag;
    checks: Record;
} }

/// A music-volume trigger's state (`CCTriggerAudioMusicVolume`): its states and delays (+0x510 to +0x51C, 0 as made,
/// 0x0079B452) and whether the controlled creature is inside (+0x520).
pub use crate::audio::music_volume_trigger::MusicVolumeTrigger as MusicVolume;

crate::record! { foreign MusicVolume {
    enter_state: Int;
    exit_state: Int;
    enter_delay_s: Float;
    exit_delay_s: Float;
    inside: Flag;
} }

impl Default for Trigger {
    /// A plain trigger as `CCTrigger::CCTrigger` (0x0079B0B0) makes it.
    fn default() -> Self {
        Self {
            class: TriggerClass::Plain,
            key: Key::trigger(),
            lifecycle: Lifecycle::default(),
        }
    }
}

impl Trigger {
    /// A trigger made as `kind`'s class (`CCTrigger::Create` 0x0067A690), every field its constructor's.
    pub fn made(kind: i32) -> Self {
        Self {
            class: TriggerClass::made(kind),
            ..Self::default()
        }
    }

    /// The trigger's records, each by its name and as its fields' view: its class's type, its key, its first entry, and
    /// its class's own record where it has one.
    pub fn records(&self) -> Vec<(&'static str, record::Value)> {
        use record::{Value, view};
        let class_record = match &self.class {
            TriggerClass::Trap(trap) => Some(("trap", Value::Record(view(trap)))),
            TriggerClass::MusicVolume(music) => Some(("music_volume", Value::Record(view(music)))),
            _ => None,
        };
        let mut records = Vec::with_capacity(3 + usize::from(class_record.is_some()));
        records.extend([
            ("class", Value::Int(self.class.kind())),
            ("key", Value::Record(view(&self.key))),
            ("lifecycle", Value::Record(view(&self.lifecycle))),
        ]);
        records.extend(class_record);
        records
    }

    /// One field of the trigger's records stored by its path (`key.name`); false for a path no record of the trigger
    /// has, a class's record on a trigger of another class too. The class itself is made once and not set.
    pub fn set_field(&mut self, path: &str, value: record::Value) -> bool {
        use record::set;
        let (name, rest) = path.split_once('.').unwrap_or((path, ""));
        match (name, &mut self.class) {
            ("key", _) => set(&mut self.key, rest, value),
            ("lifecycle", _) => set(&mut self.lifecycle, rest, value),
            ("trap", TriggerClass::Trap(trap)) => set(trap, rest, value),
            ("music_volume", TriggerClass::MusicVolume(music)) => set(music, rest, value),
            _ => false,
        }
    }

    /// The value of a field of the trigger's records by its path, as [`Self::set_field`] names it.
    pub fn field(&self, path: &str) -> Option<record::Value> {
        use record::get;
        let (name, rest) = path.split_once('.').unwrap_or((path, ""));
        match (name, &self.class) {
            ("class", _) if rest.is_empty() => Some(record::Value::Int(self.class.kind())),
            ("key", _) => get(&self.key, rest),
            ("lifecycle", _) => get(&self.lifecycle, rest),
            ("trap", TriggerClass::Trap(trap)) => get(trap, rest),
            ("music_volume", TriggerClass::MusicVolume(music)) => get(music, rest),
            _ => None,
        }
    }
}

impl crate::world::World {
    /// A trigger's own fields (`CCTrigger`'s), the part of the object of id `id`: none for an id naming no object and
    /// for an object of another kind.
    pub fn trigger(&self, id: u32) -> Option<&Trigger> {
        self.part(id)
    }

    /// [`Self::trigger`], to change it: the part is marked changed, not the object.
    pub fn trigger_mut(&mut self, id: u32) -> Option<&mut Trigger> {
        self.part_mut(id)
    }

    /// The outline of a trigger the host walks ([`TriggerOutline`]): none for any other trigger, and for an id naming
    /// no object.
    pub fn trigger_outline(&self, id: u32) -> Option<&[Vec2]> {
        self.part::<TriggerOutline>(id).map(TriggerOutline::points)
    }

    /// The trigger of id `id` walked with `outline`; nothing for an id naming no object.
    pub fn insert_trigger_outline(&mut self, id: u32, outline: Vec<Vec2>) {
        self.insert_part(id, TriggerOutline::new(outline));
    }

    /// The triggers the host walks, each with its outline, in place of those it walked: the outlines of an area
    /// entered, the area shown, every other trigger's let go.
    pub fn set_trigger_outlines(&mut self, outlines: Vec<(u32, Vec<Vec2>)>) {
        let mut walked = self.0.query_filtered::<Entity, With<TriggerOutline>>();
        let walked: Vec<Entity> = walked.iter(&self.0).collect();
        for entity in walked {
            self.0.entity_mut(entity).remove::<TriggerOutline>();
        }
        for (id, outline) in outlines {
            self.insert_trigger_outline(id, outline);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When `CCTrigger::Create` (0x0067A690) makes a trigger of a type, the trigger shall be of that type's class with
    /// its constructor's fields, and any type past 5 a plain trigger. [`CCTrigger::Create` 0x0067A690's switch;
    /// `CCTriggerTrap::CCTriggerTrap` 0x0079B230; `CCTriggerAudioMusicVolume::CCTriggerAudioMusicVolume` 0x0079B440]
    #[test]
    fn a_trigger_is_made_as_its_types_class() {
        let trap = Trap {
            detectable: true,
            disarmable: true,
            checks: TrapChecks {
                detection: 0,
                disarm: 0,
            },
        };
        let cases = [
            (0, TriggerClass::Plain),
            (1, TriggerClass::Transition),
            (2, TriggerClass::Trap(trap)),
            (3, TriggerClass::Reverb),
            (4, TriggerClass::Sounds),
            (5, TriggerClass::MusicVolume(MusicVolume::default())),
            (6, TriggerClass::Plain),
            (-1, TriggerClass::Plain),
        ];
        for (kind, class) in cases {
            let made = Trigger::made(kind);
            assert_eq!(made.class, class, "type {kind}");
            let saved = if (0..=5).contains(&kind) { kind } else { 0 };
            assert_eq!(made.class.kind(), saved, "type {kind} saved");
        }
    }

    /// When a trigger is made, its key shall have no tag and not be removed on use, and its first entry shall be to
    /// come. [`CCTrigger::CCTrigger` 0x0079B0B0: +0x460 at 0x0079B133, +0x47C at 0x0079B150, +0x500 at 0x0079B1F9]
    #[test]
    fn a_trigger_is_made_with_no_key_and_not_spawned() {
        let made = Trigger::made(0);
        assert_eq!((made.key.name.as_str(), made.key.auto_remove), ("", 0));
        assert!(!made.lifecycle.spawned);
    }

    /// When a trigger's record field is set by its path, a class's own record shall take it only on a trigger of that
    /// class. [`CCTriggerAudioMusicVolume::SetEnterState` 0x00799350 writes +0x510 of that class alone]
    #[test]
    fn a_class_record_is_set_only_on_its_class() {
        let mut music = Trigger::made(MUSIC_VOLUME);
        let mut plain = Trigger::made(PLAIN);
        assert!(music.set_field("music_volume.enter_state", record::Value::Int(3)));
        assert!(!plain.set_field("music_volume.enter_state", record::Value::Int(3)));
        assert_eq!(music.field("music_volume.enter_state"), Some(record::Value::Int(3)));
        assert_eq!(plain.field("music_volume.enter_state"), None);
        assert!(plain.set_field("key.name", record::Value::Text("k".into())));
        assert_eq!(plain.key.name, "k");
    }

    /// A trigger's outline: a unit square.
    fn square() -> Vec<Vec2> {
        vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(0.0, 1.0),
        ]
    }

    /// Two triggers made in the module: (first, second).
    fn two_triggers(w: &mut crate::world::World) -> (u32, u32) {
        let area = w.module();
        let made = |w: &mut crate::world::World| {
            w.add(
                crate::world::state::object::ObjectType::Trigger,
                "t",
                "",
                area,
                crate::math::Vec3::ZERO,
            )
        };
        (made(w), made(w))
    }

    /// When the host gives the triggers it walks, each shall be found with its outline by its id until it is gone, and
    /// the triggers it walked before and does not give again shall have none.
    #[test]
    fn the_triggers_walked_are_those_last_given_each_with_its_outline() {
        let mut w = crate::world::World::default();
        let (first, second) = two_triggers(&mut w);
        w.set_trigger_outlines(vec![(first, square())]);
        assert_eq!(w.trigger_outline(first), Some(square().as_slice()));
        assert_eq!(w.trigger_outline(second), None, "not given");
        w.set_trigger_outlines(vec![(second, square())]);
        assert_eq!(w.trigger_outline(first), None, "walked before, not given again");
        assert_eq!(w.trigger_outline(second), Some(square().as_slice()));
        w.destroy(second);
        assert_eq!(w.trigger_outline(second), None, "gone with the trigger");
    }

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each trigger walked shall bring
    /// its outline.
    #[test]
    fn a_world_moved_in_brings_each_walked_triggers_outline() {
        let mut made = crate::world::World::default();
        let (first, second) = two_triggers(&mut made);
        made.insert_trigger_outline(first, square());
        let mut ecs = bevy_ecs::world::World::new();
        crate::world::World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(world.trigger_outline(first), Some(square().as_slice()));
        assert_eq!(world.trigger_outline(second), None);
    }

    /// When an active living creature moves into and out of triggers, `RefreshTriggerMembership` / `UpdateTriggerSet`
    /// shall update its region set and queue `EVENT_TYPE_ENTER` (8) and `EVENT_TYPE_EXIT` (9) (EXIT before ENTER, and
    /// EXIT when becoming inactive or dead), with `creator == creature`, `target == creature`, and `object 0 == trigger`.
    /// [`CCCreature::RefreshTriggerMembership` 0x006B2F70; `CCCreature::UpdateTriggerSet` 0x006AE100: 0x006AE194..0x006AE1C8;
    /// `CCTrigger::RaiseEnterOrExitEvent` 0x00799850; `CCArea::GetAreasOfEffectAffecting` 0x0073EFE0]
    #[test]
    fn trigger_enter_and_exit_0x006ae100_queues_events_and_updates_regions() {
        use crate::game::combat::aoe::{ENTER, EXIT, refresh_trigger_membership, regions_at};
        use crate::math::Vec3;
        use crate::world::state::object::ObjectType;

        let (mut w, area) = crate::test_support::world();
        let first = w.add(ObjectType::Trigger, "t1", "", area, Vec3::ZERO);
        let second = w.add(ObjectType::Trigger, "t2", "", area, Vec3::new(10.0, 0.0, 0.0));
        w.set_trigger_outlines(vec![
            (first, square()),
            (
                second,
                vec![
                    Vec2::new(10.0, 0.0),
                    Vec2::new(11.0, 0.0),
                    Vec2::new(11.0, 1.0),
                    Vec2::new(10.0, 1.0),
                ],
            ),
        ]);

        let walker = w.add(ObjectType::Creature, "w", "w", area, Vec3::new(5.0, 0.5, 0.0));
        w.set_dead_for_test(walker, false);
        refresh_trigger_membership(&mut w, walker);
        assert!(w.creature(walker).unwrap().regions.is_empty());
        assert!(w.take_due_for_test().is_empty());

        // Enter first trigger.
        w.place_mut(walker).unwrap().position = Vec3::new(0.5, 0.5, 0.0);
        refresh_trigger_membership(&mut w, walker);
        assert_eq!(w.creature(walker).unwrap().regions, [first]);
        let due: Vec<(i32, u32, u32, Vec<u32>)> = w
            .take_due_for_test()
            .into_iter()
            .map(|(queue_to, e)| (e.kind, queue_to, e.creator, e.data.objects().to_vec()))
            .collect();
        assert_eq!(due, [(ENTER, first, walker, vec![first])]);

        // Cross from first to second: EXIT(first) queued before ENTER(second).
        w.place_mut(walker).unwrap().position = Vec3::new(10.5, 0.5, 0.0);
        refresh_trigger_membership(&mut w, walker);
        assert_eq!(w.creature(walker).unwrap().regions, [second]);
        let due: Vec<(i32, u32)> = w.take_due_for_test().into_iter().map(|(t, e)| (e.kind, t)).collect();
        assert_eq!(due, [(EXIT, first), (ENTER, second)]);

        // Becoming inactive or dead yields empty `regions_at` and queues EXIT(second).
        w.activity_mut(walker).unwrap().active = false;
        assert!(regions_at(&w, walker).is_empty());
        refresh_trigger_membership(&mut w, walker);
        let due: Vec<(i32, u32)> = w.take_due_for_test().into_iter().map(|(t, e)| (e.kind, t)).collect();
        assert_eq!(due, [(EXIT, second)]);
        assert!(w.creature(walker).unwrap().regions.is_empty());

        // Reactivating while dead still stays out of regions.
        w.activity_mut(walker).unwrap().active = true;
        w.set_dead_for_test(walker, true);
        assert!(regions_at(&w, walker).is_empty());
    }

    /// When a trigger is placed in an area, its first entry shall queue `EVENT_TYPE_SPAWN` (3) once and set
    /// `spawnHandled` (`+0x500`); only non-audio-reverb/sounds triggers join the area's walkable trigger list (`+0x1C0`).
    /// [`CCTrigger::SetLocation` 0x0079B6B0: 0x0079B6E3..0x0079B716, 0x0079B71B..0x0079B79F]
    #[test]
    fn trigger_first_entry_0x0079b6b0_queues_spawn_once_and_filters_audio_regions_off_area_list() {
        use crate::math::Vec3;
        use crate::world::area::{
            InstanceReactions, MUSIC_REGION, REVERB_REGION, SOUNDS_REGION, TriggerObject, add_trigger,
            on_area_trigger_list,
        };
        use crate::world::state::object::ObjectType;

        const EVENT_SPAWN: i32 = 3;

        let (mut w, area) = crate::test_support::world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);

        assert!(on_area_trigger_list(PLAIN));
        assert!(on_area_trigger_list(TRANSITION));
        assert!(on_area_trigger_list(TRAP));
        assert!(on_area_trigger_list(MUSIC_REGION));
        assert!(!on_area_trigger_list(REVERB_REGION));
        assert!(!on_area_trigger_list(SOUNDS_REGION));

        let reactions = InstanceReactions::default();
        let t = add_trigger(
            &mut w,
            area,
            TriggerObject {
                restored: false,
                class: TRAP,
                tag: "tr",
                template: "",
                at: Vec3::ZERO,
                active: true,
                template_locals: None,
                region_script: "",
                reactions: &reactions,
                music: None,
            },
            |_| {},
        );
        assert!(w.trigger(t).unwrap().lifecycle.spawned);
        let due: Vec<(u32, i32)> = w.take_due_for_test().into_iter().map(|(id, e)| (id, e.kind)).collect();
        assert_eq!(due, [(t, EVENT_SPAWN)]);

        // Entering another area sends no second SPAWN.
        w.add_to_area(t);
        w.put_in_area(t, other);
        w.add_to_area(t);
        assert!(w.take_due_for_test().is_empty());
    }

    /// When a trap trigger (`CCTriggerTrap`, type 2) is made, it shall hold `detectable = true`, `disarmable = true`,
    /// `detection = 0`, `disarm = 0`, expose its `"trap.*"` records, and non-trap triggers shall reject `"trap.*"` fields.
    /// [`CCTriggerTrap::CCTriggerTrap` 0x0079B230: 0x0079B23D, 0x0079B243, 0x0079B24B, 0x0079B251;
    /// `CCTriggerTrap::ReadFields` 0x007998C0]
    #[test]
    fn trigger_trap_0x0079b230_exposes_trap_fields_and_rejects_non_trap_classes() {
        let mut trap = Trigger::made(TRAP);
        assert_eq!(trap.field("class"), Some(record::Value::Int(TRAP)));
        assert_eq!(trap.field("trap.detectable"), Some(record::Value::Flag(true)));
        assert_eq!(trap.field("trap.disarmable"), Some(record::Value::Flag(true)));
        assert_eq!(trap.field("trap.checks.detection"), Some(record::Value::Int(0)));
        assert_eq!(trap.field("trap.checks.disarm"), Some(record::Value::Int(0)));

        assert!(trap.set_field("trap.detectable", record::Value::Flag(false)));
        assert!(trap.set_field("trap.disarmable", record::Value::Flag(false)));
        assert!(trap.set_field("trap.checks.detection", record::Value::Int(25)));
        assert!(trap.set_field("trap.checks.disarm", record::Value::Int(30)));
        assert_eq!(trap.field("trap.detectable"), Some(record::Value::Flag(false)));
        assert_eq!(trap.field("trap.disarmable"), Some(record::Value::Flag(false)));
        assert_eq!(trap.field("trap.checks.detection"), Some(record::Value::Int(25)));
        assert_eq!(trap.field("trap.checks.disarm"), Some(record::Value::Int(30)));
        assert!(trap.records().iter().any(|(name, _)| *name == "trap"));

        for other_kind in [PLAIN, TRANSITION, REVERB, SOUNDS, MUSIC_VOLUME] {
            let mut other = Trigger::made(other_kind);
            assert!(!other.set_field("trap.checks.detection", record::Value::Int(10)));
            assert_eq!(other.field("trap.detectable"), None);
            assert!(!other.records().iter().any(|(name, _)| *name == "trap"));
        }
    }

    /// When a trigger's polygon containment is tested, `ContainsPoint` shall count edges strictly above the point along
    /// `+y` (odd = inside), skip vertical edges, distinguish concave notches, ignore Z height, and return `false` for
    /// empty outlines while applying the vertex tie-breaker (`p.x == next.x`) across every edge.
    /// [`CCTrigger::ContainsPoint` 0x00799130: 0x0079918E, 0x007991D3, 0x007992EA..0x0079930A;
    /// `CCArea::GetAreasOfEffectAffecting` 0x0073EFE0: slot 0x180 at 0x0073F07B]
    #[test]
    fn trigger_geometry_0x00799130_contains_point_matches_even_odd_ray_and_ignores_z() {
        use crate::game::combat::aoe::regions_at;
        use crate::math::Vec3;
        use crate::world::interact::contains_point;
        use crate::world::state::object::ObjectType;

        // Concave L-shape: [0,2]x[0,2] minus [1,2]x[1,2].
        let l_shape = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 2.0),
            Vec2::new(0.0, 2.0),
        ];
        // Slanted polygon to also cover non-axis-aligned and vertical edges.
        let diamond = vec![
            Vec2::new(10.0, 0.0),
            Vec2::new(12.0, 1.0),
            Vec2::new(10.0, 2.0),
            Vec2::new(8.0, 1.0),
        ];

        let cases = [
            ("inside lower arm of L", Vec2::new(0.5, 0.5), &l_shape, true),
            ("inside upper arm of L", Vec2::new(0.5, 1.5), &l_shape, true),
            ("inside right wing of L", Vec2::new(1.5, 0.5), &l_shape, true),
            ("inside concave notch (outside)", Vec2::new(1.5, 1.5), &l_shape, false),
            ("above L", Vec2::new(0.5, 2.5), &l_shape, false),
            ("below L", Vec2::new(0.5, -0.5), &l_shape, false),
            ("inside diamond center", Vec2::new(10.0, 1.0), &diamond, true),
            ("outside diamond corner", Vec2::new(11.8, 1.8), &diamond, false),
        ];
        for (name, p, poly, expected) in cases {
            assert_eq!(contains_point(p, poly), expected, "{name}");
        }

        // An empty outline never contains a point; a 2-vertex segment at p.x == next.x triggers the 0x007992EA tie-breaker.
        assert!(!contains_point(Vec2::ZERO, &[]));
        assert!(contains_point(Vec2::ZERO, &[Vec2::ZERO, Vec2::new(1.0, 0.0)]));
        assert!(!contains_point(Vec2::new(0.5, 0.5), &[Vec2::ZERO, Vec2::new(1.0, 0.0)]));

        // `regions_at` calls ContainsPoint in 2D (x, y), ignoring Z height.
        let (mut w, area) = crate::test_support::world();
        let trig = w.add(ObjectType::Trigger, "l", "", area, Vec3::ZERO);
        w.set_trigger_outlines(vec![(trig, l_shape)]);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.5, 0.5, 50.0));
        w.set_dead_for_test(c, false);
        assert_eq!(regions_at(&w, c), [trig]);
        w.place_mut(c).unwrap().position = Vec3::new(1.5, 1.5, 0.0);
        assert!(regions_at(&w, c).is_empty());

        // TriggerOutline::contains_point matches polygon containment with AABB rejection.
        let outline = TriggerOutline::new(diamond);
        assert!(outline.contains_point(Vec2::new(10.0, 1.0)));
        assert!(!outline.contains_point(Vec2::new(11.8, 1.8)));
        assert!(!outline.contains_point(Vec2::new(100.0, 100.0)));
        assert!(!TriggerOutline::new(Vec::new()).contains_point(Vec2::ZERO));
    }
}
