//! `CCObject`, the base of every placed object: [`Object`], its kinds, and the methods asked of one object.

use crate::game::commands::CommandData;
use crate::game::commands::Location;
use crate::math::Vec3;
use crate::rendering::model_lod_level::LEVEL_1_UNAVAILABLE;
use crate::rendering::model_lod_level::NO_MODEL_LEVEL;
use crate::rendering::model_lod_level::forced_unavailable_levels;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::record;
use crate::world::state::script_variables::Locals;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::hash::Hash;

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
    /// An area of effect (`CCAreaOfEffectObject`, `OBJECT_TYPE_AREAOFEFFECTOBJECT`): made by an EFFECT_TYPE_AOE's apply (aoe.rs).
    AreaOfEffect,
    /// A world map (`OBJECT_TYPE_MAP`) and one of its pins, which the scripts call locations (`OBJECT_TYPE_MAPPATCH`): worldmap.rs.
    Map,
    MapPatch,
}

/// The exe's type byte of an `OBJECT_TYPE_*` bit: the bit's place plus one; 0 for no bit.
pub fn type_byte_of_bit(bit: i32) -> u8 {
    if bit > 0 { (bit.ilog2() + 1) as u8 } else { 0 }
}

impl ObjectType {
    /// Whether the exe gives its class a script variable table and a current-event slot: an area and the module by their own
    /// type bytes, any other object by a cast that answers itself for `CCObject` and what derives from it and nothing for the
    /// party, a world map and a pin (the script commands GetLocalCommand, SetLocalPlayer and GetCurrentEvent give those no
    /// table and no event).
    pub fn has_script_state(self) -> bool {
        !matches!(self, ObjectType::Party | ObjectType::Map | ObjectType::MapPatch)
    }

    /// Its `OBJECT_TYPE_*` value (script.ldf).
    pub fn bit(self) -> i32 {
        match self {
            ObjectType::Module => 4,
            ObjectType::Area => 8,
            ObjectType::Store => 16,
            ObjectType::Creature => 32,
            ObjectType::Item => 64,
            ObjectType::Trigger => 128,
            ObjectType::Placeable => 512,
            ObjectType::Waypoint => 4096,
            ObjectType::Sound => 16384,
            ObjectType::Party => 32768,
            ObjectType::Projectile => 256,
            ObjectType::AreaOfEffect => 2048,
            ObjectType::MapPatch => 65536,
            ObjectType::Map => 262144,
        }
    }

    /// Its type byte as the exe holds it (`CGameObject` +0x14): the `OBJECT_TYPE_*` bit's place plus one (a creature's 32 is
    /// 6), which an area's team maps are keyed by (`CCArea::GetTeamMapForType` 0x006863C0).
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
            ObjectType::Module | ObjectType::Area | ObjectType::Party | ObjectType::Map | ObjectType::MapPatch
        )
    }
}

/// One of the game's objects.
///
/// Each class's own part (a creature's [`Self::creature`], a placeable's, a trigger's, a sound's, a waypoint's, a store's,
/// an area of effect's) is an `Option` the object table's constructor makes `Some` for an object of that class and `None`
/// for every other: an object holds its own class's part and no other's. A reader asks the class by asking for the part
/// ([`Self::creature_data`], `World::creature`, as `CServerExoAppInternal::GetCreatureById` 0x005D58C0 answers null for an
/// object of another class), so the compiler holds every reader to the answer it gives an object of another class.
#[derive(Clone, Debug)]
pub struct Object {
    pub id: u32,
    pub kind: ObjectType,
    pub tag: String,
    /// Its template's name (a `.utc`, `.utp`, ... without the extension).
    pub resref: String,
    /// The area it is in; the module's own id for an area, none for the module.
    pub area: u32,
    /// Where it is, in the game's axes (z up).
    pub position: Vec3,
    /// Its orientation vector, `CCObject` +0x130, in the game's axes: the one stored truth of where it faces, written raw by
    /// `CCObject::SetOrientation` (0x00694CE0), neither normalized nor flattened. The constructor's is (0, 1, 0) (0x006999E8).
    /// Movement, root motion and `SetFacingAngle` write it horizontal and unit ([`Object::set_facing`]); `SetLocation`,
    /// `CreateObject`, `JumpToLocation` and the party picker copy a location's or a marker's as it is, (0, 0, 0) for one
    /// never set; `SetOrientation`, `SetFacing` on an inactive object and the loaders leave it unit but possibly tilted
    /// (DAOLib dev/script_commands/posorient.md, "Who can leave a creature's +0x130 tilted or not unit"). The model takes its
    /// yaw alone ([`Object::facing`]); the melee ring and `GetAngleBetweenObjects` read it in 3-D.
    pub orientation: Vec3,
    /// The quaternion its placement was read with, `CCObject` +0x140 (x, y, z, w): field 5 of the struct it was loaded from
    /// (`CCObject::LoadPlacementFromStruct` 0x00697B50, which then gives +0x130 its Y axis), the constructor's identity
    /// (0x006997E3 to 0x006997F7) for one never loaded. A placeable's model is turned by it when it is made
    /// (`CCPlaceable::OnModelReady` 0x00751FB0, its `AnimBase::SetOrientation` at 0x00752015), so its pitch and roll are what the save writes ([`Object::saved_rotation`]).
    pub rotation: crate::math::Quat,
    pub active: bool,
    /// A deactivation pending: the exe's creature byte +0x421, set by a CommandMoveToLocation with
    /// bDeactivateAtEnd when it starts (0x00745770, lib-agent-2's reading) and cleared by
    /// SetActive. While set the object answers inactive (`is_active`); the move's end, however it
    /// ends, deactivates it (commands.rs). The exe's animated SetObjectActive(FALSE) sets it too
    /// (0x00661B1F); that animation is not played here, so nothing else sets it.
    pub deactivating: bool,
    /// The steps of `current` still to run ([`crate::game::carry_out::SubActionList`], the exe's `CurrentActionQueue`
    /// at +0x2DC): a command under way whose list is empty is done and ends with success at the head of the object's
    /// next step (`StepCommands` 0x0073D320 at 0x0073D360), unless a clear takes it first.
    pub sub_actions: crate::game::carry_out::SubActionList,
    /// An area's area list, the campaign's group of areas it is built with (`World::by_tag`); empty
    /// for none known and for every other object.
    pub list: String,
    /// The script its events go to (`.ncs` without the extension); empty for none.
    pub script: String,
    pub locals: Locals,
    /// Its commands waiting, and the one under way.
    pub commands: VecDeque<CommandData>,
    pub current: Option<CommandData>,
    /// The command it last finished (`GetPreviousCommand`).
    pub previous: Option<CommandData>,
    /// What `SetCommandResult` last set.
    pub command_result: i32,
    /// Its row of apr_base (a creature's appearance), 0 for none.
    pub appearance: i32,
    /// Its LOD class (`CCObject` +0x240, which `LodManager::UpdateObjectBand` 0x00618A90 files its distances under): 2 as
    /// constructed (0x00699AB2, [`LOD_CLASS_CONSTRUCTED`](crate::rendering::model_lod_level::LOD_CLASS_CONSTRUCTED)), 0 once in the party or the non-party followers (`CCParty::Add`
    /// 0x00637760, `AddNonPartyFollower` 0x00634352), 1 once removed from either (`CCParty::Remove` 0x0063791A,
    /// `RemoveNonPartyFollower` 0x00631E80) or given an appearance (`CCCreature::SetAppearance` 0x006C1551).
    pub lod_class: i32,
    /// Its model holder's unavailable levels (`AnimBase` +0x15C, written by `AnimBase::SetUnavailableLevels` 0x00A5CAE0): the
    /// levels the band's choice passes over (0x00A5D5D0). 0 as made; [`forced_unavailable_levels`] at a cut's bind
    /// (`ForceModelLevel` 0x007CD160); 0 again where it leaves the party or the non-party followers (`CCParty::Remove`
    /// 0x00637913, `RemoveNonPartyFollower` 0x00631E79). Not saved: a load makes the holder anew.
    pub unavailable_levels: u8,
    /// The unavailable levels `CCObject::SaveLodState` (0x006952A0) kept at +0x424 for `RestoreLodState` (0x006952C0): what
    /// `GetUnavailableLevels` answered, level 1 set.
    pub saved_unavailable_levels: u8,
    /// The model level `CCObject::SaveLodState` (0x006952A0) kept at +0x428 for `RestoreLodState` (0x006952C0): what
    /// `GetModelLodLevel` (0x00695DE0) answered. [`NO_MODEL_LEVEL`] as constructed (0x006999A5) and once restored (0x006952EC).
    pub saved_model_level: i32,
    /// Whether its model is in the scene, and the fade between (the band pass's show and hide, `party::set_shown`): a
    /// creature's and a placeable's alike (`CCObject::SetVisible` 0x0069A950 is the one body, 0x00695A90 the fade).
    pub scene: crate::world::objects::scene::Scene,
    /// Its state by name (combat state, rank, ...: creature.rs), the template's where the host gives it, the fields no
    /// record holds yet. Written through [`Object::insert_state`] alone, which refuses a key a record owns.
    pub state: HashMap<&'static str, i32>,
    /// Where it roams about and how far.
    pub roam: Option<Location>,
    pub roam_radius: f32,
    /// How bloodied it is (`SetCreatureGoreLevel`), 0 to 1.
    pub gore: f32,
    /// The alpha scale its alpha effects make (`SEffectsHolder::SetFadeScale` 0x00699F60, +0x94): 1.0 until one applies. Neither
    /// `SEffectsHolder::SEffectsHolder` (0x0079F460) nor `CCObject::CCObject` (0x00699670) writes +0x94, so the exe starts it as
    /// the allocation leaves it (the field is the effects holder's +0x94, the object's +0x104); 1.0 is what an alpha effect's
    /// removal stores (`RemoveAlpha` 0x0079FA30, the product from 1.0) and what a door's state update stores while it blocks
    /// (`UpdateDoorCollision` 0x0074E850: its slot 0x5C call on +0x70 is `SetFadeScale`, vtable 0x00B1BF5C).
    pub fade_scale: f32,
    /// `CCObject` +0x23C, the object's shown-in-room flag (`SetShownInRoom` 0x0069B640, read by `GetShownInRoom` 0x006951C0 and
    /// `GETISVISIBLE`): the constructor's 0 (0x006998B3) until a creature's client update sets it from its room
    /// ([`crate::world::creature::room_visibility::refresh_shown_in_room`]), or a placeable's from its rooms' state ([`crate::world::objects::placeables::placeable_ai_update`]).
    pub shown_in_room: bool,
    /// `CCObject` +0x23D: whether the client update keeps +0x23C from the room (the constructor's 1; a cut's suspension clears it
    /// for the party and the release sets it again, `CCArea::SuspendForCutscene` 0x0067C980, `ResumeAfterCutscene` 0x0067CAD0).
    pub shown_automatic: bool,
    /// `CCObject` +0x42D, the highlighted byte (`CCObject::SetHighlighted` 0x00694E10, slot 0x1AC): set on the explore mode's
    /// cursor object and a creature's body bag with it ([`crate::input::pick::update_highlighted_object`]), which the
    /// interaction markers read (0x006A52D3, 0x0074CA80 to 0x0074CA91). Clear as made.
    pub highlighted: bool,
    /// A creature's sub-action progress (`CCCreature` +0xB64, made on first use by `GetOrCreateSubActionProgress` 0x006AB440; a
    /// zeroed record is the same as none): the bar the action-bar floaty shows ([`crate::game::cast::SubActionProgress`]).
    pub progress: crate::game::cast::SubActionProgress,
    /// The projectiles it made at "Projectile Load" and has not launched, and the look-at's loaded-shot byte (+0x0E): the
    /// object's queue at +0x158 ([`crate::game::end_shared::LoadedShots`]), a creature's and a placeable's alike (a
    /// placeable's container loads its shots too).
    pub loaded: crate::game::end_shared::LoadedShots,
    /// How far from its edge a user stands to use it, metres: `CCObject` +0x3CC, `GetInteractionRadius` 0x006953D0 (the
    /// constructor's 0, `ReadFields` 0x0069AAD0 over the instance's or the template's `InteractRadius`, saved as
    /// `SavegameInteractionRadius` 16262). A placeable's approach adds it to the user's PersonalSpace
    /// ([`crate::ai::pathfinding::grid::WalkGrid::melee_ring_spot`]).
    pub interaction_radius: f32,
    /// The abilities it holds, with their cooldowns ([`crate::game::abilities::held`]).
    pub abilities: crate::game::abilities::held::Abilities,
    /// The event types its script is not sent (EnablevEvent).
    pub disabled_events: std::collections::HashSet<i32>,
    /// The event its script is handling now (`CCObject +0x2A8`, `currentScriptEvent`, which `GetCurrentEvent` 0x00658210 reads
    /// for the object running the script; an area's is +0x3C4, the module's +0x390): `DeliverEventScript` (0x006985F0) sets it
    /// before the script runs (0x00698669) and puts back what it was after (0x00698828), so a script run on another object
    /// reads that object's own, none outside a delivery. Set by [`crate::vm::events::run_event`](crate::scripting::events::run_event).
    pub current_event: Option<crate::scripting::events::EventData>,
    /// The effects on it (their ids the game's, effects.rs).
    pub effects: crate::game::effects::EffectList,
    /// Its update timer (`CCObject` +0x2B8; an area's own): the world time of its last update and the step that update
    /// took, which is the time its effects count ([`crate::world::World::update_object_timer`]).
    pub timer: crate::world::state::timer::ObjectTimer,
    /// Its properties, one per row of properties.gda and of HeroicStats ([`crate::world::properties::set`]).
    pub properties: crate::world::properties::set::CreatureProperties,
    /// Its text fields by name: its name as `SetName` gave it, a placeable's key tag and popup
    /// text (objects.rs), the template's where the host gives them.
    pub strings: HashMap<&'static str, String>,
    /// The destroy-pending flag (+0x2BD), set by `DestroyObject` (0x00696A60) with its event 0xB in the queue ([`destroy`](crate::world::destroy)).
    pub destroy_pending: bool,
    /// Its model as the app's performer last posed it, for every object posed: what the presentation reports back for the
    /// rules to read (where a hook is, how the model is turned; [`crate::world::state::posed`]).
    pub posed: crate::world::state::posed::Posed,
    /// A creature's own fields (`CCCreature`'s): its threat table, cooldowns, perception list, tactics and heartbeat
    /// (combat.rs, party.rs). Some exactly for an object made as a creature; read it through [`Self::creature_data`] or
    /// `World::creature`.
    pub creature: Option<crate::game::combat::CreatureData>,
    /// An item's own values (items.rs); none for any other object.
    pub item: Option<crate::game::items::ItemData>,
    /// A creature's equipped items by slot (`INVENTORY_SLOT_*`): its active weapon set's.
    pub equipped: std::collections::BTreeMap<i32, u32>,
    /// The weapons of its weapon sets not active, by (set, slot).
    pub weapon_sets: std::collections::BTreeMap<(i32, i32), u32>,
    /// What it holds and has not equipped: a creature's backpack, a placeable's or a store's
    /// contents, in the order they came. A member of the party pool has none of its own: its backpack is
    /// the party object's (`World::pack_of`); read and write it through `World::backpack` and
    /// `Functions::put_in`.
    pub inventory: Vec<u32>,
    /// The recipes its `Inventory` has learnt (+0x38), in the order learnt, none twice: a creature's own, the party
    /// object's the party's (`CCParty+0x20C`, the one crafting uses: [`crate::world::World::party_recipes`]). An object
    /// with no `Inventory` has none.
    pub recipes: Vec<i32>,
    /// A projectile's own values (effects.rs); none for any other object.
    pub projectile: Option<crate::game::effects::projectiles::Projectile>,
    /// A store's own values (store.rs); none for any other object.
    pub store: Option<crate::game::store::Store>,
    /// An area of effect's own values (aoe.rs); none for any other object.
    pub aoe: Option<crate::game::combat::aoe::AoeData>,
    /// A placeable's state machine ([`crate::world::objects::placeable`]); none for any other object.
    pub placeable: Option<crate::world::objects::placeable::Placeable>,
    /// A trigger's own fields ([`crate::world::objects::trigger`]); none for any other object.
    pub trigger: Option<crate::world::objects::trigger::Trigger>,
    /// A sound object's own flags ([`crate::world::objects::sound`]); none for any other object.
    pub sound: Option<crate::world::objects::sound::Sound>,
    /// A waypoint's own fields ([`crate::world::objects::waypoint`]); none for any other object.
    pub waypoint: Option<crate::world::objects::waypoint::Waypoint>,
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
    /// Its AI level and the script's pin on it.
    pub ai_level: AiLevel,
    /// How it is set down.
    pub placement: Placement,
    /// Its name (`CCObject` +0xD4, a `LocString`): what its template's LocName, SetLocName or SetName gave it.
    pub name: TlkString,
    /// Its purse and its backpack's size, where its items are kept in an `Inventory` or an `ItemRepository`.
    pub purse: Purse,
    /// Its own conversation.
    pub dialog: Dialog,
    /// The keys a write by name was refused, because a record owns them ([`Object::insert_state`]), for the host's log;
    /// it goes with the state kept by name.
    pub refused: Vec<&'static str>,
}

/// A talk-table string as the exe's `LocString` holds it: the talk table's strref (the dword at +4, -1 none) and a text
/// given in place of it (the wstring at +8), each set or cleared on its own (`ForScript_SetLocName` 0x00699F80 sets both,
/// SetName 0x0066BA00 the text, SetLocName 0x00664440 the strref). A reader takes the text where there is one, else the
/// strref's string. Made with neither.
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
}

// `CCObject`'s records, each a concern of the fields `CCObject::CCObject` (0x00699670) makes: EBX is 0 from 0x006996B4 and
// EAX -1 from 0x00699AFA, so a field stored from EBX is made 0 or off and one from EAX -1.

/// Who an object sides with (`CCObject`): its group and team, a reaction set over its group's, and the last object hostile
/// to it, read together by the hostility rules (`AIMaster::IsCreatureHostileToGroup` 0x0064B9E0, `IsObjectHostile`
/// 0x0064B900) and the team lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allegiance {
    /// Its group (+0x3C0): -1 as made (0x00699B3A); SetGroupId and the instance's GroupId write it.
    pub group: i32,
    /// Its team (+0x3C4): the -1 at 0x00B0D948 as made (0x00699B45), [`crate::world::area_objects::NO_TEAM`]; SetTeamId
    /// and the template's and instance's TeamId write it.
    pub team: i32,
    /// Its original team (+0x3C8), which a pooled creature's reset copies back into its team (0x006AB9FB): the -1 at
    /// 0x00B0D948 as made (0x00699B53), and the TeamId a template's or an instance's read gives, which
    /// `CCObject::ReadFields` (0x0069AAD0) writes into both teams (0x0069B154, 0x0069B15A). SetTeamId and the save's load
    /// write the current team alone.
    pub original_team: i32,
    /// SetReactionOverride's int (+0x3BC) while its set flag (+0x3B8) is on, hostile only for 1: both 0 as made
    /// (0x00699B2E, 0x00699B34), none; ResetReaction clears the flag.
    pub reaction_override: Option<i32>,
    /// The last object hostile to it (+0x3B4): OBJECT_INVALID as made (0x00699B16), none.
    pub last_hostile_actor: Option<u32>,
}

impl Default for Allegiance {
    fn default() -> Self {
        Self {
            group: -1,
            team: crate::world::area_objects::NO_TEAM,
            original_team: crate::world::area_objects::NO_TEAM,
            reaction_override: None,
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
    // GroupOverridden and GroupForceHsti read as one state, the instance's reader's code.
    reaction_override: MaybeInt;
    last_hostile_actor: Object, template "LastHostileActor" U32;
} }

/// Whether an object can be hurt (`CCObject`): its plot byte and its immortal word, read together by the damage and death
/// rules.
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

/// Whether the area map marks an object as one with a plot to give (`CCObject`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapMarker {
    /// The plot giver byte (+0x25A): off as made (0x006998E8); SetPlotGiver and the template's IsPlotGiver write it.
    pub plot_giver: bool,
}

crate::record! { MapMarker {
    plot_giver: Flag;
} }

impl Object {
    /// `CCObject::SetPlotGiver` (0x0074E6A0, slot 98 of a creature and a placeable; `CCObject`'s own slot does nothing):
    /// the plot-giver byte (+0x25A). The journal's list of plot givers and the overhead icon, which the exe tells when the
    /// byte changes, are drawn from the byte here.
    pub fn set_plot_giver(&mut self, giver: bool) {
        if matches!(self.kind, ObjectType::Creature | ObjectType::Placeable) {
            self.map_marker.plot_giver = giver;
        }
    }
}

/// An object's AI level and a script's pin on it (`CCObject`): which of `AIMaster`'s level lists it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiLevel {
    /// The level (+0x2B0): -1 as made (0x00699B0A). A placeable, a trigger and an area of effect are given 0 by their own
    /// constructors (`AIMaster::SetAILevel(this, 0)`), as the world makes them.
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

/// An object's first entry into an area, the one flag a creature, a placeable and a trigger each hold (`CCCreature` +0xC54,
/// `CCPlaceable` +0x6D0, `CCTrigger` +0x500) and their add-to-area reads ([`World::add_to_area`]): no other class has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lifecycle {
    /// Whether it has entered an area or was restored from a save (its class's `LoadFromStruct`, vtable +0x88, sets it),
    /// after which it is sent no SPAWN: 0 as each class makes it (0x006B4551, 0x0074ECB0, 0x0079B1F9).
    pub spawned: bool,
}

crate::record! { Lifecycle {
    spawned: Flag;
} }

/// An item holder's purse and its backpack's size (the `Inventory`'s money, +0x28, and its backpack's `ListItemLocation`):
/// a creature's own, the party's for a member of the pool ([`World::pack_of`]), a placeable's or a store's.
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
    /// `CResRef::CopyLowered` at 0x0069B21F) or a creature's `DialogResRef` (`CCCreature::ReadFields` 0x006C06F0, the copy
    /// at 0x006C0B87), then an area instance's `Conversation` over it. No save writes it (`CCObject::SaveToStruct`
    /// 0x00697EE0, `CCCreature::SaveToStruct` 0x006B2470, `CCPlaceable::SaveToStruct` 0x0074D600 have no +0x3D8): a loaded
    /// object has its template's.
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
    /// The object's records, each by its name and as its fields' view ([`record::view`]): what the remote control prints.
    pub fn records(&self) -> Vec<(&'static str, record::Value)> {
        use record::{Value::Record as R, view};
        [
            ("allegiance", R(view(&self.allegiance))),
            ("protection", R(view(&self.protection))),
            ("removal", R(view(&self.removal))),
            ("interaction", R(view(&self.interaction))),
            ("map_marker", R(view(&self.map_marker))),
            ("ai_level", R(view(&self.ai_level))),
            ("placement", R(view(&self.placement))),
            ("scene", R(view(&self.scene))),
            ("name", record::Value::Tlk(self.name.clone())),
            ("purse", R(view(&self.purse))),
            ("dialog", R(view(&self.dialog))),
        ]
        .into_iter()
        .chain(
            self.placeable
                .as_ref()
                .map(|p| ("placeable", record::Value::Record(p.records()))),
        )
        .chain(
            self.creature_data()
                .map(|c| ("creature", record::Value::Record(c.records()))),
        )
        .chain(
            self.trigger
                .as_ref()
                .map(|t| ("trigger", record::Value::Record(t.records()))),
        )
        .chain(self.sound.as_ref().map(|s| ("sound", R(view(s)))))
        .chain(
            self.waypoint
                .as_ref()
                .map(|w| ("waypoint", record::Value::Record(w.records()))),
        )
        .collect()
    }

    /// The first-entry record of an object whose class has one: a creature's, a placeable's or a trigger's; none for any
    /// other (their add-to-area, slot +0xF8, is the class's own: `CCCreature::SetLocation` 0x006B6BC0,
    /// `CCPlaceable::SetLocation` 0x00750B10, `CCTrigger::SetLocation` 0x0079B6B0).
    pub fn lifecycle(&self) -> Option<&Lifecycle> {
        match self.kind {
            ObjectType::Creature => self.creature_data().map(|c| &c.lifecycle),
            ObjectType::Placeable => self.placeable.as_ref().map(|p| &p.lifecycle),
            ObjectType::Trigger => self.trigger.as_ref().map(|t| &t.lifecycle),
            _ => None,
        }
    }

    /// A creature's own fields, where the object is one (`CCCreature`'s); none for any other class.
    pub fn creature_data(&self) -> Option<&crate::game::combat::CreatureData> {
        self.creature.as_ref()
    }

    /// [`Self::creature_data`], to change it.
    pub fn creature_data_mut(&mut self) -> Option<&mut crate::game::combat::CreatureData> {
        self.creature.as_mut()
    }

    /// [`Self::lifecycle`], to change it.
    pub fn lifecycle_mut(&mut self) -> Option<&mut Lifecycle> {
        match self.kind {
            ObjectType::Creature => self.creature_data_mut().map(|c| &mut c.lifecycle),
            ObjectType::Placeable => self.placeable.as_mut().map(|p| &mut p.lifecycle),
            ObjectType::Trigger => self.trigger.as_mut().map(|t| &mut t.lifecycle),
            _ => None,
        }
    }

    /// One field of the object's records stored by its path, `record.field` ([`record::set`]): the remote control's
    /// setter, and the lists that still name an object's fields by a string (a template's, an area instance's, a save's),
    /// whose walk family 5's declarations take over. False, with nothing stored, for a path no record of the object has.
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
            "ai_level" => record::set(&mut self.ai_level, rest, value),
            "placement" => record::set(&mut self.placement, rest, value),
            "scene" => record::set(&mut self.scene, rest, value),
            "name" => self.name.set(rest, value),
            "purse" => record::set(&mut self.purse, rest, value),
            "dialog" => record::set(&mut self.dialog, rest, value),
            // A creature's records: nothing for an object that is not one, as `GetCreatureById` answers for it.
            "creature" => self.creature_data_mut().is_some_and(|c| c.set_field(rest, value)),
            // A placeable's records: nothing for an object that is not one, as `GetPlaceableById` answers for it.
            "placeable" => self.placeable.as_mut().is_some_and(|p| p.set_field(rest, value)),
            // A trigger's records: nothing for an object that is not one.
            "trigger" => self.trigger.as_mut().is_some_and(|t| t.set_field(rest, value)),
            // A sound object's flags: nothing for an object that is not one.
            "sound" => self.sound.as_mut().is_some_and(|s| record::set(s, rest, value)),
            // A waypoint's records: nothing for an object that is not one.
            "waypoint" => self.waypoint.as_mut().is_some_and(|w| w.set_field(rest, value)),
            _ => false,
        }
    }

    /// The value of a field of the object's records by its path, as [`Self::set_field`] names it; none for a path no
    /// record of the object has.
    pub fn field(&self, path: &str) -> Option<record::Value> {
        let (name, rest) = path.split_once('.')?;
        match name {
            "allegiance" => record::get(&self.allegiance, rest),
            "protection" => record::get(&self.protection, rest),
            "removal" => record::get(&self.removal, rest),
            "interaction" => record::get(&self.interaction, rest),
            "map_marker" => record::get(&self.map_marker, rest),
            "ai_level" => record::get(&self.ai_level, rest),
            "placement" => record::get(&self.placement, rest),
            "scene" => record::get(&self.scene, rest),
            "name" => self.name.get(rest),
            "purse" => record::get(&self.purse, rest),
            "dialog" => record::get(&self.dialog, rest),
            "creature" => self.creature_data()?.field(rest),
            "placeable" => self.placeable.as_ref()?.field(rest),
            "trigger" => self.trigger.as_ref()?.field(rest),
            "sound" => record::get(self.sound.as_ref()?, rest),
            "waypoint" => self.waypoint.as_ref()?.field(rest),
            _ => None,
        }
    }

    /// One entry of a list that names an object's state by a string (a template's, an area instance's, a save's, a
    /// host's) stored: in the record that has the path ([`Self::set_field`]), else in the state kept by name.
    pub fn set_word(&mut self, key: &'static str, value: i32) {
        // A record's path (`placeable.lock.pick_lock`) that the object's class lacks stores nothing, as that class's own
        // getter answers for another class; only a bare name is kept by name.
        if !self.set_field(key, record::Value::Int(value)) && !key.contains('.') {
            self.insert_state(key, value);
        }
    }

    /// The one writer of the state kept by name (`state`): the key's value stored, the one it held answered. A key a record
    /// of the object now owns (a field's name or path, or a record's name: [`Self::record_owning`]) is refused, the write
    /// lost to nothing silently: in a debug build and the tests it panics naming the key and the field; in a release build
    /// it stores nothing and is noted for the host's log ([`World::take_notes`]). This guard is temporary by construction:
    /// it goes with the map when family 3a's condition is met (no state kept by name on an object).
    pub fn insert_state(&mut self, key: &'static str, value: i32) -> Option<i32> {
        if self.refuse(key) {
            return None;
        }
        self.state.insert(key, value)
    }

    /// The one writer of the text kept by name (`strings`), refusing a key a record owns as [`Self::insert_state`] does
    /// (the name is the object's [`TlkString`]).
    pub fn insert_string(&mut self, key: &'static str, value: String) -> Option<String> {
        if self.refuse(key) {
            return None;
        }
        self.strings.insert(key, value)
    }

    /// The record and field that own `key`, where a record of the object declares it: a path (`allegiance.group`), a
    /// field's own name (`group`) or a record's name (`ai_level`, `name`). Read from the records' declarations
    /// ([`record::Record::FIELDS`]).
    pub fn record_owning(key: &str) -> Option<(&'static str, &'static str)> {
        fn find<R: record::Record>(record: &'static str, key: &str) -> Option<(&'static str, &'static str)> {
            let field = key
                .strip_prefix(record)
                .and_then(|k| k.strip_prefix('.'))
                .unwrap_or(key);
            if key == record {
                return Some((record, ""));
            }
            R::FIELDS.iter().find(|f| f.name == field).map(|f| (record, f.name))
        }
        find::<Allegiance>("allegiance", key)
            .or_else(|| find::<Protection>("protection", key))
            .or_else(|| find::<Removal>("removal", key))
            .or_else(|| find::<Interaction>("interaction", key))
            .or_else(|| find::<MapMarker>("map_marker", key))
            .or_else(|| find::<AiLevel>("ai_level", key))
            .or_else(|| find::<Placement>("placement", key))
            .or_else(|| find::<crate::world::objects::scene::Scene>("scene", key))
            .or_else(|| find::<Purse>("purse", key))
            .or_else(|| find::<crate::world::objects::sound::Sound>("sound", key))
            .or_else(|| {
                ["name", "name.strref", "name.text"]
                    .contains(&key)
                    .then_some(("name", ""))
            })
    }

    /// Whether a write of `key` by name is refused (see [`Self::insert_state`]).
    fn refuse(&mut self, key: &'static str) -> bool {
        // A placeable's, a creature's and a trigger's own records own their fields' names on an object of the class alone (another
        // class may keep a key of that name until its own records come).
        let placeable = key
            .strip_prefix("placeable.")
            .or((self.kind == ObjectType::Placeable).then_some(key));
        let creature = key
            .strip_prefix("creature.")
            .or((self.kind == ObjectType::Creature).then_some(key));
        let trigger = key
            .strip_prefix("trigger.")
            .or((self.kind == ObjectType::Trigger).then_some(key));
        let waypoint = key
            .strip_prefix("waypoint.")
            .or((self.kind == ObjectType::Waypoint).then_some(key));
        let owner = Self::record_owning(key)
            .or_else(|| placeable.and_then(crate::world::objects::placeable::Placeable::owns))
            .or_else(|| creature.and_then(crate::game::combat::CreatureData::owns))
            .or_else(|| trigger.and_then(crate::world::objects::trigger::Trigger::owns))
            .or_else(|| waypoint.and_then(crate::world::objects::waypoint::Waypoint::owns));
        let Some((record, field)) = owner else {
            return false;
        };
        if cfg!(debug_assertions) {
            panic!("the state key {key:?} is the record field {record}.{field}: write the field");
        }
        self.refused.push(key);
        true
    }

    /// An entry of a list as [`Self::set_word`] stores it: a record's field as its word ([`record::Value::word`]), else the
    /// state kept by name; none for a name neither has.
    pub fn word(&self, key: &str) -> Option<i32> {
        match self.field(key) {
            Some(v) => v.word(),
            None => self.state.get(key).copied(),
        }
    }

    /// `CAppearance::SetGore` (0x00747C40): a creature's gore, within 0 and 1, a NaN stored as 1.0 (its compare is unordered,
    /// 0x0065D6AD). The script's `SetCreatureGoreLevel` and a cut's SetGore action and its reset go through it; anything but a
    /// creature has no appearance to take it.
    pub fn set_gore(&mut self, gore: f32) {
        if self.kind == ObjectType::Creature {
            self.gore = if gore.is_nan() { 1.0 } else { gore.clamp(0.0, 1.0) };
        }
    }

    /// `CCObject::GetUnavailableLevels` (0x00695240): its model's unavailable levels (the holder's slot 0x60,
    /// `CCObject::GetAnimation` 0x0069A000, answering the model, 0x00695250) as `AnimBase::UnavailableLevels` (0x00A5CB10)
    /// answers them, level 1 always set.
    ///
    /// Left: the 0 it answers an object with no model (0x0069525A). Its one caller is `SaveLodState` (0x006952A0), whose one
    /// caller is `Conversation::BindLookAt` (0x007F2460), and that cannot bind a placeable with no model ([`Placeable::no_model`](crate::world::objects::placeable::Placeable::no_model)): for
    /// the object its slot 0x24 (`AsPlaceable`) answers it reads through `CCObject::GetModelObject` (0x006958D0), null
    /// without a model, with no test (0x007F26A5..0x007F26AC). Any other kind without a model has no levels that anything
    /// reads, and `SetUnavailableLevels` (0x00695220) stores none for it.
    pub fn get_unavailable_levels(&self) -> u8 {
        self.unavailable_levels | LEVEL_1_UNAVAILABLE
    }

    /// `CCObject::SaveLodState` (0x006952A0), called by `Conversation::BindLookAt` (0x007F24C9): the unavailable levels as
    /// [`Object::get_unavailable_levels`] answers them (CALL 0x00695240 at 0x006952A3), kept at +0x424 (0x006952AB), and
    /// `model_level`, what its slot 0x64 answers (`GetModelLodLevel` 0x00695DE0 at 0x006952B6,
    /// [`World::get_model_lod_level`]), kept at +0x428 (0x006952B8).
    pub fn save_lod_state(&mut self, model_level: i32) {
        self.saved_unavailable_levels = self.get_unavailable_levels();
        self.saved_model_level = model_level;
    }

    /// The object's own part of `CCObject::RestoreLodState` (0x006952C0, whole in [`World::restore_lod_state`]): the kept
    /// levels set back (`SetUnavailableLevels` at 0x006952CA), +0x424 cleared to 0 (0x006952E2) and +0x428 to
    /// [`NO_MODEL_LEVEL`] (0x006952EC). Answers the model level that was kept (+0x428, read at 0x006952D1), which the
    /// function hands to slot 0x144.
    pub fn restore_lod_state(&mut self) -> i32 {
        let model_level = self.saved_model_level;
        self.unavailable_levels = self.saved_unavailable_levels;
        self.saved_unavailable_levels = 0;
        self.saved_model_level = NO_MODEL_LEVEL;
        model_level
    }

    /// `EC::Cutscene::Actor::ForceModelLevel` (0x007CD160) on the model `GetEntity` (0x007CF410) gives, here the bound creature's:
    /// every level but the actor's `lod` made unavailable (`SetUnavailableLevels`, 0x00A5CAE0). Its slot 0x44 call with the
    /// lod (the band's choice, 0x00A5D5D0, given the lod as a band) is the next band pass's choice in Paragon.
    pub fn force_model_level(&mut self, lod: i32) {
        self.unavailable_levels = forced_unavailable_levels(lod);
    }

    /// Its facing, the engine angle in degrees (-180 to 180, 0 along +y, counter-clockwise): the orientation's yaw alone,
    /// `Vector::ToAngle` (0x004EE570) atan2(-x, y), which ignores z and length, as the model's turn takes it (slot +0x80,
    /// 0x00A5CBE0) and `GetFacing` (0x00655090) reads it.
    pub fn facing(&self) -> f32 {
        self.orientation.to_angle()
    }

    /// Faced along the engine angle `facing` (degrees) on the ground: `CCObject::SetFacing(float)` (0x00699EB0) writes
    /// (-sin a, cos a, 0) (`Vector::FromAngle` 0x004EAE30), horizontal and unit, as the movement, the root motion and a
    /// placeable's turn do.
    pub fn set_facing(&mut self, facing: f32) {
        self.orientation = Vec3::from_angle(facing);
    }

    /// Placed as a loader places it (`CCObject::LoadPlacementFromStruct` 0x00697B50, `ReadFields` 0x0069AC75, `LoadFromStruct`
    /// 0x00698F84): the file's quaternion kept (+0x140) and its Y axis the orientation vector (`Quaternion::GetYAxis`
    /// 0x004CBD30 into `SetOrientation`).
    pub fn load_rotation(&mut self, q: crate::math::Quat) {
        self.rotation = q;
        self.orientation = q.y_axis();
    }

    /// The engine angle, in degrees, of a creature a save holds with the quaternion `q`: the loader takes the quaternion
    /// as it is, with no normalizing, and makes its Y axis the orientation vector (`CCObject::LoadFromStruct` 0x00698ED0:
    /// `Quaternion::GetYAxis` at 0x00698F7C into `SetOrientation` at 0x00698F84), and a creature's model is made level and
    /// turned to that vector's `ToAngle` (`CCCreature::OnModelLoaded` 0x006C04C0 at 0x006C0531).
    pub fn loaded_facing(q: crate::math::Quat) -> f32 {
        q.y_axis().to_angle()
    }

    /// The quaternion a save writes for it, field 5 (`CCObject::SaveToStruct` 0x00697EE0, 0x00697F34 to 0x00697FAD): its model's
    /// (`AnimBase::GetOrientation` 0x00A5CD00) where it has one, else `FromYawPitchRoll(ToAngle(+0x130), Elevation(+0x130), 0)`
    /// (0x00697F5E to 0x00697F81), so a trigger's or a waypoint's tilt is kept and its roll lost.
    ///
    /// A model takes only the yaw of +0x130, keeping its own pitch and roll (each `SetOrientation`'s slot +0x80, a creature's
    /// 0x006A0190 reaching `CCObject::OnOrientationChanged` 0x006955C0, `AnimBase::SetFacingFromDirection` 0x00A5CBE0 with its elevation flag
    /// off, the flag being the type byte +0x14 equal to 0x12, a visual effect's, at 0x006955D4; then the WorldOrientationY
    /// attribute, +0xA8's slot 0x54, is given `ToAngle(+0x130)`): a creature's model is made level and given the vector so (`CCCreature::OnModelLoaded` 0x006C04C0 at 0x006C0531,
    /// `BuildModel` 0x006BDC70 at 0x006BDD1F), so it writes the yaw alone and a tilted +0x130 loses its tilt; a placeable's model is made with +0x140
    /// (`OnModelReady` 0x00751FB0 at 0x00752015), so it writes the file's quaternion until it is turned, then that pitch and roll under the
    /// new yaw. The model is not kept here: a placeable whose vector is still its loaded quaternion's Y axis has not been
    /// turned since, which is what the save can see (a turn to the very same vector gives back the same quaternion to a
    /// rounding). Whether the holder answers an object (the `CALL EAX` of slot 0x60 at 0x00697F4A, `CCObject::GetAnimation` 0x0069A000, the pointer the model's load stores) is the model's being made: a placeable whose appearance has no model (an empty ModelName, a body bag) never has one, which the host marks on the placeable
    /// ([`Placeable::no_model`](crate::world::objects::placeable::Placeable::no_model)) and which is saved as any object without a model; one that has is saved after its area's load, in the explore mode, with its model (the orientation enters at 0x00752015, when `OnModelReady`'s callback says it loaded).
    pub fn saved_rotation(&self) -> crate::math::Quat {
        use crate::math::Quat;
        let v = self.orientation;
        let yaw = v.to_angle();
        match self.kind {
            ObjectType::Creature => Quat::from_yaw_pitch_roll(yaw, 0.0, 0.0),
            ObjectType::Placeable if self.placeable.as_ref().is_some_and(|p| p.no_model) => {
                Quat::from_yaw_pitch_roll(yaw, v.elevation(), 0.0)
            }
            ObjectType::Placeable if self.rotation.y_axis() == v => self.rotation,
            ObjectType::Placeable => {
                let model = self.rotation;
                Quat::from_yaw_pitch_roll(yaw, model.pitch(), model.roll())
            }
            _ => Quat::from_yaw_pitch_roll(yaw, v.elevation(), 0.0),
        }
    }

    /// Its activity as a load gives it: one loaded inactive is out of the scene at once (`SetActive(0)` at load is
    /// `SetVisible(0)` in the loading mode, which does not fade).
    pub fn set_loaded_active(&mut self, active: bool) {
        self.active = active;
        if !active {
            // The list's entry goes with the next frame's fade pass (`tick_scene`), which sees the two differ.
            let (listed, always_visible) = (self.scene.listed(), self.scene.always_visible);
            self.scene = crate::world::objects::scene::Scene::gone();
            self.scene.set_listed(listed);
            self.scene.always_visible = always_visible;
        }
    }

    /// Whether a destroy event destroys it (+0x2BC): as `SetDestroyable` or the host (the
    /// template's IsDestroyable) set it, else TRUE, `CCObject`'s constructor's (0x00699AFD); never
    /// the module, an area, the party, a world map or a pin, which are not `CCObject`s.
    pub fn destroyable(&self) -> bool {
        self.kind.is_object() && self.removal.destroyable
    }
}

impl World {
    /// A made object put as `CCObject`'s constructor leaves it (0x00699670): the visible byte (+0x1AC) clear (0x00699841), so
    /// out of the scene, and the registered byte (+0x431) clear (0x006999CE), so not on `ClientAIMaster`'s id list. Its first
    /// `SetVisible(1)` (0x0069A950) lists it (`AddObject` 0x00649BE0 at 0x0069A9A6), behind what was shown before it
    /// ([`Self::track_visible`]).
    pub(crate) fn make_unshown(&mut self, id: u32) {
        let Some(o) = self.objects.get_mut(&id) else { return };
        o.scene = crate::world::objects::scene::Scene::gone();
        self.visible_order.retain(|&v| v != id);
    }

    /// An object's area as the script's GetArea (0x00655000) answers it: the object found by `GetObjectById`, and its own
    /// stored area dword (`MOV ESI, [EAX+0x254]` at 0x00655048, reached by the `JNZ` at 0x00655046 for command 0xDF), read directly and for an item too, with no call to the
    /// holder. OBJECT_INVALID for an id `GetObjectById` does not find (an area, the module, the party, a world map, a pin).
    pub fn area_of(&self, id: u32) -> u32 {
        self.object(id).map_or(OBJECT_INVALID, |o| o.area)
    }

    /// `CCObject::Area` (0x00695180): the area an object is in. Its slot 0xA0 (`CCObject::GetArea` 0x00695CD0, called at
    /// 0x00695188) finds the game object its area id (+0x254) names and asks that object's slot 8, which answers 0 for
    /// any object that is not an area (`Stub::ReturnZero` 0x004137B0); the area found answers its own slot 8 (0x00695195).
    /// None where the object is gone, its area id names nothing, or names an object that is not an area (`JZ` at
    /// 0x0069518C to `XOR EAX, EAX` at 0x00695197). The area's slot 8 gives the exe's inner area (+0xE8); Paragon's area
    /// is one object named by its id, so the id is the answer. GetArea's test of the game object array (0x00695CE5) has
    /// no case here: a `World` always holds its objects.
    pub fn area(&self, id: u32) -> Option<u32> {
        let area = self.get(id)?.area;
        self.get(area).filter(|a| a.kind == ObjectType::Area).map(|_| area)
    }

    /// An object's place or facing set by a script: kept for the host (`placed`).
    pub(crate) fn place(&mut self, object: u32) {
        if self.objects.contains_key(&object) && !self.placed.contains(&object) {
            self.placed.push(object);
        }
        // CCObject::SetLocation (0x00696F90) runs UpdateAILevel.
        crate::ai::ai_level::update_ai_level(self, object);
        crate::world::objects::placeables::update_ai_level(self, object); // slot 0x154, 0x00697042
    }

    /// `CCObject::SetEventEnabled` (0x00698C00, EnablevEvent's body): the event type is put in the object's switched-off set
    /// (+0x28C, a set insert, 0x00600E40) when `enable` is false and taken out of it (0x006010C0) when true; no range check
    /// on the type, nothing for an object that is not there. The set starts empty, so every event passes until a script
    /// switches one off ([`Object::disabled_events`], read at each delivery by `CCObject::HandleEvent`'s gate 0x00698490).
    pub fn set_event_enabled(&mut self, object: u32, kind: i32, enable: bool) {
        if let Some(o) = self.get_mut(object) {
            if enable {
                o.disabled_events.remove(&kind);
            } else {
                o.disabled_events.insert(kind);
            }
        }
    }

    /// An object listens to another's events of a type (RegisterEventListener): appended, with no
    /// check for one already there, so registering twice hears twice (0x0069B270, DAOLib
    /// dev/script_commands/events.md). The exe keeps one record per type in the target (`FindEventEntry` 0x00697350, sorted
    /// by type) with the listeners' ids in order; one list of (target, listener, type) in registration order is the same
    /// delivery order.
    pub fn listen(&mut self, target: u32, listener: u32, kind: i32) {
        self.listeners.push((target, listener, kind));
    }

    /// Every registration of the listener for the type taken off (`CCObject::UnregisterEventListener` 0x006983A0: the type's
    /// record found by `FindEventEntry` 0x00697350 and every copy of the id removed from it; no record or no such listener
    /// does nothing, and an emptied record stays, which a flat list does not need).
    pub fn unlisten(&mut self, target: u32, listener: u32, kind: i32) {
        self.listeners.retain(|l| *l != (target, listener, kind));
    }

    /// Who listens to a target's events of a type.
    pub fn listeners_of(&self, target: u32, kind: i32) -> Vec<u32> {
        self.listeners
            .iter()
            .filter(|(t, _, k)| *t == target && *k == kind)
            .map(|(_, l, _)| *l)
            .collect()
    }
}

impl Object {
    /// Whether it is active as the exe's test answers (0x00699FA0: +0x2C5 set and +0x421 clear,
    /// dev/PARTY.md): active and no deactivation pending. `GetObjectActive` and the searches'
    /// filter (0x0067FEC0) ask it.
    pub fn is_active(&self) -> bool {
        self.active && !self.deactivating
    }
}

/// An object's activity set while the game runs: the byte's write of `CCObject::SetActive` (0x00698CD0; `CMP` at 0x00698CFC,
/// `MOV` at 0x00698D02), and a change handed to the host's pictures (`Pictures::activity`). Whether it changed. The whole
/// function is [`World::set_active`].
pub fn set_object_active(world: &mut World, id: u32, active: bool) -> bool {
    let Some(o) = world.objects.get_mut(&id) else {
        return false;
    };
    let changed = o.active != active;
    o.active = active;
    if changed {
        world.pictures.activity.push((id, active));
    }
    changed
}

/// The world's objects as a load and a save meet them: a placeable's saved roll, a creature's gore.
#[cfg(test)]
mod object_rule_tests {
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::world::state::object::ObjectType;

    /// `CAppearance::SetGore` (0x00747C40) belongs to a creature's appearance. Anything but a creature has none and takes no gore,
    /// so its gore stays 0.
    #[test]
    fn appearance_set_gore_0x00747c40_a_non_creature_takes_none() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().set_gore(1.0);
        assert_eq!(w.get(p).unwrap().gore, 0.0, "a placeable has no appearance to take it");
    }

    /// If a write by name names a key a record of the object owns (a field's path or name, or a record's name), then the
    /// object shall refuse it, in a debug build and the tests by a panic; a key no record owns is stored. The guard goes
    /// with the state kept by name.
    #[test]
    fn a_write_by_name_of_a_records_key_is_refused() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        assert_eq!(o.insert_state("humanoid", 3), None);
        assert_eq!(o.state.get("humanoid"), Some(&3));
        let owned = [
            "group",
            "allegiance.team",
            "ai_level",
            "level",
            "plot",
            "always_visible",
            "name.strref",
            "rank",
            "creature.profile.rank",
            "money",
        ];
        for key in owned {
            let mut x = o.clone();
            let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || x.insert_state(key, 1)));
            assert!(refused.is_err(), "{key}");
        }
        let mut x = o.clone();
        let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            x.insert_string("name", "Rex".into())
        }));
        assert!(refused.is_err(), "the name");
        assert_eq!(
            crate::world::state::object::Object::record_owning("allegiance.group"),
            Some(("allegiance", "group"))
        );
        assert_eq!(crate::world::state::object::Object::record_owning("humanoid"), None);
    }

    /// A creature's gore after `CAppearance::SetGore` (0x00747C40) is given `gore`.
    fn gore_after(gore: f32) -> f32 {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().set_gore(gore);
        w.get(c).unwrap().gore
    }

    /// `CAppearance::SetGore` (0x00747C40): a gore within 0 and 1 is kept as given (0x00747C93), and -0.0 stays -0.0: it compares
    /// equal to 0.0 at 0x00747C61, so it is never replaced.
    #[test]
    fn appearance_set_gore_0x00747c40_keeps_a_gore_within_0_and_1() {
        assert_eq!([0.0, 0.25, 0.5, 0.999].map(gore_after), [0.0, 0.25, 0.5, 0.999]);
        let neg_zero = gore_after(-0.0);
        assert_eq!(neg_zero, 0.0);
        assert!(neg_zero.is_sign_negative());
    }

    /// `CAppearance::SetGore` (0x00747C40): a gore of 1 or more is stored as 1.0 (the `JP` at 0x00747C4D, the store at 0x00747C89).
    #[test]
    fn appearance_set_gore_0x00747c40_makes_1_and_above_1() {
        assert_eq!([1.0, 1.5, 2.0, f32::INFINITY].map(gore_after), [1.0; 4]);
    }

    /// `CAppearance::SetGore` (0x00747C40): a gore below 0 is stored as 0.0 (the FLDZ at 0x00747C72).
    #[test]
    fn appearance_set_gore_0x00747c40_makes_below_0_zero() {
        assert_eq!([-0.001, -1.0, f32::NEG_INFINITY].map(gore_after), [0.0; 3]);
    }

    /// `CAppearance::SetGore` (0x00747C40): a NaN is stored as 1.0. Its unordered compare with 1 takes the `JP` at 0x00747C4D
    /// and fails the `JNP` at 0x00747C85.
    #[test]
    fn appearance_set_gore_0x00747c40_makes_a_nan_1() {
        assert_eq!(gore_after(f32::NAN), 1.0);
    }
}
