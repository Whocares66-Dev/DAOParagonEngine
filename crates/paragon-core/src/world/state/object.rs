//! `CCObject`, the base of every placed object: [`Object`], its kinds, and the methods asked of one object.

use crate::game::effects::visuals::VisualOrder;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::activity::Activity;
use crate::world::state::effect_pictures::ActivityChange;
use crate::world::state::record;
use std::hash::Hash;

pub mod kind_parts;
pub mod model_state;
pub mod place;
pub mod saved;

/// An object's type, as `GetObjectType` answers it: script.ldf's `OBJECT_TYPE_*`, one bit each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectType {
    Module,
    Area,
    Store,
    Creature,
    Item,
    Trigger,
    Placeable,
    Waypoint,
    Sound,
    Party,
    /// A projectile a script fired (FireProjectile, FireHomingProjectile: effects.rs).
    Projectile,
    /// An area of effect (`CCAreaOfEffectObject`, `OBJECT_TYPE_AREAOFEFFECTOBJECT`): made by an EFFECT_TYPE_AOE's apply
    /// (aoe.rs).
    AreaOfEffect,
    /// A world map (`OBJECT_TYPE_MAP`) and one of its pins, which the scripts call locations (`OBJECT_TYPE_MAPPATCH`):
    /// worldmap.rs.
    Map,
    MapPatch,
}

/// The exe's type byte of an `OBJECT_TYPE_*` bit: the bit's place plus one; 0 for no bit.
pub fn type_byte_of_bit(bit: i32) -> u8 {
    if bit > 0 { (bit.ilog2() + 1) as u8 } else { 0 }
}

impl ObjectType {
    /// Whether the exe gives its class a script variable table and a current-event slot: an area and the module by
    /// their own type bytes, any other object by a cast that answers itself for `CCObject` and what derives from it and
    /// nothing for the party, a world map and a pin (the script commands GetLocalCommand, SetLocalPlayer and
    /// GetCurrentEvent give those no table and no event).
    pub fn has_script_state(self) -> bool {
        !matches!(self, Self::Party | Self::Map | Self::MapPatch)
    }

    /// Its `OBJECT_TYPE_*` value (script.ldf).
    pub fn bit(self) -> i32 {
        match self {
            Self::Module => 4,
            Self::Area => 8,
            Self::Store => 16,
            Self::Creature => 32,
            Self::Item => 64,
            Self::Trigger => 128,
            Self::Placeable => 512,
            Self::Waypoint => 4096,
            Self::Sound => 16384,
            Self::Party => 32768,
            Self::Projectile => 256,
            Self::AreaOfEffect => 2048,
            Self::MapPatch => 65536,
            Self::Map => 262144,
        }
    }

    /// Its type byte as the exe holds it (`CGameObject` +0x14): the `OBJECT_TYPE_*` bit's place plus one (a creature's
    /// 32 is 6), which an area's team maps are keyed by (`CCArea::GetTeamMapForType` 0x006863C0).
    pub fn type_byte(self) -> u8 {
        type_byte_of_bit(self.bit())
    }

    /// Whether the exe's object is a `CCObject`, which `CClientExoApp::GetObjectById` (0x005D5BE0) answers through the
    /// object's slot +0x18 cast (0x005D5C11): everything but the module, an area, the party, a world map and a pin.
    /// `CCObject`'s vtable (0x00B0EE9C) and those of its classes hold `Stub::ReturnThis` (0x0079AF30) in the slot; the
    /// five others keep `CGameObject`'s `Stub::ReturnZero` (0x004137B0): `CCModule` 0x00B01E5C, `CCArea` 0x00B0DE04,
    /// `CCParty` 0x00B05E84, and `MapObject` 0x00B22E04 and `MapLocation` 0x00B24814, each built straight on
    /// `CGameObject` with the type bytes 0x13 and 0x11 (0x007C8A21, 0x007F7B14). The handlers that look an object up
    /// with it treat those as invalid.
    pub fn is_object(self) -> bool {
        !matches!(
            self,
            Self::Module | Self::Area | Self::Party | Self::Map | Self::MapPatch
        )
    }
}

/// One of the game's objects.
///
/// Each class's own part (a creature's, an item's, a projectile's, a store's, an area of effect's, a placeable's, a
/// trigger's, a sound's, a waypoint's) is a component of the object's entity of its own, on an object of that class and
/// no other ([`kind_parts`]): a reader asks the class by asking for the part (`World::creature`, `World::placeable`,
/// ...), as `CServerExoAppInternal::GetCreatureById` 0x005D58C0 answers null for an object of another class, so the
/// compiler holds every reader to the answer it gives an object of another class.
///
/// One component of the object's entity, beside its [`ObjectId`](crate::world::state::object_table::ObjectId) and
/// [`Kind`](crate::world::state::object_table::Kind): its groups leave it as components of their own as their areas
/// become the ECS's (#532), as the effects it holds have ([`Effects`](crate::world::state::effects_holder::Effects)),
/// where it is ([`Place`](crate::world::state::object::place::Place)), its activity
/// ([`Activity`](crate::world::state::activity::Activity)), its commands
/// ([`Orders`](crate::game::commands::queue::Orders)), its script state
/// ([`ScriptState`](crate::world::state::script_variables::ScriptState)), its model's state
/// ([`ModelState`](crate::world::state::object::model_state::ModelState)), what it holds and wears
/// ([`Holdings`](crate::game::items::list_item_location::Holdings)), its standing
/// ([`Standing`](crate::world::state::standing::Standing)), its abilities
/// ([`Abilities`](crate::game::abilities::held::Abilities)), its properties
/// ([`CreatureProperties`](crate::world::properties::set::CreatureProperties)), its sub-action progress
/// ([`SubActionProgress`](crate::game::cast::SubActionProgress)) and its loaded shots
/// ([`LoadedShots`](crate::game::end_shared::LoadedShots)).
#[derive(Clone, Debug, bevy_ecs::component::Component)]
pub struct Object {
    pub id: u32,
    pub kind: ObjectType,
    pub tag: String,
    /// Its template's name (a `.utc`, `.utp`, ... without the extension).
    pub resref: String,
    /// An area's area list, the campaign's group of areas it is built with (`World::by_tag`); empty
    /// for none known and for every other object.
    pub list: String,
    /// Its name (`CCObject` +0xD4, a `LocString`): what its template's LocName, SetLocName or SetName gave it.
    pub name: TlkString,
    /// Its own conversation.
    pub dialog: Dialog,
}

/// A talk-table string as the exe's `LocString` holds it: the talk table's strref (the dword at +4, -1 none) and a text
/// given in place of it (the wstring at +8), each set or cleared on its own (`ForScript_SetLocName` 0x00699F80 sets
/// both, SetName 0x0066BA00 the text, SetLocName 0x00664440 the strref). A reader takes the text where there is one,
/// else the strref's string. Made with neither.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TlkString {
    /// The strref, none for -1 or never given.
    pub strref: Option<i32>,
    /// The text given in place of the strref's string.
    pub text: Option<String>,
}

impl TlkString {
    /// A part by its name (`strref`, `text`) stored, as [`record::set`] stores a field: a list's int for the strref.
    /// False for another part or a value that does not fit it.
    pub fn set(&mut self, part: &str, value: record::Value) -> bool {
        match (part, value) {
            ("strref", record::Value::Int(v) | record::Value::MaybeInt(Some(v))) => self.strref = Some(v),
            ("strref", record::Value::MaybeInt(None)) => self.strref = None,
            _ => return false,
        }
        true
    }

    /// A part by its name, as [`Self::set`] names it: the strref as an int that may be unset; the text has no int word.
    pub fn get(&self, part: &str) -> Option<record::Value> {
        (part == "strref").then_some(record::Value::MaybeInt(self.strref))
    }

    /// `LocString::GetText` (0x004D1EB0, resolving through `LocString::Resolve` 0x004D1D50): the text given, else the
    /// talk table's text of the strref (`string`, the talk table's lookup by id), else the empty string. A negative
    /// strref is an id no talk table has (`LookupText` takes it unsigned). This is the one rule for an object's name
    /// wherever the game shows it: GetName (0x0066BBA0) and every movie's `.ObjectID.Name`, which is the object's name
    /// attribute (`CCObject` +0xD4, the member "Name" `CCObject`'s constructor names). The name holds the template's
    /// LocName from its read (`CCObject::ReadFields` 0x0069AAD0), SetLocName's strref (0x00664440) and SetName's text.
    pub fn get_text(&self, string: impl FnOnce(u32) -> Option<String>) -> String {
        if let Some(text) = &self.text {
            return text.clone();
        }
        self.strref
            .and_then(|id| u32::try_from(id).ok())
            .and_then(string)
            .unwrap_or_default()
    }
}

// `CCObject`'s records, each a concern of the fields `CCObject::CCObject` (0x00699670) makes: EBX is 0 from 0x006996B4
// and EAX -1 from 0x00699AFA, so a field stored from EBX is made 0 or off and one from EAX -1.

/// An object's AI level and a script's pin on it (`CCObject`): which of `AIMaster`'s level lists it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiLevel {
    /// The level (+0x2B0): -1 as made (0x00699B0A). A placeable, a trigger and an area of effect are given 0 by their
    /// own constructors (`AIMaster::SetAILevel(this, 0)`), as the world makes them.
    pub level: i32,
    /// SetAILevel's lock (+0x2B4): off as made (0x00699B10); any level but -1 a script sets pins it.
    pub lock: bool,
}

impl Default for AiLevel {
    fn default() -> Self {
        Self { level: -1, lock: false }
    }
}

crate::record! { AiLevel {
    level: Int;
    lock: Flag;
} }

/// How an object is set down (`CCObject`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    /// Placed by hand (+0x420): off as made (0x00699E8F); a script's manual placement sets it until the controller's
    /// snap takes it.
    pub manual: bool,
}

crate::record! { Placement {
    manual: Flag;
} }

/// An object's first entry into an area, the one flag a creature, a placeable and a trigger each hold (`CCCreature`
/// +0xC54, `CCPlaceable` +0x6D0, `CCTrigger` +0x500) and their add-to-area reads ([`World::add_to_area`]): no other
/// class has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lifecycle {
    /// Whether it has entered an area or was restored from a save (its class's `LoadFromStruct`, vtable +0x88, sets
    /// it), after which it is sent no SPAWN: 0 as each class makes it (0x006B4551, 0x0074ECB0, 0x0079B1F9).
    pub spawned: bool,
}

crate::record! { Lifecycle {
    spawned: Flag;
} }

/// An item holder's purse and its backpack's size (the `Inventory`'s money, +0x28, and its backpack's
/// `ListItemLocation`): a creature's own, the party's for a member of the pool ([`World::pack_of`]), a placeable's or a
/// store's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Purse {
    /// The money in copper (`Money` +0x90, an `Attribute<int>`): 0 as made (`Money::Money` 0x007CA240, at 0x007CA2FF).
    pub money: i32,
    /// The backpack's most slots (the `ListItemLocation`'s +0x28): 0x60 as made (`ListItemLocation::ListItemLocation`
    /// 0x007CAAE0, [`crate::game::items::loot::BACKPACK_MAX`]); a store's template read makes it -1, unlimited
    /// (`Store::ReadFields` 0x007EBDD0), SetMaxInventorySize and a save's MaxItems write it.
    pub max_slots: i32,
}

impl Purse {
    /// A store's: a store's template read sets its repository's limit to -1, unlimited (`Store::ReadFields` 0x007EBDD0,
    /// ITEMS.md), and every store is made from its template.
    pub fn store() -> Self {
        Self {
            max_slots: STORE_UNLIMITED_SLOTS,
            ..Self::default()
        }
    }
}

/// An object's own conversation (`CCObject` +0x3D8, a `CResRef`): what BeginConversation with no name given opens
/// (`CCObject::BeginConversation` 0x006976B0) and what HasConversation asks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dialog {
    /// The resref, in lower case: empty as made; its template's `Conversation` (`CCObject::ReadFields` 0x0069AAD0,
    /// `CResRef::CopyLowered` at 0x0069B21F) or a creature's `DialogResRef` (`CCCreature::ReadFields` 0x006C06F0, the
    /// copy at 0x006C0B87), then an area instance's `Conversation` over it. No save writes it (`CCObject::SaveToStruct`
    /// 0x00697EE0, `CCCreature::SaveToStruct` 0x006B2470, `CCPlaceable::SaveToStruct` 0x0074D600 have no +0x3D8): a
    /// loaded object has its template's.
    pub conversation: String,
}

crate::record! { Dialog {
    // CCObject::ReadFields 0x0069AAD0 "Conversation" (0x0069B1F6); a creature's own reader adds "DialogResRef".
    conversation: Text, template "Conversation" Text;
} }

impl Dialog {
    /// `CResRef::IsNotEmpty` (0x00A29F60): whether the resref's first byte (+0x21) is set, HasConversation's answer
    /// (0x0065DB60, the call on +0x3D8 at 0x0065DBA4).
    pub fn is_set(&self) -> bool {
        !self.conversation.is_empty()
    }
}

/// A store's backpack limit: -1, unlimited (`Store::ReadFields` 0x007EBDD0).
pub const STORE_UNLIMITED_SLOTS: i32 = -1;

impl Default for Purse {
    fn default() -> Self {
        Self {
            money: 0,
            max_slots: crate::game::items::loot::BACKPACK_MAX as i32,
        }
    }
}

crate::record! { Purse {
    money: Int;
    max_slots: Int;
} }

impl Object {
    /// The object's own records, each by its name and as its fields' view ([`record::view`]): what the remote control
    /// prints, with its standing's ([`Standing::records`](crate::world::state::standing::Standing::records)), its
    /// activity's ([`Activity::records`](crate::world::state::activity::Activity::records)), its model state's
    /// ([`ModelState::records`](crate::world::state::object::model_state::ModelState::records)) and its kind part's
    /// (`World::kind_part_records`).
    pub fn records(&self) -> Vec<(&'static str, record::Value)> {
        use record::{Value::Record as R, view};
        vec![
            ("name", record::Value::Tlk(self.name.clone())),
            ("dialog", R(view(&self.dialog))),
        ]
    }

    /// One field of the object's own records stored by its path, `record.field` ([`record::set`]): the remote control's
    /// setter, and the lists that still name an object's fields by a string (a template's, an area instance's, a
    /// save's), whose walk family 5's declarations take over; those go through
    /// [`World::set_object_field`](crate::world::World::set_object_field), which reaches the standing's and the kind
    /// part's records too. False, with nothing stored, for a path no record of the object has.
    pub fn set_field(&mut self, path: &str, value: record::Value) -> bool {
        let Some((name, rest)) = path.split_once('.') else {
            return false;
        };
        match name {
            "name" => self.name.set(rest, value),
            "dialog" => record::set(&mut self.dialog, rest, value),
            _ => false,
        }
    }

    /// The value of a field of the object's own records by its path, as [`Self::set_field`] names it; none for a path
    /// no record of the object has.
    pub fn field(&self, path: &str) -> Option<record::Value> {
        let (name, rest) = path.split_once('.')?;
        match name {
            "name" => self.name.get(rest),
            "dialog" => record::get(&self.dialog, rest),
            _ => None,
        }
    }
}

impl World {
    /// An object's activity as a load gives it: one loaded inactive is out of the scene at once (`SetActive(0)` at load
    /// is `SetVisible(0)` in the loading mode, which does not fade).
    pub fn set_loaded_active(&mut self, id: u32, active: bool) {
        let Some(entity) = self.entity_of(id) else {
            return;
        };
        let ecs = self.ecs_mut();
        if let Some(mut a) = ecs.get_mut::<Activity>(entity) {
            a.active = active;
        }
        if !active && let Some(mut m) = ecs.get_mut::<model_state::ModelState>(entity) {
            // The list's entry goes with the next frame's fade pass (`tick_scene`), which sees the two differ.
            let (listed, always_visible) = (m.scene.listed(), m.scene.always_visible);
            m.scene = crate::world::objects::scene::Scene::gone();
            m.scene.set_listed(listed);
            m.scene.always_visible = always_visible;
        }
    }

    /// A made object put as `CCObject`'s constructor leaves it (0x00699670): the visible byte (+0x1AC) clear
    /// (0x00699841), so out of the scene, and the registered byte (+0x431) clear (0x006999CE), so not on
    /// `ClientAIMaster`'s id list. Its first `SetVisible(1)` (0x0069A950) lists it (`AddObject` 0x00649BE0 at
    /// 0x0069A9A6), behind what was shown before it ([`Self::track_visible`]).
    pub(crate) fn make_unshown(&mut self, id: u32) {
        let Some(m) = self.model_state_mut(id) else { return };
        m.scene = crate::world::objects::scene::Scene::gone();
        self.visible_objects_mut().0.retain(|&v| v != id);
    }

    /// An object's area as the script's GetArea (0x00655000) answers it: the object found by `GetObjectById`, and its
    /// own stored area dword (`MOV ESI, [EAX+0x254]` at 0x00655048, reached by the `JNZ` at 0x00655046 for command
    /// 0xDF), read directly and for an item too, with no call to the holder. OBJECT_INVALID for an id `GetObjectById`
    /// does not find (an area, the module, the party, a world map, a pin).
    pub fn area_of(&self, id: u32) -> u32 {
        let Some(entity) = self.entity_of(id) else {
            return OBJECT_INVALID;
        };
        let ecs = self.ecs();
        if ecs.get::<Object>(entity).is_some_and(|o| o.kind.is_object()) {
            ecs.get::<place::Place>(entity).map_or(OBJECT_INVALID, |o| o.area)
        } else {
            OBJECT_INVALID
        }
    }

    /// `CCObject::Area` (0x00695180): the area an object is in. Its slot 0xA0 (`CCObject::GetArea` 0x00695CD0, called
    /// at 0x00695188) finds the game object its area id (+0x254) names and asks that object's slot 8, which answers 0
    /// for any object that is not an area (`Stub::ReturnZero` 0x004137B0); the area found answers its own slot 8
    /// (0x00695195). None where the object is gone, its area id names nothing, or names an object that is not an area
    /// (`JZ` at 0x0069518C to `XOR EAX, EAX` at 0x00695197). The area's slot 8 gives the exe's inner area (+0xE8);
    /// Paragon's area is one object named by its id, so the id is the answer. GetArea's test of the game object array
    /// (0x00695CE5) has no case here: a `World` always holds its objects.
    pub fn area(&self, id: u32) -> Option<u32> {
        let area = self.place(id)?.area;
        self.get(area).filter(|a| a.kind == ObjectType::Area).map(|_| area)
    }

    /// `CCObject::SetEventEnabled` (0x00698C00, EnablevEvent's body): the event type is put in the object's
    /// switched-off set (+0x28C, a set insert, 0x00600E40) when `enable` is false and taken out of it (0x006010C0) when
    /// true; no range check on the type, nothing for an object that is not there. The set starts empty, so every event
    /// passes until a script switches one off
    /// ([`ScriptState::disabled_events`](crate::world::state::script_variables::ScriptState::disabled_events), read at
    /// each delivery by `CCObject::HandleEvent`'s gate 0x00698490).
    pub fn set_event_enabled(&mut self, object: u32, kind: i32, enable: bool) {
        if let Some(s) = self.script_state_mut(object) {
            if enable {
                s.disabled_events.remove(&kind);
            } else {
                s.disabled_events.insert(kind);
            }
        }
    }

    /// An object listens to another's events of a type (RegisterEventListener): appended, with no check for one already
    /// there, so registering twice hears twice (0x0069B270, DAOLib dev/script_commands/events.md). Stored per target on
    /// [`ScriptState::event_listeners`](crate::world::state::script_variables::ScriptState::event_listeners) (matching
    /// `CCObject +0x298` / `FindEventEntry` 0x00697350) so destroying or reloading the target clears its listeners.
    pub fn listen(&mut self, target: u32, listener: u32, kind: i32) {
        if let Some(s) = self.script_state_mut(target) {
            s.event_listeners.entry(kind).or_default().push(listener);
        }
    }

    /// Every registration of the listener for the type taken off (`CCObject::UnregisterEventListener` 0x006983A0: the
    /// type's record found by `FindEventEntry` 0x00697350 and every copy of the id removed from it; no record or no
    /// such listener does nothing).
    pub fn unlisten(&mut self, target: u32, listener: u32, kind: i32) {
        if let Some(s) = self.script_state_mut(target)
            && let Some(list) = s.event_listeners.get_mut(&kind)
        {
            list.retain(|&l| l != listener);
            if list.is_empty() {
                s.event_listeners.remove(&kind);
            }
        }
    }

    /// Who listens to a target's events of a type, in registration order.
    pub fn listeners_of(&self, target: u32, kind: i32) -> &[u32] {
        self.script_state(target)
            .and_then(|s| s.event_listeners.get(&kind))
            .map_or(&[], Vec::as_slice)
    }
}

/// An object's activity set while the game runs: the byte's write of `CCObject::SetActive` (0x00698CD0; `CMP` at
/// 0x00698CFC, `MOV` at 0x00698D02), a change told to the host's pictures (`VisualOrder::Activity`) and the object's
/// `ObjectTimer::Update` (0x00698E17), so the time it spends inactive is in no step of its update. Whether it changed.
/// The whole function is [`crate::world::objects::script_commands::set_active`].
pub fn set_object_active(world: &mut World, id: u32, active: bool) -> bool {
    let Some(o) = world.activity_mut(id) else {
        return false;
    };
    let changed = o.active != active;
    o.active = active;
    if changed {
        world.tell(VisualOrder::Activity(ActivityChange { object: id, active }));
        world.update_object_timer(id);
    }
    changed
}

/// The world's objects as a load and a save meet them: a placeable's saved roll, a creature's gore.
#[cfg(test)]
mod object_rule_tests {
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::world::state::object::ObjectType;

    /// `CAppearance::SetGore` (0x00747C40) belongs to a creature's appearance. Anything but a creature has none and
    /// takes no gore, so its gore stays 0.
    #[test]
    fn appearance_set_gore_0x00747c40_a_non_creature_takes_none() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.set_gore(p, 1.0);
        assert_eq!(
            w.model_state(p).unwrap().gore,
            0.0,
            "a placeable has no appearance to take it"
        );
    }

    /// A creature's gore after `CAppearance::SetGore` (0x00747C40) is given `gore`.
    fn gore_after(gore: f32) -> f32 {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_gore(c, gore);
        w.model_state(c).unwrap().gore
    }

    /// `CAppearance::SetGore` (0x00747C40) clamps the gore to 0 and 1, each row's case with its reading.
    #[test]
    fn appearance_set_gore_0x00747c40_clamps_to_0_and_1() {
        let cases: [(&str, &[f32], f32); 3] = [
            // the `JP` at 0x00747C4D, the store at 0x00747C89
            (
                "a gore of 1 or more is stored as 1.0",
                &[1.0, 1.5, 2.0, f32::INFINITY],
                1.0,
            ),
            // the FLDZ at 0x00747C72
            (
                "a gore below 0 is stored as 0.0",
                &[-0.001, -1.0, f32::NEG_INFINITY],
                0.0,
            ),
            // its unordered compare with 1 takes the `JP` at 0x00747C4D and fails the `JNP` at 0x00747C85
            ("a NaN is stored as 1.0", &[f32::NAN], 1.0),
        ];
        for (case, given, stored) in cases {
            for &g in given {
                assert_eq!(gore_after(g), stored, "{case}: {g}");
            }
        }
        // A gore within 0 and 1 is kept as given (0x00747C93), and -0.0 stays -0.0: it compares equal to 0.0 at
        // 0x00747C61, so it is never replaced.
        assert_eq!([0.0, 0.25, 0.5, 0.999].map(gore_after), [0.0, 0.25, 0.5, 0.999]);
        let neg_zero = gore_after(-0.0);
        assert_eq!(neg_zero, 0.0);
        assert!(neg_zero.is_sign_negative());
    }

    /// When a name is read for showing, the reader shall give its text where it has one, else the talk table's text of
    /// its strref, else the empty string; a negative strref names no string. [LocString::GetText 0x004D1EB0,
    /// LocString::Resolve 0x004D1D50]
    #[test]
    fn loc_string_get_text_0x004d1eb0_text_then_strref_then_empty() {
        use crate::world::state::object::TlkString;
        /// Fixture: the one string the talk table has.
        const KNOWN: u32 = 1234;
        let table = |id: u32| (id == KNOWN).then(|| "Alistair".to_owned());
        let name = |strref: i32, text: Option<&str>| TlkString {
            strref: Some(strref),
            text: text.map(str::to_owned),
        };
        // (case, the name, its text read)
        let cases = [
            ("a text given", name(KNOWN as i32, Some("Rex")), "Rex"),
            (
                "an empty text given is still the text",
                name(KNOWN as i32, Some("")),
                "",
            ),
            ("no text: the strref's string", name(KNOWN as i32, None), "Alistair"),
            ("a strref no table has", name(77, None), ""),
            ("a negative strref", name(-1, None), ""),
            ("neither", TlkString::default(), ""),
        ];
        for (case, n, wanted) in cases {
            assert_eq!(n.get_text(table), wanted, "{case}");
        }
    }
}
