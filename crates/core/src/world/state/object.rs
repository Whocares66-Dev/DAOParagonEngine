//! `CCObject`, the base of every placed object: [`Object`], its kinds, and the methods asked of one object.

use crate::game::commands::CommandData;
use crate::game::commands::Location;
use crate::math::Vec3;
use crate::rendering::model_lod_level::LEVEL_1_UNAVAILABLE;
use crate::rendering::model_lod_level::NO_MODEL_LEVEL;
use crate::rendering::model_lod_level::forced_unavailable_levels;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::script_variables::Locals;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::hash::Hash;

/// The state key of a creature's active weapon set (`SwitchWeaponSet`'s; the combat data's equipment set).
pub(crate) const WEAPON_SET: &str = "weapon_set";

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
    /// The current command whose sub-actions are all done, and the step that finished them: its id and `World::step`
    /// then. The exe's command has no sub-action left (its record's +0x14 is 0) and stays current until the head of the
    /// object's next `StepCommands` (0x0073D320) ends it with `ClearCurrentCommand(1, 1, 1, 0)`, unless a clear (a
    /// handler's, an event's) takes it first (`World::complete`, `events::end_finished_command`). A mark for another
    /// id than the current command's is stale and means nothing.
    pub finished: Option<(u64, u64)>,
    /// The id of the Sheathing command under way whose first sub-action, the wait (36), is still running: its start
    /// (`Commands::SheathingStart` 0x007429F0) adds the wait with byte +4 0 (`PUSH 0` at 0x00742A5C), then the draw or
    /// sheathe (48) with byte +4 1 (`PUSH 0x1` at 0x00742A99), so the command gives way to a soft clear only while it waits
    /// (`ClearCurrentCommand` 0x0073C77F reads the front sub-action's byte). A mark for another id is stale.
    pub sheathing_wait: Option<u64>,
    /// Its place in the tag index's order (`World::by_tag`): the world's registration count when
    /// it was added or last given a tag, the newest first among equal tags.
    pub registered: u64,
    /// The order it joined its area in: the world's join count when it was added or last put in another area
    /// (`CCArea::AddToMobileObjectList` 0x00682420 pushes a creature on the area's +0x680 list where it is not, so the
    /// list is in this order). [`add_to_object_lists`] gives it.
    pub area_joined: u64,
    /// An area's area list, the campaign's group of areas it is built with (`World::by_tag`); empty
    /// for none known and for every other object.
    pub list: String,
    /// The script its events go to (`.ncs` without the extension); empty for none.
    pub script: String,
    pub locals: Locals,
    /// Its commands waiting, and the one under way.
    pub commands: VecDeque<CommandData>,
    pub current: Option<CommandData>,
    /// The saved sub-actions of `current`, put back by a load and not yet taken up by the host: the command resumes from
    /// them, it does not begin (`restore_commands`).
    pub resumed: Option<Vec<crate::game::commands::Subaction>>,
    /// The command it last finished (`GetPreviousCommand`).
    pub previous: Option<CommandData>,
    /// What `SetCommandResult` last set.
    pub command_result: i32,
    /// Its row of apr_base (a creature's appearance), 0 for none.
    pub appearance: i32,
    /// Its LOD class (`CCObject` +0x240, which `LodManager::UpdateObjectBand` 0x00618A90 files its distances under): 2 as
    /// constructed (0x00699AB2, [`LOD_CLASS_CONSTRUCTED`]), 0 once in the party or the non-party followers (`CCParty::Add`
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
    /// Its state by name (group, team, combat state, rank, ...: creature.rs), the template's
    /// where the host gives it.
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
    /// How far from its edge a user stands to use it, metres: `CCObject` +0x3CC, `GetInteractionRadius` 0x006953D0 (the
    /// constructor's 0, `ReadFields` 0x0069AAD0 over the instance's or the template's `InteractRadius`, saved as
    /// `SavegameInteractionRadius` 16262). A placeable's approach adds it to the user's PersonalSpace
    /// ([`crate::ai::pathfinding::grid::WalkGrid::melee_ring_spot`]).
    pub interaction_radius: f32,
    /// The abilities it has, in the order given (abilities.rs: the exe's per-type vectors).
    pub abilities: crate::game::combat::abilities::Abilities,
    /// The event types its script is not sent (EnablevEvent).
    pub disabled_events: std::collections::HashSet<i32>,
    /// The event its script is handling now (`CCObject +0x2A8`, `currentScriptEvent`, which `GetCurrentEvent` 0x00658210 reads
    /// for the object running the script; an area's is +0x3C4, the module's +0x390): `DeliverEventScript` (0x006985F0) sets it
    /// before the script runs (0x00698669) and puts back what it was after (0x00698828), so a script run on another object
    /// reads that object's own, none outside a delivery. Set by [`crate::vm::events::run_event`].
    pub current_event: Option<crate::scripting::events::EventData>,
    /// The effects on it (their ids the game's, effects.rs).
    pub effects: crate::game::effects::EffectList,
    /// Its update timer (`CCObject` +0x2B8; an area's own): the world time of its last update and the step that update
    /// took, which is the time its effects count ([`crate::world::World::update_object_timer`]).
    pub timer: crate::world::state::timer::ObjectTimer,
    /// Its properties (properties.gda's rows) by (property, value type: total, base, current,
    /// modifier), as `SetCreatureProperty` sets them; 0 where never set, a total or a current
    /// never set derived from the others (combat.rs's `property`).
    pub properties: HashMap<(i32, i32), f32>,
    /// Its text fields by name: its name as `SetName` gave it, a placeable's key tag and popup
    /// text (objects.rs), the template's where the host gives them.
    pub strings: HashMap<&'static str, String>,
    /// The destroy-pending flag (+0x2BD), set by `DestroyObject` (0x00696A60) with its event 0xB in the queue ([`destroy`]).
    pub destroy_pending: bool,
    /// Its threat table, cooldowns, perception list, tactics and heartbeat (combat.rs, party.rs).
    pub creature: crate::game::combat::CreatureData,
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
    /// The recipes a creature outside the party pool has taken (its own `Inventory`'s +0x38, `loot::add_item`); the
    /// party's are `World::recipes`. None for any other object.
    pub recipes: Vec<i32>,
    /// A projectile's own values (effects.rs); none for any other object.
    pub projectile: Option<crate::game::effects::projectiles::Projectile>,
    /// A store's own values (store.rs); none for any other object.
    pub store: Option<crate::game::store::StoreData>,
    /// An area of effect's own values (aoe.rs); none for any other object.
    pub aoe: Option<crate::game::combat::aoe::AoeData>,
}

impl Object {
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
    /// caller is `Conversation::BindLookAt` (0x007F2460), and that cannot bind a placeable with no model ([`NO_MODEL`]): for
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
    /// rounding). Whether the holder answers an object (the `CALL EAX` of slot 0x60 at 0x00697F4A, `CCObject::GetAnimation` 0x0069A000, the pointer the model's load stores) is the model's being made: a placeable whose appearance has no model (an empty ModelName, a body bag) never has one, which the host marks with [`NO_MODEL`] and which is saved as any object without a model; one that has is saved after its area's load, in the explore mode, with its model (the orientation enters at 0x00752015, when `OnModelReady`'s callback says it loaded).
    pub fn saved_rotation(&self) -> crate::math::Quat {
        use crate::math::Quat;
        let v = self.orientation;
        let yaw = v.to_angle();
        match self.kind {
            ObjectType::Creature => Quat::from_yaw_pitch_roll(yaw, 0.0, 0.0),
            ObjectType::Placeable if self.state.contains_key(NO_MODEL) => {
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
            let listed = self.scene.listed();
            self.scene = crate::world::objects::scene::Scene::gone();
            self.scene.set_listed(listed);
        }
    }

    /// Whether a destroy event destroys it (+0x2BC): as `SetDestroyable` or the host (the
    /// template's IsDestroyable) set it, else TRUE, `CCObject`'s constructor's (0x00699AFD); never
    /// the module, an area, the party, a world map or a pin, which are not `CCObject`s.
    pub fn destroyable(&self) -> bool {
        self.kind.is_object() && self.state.get("destroyable").is_none_or(|&v| v != 0)
    }
}

/// The state key of a placeable that has no model (its appearance's ModelName is empty), set by the host that draws it.
pub const NO_MODEL: &str = "no_model";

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
/// `MOV` at 0x00698D02), and a change handed to the host's pictures ([`Pictures::activity`]). Whether it changed. The whole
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A caller of `GetObjectById` (0x005D5BE0): GetArea (0x00655000) answers OBJECT_INVALID for a world map and a pin
    /// as for an area, though each is held in an area or the module; a placeable answers its own.
    #[test]
    fn get_area_0x00655000_answers_no_area_for_a_map_or_a_pin() {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let map = w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
        let pin = w.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "pl", "pl", area, Vec3::ZERO);
        assert_eq!(w.area_of(map), OBJECT_INVALID);
        assert_eq!(w.area_of(pin), OBJECT_INVALID);
        assert_eq!(w.area_of(p), area);
    }

    /// `CCObject::FindEventEntry` (0x00697350) finds the target's one record of the type, which holds its listeners in the
    /// order `RegisterEventListener` (0x0069B270) appended them: every listener of the type, in registration order.
    #[test]
    fn find_event_entry_0x00697350_gives_the_types_listeners_in_registration_order() {
        let mut w = World::default();
        w.listen(1, 30, 5);
        w.listen(1, 10, 5);
        w.listen(1, 20, 5);
        assert_eq!(w.listeners_of(1, 5), vec![30, 10, 20]);
    }

    /// No record of the type on the target: the scan runs out and answers null (0x006973A7), so nobody listens.
    #[test]
    fn find_event_entry_0x00697350_gives_no_listener_for_a_type_without_a_record() {
        let mut w = World::default();
        assert!(w.listeners_of(1, 5).is_empty());
        w.listen(1, 10, 6);
        assert!(w.listeners_of(1, 5).is_empty());
    }

    /// Only the record whose type equals the one asked (0x0069739E) is found: another type's listeners on the same target,
    /// registered before, between or after, are not among them.
    #[test]
    fn find_event_entry_0x00697350_keeps_each_types_listeners_apart() {
        let mut w = World::default();
        w.listen(1, 10, 7);
        w.listen(1, 20, 5);
        w.listen(1, 30, 3);
        w.listen(1, 40, 5);
        assert_eq!(w.listeners_of(1, 5), vec![20, 40]);
        assert_eq!(w.listeners_of(1, 7), vec![10]);
        assert_eq!(w.listeners_of(1, 3), vec![30]);
    }

    /// The records searched are the object's own (ESI+0x29C): another target's listeners of the same type are not found.
    #[test]
    fn find_event_entry_0x00697350_reads_only_the_targets_own_records() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(2, 20, 5);
        assert_eq!(w.listeners_of(1, 5), vec![10]);
        assert_eq!(w.listeners_of(2, 5), vec![20]);
        assert!(w.listeners_of(3, 5).is_empty());
    }

    /// `CCObject::UnregisterEventListener` (0x006983A0): `VectorRemoveValue` (0x004E9640, `std::remove` then `erase`) takes
    /// every copy of the id out of the record, so a listener registered twice hears the type no more.
    #[test]
    fn unregister_event_listener_0x006983a0_removes_every_copy() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(1, 10, 5);
        w.unlisten(1, 10, 5);
        assert!(w.listeners_of(1, 5).is_empty());
    }

    /// `CCObject::UnregisterEventListener` (0x006983A0): `std::remove` keeps the order of what it leaves, so the type's other
    /// listeners stay in the order they registered.
    #[test]
    fn unregister_event_listener_0x006983a0_keeps_the_others_in_order() {
        let mut w = World::default();
        for listener in [30, 10, 20, 10, 40] {
            w.listen(1, listener, 5);
        }
        w.unlisten(1, 10, 5);
        assert_eq!(w.listeners_of(1, 5), vec![30, 20, 40]);
    }

    /// `CCObject::UnregisterEventListener` (0x006983A0): only the record `FindEventEntry` (0x00697350) finds for the type on
    /// the target is touched: the listener on another type of that target, or on another target, still hears.
    #[test]
    fn unregister_event_listener_0x006983a0_touches_only_the_types_record() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(1, 10, 6);
        w.listen(2, 10, 5);
        w.unlisten(1, 10, 5);
        assert!(w.listeners_of(1, 5).is_empty());
        assert_eq!(w.listeners_of(1, 6), vec![10]);
        assert_eq!(w.listeners_of(2, 5), vec![10]);
    }

    /// `CCObject::UnregisterEventListener` (0x006983A0): no record of the type (the null test at 0x006983AC) or no such
    /// listener in it changes nothing.
    #[test]
    fn unregister_event_listener_0x006983a0_without_a_record_or_listener_does_nothing() {
        let mut w = World::default();
        w.unlisten(1, 10, 5);
        assert!(w.listeners_of(1, 5).is_empty());
        w.listen(1, 20, 5);
        w.unlisten(1, 10, 5);
        w.unlisten(1, 20, 9);
        assert_eq!(w.listeners_of(1, 5), vec![20]);
    }

    /// `RegisterEventListener` (0x0069B270) appends to the record it finds with no check for the id, so registering twice
    /// hears twice; `UnregisterEventListener` (0x006983A0) removes every copy from the found record, leaving the other
    /// listeners in order and other types untouched, and does nothing where no record or no such listener is.
    #[test]
    fn find_event_entry_0x00697350_record_found_by_register_and_unregister() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(1, 20, 5);
        w.listen(1, 10, 5);
        w.listen(1, 10, 6);
        assert_eq!(w.listeners_of(1, 5), vec![10, 20, 10]);
        w.unlisten(1, 10, 5);
        assert_eq!(w.listeners_of(1, 5), vec![20]);
        assert_eq!(w.listeners_of(1, 6), vec![10]);
        w.unlisten(1, 10, 9);
        w.unlisten(1, 99, 5);
        assert_eq!(w.listeners_of(1, 5), vec![20]);
        assert_eq!(w.listeners_of(1, 6), vec![10]);
    }

    /// `CCObject::RegisterEventListener` (0x0069B270): with no record for the type, one is made (0x0069B2AF-0x0069B33A) and
    /// the listener is put on it. Before the registration the type has no listener; after it, the listener is heard.
    #[test]
    fn register_event_listener_0x0069b270_a_new_type_hears_its_listener() {
        let mut w = World::default();
        assert!(w.listeners_of(1, 5).is_empty());
        w.listen(1, 10, 5);
        assert_eq!(w.listeners_of(1, 5), vec![10]);
    }

    /// `CCObject::RegisterEventListener` (0x0069B270) adds the id to the end of the record's list (0x0069B36D-0x0069B394):
    /// listeners added after the first follow it in order, whatever their ids.
    #[test]
    fn register_event_listener_0x0069b270_appends_in_registration_order() {
        let mut w = World::default();
        w.listen(1, 30, 5);
        w.listen(1, 10, 5);
        w.listen(1, 20, 5);
        w.listen(1, 5, 5);
        assert_eq!(w.listeners_of(1, 5), vec![30, 10, 20, 5]);
    }

    /// `CCObject::RegisterEventListener` (0x0069B270) does not check for an id already on the record, so the same listener
    /// registered twice for a type is listed twice.
    #[test]
    fn register_event_listener_0x0069b270_twice_lists_the_listener_twice() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(1, 10, 5);
        assert_eq!(w.listeners_of(1, 5), vec![10, 10]);
    }

    /// `CCObject::RegisterEventListener` (0x0069B270): every type has its own record (the type is stored at 0x0069B2DE),
    /// so registering for one type leaves the other types' lists as they were. That holds whether the new type sorts
    /// before or after the existing ones (the insert at 0x0069B32C, the push at 0x0069B33A).
    #[test]
    fn register_event_listener_0x0069b270_leaves_other_types_alone() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(1, 20, 9);
        w.listen(1, 30, 2);
        w.listen(1, 40, 7);
        assert_eq!(w.listeners_of(1, 5), vec![10]);
        assert_eq!(w.listeners_of(1, 9), vec![20]);
        assert_eq!(w.listeners_of(1, 2), vec![30]);
        assert_eq!(w.listeners_of(1, 7), vec![40]);
        assert!(w.listeners_of(1, 6).is_empty());
    }

    /// `CCObject::RegisterEventListener` (0x0069B270) writes to the target's own records (+0x298), so another target has no
    /// listener of that type.
    #[test]
    fn register_event_listener_0x0069b270_is_the_targets_own() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(2, 20, 5);
        assert_eq!(w.listeners_of(1, 5), vec![10]);
        assert_eq!(w.listeners_of(2, 5), vec![20]);
        assert!(w.listeners_of(3, 5).is_empty());
    }

    /// `CCModule::FindEventListener` (0x005FE8A0): the module's record whose type equals the one asked (0x005FE8EE) is
    /// found, so a listener registered on the module for the type is heard.
    #[test]
    fn find_event_listener_0x005fe8a0_finds_the_modules_listener_of_the_type() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 10, 5);
        assert_eq!(w.listeners_of(module, 5), vec![10]);
    }

    /// `CCModule::FindEventListener` (0x005FE8A0): a type with no record runs the scan out and answers null (0x005FE8F7);
    /// other types' listeners are not given for it.
    #[test]
    fn find_event_listener_0x005fe8a0_finds_nothing_for_a_type_nobody_listens_to() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 10, 6);
        w.listen(module, 20, 4);
        assert!(w.listeners_of(module, 5).is_empty());
    }

    /// `CCModule::FindEventListener` (0x005FE8A0): with no records at all (the list's null start, 0x005FE8B8) nothing is
    /// found.
    #[test]
    fn find_event_listener_0x005fe8a0_finds_nothing_with_no_records() {
        let w = World::default();
        assert!(w.listeners_of(w.module(), 5).is_empty());
    }

    /// `CCModule::FindEventListener` (0x005FE8A0) answers the first record of the type (0x005FE8F0), the one
    /// `CCModule::RegisterEventListener` (0x00601D00) appends to: the type's listeners together, in registration order,
    /// whatever was registered for other types between them.
    #[test]
    fn find_event_listener_0x005fe8a0_keeps_the_types_listeners_in_registration_order() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 30, 5);
        w.listen(module, 99, 7);
        w.listen(module, 10, 5);
        w.listen(module, 20, 5);
        assert_eq!(w.listeners_of(module, 5), vec![30, 10, 20]);
        assert_eq!(w.listeners_of(module, 7), vec![99]);
    }

    /// `CCModule::RegisterEventListener` (0x00601D00): with no record for the type (0x00601D39) one is made for it
    /// (0x00601D6E) holding the listener alone.
    #[test]
    fn register_event_listener_0x00601d00_makes_the_types_record_with_the_listener() {
        let mut w = World::default();
        let module = w.module();
        assert!(w.listeners_of(module, 5).is_empty());
        w.listen(module, 10, 5);
        assert_eq!(w.listeners_of(module, 5), vec![10]);
    }

    /// `CCModule::RegisterEventListener` (0x00601D00): to a record already there the listener is appended at its end
    /// (0x00601E00, or the vector's insert at its end 0x00601E24).
    #[test]
    fn register_event_listener_0x00601d00_appends_to_the_types_record() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 30, 5);
        w.listen(module, 10, 5);
        w.listen(module, 20, 5);
        assert_eq!(w.listeners_of(module, 5), vec![30, 10, 20]);
    }

    /// `CCModule::RegisterEventListener` (0x00601D00): the listener is not looked for among those there, so twice
    /// registered it is listed twice.
    #[test]
    fn register_event_listener_0x00601d00_keeps_a_listener_registered_twice_twice() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 10, 5);
        w.listen(module, 10, 5);
        assert_eq!(w.listeners_of(module, 5), vec![10, 10]);
    }

    /// `CCModule::RegisterEventListener` (0x00601D00): the record is the type's own (`FindEventListener` 0x005FE8A0), and a
    /// new type's record goes in among the others by type (0x00601DAB) without touching theirs.
    #[test]
    fn register_event_listener_0x00601d00_adds_to_the_given_type_alone() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 10, 9);
        w.listen(module, 20, 2);
        w.listen(module, 30, 5);
        w.listen(module, 40, 9);
        assert_eq!(w.listeners_of(module, 9), vec![10, 40]);
        assert_eq!(w.listeners_of(module, 2), vec![20]);
        assert_eq!(w.listeners_of(module, 5), vec![30]);
        assert!(w.listeners_of(module, 7).is_empty());
    }

    /// `CCModule::RegisterEventListener` (0x00601D00): the records are the module's own (+0x184); another object's
    /// listeners of the type are not added to.
    #[test]
    fn register_event_listener_0x00601d00_changes_the_modules_records_alone() {
        let mut w = World::default();
        let module = w.module();
        let other = module + 1;
        w.listen(module, 10, 5);
        assert!(w.listeners_of(other, 5).is_empty());
        assert_eq!(w.listeners_of(module, 5), vec![10]);
    }

    /// `CCModule::UnregisterEventListener` (0x005FFD50) removes from the record `FindEventListener` (0x005FE8A0) finds for
    /// the type: that type's listener goes, the same listener on another type of the module stays.
    #[test]
    fn find_event_listener_0x005fe8a0_record_found_by_unregister() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 10, 5);
        w.listen(module, 20, 5);
        w.listen(module, 10, 6);
        w.unlisten(module, 10, 5);
        assert_eq!(w.listeners_of(module, 5), vec![20]);
        assert_eq!(w.listeners_of(module, 6), vec![10]);
    }

    /// `CCObject::Area` (0x00695180): an object whose area id (+0x254) names an area is in that area (GetArea 0x00695CD0
    /// finds it, its slot 8 answers it).
    #[test]
    fn area_0x00695180_answers_the_area_an_object_names() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", other, Vec3::ZERO);
        assert_eq!(w.area(c), Some(area));
        assert_eq!(w.area(p), Some(other));
    }

    /// `CCObject::Area` (0x00695180): an area id naming no object gives none (GetArea's `JZ` at 0x00695CFE, then Area's at
    /// 0x0069518C to `XOR EAX, EAX`), whether it is the invalid id or the id of an object since destroyed; an object that
    /// is gone has no area either.
    #[test]
    fn area_0x00695180_of_an_area_id_naming_nothing_is_none() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let gone = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.destroy(gone);
        w.get_mut(c).unwrap().area = OBJECT_INVALID;
        assert_eq!(w.area(c), None);
        w.get_mut(c).unwrap().area = gone;
        assert_eq!(w.area(c), None);
        assert_eq!(w.area(gone), None);
        assert_eq!(w.area(OBJECT_INVALID), None);
    }

    /// `CCObject::Area` (0x00695180): an area id naming an object that is not an area gives none (that object's slot 8,
    /// called by GetArea at 0x00695D05, is `Stub::ReturnZero` 0x004137B0), a placeable or a creature alike.
    #[test]
    fn area_0x00695180_of_an_area_id_naming_no_area_is_none() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().area = p;
        assert_eq!(w.area(c), None);
        w.get_mut(c).unwrap().area = other;
        assert_eq!(w.area(c), None);
        w.get_mut(c).unwrap().area = area;
        assert_eq!(w.area(c), Some(area));
    }
}

/// The world's objects as a load and a save meet them: a placeable's saved roll, a creature's gore.
#[cfg(test)]
mod object_rule_tests {
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::world::state::object::ObjectType;

    /// `CCObject::SaveToStruct` (0x00697EE0): a model's orientation (`AnimBase::GetOrientation` 0x00A5CD00, called at 0x00697F57) where the
    /// holder answers one, else yaw and elevation of +0x130 with no roll (0x00697F5E..0x00697F81). A placeable with no model keeps no roll.
    #[test]
    fn a_placeable_without_a_model_is_saved_without_the_files_roll() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "bag", "bag", area, Vec3::ZERO);
        /// Fixture: a 30 degree roll about the model's forward axis (sin and cos of 15 degrees); the vector is the file's
        /// quaternion's Y axis.
        const ROLL_30_DEGREES: crate::math::Quat = crate::math::Quat::from_xyzw(0.0, 0.2588, 0.0, 0.9659);
        let roll = ROLL_30_DEGREES;
        w.get_mut(p).unwrap().load_rotation(roll);
        assert_eq!(
            w.get(p).unwrap().saved_rotation(),
            roll,
            "a model keeps the file's quaternion"
        );
        w.get_mut(p)
            .unwrap()
            .state
            .insert(crate::world::state::object::NO_MODEL, 1);
        let saved = w.get(p).unwrap().saved_rotation();
        /// Fixture: the largest Y component taken as no roll.
        const NO_ROLL: f32 = 1e-3;
        assert!(saved.y.abs() < NO_ROLL, "no model: no roll, {saved:?}");
    }

    /// `CCObject::SetFacingAngle` (0x00699EB0): the angle negated (0x00699EC0) and turned to radians by the double at
    /// 0x00AF14C0, then (sin r, cos r, 0) into +0x130: 0 is north, 90 west, 180 south, -90 east.
    #[test]
    fn set_facing_angle_0x00699eb0_writes_sin_and_cos_of_the_negated_angle() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        for (angle, expected) in [
            (0.0, Vec3::new(0.0, 1.0, 0.0)),
            (90.0, Vec3::new(-1.0, 0.0, 0.0)),
            (180.0, Vec3::new(0.0, -1.0, 0.0)),
            (-90.0, Vec3::new(1.0, 0.0, 0.0)),
        ] {
            w.get_mut(wp).unwrap().set_facing(angle);
            let v = w.get(wp).unwrap().orientation;
            assert!((v - expected).length() < 1e-5, "{angle}: {v:?}");
        }
    }

    /// `CCObject::SetFacingAngle` (0x00699EB0): z is 0 (`FLDZ` at 0x00699F00) and the vector unit, a tilted orientation
    /// before replaced whole.
    #[test]
    fn set_facing_angle_0x00699eb0_leaves_a_tilted_object_level_and_unit() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        w.get_mut(wp).unwrap().orientation = Vec3::new(0.0, 0.6, 0.8);
        w.get_mut(wp).unwrap().set_facing(30.0);
        let v = w.get(wp).unwrap().orientation;
        assert_eq!(v.z, 0.0);
        assert!((v.length() - 1.0).abs() < 1e-6, "{v:?}");
    }

    /// `CCObject::SetFacingAngle` (0x00699EB0) and `Vector3::ToAngle` (0x004EE570) are inverses: the angle set is the angle
    /// read back.
    #[test]
    fn set_facing_angle_0x00699eb0_reads_back_as_the_angle_set() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        for angle in [-170.0, -45.0, 0.0, 30.0, 135.0] {
            w.get_mut(wp).unwrap().set_facing(angle);
            let back = w.get(wp).unwrap().orientation.to_angle();
            assert!((back - angle).abs() < 1e-3, "{angle} read back as {back}");
        }
    }

    /// `CCObject::SetFacingAngle` (0x00699EB0): the radians are rounded to a float (0x00699ED5) before `FSINCOS`, and each
    /// result is rounded to a float: the vector is exactly the float sine and cosine of that float.
    #[test]
    fn set_facing_angle_0x00699eb0_rounds_the_radians_to_a_float_first() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        let angle = 37.0_f32;
        let r = (f64::from(-angle) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
        let (s, c) = f64::from(r).sin_cos();
        w.get_mut(wp).unwrap().set_facing(angle);
        assert_eq!(w.get(wp).unwrap().orientation, Vec3::new(s as f32, c as f32, 0.0));
    }

    /// Fixture: a quaternion with a yaw, a pitch and a roll, not of unit length (|q|² = 0.95).
    const TILTED: crate::math::Quat = crate::math::Quat::from_xyzw(0.1, 0.2, 0.3, 0.9);

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-6
    }

    /// `CCObject::LoadPlacementFromStruct` (0x00697B50): field 5's four floats are copied into +0x140 as they are read
    /// (0x00697BAD to 0x00697BC7), x, y, z and w, not normalized.
    #[test]
    fn load_placement_from_struct_0x00697b50_keeps_the_files_quaternion() {
        let (mut w, area) = world();
        let wp = crate::world::area::add_waypoint(&mut w, area, None, "wp", "wp", Vec3::ZERO, true, TILTED);
        assert_eq!(w.get(wp).unwrap().rotation, TILTED);
    }

    /// `CCObject::LoadPlacementFromStruct` (0x00697B50): +0x130 is the kept quaternion's Y axis (`Quaternion::GetYAxis`
    /// 0x004CBD30 into `SetOrientation` 0x00694CE0), (2(xy - wz), 1 - 2(x² + z²), 2(zy + xw)): left tilted and not of unit
    /// length, whatever the object faced before.
    #[test]
    fn load_placement_from_struct_0x00697b50_gives_the_orientation_the_raw_y_axis() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
        w.get_mut(p).unwrap().load_rotation(TILTED);
        let v = w.get(p).unwrap().orientation;
        // x: 2(0.02 - 0.27), y: 1 - 2(0.01 + 0.09), z: 2(0.06 + 0.09).
        assert!(close(v, Vec3::new(-0.5, 0.8, 0.3)), "{v:?}");
    }

    /// `CCObject::LoadPlacementFromStruct` (0x00697B50): field 4 is handed to `SetPosition` (0x00697B93): the object stands
    /// where the struct puts it.
    #[test]
    fn load_placement_from_struct_0x00697b50_places_the_object_at_the_files_position() {
        let (mut w, area) = world();
        let at = Vec3::new(1.0, 2.0, 3.0);
        let wp = crate::world::area::add_waypoint(&mut w, area, None, "wp", "wp", at, true, TILTED);
        assert_eq!(w.get(wp).unwrap().position, at);
    }

    /// `CCObject::LoadPlacementFromStruct` (0x00697B50): field 5 is read with +0x140 as its default (0x00697B98 to
    /// 0x00697BA8), so a struct without it keeps the rotation the object has, and +0x130 is still made its Y axis: an
    /// object never loaded keeps the constructor's identity (0x006997E3) and faces (0, 1, 0).
    #[test]
    fn load_placement_from_struct_0x00697b50_without_a_quaternion_keeps_the_rotation_it_has() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let o = w.get_mut(p).unwrap();
        assert_eq!(o.rotation, crate::math::Quat::IDENTITY);
        o.orientation = Vec3::new(1.0, 0.0, 0.0);
        let kept = o.rotation;
        o.load_rotation(kept);
        assert_eq!(o.rotation, crate::math::Quat::IDENTITY);
        assert_eq!(o.orientation, Vec3::new(0.0, 1.0, 0.0));
    }

    /// `CAppearance::SetGore` (0x00747C40) belongs to a creature's appearance. Anything but a creature has none and takes no gore,
    /// so its gore stays 0.
    #[test]
    fn appearance_set_gore_0x00747c40_a_non_creature_takes_none() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().set_gore(1.0);
        assert_eq!(w.get(p).unwrap().gore, 0.0, "a placeable has no appearance to take it");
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

#[cfg(test)]
mod facing_tests {
    use super::*;

    /// `Vector3::ToAngle` (0x004EE570) makes degrees by the double at 0x00AF0E50 and `FromAngle` (0x004EAE30) radians by the
    /// one at 0x00AF14C0, neither pi's own to the last place: an object along +x faces just past -90, and one faced 90 has
    /// a y just above 0.
    #[test]
    fn a_facing_is_the_exes_to_angle_and_from_angle() {
        let mut w = World::default();
        let id = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO);
        let o = w.get_mut(id).unwrap();
        o.orientation = Vec3::X;
        assert_eq!(o.facing(), Vec3::X.to_angle());
        assert!(o.facing() < -90.0, "{}", o.facing());
        o.set_facing(90.0);
        assert_eq!(o.orientation, Vec3::from_angle(90.0));
        assert!(o.orientation.y > 0.0, "{}", o.orientation.y);
    }
}

#[cfg(test)]
mod saved_tests {
    use super::*;
    use crate::math::Quat;

    /// The loader's orientation is the saved quaternion's Y axis (0x00698F7C) and a creature faces along its `ToAngle`:
    /// a turn about z gives its angle, and a quaternion tilted about x keeps the bearing of its turned +Y.
    #[test]
    fn a_loaded_creature_faces_along_the_quaternions_y_axis() {
        let turned = Quat::from_yaw_pitch_roll(40.0, 0.0, 0.0);
        assert!((Object::loaded_facing(turned) - 40.0).abs() < 1e-3);
        let tilted = Quat::from_yaw_pitch_roll(40.0, 30.0, 0.0);
        assert!((Object::loaded_facing(tilted) - 40.0).abs() < 1e-3);
        assert_eq!(Object::loaded_facing(tilted), tilted.y_axis().to_angle());
    }
}
