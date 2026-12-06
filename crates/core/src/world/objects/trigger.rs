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
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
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
pub struct TriggerOutline(pub Vec<Vec2>);

/// The class `CCTrigger::Create` (0x0067A690) makes a trigger as, by the type an area's list or a save gives (the
/// .are's Type, a save's SavegameAreaTriggerType 16112), with the fields that class adds where this port keeps them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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

/// A music-volume trigger's state (`CCTriggerAudioMusicVolume`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MusicVolume {
    /// The music state its entry sets (+0x510), as `SetEnterState` (0x00799350) stores it: 0 as made (0x0079B452).
    pub enter_state: i32,
}

crate::record! { MusicVolume {
    enter_state: Int;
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
        let mut records = vec![
            ("class", Value::Int(self.class.kind())),
            ("key", Value::Record(view(&self.key))),
            ("lifecycle", Value::Record(view(&self.lifecycle))),
        ];
        match &self.class {
            TriggerClass::Trap(trap) => records.push(("trap", Value::Record(view(trap)))),
            TriggerClass::MusicVolume(music) => records.push(("music_volume", Value::Record(view(music)))),
            _ => {}
        }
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
        self.part::<TriggerOutline>(id).map(|o| o.0.as_slice())
    }

    /// The trigger of id `id` walked with `outline`; nothing for an id naming no object.
    pub fn insert_trigger_outline(&mut self, id: u32, outline: Vec<Vec2>) {
        self.insert_part(id, TriggerOutline(outline));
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
            (5, TriggerClass::MusicVolume(MusicVolume { enter_state: 0 })),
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
}
