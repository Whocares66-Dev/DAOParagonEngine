//! Script functions of the game's state (dev/plan.md, workstream 3): the hero and the party, the
//! plot flags, a creature's properties and death, the data tables, the game mode, and logging.
//! Taken in the census's order (the scripts calling each, most first) as the spawn path reaches
//! them.

use crate::math::Vec2;
use crate::math::Vec3;

use crate::world::World;
use crate::world::state::object::ObjectType;

/// The tests' tables where only the personal spaces matter: every apr_base row's `PerSpace` a human's, 0.35, nothing
/// else.
#[cfg(test)]
pub(crate) const HUMAN_SPACES: crate::test_support::Tables = crate::test_support::Tables {
    floats: &[(crate::TABLE_APPEARANCE, "PerSpace", crate::test_support::ANY, 0.35)],
    ..crate::test_support::Tables::NONE
};

/// Functions over `world` with [`HUMAN_SPACES`] for tables.
#[cfg(test)]
pub(crate) fn human_spaces(world: &mut crate::world::World) -> crate::scripting::commands::Functions<'_> {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(&HUMAN_SPACES);
    f
}

/// A placeable's transition animation: its animation row, and what the placeable's own tree says of its clip for
/// `CCObject::IsAnimationLooping` (0x00695390, to `AnimBase::IsAnimationLooping` 0x00A5E940): none where the placeable
/// has no tree, `Some(None)` where the tree has no node for the clip, else the node's flag
/// ([`crate::animation::ClipNodeLoops`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceableTransition {
    pub animation: i32,
    pub tree_loops: crate::animation::ClipNodeLoops,
}

/// The game's data tables, as `GetM2DA*` read them: a cell of a table by its m2da_base number
/// (with a table file's name for one of a group), its column and its row's id. Every method answers none (or
/// nothing) where the host has no such data, so a host gives only what it has.
pub trait Data {
    fn m2da_int(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<String> {
        None
    }
    /// The length of a prj_base row's model along its forward axis (+0x46C, `CProjectile::LoadModel` 0x007E7390); none
    /// where the host has no models.
    fn projectile_length(&self, _projectile: i32) -> Option<f32> {
        None
    }
    /// The width of a prj_base row's model (+0x470, `CProjectile::LoadModel` 0x007E7633: the bounding box's extent
    /// across the flight, along X); none where the host has no models.
    fn projectile_width(&self, _projectile: i32) -> Option<f32> {
        None
    }
    /// Whether a prj_base row's model loads (`AnimBase::LoadModel` 0x00A5CEB0, which `CProjectile::LoadModel`
    /// 0x007E7390 calls for a row other than 0); none where the host has no models.
    fn projectile_model_loads(&self, _projectile: i32) -> Option<bool> {
        None
    }
    /// The add-ins' list scripts table, as the engine builds it from every `PRCSCR_*.gda` (`M2DA::M2DA(L"PRCSCR_")`,
    /// 0x006FBA00): each row the game takes, (ID, AreaListName, Script), in the order of the merged table's one row
    /// vector, by ID (DAOLib dev/FILES.md, "One merged object per table"). Empty where the host has none.
    fn list_scripts(&self) -> Vec<(i32, String, String)> {
        Vec::new()
    }
    /// Whether a conversation of that name opens (`Conversation::Open` 0x007EF310: a name, its `.dlg` found, and a
    /// conversation's header, [`crate::conversation::file::has_conv_header`]). Without the install, none does.
    fn conversation_opens(&self, _name: &str) -> bool {
        false
    }
    /// A placeable's state controller row for a state (placeable_types' StateController table, by
    /// the placeable's appearance): Action0, Success0, Success0a, Action1, Success1, Success1a,
    /// BlockVis.
    fn placeable_state(&self, _appearance: i32, _state: i32) -> Option<[i32; 7]> {
        None
    }
    /// How many states a placeable's state controller table has (`[table + 0x20]`, the count
    /// `ForScript_SetPlaceableState` 0x0074F9D0 clamps against); none where the type has no controller (`CCPlaceable`
    /// +0x654 null). A host that gives rows only has a controller where state 0's row exists, and no count to clamp to.
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        self.placeable_state(appearance, 0).map(|_| i32::MAX)
    }
    /// A placeable's walk-grid patch for a state (`CCPlaceable` +0x690, its `.pwk`'s patches by state, indexed by the
    /// state +0x658): what `CCPlaceable::Covers` (0x0074DC40) tests a point against, whether or not the appearance is
    /// ever stamped on the grid. None where the appearance has no patches, the state is past them, or the host cannot
    /// say.
    fn walk_patch(&self, _appearance: i32, _state: i32) -> Option<crate::ai::pathfinding::placeable_patch::WalkPatch> {
        None
    }
    /// The groups mask a placeable's model's physics object answers as the model enters the scene (`AddToScene`
    /// 0x0074F7A0: `PhysicsObject::GetGroupsMask` 0x00839080, the first of its node actors' masks that is not 0, 0 for
    /// a model with no shapes); none for a type with no model, or whose `EnableCollisionEvent` the table does not give.
    fn placeable_groups_mask(&self, _appearance: i32) -> Option<u32> {
        None
    }
    /// The transition animation of a state change (`PlaceableStateTable::GetTransitionAnimation(from, to)` 0x00A3BA80):
    /// none where there is none (its id 0) or the host cannot say.
    fn placeable_transition(&self, _appearance: i32, _from: i32, _to: i32) -> Option<PlaceableTransition> {
        None
    }
    /// An appearance's `DecayBehaviour` (apr_base's column, 0x006A3A80); none where the host has no such table.
    fn decay_behaviour(&self, _appearance: i32) -> Option<i32> {
        None
    }
    /// Whether a creature's loaded model, built for the appearance row `first` (its first: the kind byte `+0x10` only
    /// the constructors write, so a later row does not change it), can take the row `new` (`SETAPPEARANCETYPE`
    /// 0x00674C80: the model's kind bits against `GetModelKind` of the new row; core's `character::CanTakeAppearance`);
    /// none where the host cannot say, or where the first row has no kind (such a creature has no animation base,
    /// `AnimBase::Create` 0x00A61770 of kind 0, and the command tests none), taken as yes.
    fn model_takes_appearance(&self, _first: i32, _new: i32) -> Option<bool> {
        None
    }
    /// The length in seconds of the clip an animation row plays in a creature's own tree (the exe's 0x00A5F7A0, via
    /// the animation tree of the appearance and gender: `Index::anim_clip`); none where the host has none.
    fn animation_length(&self, _appearance: i32, _gender: i32, _row: i32) -> Option<f32> {
        None
    }
    /// What a body's trees `trees` say of the row's own clip, for `AnimBase::IsAnimationLooping` (0x00A5E940,
    /// [`crate::animation::is_animation_looping`]): none where the host has no trees' files or the set is empty (no
    /// model loaded), `Some(None)` where no tree of the set has the row's own clip (its Replacement is not followed),
    /// else the flag of the node in the first tree, in the set's order, that has it (`FindTreeNameForClip` 0x00A5E730,
    /// then `ModelAnimationTree::IsLooping` 0x00813CA0: `~flags & 1`).
    fn clip_loops(&self, _trees: &crate::animation::trees::TreeSet, _row: i32) -> crate::animation::ClipNodeLoops {
        None
    }
    /// The lengths in seconds of the clips the visual of a row of the visual effects table plays, one for each phase
    /// (cast, impact, duration, cessation: [`crate::rendering::visual_effect::phases::PLAYED`]), 0 for a phase the
    /// row's tree has no clip for: what `CCObject::AnimationLength` (0x00694E50, `AnimBase::GetNodeLengthById`
    /// 0x00A5F7A0) answers of the visual's own object for each phase's row; `FitDurationToVisual` (0x0079FA70) and
    /// `CCVisualEffect::GetStopMode` (0x007E9AD0) ask the rows 0x1F5 to 0x1F7. They are the lengths of the files the
    /// row's tree names, so they are answered without the visual being drawn. None where the host has no files, or no
    /// such row.
    fn visual_clip_seconds(&self, _row: i32) -> Option<crate::rendering::visual_effect::phases::ClipLengths> {
        None
    }
    /// `CCArea::LineOfSight` (0x0067C3F0) over the area shown, between two points as given (the callers add the
    /// eye height): whether the closest hit under mask 0x24 lets sight through (none: yes; the level: no; a
    /// placeable: unless it blocks sight). None where the host has no collision.
    fn line_of_sight(&self, _from: Vec3, _to: Vec3) -> Option<bool> {
        None
    }
    /// The attack's sight test (`Combat::LineOfSight`, 0x0067C750 over 0x0067C610 and 0x0067C3F0): the closest hit
    /// under `mask` between two points as given (the ends already raised, `combat::attack::SightRay`) blocks, unless it
    /// is a placeable that is the `ignore` object or does not block sight (doors and base type 8, 0x0067A670), or lies
    /// within 0.1 m of `end` (the target's unraised point). None where the host has no collision.
    fn attack_line_of_sight(&self, _from: Vec3, _to: Vec3, _ignore: u32, _end: Vec3, _mask: u32) -> Option<bool> {
        None
    }
    /// The rooms' part of `CCCreature::CanPerceive` (0x006A2BB0) as `TriggerPerception` (0x0065A7B0) asks it: the
    /// first creature has a room (its +0x150 found by 0x0067B430) and the second stands in a room that room sees
    /// (0x00A285D0 on the second's +0x41C: 0x0067A3C0, its own bits against the first room's visible mask), the
    /// perception update's area query's test (`perception::perceive_with`'s `view`). None where the host has no rooms
    /// (the test is then passed).
    fn room_views(&self, _world: &World, _a: u32, _b: u32) -> Option<bool> {
        None
    }
    /// The rooms a creature's room sees, the mask a query of the area's creature tree is made with
    /// ([`crate::world::area::creature_tree::RoomsSeen`]: `CCArea::SpatialQuerySphere` 0x00686F70's first argument, a
    /// room's +0x278). None where the host has no rooms (every room is then taken as seen).
    fn rooms_seen(&self, _world: &World, _id: u32) -> Option<crate::world::rooms::RoomMask> {
        None
    }
    /// The rooms an object counts in for the party's room tests (`CCParty::IsObjectInMemberRoom` 0x00637460): its own
    /// room (+0x150) first, then the two (+0x6A8, +0x6AC) of the object its slot 0x24 (`AsPlaceable`) answers, the
    /// placeable itself; empty where the host has no rooms.
    fn object_rooms(&self, _world: &World, _o: u32) -> Vec<i32> {
        Vec::new()
    }
    /// `CCArea::IsLocationSafe` (0x0073DE70) for the script command `ISLOCATIONSAFE` (0x0065AF40), which has no mover:
    /// the walk grid's `IsFree` at `at` with the radius 0.25 (the path's 0.5 halved) and the one ray over the level's
    /// shapes and the probe's controllers ([`crate::world::placement::SafeProbe::half`] 0.5). None where the host has
    /// no walk grid: the core then takes the walk as free and tests the creatures' controllers alone.
    fn location_safe(&self, _at: Vec3, _probe: &crate::world::placement::SafeProbe) -> Option<bool> {
        None
    }
    /// The ground under a point of the area shown (the engine's GroundHeight, 0x00685430: a ray down
    /// from z + 3.0 m, the input z where nothing is met); none where the host has no collision.
    /// Objects made by CreateObject, and the point GetSafeLocation or a safe SetPosition finds, are
    /// put on it.
    fn ground_height(&self, _at: Vec3) -> Option<f32> {
        None
    }
    /// The free ground a formation spot is moved to (`SlotLocation`'s cleanup, which GetFollowerWouldBeLocation's
    /// `GetFollowerWouldBeLocation` 0x00632640 reaches through `PartyFollow::WouldBeLocation` 0x00760810): the host's
    /// walk grid's ([`crate::game::party::follow::Ground`]); None where it has none or nothing is free, and the spot
    /// stays as it is.
    fn free_formation_spot(&self, _spot: Vec3, _toward: Vec3) -> Option<Vec3> {
        None
    }
    /// `MovementPath::Direct(1, 1)` (0x00A626F0, which is `Pathfinding::World::CanWalkStraight` 0x00A46710 with flags 1
    /// and 1: creature stamps and the placeable counter ignored) on the walk grid of the area shown, from `from` to
    /// `to` for the pathfinder's `mover` as the last search left it (not the asker's). None where the host has no walk
    /// grid.
    fn walk_straight(
        &self,
        _from: Vec3,
        _to: Vec3,
        _mover: crate::ai::pathfinding::area_grids::PathfinderMover,
    ) -> Option<bool> {
        None
    }
    /// `CCArea::GetSafeLocation` (0x0073E370) the way `PartyFollow::SlotLocation` calls it (0x007607CD): about `at`,
    /// rings from `min_radius` out to `max_radius`, reachable flag 1, snap 0 (the point keeps its z), creatureCheck 1
    /// (the probe's discs); a `min_radius` other than 0 skips the test of the point itself. None where the host has no
    /// walk grid.
    fn safe_search_beyond(
        &self,
        _at: Vec3,
        _min_radius: f32,
        _max_radius: f32,
        _probe: &crate::world::placement::SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        None
    }
    /// Whether a creature's capsule at `feet` overlaps a shape of the area's collision under the snap's mask
    /// (0x006B1600, `OverlapCapsule` 0x0082EC20; see `placement.rs`): vertical, of `radius`, a cylinder `height` long,
    /// its centre `above` the feet. None where the host has no collision.
    fn capsule_overlaps(&self, _feet: Vec3, _radius: f32, _height: f32, _above: f32) -> Option<bool> {
        None
    }
    /// Whether a creature's controller capsule of `radius` and cylinder `height`, centred `above` the `feet`, overlaps
    /// a shape of the area's collision under the mask its growth asks with ([`crate::world::placement::EXTENTS_MASK`],
    /// `CCCreature::UpdateControllerExtents` 0x006B11D0 through `OverlapCapsule` 0x0082EC20). None where the host has
    /// no collision.
    fn controller_extents_overlap(&self, _feet: Vec3, _radius: f32, _height: f32, _above: f32) -> Option<bool> {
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
    /// The snap's search: for a moving creature (`toward` a direction on the ground) NearestFree (0x0073E7F0, at
    /// 0x006B18A9), else GetSafeLocation (0x0073E370 with the reachable flag 0, at 0x006B18E0): the first safe point
    /// within `max_radius` of `at`, on the ground; the outer None where the host has no walk grid, the inner None where
    /// nothing is found.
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
    /// How many add-ins the game's add-in manager lists (AddIns.xml's, `AddInsManager` list of 0x2A4-byte entries,
    /// which `IsPRCAvailable` 0x0066D930 counts). 0 where the host has no install.
    fn addin_count(&self) -> usize {
        0
    }
    /// A value of the game's DragonAge.ini (`GetPrivateProfileStringW`: section and key compared without case), read as
    /// the call is made; none for a missing file, section or key (ReadIniEntry 0x00674E90 over 0x004E1BF0).
    fn ini_value(&self, _section: &str, _key: &str) -> Option<String> {
        None
    }
    /// Whether the game was started with the command line's `runcutscene` (EclipseGame +0x251, set by
    /// `ProcessCommandLineOption` 0x00404ED5; ReadIniEntry 0x00674E90 reads it). Paragon has no such launch option, so
    /// its host answers false.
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
    /// (0x0065B0D0) reads it. Callers that only want a spot use [`Data::safe_location`], which a host with a search
    /// gives the [`crate::world::placement::SafeSearch::Found`] of; the default is that call's answer, a host with no
    /// walk grid answering None.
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
    /// A float cell by its column's hashed name (`CRules::GetFloat` and `GetGlobalFloat` 0x00A2CD70, the hash the exe
    /// is given).
    fn m2da_float_hashed(&self, _table: i32, _column_hash: i32, _row: i32) -> Option<f32> {
        None
    }
    /// A string cell by its column's hashed name (the GDA table's string getter, slot +0x20, given the hash; as
    /// `GuiFSCommand::GetItemRequirements` 0x00715440 reads a `Label`).
    fn m2da_string_hashed(&self, _table: i32, _column_hash: i32, _row: i32) -> Option<String> {
        None
    }
    /// Whether a table's cell is a number kept as a float in its row, for the scripts' reads, which take a cell's bytes
    /// at the type of the getter asked ([`crate::tables::by_script`]): none where the host cannot say how a cell is
    /// kept.
    fn m2da_cell_is_float(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<bool> {
        None
    }
    /// [`Data::m2da_cell_is_float`], the column by its hashed name.
    fn m2da_cell_is_float_hashed(&self, _table: i32, _column_hash: i32, _row: i32) -> Option<bool> {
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
    /// A template's fields by name (`<resref>` with its extension: a `.utc`, `.utp`, `.uti`, `.utt` or `.utm`), handed
    /// to `read` as the source its class's template read walks (`CCObject::ReadFields` 0x0069AAD0 and the class's own
    /// over it, `CCPlaceable::ReadFields` 0x00750370, `CCItem::ReadFields` 0x007572D0); false, nothing read, where
    /// there is no such template.
    fn with_template_fields(
        &self,
        _resref: &str,
        _read: &mut dyn FnMut(&dyn crate::world::state::record::Source),
    ) -> bool {
        false
    }
    /// Where the use-point nodes of a placeable type's model (placeable_types' row `appearance`, its ModelName) are in
    /// the model's own frame, at rest, in the order the model lists them; empty where it has none or the host cannot
    /// say. They are the model file's `usrp` nodes (`UserPoint01`, `UserPoint02`):
    /// `GraphicsStructures::ReadUsePointBlueprint` (0x00590CF0) is what the model's reader runs for a struct labelled
    /// 0x70727375, its blueprint makes an `ObjectNodeUsePoint` (0x005B0720), and
    /// `GraphicsStructures::Object::GetUsePointCount` (0x0054BBC0) gathers the object's nodes of kind 0xF, in the order
    /// of its node list, into the list `GetUsePointNode` (0x00547FA0) indexes. `CCPlaceable::CollectNodePoints`
    /// (0x00751EA0) places them as the model is made
    /// ([`crate::vm::functions::Functions::on_model_ready`](crate::scripting::commands::Functions::on_model_ready)).
    fn use_points(&self, _appearance: i32) -> Vec<Vec3> {
        Vec::new()
    }
}

/// What an object takes of its template when it is made (`CreateObject`; an area's spawn reads
/// the same fields of a placed one): its tag, its EventScript, its VarTable, its state (Rank,
/// Combatant, race, ... as creature.rs keys them; GroupId, TeamId, Plot, Immortal and the name are
/// `CCObject::ReadFields`'s, read over [`Data::with_template_fields`]), its abilities (TalentList,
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

/// The engine log's Script channel, the one `LogTrace` (0x006688A0) writes every entry on (`PUSH 0x14` at 0x006689B5,
/// the channel `ECLog::LogNoFlush` 0x004BFA20 reads at 0x004BFA21 of the log `EngineServices::GetLog` 0x004BFFD0
/// answers), whatever channel the script names.
pub const SCRIPT_LOG_CHANNEL: i32 = 0x14;

impl World {
    /// A creature's gore level as the scripts and a save are given it: a creature's gore (its appearance's +0x180), 0.0
    /// when the client's gore option (`interface.show_gore`) is off, and 0.0 for anything but a creature.
    pub fn gore_level(&self, object: u32) -> f32 {
        let shown = self.interface().show_gore;
        self.get(object)
            .filter(|o| o.kind == ObjectType::Creature)
            .and(self.model_state(object))
            .map_or(0.0, |m| if shown { m.gore } else { 0.0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::GameMode;
    use crate::scripting::commands::names::GET_APPEARANCE_TYPE;
    use crate::scripting::commands::names::GET_CREATURE_PROPERTY;
    use crate::scripting::commands::names::GET_CREATURE_PROPERTY_TYPE;
    use crate::scripting::commands::names::GET_GAME_DIFFICULTY;
    use crate::scripting::commands::names::GET_GAME_MODE;
    use crate::scripting::commands::names::GET_HERO;
    use crate::scripting::commands::names::GET_LOW_RES_TIMER;
    use crate::scripting::commands::names::GET_M2DA_COLUMNS;
    use crate::scripting::commands::names::GET_M2DA_FLOAT;
    use crate::scripting::commands::names::GET_M2DA_INT;
    use crate::scripting::commands::names::GET_M2DA_RESOURCE;
    use crate::scripting::commands::names::GET_M2DA_STRING;
    use crate::scripting::commands::names::GET_NAME;
    use crate::scripting::commands::names::GET_PARTY;
    use crate::scripting::commands::names::GET_PARTY_LEADER;
    use crate::scripting::commands::names::GET_PARTY_LIST;
    use crate::scripting::commands::names::GET_PARTY_POOL_LIST;
    use crate::scripting::commands::names::GET_PLOT_ENTRY_NAME;
    use crate::scripting::commands::names::GET_PLOT_FLAG_NAME;
    use crate::scripting::commands::names::GET_PLOT_RES_REF;
    use crate::scripting::commands::names::GET_TLK_TABLE_STRING;
    use crate::scripting::commands::names::IS_STRING_EMPTY;
    use crate::scripting::commands::names::LOG_TRACE;
    use crate::scripting::commands::names::SET_CREATURE_GORE_LEVEL;
    use crate::scripting::commands::names::SET_CREATURE_PROPERTY;
    use crate::scripting::commands::names::SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY;
    use crate::scripting::commands::names::TO_STRING;
    use crate::scripting::machine::Host;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::scripting::value::{OBJECT_INVALID, OBJECTS};
    use crate::test_support::{call, creature, set_health, world};
    use crate::world::World;
    use crate::world::properties::set::PARTY_FIRST;
    use crate::world::properties::{BASE, CURRENT, MODIFIER, TOTAL};
    use std::sync::Arc;

    /// `command` run with `args` arguments by a script that pushes `cells` (the first at the bottom, the last the first
    /// popped), over `world` with `tables` the host's: whether the run ended without an error, the stack it leaves (a
    /// failed run's goes back to where it began) and the lines it logged.
    fn script_run_logged(
        world: &mut World,
        tables: Option<&dyn Data>,
        command: u16,
        cells: &[Value],
        args: u8,
    ) -> (bool, Vec<Value>, Vec<String>) {
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.extend([Op::Action { command, args }, Op::Retn]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = tables;
        let run = machine.run(&script, &mut f).is_ok();
        (run, machine.stack().to_vec(), f.game.printed().to_vec())
    }

    /// [`script_run_logged`] without the log.
    fn script_run(
        world: &mut World,
        tables: Option<&dyn Data>,
        command: u16,
        cells: &[Value],
        args: u8,
    ) -> (bool, Vec<Value>) {
        let (run, stack, _) = script_run_logged(world, tables, command, cells, args);
        (run, stack)
    }

    /// `command` called straight on a stack holding `stack` (no script around it), with `tables` the host's: its answer
    /// and the stack it leaves.
    fn raw_call(
        world: &mut World,
        tables: Option<&dyn Data>,
        command: u16,
        stack: &[Value],
        args: u8,
    ) -> (Result<(), String>, Vec<Value>) {
        let mut machine = Machine::default();
        for v in stack {
            machine.push(v.clone());
        }
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = tables;
        let answer = f.call(&mut machine, command, args);
        (answer, machine.stack().to_vec())
    }

    fn text(s: &str) -> Value {
        Value::String(Arc::from(s))
    }

    fn resource(t: &str) -> Value {
        Value::Resource(Arc::from(t))
    }

    /// A world with the hero and three followers set ACTIVE, UNAVAILABLE and SUSPENDED, in that order, and a creature
    /// with no follower state.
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

    /// `ScriptCommand::GETPARTYPOOLLIST` (0x00672AC0): nothing is popped, and one object array is pushed (0x00672B3F);
    /// a value beneath is left under it.
    #[test]
    fn get_party_pool_list_0x00672ac0_pops_nothing_and_pushes_one_object_array() {
        let (mut w, [hero, ..]) = world_with_pool();
        let stack = party_pool_list(&mut w, &[Value::Int(7)]);
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], Value::Int(7));
        assert!(
            matches!(&stack[1], Value::Array(OBJECTS, list) if list.to_vec().first() == Some(&Value::Object(hero)))
        );
    }

    /// 0x00672AC0: with a party, the party's pool vector (+0x244, copied at 0x00672B1C), the hero first, each follower
    /// in the pool whatever its pooled state; a creature with no follower state is not in it.
    #[test]
    fn get_party_pool_list_0x00672ac0_answers_the_pool_with_every_pooled_state() {
        let (mut w, pool) = world_with_pool();
        let objects = pool.iter().map(|&o| Value::Object(o)).collect();
        assert_eq!(party_pool_list(&mut w, &[]), [Value::array(OBJECTS, objects)]);
    }

    /// 0x00672AC0: with no party (the `JZ`s at 0x00672B03 and 0x00672B0A), the empty vector made at 0x00672AE9 is
    /// pushed, pooled followers or not.
    #[test]
    fn get_party_pool_list_0x00672ac0_answers_an_empty_array_with_no_party() {
        let (mut w, _) = world_with_pool();
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&w), None);
        assert_eq!(party_pool_list(&mut w, &[]), [Value::array(OBJECTS, Vec::new())]);
    }

    fn party_list(w: &mut World, cells: &[Value]) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call_counted(w, hero, GET_PARTY_LIST, cells, 1)
    }

    /// `ScriptCommand::GETPARTYLIST` (0x00672BA0): one object popped (0x00672BCF) and one object array pushed
    /// (0x00672C5E); a value beneath the argument is left under the answer. With a party, the array is its member
    /// vector (+0x234, copied at 0x00672C24): the active members, the hero first; the pooled followers UNAVAILABLE and
    /// SUSPENDED are not in it.
    #[test]
    fn get_party_list_0x00672ba0_pops_one_object_and_pushes_the_active_members() {
        let (mut w, [hero, a, ..]) = world_with_pool();
        let stack = party_list(&mut w, &[Value::Object(hero), Value::Int(7)]);
        let members = vec![Value::Object(hero), Value::Object(a)];
        assert_eq!(stack, [Value::Int(7), Value::array(OBJECTS, members)]);
    }

    /// 0x00672BA0: the popped object is never read; the hero, a follower out of the party and no object answer the
    /// same.
    #[test]
    fn get_party_list_0x00672ba0_ignores_the_object_it_pops() {
        let (mut w, [hero, a, b, _]) = world_with_pool();
        let members = vec![Value::Object(hero), Value::Object(a)];
        for o in [hero, b, OBJECT_INVALID] {
            assert_eq!(
                party_list(&mut w, &[Value::Object(o)]),
                [Value::array(OBJECTS, members.clone())],
                "{o}"
            );
        }
    }

    /// 0x00672BA0: with no party (the `JZ`s at 0x00672C11 and 0x00672C18), the empty vector made at 0x00672BF6 is
    /// pushed.
    #[test]
    fn get_party_list_0x00672ba0_answers_an_empty_array_with_no_party() {
        let (mut w, [hero, ..]) = world_with_pool();
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&w), None);
        assert_eq!(
            party_list(&mut w, &[Value::Object(hero)]),
            [Value::array(OBJECTS, Vec::new())]
        );
    }

    /// A world whose property rows are 1 an attribute, 2 a simple one, 7 a depletable, 9 a derived one and 2000 a
    /// party-wide simple one, with a creature and a placeable in it.
    fn world_with_property_rows() -> (World, u32, u32) {
        use crate::world::properties::definitions::{Row, Rows};
        use crate::world::properties::property::Kind;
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
        w.set_property_rows(rows);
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

    /// `ScriptCommand::GETCREATUREPROPERTYTYPE` (0x0066D120): the object is popped first (0x0066D12D), then the
    /// property (0x0066D14C), and one integer is pushed (0x0066D19E). A creature's property answers its class from
    /// `ForScript_GetCreaturePropertyType` (0x0066C770, called at 0x0066D18F): attribute 1, simple 2, depletable 3,
    /// derived 4.
    #[test]
    fn get_creature_property_type_0x0066d120_answers_the_class_of_a_creatures_property() {
        use crate::world::properties::property::Kind;
        let (mut w, c, _) = world_with_property_rows();
        for (property, kind) in [
            (1, Kind::Attribute),
            (2, Kind::Simple),
            (crate::game::combat::HEALTH, Kind::Depletable),
            (9, Kind::Derived),
        ] {
            assert_eq!(
                get_property_type(&mut w, c, property),
                [Value::Int(kind.script_number())],
                "{property}"
            );
        }
    }

    /// 0x0066D120: anything `GetCreatureById` (0x005D58C0) finds no creature for pushes 0 (`XOR EDI,EDI` at 0x0066D165,
    /// the `JZ` at 0x0066D169), a property the rows hold too.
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

    /// 0x0066D120 over 0x0066C808: a party id (2000 and up) answers the party-wide property's class whichever creature
    /// asks.
    #[test]
    fn get_creature_property_type_0x0066d120_answers_a_party_propertys_class_for_any_creature() {
        use crate::world::properties::property::Kind;
        let (mut w, c, _) = world_with_property_rows();
        let hero = w.hero();
        for o in [c, hero] {
            assert_eq!(
                get_property_type(&mut w, o, PARTY_FIRST),
                [Value::Int(Kind::Simple.script_number())]
            );
        }
    }

    /// A creature with property 1 (an attribute) at base 10 and modifier 3, and its health's current at 25.
    fn creature_with_properties() -> (World, u32, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let o = w.properties_mut(c).unwrap();
        o.store(1, BASE, 10.0);
        o.store(1, MODIFIER, 3.0);
        set_health(&mut w, c, 25.0);
        (w, area, c)
    }

    /// GetCreatureProperty(o, property, kind) as a script calls it over the int 7: the kind pushed first, the object
    /// last. The stack it leaves.
    fn get_property(
        w: &mut World,
        o: u32,
        property: i32,
        kind: impl crate::test_support::ValueKindNumber,
    ) -> Vec<Value> {
        let cells = [
            Value::Int(7),
            Value::Int(kind.number()),
            Value::Int(property),
            Value::Object(o),
        ];
        let (run, stack) = script_run(w, None, GET_CREATURE_PROPERTY, &cells, 3);
        assert!(run);
        stack
    }

    /// GetCreatureProperty 0x0066D0E0 over `ScriptBackend::GetCreatureProperty` (0x0066CF60): the object is popped
    /// first (0x0066CF6E), then the property (0x0066CF8C), then the value kind (0x0066CFA8), and one float is pushed
    /// (0x0066D105) over the cell beneath; the kind picks the getter by the jump table at 0x0066CFEF.
    #[test]
    fn get_creature_property_0x0066cf60_answers_by_the_kind() {
        use crate::game::combat::HEALTH;
        let (mut w, _, c) = creature_with_properties();
        let rows = [
            // Kind 1 answers `CreatureProperties::GetTotal` (0x006435C0, the case at 0x0066CFF6): base and modifier.
            (1, TOTAL, 13.0),
            // Kind 2 answers `CreatureProperties::GetBase` (0x006436B0, the case at 0x0066D01C): property 1's base, not
            // property 2's total.
            (1, BASE, 10.0),
            // Kind 3 answers `CreatureProperties::GetCurrent` (0x006437A0, the case at 0x0066D042).
            (HEALTH, CURRENT, 25.0),
            // Kind 4 answers `CreatureProperties::GetModifier` (0x00643890, the case at 0x0066D068).
            (1, MODIFIER, 3.0),
        ];
        for (property, kind, value) in rows {
            assert_eq!(
                get_property(&mut w, c, property, kind),
                [Value::Int(7), Value::Float(value)],
                "{kind:?}"
            );
        }
    }

    /// The helper's jump table (0x0066CFEF) over a depletable with a modifier: 1 the total (0x006435C0) is the base and
    /// the modifier, 2 the base (0x006436B0), 3 the current (0x006437A0), 4 the modifier (0x00643890).
    #[test]
    fn get_creature_property_0x0066d0e0_answers_total_base_current_modifier_by_type() {
        use crate::game::combat::HEALTH;
        let (mut w, c, _) = set_creature_property_world();
        let props = w.properties_mut(c).unwrap();
        props.store(HEALTH, MODIFIER, 6.0);
        props.store(HEALTH, CURRENT, 20.0);
        let rows = [(TOTAL, 56.0), (BASE, 50.0), (CURRENT, 20.0), (MODIFIER, 6.0)];
        for (kind, value) in rows {
            assert_eq!(
                get_property(&mut w, c, HEALTH, kind),
                [Value::Int(7), Value::Float(value)],
                "{kind:?}"
            );
        }
    }

    /// 0x0066CF60: the getters' party split (an id of 2000 and up, GetTotal's `CMP EDI,0x7d0` at 0x00643606) reads the
    /// one party-wide set, whichever creature is asked.
    #[test]
    fn get_creature_property_0x0066cf60_reads_a_party_id_from_the_party_set() {
        let (mut w, _, c) = creature_with_properties();
        w.store_property(c, PARTY_FIRST, BASE, 5.0);
        assert_eq!(
            get_property(&mut w, c, PARTY_FIRST, TOTAL),
            [Value::Int(7), Value::Float(5.0)]
        );
    }

    /// The value is pushed as the property's float (FLD/FSTP at 0x0066D0F8-0x0066D102, no `_ftol2_sse`): 12.75 stays
    /// 12.75, -2.5 stays -2.5.
    #[test]
    fn get_creature_property_0x0066d0e0_pushes_the_float_untruncated() {
        let (mut w, _, c) = creature_with_properties();
        let props = w.properties_mut(c).unwrap();
        props.store(1, BASE, 12.75);
        props.store(1, MODIFIER, -2.5);
        assert_eq!(get_property(&mut w, c, 1, BASE)[1], Value::Float(12.75));
        assert_eq!(get_property(&mut w, c, 1, MODIFIER)[1], Value::Float(-2.5));
    }

    /// 0x0066CF60: anything `GetCreatureById` (0x005D58C0) finds no creature for, a placeable holding properties of its
    /// own, an item or no object, skips every write (the `JZ` at 0x0066CFC3), and the answer stays -1.0 (0x00AE2E00,
    /// stored at 0x0066D0EB).
    #[test]
    fn get_creature_property_0x0066cf60_answers_minus_one_for_anything_not_a_creature() {
        let (mut w, area, _) = creature_with_properties();
        let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 0.0, 0.0));
        w.properties_mut(placeable).unwrap().store(1, BASE, 10.0);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        for o in [placeable, item, OBJECT_INVALID] {
            for kind in [TOTAL, BASE, CURRENT] {
                assert_eq!(
                    get_property(&mut w, o, 1, kind),
                    [Value::Int(7), Value::Float(-1.0)],
                    "{o} {kind:?}"
                );
            }
        }
    }

    /// 0x0066CF60: a kind outside 1 to 4 falls past the jump table's bound (`ADD EAX,-1; CMP EAX,3; JA` at 0x0066CFE3
    /// to 0x0066CFE9), and the answer stays -1.0.
    #[test]
    fn get_creature_property_0x0066cf60_answers_minus_one_for_a_kind_outside_1_to_4() {
        let (mut w, _, c) = creature_with_properties();
        for kind in [0, 5, -1, 100] {
            assert_eq!(
                get_property(&mut w, c, 1, kind),
                [Value::Int(7), Value::Float(-1.0)],
                "kind {kind}"
            );
        }
    }

    /// A host whose placeable type 7's model lists two use-point nodes, `UserPoint01` then `UserPoint02`; no other type
    /// has any.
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

    /// `GraphicsStructures::Object::GetUsePointNode` (0x00547FA0): an index below the count gives the node at that
    /// index, in the order the model lists them (begin + index * 4).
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
        assert!(HUMAN_SPACES.use_points(7).is_empty());
    }

    /// ToString(v) as the hero's script calls it: the stack it leaves.
    fn to_string(w: &mut World, v: Value) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, TO_STRING, &[v])
    }

    /// ToString (TO_STRING) of a float, as a script gets it: the text `ForScript_FloatToString` 0x004C2B80 makes.
    fn float_to_string(f: f32) -> String {
        match to_string(&mut World::default(), Value::Float(f)).as_slice() {
            [Value::String(s)] => s.to_string(),
            stack => panic!("ToString left {stack:?}"),
        }
    }

    /// 0x004C2B80 (called by TOSTRING at 0x00668FFF) formats the float, widened to a double, with "%f" (0x00AF02D4): no
    /// padding, a '-' only when negative, the integer part, '.', and exactly six decimals rounded from the value.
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
    fn two_strings() -> crate::test_support::Strings {
        crate::test_support::Strings::default()
            .string(42, "Ostagar")
            .string(43, "Lothering")
    }

    /// A script that pushes 7, then `cells` (the last pushed is the first popped), then calls GetTlkTableString with
    /// [`two_strings`] as the talk table: whether the run ended without an error, and the stack it leaves.
    fn tlk_table_string(cells: [Value; 2]) -> (bool, Vec<Value>) {
        let [below, top] = cells;
        let cells = [Value::Int(7), below, top];
        script_run(
            &mut World::default(),
            Some(&two_strings()),
            GET_TLK_TABLE_STRING,
            &cells,
            2,
        )
    }

    /// GetTlkTableString(id, gender) as a script calls it: the gender pushed first, the id last.
    fn get_tlk_table_string(id: i32, gender: i32) -> (bool, Vec<Value>) {
        tlk_table_string([Value::Int(gender), Value::Int(id)])
    }

    /// 0x00654BA8 pops the id first (it is handed to `CTlkTable::GetString`, 0x00654C13), 0x00654BE4 the gender second;
    /// both are taken off and one string is pushed, the cell beneath left where it was. 0x00654C23 then 0x00654C41: the
    /// talk table's string of the id is pushed as a string.
    #[test]
    fn get_tlk_table_string_0x00654b50_pops_the_id_then_the_gender_and_pushes_its_string() {
        assert_eq!(
            get_tlk_table_string(43, 0),
            (true, vec![Value::Int(7), text("Lothering")])
        );
        assert_eq!(get_tlk_table_string(42, 1).1[1], text("Ostagar"));
        assert_eq!(get_tlk_table_string(43, 1).1[1], text("Lothering"));
        // The id is the cell on top: swapped, 0 is the id (no string) and 43 the gender.
        let swapped = tlk_table_string([Value::Int(43), Value::Int(0)]);
        assert_eq!(swapped, (true, vec![Value::Int(7), text("")]));
    }

    /// 0x00654C1A: `CTlkTable::GetString` is handed the id alone (its third argument the constant 0), so gender 0, 1,
    /// or one the exe turns into 0 (0x00654C07) all answer the same string.
    #[test]
    fn get_tlk_table_string_0x00654b50_answers_the_same_string_for_any_gender() {
        for gender in [0, 1, 2, -1, i32::MAX] {
            let (run, stack) = get_tlk_table_string(42, gender);
            assert!(run, "gender {gender}");
            assert_eq!(stack[1], text("Ostagar"), "gender {gender}");
        }
    }

    /// 0x00654B84: the string pushed starts empty, and a lookup that finds nothing (GetString's 0) leaves it so: an id
    /// no table has, -1 among them, pushes "" and the command still succeeds (0x00654C85).
    #[test]
    fn get_tlk_table_string_0x00654b50_pushes_the_empty_string_for_an_id_no_table_has() {
        for id in [0, 44, -1] {
            assert_eq!(
                get_tlk_table_string(id, 0),
                (true, vec![Value::Int(7), text("")]),
                "id {id}"
            );
        }
        // No talk table at all: the same empty string.
        let cells = [Value::Int(0), Value::Int(42)];
        let no_table = script_run(&mut World::default(), None, GET_TLK_TABLE_STRING, &cells, 2);
        assert_eq!(no_table, (true, vec![text("")]));
    }

    /// 0x00654BAF and 0x00654BEB: a pop that fails (a cell that is no int, or no cell) fails the command (0xFFFFFD81)
    /// with nothing pushed; the run fails and its stack goes back to where it began.
    #[test]
    fn get_tlk_table_string_0x00654b50_fails_without_a_push_where_a_pop_fails() {
        // The id is no int: the first pop fails; the gender is no int: the second pop fails after the id's.
        for cells in [[Value::Int(0), text("42")], [Value::Float(0.0), Value::Int(42)]] {
            let (run, stack) = tlk_table_string(cells);
            assert!(!run);
            assert!(!stack.contains(&text("Ostagar")), "{stack:?}");
        }
    }

    /// A script that pushes the int 7, then `cell`, then calls GetAppearanceType, run on `world`: whether the run ended
    /// without an error, and the stack it leaves.
    fn appearance_type_of(world: &mut World, cell: Value) -> (bool, Vec<Value>) {
        script_run(world, None, GET_APPEARANCE_TYPE, &[Value::Int(7), cell], 1)
    }

    /// GetAppearanceType's answer for a new object of `kind` whose appearance row is `appearance`.
    fn appearance_type(kind: ObjectType, appearance: i32) -> Value {
        let mut world = World::default();
        let area = world.module();
        let o = world.add(kind, "o", "o", area, Vec3::ZERO);
        world.model_state_mut(o).unwrap().appearance = appearance;
        let (run, stack) = appearance_type_of(&mut world, Value::Object(o));
        assert!(run, "{kind:?}");
        let [Value::Int(7), answer] = stack.as_slice() else {
            panic!("{kind:?}: {stack:?}");
        };
        answer.clone()
    }

    /// GetAppearanceType 0x0065D6D0 pops one object (0x0065D6E0) and pushes one int (0x0065D74B): the cell beneath
    /// stays. 0x0065D740: a creature's appearance row, read as 16 bits zero-extended (MOVZX of +0x58).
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
    /// answers -1 whatever row it holds. 0x0065D707: an id that is no object (OBJECT_INVALID, or one never made) pushes
    /// the starting -1, and succeeds.
    #[test]
    fn get_appearance_type_0x0065d6d0_answers_minus_one_for_any_other_kind_or_no_object() {
        for kind in [
            ObjectType::Item,
            ObjectType::Waypoint,
            ObjectType::Trigger,
            ObjectType::Sound,
        ] {
            assert_eq!(appearance_type(kind, 12), Value::Int(-1), "{kind:?}");
        }
        let mut world = World::default();
        for id in [world.module(), OBJECT_INVALID, 0x7FFF_FFF0] {
            let answer = appearance_type_of(&mut world, Value::Object(id));
            assert_eq!(answer, (true, vec![Value::Int(7), Value::Int(-1)]), "{id:#x}");
        }
    }

    /// 0x0065D6E7: a top cell that is no object fails StackPopObject and the command (0xFFFFFD81), with no int pushed.
    #[test]
    fn get_appearance_type_0x0065d6d0_fails_without_a_push_where_the_cell_is_no_object() {
        let mut world = World::default();
        for cell in [Value::Int(3), text("c")] {
            let (run, stack) = appearance_type_of(&mut world, cell.clone());
            assert!(!run, "{cell:?}");
            assert!(!stack.contains(&Value::Int(-1)), "{cell:?}: {stack:?}");
        }
    }

    /// A world holding a creature and a placeable, each with a gore of 0.25, and a script that pushes the int 7, then
    /// the cells `args(creature, placeable)` gives (the last pushed is the first popped), then calls
    /// SetCreatureGoreLevel: whether the run ended without an error, the stack it leaves, and the creature's and the
    /// placeable's gore after.
    fn set_creature_gore_level(args: impl Fn(u32, u32) -> [Value; 2]) -> (bool, Vec<Value>, f32, f32) {
        let mut world = World::default();
        let area = world.module();
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        world.model_state_mut(c).unwrap().gore = 0.25;
        world.model_state_mut(p).unwrap().gore = 0.25;
        let [below, top] = args(c, p);
        let (run, stack) = script_run(
            &mut world,
            None,
            SET_CREATURE_GORE_LEVEL,
            &[Value::Int(7), below, top],
            2,
        );
        let gore = |o| world.model_state(o).unwrap().gore;
        (run, stack, gore(c), gore(p))
    }

    /// The creature's gore after SetCreatureGoreLevel(creature, gore), as a script calls it: the gore pushed first.
    fn creature_gore_after(gore: f32) -> f32 {
        let (run, _, c, _) = set_creature_gore_level(|c, _| [Value::Float(gore), Value::Object(c)]);
        assert!(run, "gore {gore}");
        c
    }

    /// SetCreatureGoreLevel 0x0065D650 pops the object (0x0065D65D), then the float (0x0065D67C), and pushes nothing:
    /// the cell beneath is all that is left.
    #[test]
    fn set_creature_gore_level_0x0065d650_pops_the_object_then_the_float_and_pushes_nothing() {
        let (run, stack, c, _) = set_creature_gore_level(|c, _| [Value::Float(0.5), Value::Object(c)]);
        assert!(run);
        assert_eq!(stack, [Value::Int(7)]);
        assert_eq!(c, 0.5);
        // The object is the top cell: with the float on top the object pop fails.
        let (run, _, c, _) = set_creature_gore_level(|c, _| [Value::Object(c), Value::Float(0.5)]);
        assert!(!run);
        assert_eq!(c, 0.25);
    }

    /// 0x0065D6AD, `CAppearance::SetGore` 0x00747C40: the level is kept within 0 and 1; a value between is kept as
    /// given. 0x00747C4D: SetGore's compare with 1.0 is unordered for a NaN, and the jump it takes stores the 1.0
    /// (0x00747C57).
    #[test]
    fn set_creature_gore_level_0x0065d650_keeps_a_creatures_gore_within_zero_and_one() {
        for (given, kept) in [
            (0.0, 0.0),
            (0.5, 0.5),
            (0.75, 0.75),
            (1.0, 1.0),
            (2.5, 1.0),
            (f32::INFINITY, 1.0),
            (-0.5, 0.0),
            (f32::NEG_INFINITY, 0.0),
            (f32::NAN, 1.0),
        ] {
            assert_eq!(creature_gore_after(given), kept, "{given}");
        }
    }

    /// 0x0065D699: `GetCreatureById` (0x005D58C0) answers none for anything but a creature, so a placeable, or an id
    /// that is no object, changes nothing, and the command still succeeds (0x0065D6C0).
    #[test]
    fn set_creature_gore_level_0x0065d650_leaves_anything_but_a_creature_untouched() {
        for target in [None, Some(OBJECT_INVALID)] {
            let (run, stack, c, p) =
                set_creature_gore_level(|_, p| [Value::Float(1.0), Value::Object(target.unwrap_or(p))]);
            assert!(run);
            assert_eq!(stack, [Value::Int(7)]);
            assert_eq!((c, p), (0.25, 0.25));
        }
    }

    /// 0x0065D664 and 0x0065D683: a pop that fails (the object no object, or the gore no float) fails the command
    /// (0xFFFFFD81) and no gore is set.
    #[test]
    fn set_creature_gore_level_0x0065d650_sets_nothing_where_a_pop_fails() {
        let (run, _, c, _) = set_creature_gore_level(|_, _| [Value::Float(1.0), Value::Int(1)]);
        assert!(!run);
        assert_eq!(c, 0.25);
        let (run, _, c, _) = set_creature_gore_level(|c, _| [Value::Int(1), Value::Object(c)]);
        assert!(!run);
        assert_eq!(c, 0.25);
    }

    /// Fixture: an attribute property, neither health nor mana or stamina.
    const ATTRIBUTE: i32 = 1;

    /// A world whose property rows hold `ATTRIBUTE` as an attribute and health as a depletable, each 0 to 999; a
    /// creature in it at health 50 of 50 and a placeable holding the same health; and the creature's attribute at base
    /// 10.
    fn set_creature_property_world() -> (World, u32, u32) {
        use crate::world::properties::definitions::{Row, Rows};
        use crate::world::properties::property::Kind;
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
        let mut world = World::default();
        world.set_property_rows(rows);
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.hero();
        world.put_in_area(hero, area);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.standing_mut(c).unwrap().allegiance.group = 0;
        let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            let props = world.properties_mut(o).unwrap();
            props.store(crate::game::combat::HEALTH, BASE, 50.0);
            props.store(crate::game::combat::HEALTH, CURRENT, 50.0);
        }
        world.properties_mut(c).unwrap().store(ATTRIBUTE, BASE, 10.0);
        (world, c, p)
    }

    /// A script that pushes the int 7, then `cells` (the last pushed is the first popped), then calls
    /// SetCreatureProperty: whether the run ended without an error, and the stack it leaves.
    fn run_set_creature_property(world: &mut World, cells: [Value; 4]) -> (bool, Vec<Value>) {
        let mut all = vec![Value::Int(7)];
        all.extend(cells);
        script_run(world, None, SET_CREATURE_PROPERTY, &all, 4)
    }

    /// SetCreatureProperty(o, property, value, kind) as a script calls it: the kind pushed first, the object last.
    fn set_creature_property(
        world: &mut World,
        o: u32,
        property: i32,
        value: f32,
        kind: impl crate::test_support::ValueKindNumber,
    ) {
        let cells = [
            Value::Int(kind.number()),
            Value::Float(value),
            Value::Int(property),
            Value::Object(o),
        ];
        assert_eq!(run_set_creature_property(world, cells), (true, vec![Value::Int(7)]));
    }

    fn property_of(
        world: &mut World,
        o: u32,
        property: i32,
        kind: crate::world::properties::PropertyValue,
    ) -> Option<f32> {
        crate::world::creature::life::property(world, &crate::game::NoTables, o, property, kind)
    }

    fn death_effects(world: &World, o: u32) -> usize {
        world
            .effects(o)
            .unwrap()
            .iter()
            .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH && !e.invalid)
            .count()
    }

    /// 0x0066992B's jump table, cases 1 and 2 (0x00669932): TOTAL and BASE each set the base by `SetBase` 0x0071B230.
    #[test]
    fn set_creature_property_0x00669890_sets_the_base_for_total_and_base() {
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
        let (mut w, c, _) = set_creature_property_world();
        set_creature_property(&mut w, c, HEALTH, 20.0, CURRENT);
        assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(20.0));
        set_creature_property(&mut w, c, HEALTH, 80.0, CURRENT);
        assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(50.0));
    }

    /// Case 4 (0x0066997E, `SetModifier` 0x0071B280): the modifier is set, the base kept.
    #[test]
    fn set_creature_property_0x00669890_sets_the_modifier() {
        let (mut w, c, _) = set_creature_property_world();
        set_creature_property(&mut w, c, ATTRIBUTE, 5.0, MODIFIER);
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, MODIFIER), Some(5.0));
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(10.0));
    }

    /// The setters' flag 1 (`PUSH 0x1` at 0x00669960) reaches `NotifyPropertyChanged`: a creature's health set to 0
    /// from above it kills, with a death effect. The setter reads the old current before it writes and notifies with
    /// it: a dead creature's health set above 0 is a revive, its death effect gone.
    #[test]
    fn set_creature_property_0x00669890_notifies_a_death_and_a_revive() {
        use crate::game::combat::HEALTH;
        let (mut w, c, _) = set_creature_property_world();
        set_creature_property(&mut w, c, HEALTH, 0.0, CURRENT);
        assert!(w.creature_dead(c));
        assert_eq!(death_effects(&w, c), 1);
        set_creature_property(&mut w, c, HEALTH, 20.0, CURRENT);
        assert!(!w.creature_dead(c));
        assert_eq!(death_effects(&w, c), 0);
    }

    /// `ADD EAX,-1; CMP EAX,3; JA 0x0066999B` (0x00669923): a kind outside 1 to 4 reaches no setter, so nothing is
    /// written and nothing notified: a dead creature's death effect stays, its health 0.
    #[test]
    fn set_creature_property_0x00669890_writes_and_notifies_nothing_for_another_kind() {
        use crate::game::combat::HEALTH;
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

    /// `GetCreatureById` 0x005D58C0 answers none for anything but a creature (the JZ at 0x00669907): a placeable's
    /// health is left as it is with no death effect, and an id that is no object changes nothing; the command still
    /// succeeds.
    #[test]
    fn set_creature_property_0x00669890_leaves_anything_but_a_creature_untouched() {
        use crate::game::combat::HEALTH;
        let (mut w, c, p) = set_creature_property_world();
        set_creature_property(&mut w, p, HEALTH, 0.0, CURRENT);
        set_creature_property(&mut w, p, HEALTH, 70.0, BASE);
        let props = w.properties(p).unwrap();
        assert_eq!(props.value(HEALTH, CURRENT), 50.0);
        assert_eq!(props.value(HEALTH, BASE), 50.0);
        assert_eq!(death_effects(&w, p), 0);
        set_creature_property(&mut w, OBJECT_INVALID, HEALTH, 0.0, CURRENT);
        assert_eq!(property_of(&mut w, c, HEALTH, CURRENT), Some(50.0));
    }

    /// The pops run object (0x0066989E), int property (0x006698BD), float value (0x006698D0), int kind (0x006698EC),
    /// and nothing is pushed; a pop that fails ends the command with its error (0x006698A7) and nothing written.
    #[test]
    fn set_creature_property_0x00669890_pops_object_property_value_kind_and_pushes_nothing() {
        let (mut w, c, _) = set_creature_property_world();
        set_creature_property(&mut w, c, ATTRIBUTE, 12.0, BASE);
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(12.0));
        let kind = Value::Int(BASE.number());
        for cells in [
            // The value and the property swapped: the int pop meets a float.
            [
                kind.clone(),
                Value::Int(ATTRIBUTE),
                Value::Float(20.0),
                Value::Object(c),
            ],
            // The kind no int.
            [
                Value::Float(2.0),
                Value::Float(20.0),
                Value::Int(ATTRIBUTE),
                Value::Object(c),
            ],
        ] {
            assert!(!run_set_creature_property(&mut w, cells).0);
        }
        assert_eq!(property_of(&mut w, c, ATTRIBUTE, BASE), Some(12.0));
    }

    /// A script that pushes the int 7, then `cell`, then calls IsStringEmpty on it: whether the run ended without an
    /// error, and the stack it leaves.
    fn is_string_empty(cell: Value) -> (bool, Vec<Value>) {
        script_run(&mut World::default(), None, IS_STRING_EMPTY, &[Value::Int(7), cell], 1)
    }

    /// IsStringEmpty 0x00657D80 pops one string (0x00657DCA) and pushes one int (0x00657DFB): the cell beneath stays.
    /// 0x00657DF3-0x00657DF7: a string of length 0 pushes 1; only the length is tested, so any string with a character,
    /// whitespace alone too, pushes 0.
    #[test]
    fn is_string_empty_0x00657d80_pushes_whether_the_string_has_length_zero() {
        for (s, empty) in [("", 1), ("a", 0), (" ", 0), ("\t", 0), ("\n", 0), ("Redcliffe", 0)] {
            assert_eq!(
                is_string_empty(text(s)),
                (true, vec![Value::Int(7), Value::Int(empty)]),
                "{s:?}"
            );
        }
    }

    /// 0x00657DD1: StackPopString takes only a string's cell (tag 5, 0x00A2F4E7), so an int, an object or a resource on
    /// top fails the command (0xFFFFFD81) with no int pushed; the run fails.
    #[test]
    fn is_string_empty_0x00657d80_fails_without_a_push_where_the_cell_is_no_string() {
        for cell in [Value::Int(0), Value::Object(OBJECT_INVALID), resource("")] {
            let (run, stack) = is_string_empty(cell.clone());
            assert!(!run, "{cell:?}");
            assert!(!stack.contains(&Value::Int(1)), "{cell:?}: {stack:?}");
            assert!(
                !stack.iter().skip(1).any(|v| matches!(v, Value::Int(_))),
                "{cell:?}: {stack:?}"
            );
        }
    }

    /// GetGameDifficulty 0x00654CB0 pops nothing and pushes one int (StackPushInteger at 0x00654CC5): the cell beneath
    /// stays where it was. 0x00654CB9: the int is the client options' difficulty (ClientOptions +0x68) as it is held,
    /// no value clamped or mapped, and the command succeeds after the push (0x00654CD3).
    #[test]
    fn get_game_difficulty_0x00654cb0_pushes_the_options_difficulty_unchanged() {
        for difficulty in [0, 1, 2, 3, 7, -1] {
            let mut world = World::default();
            world.interface_mut().game_difficulty = difficulty;
            let answer = script_run(&mut world, None, GET_GAME_DIFFICULTY, &[Value::Int(7)], 0);
            assert_eq!(
                answer,
                (true, vec![Value::Int(7), Value::Int(difficulty)]),
                "difficulty {difficulty}"
            );
        }
    }

    /// GetLowResTimer over the int 7, run on a world whose real clock reads `us` microseconds and whose world clock
    /// reads an hour: whether the run ended without an error, and the stack it leaves.
    fn low_res_timer(us: i64) -> (bool, Vec<Value>) {
        let mut world = World::default().with_clock(|c| c.now = 3600.0);
        world.slice_mut().set_clock(move || us);
        script_run(&mut world, None, GET_LOW_RES_TIMER, &[Value::Int(7)], 0)
    }

    /// When a script calls GetLowResTimer, the script command shall immediately push the real clock's whole
    /// milliseconds as a 32-bit count read as an int, popping nothing, whatever the world's clock reads.
    /// [GETLOWRESTIMER 0x0064E960: `GetTickCount`, its DWORD pushed by StackPushInteger at 0x0064E96C]
    #[test]
    fn get_low_res_timer_0x0064e960_pushes_the_real_clock_in_milliseconds() {
        assert_eq!(low_res_timer(2_500_999), (true, vec![Value::Int(7), Value::Int(2500)]));
        // The count is 32 bits: past 2^32 ms it begins again.
        assert_eq!(low_res_timer((0x1_0000_0000 + 5) * 1000).1[1], Value::Int(5));
    }

    /// GetParty 0x00651610 pops its object (0x0065161B) and pushes OBJECT_INVALID (PUSH -0x1 at 0x00651633) whatever it
    /// was given: a creature, OBJECT_INVALID, an id that is no object. The cell beneath stays. 0x0065163A-0x00651643:
    /// once OBJECT_INVALID is pushed the command answers success.
    #[test]
    fn get_party_0x00651610_pushes_object_invalid_for_any_object() {
        let mut world = World::default();
        let creature = world.add(ObjectType::Creature, "dog", "dog", 0, Vec3::new(0.0, 0.0, 0.0));
        for o in [creature, OBJECT_INVALID, 12345] {
            let (answer, stack) = raw_call(&mut world, None, GET_PARTY, &[Value::Int(7), Value::Object(o)], 0);
            assert_eq!(answer, Ok(()), "given {o}");
            assert_eq!(stack, vec![Value::Int(7), Value::Object(OBJECT_INVALID)], "given {o}");
        }
    }

    /// 0x00651620-0x00651624: a pop that fails (an empty stack, a top that is no object) fails the command, and nothing
    /// is pushed.
    #[test]
    fn get_party_0x00651610_fails_and_pushes_nothing_where_the_pop_fails() {
        let mut world = World::default();
        let (answer, stack) = raw_call(&mut world, None, GET_PARTY, &[], 0);
        assert!(answer.is_err());
        assert!(stack.is_empty(), "{stack:?}");
        let (answer, stack) = raw_call(&mut world, None, GET_PARTY, &[Value::Int(7), Value::Int(3)], 0);
        assert!(answer.is_err());
        assert!(!stack.contains(&Value::Object(OBJECT_INVALID)), "{stack:?}");
    }

    /// GetM2DAColumns run straight on a stack holding `stack`, with table 98 of 7 columns and table 99 of none for
    /// tables where `tables`: the command's answer and the stack it leaves.
    fn get_m2da_columns(tables: bool, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let data = crate::test_support::TableRows::default().columns(98, 7).columns(99, 0);
        let tables = tables.then_some(&data as &dyn Data);
        raw_call(&mut World::default(), tables, GET_M2DA_COLUMNS, stack, 0)
    }

    /// GetM2DAColumns 0x00654AE0 pops the table id (0x00654AF7) and pushes the column count the table found by it
    /// answers (its slot +0x10, 0x00654B28), a count of 0 as given; the cell beneath stays. 0x00654B38-0x00654B41: once
    /// the count is pushed the command answers success.
    #[test]
    fn get_m2da_columns_0x00654ae0_pushes_the_tables_column_count() {
        let answer = get_m2da_columns(true, &[Value::Int(5), Value::Int(98)]);
        assert_eq!(answer, (Ok(()), vec![Value::Int(5), Value::Int(7)]));
        assert_eq!(get_m2da_columns(true, &[Value::Int(99)]).1, [Value::Int(0)]);
    }

    /// 0x00654B1F: no table by that id leaves the answer at 0 (0x00654AF5), which is pushed; no tables at all is the
    /// same.
    #[test]
    fn get_m2da_columns_0x00654ae0_pushes_0_where_no_table_has_the_id() {
        for (tables, id) in [(true, 97), (true, -1), (false, 98)] {
            let answer = get_m2da_columns(tables, &[Value::Int(id)]);
            assert_eq!(answer, (Ok(()), vec![Value::Int(0)]), "{tables} {id}");
        }
    }

    /// 0x00654AFC-0x00654B00: a pop that fails (an empty stack, a top that is no int) fails the command, nothing
    /// pushed.
    #[test]
    fn get_m2da_columns_0x00654ae0_fails_and_pushes_nothing_where_the_pop_fails() {
        let (answer, stack) = get_m2da_columns(true, &[]);
        assert!(answer.is_err());
        assert!(stack.is_empty(), "{stack:?}");
        let (answer, stack) = get_m2da_columns(true, &[Value::Int(5), Value::Float(98.0)]);
        assert!(answer.is_err());
        assert!(!stack.contains(&Value::Int(7)), "{stack:?}");
    }

    /// A host whose table 5 holds a cell at row 2, column `Label`, and whose table named "named" (number -1) holds
    /// another there; nothing else: ints 7 and 11, floats 1.5 and 2.25, strings "Ostagar" and "Lothering". Each lookup
    /// is written down as asked: (table, column, row, file).
    #[derive(Default)]
    struct OneCell {
        asked: std::cell::RefCell<Vec<(i32, String, i32, String)>>,
    }

    impl OneCell {
        fn ask<T>(&self, table: i32, column: &str, row: i32, file: &str, at_5: T, named: T) -> Option<T> {
            self.asked
                .borrow_mut()
                .push((table, column.to_owned(), row, file.to_owned()));
            match (table, column, row, file) {
                (5, "Label", 2, _) => Some(at_5),
                (-1, "Label", 2, "named") => Some(named),
                _ => None,
            }
        }

        fn columns_asked(&self) -> Vec<String> {
            self.asked.borrow().iter().map(|a| a.1.clone()).collect()
        }
    }

    impl Data for OneCell {
        fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
            self.ask(table, column, row, file, 7, 11)
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
            self.ask(table, column, row, file, 1.5, 2.25)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
            self.ask(table, column, row, file, "Ostagar".to_owned(), "Lothering".to_owned())
        }
    }

    /// One of the four M2DA getters, which share their pops and their lookup, with what it pushes for table 5's cell of
    /// [`OneCell`], for table "named"'s, and for no cell.
    struct Getter {
        command: u16,
        at_5: Value,
        named: Value,
        none: Value,
    }

    /// GETM2DAINT 0x006544F0, GETM2DAFLOAT 0x006547C0, GETM2DARESOURCE 0x00654150 and GETM2DASTRING 0x00653EF0, in that
    /// order.
    fn getters() -> [Getter; 4] {
        [
            Getter {
                command: GET_M2DA_INT,
                at_5: Value::Int(7),
                named: Value::Int(11),
                none: Value::Int(0),
            },
            Getter {
                command: GET_M2DA_FLOAT,
                at_5: Value::Float(1.5),
                named: Value::Float(2.25),
                none: Value::Float(0.0),
            },
            Getter {
                command: GET_M2DA_RESOURCE,
                at_5: resource("Ostagar"),
                named: resource("Lothering"),
                none: resource(""),
            },
            Getter {
                command: GET_M2DA_STRING,
                at_5: text("Ostagar"),
                named: text("Lothering"),
                none: text(""),
            },
        ]
    }

    /// A script that pushes 9, then calls the M2DA `command` with `args` (the first popped first) over `host`, or no
    /// tables: the stack it leaves.
    fn get_m2da(command: u16, host: Option<&OneCell>, args: &[Value]) -> Vec<Value> {
        let mut cells = vec![Value::Int(9)];
        cells.extend(args.iter().rev().cloned());
        let (run, stack) = script_run(
            &mut World::default(),
            host.map(|h| h as &dyn Data),
            command,
            &cells,
            args.len() as u8,
        );
        assert!(run, "{command}");
        stack
    }

    /// The M2DA `command` run straight on a stack holding `stack` over [`OneCell`], its count the cells given (a getter
    /// pops its file name for more than 3 arguments alone): its answer and the stack it leaves.
    fn get_m2da_raw(command: u16, stack: &[Value]) -> (Result<(), String>, Vec<Value>) {
        let args = u8::try_from(stack.len()).expect("a few cells");
        raw_call(&mut World::default(), Some(&OneCell::default()), command, stack, args)
    }

    /// Each getter pops the table, the column, the row, then for more than 3 arguments the file name; a call of 3 has
    /// the empty name and still answers, the cell beneath kept. [GETM2DAINT: 0x00654564, 0x006545A3, 0x006545B7, the
    /// name at 0x006545D5, `CMP argc,3 / JLE` at 0x006545C0; GETM2DAFLOAT: 0x00654836, 0x00654875, 0x00654889,
    /// 0x006548A7, 0x00654892; GETM2DARESOURCE: 0x006541D4, 0x00654229, 0x0065423D, 0x0065425B, 0x00654246;
    /// GETM2DASTRING: 0x00653F74, 0x00653FC9, 0x00653FDD, 0x00653FFB, 0x00653FE6]
    #[test]
    fn get_m2da_getters_pop_the_file_name_only_for_more_than_three() {
        for g in getters() {
            let host = OneCell::default();
            let three = get_m2da(g.command, Some(&host), &[Value::Int(5), text("Label"), Value::Int(2)]);
            assert_eq!(three, [Value::Int(9), g.at_5.clone()], "{}", g.command);
            let args = [Value::Int(5), text("Label"), Value::Int(2), text("file")];
            assert_eq!(get_m2da(g.command, Some(&host), &args), [Value::Int(9), g.at_5]);
            assert_eq!(
                *host.asked.borrow(),
                [
                    (5, "Label".to_owned(), 2, String::new()),
                    (5, "Label".to_owned(), 2, "file".to_owned())
                ],
                "{}",
                g.command
            );
        }
    }

    /// A pop that fails (an empty stack, an argument of the wrong type) ends the command with an error and pushes
    /// nothing. [GETM2DAINT 0x0065456D; GETM2DAFLOAT 0x00654860; GETM2DARESOURCE 0x006541DB, 0x00654230, 0x00654244,
    /// 0x00654262, the error -641 at 0x00654211; GETM2DASTRING 0x00653F7B, 0x00653FD0, 0x00653FE4, 0x00654002, the
    /// error -639 (0xFFFFFD81) at 0x00653FB1]
    #[test]
    fn get_m2da_getters_fail_and_push_nothing_where_a_pop_fails() {
        for g in getters() {
            let (answer, stack) = get_m2da_raw(g.command, &[]);
            assert!(answer.is_err());
            assert!(stack.is_empty(), "{stack:?}");
            // The stack holds the file first (popped last), the table last (popped first).
            for bad in [
                // A table that is no int.
                [text(""), Value::Int(2), text("Label"), text("5")],
                // A column that is no string (4, not an answer any getter's cell gives).
                [text(""), Value::Int(2), Value::Int(4), Value::Int(5)],
                // A row that is no int.
                [text(""), Value::Float(2.0), text("Label"), Value::Int(5)],
                // A file name that is no string.
                [Value::Int(0), Value::Int(2), text("Label"), Value::Int(5)],
            ] {
                let (answer, stack) = get_m2da_raw(g.command, &bad);
                assert!(answer.is_err(), "{}: {bad:?}", g.command);
                assert!(!stack.contains(&g.at_5), "{stack:?}");
            }
        }
    }

    /// Table -1 is found by the file name popped (FindTableByName 0x004E0590), any other number by its number
    /// (FindTable 0x004DF580), the name going with it to the host, whose `FindTable` reads the number alone.
    /// [GETM2DAINT 0x006545DE-0x00654605; GETM2DAFLOAT 0x006548B0-0x006548D7; GETM2DARESOURCE 0x0065426E-0x0065427A (by
    /// number), 0x00654281-0x0065428F (by name); GETM2DASTRING 0x0065401B, FindTable at 0x00654021 (by number),
    /// 0x00654019-0x00654032 (by name)]
    #[test]
    fn get_m2da_getters_find_minus_one_by_name_and_others_by_number() {
        for g in getters() {
            let host = OneCell::default();
            let args = [Value::Int(-1), text("Label"), Value::Int(2), text("named")];
            assert_eq!(get_m2da(g.command, Some(&host), &args), [Value::Int(9), g.named]);
            assert_eq!(*host.asked.borrow(), [(-1, "Label".to_owned(), 2, "named".to_owned())]);
            let host = OneCell::default();
            let args = [Value::Int(5), text("Label"), Value::Int(2), text("named")];
            assert_eq!(get_m2da(g.command, Some(&host), &args), [Value::Int(9), g.at_5]);
            assert_eq!(host.asked.borrow()[0].0, 5);
        }
    }

    /// The column is cut of spaces and tabs at its ends only (`ECString::Trim` with 0x00ADEE0C), and handed on in its
    /// case to the host, whose column hash (paragon-formats' `gda::hash`) lowers it (`String::ToLowerAscii` 0x004C3970
    /// before the CRC 0x004C1150). [GETM2DAINT 0x0065461E-0x00654648; GETM2DAFLOAT 0x006548F0-0x0065491A;
    /// GETM2DARESOURCE 0x006542AB (the cut), 0x006542BF-0x006542CE (the hash); GETM2DASTRING 0x0065404E (the cut),
    /// 0x00654062 (the hash)]
    #[test]
    fn get_m2da_getters_trim_the_column_and_leave_its_case_to_the_hash() {
        for g in getters() {
            let host = OneCell::default();
            let ask = |column: &str| get_m2da(g.command, Some(&host), &[Value::Int(5), text(column), Value::Int(2)]);
            for trimmed in [" \tLabel\t ", "\t Label \t"] {
                assert_eq!(
                    ask(trimmed),
                    [Value::Int(9), g.at_5.clone()],
                    "{}: {trimmed:?}",
                    g.command
                );
            }
            // An inner space or tab is kept, the ends' cut alone; a newline is no space.
            for kept in ["La bel", "La\tbel", " La bel ", "\nLabel"] {
                assert_eq!(ask(kept), [Value::Int(9), g.none.clone()], "{}: {kept:?}", g.command);
            }
            for cased in ["LaBeL\t", " LABEL", "LABEL\t", "LABEL "] {
                ask(cased);
            }
            assert_eq!(
                host.columns_asked(),
                [
                    "Label", "Label", "La bel", "La\tbel", "La bel", "\nLabel", "LaBeL", "LABEL", "LABEL", "LABEL"
                ],
                "{}",
                g.command
            );
        }
    }

    /// The row popped is handed to the table's getter as it is, the row's ID. [GETM2DAINT 0x00654658, the getter's slot
    /// +0x28; GETM2DAFLOAT 0x0065492A, slot +0x24; GETM2DASTRING 0x00654088, slot +0x20]
    #[test]
    fn get_m2da_getters_hand_the_row_on_as_popped() {
        for g in getters() {
            let host = OneCell::default();
            get_m2da(g.command, Some(&host), &[Value::Int(5), text("Label"), Value::Int(40)]);
            assert_eq!(host.asked.borrow()[0].2, 40, "{}", g.command);
        }
    }

    /// The cell is pushed as the getter's type (a resource is no string: StackPushResource 0x00A2D890, cell type 0x60),
    /// one value, the four arguments gone and the cell beneath kept, and the command answers success (0), a cell found
    /// or not. [GETM2DAINT 0x00654687; GETM2DAFLOAT 0x0065495C, 0x006549A2; GETM2DARESOURCE 0x00654309, 0x00654316,
    /// 0x00654382; GETM2DASTRING 0x006540B7, 0x00654123]
    #[test]
    fn get_m2da_getters_push_the_cell_as_their_type_and_succeed() {
        for g in getters() {
            let found = get_m2da_raw(
                g.command,
                &[Value::Int(1), text(""), Value::Int(2), text("Label"), Value::Int(5)],
            );
            assert_eq!(found, (Ok(()), vec![Value::Int(1), g.at_5]));
            let none = get_m2da_raw(g.command, &[text(""), Value::Int(2), text("Label"), Value::Int(6)]);
            assert_eq!(none, (Ok(()), vec![g.none]));
        }
    }

    /// The answer starts empty (0, 0.0, ""), so no table, no row or no column pushes it; with no rules loaded the
    /// lookup is skipped, not the push. [GETM2DAINT 0x00654548, 0x0065460E; GETM2DAFLOAT 0x00654807, 0x006548E0;
    /// GETM2DARESOURCE 0x00654298, the result constructed empty at 0x006541A4; GETM2DASTRING 0x0065403B, the result
    /// constructed empty at 0x00653F44, no rules loaded the `JZ` at 0x0065400F]
    #[test]
    fn get_m2da_getters_push_the_empty_answer_for_no_table_or_cell() {
        for g in getters() {
            let host = OneCell::default();
            for args in [
                [Value::Int(6), text("Label"), Value::Int(2), text("")],
                [Value::Int(-1), text("Label"), Value::Int(2), text("other")],
                [Value::Int(5), text("Label"), Value::Int(3), text("")],
                [Value::Int(5), text("Name"), Value::Int(2), text("")],
            ] {
                let answer = get_m2da(g.command, Some(&host), &args);
                assert_eq!(answer, [Value::Int(9), g.none.clone()], "{}: {args:?}", g.command);
            }
            let no_tables = get_m2da(g.command, None, &[Value::Int(5), text("Label"), Value::Int(2)]);
            assert_eq!(no_tables, [Value::Int(9), g.none]);
        }
    }

    /// GetGameMode over the int 7 in `world`: the stack it leaves.
    fn get_game_mode(world: &mut World) -> Vec<Value> {
        let (run, stack) = script_run(world, None, GET_GAME_MODE, &[Value::Int(7)], 0);
        assert!(run);
        stack
    }

    /// 0x0065E4BD-0x0065E4BE: no argument is popped; one int is pushed over the cell beneath. 0x00640060 reads the
    /// current mode's number (+0x5C): GM_EXPLORE in a new world, the mode switched to after.
    #[test]
    fn get_game_mode_0x0065e490_answers_the_current_mode() {
        let mut world = World::default();
        assert_eq!(
            get_game_mode(&mut world),
            [Value::Int(7), Value::Int(GameMode::Explore as i32)]
        );
        world.ask_and_take(GameMode::Combat, false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
        assert_eq!(get_game_mode(&mut world)[1], Value::Int(GameMode::Combat as i32));
    }

    /// 0x0065E4A0-0x0065E4B1: in GM_FLYCAM the mode the last switch left (the controller's +0x88) is pushed, not 6.
    #[test]
    fn get_game_mode_0x0065e490_answers_the_mode_flycam_left() {
        let mut world = World::default();
        world.ask_and_take(GameMode::Combat, false);
        world.ask_and_take(GameMode::FlyCam, false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::FlyCam);
        assert_eq!(get_game_mode(&mut world)[1], Value::Int(GameMode::Combat as i32));
    }

    /// 0x0065E4B1: the left mode is pushed as it is, with no second test, so FlyCam after FlyCam answers GM_FLYCAM.
    #[test]
    fn get_game_mode_0x0065e490_answers_flycam_after_flycam() {
        let mut world = World::default();
        world.ask_and_take(GameMode::FlyCam, false);
        world.ask_and_take(GameMode::FlyCam, true);
        assert_eq!(world.game_mode_controller().previous_mode(), GameMode::FlyCam);
        assert_eq!(get_game_mode(&mut world)[1], Value::Int(GameMode::FlyCam as i32));
    }

    /// 0x0064006B: with no current mode object the controller answers GM_INVALID (-1), which is pushed.
    #[test]
    fn get_game_mode_0x0065e490_answers_invalid_with_no_mode() {
        let mut world = World::default();
        world.game_mode_controller_mut().set_mode_for_test(GameMode::Invalid);
        assert_eq!(get_game_mode(&mut world)[1], Value::Int(-1));
    }

    /// A plot manager holding one plot, GUID "0123ABCD", resref "plt_bears" and PlotName strref 500, listing the flags
    /// 3 "BEARS_MET", 130 "BEARS_DEAD" and 7 "BEARS_FLED" in that order, found as `PlotManager::FindPlot` (0x0075E850)
    /// finds one.
    fn one_plot() -> crate::test_support::Plots {
        crate::test_support::Plots::default().plot(crate::world::plots::plot::PlotData {
            guid: "0123ABCD".into(),
            resref: "plt_bears".into(),
            name: 500,
            flags: [(3, "BEARS_MET"), (130, "BEARS_DEAD"), (7, "BEARS_FLED")]
                .iter()
                .map(|&(id, name)| crate::world::plots::plot::PlotFlagData {
                    id,
                    name: name.into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })
    }

    /// A script that pushes 7, then `args` (the last pushed is the first popped), then calls the plot `command`, with
    /// [`one_plot`] as the plots where `plots` is set: whether the run ended without an error, and the stack it leaves.
    fn plot_command(command: u16, args: &[Value], plots: bool) -> (bool, Vec<Value>) {
        let mut world = World::default();
        if plots {
            one_plot().enter(&mut world);
        }
        let mut cells = vec![Value::Int(7)];
        cells.extend_from_slice(args);
        script_run(&mut world, None, command, &cells, args.len() as u8)
    }

    fn get_plot_res_ref(plot: &str) -> (bool, Vec<Value>) {
        plot_command(GET_PLOT_RES_REF, &[text(plot)], true)
    }

    /// GetPlotResRef 0x0065FD30: 0x0065FD7A pops the one string, 0x0065FDFC pushes one string; the cell beneath stays.
    /// 0x0075F070: a plot named by its resref answers its resref (field 3, `GetPlotTemplateResRef` 0x0075C3E0);
    /// 0x0075E850 takes the GUID first: a plot named by its GUID answers its resref, not the GUID.
    #[test]
    fn get_plot_res_ref_0x0065fd30_answers_the_resref_of_a_plot_named_by_resref_or_guid() {
        for name in ["plt_bears", "0123ABCD"] {
            assert_eq!(
                get_plot_res_ref(name),
                (true, vec![Value::Int(7), text("plt_bears")]),
                "{name}"
            );
        }
    }

    /// 0x0065FDA2: a name no plot has (FindPlot's compares are exact, case included) leaves the empty string, pushed.
    /// 0x0065FDB9/0x0065FDC3: with no plot manager the lookup is skipped, not the push: the empty string.
    #[test]
    fn get_plot_res_ref_0x0065fd30_answers_empty_for_a_plot_not_found_or_no_plots() {
        for name in ["plt_wolves", "PLT_BEARS", "0123abcd"] {
            assert_eq!(get_plot_res_ref(name), (true, vec![Value::Int(7), text("")]), "{name}");
        }
        let no_plots = plot_command(GET_PLOT_RES_REF, &[text("plt_bears")], false);
        assert_eq!(no_plots, (true, vec![Value::Int(7), text("")]));
    }

    /// 0x0065FD94: an argument that is not a string fails the pop, and the command fails with nothing pushed.
    #[test]
    fn get_plot_res_ref_0x0065fd30_fails_without_a_string() {
        let (run, stack) = plot_command(GET_PLOT_RES_REF, &[Value::Int(3)], true);
        assert!(!run);
        assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
    }

    /// GetPlotFlagName(strPlot, nFlag) as a script calls it: the flag pushed first, the plot last.
    fn get_plot_flag_name(plot: &str, flag: i32) -> Value {
        let (run, stack) = plot_command(GET_PLOT_FLAG_NAME, &[Value::Int(flag), text(plot)], true);
        assert!(run);
        let [Value::Int(7), name] = stack.as_slice() else {
            panic!("{stack:?}");
        };
        name.clone()
    }

    /// GetPlotFlagName 0x0065FFB0: 0x0065FFFA pops the plot string first, 0x00660029 the flag int second; one string is
    /// pushed over the cell beneath. 0x0075C600 over FindFlagStruct 0x0075C250: the name of the flag whose id is asked,
    /// wherever it is in the list, a defined flag (128 and up) as well as a stored one; FindPlot 0x0075E850: the plot
    /// named by its GUID answers as when named by its resref.
    #[test]
    fn get_plot_flag_name_0x0065ffb0_answers_the_name_of_the_flag_with_that_id() {
        for plot in ["plt_bears", "0123ABCD"] {
            assert_eq!(get_plot_flag_name(plot, 3), text("BEARS_MET"));
            assert_eq!(get_plot_flag_name(plot, 130), text("BEARS_DEAD"));
            assert_eq!(get_plot_flag_name(plot, 7), text("BEARS_FLED"));
        }
    }

    /// 0x0075C655: a flag id the plot does not list answers "". 0x0075F47E: a plot not found (FindPlot's compares
    /// exact, case included) leaves the empty string. 0x0066004D/0x00660057: with no plot manager the lookup is
    /// skipped, not the push.
    #[test]
    fn get_plot_flag_name_0x0065ffb0_answers_empty_for_a_flag_or_plot_not_found() {
        for flag in [4, 0, -1] {
            assert_eq!(get_plot_flag_name("plt_bears", flag), text(""), "{flag}");
        }
        for plot in ["plt_wolves", "PLT_BEARS"] {
            assert_eq!(get_plot_flag_name(plot, 3), text(""), "{plot}");
        }
        let no_plots = plot_command(GET_PLOT_FLAG_NAME, &[Value::Int(3), text("plt_bears")], false);
        assert_eq!(no_plots, (true, vec![Value::Int(7), text("")]));
    }

    /// 0x00660014 (and 0x00660030 to it): a plot that is not a string or a flag that is not an int fails the command
    /// with nothing pushed.
    #[test]
    fn get_plot_flag_name_0x0065ffb0_fails_without_a_string_and_an_int() {
        let (run, stack) = plot_command(GET_PLOT_FLAG_NAME, &[Value::Int(3), Value::Int(5)], true);
        assert!(!run);
        assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
        let (run, stack) = plot_command(GET_PLOT_FLAG_NAME, &[text("x"), text("plt_bears")], true);
        assert!(!run);
        assert!(
            !stack.iter().any(|v| *v == text("") || *v == text("BEARS_MET")),
            "{stack:?}"
        );
    }

    fn get_plot_name(plot: &str) -> (bool, Vec<Value>) {
        plot_command(GET_PLOT_ENTRY_NAME, &[text(plot)], true)
    }

    /// GetPlotName (GET_PLOT_ENTRY_NAME) 0x00660390: 0x006603DD pops the one string, 0x00660462 pushes one int; the
    /// cell beneath stays. 0x00660457: the id of the plot's PlotName (field 0x32D0, `Plots::GetPlotName` 0x0075C430),
    /// the plot named by resref; FindPlot 0x0075E850 takes the GUID first: the plot named by its GUID answers the same
    /// id.
    #[test]
    fn get_plot_name_0x00660390_answers_the_plot_names_id_by_resref_or_guid() {
        for name in ["plt_bears", "0123ABCD"] {
            assert_eq!(
                get_plot_name(name),
                (true, vec![Value::Int(7), Value::Int(500)]),
                "{name}"
            );
        }
    }

    /// 0x0075EDAE: a plot not found (the compares exact, case included) leaves the default LocString, id -1.
    /// 0x0066041C/0x00660426: with no plot manager the lookup is skipped, not the push: -1.
    #[test]
    fn get_plot_name_0x00660390_answers_minus_one_for_a_plot_not_found_or_no_plots() {
        for name in ["plt_wolves", "PLT_BEARS", "0123abcd"] {
            assert_eq!(get_plot_name(name).1[1], Value::Int(-1), "{name}");
        }
        let no_plots = plot_command(GET_PLOT_ENTRY_NAME, &[text("plt_bears")], false);
        assert_eq!(no_plots, (true, vec![Value::Int(7), Value::Int(-1)]));
    }

    /// 0x006603F7: an argument that is not a string fails the command, nothing pushed.
    #[test]
    fn get_plot_name_0x00660390_fails_without_a_string() {
        let (run, stack) = plot_command(GET_PLOT_ENTRY_NAME, &[Value::Float(1.0)], true);
        assert!(!run);
        assert!(
            !stack.contains(&Value::Int(500)) && !stack.contains(&Value::Int(-1)),
            "{stack:?}"
        );
    }

    /// `command`, which takes no argument, run over the int 7 in `world`: the stack it leaves.
    fn no_argument(world: &mut World, command: u16) -> Vec<Value> {
        let (run, stack) = script_run(world, None, command, &[Value::Int(7)], 0);
        assert!(run, "{command}");
        stack
    }

    /// GetHero 0x00660AA0: 0x00660AC3: no argument is popped; one object is pushed over the cell beneath.
    #[test]
    fn get_hero_0x00660aa0_pops_nothing_and_pushes_one_object() {
        let mut world = World::default();
        let hero = world.hero();
        assert_ne!(hero, OBJECT_INVALID);
        assert_eq!(no_argument(&mut world, GET_HERO), [Value::Int(7), Value::Object(hero)]);
    }

    /// `CCParty::GetHero` 0x0062F390 reads the hero slot (+0x1F8), not the leader (+0x1E8): with a follower made the
    /// leader, the hero is still the creature CreateHero made, the one IsHero answers TRUE for.
    #[test]
    fn get_hero_0x00660aa0_answers_the_hero_not_the_leader() {
        let mut world = World::default();
        let hero = world.hero();
        let follower = world.add(
            ObjectType::Creature,
            "alistair",
            "gen00fl_alistair",
            world.module(),
            Vec3::ZERO,
        );
        crate::game::party::membership::set_leader(&mut world, follower);
        assert_eq!(crate::game::party::membership::leader(world.party_state()), follower);
        assert_eq!(no_argument(&mut world, GET_HERO)[1], Value::Object(hero));
        assert!(world.is_hero(hero));
        assert!(!world.is_hero(follower));
    }

    /// SetCreaturesGlobalMaxTimeBeforeDecay(arg) over the int 7: whether the run ended without an error, and the stack
    /// it leaves.
    fn set_time_before_decay(world: &mut World, arg: Value) -> (bool, Vec<Value>) {
        script_run(
            world,
            None,
            SET_CREATURES_GLOBAL_MAX_TIME_BEFORE_DECAY,
            &[Value::Int(7), arg],
            1,
        )
    }

    /// 0x00665662: the popped int is stored as the global time before decay ([0x00C021C4]), in milliseconds as given;
    /// the handler returns 0 (0x00665668) and pushes nothing, the cell beneath left where it was.
    #[test]
    fn set_creatures_time_before_decay_0x00665630_stores_the_int_and_pushes_nothing() {
        let mut world = World::default();
        let answer = set_time_before_decay(&mut world, Value::Int(90_000));
        assert_eq!(answer, (true, vec![Value::Int(7)]));
        assert_eq!(world.deaths().decay.total_ms, 90_000.0);
    }

    /// The store replaces the 60000 ms default ([`crate::game::combat::decay::TOTAL_MS`]) that the decay reads, and any
    /// int is stored as given (no clamp between 0x0066565F and 0x00665662): 0 and a negative included; a later call
    /// replaces it.
    #[test]
    fn set_creatures_time_before_decay_0x00665630_replaces_the_default_with_any_int() {
        let mut world = World::default();
        assert_eq!(world.deaths().decay.total_ms, crate::game::combat::decay::TOTAL_MS);
        assert_eq!(world.deaths().decay.saved_total(false), None);
        set_time_before_decay(&mut world, Value::Int(5000));
        assert_eq!(world.deaths().decay.total_ms, 5000.0);
        // The save keeps the time once a script changed the default (SavegameCreatureTimeBeforeDecay).
        assert_eq!(world.deaths().decay.saved_total(false), Some(5000));
        for ms in [0, -1, i32::MAX] {
            set_time_before_decay(&mut world, Value::Int(ms));
            assert_eq!(world.deaths().decay.total_ms, f64::from(ms));
        }
    }

    /// 0x0066564A: when StackPopInteger (0x00A2F3C0) fails, the command fails (0xFFFFFD81, 0x0066564C) and the global
    /// is left as it was.
    #[test]
    fn set_creatures_time_before_decay_0x00665630_fails_without_an_int_and_keeps_the_global() {
        let mut world = World::default();
        set_time_before_decay(&mut world, Value::Int(30_000));
        for arg in [text("90000"), Value::Float(1.0)] {
            assert!(!set_time_before_decay(&mut world, arg).0);
            assert_eq!(world.deaths().decay.total_ms, 30_000.0);
        }
    }

    /// GetPartyLeader 0x0066AC20: 0x0066AC47: nothing is popped; one object is pushed over the cell beneath.
    /// 0x0066AC33: with a party, its leader (+0x1E8): the hero, the first member to join, until SetPartyLeader makes
    /// another creature the leader.
    #[test]
    fn get_party_leader_0x0066ac20_answers_the_partys_leader() {
        let mut world = World::default();
        let hero = world.hero();
        assert_eq!(
            no_argument(&mut world, GET_PARTY_LEADER),
            [Value::Int(7), Value::Object(hero)]
        );
        let follower = world.add(ObjectType::Creature, "follower", "", world.module(), Vec3::ZERO);
        crate::game::party::membership::set_leader(&mut world, follower);
        assert_eq!(no_argument(&mut world, GET_PARTY_LEADER)[1], Value::Object(follower));
    }

    /// +0x1E8 is the leader, not the controlled creature: a switch of control (0x006368F0 only compares it) leaves the
    /// answer as it was.
    #[test]
    fn get_party_leader_0x0066ac20_answers_the_leader_not_the_controlled_creature() {
        let mut world = World::default();
        let hero = world.hero();
        let follower = world.add(ObjectType::Creature, "follower", "", world.module(), Vec3::ZERO);
        crate::game::party::selection::set_selection(&mut world, follower, false);
        assert_eq!(no_argument(&mut world, GET_PARTY_LEADER)[1], Value::Object(hero));
    }

    /// 0x0066AC27 then the JZ at 0x0066AC31: with no party (`CClientExoApp::GetParty` 0x005D57C0 answering 0), the
    /// answer is OBJECT_INVALID, not the hero.
    #[test]
    fn get_party_leader_0x0066ac20_answers_object_invalid_without_a_party() {
        let mut world = World::default();
        let party = world.party();
        world.destroy(party);
        assert!(crate::game::party::membership::get_party(&world).is_none());
        assert_ne!(world.hero(), OBJECT_INVALID);
        assert_eq!(
            no_argument(&mut world, GET_PARTY_LEADER),
            [Value::Int(7), Value::Object(OBJECT_INVALID)]
        );
    }

    /// A script that pushes 7, then `target`, `entry` and `channel` (the channel on top, the first popped), then calls
    /// LogTrace: whether the run ended without an error, the stack it leaves and the log lines written.
    fn log_trace(channel: Value, entry: Value, target: Value) -> (bool, Vec<Value>, Vec<String>) {
        let cells = [Value::Int(7), target, entry, channel];
        script_run_logged(&mut World::default(), None, LOG_TRACE, &cells, 3)
    }

    /// 0x006688FA, 0x00668921, 0x0066894C: the int, the string and the object are all popped, and nothing is pushed
    /// (0x006689F8): the cell beneath is left alone.
    #[test]
    fn log_trace_0x006688a0_pops_three_and_pushes_nothing() {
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
        let hero = World::default().hero();
        assert_ne!(hero, OBJECT_INVALID);
        assert_eq!(World::default().hero(), hero);
        let (run, _, with_hero) = log_trace(Value::Int(2), text("hello"), Value::Object(hero));
        assert!(run);
        let (_, _, without) = log_trace(Value::Int(2), text("hello"), Value::Object(OBJECT_INVALID));
        assert_eq!(with_hero, without);
        assert_eq!(with_hero, [format!("[{SCRIPT_LOG_CHANNEL}] hello")]);
    }

    /// A pop that fails fails the command, nothing logged: a channel that is not an int (0x00668905, failing at
    /// 0x00668910), an entry that is not a string (0x00668928, failing at 0x00668937), a target that is not an object
    /// (0x00668953, to 0x00668937).
    #[test]
    fn log_trace_0x006688a0_fails_where_a_pop_fails_and_logs_nothing() {
        for (channel, entry, target) in [
            (Value::Float(1.0), text("hello"), Value::Object(OBJECT_INVALID)),
            (Value::Int(1), Value::Int(3), Value::Object(OBJECT_INVALID)),
            (Value::Int(1), text("hello"), Value::Int(4)),
        ] {
            let (run, _, log) = log_trace(channel, entry, target);
            assert!(!run);
            assert!(log.is_empty(), "{log:?}");
        }
    }

    /// `command` called with `popped` (the first popped first) and [`two_strings`] as the talk table: the stack it
    /// leaves.
    fn with_strings(world: &mut World, command: u16, popped: &[Value]) -> Vec<Value> {
        let cells: Vec<Value> = popped.iter().rev().cloned().collect();
        let (run, stack) = script_run(world, Some(&two_strings()), command, &cells, popped.len() as u8);
        assert!(run, "{command}");
        stack
    }

    /// GetName(object) as a script calls it.
    fn get_name(world: &mut World, o: u32) -> Vec<Value> {
        with_strings(world, GET_NAME, &[Value::Object(o)])
    }

    /// GetName (0x0066BBA0): an object found by `GetObjectById` (0x0066BC1D) answers its name attribute's text (+0xD4,
    /// `LocString::GetText` at 0x0066BC33): the text SetName gave it, also over a strref SetLocName gave before (the
    /// text is there, so `GetText` 0x004D1EB0 does not look the strref up). One object popped, one string pushed
    /// (0x0066BCB7); the name is left as it was.
    #[test]
    fn get_name_0x0066bba0_answers_the_name_set_name_gave() {
        use crate::scripting::commands::names::{SET_LOC_NAME, SET_NAME};
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        with_strings(&mut w, SET_NAME, &[Value::Object(c), text("Rex")]);
        assert_eq!(get_name(&mut w, c), [text("Rex")]);
        assert_eq!(get_name(&mut w, c), [text("Rex")]);
        assert_eq!(w.get(c).unwrap().name.text.as_deref(), Some("Rex"));
        let d = creature(&mut w, area, 0, Vec3::ZERO);
        with_strings(&mut w, SET_LOC_NAME, &[Value::Object(d), Value::Int(42)]);
        with_strings(&mut w, SET_NAME, &[Value::Object(d), text("Rex")]);
        assert_eq!(get_name(&mut w, d), [text("Rex")]);
    }

    /// GetName (0x0066BBA0): the name attribute given a strref by SetLocName answers the talk table's text of it.
    #[test]
    fn get_name_0x0066bba0_answers_the_strrefs_text_set_loc_name_gave() {
        use crate::scripting::commands::names::{SET_LOC_NAME, SET_NAME};
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        with_strings(&mut w, SET_NAME, &[Value::Object(c), text("Rex")]);
        with_strings(&mut w, SET_LOC_NAME, &[Value::Object(c), Value::Int(42)]);
        assert_eq!(get_name(&mut w, c), [text("Ostagar")]);
    }

    /// GetName (0x0066BBA0): an area (`GetAreaById` at 0x0066BC4F) answers the text of its `.are` Name LocString
    /// (+0x158, 0x0066BC5E), not its tag; one with no Name answers the LocString's default, "". The branch at
    /// 0x0066BC58 has that one `LocString::GetText` of the area's +0x158; the +0xD4 name attribute is the object
    /// branch's (0x0066BC26), so a name string held on an area changes nothing of its answer.
    #[test]
    fn get_name_0x0066bba0_an_area_answers_its_are_name() {
        use crate::world::area as area_rules;
        use crate::world::state::script_variables::Locals;
        for held in [None, Some("Other")] {
            let mut w = World::default();
            let named = area_rules::add_area_object(&mut w, None, "ost100ar", "", Locals::default(), Some(43));
            let unnamed = area_rules::add_area_object(&mut w, None, "other", "", Locals::default(), None);
            for a in [named, unnamed] {
                w.get_mut(a).unwrap().name.text = held.map(Into::into);
            }
            assert_eq!(get_name(&mut w, named), [text("Lothering")], "{held:?}");
            assert_eq!(get_name(&mut w, unnamed), [text("")], "{held:?}");
        }
    }

    /// GetName (0x0066BBA0): the module (`GetModuleById` at 0x0066BC7A) answers its name (`CCModule::ForScript_GetName`
    /// 0x0051B370, +0x230, at 0x0066BC8A), not its tag; an empty name answers "".
    #[test]
    fn get_name_0x0066bba0_the_module_answers_its_name() {
        let mut w = World::default();
        let module = w.module();
        w.module_lists_mut().module_name = "Single Player".into();
        assert_eq!(get_name(&mut w, module), [text("Single Player")]);
        w.module_lists_mut().module_name = String::new();
        assert_eq!(get_name(&mut w, module), [text("")]);
    }

    /// GetName (0x0066BBA0): the party is found by none of `GetObjectById`, `GetAreaById` and `GetModuleById`, and
    /// answers the empty string the handler began with (0x0066BBDA), even with a name or strref of its own; so does an
    /// id naming nothing, OBJECT_INVALID among them.
    #[test]
    fn get_name_0x0066bba0_the_party_or_no_object_answers_empty() {
        let mut w = World::default();
        let party = w.party();
        w.get_mut(party).unwrap().name.text = Some("Wardens".into());
        w.get_mut(party).unwrap().name.strref = Some(42);
        let none = w.module() + 1000;
        assert!(w.get(none).is_none());
        for o in [party, none, OBJECT_INVALID] {
            assert_eq!(get_name(&mut w, o), [text("")], "{o}");
        }
    }

    /// `ScriptCommand::TOSTRING` (0x00668F30): one value popped (0x00668F96) and one string pushed (0x00669071), the
    /// cell beneath left under it; an int is written by `ForScript_IntToString` (0x004C2B10 at 0x00668FE7) as its
    /// signed decimal text.
    #[test]
    fn to_string_0x00668f30_writes_an_int_as_signed_decimal() {
        let (mut w, _) = world();
        assert_eq!(to_string(&mut w, Value::Int(65)), [text("65")]);
        assert_eq!(to_string(&mut w, Value::Int(-7)), [text("-7")]);
        assert_eq!(to_string(&mut w, Value::Int(i32::MIN)), [text("-2147483648")]);
        let hero = w.hero();
        let stack = crate::test_support::call_counted(&mut w, hero, TO_STRING, &[Value::Int(3), Value::Int(7)], 1);
        assert_eq!(stack, [Value::Int(7), text("3")]);
    }

    /// 0x00668F30: an object that is a `CCObject` (the slot +0x18 cast) answers its tag (+0xB8, read at 0x00669037),
    /// not its name or resref.
    #[test]
    fn to_string_0x00668f30_answers_an_objects_tag() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "guard_01", "guard", area, Vec3::ZERO);
        w.get_mut(c).unwrap().name.text = Some("Rex".into());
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

    /// 0x00668F30: the module, an area and the party are game objects but no `CCObject` (the slot +0x18 cast null, the
    /// JZ at 0x0066902C): each answers "OBJECT_INVALID" (0x00B082C0), not its tag.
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
        assert_eq!(to_string(&mut w, resource("r")), refusal);
    }
}
