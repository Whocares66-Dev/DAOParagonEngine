//! Script functions of the game's state (dev/plan.md, workstream 3): the hero and the party, the
//! plot flags, a creature's properties and death, the data tables, the game mode, and logging.
//! Taken in the census's order (the scripts calling each, most first) as the spawn path reaches
//! them.

use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::{
    DEBUG_PRINT_TO_SCREEN, GET_APPEARANCE_TYPE, GET_ARRAY_SIZE, GET_CREATURE_GORE_LEVEL, GET_CREATURE_PROPERTY,
    GET_CREATURE_PROPERTY_TYPE, GET_FOLLOWER_STATE, GET_GAME_DIFFICULTY, GET_GAME_MODE, GET_HERO, GET_LOW_RES_TIMER,
    GET_M2DA_COLUMNS, GET_M2DA_FLOAT, GET_M2DA_INT, GET_M2DA_RESOURCE, GET_M2DA_STRING, GET_NAME, GET_PARTY,
    GET_PARTY_LEADER, GET_PARTY_LIST, GET_PARTY_PLOT_FLAG, GET_PARTY_POOL_LIST, GET_PARTY_SIZE, GET_PLOT_ENTRY_NAME,
    GET_PLOT_FLAG_NAME, GET_PLOT_RES_REF, GET_TLK_TABLE_STRING, IS_DEAD, IS_FOLLOWER, IS_HERO, IS_STRING_EMPTY,
    LOG_TRACE, SEND_GAME_EVENT_RUN_DATABASE, SET_CREATURE_GORE_LEVEL, SET_CREATURE_PROPERTY,
    SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY, SET_PARTY_PLOT_FLAG, TO_STRING, WARNING,
};
use std::sync::Arc;

use crate::gui::GameMode;
use crate::scripting::functions::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

/// The game's data tables, as `GetM2DA*` read them: a cell of a table by its m2da_base number
/// (with a table file's name for one of a group), its column and its row's id.
/// The tests' tables where only the personal spaces matter: every apr_base row's `PerSpace` a human's, 0.35, nothing else.
#[cfg(test)]
pub(crate) struct HumanSpaces;

#[cfg(test)]
impl Data for HumanSpaces {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
        (table == crate::TABLE_APPEARANCE && column == "PerSpace").then_some(0.35)
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// Functions over `world` with [`HumanSpaces`] for tables.
#[cfg(test)]
pub(crate) fn human_spaces(world: &mut crate::world::World) -> crate::scripting::functions::Functions<'_> {
    let mut f = crate::scripting::functions::Functions::new(world);
    f.data = Some(&HumanSpaces);
    f
}

/// A placeable's transition animation: its animation row, and what the placeable's own tree says of its clip for
/// `CCObject::IsAnimationLooping` (0x00695390, to `AnimBase::IsAnimationLooping` 0x00A5E940): none where the placeable has no
/// tree, `Some(None)` where the tree has no node for the clip, else the node's flag ([`crate::animation::ClipNodeLoops`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceableTransition {
    pub animation: i32,
    pub tree_loops: crate::animation::ClipNodeLoops,
}

pub trait Data {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32>;
    /// The length of a prj_base row's model along its forward axis (+0x46C, `CProjectile::LoadModel` 0x007E7390); none where
    /// the host has no models.
    fn projectile_length(&self, _projectile: i32) -> Option<f32> {
        None
    }
    /// The width of a prj_base row's model (+0x470, `CProjectile::LoadModel` 0x007E7633: the bounding box's extent across the
    /// flight, along X); none where the host has no models.
    fn projectile_width(&self, _projectile: i32) -> Option<f32> {
        None
    }
    /// Whether a prj_base row's model loads (`AnimBase::LoadModel` 0x00A5CEB0, which `CProjectile::LoadModel` 0x007E7390 calls
    /// for a row other than 0); none where the host has no models.
    fn projectile_model_loads(&self, _projectile: i32) -> Option<bool> {
        None
    }
    /// A creature template's name as the game shows it (its .utc LocName's text); none where the host has no templates or
    /// the template has no name.
    fn creature_name(&self, _resref: &str) -> Option<String> {
        None
    }
    /// A plot by its GUID or its resref (core's plot::PlotOf over its plt_<resref>.plo); none
    /// where the host has no plots or no such plot.
    fn plot(&self, _plot: &str) -> Option<std::sync::Arc<crate::world::plots::PlotData>> {
        None
    }
    /// The add-ins' list scripts table, as the engine builds it from every `PRCSCR_*.gda` (`M2DA::M2DA(L"PRCSCR_")`,
    /// 0x006FBA00): each row the game takes, (ID, AreaListName, Script), in the order of the merged table's one row
    /// vector, by ID (DAOLib dev/FILES.md, "One merged object per table"). Empty where the host has none.
    fn list_scripts(&self) -> Vec<(i32, String, String)> {
        Vec::new()
    }
    /// Whether every object's locals are declared before a script runs (the template loader 0x00704240 makes the records
    /// from the .utc/.utp/... `VarTable`, the area's and the module's from their files), so `SetLocal*` of another name
    /// does nothing, as the exe's setters (create 0) do. Off until the host loads the declarations (DAOLib
    /// dev/script_commands/vars.md).
    fn locals_declared_first(&self) -> bool {
        false
    }
    /// Whether a conversation of that name opens (`Conversation::Open` 0x007EF310: a name, its `.dlg` found, and a
    /// conversation's header, [`crate::conversation::has_conv_header`]). Without the install, none does.
    fn conversation_opens(&self, _name: &str) -> bool {
        false
    }
    /// A placeable's state controller row for a state (placeable_types' StateController table, by
    /// the placeable's appearance): Action0, Success0, Success0a, Action1, Success1, Success1a,
    /// BlockVis.
    fn placeable_state(&self, _appearance: i32, _state: i32) -> Option<[i32; 7]> {
        None
    }
    /// How many states a placeable's state controller table has (`[table + 0x20]`, the count `ForScript_SetPlaceableState`
    /// 0x0074F9D0 clamps against); none where the type has no controller (`CCPlaceable` +0x654 null). A host that gives rows
    /// only has a controller where state 0's row exists, and no count to clamp to.
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        self.placeable_state(appearance, 0).map(|_| i32::MAX)
    }
    /// A placeable's walk-grid patch for a state (`CCPlaceable` +0x690, its `.pwk`'s patches by state, indexed by the state
    /// +0x658): what `CCPlaceable::Covers` (0x0074DC40) tests a point against, whether or not the appearance is ever stamped
    /// on the grid. None where the appearance has no patches, the state is past them, or the host cannot say.
    fn walk_patch(&self, _appearance: i32, _state: i32) -> Option<crate::ai::pathfinding::placeable_patch::WalkPatch> {
        None
    }
    /// The transition animation of a state change (`PlaceableStateTable::GetTransitionAnimation(from, to)` 0x00A3BA80): none
    /// where there is none (its id 0) or the host cannot say.
    fn placeable_transition(&self, _appearance: i32, _from: i32, _to: i32) -> Option<PlaceableTransition> {
        None
    }
    /// An appearance's `DecayBehaviour` (apr_base's column, 0x006A3A80); none where the host has no such table.
    fn decay_behaviour(&self, _appearance: i32) -> Option<i32> {
        None
    }
    /// Whether a creature's loaded model, built for the appearance row `first` (its first: the kind byte `+0x10` only the
    /// constructors write, so a later row does not change it), can take the row `new` (`SETAPPEARANCETYPE` 0x00674C80: the
    /// model's kind bits against `GetModelKind` of the new row; core's `character::CanTakeAppearance`); none where the host
    /// cannot say, or where the first row has no kind (such a creature has no animation base, `AnimBase::Create` 0x00A61770
    /// of kind 0, and the command tests none), taken as yes.
    fn model_takes_appearance(&self, _first: i32, _new: i32) -> Option<bool> {
        None
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32>;
    /// The length in seconds of the clip an animation row plays in a creature's own tree (the exe's 0x00A5F7A0, via
    /// the animation tree of the appearance and gender: `Index::anim_clip`); none where the host has none.
    fn animation_length(&self, _appearance: i32, _gender: i32, _row: i32) -> Option<f32> {
        None
    }
    /// What a creature's model says of the row's own clip, for `AnimBase::IsAnimationLooping` (0x00A5E940,
    /// [`crate::animation::is_animation_looping`]): none where the host has no trees (no model), `Some(None)` where no tree of
    /// the creature's has the row's own clip (its Replacement is not followed), else the node's flag (`ModelAnimationTree::IsLooping`
    /// 0x00813CA0: `~flags & 1` of the node `FindTreeNameForClip` 0x00A5E730 finds).
    fn clip_loops(&self, _appearance: i32, _gender: i32, _row: i32) -> crate::animation::ClipNodeLoops {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String>;
    /// The ground under a point of the area shown (the engine's GroundHeight, 0x00685430: a ray down
    /// from z + 3.0 m, the input z where nothing is met); none where the host has no collision.
    /// Objects made by CreateObject, and the point GetSafeLocation or a safe SetPosition finds, are
    /// put on it.
    /// `CCArea::LineOfSight` (0x0067C3F0) over the area shown, between two points as given (the callers add the
    /// eye height): whether the closest hit under mask 0x24 lets sight through (none: yes; the level: no; a
    /// placeable: unless it blocks sight). None where the host has no collision.
    fn line_of_sight(&self, _from: Vec3, _to: Vec3) -> Option<bool> {
        None
    }
    /// The attack's sight test (`Combat::LineOfSight`, 0x0067C750 over 0x0067C610 and 0x0067C3F0): the closest hit under `mask`
    /// between two points as given (the ends already raised, `combat::attack::SightRay`) blocks, unless it is a placeable that
    /// is the `ignore` object or does not block sight (doors and base type 8, 0x0067A670), or lies within 0.1 m of `end` (the
    /// target's unraised point). None where the host has no collision.
    fn attack_line_of_sight(&self, _from: Vec3, _to: Vec3, _ignore: u32, _end: Vec3, _mask: u32) -> Option<bool> {
        None
    }
    /// The rooms' part of `CCCreature::CanPerceive` (0x006A2BB0) as `TriggerPerception` (0x0065A7B0) asks it: the
    /// first creature has a room (its +0x150 found by 0x0067B430) and the second stands in a room that room sees
    /// (0x00A285D0 on the second's +0x41C: 0x0067A3C0, its own bits against the first room's visible mask), the
    /// perception update's area query's test (`perception::perceive_with`'s `view`). None where the host has no rooms
    /// (the test is then passed).
    fn room_views(&self, _world: &crate::world::World, _a: u32, _b: u32) -> Option<bool> {
        None
    }
    /// The rooms a creature's room sees, the mask a query of the area's creature tree is made with
    /// ([`crate::game::combat::perception::RoomsSeen`]: `CCArea::SpatialQuerySphere` 0x00686F70's first argument, a room's
    /// +0x278). None where the host has no rooms (every room is then taken as seen).
    fn rooms_seen(&self, _world: &crate::world::World, _id: u32) -> Option<crate::world::rooms::RoomMask> {
        None
    }
    /// The rooms an object counts in for the party's room tests (`CCParty::IsObjectInMemberRoom` 0x00637460): its own room
    /// (+0x150) first, then the two (+0x6A8, +0x6AC) of the object its slot 0x24 (`AsPlaceable`) answers, the placeable itself; empty where the host has no rooms.
    fn object_rooms(&self, _world: &crate::world::World, _o: u32) -> Vec<i32> {
        Vec::new()
    }
    /// `CCArea::IsLocationSafe` (0x0073DE70) for the script command `ISLOCATIONSAFE` (0x0065AF40), which has no mover:
    /// the walk grid's `IsFree` at `at` with the radius 0.25 (the path's 0.5 halved) and the one ray over the level's shapes
    /// and the probe's controllers ([`crate::world::placement::SafeProbe::half`] 0.5). None where the host has no walk grid: the core then
    /// takes the walk as free and tests the creatures' controllers alone.
    fn location_safe(&self, _at: Vec3, _probe: &crate::world::placement::SafeProbe) -> Option<bool> {
        None
    }
    fn ground_height(&self, _at: Vec3) -> Option<f32> {
        None
    }
    /// The free ground a formation spot is moved to (`SlotLocation`'s cleanup, which GetFollowerWouldBeLocation's
    /// `GetFollowerWouldBeLocation` 0x00632640 reaches through `PartyFollow::WouldBeLocation` 0x00760810): the host's walk grid's
    /// ([`crate::game::party::follow::Ground`]); None where it has none or nothing is free, and the spot stays as it is.
    fn free_formation_spot(&self, _spot: Vec3, _toward: Vec3) -> Option<Vec3> {
        None
    }
    /// `MovementPath::Direct(1, 1)` (0x00A626F0, which is `Pathfinding::World::CanWalkStraight` 0x00A46710 with flags 1 and 1:
    /// creature stamps and the placeable counter ignored) on the walk grid of the area shown, from `from` to `to` for
    /// `mover`. None where the host has no walk grid.
    fn walk_straight(&self, _from: Vec3, _to: Vec3, _mover: crate::ai::pathfinding::Mover) -> Option<bool> {
        None
    }
    /// `CCArea::GetSafeLocation` (0x0073E370) the way `PartyFollow::SlotLocation` calls it (0x007607CD): about `at`, rings from
    /// `min_radius` out to `max_radius`, reachable flag 1, snap 0 (the point keeps its z), creatureCheck 1 (the probe's
    /// discs); a `min_radius` other than 0 skips the test of the point itself. None where the host has no walk grid.
    fn safe_search_beyond(
        &self,
        _at: Vec3,
        _min_radius: f32,
        _max_radius: f32,
        _probe: &crate::world::placement::SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        None
    }
    /// Whether a creature's capsule at `feet` overlaps a shape of the area's collision under the snap's mask (0x006B1600,
    /// `OverlapCapsule` 0x0082EC20; see `placement.rs`): vertical, of `radius`, a cylinder `height` long, its centre `above`
    /// the feet. None where the host has no collision.
    fn capsule_overlaps(&self, _feet: Vec3, _radius: f32, _height: f32, _above: f32) -> Option<bool> {
        None
    }
    /// The snap's overlap between two creatures' controllers (0x006B1600, mask includes 0x10).
    /// A physics host supplies its geometry backend; none uses the script world's standalone reference test.
    fn controllers_overlap(
        &self,
        _a: crate::world::placement::Placed,
        _b: crate::world::placement::Placed,
    ) -> Option<bool> {
        None
    }
    /// The snap's search: for a moving creature (`toward` a direction on the ground) NearestFree (0x0073E7F0, at 0x006B18A9),
    /// else GetSafeLocation (0x0073E370 with the reachable flag 0, at 0x006B18E0): the first safe point within `max_radius`
    /// of `at`, on the ground; the outer None where the host has no walk grid, the inner None where nothing is found.
    fn snap_location(
        &self,
        _at: Vec3,
        _max_radius: f32,
        _toward: Option<Vec2>,
        _probe: &crate::world::placement::SafeProbe,
    ) -> Option<Option<Vec3>> {
        None
    }
    /// Whether an add-in (its UID, any case) is installed, enabled in AddIns.xml and wholly readable, the
    /// host's install answering (core's `Index::Whole`, DAOLib #211). False where the host has no install.
    fn addin_whole(&self, _uid: &str) -> bool {
        false
    }
    /// How many add-ins the game's add-in manager lists (AddIns.xml's, `AddInsManager` list of 0x2A4-byte entries, which
    /// `IsPRCAvailable` 0x0066D930 counts). 0 where the host has no install.
    fn addin_count(&self) -> usize {
        0
    }
    /// A value of the game's DragonAge.ini (`GetPrivateProfileStringW`: section and key compared without case), read as the
    /// call is made; none for a missing file, section or key (ReadIniEntry 0x00674E90 over 0x004E1BF0).
    fn ini_value(&self, _section: &str, _key: &str) -> Option<String> {
        None
    }
    /// Whether the game was started with the command line's `runcutscene` (EclipseGame +0x251, set by
    /// `ProcessCommandLineOption` 0x00404ED5; ReadIniEntry 0x00674E90 reads it). Paragon has no such launch option, so its
    /// host answers false.
    fn run_cutscene_launch(&self) -> bool {
        false
    }
    /// GetSafeLocation (0x0073E370) for a creature placed at run time (a safe SetPosition): the first
    /// safe point within `max_radius` of `at`, reachable from it, on the ground. `None` where the host
    /// has no walk grid to search (the point is then taken as given, on the ground); `Some(None)`
    /// where it searched and found nothing (the engine then leaves the creature where it is).
    fn safe_location(
        &self,
        _at: Vec3,
        _max_radius: f32,
        _probe: &crate::world::placement::SafeProbe,
    ) -> Option<Option<Vec3>> {
        None
    }
    /// GetSafeLocation (0x0073E370) with what it wrote as well as its answer, as the script command GETSAFELOCATION
    /// (0x0065B0D0) reads it. Callers that only want a spot use [`Data::safe_location`], which a host with a search gives
    /// the [`crate::world::placement::SafeSearch::Found`] of; the default is that call's answer, a host with no walk grid answering None.
    fn safe_search(
        &self,
        at: Vec3,
        max_radius: f32,
        probe: &crate::world::placement::SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        Some(match self.safe_location(at, max_radius, probe)? {
            Some(spot) => crate::world::placement::SafeSearch::Found(spot),
            None => crate::world::placement::SafeSearch::Nothing,
        })
    }
    /// A string of the talk table by its id (`GetStringByStringId`); none where there is no
    /// talk table or no such string.
    fn string(&self, _id: i32) -> Option<String> {
        None
    }
    /// How many rows a table has (`GetM2DARows`).
    fn m2da_rows(&self, _table: i32, _file: &str) -> Option<i32> {
        None
    }
    /// The ID of a table's row by its index from 0 (`GetM2DARowIdFromRowIndex`).
    fn m2da_row_id(&self, _table: i32, _index: i32, _file: &str) -> Option<i32> {
        None
    }
    /// An int cell by its column's hashed name (`GetHashedM2DAInt`; the hash as the scripts'
    /// constants give it, e.g. ai_main_h_2's HASH_USECHANCE for "UseChance").
    fn m2da_int_hashed(&self, _table: i32, _column_hash: i32, _row: i32) -> Option<i32> {
        None
    }
    /// A float cell by its column's hashed name (`CRules::GetFloat` and `GetGlobalFloat` 0x00A2CD70, the hash the exe is given).
    fn m2da_float_hashed(&self, _table: i32, _column_hash: i32, _row: i32) -> Option<f32> {
        None
    }
    /// A string cell by its column's hashed name (the GDA table's string getter, slot +0x20, given the hash; as
    /// `GuiFSCommand::GetItemRequirements` 0x00715440 reads a `Label`).
    fn m2da_string_hashed(&self, _table: i32, _column_hash: i32, _row: i32) -> Option<String> {
        None
    }
    /// How many columns a table has, its ID column too (`GetM2DAColumns`).
    fn m2da_columns(&self, _table: i32) -> Option<i32> {
        None
    }
    /// An item template (`<resref>.uti`) as an item is made from it (items.rs); none where there
    /// is no such template.
    fn item_template(&self, _resref: &str) -> Option<crate::game::items::ItemTemplate> {
        None
    }
    /// A store template (`<resref>.utm`, store.rs): its values and its stock; none where there is no such template.
    fn store_template(&self, _resref: &str) -> Option<crate::game::store::StoreTemplate> {
        None
    }
    /// A creature template's items (`<resref>.utc`'s Equip_ItemList and ItemList, items.rs); none
    /// where there is no such template.
    fn creature_items(&self, _resref: &str) -> Option<crate::game::items::TemplateItems> {
        None
    }
    /// A placeable template's items (`<resref>.utp`'s ItemList, items.rs); none where there is
    /// no such template or it holds none.
    fn placeable_items(&self, _resref: &str) -> Vec<crate::game::items::TemplateItem> {
        Vec::new()
    }
    /// A creature's or placeable's template (`<resref>.utc`, `<resref>.utp`, its extension given)
    /// as `CreateObject` reads it, as an area's spawn reads a placed one; none where there is no
    /// such template.
    fn object_template(&self, _resref: &str) -> Option<ObjectTemplate> {
        None
    }
    /// Where the use-point nodes of a placeable type's model (placeable_types' row `appearance`, its ModelName) are in the
    /// model's own frame, at rest, in the order the model lists them; empty where it has none or the host cannot say. They
    /// are the model file's `usrp` nodes (`UserPoint01`, `UserPoint02`): `GraphicsStructures::ReadUsePointBlueprint`
    /// (0x00590CF0) is what the model's reader runs for a struct labelled 0x70727375, its blueprint makes an
    /// `ObjectNodeUsePoint` (0x005B0720), and `GraphicsStructures::Object::GetUsePointCount` (0x0054BBC0) gathers the
    /// object's nodes of kind 0xF, in the order of its node list, into the list `GetUsePointNode` (0x00547FA0) indexes.
    /// `CCPlaceable::CollectNodePoints` (0x00751EA0) places them as the model is made
    /// ([`crate::vm::functions::Functions::on_model_ready`]).
    fn use_points(&self, _appearance: i32) -> Vec<Vec3> {
        Vec::new()
    }
}

/// What an object takes of its template when it is made (`CreateObject`; an area's spawn reads
/// the same fields of a placed one): its tag, its EventScript, its VarTable, its state (GroupId,
/// TeamId, Rank, Plot, Immortal, ... as creature.rs keys them), its abilities (TalentList,
/// SpellList, SkillList), its perception range (ranges.gda's PrimaryRange at its PerceptionClass),
/// its appearance (apr_base's row, a creature's) and its conversation.
#[derive(Clone, Debug, Default)]
pub struct ObjectTemplate {
    pub tag: String,
    pub script: String,
    pub locals: crate::world::state::script_variables::Locals,
    pub state: Vec<(&'static str, i32)>,
    pub abilities: Vec<i32>,
    pub perception_range: Option<f32>,
    pub appearance: i32,
    /// Its DialogResRef; empty for none.
    pub dialog: String,
    /// A creature's SoundSet (`creature::load_sound_set`); empty for none.
    pub sound_set: String,
    /// A creature's HeadMorph (its `Appearance Data`'s, `CAppearance::ReadFromGff3` 0x00748AE0), as the file has it;
    /// empty for none.
    pub head_morph: String,
}

/// Functions whose systems Paragon does not have yet (sound, ...), by number and argument
/// count: they take their arguments and do nothing, and return nothing.
const NOTHING_YET: &[(u16, u8)] = &[];

/// The engine log's Script channel, the one `LogTrace` (0x006688A0) writes every entry on (`PUSH 0x14` at 0x006689B5,
/// the channel `ECLog::LogNoFlush` 0x004BFA20 reads at 0x004BFA21 of the log `EngineServices::GetLog` 0x004BFFD0
/// answers), whatever channel the script names.
pub const SCRIPT_LOG_CHANNEL: i32 = 0x14;

impl crate::world::World {
    /// A creature's gore level as the scripts and a save are given it: a creature's gore (its appearance's +0x180), 0.0 when the client's gore option
    /// (`interface.show_gore`) is off, and 0.0 for anything but a creature.
    pub fn gore_level(&self, object: u32) -> f32 {
        let shown = self.interface.show_gore;
        self.get(object)
            .filter(|o| o.kind == ObjectType::Creature)
            .map_or(0.0, |o| if shown { o.gore } else { 0.0 })
    }
}

impl Functions<'_> {
    /// A game-state function by its number (one `arity` lists).
    pub(crate) fn game_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
            for _ in 0..args {
                m.pop()?;
            }
            return Ok(());
        }
        match command {
            // GetHero 0x00660AA0: handler (DAOLib dev/script_commands)
            GET_HERO => m.push(Value::Object(self.world.hero())),
            // SetCreaturesGlobalMaxTimeBeforeDecay (0x00665630): the engine's global, stored as given (decay.rs).
            SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY => self.world.decay.total_ms = f64::from(m.pop_int()?),
            // #34: GetPartyLeader: the leader (+0x1E8), apart from control (party.rs).
            // GetPartyLeader 0x0066AC20: the client party's leader attribute (+0x1E8, 0x0066AC33) where there is a party
            // (`CClientExoApp::GetParty` 0x005D57C0, the JZ at 0x0066AC31: `get_party`), else OBJECT_INVALID (`OR ESI,-1` at
            // 0x0066AC27).
            GET_PARTY_LEADER => {
                let leader = match crate::game::party::membership::get_party(self.world) {
                    Some(_) => crate::game::party::membership::leader(self.world),
                    None => OBJECT_INVALID,
                };
                m.push(Value::Object(leader)); // CALL 0x00A2D980 at 0x0066AC47
            }
            GET_APPEARANCE_TYPE => {
                // GetAppearanceType (0x0065D6D0, DAOLib dev/script_commands/bio_appearance.md): a
                // creature's apr_base row, a placeable's placeable_types row, each a u16; -1 for
                // anything else and no object.
                let o = m.pop_object()?;
                let v = self.world.get(o).map_or(-1, |o| match o.kind {
                    ObjectType::Creature | ObjectType::Placeable => o.appearance & 0xFFFF,
                    _ => -1,
                });
                m.push(Value::Int(v));
            }
            // GetName 0x0066BBA0: handler (DAOLib dev/script_commands)
            GET_NAME => {
                let o = m.pop_object()?; // CALL StackPopObject at 0x0066BBF2
                // The talk table's text of the name's strref, where it has one with text.
                let text = |x: &crate::world::state::object::Object| {
                    let strref = x.state.get("name_strref").copied().filter(|&id| id >= 0);
                    strref.and_then(|id| self.data.and_then(|d| d.string(id)))
                };
                // The id is tried as an object (`GetObjectById` 0x005D5BE0 at 0x0066BC1D), then as an area
                // (`GetAreaById` 0x005D5960 at 0x0066BC4F), then as the module (`GetModuleById` 0x005D5910 at 0x0066BC7A);
                // none of them (the party, an id naming nothing) leaves the empty string the handler began with
                // (0x0066BBDA).
                let name = match self.world.get(o) {
                    // `LocString::GetText` of the name attribute (+0xD4): the text SetName gave, else the talk table's text
                    // of the strref SetLocName gave (`state["name_strref"]`); the tag stands in for a name with neither: the
                    // object's template name is kept apart from the object (#169).
                    Some(x) if x.kind.is_object() => x
                        .strings
                        .get("name")
                        .cloned()
                        .unwrap_or_else(|| text(x).unwrap_or_else(|| x.tag.clone())),
                    // An area answers its LocString at +0x158 alone (0x0066BC58), whose default text is empty.
                    Some(x) if x.kind == ObjectType::Area => text(x).unwrap_or_default(),
                    // The module answers its name (`CCModule::ForScript_GetName` 0x0051B370, module +0x230, at 0x0066BC8A).
                    Some(x) if x.kind == ObjectType::Module => self.world.module_name.clone(),
                    _ => String::new(),
                };
                m.push(Value::String(Arc::from(name))); // CALL StackPushString at 0x0066BCB7
            }
            IS_HERO => {
                // IsHero (0x00660A20, DAOLib dev/script_commands/players.md): the creature's CharType is 1.
                let o = m.pop_object()?;
                m.push(Value::Int(self.world.is_hero(o).into()));
            }
            // IsFollower 0x00660CF0: handler (DAOLib dev/script_commands)
            IS_FOLLOWER => {
                // A member of the player's party, the hero too (core_h's IsPartyMember is this):
                // party.rs. Asked only where the client has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at
                // 0x00660D20 and 0x00660D27); with none, 0 is pushed (`XOR ESI,ESI` at 0x00660CFD).
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x00660CFF
                let v = crate::game::party::membership::get_party(self.world).is_some()
                    && crate::game::party::membership::in_party(self.world, o); // CALL 0x00631830 at 0x00660D2E
                m.push(Value::Int(v.into())); // CALL 0x00A2D650 at 0x00660D3C
            }
            // GetFollowerState 0x0065E670 (ForScript_GetFollowerState 0x00632810: the party's follower map's entry, 0 for none)
            GET_FOLLOWER_STATE => {
                // As SetFollowerState set it; FOLLOWER_STATE_INVALID until then, but for the hero,
                // FOLLOWER_STATE_ACTIVE (1): read, the hero's making calls SetFollowerState(hero, 1) (`RestoreState`
                // 0x006A8AC0 after `CreateHero` 0x0069D910's template load; an import's `CreateHeroFromChargen` 0x0069DF10 at
                // 0x0069E015, its one caller 0x006D19E4; DAOLib dev/PARTY.md:581 and :645). sys_rewards_h's
                // RewardXP gives XP only to a creature whose state is not INVALID ("is party member"), and
                // the hero gets its XP in the game. The handler asks only where the client has a party
                // (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x0065E6A8 and 0x0065E6AF: `get_party`); with none,
                // 0 is pushed (`XOR ESI,ESI` at 0x0065E685).
                let o = m.pop_object()?; // CALL 0x00A2F6D0 at 0x0065E687
                let v = if crate::game::party::membership::get_party(self.world).is_some() {
                    crate::game::party::membership::follower_state(self.world, o) // CALL 0x00632810 at 0x0065E6B6
                } else {
                    0
                };
                m.push(Value::Int(v)); // CALL 0x00A2D650 at 0x0065E6C4
            }
            GET_PARTY => {
                // GetParty (0x00651610) is a stub: it pops its argument and pushes OBJECT_INVALID, whatever it is given
                // (DAOLib dev/script_commands/plotman.md; `GetPartyLeader` and `GetPartyPoolList` are the working ones).
                m.pop_object()?;
                m.push(Value::Object(OBJECT_INVALID));
            }
            GET_PARTY_LIST => {
                // GetPartyList (COMMAND_GETPARTYLIST 0x00672BA0): the party object's member vector (+0x234), whichever
                // object is asked about; empty with no party. The player's party (party.rs). The vector is copied (0x00672C24)
                // only where the client has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x00672C11 and
                // 0x00672C18: `get_party`); else the empty vector made at 0x00672BF6 is pushed as an object array (0x00672C5E).
                m.pop_object()?; // CALL 0x00A2F6D0 at 0x00672BCF
                let party = match crate::game::party::membership::get_party(self.world) {
                    Some(_) => crate::game::party::membership::members(self.world)
                        .into_iter()
                        .map(Value::Object)
                        .collect(),
                    None => Vec::new(),
                };
                m.push(Value::array(0x43, party));
            }
            // GetPartyList (504, GETPARTYLIST 0x00672BA0, whose object argument is popped and ignored) is above; GETPARTYSIZE (398) is not in script.ldf.
            // GETPARTYSIZE (398, not in script.ldf; 0x0065E610 over ForScript_GETPARTYSIZE 0x0062F9D0): the object popped and ignored, the
            // length of the party's member list (the one GetPartyList copies); 0 with no party.
            GET_PARTY_SIZE => {
                m.pop_object()?;
                m.push(Value::Int(
                    crate::game::party::membership::members(self.world).len() as i32
                ));
            }
            // GetPartyPoolList: the party and every follower in its pool (party.rs).
            // GetPartyPoolList 0x00672AC0: nothing popped; the party's pool vector (+0x244, copied at 0x00672B1C) where the client
            // has a party (`g_clientExoApp`+0xD0 then its +0x58, the JZs at 0x00672B03 and 0x00672B0A: `get_party`), else the
            // empty vector made at 0x00672AE9; pushed as an object array (0x00672B3F).
            GET_PARTY_POOL_LIST => {
                let pool = match crate::game::party::membership::get_party(self.world) {
                    Some(_) => crate::game::party::membership::pool(self.world)
                        .into_iter()
                        .map(Value::Object)
                        .collect(),
                    None => Vec::new(),
                };
                m.push(Value::array(0x43, pool));
            }
            TO_STRING => {
                // ToString 0x00668F30: an int as "%ld", a float as "%f" (six decimals, cut at 30 characters; `ForScript_FloatToString` 0x004C2B80), an object as
                // its tag (the `CCObject`'s +0xB8 string, read at 0x00669037); any other type, a string too, is the text below.
                // An id `GetGameObjectById` (0x005D5840) finds no object for leaves the empty string (the JZ at 0x0066901F skips
                // the assign); one it finds that is no `CCObject` (the slot +0x18 cast null at 0x0066902C: the module, an area,
                // the party) is "OBJECT_INVALID" (0x00B082C0).
                let v = m.pop()?;
                let s = match v {
                    Value::Int(i) => i.to_string(),
                    Value::Float(f) => format!("{f:.6}").chars().take(30).collect(),
                    Value::Object(o) => match self.world.get(o) {
                        None => String::new(),
                        Some(x) if x.kind.is_object() => x.tag.clone(),
                        Some(_) => "OBJECT_INVALID".to_string(),
                    },
                    _ => "(can not cast variable to string)".to_string(),
                };
                m.push(Value::String(Arc::from(s)));
            }
            // LogTrace 0x006688A0: the int, the entry and the target popped in that order, any failed pop failing the command
            // (0x00668905, 0x00668928, 0x00668953) with nothing logged. The popped int is never read: the entry goes on the
            // Script channel ([`SCRIPT_LOG_CHANNEL`], 0x006689B5), and the target is looked up (0x0066897C) but never appears.
            // The line is Paragon's script trace's own form, as its other commands' are: the exe's file line (its format
            // 0x00B03AB0, the source file and line 0x00B082F8 and 0x10E6) is `ECLog`'s to shape.
            LOG_TRACE => {
                m.pop_int()?; // CALL 0x00A2F3C0 at 0x006688FA
                let entry = m.pop_string()?; // CALL 0x00A2F4C0 at 0x00668921
                m.pop_object()?; // CALL 0x00A2F6D0 at 0x0066894C
                self.log.push(format!("[{SCRIPT_LOG_CHANNEL}] {entry}")); // CALL 0x004BFA20 at 0x006689C7
            }
            // DEBUG_PrintToScreen 0x0064E290: three pops, nothing shown.
            DEBUG_PRINT_TO_SCREEN => {
                // DEBUG_PrintToScreen: to the log.
                let text = m.pop_string()?;
                m.pop_int()?;
                m.pop_float()?;
                self.log.push(format!("screen: {text}"));
            }
            // Warning 0x0064E450 (shared with SendToRunDatabase 174): pops the string, shows nothing.
            WARNING => {
                let s = m.pop_string()?;
                self.log.push(format!("warning: {s}"));
            }
            // IsStringEmpty 0x00657D80: handler (DAOLib dev/script_commands)
            IS_STRING_EMPTY => {
                let s = m.pop_string()?;
                m.push(Value::Int(s.is_empty().into()));
            }
            // GetArraySize 0x006608F0: handler (DAOLib dev/script_commands)
            GET_ARRAY_SIZE => match m.pop()? {
                Value::Array(_, elements) => m.push(Value::Int(elements.len() as i32)),
                // A value that is not an array has size 0, pushed as the command's answer (0x006609AD).
                _ => m.push(Value::Int(0)),
            },
            // GetGameMode (0x0065E490, DAOLib dev/script_commands/game_modes.md): the mode as the
            // last switch set it, GM_EXPLORE at first; in GM_FLYCAM (6) the mode it was switched
            // from, so a script never sees FlyCam unless FlyCam followed FlyCam.
            GET_GAME_MODE => {
                let ui = &self.world.interface;
                let mode = if ui.game_mode == GameMode::FlyCam {
                    ui.previous_game_mode
                } else {
                    ui.game_mode
                };
                m.push(Value::Int(mode as i32));
            }
            // GetGameDifficulty (0x00654CB0, DAOLib dev/script_commands/actionsys.md): the client options' difficulty,
            // which the host puts here (gui_options.rs); GAME_DIFFICULTY_NORMAL, 1, without one.
            GET_GAME_DIFFICULTY => m.push(Value::Int(self.world.interface.game_difficulty)),
            GET_CREATURE_GORE_LEVEL => {
                // GetCreatureGoreLevel (0x0065D5D0, bio_appearance.md): a creature's gore (its
                // appearance's +0x180); 0.0 for anything else. The exe answers 0.0 when the gore option is off:
                // the option is `ShowGore`, the client options' byte at +0x88 (`[0x00C32938]+0x88` read by
                // 0x00838210; registered with the id 0x4F7C9 just before `ShowTutorials`, +0x98: [I], strong;
                // bio_appearance.md): the host's `interface.show_gore`.
                let o = m.pop_object()?;
                let v = self.world.gore_level(o);
                m.push(Value::Float(v));
            }
            SET_CREATURE_GORE_LEVEL => {
                // SetCreatureGoreLevel (0x0065D650, bio_appearance.md): on a creature, within 0
                // and 1 (CAppearance::SetGore stores 1.0 for a NaN, 0x0065D6AD: its compare is unordered); the model's
                // blood is the host's to draw from it.
                let o = m.pop_object()?;
                let g = m.pop_float()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.set_gore(g); // CALL 0x00747C40 in 0x0065D650
                }
            }
            // GetLowResTimer: the game's clock in milliseconds.
            // GetLowResTimer 0x0064E960 pushes GetTickCount() (ms since Windows started); the world clock stands in.
            GET_LOW_RES_TIMER => m.push(Value::Int((self.world.now * 1000.0) as i32)),
            IS_DEAD => {
                let o = m.pop_object()?;
                // IsDead (0x0065A3A0 -> 0x00695300): the slot +0x120's health, GetHealth's, at or
                // below 0; an invalid object, 0. There is no dead flag.
                self.property_rows();
                m.push(Value::Int(self.world.is_dead(o).into()));
            }
            // GetPlotResRef 0x0065FD30 (ForScript_GetPlotResRef 0x0075F070, over PlotManager::FindPlot 0x0075E850, which takes a GUID or a resref)
            GET_PLOT_RES_REF => {
                // GetPlotResRef: the plot's resref; "" for a plot not known (wrappers_h then
                // names it by what it was given).
                let plot = m.pop_string()?;
                let resref = self.plot(&plot).map(|p| p.resref.clone()).unwrap_or_default();
                m.push(Value::String(Arc::from(resref)));
            }
            // GetPlotEntryName 0x00660390: handler (DAOLib dev/script_commands)
            GET_PLOT_ENTRY_NAME => {
                // GetPlotEntryName: the plot's name, its id in the talk table; -1 for none.
                let plot = m.pop_string()?;
                let name = self.plot(&plot).map_or(-1, |p| p.name as i32);
                m.push(Value::Int(name));
            }
            // GetPlotFlagName 0x0065FFB0 (PlotManager::GetFlagName 0x0075F420)
            GET_PLOT_FLAG_NAME => {
                // GetPlotFlagName: the flag's constant as the plot names it; "" for none.
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let name = self
                    .plot(&plot)
                    .and_then(|p| p.flag(flag).map(|f| f.name.clone()))
                    .unwrap_or_default();
                m.push(Value::String(Arc::from(name)));
            }
            // GetPartyPlotFlag 0x00660200: handler (DAOLib dev/script_commands)
            GET_PARTY_PLOT_FLAG => {
                // GetPartyPlotFlag(oParty, strPlot, nFlag, nCallScript): the object, the plot, the flag and nCallScript popped in
                // that order (0x00660255, 0x00660280, 0x006602BB, 0x006602D6), a failed pop the script's -639. The plot is read
                // from the client's party's plot manager (+0x210, 0x0066030D): `CClientExoApp::GetParty` (0x005D57C0), else
                // oParty's own `CCCreature::GetParty` (0x006A2CC0), which reads the same client party, so oParty decides
                // nothing. With no party nothing is read and FALSE is pushed (ESI zeroed at 0x00660233, the JZs at
                // 0x00660300 and 0x0066030B). The plot script's GET_PLOT event is given the command's caller as its owner
                // (`MOV EDX,[EDI+0x8]` at 0x00660323), as SetPartyPlotFlag's is.
                m.pop_object()?;
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let call_script = m.pop_int()? != 0;
                let set = crate::game::party::membership::get_party(self.world).is_some()
                    && self.plot_flag(&plot, flag, m.caller, call_script); // CALL 0x0075EA60 at 0x00660337
                m.push(Value::Int(set.into())); // CALL 0x00A2D650 at 0x00660346
            }
            SET_PARTY_PLOT_FLAG => {
                // SetPartyPlotFlag (0x0065FB90, DAOLib dev/script_commands/plotman.md): oParty is
                // not read while there is a party (there always is here); the plot event's object
                // 0 is the calling script's OBJECT_SELF; any non-zero value is TRUE. A plot the
                // party's plot manager doesn't know: nothing. The fifth argument is popped by the exe only where the
                // instruction's count is above 4, else 0 (`Functions::call` puts the 0 in for a shorter call).
                m.pop_object()?;
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let value = m.pop_int()? != 0;
                let call_script = m.pop_int()? != 0;
                if self.plot(&plot).is_some() {
                    self.set_plot_flag(&plot, flag, value, m.caller, call_script);
                }
            }
            GET_CREATURE_PROPERTY => {
                let o = m.pop_object()?;
                let property = m.pop_int()?;
                let kind = m.pop_int()?;
                // GetCreatureProperty (over 0x0066CF60): the result starts at -1.0 and only a creature (0x0066CFC3)
                // and a kind of 1 to 4 (0x0066CFE9) write it, with the total worked out as the engine does (properties.rs).
                let creature = self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature);
                let known_kind = (1..=4).contains(&kind); // 0x0066CF60
                let v = if creature && known_kind {
                    self.property(o, property, kind).unwrap_or(-1.0)
                } else {
                    -1.0
                };
                m.push(Value::Float(v));
            }
            GET_CREATURE_PROPERTY_TYPE => {
                // GetCreaturePropertyType (0x0066D120, over ForScript_GetCreaturePropertyType 0x0066C770: ids below 1000 the creature's own store, 1000 to 1999 a second one, 2000 and up the party's, the property object's class answering): the
                // class of the property object the creature's store built from properties.gda's
                // Type (PROPERTY_TYPE_*: attribute 1, simple 2, depletable 3, derived 4);
                // 0 for anything not a creature or a property the store has not (properties.rs's
                // rows; none with no tables at hand).
                let o = m.pop_object()?;
                let property = m.pop_int()?;
                let creature = self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature);
                let rows = self.property_rows();
                let v = match rows.get(&property).map(|r| r.kind) {
                    Some(_) if !creature => 0,
                    Some(kind) => crate::world::properties::kind_id(kind),
                    None => 0,
                };
                m.push(Value::Int(v));
            }
            // SetCreatureProperty 0x00669890: handler (DAOLib dev/script_commands)
            SET_CREATURE_PROPERTY => {
                use crate::world::properties::{MODIFIER, TOTAL};
                let o = m.pop_object()?;
                let property = m.pop_int()?;
                let value = m.pop_float()?;
                let kind = m.pop_int()?;
                // Only a creature (`GetCreatureById` 0x005D58C0, the JZ at 0x00669907) and a kind of 1 to 4 (the jump
                // table's bound, `ADD EAX,-1; CMP EAX,3; JA` at 0x00669923) reach a setter: TOTAL and BASE `SetBase`, CURRENT
                // `SetCurrent`, MODIFIER `SetModifier`. Anything else writes nothing and notifies nothing.
                let creature = self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature);
                if creature && (TOTAL..=MODIFIER).contains(&kind) {
                    self.set_property(o, property, kind, value);
                }
            }
            // GetM2DAString 0x00653EF0, GetM2DAResource 0x00654150, GetM2DAFloat 0x006547C0: handler (DAOLib dev/script_commands)
            GET_M2DA_STRING | GET_M2DA_RESOURCE | GET_M2DA_FLOAT | GET_M2DA_INT => {
                let table = m.pop_int()?;
                let popped = m.pop_string()?;
                let row = m.pop_int()?;
                let file = m.pop_string()?;
                // The column is cut of spaces and tabs at its ends (`ECString::Trim` with 0x00ADEE0C: 0x0065404E in
                // GetM2DAString, 0x006542AB, 0x0065461E, 0x006548F0) and lowered (`String::ToLowerAscii` 0x004C3970) into the
                // CRC-32 the table's getter takes (0x004C1150); the host's column hash lowers it, the cut is here. A column
                // of only spaces and tabs, or none, makes the exe's `substr` throw: it is handed on as it was.
                let column = crate::trim(&popped, &crate::SPACE_AND_TAB).unwrap_or(&popped);
                // No data tables (no rules loaded) is no table found: the command's own empty answer is pushed (0x0065424E,
                // GetM2DAString's `JZ` at 0x0065400F: the lookup is skipped, not the push).
                let data = self.data;
                m.push(match command {
                    GET_M2DA_INT => Value::Int(data.and_then(|d| d.m2da_int(table, column, row, &file)).unwrap_or(0)),
                    GET_M2DA_FLOAT => Value::Float(
                        data.and_then(|d| d.m2da_float(table, column, row, &file))
                            .unwrap_or(0.0),
                    ),
                    GET_M2DA_RESOURCE => Value::Resource(Arc::from(
                        data.and_then(|d| d.m2da_string(table, column, row, &file))
                            .unwrap_or_default(),
                    )),
                    _ => Value::String(Arc::from(
                        data.and_then(|d| d.m2da_string(table, column, row, &file))
                            .unwrap_or_default(),
                    )),
                });
            }
            // GetM2DAColumns: 0 where the table is not there.
            // GetM2DAColumns 0x00654AE0: handler (DAOLib dev/script_commands)
            GET_M2DA_COLUMNS => {
                let table = m.pop_int()?;
                let columns = self.data.and_then(|d| d.m2da_columns(table));
                m.push(Value::Int(columns.unwrap_or(0)));
            }
            // GetTlkTableString 0x00654B50: the talk table's string of the id, empty where there is none (the lookup's
            // failure leaves the empty string the push reads, 0x00654C28).
            GET_TLK_TABLE_STRING => {
                let id = m.pop_int()?;
                // The gender is popped and answers nothing: the exe makes one other than 0 or 1 a 0 (0x00654BFA, 0x00654C05)
                // and stores it as the table's current gender (+0x1C, 0x00654C17), but `CTlkTable::GetString` (0x004E4990) is
                // handed the id alone (its third argument the constant 0, 0x00654C1A) and walks its tables in order without
                // reading +0x1C; the hero's gender ordered those tables (`Talks::set_female`).
                m.pop_int()?;
                let s = self.data.and_then(|d| d.string(id));
                m.push(Value::String(Arc::from(s.unwrap_or_default())));
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the game-state functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
        return Some(args);
    }
    Some(match command {
        GET_HERO | GET_PARTY_LEADER | GET_GAME_MODE | GET_LOW_RES_TIMER | GET_GAME_DIFFICULTY | GET_PARTY_POOL_LIST => {
            0
        }
        SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY => 1, // SetCreaturesGlobalMaxTimeBeforeDecay
        GET_CREATURE_GORE_LEVEL => 1,                    // GetCreatureGoreLevel
        SET_CREATURE_GORE_LEVEL => 2, // SetCreatureGoreLevel                                   // GetHero, GetPartyLeader, GetGameMode
        IS_HERO | IS_FOLLOWER | GET_FOLLOWER_STATE | GET_PARTY_SIZE | GET_PARTY | GET_PARTY_LIST | TO_STRING
        | WARNING | IS_STRING_EMPTY | GET_ARRAY_SIZE | IS_DEAD | GET_APPEARANCE_TYPE | GET_NAME => 1,
        GET_PLOT_RES_REF | GET_PLOT_ENTRY_NAME => 1, // GetPlotResRef, GetPlotEntryName
        GET_PLOT_FLAG_NAME => 2,                     // GetPlotFlagName
        LOG_TRACE => 3,                              // LogTrace
        DEBUG_PRINT_TO_SCREEN => 3,                  // DEBUG_PrintToScreen
        GET_CREATURE_PROPERTY => 3,                  // GetCreatureProperty
        GET_CREATURE_PROPERTY_TYPE => 2,             // GetCreaturePropertyType
        SET_CREATURE_PROPERTY => 4,                  // SetCreatureProperty
        GET_PARTY_PLOT_FLAG => 4,                    // GetPartyPlotFlag
        SET_PARTY_PLOT_FLAG => 5,                    // SetPartyPlotFlag
        SEND_GAME_EVENT_RUN_DATABASE => 8,           // SendGameEventRunDatabase
        GET_M2DA_COLUMNS => 1,                       // GetM2DAColumns
        GET_TLK_TABLE_STRING => 2,                   // GetTlkTableString
        GET_M2DA_STRING | GET_M2DA_RESOURCE | GET_M2DA_FLOAT | GET_M2DA_INT => 4, // GetM2DAString, Float, Int
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{call, creature, set_health, world};
    use crate::world::World;
    use crate::world::properties::{BASE, CURRENT, MODIFIER, PARTY_FIRST, TOTAL};

    /// A world with the hero and three followers set ACTIVE, UNAVAILABLE and SUSPENDED, in that order, and a creature with
    /// no follower state.
    fn world_with_pool() -> (World, [u32; 4]) {
        use crate::game::party::membership::ACTIVE;
        use crate::game::party::membership::SUSPENDED;
        use crate::game::party::membership::UNAVAILABLE;
        use crate::game::party::membership::set_follower_state;
        let (mut w, area) = world();
        let hero = w.hero();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        let s = creature(&mut w, area, 0, Vec3::ZERO);
        creature(&mut w, area, 0, Vec3::ZERO);
        set_follower_state(&mut w, a, ACTIVE);
        set_follower_state(&mut w, b, UNAVAILABLE);
        set_follower_state(&mut w, s, SUSPENDED);
        (w, [hero, a, b, s])
    }

    fn party_pool_list(w: &mut World, below: &[Value]) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call_counted(w, hero, GET_PARTY_POOL_LIST, below, 0)
    }

    /// `ScriptCommand::GETPARTYPOOLLIST` (0x00672AC0): nothing is popped, and one object array is pushed (0x00672B3F); a
    /// value beneath is left under it.
    #[test]
    fn get_party_pool_list_0x00672ac0_pops_nothing_and_pushes_one_object_array() {
        let (mut w, [hero, ..]) = world_with_pool();
        let stack = party_pool_list(&mut w, &[Value::Int(7)]);
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], Value::Int(7));
        assert!(matches!(&stack[1], Value::Array(0x43, list) if list.to_vec().first() == Some(&Value::Object(hero))));
    }

    /// 0x00672AC0: with a party, the party's pool vector (+0x244, copied at 0x00672B1C), the hero first, each follower in
    /// the pool whatever its pooled state; a creature with no follower state is not in it.
    #[test]
    fn get_party_pool_list_0x00672ac0_answers_the_pool_with_every_pooled_state() {
        let (mut w, pool) = world_with_pool();
        let objects = pool.iter().map(|&o| Value::Object(o)).collect();
        assert_eq!(party_pool_list(&mut w, &[]), [Value::array(0x43, objects)]);
    }

    /// 0x00672AC0: with no party (the `JZ`s at 0x00672B03 and 0x00672B0A), the empty vector made at 0x00672AE9 is pushed,
    /// pooled followers or not.
    #[test]
    fn get_party_pool_list_0x00672ac0_answers_an_empty_array_with_no_party() {
        let (mut w, _) = world_with_pool();
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&w), None);
        assert_eq!(party_pool_list(&mut w, &[]), [Value::array(0x43, Vec::new())]);
    }

    fn party_list(w: &mut World, cells: &[Value]) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call_counted(w, hero, GET_PARTY_LIST, cells, 1)
    }

    /// `ScriptCommand::GETPARTYLIST` (0x00672BA0): one object popped (0x00672BCF) and one object array pushed (0x00672C5E);
    /// a value beneath the argument is left under the answer.
    #[test]
    fn get_party_list_0x00672ba0_pops_one_object_and_pushes_one_object_array() {
        let (mut w, [hero, a, ..]) = world_with_pool();
        let stack = party_list(&mut w, &[Value::Object(hero), Value::Int(7)]);
        let members = vec![Value::Object(hero), Value::Object(a)];
        assert_eq!(stack, [Value::Int(7), Value::array(0x43, members)]);
    }

    /// 0x00672BA0: the popped object is never read; the hero, a follower out of the party and no object answer the same.
    #[test]
    fn get_party_list_0x00672ba0_ignores_the_object_it_pops() {
        let (mut w, [hero, a, b, _]) = world_with_pool();
        let members = vec![Value::Object(hero), Value::Object(a)];
        for o in [hero, b, OBJECT_INVALID] {
            assert_eq!(
                party_list(&mut w, &[Value::Object(o)]),
                [Value::array(0x43, members.clone())],
                "{o}"
            );
        }
    }

    /// 0x00672BA0: with a party, its member vector (+0x234, copied at 0x00672C24): the active members, the hero first;
    /// the pooled followers UNAVAILABLE and SUSPENDED are not in it.
    #[test]
    fn get_party_list_0x00672ba0_answers_the_active_members_alone() {
        let (mut w, [hero, a, b, s]) = world_with_pool();
        let stack = party_list(&mut w, &[Value::Object(hero)]);
        let [Value::Array(0x43, list)] = stack.as_slice() else {
            panic!("one object array");
        };
        assert_eq!(list.to_vec(), [Value::Object(hero), Value::Object(a)]);
        assert!(!list.to_vec().contains(&Value::Object(b)) && !list.to_vec().contains(&Value::Object(s)));
    }

    /// 0x00672BA0: with no party (the `JZ`s at 0x00672C11 and 0x00672C18), the empty vector made at 0x00672BF6 is pushed.
    #[test]
    fn get_party_list_0x00672ba0_answers_an_empty_array_with_no_party() {
        let (mut w, [hero, ..]) = world_with_pool();
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&w), None);
        assert_eq!(
            party_list(&mut w, &[Value::Object(hero)]),
            [Value::array(0x43, Vec::new())]
        );
    }

    /// A world whose property rows are 1 an attribute, 2 a simple one, 7 a depletable, 9 a derived one and 2000 a party-wide
    /// simple one, with a creature and a placeable in it.
    fn world_with_property_rows() -> (World, u32, u32) {
        use crate::world::properties::{Kind, Row, Rows};
        let (mut w, area) = world();
        let row = |kind| Row {
            kind,
            min: 0.0,
            max: 100.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        let rows: Rows = [
            (1, row(Kind::Attribute)),
            (2, row(Kind::Simple)),
            (crate::game::combat::HEALTH, row(Kind::Depletable)),
            (9, row(Kind::Derived)),
            (PARTY_FIRST, row(Kind::Simple)),
        ]
        .into_iter()
        .collect();
        w.property_rows = Some(Arc::new(rows));
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 0.0, 0.0));
        (w, c, placeable)
    }

    fn get_property_type(w: &mut World, o: u32, property: i32) -> Vec<Value> {
        let hero = w.hero();
        call(
            w,
            hero,
            GET_CREATURE_PROPERTY_TYPE,
            &[Value::Object(o), Value::Int(property)],
        )
    }

    /// `ScriptCommand::GETCREATUREPROPERTYTYPE` (0x0066D120): the object is popped first (0x0066D12D), then the property
    /// (0x0066D14C), and one integer is pushed (0x0066D19E).
    #[test]
    fn get_creature_property_type_0x0066d120_pops_the_object_then_the_property_and_pushes_one_int() {
        use crate::world::properties::{Kind, kind_id};
        let (mut w, c, _) = world_with_property_rows();
        assert_eq!(get_property_type(&mut w, c, 2), [Value::Int(kind_id(Kind::Simple))]);
    }

    /// 0x0066D120: a creature's property answers its class from `ForScript_GetCreaturePropertyType` (0x0066C770, called at
    /// 0x0066D18F): attribute 1, simple 2, depletable 3, derived 4.
    #[test]
    fn get_creature_property_type_0x0066d120_answers_the_class_of_a_creatures_property() {
        use crate::world::properties::{Kind, kind_id};
        let (mut w, c, _) = world_with_property_rows();
        for (property, kind) in [
            (1, Kind::Attribute),
            (2, Kind::Simple),
            (crate::game::combat::HEALTH, Kind::Depletable),
            (9, Kind::Derived),
        ] {
            assert_eq!(
                get_property_type(&mut w, c, property),
                [Value::Int(kind_id(kind))],
                "{property}"
            );
        }
    }

    /// 0x0066D120: anything `GetCreatureById` (0x005D58C0) finds no creature for pushes 0 (`XOR EDI,EDI` at 0x0066D165, the
    /// `JZ` at 0x0066D169), a property the rows hold too.
    #[test]
    fn get_creature_property_type_0x0066d120_answers_0_for_anything_not_a_creature() {
        let (mut w, _, placeable) = world_with_property_rows();
        assert_eq!(get_property_type(&mut w, placeable, 1), [Value::Int(0)]);
        assert_eq!(get_property_type(&mut w, OBJECT_INVALID, 1), [Value::Int(0)]);
    }

    /// 0x0066D120: an id the sets hold no property for answers 0x0066C770's 0, a negative one too.
    #[test]
    fn get_creature_property_type_0x0066d120_answers_0_for_a_property_the_creature_has_not() {
        let (mut w, c, _) = world_with_property_rows();
        for property in [3, 1500, PARTY_FIRST + 1, -1] {
            assert_eq!(get_property_type(&mut w, c, property), [Value::Int(0)], "{property}");
        }
    }

    /// 0x0066D120 over 0x0066C808: a party id (2000 and up) answers the party-wide property's class whichever creature asks.
    #[test]
    fn get_creature_property_type_0x0066d120_answers_a_party_propertys_class_for_any_creature() {
        use crate::world::properties::{Kind, kind_id};
        let (mut w, c, _) = world_with_property_rows();
        let hero = w.hero();
        for o in [c, hero] {
            assert_eq!(
                get_property_type(&mut w, o, PARTY_FIRST),
                [Value::Int(kind_id(Kind::Simple))]
            );
        }
    }

    /// A creature with property 1 (an attribute) at base 10 and modifier 3, and its health's current at 25.
    fn creature_with_properties() -> (World, u32, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let o = w.get_mut(c).unwrap();
        o.properties.insert((1, BASE), 10.0);
        o.properties.insert((1, MODIFIER), 3.0);
        set_health(&mut w, c, 25.0);
        (w, area, c)
    }

    fn get_property(w: &mut World, o: u32, property: i32, kind: i32) -> Vec<Value> {
        let hero = w.hero();
        call(
            w,
            hero,
            GET_CREATURE_PROPERTY,
            &[Value::Object(o), Value::Int(property), Value::Int(kind)],
        )
    }

    /// `ScriptBackend::GetCreatureProperty` (0x0066CF60): the object is popped first (0x0066CF6E), then the property
    /// (0x0066CF8C), then the value kind (0x0066CFA8): property 1's base, not property 2's total.
    #[test]
    fn get_creature_property_0x0066cf60_pops_the_object_then_the_property_then_the_kind() {
        let (mut w, _, c) = creature_with_properties();
        assert_eq!(get_property(&mut w, c, 1, BASE), [Value::Float(10.0)]);
    }

    /// 0x0066CF60: kind 1 answers `CreatureProperties::GetTotal` (0x006435C0, the case at 0x0066CFF6): base and modifier.
    #[test]
    fn get_creature_property_0x0066cf60_kind_1_answers_the_total() {
        let (mut w, _, c) = creature_with_properties();
        assert_eq!(get_property(&mut w, c, 1, TOTAL), [Value::Float(13.0)]);
    }

    /// 0x0066CF60: kind 2 answers `CreatureProperties::GetBase` (0x006436B0, the case at 0x0066D01C).
    #[test]
    fn get_creature_property_0x0066cf60_kind_2_answers_the_base() {
        let (mut w, _, c) = creature_with_properties();
        assert_eq!(get_property(&mut w, c, 1, BASE), [Value::Float(10.0)]);
    }

    /// 0x0066CF60: kind 3 answers `CreatureProperties::GetCurrent` (0x006437A0, the case at 0x0066D042).
    #[test]
    fn get_creature_property_0x0066cf60_kind_3_answers_the_current() {
        let (mut w, _, c) = creature_with_properties();
        assert_eq!(
            get_property(&mut w, c, crate::game::combat::HEALTH, CURRENT),
            [Value::Float(25.0)]
        );
    }

    /// 0x0066CF60: kind 4 answers `CreatureProperties::GetModifier` (0x00643890, the case at 0x0066D068).
    #[test]
    fn get_creature_property_0x0066cf60_kind_4_answers_the_modifier() {
        let (mut w, _, c) = creature_with_properties();
        assert_eq!(get_property(&mut w, c, 1, MODIFIER), [Value::Float(3.0)]);
    }

    /// 0x0066CF60: the getters' party split (an id of 2000 and up, GetTotal's `CMP EDI,0x7d0` at 0x00643606) reads the one
    /// party-wide set, whichever creature is asked.
    #[test]
    fn get_creature_property_0x0066cf60_reads_a_party_id_from_the_party_set() {
        let (mut w, _, c) = creature_with_properties();
        w.party_properties.insert((PARTY_FIRST, BASE), 5.0);
        assert_eq!(get_property(&mut w, c, PARTY_FIRST, TOTAL), [Value::Float(5.0)]);
    }

    /// 0x0066CF60: anything `GetCreatureById` (0x005D58C0) finds no creature for, a placeable or no object, skips every
    /// write (the `JZ` at 0x0066CFC3), and the answer stays -1.0.
    #[test]
    fn get_creature_property_0x0066cf60_answers_minus_one_for_anything_not_a_creature() {
        let (mut w, area, _) = creature_with_properties();
        let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(placeable).unwrap().properties.insert((1, BASE), 10.0);
        assert_eq!(get_property(&mut w, placeable, 1, BASE), [Value::Float(-1.0)]);
        assert_eq!(get_property(&mut w, OBJECT_INVALID, 1, BASE), [Value::Float(-1.0)]);
    }

    /// 0x0066CF60: a kind outside 1 to 4 falls past the jump table's bound (`ADD EAX,-1; CMP EAX,3; JA` at 0x0066CFE3 to
    /// 0x0066CFE9), and the answer stays -1.0.
    #[test]
    fn get_creature_property_0x0066cf60_answers_minus_one_for_a_kind_outside_1_to_4() {
        let (mut w, _, c) = creature_with_properties();
        for kind in [0, 5, -1] {
            assert_eq!(get_property(&mut w, c, 1, kind), [Value::Float(-1.0)], "kind {kind}");
        }
    }

    /// A host whose placeable type 7's model lists two use-point nodes, `UserPoint01` then `UserPoint02`; no other type has any.
    struct TwoUsePoints;

    impl Data for TwoUsePoints {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn use_points(&self, appearance: i32) -> Vec<Vec3> {
            if appearance == 7 {
                vec![Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)]
            } else {
                Vec::new()
            }
        }
    }

    /// `GraphicsStructures::Object::GetUsePointNode` (0x00547FA0): an index below the count gives the node at that index,
    /// in the order the model lists them (begin + index * 4).
    #[test]
    fn get_use_point_node_gives_the_node_at_an_index_in_the_list() {
        let points = TwoUsePoints.use_points(7);
        assert_eq!(points.first(), Some(&Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(points.get(1), Some(&Vec3::new(4.0, 5.0, 6.0)));
    }

    /// 0x00547FA0: an index at or past the count gives no node; the compare is unsigned, so no index wraps onto one.
    #[test]
    fn get_use_point_node_gives_none_at_or_past_the_count() {
        let points = TwoUsePoints.use_points(7);
        assert_eq!(points.get(2), None);
        assert_eq!(points.get(3), None);
        assert_eq!(points.get(usize::MAX), None);
    }

    /// 0x00547FA0: a model with no use-point list gives no node for any index, 0 included.
    #[test]
    fn get_use_point_node_gives_none_where_the_model_has_no_list() {
        let points = TwoUsePoints.use_points(8);
        assert_eq!(points.first(), None);
        assert_eq!(points.get(1), None);
        assert!(HumanSpaces.use_points(7).is_empty());
    }

    /// ToString (TO_STRING) of a float, as a script gets it: the text `ForScript_FloatToString` 0x004C2B80 makes.
    fn float_to_string(f: f32) -> String {
        let mut world = crate::world::World::default();
        let script = Arc::new(crate::scripting::machine::Script::assemble(
            "test",
            vec![
                crate::scripting::machine::Op::Const(Value::Float(f)),
                crate::scripting::machine::Op::Action {
                    command: TO_STRING,
                    args: 1,
                },
                crate::scripting::machine::Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        match machine.stack() {
            [Value::String(s)] => s.to_string(),
            stack => panic!("ToString left {stack:?}"),
        }
    }

    /// 0x004C2B80 formats the float, widened to a double, with "%f" (0x00AF02D4): no padding, a '-' only when
    /// negative, the integer part, '.', and exactly six decimals rounded from the value.
    #[test]
    fn float_to_string_0x004c2b80_writes_percent_f_with_six_decimals() {
        assert_eq!(float_to_string(1.5), "1.500000");
        assert_eq!(float_to_string(-2.25), "-2.250000");
        assert_eq!(float_to_string(0.0), "0.000000");
        assert_eq!(float_to_string(3.0), "3.000000");
        // 0.1 as a float is 0.100000001490116...: six decimals hide the error.
        assert_eq!(float_to_string(0.1), "0.100000");
        // 1234.5678 as a float is 1234.5677490234375: rounded at the sixth decimal.
        assert_eq!(float_to_string(1234.5678), "1234.567749");
        // Below half a millionth: all zeros, the sign kept.
        assert_eq!(float_to_string(1e-7), "0.000000");
        assert_eq!(float_to_string(-1e-7), "-0.000000");
    }

    /// 0x004C2B80's buffer count is 31 units (EDX = 0x1F at 0x004C2BA3): text of 31 units or more is cut to its first
    /// 30, the CRT terminating it in the last slot (0x008E78D8), with no failure. The head is the value's digits.
    #[test]
    fn float_to_string_0x004c2b80_cuts_text_past_thirty_units_to_thirty() {
        // 1e30 as a float is 1000000015047466219876688855040: 31 integer digits, then ".000000".
        let s = float_to_string(1e30);
        assert_eq!(s.chars().count(), 30, "{s}");
        assert!(s.starts_with("10000000150474662"), "{s}");
        assert!(!s.contains('.'), "{s}");
        let s = float_to_string(-1e30);
        assert_eq!(s.chars().count(), 30, "{s}");
        assert!(s.starts_with("-10000000150474662"), "{s}");
        // 1e23 as a float is 99999997781963083612160 (23 digits): with its '-' and ".000000" 31 units, the last decimal
        // cut.
        let s = float_to_string(-1e23);
        assert_eq!(s.chars().count(), 30, "{s}");
        assert!(s.starts_with("-9999999778196308"), "{s}");
        assert!(s.ends_with(".00000"), "{s}");
    }

    /// 0x004C2B80: text of 30 units or fewer fits with its terminator (0x008E7891 to 0x008E78B9) and is given whole.
    #[test]
    fn float_to_string_0x004c2b80_keeps_text_of_thirty_units_or_fewer_whole() {
        assert_eq!(float_to_string(12345678.0), "12345678.000000");
        assert_eq!(float_to_string(-16777216.0), "-16777216.000000");
        // 1e22 as a float is 9999999778196308361216 (22 digits): 29 units in all.
        let s = float_to_string(1e22);
        assert_eq!(s.chars().count(), 29, "{s}");
        assert!(s.starts_with("9999999778196308"), "{s}");
        assert!(s.ends_with(".000000"), "{s}");
        // 1e23 as a float, 23 digits: exactly 30 units, kept whole.
        let s = float_to_string(1e23);
        assert_eq!(s.chars().count(), 30, "{s}");
        assert!(s.starts_with("9999999778196308"), "{s}");
        assert!(s.ends_with(".000000"), "{s}");
    }

    /// A talk table holding two strings: 42 "Ostagar" and 43 "Lothering"; no other id.
    struct TwoStrings;

    impl Data for TwoStrings {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn string(&self, id: i32) -> Option<String> {
            match id {
                42 => Some("Ostagar".to_owned()),
                43 => Some("Lothering".to_owned()),
                _ => None,
            }
        }
    }

    /// A script that pushes 7, then `args` (the last pushed is the first popped), then calls GetTlkTableString with
    /// [`TwoStrings`] as the talk table: whether the run ended without an error, and the stack it leaves.
    fn tlk_table_string(args: Vec<Value>) -> (bool, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut world = crate::world::World::default();
        let mut ops = vec![Op::Const(Value::Int(7))];
        ops.extend(args.into_iter().map(Op::Const));
        ops.push(Op::Action {
            command: GET_TLK_TABLE_STRING,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut world);
        functions.data = Some(&TwoStrings);
        let run = machine.run(&script, &mut functions).is_ok();
        (run, machine.stack().to_vec())
    }

    /// GetTlkTableString(id, gender) as a script calls it: the gender pushed first, the id last.
    fn get_tlk_table_string(id: i32, gender: i32) -> (bool, Vec<Value>) {
        tlk_table_string(vec![Value::Int(gender), Value::Int(id)])
    }

    /// 0x00654BA8 pops the id first (it is handed to `CTlkTable::GetString`, 0x00654C13), 0x00654BE4 the gender second;
    /// both are taken off and one string is pushed, the cell beneath left where it was.
    #[test]
    fn get_tlk_table_string_0x00654b50_pops_the_id_then_the_gender_and_pushes_one_string() {
        assert_eq!(arity(GET_TLK_TABLE_STRING), Some(2));
        let (run, stack) = get_tlk_table_string(43, 0);
        assert!(run);
        assert_eq!(stack, [Value::Int(7), Value::String(Arc::from("Lothering"))]);
        // The id is the cell on top: swapped, 0 is the id (no string) and 43 the gender.
        let (run, stack) = tlk_table_string(vec![Value::Int(43), Value::Int(0)]);
        assert!(run);
        assert_eq!(stack, [Value::Int(7), Value::String(Arc::from(""))]);
    }

    /// 0x00654C23 then 0x00654C41: the talk table's string of the id is pushed as a string.
    #[test]
    fn get_tlk_table_string_0x00654b50_pushes_the_talk_tables_string_of_the_id() {
        assert_eq!(get_tlk_table_string(42, 0).1[1], Value::String(Arc::from("Ostagar")));
        assert_eq!(get_tlk_table_string(43, 1).1[1], Value::String(Arc::from("Lothering")));
    }

    /// 0x00654C1A: `CTlkTable::GetString` is handed the id alone (its third argument the constant 0), so gender 0, 1, or
    /// one the exe turns into 0 (0x00654C07) all answer the same string.
    #[test]
    fn get_tlk_table_string_0x00654b50_answers_the_same_string_for_any_gender() {
        for gender in [0, 1, 2, -1, i32::MAX] {
            let (run, stack) = get_tlk_table_string(42, gender);
            assert!(run, "gender {gender}");
            assert_eq!(stack[1], Value::String(Arc::from("Ostagar")), "gender {gender}");
        }
    }

    /// 0x00654B84: the string pushed starts empty, and a lookup that finds nothing (GetString's 0) leaves it so: an id no
    /// table has, -1 among them, pushes "" and the command still succeeds (0x00654C85).
    #[test]
    fn get_tlk_table_string_0x00654b50_pushes_the_empty_string_for_an_id_no_table_has() {
        for id in [0, 44, -1] {
            let (run, stack) = get_tlk_table_string(id, 0);
            assert!(run, "id {id}");
            assert_eq!(stack, [Value::Int(7), Value::String(Arc::from(""))], "id {id}");
        }
        // No talk table at all: the same empty string.
        let mut world = crate::world::World::default();
        let script = Arc::new(crate::scripting::machine::Script::assemble(
            "test",
            vec![
                crate::scripting::machine::Op::Const(Value::Int(0)),
                crate::scripting::machine::Op::Const(Value::Int(42)),
                crate::scripting::machine::Op::Action {
                    command: GET_TLK_TABLE_STRING,
                    args: 2,
                },
                crate::scripting::machine::Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(&mut world)).unwrap();
        assert_eq!(machine.stack(), [Value::String(Arc::from(""))]);
    }

    /// 0x00654BAF and 0x00654BEB: a pop that fails (a cell that is no int, or no cell) fails the command (0xFFFFFD81)
    /// with nothing pushed; the run fails and its stack goes back to where it began.
    #[test]
    fn get_tlk_table_string_0x00654b50_fails_without_a_push_where_a_pop_fails() {
        // The id is no int: the first pop fails.
        let (run, stack) = tlk_table_string(vec![Value::Int(0), Value::String(Arc::from("42"))]);
        assert!(!run);
        assert!(!stack.contains(&Value::String(Arc::from("Ostagar"))), "{stack:?}");
        // The gender is no int: the second pop fails after the id's.
        let (run, stack) = tlk_table_string(vec![Value::Float(0.0), Value::Int(42)]);
        assert!(!run);
        assert!(!stack.contains(&Value::String(Arc::from("Ostagar"))), "{stack:?}");
    }

    /// A script that pushes the int 7, then `cell`, then calls GetAppearanceType, run on `world`: whether the run ended
    /// without an error, and the stack it leaves.
    fn appearance_type_of(world: &mut crate::world::World, cell: Value) -> (bool, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(cell),
                Op::Action {
                    command: GET_APPEARANCE_TYPE,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let run = machine.run(&script, &mut Functions::new(world)).is_ok();
        (run, machine.stack().to_vec())
    }

    /// GetAppearanceType's answer for a new object of `kind` whose appearance row is `appearance`.
    fn appearance_type(kind: ObjectType, appearance: i32) -> Value {
        let mut world = crate::world::World::default();
        let area = world.module();
        let o = world.add(kind, "o", "o", area, Vec3::ZERO);
        world.get_mut(o).unwrap().appearance = appearance;
        let (run, stack) = appearance_type_of(&mut world, Value::Object(o));
        assert!(run, "{kind:?}");
        assert_eq!(stack.len(), 2, "{kind:?}: {stack:?}");
        stack[1].clone()
    }

    /// GetAppearanceType 0x0065D6D0 pops one object (0x0065D6E0) and pushes one int (0x0065D74B): the cell beneath stays.
    #[test]
    fn get_appearance_type_0x0065d6d0_pops_one_object_and_pushes_one_int() {
        assert_eq!(arity(GET_APPEARANCE_TYPE), Some(1));
        let mut world = crate::world::World::default();
        let area = world.module();
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.get_mut(c).unwrap().appearance = 3;
        let (run, stack) = appearance_type_of(&mut world, Value::Object(c));
        assert!(run);
        assert_eq!(stack, [Value::Int(7), Value::Int(3)]);
    }

    /// 0x0065D740: a creature's appearance row, read as 16 bits zero-extended (MOVZX of +0x58).
    #[test]
    fn get_appearance_type_0x0065d6d0_answers_a_creatures_row_in_sixteen_bits() {
        assert_eq!(appearance_type(ObjectType::Creature, 0), Value::Int(0));
        assert_eq!(appearance_type(ObjectType::Creature, 12), Value::Int(12));
        assert_eq!(appearance_type(ObjectType::Creature, 0x8000), Value::Int(0x8000));
        assert_eq!(appearance_type(ObjectType::Creature, 0xFFFF), Value::Int(0xFFFF));
        assert_eq!(appearance_type(ObjectType::Creature, 0x1_0005), Value::Int(5));
    }

    /// 0x0065D722: a placeable's placeable_types row, read as 16 bits zero-extended (MOVZX of +0x4F0).
    #[test]
    fn get_appearance_type_0x0065d6d0_answers_a_placeables_row_in_sixteen_bits() {
        assert_eq!(appearance_type(ObjectType::Placeable, 40), Value::Int(40));
        assert_eq!(appearance_type(ObjectType::Placeable, 0xFFFF), Value::Int(0xFFFF));
        assert_eq!(appearance_type(ObjectType::Placeable, 0x2_0007), Value::Int(7));
    }

    /// 0x0065D715: only a creature or a placeable writes the answer, which starts at -1 (0x0065D6DD): any other kind
    /// answers -1 whatever row it holds.
    #[test]
    fn get_appearance_type_0x0065d6d0_answers_minus_one_for_any_other_kind() {
        for kind in [
            ObjectType::Item,
            ObjectType::Waypoint,
            ObjectType::Trigger,
            ObjectType::Sound,
        ] {
            assert_eq!(appearance_type(kind, 12), Value::Int(-1), "{kind:?}");
        }
        let mut world = crate::world::World::default();
        let module = world.module();
        let (run, stack) = appearance_type_of(&mut world, Value::Object(module));
        assert!(run);
        assert_eq!(stack, [Value::Int(7), Value::Int(-1)]);
    }

    /// 0x0065D707: an id that is no object (OBJECT_INVALID, or one never made) pushes the starting -1, and succeeds.
    #[test]
    fn get_appearance_type_0x0065d6d0_answers_minus_one_for_an_id_that_is_no_object() {
        let mut world = crate::world::World::default();
        for id in [OBJECT_INVALID, 0x7FFF_FFF0] {
            let (run, stack) = appearance_type_of(&mut world, Value::Object(id));
            assert!(run, "{id:#x}");
            assert_eq!(stack, [Value::Int(7), Value::Int(-1)], "{id:#x}");
        }
    }

    /// 0x0065D6E7: a top cell that is no object fails StackPopObject and the command (0xFFFFFD81), with no int pushed.
    #[test]
    fn get_appearance_type_0x0065d6d0_fails_without_a_push_where_the_cell_is_no_object() {
        let mut world = crate::world::World::default();
        for cell in [Value::Int(3), Value::String(Arc::from("c"))] {
            let (run, stack) = appearance_type_of(&mut world, cell.clone());
            assert!(!run, "{cell:?}");
            assert!(!stack.contains(&Value::Int(-1)), "{cell:?}: {stack:?}");
        }
    }

    /// A world holding a creature and a placeable, each with a gore of 0.25, and a script that pushes the int 7, then the
    /// cells `args(creature, placeable)` gives (the last pushed is the first popped), then calls SetCreatureGoreLevel:
    /// whether the run ended without an error, the stack it leaves, and the creature's and the placeable's gore after.
    fn set_creature_gore_level(args: impl Fn(u32, u32) -> Vec<Value>) -> (bool, Vec<Value>, f32, f32) {
        use crate::scripting::machine::{Op, Script};
        let mut world = crate::world::World::default();
        let area = world.module();
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        world.get_mut(c).unwrap().gore = 0.25;
        world.get_mut(p).unwrap().gore = 0.25;
        let mut ops = vec![Op::Const(Value::Int(7))];
        ops.extend(args(c, p).into_iter().map(Op::Const));
        ops.push(Op::Action {
            command: SET_CREATURE_GORE_LEVEL,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let run = machine.run(&script, &mut Functions::new(&mut world)).is_ok();
        let stack = machine.stack().to_vec();
        (run, stack, world.get(c).unwrap().gore, world.get(p).unwrap().gore)
    }

    /// The creature's gore after SetCreatureGoreLevel(creature, gore), as a script calls it: the gore pushed first.
    fn creature_gore_after(gore: f32) -> f32 {
        let (run, _, c, _) = set_creature_gore_level(|c, _| vec![Value::Float(gore), Value::Object(c)]);
        assert!(run, "gore {gore}");
        c
    }

    /// SetCreatureGoreLevel 0x0065D650 pops the object (0x0065D65D), then the float (0x0065D67C), and pushes nothing: the
    /// cell beneath is all that is left.
    #[test]
    fn set_creature_gore_level_0x0065d650_pops_the_object_then_the_float_and_pushes_nothing() {
        assert_eq!(arity(SET_CREATURE_GORE_LEVEL), Some(2));
        let (run, stack, c, _) = set_creature_gore_level(|c, _| vec![Value::Float(0.5), Value::Object(c)]);
        assert!(run);
        assert_eq!(stack, [Value::Int(7)]);
        assert_eq!(c, 0.5);
        // The object is the top cell: with the float on top the object pop fails.
        let (run, _, c, _) = set_creature_gore_level(|c, _| vec![Value::Object(c), Value::Float(0.5)]);
        assert!(!run);
        assert_eq!(c, 0.25);
    }

    /// 0x0065D6AD, `CAppearance::SetGore` 0x00747C40: the level is kept within 0 and 1; a value between is kept as given.
    #[test]
    fn set_creature_gore_level_0x0065d650_keeps_a_creatures_gore_within_zero_and_one() {
        assert_eq!(creature_gore_after(0.0), 0.0);
        assert_eq!(creature_gore_after(0.5), 0.5);
        assert_eq!(creature_gore_after(0.75), 0.75);
        assert_eq!(creature_gore_after(1.0), 1.0);
        assert_eq!(creature_gore_after(2.5), 1.0);
        assert_eq!(creature_gore_after(f32::INFINITY), 1.0);
        assert_eq!(creature_gore_after(-0.5), 0.0);
        assert_eq!(creature_gore_after(f32::NEG_INFINITY), 0.0);
    }

    /// 0x00747C4D: SetGore's compare with 1.0 is unordered for a NaN, and the jump it takes stores the 1.0 (0x00747C57).
    #[test]
    fn set_creature_gore_level_0x0065d650_makes_a_nan_gore_one() {
        assert_eq!(creature_gore_after(f32::NAN), 1.0);
    }

    /// 0x0065D699: `GetCreatureById` (0x005D58C0) answers none for anything but a creature, so a placeable, or an id that is
    /// no object, changes nothing, and the command still succeeds (0x0065D6C0).
    #[test]
    fn set_creature_gore_level_0x0065d650_leaves_anything_but_a_creature_untouched() {
        let (run, stack, c, p) = set_creature_gore_level(|_, p| vec![Value::Float(1.0), Value::Object(p)]);
        assert!(run);
        assert_eq!(stack, [Value::Int(7)]);
        assert_eq!((c, p), (0.25, 0.25));
        let (run, stack, c, p) = set_creature_gore_level(|_, _| vec![Value::Float(1.0), Value::Object(OBJECT_INVALID)]);
        assert!(run);
        assert_eq!(stack, [Value::Int(7)]);
        assert_eq!((c, p), (0.25, 0.25));
    }

    /// 0x0065D664 and 0x0065D683: a pop that fails (the object no object, or the gore no float) fails the command
    /// (0xFFFFFD81) and no gore is set.
    #[test]
    fn set_creature_gore_level_0x0065d650_sets_nothing_where_a_pop_fails() {
        let (run, _, c, _) = set_creature_gore_level(|_, _| vec![Value::Float(1.0), Value::Int(1)]);
        assert!(!run);
        assert_eq!(c, 0.25);
        let (run, _, c, _) = set_creature_gore_level(|c, _| vec![Value::Int(1), Value::Object(c)]);
        assert!(!run);
        assert_eq!(c, 0.25);
    }

    /// Fixture: an attribute property, neither health nor mana or stamina.
    const ATTRIBUTE: i32 = 1;

    /// A world whose property rows hold `ATTRIBUTE` as an attribute and health as a depletable, each 0 to 999; a
    /// creature in it at health 50 of 50 and a placeable holding the same health; and the creature's attribute at base 10.
    fn set_creature_property_world() -> (crate::world::World, u32, u32) {
        use crate::world::properties::{BASE, CURRENT, Kind, Row, Rows};
        let row = |kind| Row {
            kind,
            min: 0.0,
            max: 999.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        let mut rows = Rows::new();
        rows.insert(ATTRIBUTE, row(Kind::Attribute));
        rows.insert(crate::game::combat::HEALTH, row(Kind::Depletable));
        let mut world = crate::world::World {
            property_rows: Some(Arc::new(rows)),
            ..Default::default()
        };
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.get_mut(c).unwrap().state.insert("group", 0);
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            let props = &mut world.get_mut(o).unwrap().properties;
            props.insert((crate::game::combat::HEALTH, BASE), 50.0);
            props.insert((crate::game::combat::HEALTH, CURRENT), 50.0);
        }
        world.get_mut(c).unwrap().properties.insert((ATTRIBUTE, BASE), 10.0);
        (world, c, p)
    }

    /// A script that pushes the int 7, then `cells` (the last pushed is the first popped), then calls SetCreatureProperty:
    /// whether the run ended without an error, and the stack it leaves.
    fn run_set_creature_property(world: &mut crate::world::World, cells: Vec<Value>) -> (bool, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut ops = vec![Op::Const(Value::Int(7))];
        ops.extend(cells.into_iter().map(Op::Const));
        ops.push(Op::Action {
            command: SET_CREATURE_PROPERTY,
            args: 4,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let run = machine.run(&script, &mut Functions::new(world)).is_ok();
        (run, machine.stack().to_vec())
    }

    /// SetCreatureProperty(o, property, value, kind) as a script calls it: the kind pushed first, the object last.
    fn set_creature_property(world: &mut crate::world::World, o: u32, property: i32, value: f32, kind: i32) {
        let cells = vec![
            Value::Int(kind),
            Value::Float(value),
            Value::Int(property),
            Value::Object(o),
        ];
        let (run, stack) = run_set_creature_property(world, cells);
        assert!(run);
        assert_eq!(stack, [Value::Int(7)]);
    }

    fn property_of(world: &mut crate::world::World, o: u32, property: i32, kind: i32) -> Option<f32> {
        Functions::new(world).property(o, property, kind)
    }

    fn death_effects(world: &crate::world::World, o: u32) -> usize {
        world
            .get(o)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH && !e.invalid)
            .count()
    }

    /// 0x0066992B's jump table, cases 1 and 2 (0x00669932): TOTAL and BASE each set the base by `SetBase` 0x0071B230.
    #[test]
    fn set_creature_property_0x00669890_sets_the_base_for_total_and_base() {
        use crate::world::properties::{BASE, TOTAL};
        let (mut w, c, _) = set_creature_property_world();
        set_creature_property(&mut w, c, ATTRIBUTE, 12.0, TOTAL);
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(12.0));
        set_creature_property(&mut w, c, ATTRIBUTE, 15.0, BASE);
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(15.0));
    }

    /// Case 3 (0x00669958, `SetCurrent` 0x0071B320): a depletable's current is set, within its total.
    #[test]
    fn set_creature_property_0x00669890_sets_a_depletables_current_within_its_total() {
        use crate::game::combat::HEALTH;
        use crate::world::properties::CURRENT;
        let (mut w, c, _) = set_creature_property_world();
        set_creature_property(&mut w, c, HEALTH, 20.0, CURRENT);
        assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(20.0));
        set_creature_property(&mut w, c, HEALTH, 80.0, CURRENT);
        assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(50.0));
    }

    /// Case 4 (0x0066997E, `SetModifier` 0x0071B280): the modifier is set, the base kept.
    #[test]
    fn set_creature_property_0x00669890_sets_the_modifier() {
        use crate::world::properties::{BASE, MODIFIER};
        let (mut w, c, _) = set_creature_property_world();
        set_creature_property(&mut w, c, ATTRIBUTE, 5.0, MODIFIER);
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, MODIFIER), Some(5.0));
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(10.0));
    }

    /// The setters' flag 1 (`PUSH 0x1` at 0x00669960) reaches `NotifyPropertyChanged`: a creature's health set to 0 from
    /// above it kills, with a death effect.
    #[test]
    fn set_creature_property_0x00669890_notifies_a_health_of_0_as_a_death() {
        use crate::game::combat::HEALTH;
        use crate::world::properties::CURRENT;
        let (mut w, c, _) = set_creature_property_world();
        set_creature_property(&mut w, c, HEALTH, 0.0, CURRENT);
        assert!(w.creature_dead(c));
        assert_eq!(death_effects(&w, c), 1);
    }

    /// The setter reads the old current before it writes and notifies with it: a dead creature's health set above 0 is a
    /// revive, its death effect gone.
    #[test]
    fn set_creature_property_0x00669890_notifies_a_health_raised_from_0_as_a_revive() {
        use crate::game::combat::HEALTH;
        use crate::world::properties::CURRENT;
        let (mut w, c, _) = set_creature_property_world();
        set_creature_property(&mut w, c, HEALTH, 0.0, CURRENT);
        assert_eq!(death_effects(&w, c), 1);
        set_creature_property(&mut w, c, HEALTH, 20.0, CURRENT);
        assert!(!w.creature_dead(c));
        assert_eq!(death_effects(&w, c), 0);
    }

    /// `ADD EAX,-1; CMP EAX,3; JA 0x0066999B` (0x00669923): a kind outside 1 to 4 reaches no setter, so nothing is written
    /// and nothing notified: a dead creature's death effect stays, its health 0.
    #[test]
    fn set_creature_property_0x00669890_writes_and_notifies_nothing_for_another_kind() {
        use crate::game::combat::HEALTH;
        use crate::world::properties::{BASE, CURRENT};
        let (mut w, c, _) = set_creature_property_world();
        set_creature_property(&mut w, c, HEALTH, 0.0, CURRENT);
        assert_eq!(death_effects(&w, c), 1);
        for kind in [0, 5, -1] {
            set_creature_property(&mut w, c, HEALTH, 20.0, kind);
            assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(0.0), "kind {kind}");
            assert_eq!(death_effects(&w, c), 1, "kind {kind}");
            set_creature_property(&mut w, c, ATTRIBUTE, 99.0, kind);
            assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(10.0), "kind {kind}");
        }
    }

    /// `GetCreatureById` 0x005D58C0 answers none for anything but a creature (the JZ at 0x00669907): a placeable's health is
    /// left as it is with no death effect, and an id that is no object changes nothing; the command still succeeds.
    #[test]
    fn set_creature_property_0x00669890_leaves_anything_but_a_creature_untouched() {
        use crate::game::combat::HEALTH;
        use crate::world::properties::{BASE, CURRENT};
        let (mut w, c, p) = set_creature_property_world();
        set_creature_property(&mut w, p, HEALTH, 0.0, CURRENT);
        set_creature_property(&mut w, p, HEALTH, 70.0, BASE);
        let props = &w.get(p).unwrap().properties;
        assert_eq!(props.get(&(HEALTH, CURRENT)), Some(&50.0));
        assert_eq!(props.get(&(HEALTH, BASE)), Some(&50.0));
        assert_eq!(death_effects(&w, p), 0);
        set_creature_property(&mut w, OBJECT_INVALID, HEALTH, 0.0, CURRENT);
        assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(50.0));
    }

    /// The pops run object (0x0066989E), int property (0x006698BD), float value (0x006698D0), int kind (0x006698EC), and
    /// nothing is pushed; a pop that fails ends the command with its error (0x006698A7) and nothing written.
    #[test]
    fn set_creature_property_0x00669890_pops_object_property_value_kind_and_pushes_nothing() {
        use crate::world::properties::BASE;
        assert_eq!(arity(SET_CREATURE_PROPERTY), Some(4));
        let (mut w, c, _) = set_creature_property_world();
        let cells = vec![
            Value::Int(BASE),
            Value::Float(12.0),
            Value::Int(ATTRIBUTE),
            Value::Object(c),
        ];
        assert_eq!(run_set_creature_property(&mut w, cells), (true, vec![Value::Int(7)]));
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(12.0));
        // The value and the property swapped: the int pop meets a float.
        let cells = vec![
            Value::Int(BASE),
            Value::Int(ATTRIBUTE),
            Value::Float(20.0),
            Value::Object(c),
        ];
        assert!(!run_set_creature_property(&mut w, cells).0);
        // The kind no int.
        let cells = vec![
            Value::Float(2.0),
            Value::Float(20.0),
            Value::Int(ATTRIBUTE),
            Value::Object(c),
        ];
        assert!(!run_set_creature_property(&mut w, cells).0);
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(12.0));
    }

    /// A script that pushes the int 7, then `cell`, then calls IsStringEmpty on it: whether the run ended without an
    /// error, and the stack it leaves.
    fn is_string_empty(cell: Value) -> (bool, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut world = crate::world::World::default();
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(cell),
                Op::Action {
                    command: IS_STRING_EMPTY,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let run = machine.run(&script, &mut Functions::new(&mut world)).is_ok();
        (run, machine.stack().to_vec())
    }

    /// IsStringEmpty 0x00657D80 pops one string (0x00657DCA) and pushes one int (0x00657DFB): the cell beneath stays.
    #[test]
    fn is_string_empty_0x00657d80_pops_one_string_and_pushes_one_int() {
        assert_eq!(arity(IS_STRING_EMPTY), Some(1));
        let (run, stack) = is_string_empty(Value::String(Arc::from("Redcliffe")));
        assert!(run);
        assert_eq!(stack.len(), 2, "{stack:?}");
        assert_eq!(stack[0], Value::Int(7));
        assert!(matches!(stack[1], Value::Int(_)), "{stack:?}");
    }

    /// 0x00657DF3-0x00657DF7: a string of length 0 pushes 1.
    #[test]
    fn is_string_empty_0x00657d80_pushes_true_for_a_string_of_length_zero() {
        let (run, stack) = is_string_empty(Value::String(Arc::from("")));
        assert!(run);
        assert_eq!(stack, [Value::Int(7), Value::Int(1)]);
    }

    /// 0x00657DF3: only the length is tested, so any string with a character, whitespace alone too, pushes 0.
    #[test]
    fn is_string_empty_0x00657d80_pushes_false_for_any_string_with_a_character() {
        for s in ["a", " ", "\t", "\n", "Redcliffe"] {
            let (run, stack) = is_string_empty(Value::String(Arc::from(s)));
            assert!(run, "{s:?}");
            assert_eq!(stack, [Value::Int(7), Value::Int(0)], "{s:?}");
        }
    }

    /// 0x00657DD1: StackPopString takes only a string's cell (tag 5, 0x00A2F4E7), so an int, an object or a resource on top
    /// fails the command (0xFFFFFD81) with no int pushed; the run fails.
    #[test]
    fn is_string_empty_0x00657d80_fails_without_a_push_where_the_cell_is_no_string() {
        for cell in [
            Value::Int(0),
            Value::Object(OBJECT_INVALID),
            Value::Resource(Arc::from("")),
        ] {
            let (run, stack) = is_string_empty(cell.clone());
            assert!(!run, "{cell:?}");
            assert!(!stack.contains(&Value::Int(1)), "{cell:?}: {stack:?}");
            assert!(
                !stack.iter().skip(1).any(|v| matches!(v, Value::Int(_))),
                "{cell:?}: {stack:?}"
            );
        }
    }

    /// A script that pushes the int 7, then calls GetGameDifficulty with no arguments, run on a world whose client options
    /// hold `difficulty`: whether the run ended without an error, and the stack it leaves.
    fn game_difficulty(difficulty: i32) -> (bool, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut world = crate::world::World::default();
        world.interface.game_difficulty = difficulty;
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Action {
                    command: GET_GAME_DIFFICULTY,
                    args: 0,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let run = machine.run(&script, &mut Functions::new(&mut world)).is_ok();
        (run, machine.stack().to_vec())
    }

    /// GetGameDifficulty 0x00654CB0 pops nothing and pushes one int (StackPushInteger at 0x00654CC5): the cell beneath
    /// stays where it was.
    #[test]
    fn get_game_difficulty_0x00654cb0_pops_nothing_and_pushes_one_int() {
        assert_eq!(arity(GET_GAME_DIFFICULTY), Some(0));
        let (run, stack) = game_difficulty(2);
        assert!(run);
        assert_eq!(stack.len(), 2, "{stack:?}");
        assert_eq!(stack[0], Value::Int(7));
        assert!(matches!(stack[1], Value::Int(_)), "{stack:?}");
    }

    /// 0x00654CB9: the int is the client options' difficulty (ClientOptions +0x68) as it is held, no value clamped or
    /// mapped, and the command succeeds after the push (0x00654CD3).
    #[test]
    fn get_game_difficulty_0x00654cb0_pushes_the_options_difficulty_unchanged() {
        for difficulty in [0, 1, 2, 3, 7, -1] {
            let (run, stack) = game_difficulty(difficulty);
            assert!(run, "difficulty {difficulty}");
            assert_eq!(stack[1], Value::Int(difficulty), "difficulty {difficulty}");
        }
    }

    /// A script that pushes the int 7, then calls GetLowResTimer with no arguments, run on a world whose clock reads
    /// `now` seconds: whether the run ended without an error, and the stack it leaves.
    fn low_res_timer(now: f64) -> (bool, Vec<Value>) {
        let mut world = crate::world::World {
            now,
            ..Default::default()
        };
        let script = Arc::new(crate::scripting::machine::Script::assemble(
            "test",
            vec![
                crate::scripting::machine::Op::Const(Value::Int(7)),
                crate::scripting::machine::Op::Action {
                    command: GET_LOW_RES_TIMER,
                    args: 0,
                },
                crate::scripting::machine::Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let run = machine.run(&script, &mut Functions::new(&mut world)).is_ok();
        (run, machine.stack().to_vec())
    }

    /// GetLowResTimer 0x0064E960 takes no arguments: it pops nothing and pushes one int (StackPushInteger at 0x0064E96C),
    /// so the cell beneath stays where it was.
    #[test]
    fn get_low_res_timer_0x0064e960_pops_nothing_and_pushes_one_int() {
        assert_eq!(arity(GET_LOW_RES_TIMER), Some(0));
        let (_, stack) = low_res_timer(1.0);
        assert_eq!(stack.len(), 2, "{stack:?}");
        assert_eq!(stack[0], Value::Int(7));
        assert!(matches!(stack[1], Value::Int(_)), "{stack:?}");
    }

    /// 0x0064E960 pushes a millisecond clock (GetTickCount); the world's clock in seconds stands in, read as ms, and the
    /// reading goes up as the clock moves on.
    #[test]
    fn get_low_res_timer_0x0064e960_pushes_the_clock_in_milliseconds() {
        assert_eq!(low_res_timer(0.0).1[1], Value::Int(0));
        assert_eq!(low_res_timer(2.5).1[1], Value::Int(2500));
        assert_eq!(low_res_timer(60.0).1[1], Value::Int(60000));
        let (Value::Int(a), Value::Int(b)) = (low_res_timer(3.0).1[1].clone(), low_res_timer(4.0).1[1].clone()) else {
            panic!("GetLowResTimer pushed no int");
        };
        assert!(b > a);
    }

    /// 0x0064E971-0x0064E97A: the command answers 0, success, once the int is pushed; the script runs on to its end.
    #[test]
    fn get_low_res_timer_0x0064e960_answers_success_after_the_push() {
        let mut world = crate::world::World {
            now: 1.0,
            ..Default::default()
        };
        let mut machine = Machine::default();
        let answer = Functions::new(&mut world).game_function(&mut machine, GET_LOW_RES_TIMER);
        assert_eq!(answer, Ok(()));
        assert_eq!(machine.stack(), &[Value::Int(1000)]);
        assert!(low_res_timer(1.0).0);
    }

    /// GetParty run straight on a stack holding `stack`: the command's answer and the stack it leaves.
    fn get_party(world: &mut crate::world::World, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut machine = Machine::default();
        for v in stack {
            machine.push(v.clone());
        }
        let answer = Functions::new(world).game_function(&mut machine, GET_PARTY);
        (answer, machine.stack().to_vec())
    }

    /// GetParty 0x00651610 pops its object (0x0065161B) and pushes OBJECT_INVALID (PUSH -0x1 at 0x00651633) whatever it was
    /// given: a creature, OBJECT_INVALID, an id that is no object. The cell beneath stays.
    #[test]
    fn get_party_0x00651610_pushes_object_invalid_for_any_object() {
        assert_eq!(arity(GET_PARTY), Some(1));
        let mut world = crate::world::World::default();
        let creature = world.add(ObjectType::Creature, "dog", "dog", 0, Vec3::new(0.0, 0.0, 0.0));
        for o in [creature, OBJECT_INVALID, 12345] {
            let (_, stack) = get_party(&mut world, &[Value::Int(7), Value::Object(o)]);
            assert_eq!(stack, vec![Value::Int(7), Value::Object(OBJECT_INVALID)], "given {o}");
        }
    }

    /// 0x00651620-0x00651624: a pop that fails (an empty stack, a top that is no object) fails the command, and nothing
    /// is pushed.
    #[test]
    fn get_party_0x00651610_fails_and_pushes_nothing_where_the_pop_fails() {
        let mut world = crate::world::World::default();
        let (answer, stack) = get_party(&mut world, &[]);
        assert!(answer.is_err());
        assert!(stack.is_empty(), "{stack:?}");
        let (answer, stack) = get_party(&mut world, &[Value::Int(7), Value::Int(3)]);
        assert!(answer.is_err());
        assert!(!stack.contains(&Value::Object(OBJECT_INVALID)), "{stack:?}");
    }

    /// 0x0065163A-0x00651643: once OBJECT_INVALID is pushed the command answers success.
    #[test]
    fn get_party_0x00651610_answers_success_after_the_push() {
        let mut world = crate::world::World::default();
        let (answer, stack) = get_party(&mut world, &[Value::Object(OBJECT_INVALID)]);
        assert_eq!(answer, Ok(()));
        assert_eq!(stack, vec![Value::Object(OBJECT_INVALID)]);
    }

    /// A host whose table 98 has 7 columns and table 99 has none; no other table is there.
    struct SevenColumns;

    impl Data for SevenColumns {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_columns(&self, table: i32) -> Option<i32> {
            match table {
                98 => Some(7),
                99 => Some(0),
                _ => None,
            }
        }
    }

    /// A host whose table 5 holds "Ostagar" at row 2, column `Label`, and whose table named "named" (number -1) holds
    /// "Lothering" there; nothing else. Its ints are 7 and 11 at the same cells, its floats 1.5 and 2.25. Each string or int lookup is written down
    /// as asked: (table, column, row, file).
    #[derive(Default)]
    struct OneCell {
        asked: std::cell::RefCell<Vec<(i32, String, i32, String)>>,
    }

    impl Data for OneCell {
        fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
            self.asked
                .borrow_mut()
                .push((table, column.to_owned(), row, file.to_owned()));
            match (table, column, row, file) {
                (5, "Label", 2, _) => Some(7),
                (-1, "Label", 2, "named") => Some(11),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
            self.asked
                .borrow_mut()
                .push((table, column.to_owned(), row, file.to_owned()));
            match (table, column, row, file) {
                (5, "Label", 2, _) => Some(1.5),
                (-1, "Label", 2, "named") => Some(2.25),
                _ => None,
            }
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
            self.asked
                .borrow_mut()
                .push((table, column.to_owned(), row, file.to_owned()));
            match (table, column, row, file) {
                (5, "Label", 2, _) => Some("Ostagar".to_owned()),
                (-1, "Label", 2, "named") => Some("Lothering".to_owned()),
                _ => None,
            }
        }
    }

    /// A script that pushes 9, then calls GetM2DAString with `args` (the first popped first) over `host`, or no tables: the
    /// stack it leaves.
    fn get_m2da_string(host: Option<&OneCell>, args: &[Value]) -> Vec<Value> {
        get_m2da(GET_M2DA_STRING, host, args)
    }

    /// As [`get_m2da_string`], with GetM2DAResource.
    fn get_m2da_resource(host: Option<&OneCell>, args: &[Value]) -> Vec<Value> {
        get_m2da(GET_M2DA_RESOURCE, host, args)
    }

    /// A script that pushes 9, then calls the M2DA `command` with `args` over `host`, or no tables: the stack it leaves.
    fn get_m2da(command: u16, host: Option<&OneCell>, args: &[Value]) -> Vec<Value> {
        use crate::scripting::machine::{Op, Script};
        let mut ops = vec![Op::Const(Value::Int(9))];
        ops.extend(args.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut world = crate::world::World::default();
        let mut machine = Machine::default();
        let mut f = Functions::new(&mut world);
        if let Some(host) = host {
            f.data = Some(host);
        }
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// GetM2DAString run straight on a stack holding `stack` over [`OneCell`]: the command's answer and the stack it leaves.
    fn get_m2da_string_raw(stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        get_m2da_raw(GET_M2DA_STRING, stack)
    }

    /// As [`get_m2da_string_raw`], with GetM2DAResource.
    fn get_m2da_resource_raw(stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        get_m2da_raw(GET_M2DA_RESOURCE, stack)
    }

    /// The M2DA `command` run straight on a stack holding `stack` over [`OneCell`]: its answer and the stack it leaves.
    fn get_m2da_raw(command: u16, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let host = OneCell::default();
        let mut world = crate::world::World::default();
        let mut machine = Machine::default();
        for v in stack {
            machine.push(v.clone());
        }
        let mut f = Functions::new(&mut world);
        f.data = Some(&host);
        let answer = f.game_function(&mut machine, command);
        (answer, machine.stack().to_vec())
    }

    fn resource(t: &str) -> Value {
        Value::Resource(Arc::from(t))
    }

    /// As [`get_m2da_string`], with GetM2DAFloat.
    fn get_m2da_float(host: Option<&OneCell>, args: &[Value]) -> Vec<Value> {
        get_m2da(GET_M2DA_FLOAT, host, args)
    }

    /// GETM2DAFLOAT 0x006547C0 pops the table (0x00654836), the column (0x00654875), the row (0x00654889), then for more
    /// than 3 arguments the file name (0x006548A7, `CMP argc,3 / JLE` at 0x00654892); a call of 3 has the empty name. A
    /// failed pop is the command's error, nothing pushed (0x00654860).
    #[test]
    fn get_m2da_float_0x006547c0_pops_the_file_name_only_for_more_than_three() {
        let host = OneCell::default();
        let three = get_m2da_float(Some(&host), &[Value::Int(5), text("Label"), Value::Int(2)]);
        assert_eq!(three, [Value::Int(9), Value::Float(1.5)]);
        let four = get_m2da_float(
            Some(&host),
            &[Value::Int(5), text("Label"), Value::Int(2), text("file")],
        );
        assert_eq!(four, [Value::Int(9), Value::Float(1.5)]);
        assert_eq!(
            *host.asked.borrow(),
            [
                (5, "Label".to_owned(), 2, String::new()),
                (5, "Label".to_owned(), 2, "file".to_owned())
            ]
        );
        for bad in [
            [text(""), Value::Int(2), text("Label"), text("5")],
            [text(""), Value::Int(2), Value::Int(7), Value::Int(5)],
            [text(""), Value::Float(2.0), text("Label"), Value::Int(5)],
            [Value::Int(0), Value::Int(2), text("Label"), Value::Int(5)],
        ] {
            let (answer, stack) = get_m2da_raw(GET_M2DA_FLOAT, &bad);
            assert!(answer.is_err(), "{bad:?}");
            assert!(!stack.contains(&Value::Float(1.5)), "{stack:?}");
        }
    }

    /// 0x006548B0-0x006548D7: table -1 is found by the file name (FindTableByName 0x004E0590), any other number by its
    /// number (FindTable 0x004DF580), the name then unused.
    #[test]
    fn get_m2da_float_0x006547c0_finds_minus_one_by_name_and_others_by_number() {
        let host = OneCell::default();
        let named = get_m2da_float(
            Some(&host),
            &[Value::Int(-1), text("Label"), Value::Int(2), text("named")],
        );
        assert_eq!(named, [Value::Int(9), Value::Float(2.25)]);
        let numbered = get_m2da_float(
            Some(&host),
            &[Value::Int(5), text("Label"), Value::Int(2), text("named")],
        );
        assert_eq!(numbered, [Value::Int(9), Value::Float(1.5)]);
    }

    /// 0x006548F0-0x0065491A: the column is cut of spaces and tabs at its ends only (Trim with 0x00ADEE0C), and handed on in
    /// its case to the host, whose column hash lowers it (ToLowerAscii 0x004C3970 before the CRC 0x004C1150).
    #[test]
    fn get_m2da_float_0x006547c0_trims_the_column_and_leaves_its_case_to_the_hash() {
        let host = OneCell::default();
        let trimmed = get_m2da_float(Some(&host), &[Value::Int(5), text(" \tLabel\t "), Value::Int(2)]);
        assert_eq!(trimmed, [Value::Int(9), Value::Float(1.5)]);
        let inner = get_m2da_float(Some(&host), &[Value::Int(5), text("La bel"), Value::Int(2)]);
        assert_eq!(inner, [Value::Int(9), Value::Float(0.0)]);
        get_m2da_float(Some(&host), &[Value::Int(5), text("LABEL\t"), Value::Int(2)]);
        let asked: Vec<String> = host.asked.borrow().iter().map(|a| a.1.clone()).collect();
        assert_eq!(asked, ["Label", "La bel", "LABEL"]);
    }

    /// 0x0065492A: the row popped is handed to the table's float getter (slot +0x24) as it is, the row's ID.
    #[test]
    fn get_m2da_float_0x006547c0_hands_the_row_on_as_popped() {
        let host = OneCell::default();
        get_m2da_float(Some(&host), &[Value::Int(5), text("Label"), Value::Int(40)]);
        assert_eq!(host.asked.borrow()[0].2, 40);
    }

    /// 0x0065495C, 0x006549A2: the cell is pushed as a float, one value, the four arguments gone and the cell beneath kept;
    /// the command succeeds.
    #[test]
    fn get_m2da_float_0x006547c0_pushes_the_cell_as_a_float() {
        let (answer, stack) = get_m2da_raw(
            GET_M2DA_FLOAT,
            &[Value::Int(1), text(""), Value::Int(2), text("Label"), Value::Int(5)],
        );
        assert_eq!(answer, Ok(()));
        assert_eq!(stack, [Value::Int(1), Value::Float(1.5)]);
    }

    /// 0x00654807, 0x006548E0: the answer starts at 0.0, so no table, row or column (or no tables at all) pushes 0.0.
    #[test]
    fn get_m2da_float_0x006547c0_pushes_zero_for_no_table_or_cell() {
        let host = OneCell::default();
        for args in [
            [Value::Int(6), text("Label"), Value::Int(2), text("")],
            [Value::Int(-1), text("Label"), Value::Int(2), text("other")],
            [Value::Int(5), text("Label"), Value::Int(3), text("")],
            [Value::Int(5), text("Name"), Value::Int(2), text("")],
        ] {
            assert_eq!(
                get_m2da_float(Some(&host), &args),
                [Value::Int(9), Value::Float(0.0)],
                "{args:?}"
            );
        }
        assert_eq!(
            get_m2da_float(None, &[Value::Int(5), text("Label"), Value::Int(2)]),
            [Value::Int(9), Value::Float(0.0)]
        );
    }

    /// As [`get_m2da_string`], with GetM2DAInt.
    fn get_m2da_int(host: Option<&OneCell>, args: &[Value]) -> Vec<Value> {
        get_m2da(GET_M2DA_INT, host, args)
    }

    /// GETM2DAINT 0x006544F0 pops the table (0x00654564), the column (0x006545A3), the row (0x006545B7), then for more
    /// than 3 arguments the file name (0x006545D5, `CMP argc,3 / JLE` at 0x006545C0); a call of 3 has the empty name.
    #[test]
    fn get_m2da_int_0x006544f0_pops_the_file_name_only_for_more_than_three() {
        let host = OneCell::default();
        let three = get_m2da_int(Some(&host), &[Value::Int(5), text("Label"), Value::Int(2)]);
        assert_eq!(three, [Value::Int(9), Value::Int(7)]);
        let four = get_m2da_int(
            Some(&host),
            &[Value::Int(5), text("Label"), Value::Int(2), text("file")],
        );
        assert_eq!(four, [Value::Int(9), Value::Int(7)]);
        assert_eq!(
            *host.asked.borrow(),
            [
                (5, "Label".to_owned(), 2, String::new()),
                (5, "Label".to_owned(), 2, "file".to_owned())
            ]
        );
        // A failed pop is the command's error and pushes no answer (0x0065456D).
        let (answer, stack) = get_m2da_raw(GET_M2DA_INT, &[text(""), Value::Int(2), Value::Int(4), Value::Int(5)]);
        assert!(answer.is_err());
        assert!(!stack.contains(&Value::Int(7)), "{stack:?}");
    }

    /// 0x006545DE-0x00654605: table -1 is found by the file name (FindTableByName 0x004E0590), any other number by its
    /// number (FindTable 0x004DF580), the name then unused.
    #[test]
    fn get_m2da_int_0x006544f0_finds_minus_one_by_name_and_others_by_number() {
        let host = OneCell::default();
        let named = get_m2da_int(
            Some(&host),
            &[Value::Int(-1), text("Label"), Value::Int(2), text("named")],
        );
        assert_eq!(named, [Value::Int(9), Value::Int(11)]);
        let numbered = get_m2da_int(
            Some(&host),
            &[Value::Int(5), text("Label"), Value::Int(2), text("named")],
        );
        assert_eq!(numbered, [Value::Int(9), Value::Int(7)]);
    }

    /// 0x0065461E-0x00654648: the column is cut of spaces and tabs at its ends only (Trim with 0x00ADEE0C), and handed on in
    /// its case to the host, whose column hash lowers it (ToLowerAscii 0x004C3970 before the CRC 0x004C1150).
    #[test]
    fn get_m2da_int_0x006544f0_trims_the_column_and_leaves_its_case_to_the_hash() {
        let host = OneCell::default();
        let trimmed = get_m2da_int(Some(&host), &[Value::Int(5), text("\t Label \t"), Value::Int(2)]);
        assert_eq!(trimmed, [Value::Int(9), Value::Int(7)]);
        let inner = get_m2da_int(Some(&host), &[Value::Int(5), text("La bel"), Value::Int(2)]);
        assert_eq!(inner, [Value::Int(9), Value::Int(0)]);
        get_m2da_int(Some(&host), &[Value::Int(5), text(" LABEL"), Value::Int(2)]);
        let asked: Vec<String> = host.asked.borrow().iter().map(|a| a.1.clone()).collect();
        assert_eq!(asked, ["Label", "La bel", "LABEL"]);
    }

    /// 0x00654658: the row popped is handed to the table's getter (slot +0x28) as it is, the row's ID.
    #[test]
    fn get_m2da_int_0x006544f0_hands_the_row_on_as_popped() {
        let host = OneCell::default();
        get_m2da_int(Some(&host), &[Value::Int(5), text("Label"), Value::Int(40)]);
        assert_eq!(host.asked.borrow()[0].2, 40);
    }

    /// 0x00654687: the cell's int is pushed, one value, the four arguments gone and the cell beneath kept.
    #[test]
    fn get_m2da_int_0x006544f0_pushes_the_cells_int() {
        let (answer, stack) = get_m2da_raw(
            GET_M2DA_INT,
            &[Value::Int(1), text(""), Value::Int(2), text("Label"), Value::Int(5)],
        );
        assert_eq!(answer, Ok(()));
        assert_eq!(stack, [Value::Int(1), Value::Int(7)]);
    }

    /// 0x00654548, 0x0065460E: the answer starts at 0, so no table, row or column (or no tables at all) pushes 0.
    #[test]
    fn get_m2da_int_0x006544f0_pushes_zero_for_no_table_or_cell() {
        let host = OneCell::default();
        for args in [
            [Value::Int(6), text("Label"), Value::Int(2), text("")],
            [Value::Int(-1), text("Label"), Value::Int(2), text("other")],
            [Value::Int(5), text("Label"), Value::Int(3), text("")],
            [Value::Int(5), text("Name"), Value::Int(2), text("")],
        ] {
            assert_eq!(
                get_m2da_int(Some(&host), &args),
                [Value::Int(9), Value::Int(0)],
                "{args:?}"
            );
        }
        assert_eq!(
            get_m2da_int(None, &[Value::Int(5), text("Label"), Value::Int(2)]),
            [Value::Int(9), Value::Int(0)]
        );
    }

    /// GETM2DARESOURCE 0x00654150 pops the table (0x006541D4), the column (0x00654229), the row (0x0065423D), then for more
    /// than 3 arguments the file name (0x0065425B, `CMP argc,3 / JLE` at 0x00654246); a call of 3 has the empty name.
    #[test]
    fn get_m2da_resource_0x00654150_pops_the_file_name_only_for_more_than_three() {
        let host = OneCell::default();
        let three = get_m2da_resource(Some(&host), &[Value::Int(5), text("Label"), Value::Int(2)]);
        assert_eq!(three, [Value::Int(9), resource("Ostagar")]);
        let four = get_m2da_resource(
            Some(&host),
            &[Value::Int(5), text("Label"), Value::Int(2), text("file")],
        );
        assert_eq!(four, [Value::Int(9), resource("Ostagar")]);
        assert_eq!(
            *host.asked.borrow(),
            [
                (5, "Label".to_owned(), 2, String::new()),
                (5, "Label".to_owned(), 2, "file".to_owned())
            ]
        );
    }

    /// 0x006541DB, 0x00654230, 0x00654244, 0x00654262: a failed pop ends the command with an error (-641, 0x00654211),
    /// nothing pushed.
    #[test]
    fn get_m2da_resource_0x00654150_fails_and_pushes_nothing_where_a_pop_fails() {
        let (answer, stack) = get_m2da_resource_raw(&[]);
        assert!(answer.is_err());
        assert!(stack.is_empty(), "{stack:?}");
        for bad in [
            [text(""), Value::Int(2), text("Label"), text("5")],
            [text(""), Value::Int(2), Value::Int(7), Value::Int(5)],
            [text(""), Value::Float(2.0), text("Label"), Value::Int(5)],
            [Value::Int(0), Value::Int(2), text("Label"), Value::Int(5)],
        ] {
            let (answer, stack) = get_m2da_resource_raw(&bad);
            assert!(answer.is_err(), "{bad:?}");
            assert!(!stack.contains(&resource("Ostagar")), "{stack:?}");
        }
    }

    /// 0x0065426E-0x0065427A: a table number other than -1 is the table asked (FindTable 0x004DF580).
    #[test]
    fn get_m2da_resource_0x00654150_finds_a_numbered_table_by_its_number() {
        let host = OneCell::default();
        let stack = get_m2da_resource(
            Some(&host),
            &[Value::Int(5), text("Label"), Value::Int(2), text("named")],
        );
        assert_eq!(stack, [Value::Int(9), resource("Ostagar")]);
        assert_eq!(host.asked.borrow()[0].0, 5);
    }

    /// 0x00654281-0x0065428F: table -1 is found by the file name popped (FindTableByName 0x004E0590).
    #[test]
    fn get_m2da_resource_0x00654150_finds_table_minus_one_by_the_file_name() {
        let host = OneCell::default();
        let stack = get_m2da_resource(
            Some(&host),
            &[Value::Int(-1), text("Label"), Value::Int(2), text("named")],
        );
        assert_eq!(stack, [Value::Int(9), resource("Lothering")]);
        assert_eq!(*host.asked.borrow(), [(-1, "Label".to_owned(), 2, "named".to_owned())]);
    }

    /// 0x006542AB: the column is cut of spaces and tabs at its ends only (`ECString::Trim` with 0x00ADEE0C).
    #[test]
    fn get_m2da_resource_0x00654150_trims_spaces_and_tabs_off_the_column() {
        let host = OneCell::default();
        let stack = get_m2da_resource(Some(&host), &[Value::Int(5), text("\t Label \t"), Value::Int(2)]);
        assert_eq!(stack, [Value::Int(9), resource("Ostagar")]);
        let inner = get_m2da_resource(Some(&host), &[Value::Int(5), text("La\tbel"), Value::Int(2)]);
        assert_eq!(inner, [Value::Int(9), resource("")]);
        let asked: Vec<String> = host.asked.borrow().iter().map(|a| a.1.clone()).collect();
        assert_eq!(asked, ["Label", "La\tbel"]);
    }

    /// 0x006542BF-0x006542CE: the column is lowered into the hash the getter takes; the host's column hash
    /// (`dl_gda_column_hash`) does the lowering, so the command hands the column on in its case.
    #[test]
    fn get_m2da_resource_0x00654150_hands_the_column_to_the_hosts_hash_in_its_case() {
        let host = OneCell::default();
        get_m2da_resource(Some(&host), &[Value::Int(5), text("LABEL "), Value::Int(2)]);
        assert_eq!(host.asked.borrow()[0].1, "LABEL");
    }

    /// 0x00654309, 0x00654316: the cell's text, pushed as a resource (StackPushResource 0x00A2D890, cell type 0x60), not
    /// a string, and unchanged.
    #[test]
    fn get_m2da_resource_0x00654150_pushes_the_cell_as_a_resource() {
        let (answer, stack) = get_m2da_resource_raw(&[text(""), Value::Int(2), text("Label"), Value::Int(5)]);
        assert_eq!(answer, Ok(()));
        assert_eq!(stack, [resource("Ostagar")]);
        assert_ne!(stack, [text("Ostagar")]);
    }

    /// 0x00654298: no such table, and no such row or cell (the result constructed empty at 0x006541A4), push the empty
    /// resource.
    #[test]
    fn get_m2da_resource_0x00654150_pushes_empty_for_no_table_or_cell() {
        let host = OneCell::default();
        let no_table = get_m2da_resource(Some(&host), &[Value::Int(6), text("Label"), Value::Int(2)]);
        assert_eq!(no_table, [Value::Int(9), resource("")]);
        let no_named = get_m2da_resource(
            Some(&host),
            &[Value::Int(-1), text("Label"), Value::Int(2), text("other")],
        );
        assert_eq!(no_named, [Value::Int(9), resource("")]);
        let no_row = get_m2da_resource(Some(&host), &[Value::Int(5), text("Label"), Value::Int(3)]);
        assert_eq!(no_row, [Value::Int(9), resource("")]);
        let no_column = get_m2da_resource(Some(&host), &[Value::Int(5), text("Name"), Value::Int(2)]);
        assert_eq!(no_column, [Value::Int(9), resource("")]);
    }

    /// 0x00654316, 0x00654382: one resource is pushed and the command answers success (0), the four arguments gone and the
    /// cell beneath kept.
    #[test]
    fn get_m2da_resource_0x00654150_pushes_one_resource_and_succeeds() {
        let (answer, stack) =
            get_m2da_resource_raw(&[Value::Int(1), text(""), Value::Int(2), text("Label"), Value::Int(5)]);
        assert_eq!(answer, Ok(()));
        assert_eq!(stack, [Value::Int(1), resource("Ostagar")]);
        let (answer, stack) = get_m2da_resource_raw(&[text(""), Value::Int(2), text("Label"), Value::Int(6)]);
        assert_eq!(answer, Ok(()));
        assert_eq!(stack, [resource("")]);
    }

    /// GETM2DASTRING 0x00653EF0 pops the table (0x00653F74), the column (0x00653FC9), the row (0x00653FDD), then for more
    /// than 3 arguments the file name (0x00653FFB); a call of 3 (`CMP argc,3 / JLE` at 0x00653FE6) has the empty name and
    /// still answers, the cell beneath kept.
    #[test]
    fn get_m2da_string_0x00653ef0_pops_the_file_name_only_for_more_than_three() {
        let host = OneCell::default();
        let three = get_m2da_string(Some(&host), &[Value::Int(5), text("Label"), Value::Int(2)]);
        assert_eq!(three, [Value::Int(9), text("Ostagar")]);
        let four = get_m2da_string(
            Some(&host),
            &[Value::Int(5), text("Label"), Value::Int(2), text("file")],
        );
        assert_eq!(four, [Value::Int(9), text("Ostagar")]);
        assert_eq!(
            *host.asked.borrow(),
            [
                (5, "Label".to_owned(), 2, String::new()),
                (5, "Label".to_owned(), 2, "file".to_owned())
            ]
        );
    }

    /// 0x00653F7B, 0x00653FD0, 0x00653FE4, 0x00654002: a pop that fails (an empty stack, an argument of the wrong type) ends
    /// the command with an error (-639, 0xFFFFFD81 at 0x00653FB1) and pushes nothing.
    #[test]
    fn get_m2da_string_0x00653ef0_fails_and_pushes_nothing_where_a_pop_fails() {
        let (answer, stack) = get_m2da_string_raw(&[]);
        assert!(answer.is_err());
        assert!(stack.is_empty(), "{stack:?}");
        // The stack holds the file first (popped last), the table last (popped first).
        let (answer, stack) = get_m2da_string_raw(&[text(""), Value::Int(2), Value::Int(7), Value::Int(5)]);
        assert!(answer.is_err(), "a column that is no string");
        assert!(!stack.contains(&text("Ostagar")), "{stack:?}");
        let (answer, stack) = get_m2da_string_raw(&[text(""), Value::Float(2.0), text("Label"), Value::Int(5)]);
        assert!(answer.is_err(), "a row that is no int");
        assert!(!stack.contains(&text("Ostagar")), "{stack:?}");
        let (answer, stack) = get_m2da_string_raw(&[Value::Int(0), Value::Int(2), text("Label"), Value::Int(5)]);
        assert!(answer.is_err(), "a file name that is no string");
        assert!(!stack.contains(&text("Ostagar")), "{stack:?}");
    }

    /// 0x0065401B: a table number other than -1 is the table asked (FindTable 0x004DF580 at 0x00654021); the file name goes
    /// with it to the host, whose `FindTable` reads the number alone.
    #[test]
    fn get_m2da_string_0x00653ef0_finds_a_numbered_table_by_its_number() {
        let host = OneCell::default();
        let stack = get_m2da_string(
            Some(&host),
            &[Value::Int(5), text("Label"), Value::Int(2), text("named")],
        );
        assert_eq!(stack, [Value::Int(9), text("Ostagar")]);
        assert_eq!(host.asked.borrow()[0].0, 5);
    }

    /// 0x00654019-0x00654032: table -1 is found by the file name popped (FindTableByName 0x004E0590).
    #[test]
    fn get_m2da_string_0x00653ef0_finds_table_minus_one_by_the_file_name() {
        let host = OneCell::default();
        let stack = get_m2da_string(
            Some(&host),
            &[Value::Int(-1), text("Label"), Value::Int(2), text("named")],
        );
        assert_eq!(stack, [Value::Int(9), text("Lothering")]);
        assert_eq!(*host.asked.borrow(), [(-1, "Label".to_owned(), 2, "named".to_owned())]);
    }

    /// 0x00654088: the answer is the found table's string cell at the row's ID and the column (its getter, slot +0x20).
    #[test]
    fn get_m2da_string_0x00653ef0_pushes_the_cell_at_the_row_and_column() {
        let host = OneCell::default();
        let (answer, stack) = get_m2da_string_raw(&[text(""), Value::Int(2), text("Label"), Value::Int(5)]);
        assert_eq!(answer, Ok(()));
        assert_eq!(stack, [text("Ostagar")]);
        let other_row = get_m2da_string(Some(&host), &[Value::Int(5), text("Label"), Value::Int(3)]);
        assert_eq!(other_row, [Value::Int(9), text("")]);
    }

    /// 0x0065404E: the column is cut of spaces and tabs at its ends (`ECString::Trim` with 0x00ADEE0C), only there.
    #[test]
    fn get_m2da_string_0x00653ef0_trims_spaces_and_tabs_off_the_column() {
        let host = OneCell::default();
        let stack = get_m2da_string(Some(&host), &[Value::Int(5), text(" \tLabel\t "), Value::Int(2)]);
        assert_eq!(stack, [Value::Int(9), text("Ostagar")]);
        let inner = get_m2da_string(Some(&host), &[Value::Int(5), text(" La bel "), Value::Int(2)]);
        assert_eq!(inner, [Value::Int(9), text("")]);
        let newline = get_m2da_string(Some(&host), &[Value::Int(5), text("\nLabel"), Value::Int(2)]);
        assert_eq!(newline, [Value::Int(9), text("")]);
        let asked: Vec<String> = host.asked.borrow().iter().map(|a| a.1.clone()).collect();
        assert_eq!(asked, ["Label", "La bel", "\nLabel"]);
    }

    /// 0x00654062: the column is lowered (`String::ToLowerAscii` 0x004C3970) into the hash (0x004C1150) the getter takes;
    /// the host's column hash (`dl_gda_column_hash`) does the lowering, so the command hands the column on in its case.
    #[test]
    fn get_m2da_string_0x00653ef0_hands_the_column_to_the_hosts_hash_in_its_case() {
        let host = OneCell::default();
        get_m2da_string(Some(&host), &[Value::Int(5), text(" LaBeL"), Value::Int(2)]);
        assert_eq!(host.asked.borrow()[0].1, "LaBeL");
    }

    /// 0x0065400F: with no rules loaded the lookup is skipped, not the push: the empty string.
    #[test]
    fn get_m2da_string_0x00653ef0_pushes_empty_with_no_tables() {
        let stack = get_m2da_string(None, &[Value::Int(5), text("Label"), Value::Int(2)]);
        assert_eq!(stack, [Value::Int(9), text("")]);
    }

    /// 0x0065403B: no such table, and no such cell (the result constructed empty at 0x00653F44), push the empty string.
    #[test]
    fn get_m2da_string_0x00653ef0_pushes_empty_for_no_table_or_cell() {
        let host = OneCell::default();
        let no_table = get_m2da_string(Some(&host), &[Value::Int(6), text("Label"), Value::Int(2)]);
        assert_eq!(no_table, [Value::Int(9), text("")]);
        let no_named = get_m2da_string(
            Some(&host),
            &[Value::Int(-1), text("Label"), Value::Int(2), text("other")],
        );
        assert_eq!(no_named, [Value::Int(9), text("")]);
        let no_column = get_m2da_string(Some(&host), &[Value::Int(5), text("Name"), Value::Int(2)]);
        assert_eq!(no_column, [Value::Int(9), text("")]);
    }

    /// 0x006540B7, 0x00654123: one string is pushed and the command answers success (0), the four arguments gone.
    #[test]
    fn get_m2da_string_0x00653ef0_pushes_one_string_and_succeeds() {
        let (answer, stack) =
            get_m2da_string_raw(&[Value::Int(1), text(""), Value::Int(2), text("Label"), Value::Int(5)]);
        assert_eq!(answer, Ok(()));
        assert_eq!(stack, [Value::Int(1), text("Ostagar")]);
        let (answer, stack) = get_m2da_string_raw(&[text(""), Value::Int(2), text("Label"), Value::Int(6)]);
        assert_eq!(answer, Ok(()));
        assert_eq!(stack, [text("")]);
    }

    /// GetM2DAColumns run straight on a stack holding `stack`, with [`SevenColumns`] for tables where `tables`: the
    /// command's answer and the stack it leaves.
    fn get_m2da_columns(tables: bool, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let mut world = crate::world::World::default();
        let mut machine = Machine::default();
        for v in stack {
            machine.push(v.clone());
        }
        let mut f = Functions::new(&mut world);
        if tables {
            f.data = Some(&SevenColumns);
        }
        let answer = f.game_function(&mut machine, GET_M2DA_COLUMNS);
        (answer, machine.stack().to_vec())
    }

    /// GetM2DAColumns 0x00654AE0 pops the table id (0x00654AF7) and pushes the column count the table found by it answers
    /// (its slot +0x10, 0x00654B28), a count of 0 as given; the cell beneath stays.
    #[test]
    fn get_m2da_columns_0x00654ae0_pushes_the_tables_column_count() {
        assert_eq!(arity(GET_M2DA_COLUMNS), Some(1));
        let (_, stack) = get_m2da_columns(true, &[Value::Int(5), Value::Int(98)]);
        assert_eq!(stack, vec![Value::Int(5), Value::Int(7)]);
        let (_, stack) = get_m2da_columns(true, &[Value::Int(99)]);
        assert_eq!(stack, vec![Value::Int(0)]);
    }

    /// 0x00654B1F: no table by that id leaves the answer at 0 (0x00654AF5), which is pushed; no tables at all is the same.
    #[test]
    fn get_m2da_columns_0x00654ae0_pushes_0_where_no_table_has_the_id() {
        let (_, stack) = get_m2da_columns(true, &[Value::Int(97)]);
        assert_eq!(stack, vec![Value::Int(0)]);
        let (_, stack) = get_m2da_columns(true, &[Value::Int(-1)]);
        assert_eq!(stack, vec![Value::Int(0)]);
        let (_, stack) = get_m2da_columns(false, &[Value::Int(98)]);
        assert_eq!(stack, vec![Value::Int(0)]);
    }

    /// 0x00654AFC-0x00654B00: a pop that fails (an empty stack, a top that is no int) fails the command, nothing pushed.
    #[test]
    fn get_m2da_columns_0x00654ae0_fails_and_pushes_nothing_where_the_pop_fails() {
        let (answer, stack) = get_m2da_columns(true, &[]);
        assert!(answer.is_err());
        assert!(stack.is_empty(), "{stack:?}");
        let (answer, stack) = get_m2da_columns(true, &[Value::Int(5), Value::Float(98.0)]);
        assert!(answer.is_err());
        assert!(!stack.contains(&Value::Int(7)), "{stack:?}");
    }

    /// 0x00654B38-0x00654B41: once the count is pushed the command answers success.
    #[test]
    fn get_m2da_columns_0x00654ae0_answers_success_after_the_push() {
        assert_eq!(get_m2da_columns(true, &[Value::Int(98)]).0, Ok(()));
        assert_eq!(get_m2da_columns(true, &[Value::Int(97)]).0, Ok(()));
    }

    /// A script that pushes 7, then calls GetGameMode in `world`: the stack it leaves.
    fn get_game_mode(world: &mut crate::world::World) -> Vec<Value> {
        use crate::scripting::machine::{Op, Script};
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Action {
                    command: GET_GAME_MODE,
                    args: 0,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    /// 0x0065E4BD-0x0065E4BE: no argument is popped; one int is pushed over the cell beneath.
    #[test]
    fn get_game_mode_0x0065e490_pops_nothing_and_pushes_one_int() {
        assert_eq!(arity(GET_GAME_MODE), Some(0));
        let mut world = crate::world::World::default();
        assert_eq!(
            get_game_mode(&mut world),
            [Value::Int(7), Value::Int(GameMode::Explore as i32)]
        );
    }

    /// 0x00640060 reads the current mode's number (+0x5C): GM_EXPLORE in a new world, the mode switched to after.
    #[test]
    fn get_game_mode_0x0065e490_answers_the_current_mode() {
        let mut world = crate::world::World::default();
        assert_eq!(get_game_mode(&mut world)[1], Value::Int(GameMode::Explore as i32));
        world.switch_mode(GameMode::Combat, false);
        assert_eq!(world.interface.game_mode, GameMode::Combat);
        assert_eq!(get_game_mode(&mut world)[1], Value::Int(GameMode::Combat as i32));
    }

    /// 0x0065E4A0-0x0065E4B1: in GM_FLYCAM the mode the last switch left (the controller's +0x88) is pushed, not 6.
    #[test]
    fn get_game_mode_0x0065e490_answers_the_mode_flycam_left() {
        let mut world = crate::world::World::default();
        world.switch_mode(GameMode::Combat, false);
        world.switch_mode(GameMode::FlyCam, false);
        assert_eq!(world.interface.game_mode, GameMode::FlyCam);
        assert_eq!(get_game_mode(&mut world)[1], Value::Int(GameMode::Combat as i32));
    }

    /// 0x0065E4B1: the left mode is pushed as it is, with no second test, so FlyCam after FlyCam answers GM_FLYCAM.
    #[test]
    fn get_game_mode_0x0065e490_answers_flycam_after_flycam() {
        let mut world = crate::world::World::default();
        world.switch_mode(GameMode::FlyCam, false);
        world.switch_mode(GameMode::FlyCam, true);
        assert_eq!(world.interface.previous_game_mode, GameMode::FlyCam);
        assert_eq!(get_game_mode(&mut world)[1], Value::Int(GameMode::FlyCam as i32));
    }

    /// 0x0064006B: with no current mode object the controller answers GM_INVALID (-1), which is pushed.
    #[test]
    fn get_game_mode_0x0065e490_answers_invalid_with_no_mode() {
        let mut world = crate::world::World::default();
        world.interface.game_mode = GameMode::Invalid;
        assert_eq!(get_game_mode(&mut world)[1], Value::Int(-1));
    }

    /// A plot manager holding one plot, GUID "0123ABCD", resref "plt_bears" and PlotName strref 500, listing the flags 3 "BEARS_MET",
    /// 130 "BEARS_DEAD" and 7 "BEARS_FLED" in that order, found as `PlotManager::FindPlot`
    /// (0x0075E850) finds one.
    struct OnePlot;

    impl Data for OnePlot {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn plot(&self, plot: &str) -> Option<Arc<crate::world::plots::PlotData>> {
            let mut plots = std::collections::BTreeMap::new();
            plots.insert(
                "0123ABCD".to_owned(),
                Arc::new(crate::world::plots::PlotData {
                    guid: "0123ABCD".into(),
                    resref: "plt_bears".into(),
                    name: 500,
                    flags: [(3, "BEARS_MET"), (130, "BEARS_DEAD"), (7, "BEARS_FLED")]
                        .iter()
                        .map(|&(id, name)| crate::world::plots::PlotFlagData {
                            id,
                            name: name.into(),
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                }),
            );
            crate::world::plots::find_plot(&plots, plot).cloned()
        }
    }

    /// A script that pushes 7, then `arg`, then calls GetPlotResRef, with [`OnePlot`] as the plots where `plots` is set:
    /// whether the run ended without an error, and the stack it leaves.
    fn get_plot_res_ref(arg: Value, plots: bool) -> (bool, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut world = crate::world::World::default();
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(arg),
                Op::Action {
                    command: GET_PLOT_RES_REF,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut world);
        if plots {
            functions.data = Some(&OnePlot);
        }
        let run = machine.run(&script, &mut functions).is_ok();
        (run, machine.stack().to_vec())
    }

    fn string(s: &str) -> Value {
        Value::String(Arc::from(s))
    }

    /// 0x0065FD7A pops the one string, 0x0065FDFC pushes one string; the cell beneath stays.
    #[test]
    fn get_plot_res_ref_0x0065fd30_pops_one_string_and_pushes_one_string() {
        assert_eq!(arity(GET_PLOT_RES_REF), Some(1));
        let (run, stack) = get_plot_res_ref(string("plt_bears"), true);
        assert!(run);
        assert_eq!(stack, [Value::Int(7), string("plt_bears")]);
    }

    /// 0x0075F070: a plot named by its resref answers its resref (field 3, `GetPlotTemplateResRef` 0x0075C3E0).
    #[test]
    fn get_plot_res_ref_0x0065fd30_answers_the_resref_of_a_plot_named_by_resref() {
        assert_eq!(get_plot_res_ref(string("plt_bears"), true).1[1], string("plt_bears"));
    }

    /// 0x0075E850 takes the GUID first: a plot named by its GUID answers its resref, not the GUID.
    #[test]
    fn get_plot_res_ref_0x0065fd30_answers_the_resref_of_a_plot_named_by_guid() {
        assert_eq!(get_plot_res_ref(string("0123ABCD"), true).1[1], string("plt_bears"));
    }

    /// 0x0065FDA2: a name no plot has (FindPlot's compares are exact, case included) leaves the empty string, pushed.
    #[test]
    fn get_plot_res_ref_0x0065fd30_answers_empty_for_a_plot_not_found() {
        assert_eq!(
            get_plot_res_ref(string("plt_wolves"), true),
            (true, vec![Value::Int(7), string("")])
        );
        assert_eq!(get_plot_res_ref(string("PLT_BEARS"), true).1[1], string(""));
        assert_eq!(get_plot_res_ref(string("0123abcd"), true).1[1], string(""));
    }

    /// 0x0065FDB9/0x0065FDC3: with no plot manager the lookup is skipped, not the push: the empty string.
    #[test]
    fn get_plot_res_ref_0x0065fd30_answers_empty_with_no_plots() {
        assert_eq!(
            get_plot_res_ref(string("plt_bears"), false),
            (true, vec![Value::Int(7), string("")])
        );
    }

    /// 0x0065FD94: an argument that is not a string fails the pop, and the command fails with nothing pushed.
    #[test]
    fn get_plot_res_ref_0x0065fd30_fails_without_a_string() {
        let (run, stack) = get_plot_res_ref(Value::Int(3), true);
        assert!(!run);
        assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
    }

    /// A script that pushes 7, then `args` (the last pushed is the first popped), then calls GetPlotFlagName, with
    /// [`OnePlot`] as the plots where `plots` is set: whether the run ended without an error, and the stack it leaves.
    fn plot_flag_name(args: Vec<Value>, plots: bool) -> (bool, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut world = crate::world::World::default();
        let mut ops = vec![Op::Const(Value::Int(7))];
        ops.extend(args.into_iter().map(Op::Const));
        ops.push(Op::Action {
            command: GET_PLOT_FLAG_NAME,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut world);
        if plots {
            functions.data = Some(&OnePlot);
        }
        let run = machine.run(&script, &mut functions).is_ok();
        (run, machine.stack().to_vec())
    }

    /// GetPlotFlagName(strPlot, nFlag) as a script calls it: the flag pushed first, the plot last.
    fn get_plot_flag_name(plot: &str, flag: i32) -> Value {
        let (run, stack) = plot_flag_name(vec![Value::Int(flag), string(plot)], true);
        assert!(run);
        assert_eq!(stack.len(), 2, "{stack:?}");
        stack[1].clone()
    }

    /// 0x0065FFFA pops the plot string first, 0x00660029 the flag int second; one string is pushed over the cell beneath.
    #[test]
    fn get_plot_flag_name_0x0065ffb0_pops_the_plot_then_the_flag_and_pushes_one_string() {
        assert_eq!(arity(GET_PLOT_FLAG_NAME), Some(2));
        let (run, stack) = plot_flag_name(vec![Value::Int(7), string("plt_bears")], true);
        assert!(run);
        assert_eq!(stack, [Value::Int(7), string("BEARS_FLED")]);
    }

    /// 0x0075C600 over FindFlagStruct 0x0075C250: the name of the flag whose id is asked, wherever it is in the list, a
    /// defined flag (128 and up) as well as a stored one.
    #[test]
    fn get_plot_flag_name_0x0065ffb0_answers_the_name_of_the_flag_with_that_id() {
        assert_eq!(get_plot_flag_name("plt_bears", 3), string("BEARS_MET"));
        assert_eq!(get_plot_flag_name("plt_bears", 130), string("BEARS_DEAD"));
        assert_eq!(get_plot_flag_name("plt_bears", 7), string("BEARS_FLED"));
    }

    /// FindPlot 0x0075E850: the plot named by its GUID answers as when named by its resref.
    #[test]
    fn get_plot_flag_name_0x0065ffb0_finds_the_plot_by_guid_or_resref() {
        assert_eq!(get_plot_flag_name("0123ABCD", 130), string("BEARS_DEAD"));
        assert_eq!(get_plot_flag_name("plt_bears", 130), string("BEARS_DEAD"));
    }

    /// 0x0075C655: a flag id the plot does not list answers "".
    #[test]
    fn get_plot_flag_name_0x0065ffb0_answers_empty_for_a_flag_not_listed() {
        assert_eq!(get_plot_flag_name("plt_bears", 4), string(""));
        assert_eq!(get_plot_flag_name("plt_bears", 0), string(""));
        assert_eq!(get_plot_flag_name("plt_bears", -1), string(""));
    }

    /// 0x0075F47E: a plot not found (FindPlot's compares exact, case included) leaves the empty string.
    #[test]
    fn get_plot_flag_name_0x0065ffb0_answers_empty_for_a_plot_not_found() {
        assert_eq!(get_plot_flag_name("plt_wolves", 3), string(""));
        assert_eq!(get_plot_flag_name("PLT_BEARS", 3), string(""));
    }

    /// 0x0066004D/0x00660057: with no plot manager the lookup is skipped, not the push.
    #[test]
    fn get_plot_flag_name_0x0065ffb0_answers_empty_with_no_plots() {
        assert_eq!(
            plot_flag_name(vec![Value::Int(3), string("plt_bears")], false),
            (true, vec![Value::Int(7), string("")])
        );
    }

    /// 0x00660014 (and 0x00660030 to it): a plot that is not a string or a flag that is not an int fails the command with
    /// nothing pushed.
    #[test]
    fn get_plot_flag_name_0x0065ffb0_fails_without_a_string_and_an_int() {
        let (run, stack) = plot_flag_name(vec![Value::Int(3), Value::Int(5)], true);
        assert!(!run);
        assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        let (run, stack) = plot_flag_name(vec![string("x"), string("plt_bears")], true);
        assert!(!run);
        assert!(
            !stack.iter().any(|v| *v == string("") || *v == string("BEARS_MET")),
            "{stack:?}"
        );
    }

    /// A script that pushes 7, then `arg`, then calls GetPlotName (GET_PLOT_ENTRY_NAME), with [`OnePlot`] as the plots
    /// where `plots` is set: whether the run ended without an error, and the stack it leaves.
    fn get_plot_name(arg: Value, plots: bool) -> (bool, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut world = crate::world::World::default();
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(arg),
                Op::Action {
                    command: GET_PLOT_ENTRY_NAME,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut world);
        if plots {
            functions.data = Some(&OnePlot);
        }
        let run = machine.run(&script, &mut functions).is_ok();
        (run, machine.stack().to_vec())
    }

    /// 0x006603DD pops the one string, 0x00660462 pushes one int; the cell beneath stays.
    #[test]
    fn get_plot_name_0x00660390_pops_one_string_and_pushes_one_int() {
        assert_eq!(arity(GET_PLOT_ENTRY_NAME), Some(1));
        assert_eq!(
            get_plot_name(string("plt_bears"), true),
            (true, vec![Value::Int(7), Value::Int(500)])
        );
    }

    /// 0x00660457: the id of the plot's PlotName (field 0x32D0, `Plots::GetPlotName` 0x0075C430), the plot named by resref.
    #[test]
    fn get_plot_name_0x00660390_answers_the_plot_names_id_by_resref() {
        assert_eq!(get_plot_name(string("plt_bears"), true).1[1], Value::Int(500));
    }

    /// FindPlot 0x0075E850 takes the GUID first: the plot named by its GUID answers the same id.
    #[test]
    fn get_plot_name_0x00660390_answers_the_plot_names_id_by_guid() {
        assert_eq!(get_plot_name(string("0123ABCD"), true).1[1], Value::Int(500));
    }

    /// 0x0075EDAE: a plot not found (the compares exact, case included) leaves the default LocString, id -1.
    #[test]
    fn get_plot_name_0x00660390_answers_minus_one_for_a_plot_not_found() {
        assert_eq!(get_plot_name(string("plt_wolves"), true).1[1], Value::Int(-1));
        assert_eq!(get_plot_name(string("PLT_BEARS"), true).1[1], Value::Int(-1));
        assert_eq!(get_plot_name(string("0123abcd"), true).1[1], Value::Int(-1));
    }

    /// 0x0066041C/0x00660426: with no plot manager the lookup is skipped, not the push: -1.
    #[test]
    fn get_plot_name_0x00660390_answers_minus_one_with_no_plots() {
        assert_eq!(
            get_plot_name(string("plt_bears"), false),
            (true, vec![Value::Int(7), Value::Int(-1)])
        );
    }

    /// A script that pushes 7, then calls GetHero in `world`: the stack it leaves.
    fn get_hero(world: &mut crate::world::World) -> Vec<Value> {
        use crate::scripting::machine::{Op, Script};
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Action {
                    command: GET_HERO,
                    args: 0,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    /// 0x00660AC3: no argument is popped; one object is pushed over the cell beneath.
    #[test]
    fn get_hero_0x00660aa0_pops_nothing_and_pushes_one_object() {
        assert_eq!(arity(GET_HERO), Some(0));
        let mut world = crate::world::World::default();
        let hero = world.hero();
        assert_ne!(hero, OBJECT_INVALID);
        assert_eq!(get_hero(&mut world), [Value::Int(7), Value::Object(hero)]);
    }

    /// `CCParty::GetHero` 0x0062F390 reads the hero slot (+0x1F8), not the leader (+0x1E8): with a follower made the
    /// leader, the hero is still the creature CreateHero made, the one IsHero answers TRUE for.
    #[test]
    fn get_hero_0x00660aa0_answers_the_hero_not_the_leader() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        let follower = world.add(
            ObjectType::Creature,
            "alistair",
            "gen00fl_alistair",
            world.module(),
            Vec3::ZERO,
        );
        crate::game::party::membership::set_leader(&mut world, follower);
        assert_eq!(crate::game::party::membership::leader(&world), follower);
        let stack = get_hero(&mut world);
        assert_eq!(stack[1], Value::Object(hero));
        assert!(world.is_hero(hero));
        assert!(!world.is_hero(follower));
    }

    /// 0x006603F7: an argument that is not a string fails the command, nothing pushed.
    #[test]
    fn get_plot_name_0x00660390_fails_without_a_string() {
        let (run, stack) = get_plot_name(Value::Float(1.0), true);
        assert!(!run);
        assert!(
            !stack.contains(&Value::Int(500)) && !stack.contains(&Value::Int(-1)),
            "{stack:?}"
        );
    }

    /// A script that pushes 7, then `arg`, then calls SetCreaturesGlobalMaxTimeBeforeDecay: whether the run ended
    /// without an error, and the stack it leaves.
    fn set_time_before_decay(world: &mut crate::world::World, arg: Value) -> (bool, Vec<Value>) {
        use crate::scripting::machine::{Op, Script};
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(arg),
                Op::Action {
                    command: SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let run = machine.run(&script, &mut Functions::new(world)).is_ok();
        (run, machine.stack().to_vec())
    }

    /// 0x00665662: the popped int is stored as the global time before decay ([0x00C021C4]), in milliseconds as given;
    /// the handler returns 0 (0x00665668) and pushes nothing, the cell beneath left where it was.
    #[test]
    fn set_creatures_time_before_decay_0x00665630_stores_the_int_and_pushes_nothing() {
        assert_eq!(arity(SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY), Some(1));
        let mut world = crate::world::World::default();
        let (run, stack) = set_time_before_decay(&mut world, Value::Int(90_000));
        assert!(run);
        assert_eq!(stack, [Value::Int(7)]);
        assert_eq!(world.decay.total_ms, 90_000.0);
    }

    /// The store replaces the 60000 ms default ([`crate::game::combat::decay::TOTAL_MS`]) that the decay reads, and any int is
    /// stored as given (no clamp between 0x0066565F and 0x00665662): 0 and a negative included; a later call replaces it.
    #[test]
    fn set_creatures_time_before_decay_0x00665630_replaces_the_default_with_any_int() {
        let mut world = crate::world::World::default();
        assert_eq!(world.decay.total_ms, crate::game::combat::decay::TOTAL_MS);
        assert_eq!(world.decay.saved_total(false), None);
        set_time_before_decay(&mut world, Value::Int(5000));
        assert_eq!(world.decay.total_ms, 5000.0);
        // The save keeps the time once a script changed the default (SavegameCreatureTimeBeforeDecay).
        assert_eq!(world.decay.saved_total(false), Some(5000));
        set_time_before_decay(&mut world, Value::Int(0));
        assert_eq!(world.decay.total_ms, 0.0);
        set_time_before_decay(&mut world, Value::Int(-1));
        assert_eq!(world.decay.total_ms, -1.0);
        set_time_before_decay(&mut world, Value::Int(i32::MAX));
        assert_eq!(world.decay.total_ms, f64::from(i32::MAX));
    }

    /// 0x0066564A: when StackPopInteger (0x00A2F3C0) fails, the command fails (0xFFFFFD81, 0x0066564C) and the global
    /// is left as it was.
    #[test]
    fn set_creatures_time_before_decay_0x00665630_fails_without_an_int_and_keeps_the_global() {
        let mut world = crate::world::World::default();
        set_time_before_decay(&mut world, Value::Int(30_000));
        let (run, _) = set_time_before_decay(&mut world, Value::String(Arc::from("90000")));
        assert!(!run);
        assert_eq!(world.decay.total_ms, 30_000.0);
        let (run, _) = set_time_before_decay(&mut world, Value::Float(1.0));
        assert!(!run);
        assert_eq!(world.decay.total_ms, 30_000.0);
    }

    /// A script that pushes 7, then calls GetPartyLeader: the stack it leaves.
    fn get_party_leader(world: &mut crate::world::World) -> Vec<Value> {
        use crate::scripting::machine::{Op, Script};
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Action {
                    command: GET_PARTY_LEADER,
                    args: 0,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    /// 0x0066AC47: nothing is popped; one object is pushed over the cell beneath.
    #[test]
    fn get_party_leader_0x0066ac20_pops_nothing_and_pushes_one_object() {
        assert_eq!(arity(GET_PARTY_LEADER), Some(0));
        let mut world = crate::world::World::default();
        let hero = world.hero();
        assert_eq!(get_party_leader(&mut world), [Value::Int(7), Value::Object(hero)]);
    }

    /// 0x0066AC33: with a party, its leader (+0x1E8): the hero, the first member to join, until SetPartyLeader makes
    /// another creature the leader.
    #[test]
    fn get_party_leader_0x0066ac20_answers_the_partys_leader() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        assert_eq!(get_party_leader(&mut world)[1], Value::Object(hero));
        let follower = world.add(ObjectType::Creature, "follower", "", world.module(), Vec3::ZERO);
        crate::game::party::membership::set_leader(&mut world, follower);
        assert_eq!(get_party_leader(&mut world)[1], Value::Object(follower));
    }

    /// +0x1E8 is the leader, not the controlled creature: a switch of control (0x006368F0 only compares it) leaves the
    /// answer as it was.
    #[test]
    fn get_party_leader_0x0066ac20_answers_the_leader_not_the_controlled_creature() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        let follower = world.add(ObjectType::Creature, "follower", "", world.module(), Vec3::ZERO);
        crate::game::party::selection::set_selection(&mut world, follower, false);
        assert_eq!(get_party_leader(&mut world)[1], Value::Object(hero));
    }

    /// 0x0066AC27 then the JZ at 0x0066AC31: with no party (`CClientExoApp::GetParty` 0x005D57C0 answering 0), the
    /// answer is OBJECT_INVALID, not the hero.
    #[test]
    fn get_party_leader_0x0066ac20_answers_object_invalid_without_a_party() {
        let mut world = crate::world::World::default();
        let party = world.party();
        world.destroy(party);
        assert!(crate::game::party::membership::get_party(&world).is_none());
        assert_ne!(world.hero(), OBJECT_INVALID);
        assert_eq!(
            get_party_leader(&mut world),
            [Value::Int(7), Value::Object(OBJECT_INVALID)]
        );
    }

    /// A script that pushes 7, then `target`, `entry` and `channel` (the channel on top, the first popped), then calls
    /// LogTrace: whether the run ended without an error, the stack it leaves and the log lines written.
    fn log_trace(channel: Value, entry: Value, target: Value) -> (bool, Vec<Value>, Vec<String>) {
        use crate::scripting::machine::{Op, Script};
        let mut world = crate::world::World::default();
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(target),
                Op::Const(entry),
                Op::Const(channel),
                Op::Action {
                    command: LOG_TRACE,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut world);
        let run = machine.run(&script, &mut functions).is_ok();
        let log = functions.log.clone();
        (run, machine.stack().to_vec(), log)
    }

    fn text(s: &str) -> Value {
        Value::String(Arc::from(s))
    }

    /// 0x006688FA, 0x00668921, 0x0066894C: the int, the string and the object are all popped, and nothing is pushed
    /// (0x006689F8): the cell beneath is left alone.
    #[test]
    fn log_trace_0x006688a0_pops_three_and_pushes_nothing() {
        assert_eq!(arity(LOG_TRACE), Some(3));
        let (run, stack, log) = log_trace(Value::Int(1), text("hello"), Value::Object(OBJECT_INVALID));
        assert!(run);
        assert_eq!(stack, [Value::Int(7)]);
        assert_eq!(log.len(), 1);
    }

    /// 0x006689B5: the entry is logged on the Script channel ([`SCRIPT_LOG_CHANNEL`]) whatever channel the script
    /// names; the popped int is never read, so every channel gives the same line.
    #[test]
    fn log_trace_0x006688a0_logs_the_entry_on_the_script_channel_whatever_the_channel() {
        let line = format!("[{SCRIPT_LOG_CHANNEL}] hello");
        for channel in [0, 1, 5, SCRIPT_LOG_CHANNEL, -1] {
            let (_, _, log) = log_trace(Value::Int(channel), text("hello"), Value::Object(OBJECT_INVALID));
            assert_eq!(log, std::slice::from_ref(&line), "channel {channel}");
        }
    }

    /// 0x0066897C: the target is looked up and the answer dropped, so an object that is there (the hero every new
    /// world has, the same id in each) and OBJECT_INVALID give the same line.
    #[test]
    fn log_trace_0x006688a0_keeps_the_target_out_of_the_line() {
        let hero = crate::world::World::default().hero();
        assert_ne!(hero, OBJECT_INVALID);
        assert_eq!(crate::world::World::default().hero(), hero);
        let (run, _, with_hero) = log_trace(Value::Int(2), text("hello"), Value::Object(hero));
        assert!(run);
        let (_, _, without) = log_trace(Value::Int(2), text("hello"), Value::Object(OBJECT_INVALID));
        assert_eq!(with_hero, without);
        assert_eq!(with_hero, [format!("[{SCRIPT_LOG_CHANNEL}] hello")]);
    }

    /// 0x00668905: a channel that is not an int fails the command (0x00668910), nothing logged.
    #[test]
    fn log_trace_0x006688a0_fails_without_an_int_and_logs_nothing() {
        let (run, _, log) = log_trace(Value::Float(1.0), text("hello"), Value::Object(OBJECT_INVALID));
        assert!(!run);
        assert!(log.is_empty(), "{log:?}");
    }

    /// 0x00668928: an entry that is not a string fails the command (0x00668937), nothing logged.
    #[test]
    fn log_trace_0x006688a0_fails_without_a_string_and_logs_nothing() {
        let (run, _, log) = log_trace(Value::Int(1), Value::Int(3), Value::Object(OBJECT_INVALID));
        assert!(!run);
        assert!(log.is_empty(), "{log:?}");
    }

    /// 0x00668953: a target that is not an object fails the command (to 0x00668937), nothing logged.
    #[test]
    fn log_trace_0x006688a0_fails_without_an_object_and_logs_nothing() {
        let (run, _, log) = log_trace(Value::Int(1), text("hello"), Value::Int(4));
        assert!(!run);
        assert!(log.is_empty(), "{log:?}");
    }

    /// GetCreatureProperty(o, property, kind) as a script calls it, over the int 7: the kind pushed first, the object
    /// last. The stack it leaves.
    fn get_creature_property(world: &mut crate::world::World, o: u32, property: i32, kind: i32) -> Vec<Value> {
        use crate::scripting::machine::{Op, Script};
        let ops = vec![
            Op::Const(Value::Int(7)),
            Op::Const(Value::Int(kind)),
            Op::Const(Value::Int(property)),
            Op::Const(Value::Object(o)),
            Op::Action {
                command: GET_CREATURE_PROPERTY,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    /// GetCreatureProperty 0x0066D0E0 pops the object, the property, then the value type (0x0066CF6E, 0x0066CF8C,
    /// 0x0066CFA8 in the helper 0x0066CF60) and pushes one float (0x0066D105) over the cell beneath.
    #[test]
    fn get_creature_property_0x0066d0e0_pops_object_property_type_and_pushes_one_float() {
        use crate::world::properties::BASE;
        assert_eq!(arity(GET_CREATURE_PROPERTY), Some(3));
        let (mut w, c, _) = set_creature_property_world();
        assert_eq!(
            get_creature_property(&mut w, c, ATTRIBUTE, BASE),
            [Value::Int(7), Value::Float(10.0)]
        );
    }

    /// The helper's jump table (0x0066CFEF): 1 the total (0x006435C0), 2 the base (0x006436B0), 3 the current
    /// (0x006437A0), 4 the modifier (0x00643890).
    #[test]
    fn get_creature_property_0x0066d0e0_answers_total_base_current_modifier_by_type() {
        use crate::world::properties::{BASE, CURRENT, MODIFIER, TOTAL};
        let (mut w, c, _) = set_creature_property_world();
        let props = &mut w.get_mut(c).unwrap().properties;
        props.insert((crate::game::combat::HEALTH, MODIFIER), 6.0);
        props.insert((crate::game::combat::HEALTH, CURRENT), 20.0);
        let health = crate::game::combat::HEALTH;
        assert_eq!(get_creature_property(&mut w, c, health, TOTAL)[1], Value::Float(56.0));
        assert_eq!(get_creature_property(&mut w, c, health, BASE)[1], Value::Float(50.0));
        assert_eq!(get_creature_property(&mut w, c, health, CURRENT)[1], Value::Float(20.0));
        assert_eq!(get_creature_property(&mut w, c, health, MODIFIER)[1], Value::Float(6.0));
    }

    /// The value is pushed as the property's float (FLD/FSTP at 0x0066D0F8-0x0066D102, no `_ftol2_sse`): 12.75 stays
    /// 12.75, -2.5 stays -2.5.
    #[test]
    fn get_creature_property_0x0066d0e0_pushes_the_float_untruncated() {
        use crate::world::properties::{BASE, MODIFIER};
        let (mut w, c, _) = set_creature_property_world();
        let props = &mut w.get_mut(c).unwrap().properties;
        props.insert((ATTRIBUTE, BASE), 12.75);
        props.insert((ATTRIBUTE, MODIFIER), -2.5);
        assert_eq!(
            get_creature_property(&mut w, c, ATTRIBUTE, BASE)[1],
            Value::Float(12.75)
        );
        assert_eq!(
            get_creature_property(&mut w, c, ATTRIBUTE, MODIFIER)[1],
            Value::Float(-2.5)
        );
    }

    /// A value type outside 1 to 4 leaves the -1.0 (0x00AE2E00, stored at 0x0066D0EB; the JA at 0x0066CFE9).
    #[test]
    fn get_creature_property_0x0066d0e0_answers_minus_one_for_a_type_outside_1_to_4() {
        let (mut w, c, _) = set_creature_property_world();
        for kind in [0, 5, -1, 100] {
            assert_eq!(
                get_creature_property(&mut w, c, ATTRIBUTE, kind)[1],
                Value::Float(-1.0),
                "type {kind}"
            );
        }
    }

    /// Anything `GetCreatureById` (0x005D58C0) finds no creature for answers -1.0 (the JZ at 0x0066CFC3): a placeable
    /// holding health of its own, an item, an invalid id.
    #[test]
    fn get_creature_property_0x0066d0e0_answers_minus_one_for_anything_not_a_creature() {
        use crate::world::properties::{BASE, CURRENT, TOTAL};
        let (mut w, c, p) = set_creature_property_world();
        let area = w.get(c).unwrap().area;
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        for o in [p, item, OBJECT_INVALID] {
            for kind in [TOTAL, BASE, CURRENT] {
                assert_eq!(
                    get_creature_property(&mut w, o, crate::game::combat::HEALTH, kind)[1],
                    Value::Float(-1.0)
                );
            }
        }
    }

    /// Runs one command with [`TwoStrings`] as the talk table: the stack it leaves.
    fn run_named(world: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
        use crate::scripting::machine::{Op, Script};
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(world);
        functions.data = Some(&TwoStrings);
        machine.run(&script, &mut functions).unwrap();
        machine.stack().to_vec()
    }

    /// GetName(object) as a script calls it.
    fn get_name(world: &mut World, o: u32) -> Vec<Value> {
        run_named(world, GET_NAME, &[Value::Object(o)])
    }

    /// GetName (0x0066BBA0): an object found by `GetObjectById` (0x0066BC1D) answers its name attribute's text (+0xD4,
    /// `LocString::GetText` at 0x0066BC33): the text SetName gave it, also over a strref SetLocName gave before (the text is
    /// there, so `GetText` 0x004D1EB0 does not look the strref up).
    #[test]
    fn get_name_0x0066bba0_answers_the_name_set_name_gave() {
        use crate::scripting::commands::{SET_LOC_NAME, SET_NAME};
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        run_named(&mut w, SET_NAME, &[Value::Object(c), text("Rex")]);
        assert_eq!(get_name(&mut w, c), [text("Rex")]);
        let d = creature(&mut w, area, 0, Vec3::ZERO);
        run_named(&mut w, SET_LOC_NAME, &[Value::Object(d), Value::Int(42)]);
        run_named(&mut w, SET_NAME, &[Value::Object(d), text("Rex")]);
        assert_eq!(get_name(&mut w, d), [text("Rex")]);
    }

    /// GetName (0x0066BBA0): the name attribute given a strref by SetLocName answers the talk table's text of it.
    #[test]
    fn get_name_0x0066bba0_answers_the_strrefs_text_set_loc_name_gave() {
        use crate::scripting::commands::{SET_LOC_NAME, SET_NAME};
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        run_named(&mut w, SET_NAME, &[Value::Object(c), text("Rex")]);
        run_named(&mut w, SET_LOC_NAME, &[Value::Object(c), Value::Int(42)]);
        assert_eq!(get_name(&mut w, c), [text("Ostagar")]);
    }

    /// GetName (0x0066BBA0): an area (`GetAreaById` at 0x0066BC4F) answers the text of its `.are` Name LocString (+0x158,
    /// 0x0066BC5E), not its tag; one with no Name answers the LocString's default, "".
    #[test]
    fn get_name_0x0066bba0_an_area_answers_its_are_name() {
        use crate::world::area as area_rules;
        use crate::world::state::script_variables::Locals;
        let mut w = World::default();
        let named = area_rules::add_area_object(&mut w, None, "ost100ar", "", Locals::default(), Some(43));
        let unnamed = area_rules::add_area_object(&mut w, None, "other", "", Locals::default(), None);
        assert_eq!(get_name(&mut w, named), [text("Lothering")]);
        assert_eq!(get_name(&mut w, unnamed), [text("")]);
    }

    /// GetName (0x0066BBA0): an area takes the branch at 0x0066BC58, whose one `LocString::GetText` (0x0066BC5E) is of the
    /// area's +0x158; the +0xD4 name attribute is the object branch's (0x0066BC26), so a name string held on an area changes
    /// nothing of its answer.
    #[test]
    fn get_name_0x0066bba0_an_area_reads_no_name_string() {
        use crate::world::area as area_rules;
        use crate::world::state::script_variables::Locals;
        let mut w = World::default();
        let a = area_rules::add_area_object(&mut w, None, "ost100ar", "", Locals::default(), Some(42));
        w.get_mut(a).unwrap().strings.insert("name", "Other".into());
        assert_eq!(get_name(&mut w, a), [text("Ostagar")]);
        let b = area_rules::add_area_object(&mut w, None, "lot100ar", "", Locals::default(), None);
        w.get_mut(b).unwrap().strings.insert("name", "Other".into());
        assert_eq!(get_name(&mut w, b), [text("")]);
    }

    /// GetName (0x0066BBA0): the module (`GetModuleById` at 0x0066BC7A) answers its name (`CCModule::ForScript_GetName`
    /// 0x0051B370, +0x230, at 0x0066BC8A), not its tag; an empty name answers "".
    #[test]
    fn get_name_0x0066bba0_the_module_answers_its_name() {
        let mut w = World::default();
        let module = w.module();
        w.module_name = "Single Player".into();
        assert_eq!(get_name(&mut w, module), [text("Single Player")]);
        w.module_name = String::new();
        assert_eq!(get_name(&mut w, module), [text("")]);
    }

    /// GetName (0x0066BBA0): the party is found by none of `GetObjectById`, `GetAreaById` and `GetModuleById`, and answers
    /// the empty string the handler began with (0x0066BBDA), even with a name or strref of its own.
    #[test]
    fn get_name_0x0066bba0_the_party_answers_empty() {
        let mut w = World::default();
        let party = w.party();
        w.get_mut(party).unwrap().strings.insert("name", "Wardens".into());
        w.get_mut(party).unwrap().state.insert("name_strref", 42);
        assert_eq!(get_name(&mut w, party), [text("")]);
    }

    /// GetName (0x0066BBA0): an id naming nothing, OBJECT_INVALID among them, answers "".
    #[test]
    fn get_name_0x0066bba0_an_id_naming_nothing_answers_empty() {
        let mut w = World::default();
        let none = w.module() + 1000;
        assert!(w.get(none).is_none());
        assert_eq!(get_name(&mut w, none), [text("")]);
        assert_eq!(get_name(&mut w, OBJECT_INVALID), [text("")]);
    }

    /// GetName (0x0066BBA0): one object popped, one string pushed (0x0066BCB7); the name is left as it was.
    #[test]
    fn get_name_0x0066bba0_pops_one_pushes_one_and_changes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().strings.insert("name", "Rex".into());
        let stack = get_name(&mut w, c);
        assert_eq!(stack, [text("Rex")]);
        assert_eq!(get_name(&mut w, c), stack);
        assert_eq!(w.get(c).unwrap().strings.get("name").map(String::as_str), Some("Rex"));
    }

    fn to_string(w: &mut World, v: Value) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, TO_STRING, &[v])
    }

    /// `ScriptCommand::TOSTRING` (0x00668F30): an int is written by `ForScript_IntToString` (0x004C2B10 at 0x00668FE7) as
    /// its signed decimal text.
    #[test]
    fn to_string_0x00668f30_writes_an_int_as_signed_decimal() {
        let (mut w, _) = world();
        assert_eq!(to_string(&mut w, Value::Int(65)), [text("65")]);
        assert_eq!(to_string(&mut w, Value::Int(-7)), [text("-7")]);
        assert_eq!(to_string(&mut w, Value::Int(i32::MIN)), [text("-2147483648")]);
    }

    /// 0x00668F30: a float is written by `ForScript_FloatToString` (0x004C2B80 at 0x00668FFF) as "%f", six decimals.
    #[test]
    fn to_string_0x00668f30_writes_a_float_with_six_decimals() {
        let (mut w, _) = world();
        assert_eq!(to_string(&mut w, Value::Float(1.5)), [text("1.500000")]);
        assert_eq!(to_string(&mut w, Value::Float(-2.0)), [text("-2.000000")]);
    }

    /// 0x00668F30: an object that is a `CCObject` (the slot +0x18 cast) answers its tag (+0xB8, read at 0x00669037), not its
    /// name or resref.
    #[test]
    fn to_string_0x00668f30_answers_an_objects_tag() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "guard_01", "guard", area, Vec3::ZERO);
        w.get_mut(c).unwrap().strings.insert("name", "Rex".into());
        let p = w.add(ObjectType::Placeable, "chest_02", "chest", area, Vec3::ZERO);
        assert_eq!(to_string(&mut w, Value::Object(c)), [text("guard_01")]);
        assert_eq!(to_string(&mut w, Value::Object(p)), [text("chest_02")]);
    }

    /// 0x00668F30: an id `GetGameObjectById` (0x005D5840) finds nothing for skips the assign (the JZ at 0x0066901F) and
    /// pushes the empty string, OBJECT_INVALID too.
    #[test]
    fn to_string_0x00668f30_answers_empty_for_an_id_naming_nothing() {
        let (mut w, _) = world();
        let none = w.module() + 1000;
        assert!(w.get(none).is_none());
        assert_eq!(to_string(&mut w, Value::Object(none)), [text("")]);
        assert_eq!(to_string(&mut w, Value::Object(OBJECT_INVALID)), [text("")]);
    }

    /// 0x00668F30: the module, an area and the party are game objects but no `CCObject` (the slot +0x18 cast null, the JZ
    /// at 0x0066902C): each answers "OBJECT_INVALID" (0x00B082C0), not its tag.
    #[test]
    fn to_string_0x00668f30_answers_object_invalid_for_the_module_an_area_and_the_party() {
        let (mut w, area) = world();
        let (module, party) = (w.module(), w.party());
        for o in [module, area, party] {
            assert!(w.get(o).is_some(), "{o}");
            assert_eq!(to_string(&mut w, Value::Object(o)), [text("OBJECT_INVALID")], "{o}");
        }
    }

    /// 0x00668F30: any type other than int, float and object (the JNZ at 0x00669009), a string or a resource, answers
    /// "(can not cast variable to string)" (0x00B08328), not its own text.
    #[test]
    fn to_string_0x00668f30_refuses_any_other_type() {
        let (mut w, _) = world();
        let refusal = [text("(can not cast variable to string)")];
        assert_eq!(to_string(&mut w, text("x")), refusal);
        assert_eq!(to_string(&mut w, Value::Resource(Arc::from("r"))), refusal);
    }

    /// 0x00668F30: one value popped (0x00668F96) and one string pushed (0x00669071); the cell beneath is left under it.
    #[test]
    fn to_string_0x00668f30_pops_one_and_pushes_one_string() {
        let (mut w, _) = world();
        let hero = w.hero();
        let stack = crate::test_support::call_counted(&mut w, hero, TO_STRING, &[Value::Int(3), Value::Int(7)], 1);
        assert_eq!(stack, [Value::Int(7), text("3")]);
    }
}
