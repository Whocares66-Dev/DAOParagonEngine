//! `CCObject`'s standing records: who an object sides with, whether it can be hurt or removed, whether the player can
//! act on it and whether the area map marks it, the [`Standing`] component of its entity, found by the object's id
//! ([`World::standing`], [`World::standing_mut`]).

use crate::world::World;
use crate::world::state::object::ObjectType;
use crate::world::state::record;

// `CCObject`'s records, each a concern of the fields `CCObject::CCObject` (0x00699670) makes: EBX is 0 from 0x006996B4
// and EAX -1 from 0x00699AFA, so a field stored from EBX is made 0 or off and one from EAX -1.

/// Who an object sides with (`CCObject`): its group and team, a reaction set over its group's, and the last object
/// hostile to it, read together by the hostility rules (`AIMaster::IsCreatureHostileToGroup` 0x0064B9E0,
/// `IsObjectHostile` 0x0064B900) and the team lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allegiance {
    /// Its group (+0x3C0): -1 as made (0x00699B3A); SetGroupId and the instance's GroupId write it.
    pub group: i32,
    /// Its team (+0x3C4): the -1 at 0x00B0D948 as made (0x00699B45), [`crate::world::area_objects::NO_TEAM`]; SetTeamId
    /// and the template's and instance's TeamId write it.
    pub team: i32,
    /// Its original team (+0x3C8), which a pooled creature's reset copies back into its team (0x006AB9FB): the -1 at
    /// 0x00B0D948 as made (0x00699B53), and the TeamId a template's or an instance's read gives, which
    /// `CCObject::ReadFields` (0x0069AAD0) writes into both teams (0x0069B154, 0x0069B15A). SetTeamId and the save's
    /// load write the current team alone.
    pub original_team: i32,
    /// The reaction override's set word (+0x3B8): 0 as made (0x00699B2E); SetReactionOverride writes 1, ResetReaction 0,
    /// and an instance's GroupOverridden its byte (`CCObject::ReadFields` 0x0069AAD0). Read `== 1` by `IsCreatureHostile`
    /// (0x0064B900) and `!= 0` by `IsCreatureHostileToGroup` (0x0064B9E0).
    pub reaction_set: i32,
    /// The reaction override's value word (+0x3BC), hostile only for 1: 0 as made (0x00699B34); SetReactionOverride writes
    /// its int, ResetReaction 0, and an instance's GroupForceHsti its byte. Kept whatever the set word, and
    /// `IsCreatureHostile` reads it of both creatures whenever either's set word is 1.
    pub reaction_value: i32,
    /// The last object hostile to it (+0x3B4): OBJECT_INVALID as made (0x00699B16), none.
    pub last_hostile_actor: Option<u32>,
}

impl Allegiance {
    /// `ScriptCommand::SETREACTIONOVERRIDE` (0x0065BB70) on the object: the set word 1 (0x0065BBB8) and the value the
    /// script's int (0x0065BBC6).
    pub fn set_reaction_override(&mut self, value: i32) {
        self.reaction_set = 1;
        self.reaction_value = value;
    }

    /// `ScriptCommand::RESETREACTION` (0x0065BBE0) on the object: both words 0.
    pub fn reset_reaction(&mut self) {
        self.reaction_set = 0;
        self.reaction_value = 0;
    }

    /// The override as `IsCreatureHostileToGroup` (0x0064B9E0) reads it: the value where the set word is not 0.
    pub fn reaction_override(&self) -> Option<i32> {
        (self.reaction_set != 0).then_some(self.reaction_value)
    }
}

impl Default for Allegiance {
    fn default() -> Self {
        Self {
            group: -1,
            team: crate::world::area_objects::NO_TEAM,
            original_team: crate::world::area_objects::NO_TEAM,
            reaction_set: 0,
            reaction_value: 0,
            last_hostile_actor: None,
        }
    }
}

crate::record! { Allegiance {
    // CCObject::ReadFields 0x0069AAD0 "GroupId"; not in PLC1 (a creature's GroupId is its class's).
    group: Int, template "GroupId" U32;
    // ReadFields reads TeamId into both teams (0x0069B154, 0x0069B15A); the save's TeamID into the current team alone
    // (LoadFromStruct 0x00698ED0, written by SaveToStruct 0x0074D600 always).
    team: Int, template "TeamId" I32, save TEAM_ID I32;
    original_team: Int, template "TeamId" I32;
    // GroupOverridden and GroupForceHsti, the instance's reader's code (`read_instance_reactions`).
    reaction_set: Int;
    reaction_value: Int;
    last_hostile_actor: Object, template "LastHostileActor" U32;
} }

/// Whether an object can be hurt (`CCObject`): its plot byte and its immortal word, read together by the damage and
/// death rules.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Protection {
    /// Plot (+0x2C4): off as made (0x00699B1C).
    pub plot: bool,
    /// Immortal (+0x2C0, an int stored as given: `ForScript_Engine_SetImmortal` 0x00699FE0): 0 as made (0x00699B59).
    pub immortal: i32,
}

crate::record! { Protection {
    // ReadFields 0x0069AAD0 "Plot"; the save's where the struct has it (0x00698ED0, written by 0x00697EE0).
    plot: Flag, template "Plot" U8, save OBJECT_PLOT U8;
    // The template's byte is stored as read (0x0069AE92), the save's as `!= 0` (0x00698ED0), and the write keeps the
    // int's low byte (0x00697EE0): the class's code.
    immortal: Int, template "Immortal" U8, save OBJECT_IMMORTAL U8, setter IMMORTAL;
} }

/// Whether an object can be removed (`CCObject`): what a destroy event asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    /// Destroyable (+0x2BC): on as made (0x00699AFD); SetDestroyable and the template's IsDestroyable write it.
    pub destroyable: bool,
}

impl Default for Removal {
    fn default() -> Self {
        Self { destroyable: true }
    }
}

crate::record! { Removal {
    // ReadFields 0x0069AAD0 "IsDestroyable"; not in the save.
    destroyable: Flag, template "IsDestroyable" U8;
} }

/// Whether the player can act on an object (`CCObject`): what picking, the cursor and the interactive shimmer ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interaction {
    /// Interactive (+0x42C): on as made (0x006999AF); SetObjectInteractive and the template's Useable or IsSelectable
    /// write it.
    pub interactive: bool,
}

impl Default for Interaction {
    fn default() -> Self {
        Self { interactive: true }
    }
}

crate::record! { Interaction {
    interactive: Flag;
} }

/// Whether the area map marks an object as one with a plot to give, and whether its pin shows (`CCObject`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapMarker {
    /// The plot giver byte (+0x25A): off as made (0x006998E8); SetPlotGiver and the template's IsPlotGiver write it.
    pub plot_giver: bool,
    /// `MapNoteVisible` (+0x25C): off as made (the constructor 0x00699670), not saved, and written only by
    /// `SetMapNoteVisible` (0x00697970) from the full map's show (`GUIMap::OnShow` 0x0072F410, through
    /// `ExploredAreaMap::UpdateMapNoteVisibility` 0x007C9E30). Both map movies read it of every pin.
    pub map_note_visible: bool,
}

crate::record! { MapMarker {
    plot_giver: Flag;
    map_note_visible: Flag;
} }

/// How an object stands with the rules and the player (`CCObject`'s records above): who it sides with, whether it can
/// be hurt or removed, whether the player can act on it and whether the area map marks it; a component of the object's
/// entity beside its [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5). Every object
/// is made with the default one ([`World::add_as`]), as every object held these records while they were `Object`'s.
///
/// The five are one component, not two (the allegiance apart from the four flags): each is a handful of `CCObject`'s
/// bytes that its constructor makes and its template, instance and save reads fill side by side (`CCObject::ReadFields`
/// 0x0069AAD0 reads the allegiance's, protection's and removal's fields in one pass; the state lists a template, an
/// instance or a save gives name them together by path), and no host system reads any of them apart from core's world,
/// so a second component would buy no query and no change detection.
///
/// The rules reach it by the object's id ([`World::standing`], [`World::standing_mut`]); a host through
/// `Query<&Standing>` on the object's entity, which a drawing's `Draws` names. A write marks this component changed,
/// not the object.
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct Standing {
    /// Who it sides with.
    pub allegiance: Allegiance,
    /// Whether it can be hurt.
    pub protection: Protection,
    /// Whether it can be removed.
    pub removal: Removal,
    /// Whether the player can act on it.
    pub interaction: Interaction,
    /// Whether the area map marks it as one with a plot to give.
    pub map_marker: MapMarker,
}

impl Standing {
    /// Its records by their name, as [`Object::records`](crate::world::state::object::Object::records) gives the
    /// object's.
    pub fn records(&self) -> Vec<(&'static str, record::Value)> {
        use record::{Value::Record as R, view};
        vec![
            ("allegiance", R(view(&self.allegiance))),
            ("protection", R(view(&self.protection))),
            ("removal", R(view(&self.removal))),
            ("interaction", R(view(&self.interaction))),
            ("map_marker", R(view(&self.map_marker))),
        ]
    }

    /// One field of its records stored by its path, `record.field`, as
    /// [`Object::set_field`](crate::world::state::object::Object::set_field) stores the object's. False, with nothing
    /// stored, for a path none of its records has.
    pub fn set_field(&mut self, path: &str, value: record::Value) -> bool {
        let Some((name, rest)) = path.split_once('.') else {
            return false;
        };
        match name {
            "allegiance" => record::set(&mut self.allegiance, rest, value),
            "protection" => record::set(&mut self.protection, rest, value),
            "removal" => record::set(&mut self.removal, rest, value),
            "interaction" => record::set(&mut self.interaction, rest, value),
            "map_marker" => record::set(&mut self.map_marker, rest, value),
            _ => false,
        }
    }

    /// The value of a field of its records by its path, as [`Self::set_field`] names it; none for a path none of its
    /// records has.
    pub fn field(&self, path: &str) -> Option<record::Value> {
        let (name, rest) = path.split_once('.')?;
        match name {
            "allegiance" => record::get(&self.allegiance, rest),
            "protection" => record::get(&self.protection, rest),
            "removal" => record::get(&self.removal, rest),
            "interaction" => record::get(&self.interaction, rest),
            "map_marker" => record::get(&self.map_marker, rest),
            _ => None,
        }
    }
}

impl World {
    /// The standing of the object of id `id`, whatever its kind; none for an id naming no object.
    pub fn standing(&self, id: u32) -> Option<&Standing> {
        let entity = self.entity_of(id)?;
        self.0.get::<Standing>(entity)
    }

    /// [`World::standing`], to change it.
    pub fn standing_mut(&mut self, id: u32) -> Option<&mut Standing> {
        let entity = self.entity_of(id)?;
        self.0
            .get_mut::<Standing>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }

    /// The standing of the object of id `id` as `GetObjectById` (0x005D5BE0) finds the object ([`World::object`]): none
    /// for an id naming no object and for the module, an area, the party, a world map or a pin, which are not
    /// `CCObject`s. The form the script commands that read or write a standing record take.
    pub fn object_standing(&self, id: u32) -> Option<&Standing> {
        self.object(id)?;
        self.standing(id)
    }

    /// [`World::object_standing`], to change it.
    pub fn object_standing_mut(&mut self, id: u32) -> Option<&mut Standing> {
        self.object(id)?;
        self.standing_mut(id)
    }

    /// The records of the object of id `id` by their name: its standing's, then its own
    /// ([`Object::records`](crate::world::state::object::Object::records)), then its kind part's
    /// ([`World::kind_part_records`]); none for an id naming no object.
    pub fn object_records(&self, id: u32) -> Option<Vec<(&'static str, record::Value)>> {
        let own = self.get(id)?.records();
        let part = self.kind_part_records(id);
        Some(
            self.standing(id)?
                .records()
                .into_iter()
                .chain(own)
                .chain(part)
                .collect(),
        )
    }

    /// One field of the records of the object of id `id` stored by its path, `record.field`: its standing's
    /// ([`Standing::set_field`]), its own ([`Object::set_field`](crate::world::state::object::Object::set_field)) or
    /// its kind part's ([`World::set_kind_part_field`]). False, with nothing stored, for a path none has and for an id
    /// naming no object.
    pub fn set_object_field(&mut self, id: u32, path: &str, value: record::Value) -> bool {
        if self.standing_mut(id).is_some_and(|s| s.set_field(path, value.clone())) {
            return true;
        }
        if self.get_mut(id).is_some_and(|o| o.set_field(path, value.clone())) {
            return true;
        }
        self.set_kind_part_field(id, path, value)
    }

    /// The value of a field of the records of the object of id `id` by its path, as [`World::set_object_field`] names
    /// it; none for a path none has and for an id naming no object.
    pub fn object_field(&self, id: u32, path: &str) -> Option<record::Value> {
        self.standing(id)?
            .field(path)
            .or_else(|| self.get(id)?.field(path))
            .or_else(|| self.kind_part_field(id, path))
    }

    /// Whether a destroy event destroys the object of id `id` (+0x2BC): as `SetDestroyable` or the host (the template's
    /// IsDestroyable) set it, else TRUE, `CCObject`'s constructor's (0x00699AFD); never the module, an area, the party,
    /// a world map or a pin, which are not `CCObject`s, nor an id naming no object.
    pub fn destroyable(&self, id: u32) -> bool {
        self.object_standing(id).is_some_and(|s| s.removal.destroyable)
    }

    /// `CCObject::SetPlotGiver` (0x0074E6A0, slot 98 of a creature and a placeable; `CCObject`'s own slot does
    /// nothing): the plot-giver byte (+0x25A) of the object of id `id`. The journal's list of plot givers and the
    /// overhead icon, which the exe tells when the byte changes, are drawn from the byte here.
    pub fn set_plot_giver(&mut self, id: u32, giver: bool) {
        if self
            .get(id)
            .is_some_and(|o| matches!(o.kind, ObjectType::Creature | ObjectType::Placeable))
            && let Some(s) = self.standing_mut(id)
        {
            s.map_marker.plot_giver = giver;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;

    /// Fixture: the team given.
    const TEAM: i32 = 4;

    /// An item made, made plot and put on team [`TEAM`].
    fn set_down(w: &mut World) -> u32 {
        let p = w.add(ObjectType::Item, "p", "", OBJECT_INVALID, Vec3::ZERO);
        let s = w.standing_mut(p).unwrap();
        s.protection.plot = true;
        s.allegiance.team = TEAM;
        p
    }

    /// What the object of id `id` holds of its standing: (plot, team); none for an id naming no object.
    fn held(w: &World, id: u32) -> Option<(bool, i32)> {
        w.standing(id).map(|s| (s.protection.plot, s.allegiance.team))
    }

    /// When an object is made it shall stand as `CCObject`'s constructor makes it: no group or team, not plot nor
    /// immortal, destroyable, interactive, no plot to give, its map pin not shown (`MapNoteVisible` false, 0x00699670); its
    /// standing shall be found by the object's id, on the
    /// object's own entity; once the object is destroyed its id shall find none.
    #[test]
    fn an_objects_standing_is_found_by_its_id_until_it_is_gone() {
        let mut w = World::default();
        let made = w.add(ObjectType::Item, "made", "", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(w.standing(made), Some(&Standing::default()), "made as constructed");
        let s = w.standing(made).unwrap();
        assert_eq!(
            (s.allegiance.group, s.allegiance.team),
            (-1, crate::world::area_objects::NO_TEAM)
        );
        assert!(s.removal.destroyable && s.interaction.interactive);
        assert!(
            !s.map_marker.map_note_visible,
            "no pin shown until the full map's show says so"
        );
        let p = set_down(&mut w);
        assert_eq!(held(&w, p), Some((true, TEAM)));
        let entity = w.entity_of(p).unwrap();
        assert_eq!(
            w.ecs().get::<Standing>(entity).map(|s| s.allegiance.team),
            Some(TEAM),
            "on its entity"
        );
        w.destroy(p);
        assert_eq!(held(&w, p), None, "gone with the object");
    }

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), each object shall bring its
    /// standing.
    #[test]
    fn a_world_moved_in_brings_each_objects_standing() {
        let mut made = World::default();
        let p = set_down(&mut made);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(held(world, p), Some((true, TEAM)));
    }

    /// When a field of an object's records is stored or read by its path, a path of its standing shall reach its
    /// standing and any other path the object's own records, as one record set.
    #[test]
    fn an_objects_record_paths_reach_its_standing_and_its_own_records() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "", OBJECT_INVALID, Vec3::ZERO);
        assert!(w.set_object_field(p, "allegiance.team", record::Value::Int(TEAM)));
        assert!(w.set_object_field(p, "dialog.conversation", record::Value::Text("talk".into())));
        assert!(!w.set_object_field(p, "nothing.here", record::Value::Int(1)));
        assert_eq!(w.standing(p).unwrap().allegiance.team, TEAM);
        assert_eq!(w.get(p).unwrap().dialog.conversation, "talk");
        assert_eq!(w.object_field(p, "allegiance.team").and_then(|v| v.word()), Some(TEAM));
        let names: Vec<_> = w.object_records(p).unwrap().into_iter().map(|(n, _)| n).collect();
        assert!(names.contains(&"allegiance") && names.contains(&"dialog"), "{names:?}");
    }
}
