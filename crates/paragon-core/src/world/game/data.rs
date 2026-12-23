use super::templates::{ObjectTemplate, PlaceableTransition};
use crate::ai::pathfinding::grid::WalkGrid;
use crate::math::{Vec2, Vec3};
use crate::world::World;

/// The game's data tables, as `GetM2DA*` read them: a cell of a table by its m2da_base number
/// (with a table file's name for one of a group), its column and its row's id. Lookups have default answers for
/// missing data, so a host gives only what it has.
pub trait Data {
    /// Whether a data source was supplied, even if its tables have no matching rows.
    fn has_install(&self) -> bool {
        true
    }

    fn m2da_int(&self, _table: i32, _column: &str, _row: i32, _file: &str) -> Option<i32> {
        None
    }
    /// CRules::GetBool (0x00A2CD00) reads only the first byte, even for a host exposing raw words.
    fn m2da_bool(&self, table: i32, column: &str, row: i32) -> Option<bool> {
        self.m2da_int(table, column, row, "").map(|word| word as u8 != 0)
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
    /// What `ScriptCommand::LOADCUTSCENE` (0x0066D230) and `GameModeCutsceneData::Create` (0x00692150) read of a cut
    /// before its player asks for an area: none where it does not load (not found, `Resources::Find` at 0x0066D378;
    /// not headed GFF V4.0, `HasGff4Header` at 0x0066D3B2; or a file Paragon's reader cannot read), else whether it
    /// requires an area (`CutsceneAreaRequired`, field 5019, 1 where unwritten). `name` is the resource as the script
    /// gives it, with or without `.cut`. Without the install, no cut loads.
    fn cutscene_area_required(&self, _name: &str) -> Option<bool> {
        None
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
    /// Seconds for a scripted animation in the placeable's own blend tree.
    fn placeable_animation_length(&self, _appearance: i32, _row: i32) -> Option<f32> {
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
    /// The clip the creature `creature` plays for the animation row `row`, where that clip holds a gob track
    /// (`AnimClip::HasGobAnim` 0x00A38F20, the `.gad`'s field 4008), as `RootMotion::Start` (0x00A65BD0) keeps it at a
    /// play of the row ([`crate::animation::play::played`]): the clip of the row's Replacement where the creature's
    /// trees lack the row (`CCObject::Play` 0x0069B3D0). None for a clip without a gob track, for a creature with no
    /// body to play it, and where the host has no clips.
    fn row_root_clip(
        &self,
        _world: &World,
        _creature: u32,
        _row: i32,
    ) -> Option<crate::ai::movement::root_motion::Clip> {
        None
    }
    /// The current path and heading for player orders and party follow. A headless host can
    /// supply this component directly on the creature. A drawing host reads its live controller.
    fn party_motion(&self, world: &World, creature: u32) -> Option<crate::game::party::follow::Motion> {
        world.part(creature).copied()
    }

    /// The movement controller's raw state, when the host has the creature's walker.
    /// An animation can continue to fade after this state returns to idle.
    fn controller_motion(&self, _world: &World, _creature: u32) -> Option<crate::ai::movement::Motion> {
        None
    }
    /// Part of `CCCreature::HasAnimation` (0x00694E70): the host's answer of `row` on the creature's body, as
    /// [`crate::animation::play::played`] asks it; none where the host cannot say (no body drawn, no clips).
    fn has_animation(&self, _world: &World, _object: u32, _row: i32) -> Option<bool> {
        None
    }
    /// Part of `CCCreature::AnimationStepLength` (0x006957A0): [`crate::animation::animation_step_length`] of `row` on
    /// the creature's body in ms, over its own nodes as the host's one builder of the row facts gives them (the
    /// engine's `stepping::step_length_ms`, every user's); 0 where it has no body.
    fn animation_step_length(&self, _world: &World, _object: u32, _row: i32) -> i32 {
        0
    }
    /// What a body's trees `trees` say of the row's own clip, for `AnimBase::IsAnimationLooping` (0x00A5E940,
    /// [`crate::animation::is_animation_looping`]): none where the host has no trees' files or the set is empty (no
    /// model loaded), `Some(None)` where no tree of the set has the row's own clip (its Replacement is not followed),
    /// else the flag of the node in the first tree, in the set's order, that has it (`FindTreeNameForClip` 0x00A5E730,
    /// then `ModelAnimationTree::IsLooping` 0x00813CA0: `~flags & 1`).
    fn clip_loops(&self, _trees: &crate::animation::trees::TreeSet, _row: i32) -> crate::animation::ClipNodeLoops {
        None
    }
    /// The `.ani` filename a single animation tree `tree` (with or without `.anb`) maps `row` to, without following
    /// `Replacement` (`AnimBase::FindTreeNameForClip` 0x00A5E730). None where the host has no `.anb` files or the tree
    /// has no node for `row`.
    fn tree_clip(&self, _tree: &str, _row: i32) -> Option<String> {
        None
    }
    /// The chronological `ANIMATION_EVENT_ABILITY_IMPACT` (event id 7) text payloads from `clip`'s `.evt` file
    /// (e.g. `["", "Left", ""]` for a 3-hit dual-weapon talent). None where the host has no `.evt` files or the clip
    /// has no event track.
    fn clip_ability_impact_events(&self, _clip: &str) -> Option<Vec<String>> {
        None
    }
    /// The full duration in seconds of `clip` (an `.ani` filename from [`Self::tree_clip`]). None where the host has
    /// no animation clips or the clip cannot be read.
    fn clip_length(&self, _clip: &str) -> Option<f32> {
        None
    }
    /// The cast-fire time in seconds for `clip`: the earliest `ANIMATION_EVENT_ABILITY_IMPACT` (7), projectile
    /// load (9), or projectile fire (10) timestamp in `clip`'s `.evt` file, falling back to the `.ani` clip length.
    fn clip_cast_seconds(&self, _clip: &str) -> Option<f32> {
        None
    }
    /// The cast-fire time in seconds for `row` in `(appearance, gender)`'s animation tree, matching
    /// [`Self::clip_cast_seconds`] on the resolved clip.
    fn anim_cast_seconds(&self, _appearance: i32, _gender: i32, _row: i32) -> Option<f32> {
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
    /// Script sight between the points as given, with eye height already added.
    /// Return None when the host has no collision scene.
    fn line_of_sight(&self, _world: &World, _from: Vec3, _to: Vec3) -> Option<bool> {
        None
    }
    /// The attack's sight test (`Combat::LineOfSight`, 0x0067C750 over 0x0067C610 and 0x0067C3F0): the closest hit
    /// under `mask` between two points as given (the ends already raised, `combat::attack::SightRay`) blocks, unless it
    /// is a placeable that is the `ignore` object or does not block sight (doors and base type 8, 0x0067A670), or lies
    /// within 0.1 m of `end` (the target's unraised point). None where the host has no collision.
    fn attack_line_of_sight(
        &self,
        _world: &World,
        _from: Vec3,
        _to: Vec3,
        _ignore: u32,
        _end: Vec3,
        _mask: u32,
    ) -> Option<bool> {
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
    /// SpatialQueryNode (0x00685B50) tests the query room's seen bits against
    /// each live candidate's own bits. Without a scene every room is visible.
    fn room_masks(&self, _world: &World, _id: u32) -> crate::world::rooms::RoomMasks {
        crate::world::rooms::RoomMasks::ALL
    }
    /// Part of `CCArea::IsLocationSafe` (0x0073DE70, the one test: `WalkGrid::is_location_safe_in`), for the script
    /// command `ISLOCATIONSAFE` (0x0065AF40), which has no mover: the walk grid's `IsFree` at `at` with the radius 0.25
    /// (the path's 0.5 halved) and the one ray over the level's shapes and the probe's controllers
    /// ([`crate::world::placement::SafeProbe::half`] 0.5). None where the host has no walk grid: the core then takes
    /// the walk as free and tests the creatures' controllers alone.
    fn location_safe(
        &self,
        _world: &World,
        _grid: Option<&WalkGrid>,
        _at: Vec3,
        _probe: &crate::world::placement::SafeProbe,
    ) -> Option<bool> {
        None
    }
    /// The ground under a point of the area shown (the engine's GroundHeight, 0x00685430: a ray down
    /// from z + 3.0 m, the input z where nothing is met); none where the host has no collision.
    /// Objects made by CreateObject, and the point GetSafeLocation or a safe SetPosition finds, are
    /// put on it.
    fn ground_height(&self, _world: &World, _at: Vec3) -> Option<f32> {
        None
    }
    /// `MovementPath::Direct(1, 1)` (0x00A626F0, which is `Pathfinding::World::CanWalkStraight` 0x00A46710 with flags 1
    /// and 1: creature stamps and the placeable counter ignored) on the walk grid of the area shown, from `from` to
    /// `to` for the pathfinder's `mover` as the last search left it (not the asker's). None where the host has no walk
    /// grid.
    fn walk_straight(
        &self,
        _grid: Option<&WalkGrid>,
        _from: Vec3,
        _to: Vec3,
        _mover: crate::ai::pathfinding::area_grids::PathfinderMover,
    ) -> Option<bool> {
        None
    }
    /// Part of `CCArea::GetSafeLocation` (0x0073E370, the one search: `WalkGrid::get_safe_location`): the host's
    /// answer over `grid` and the area's physics scene about `at`, as the caller asks it (`ask`: its least and greatest
    /// radius, its reachable and snap flags; the mover's radius and creatureCheck's discs the `probe`'s), and what it
    /// wrote. None where the host has no walk grid.
    fn get_safe_location(
        &self,
        _world: &World,
        _grid: Option<&WalkGrid>,
        _at: Vec3,
        _ask: crate::ai::pathfinding::placement::SafeLocationAsk,
        _probe: &crate::world::placement::SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        None
    }
    /// Part of `CCArea::NearestFree` (0x0073E7F0, the one search: `WalkGrid::nearest_free`): the host's answer over
    /// `grid` and the area's physics scene about `at` along `dir` within `reach`, for the `probe`'s mover, and what it
    /// wrote. None where the host has no walk grid.
    fn nearest_free(
        &self,
        _world: &World,
        _grid: Option<&WalkGrid>,
        _at: Vec3,
        _dir: Vec2,
        _reach: f32,
        _probe: &crate::world::placement::SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        None
    }
    /// Whether a creature's capsule at `feet` overlaps a shape of the area's collision under the snap's mask
    /// (0x006B1600, `OverlapCapsule` 0x0082EC20; see `placement.rs`): vertical, of `radius`, a cylinder `height` long,
    /// its centre `above` the feet. None where the host has no collision.
    fn capsule_overlaps(&self, _world: &World, _feet: Vec3, _radius: f32, _height: f32, _above: f32) -> Option<bool> {
        None
    }
    /// Whether a creature's controller capsule of `radius` and cylinder `height`, centred `above` the `feet`, overlaps
    /// a shape of the area's collision under the mask its growth asks with ([`crate::world::placement::EXTENTS_MASK`],
    /// `CCCreature::UpdateControllerExtents` 0x006B11D0 through `OverlapCapsule` 0x0082EC20). None where the host has
    /// no collision.
    fn controller_extents_overlap(
        &self,
        _world: &World,
        _feet: Vec3,
        _radius: f32,
        _height: f32,
        _above: f32,
    ) -> Option<bool> {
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
    /// The mounted campaign's add-in and offer records, absent without an install.
    fn prc(&self) -> Option<std::sync::Arc<crate::app::add_ins::Prc>> {
        None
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
    /// A string of the talk table by its id (`GetStringByStringId`); none where there is no
    /// talk table or no such string.
    fn string(&self, _id: i32) -> Option<String> {
        None
    }
    /// The talk tables [`Data::string`] reads ordered for a leader of that gender, at once, as the exe's one table is
    /// inside `ForScript_SetPartyLeader` (0x00636180) and `CCCreature::SetGender` (0x006A68C0): each call is one
    /// `CTlkTable::SetGender` (0x004E5CF0), which moves that gender's tables to the front again whatever the order was,
    /// so a caller makes it once for each call the exe makes. Answers whether the tables were ordered: false for a host
    /// with no talk tables, whose caller then tells the call ([`crate::game::party::TalkGender`]) for whoever holds
    /// them.
    fn set_talk_gender(&self, _female: bool) -> bool {
        false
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
    /// ([`crate::world::objects::placeables::on_model_ready`]).
    fn use_points(&self, _appearance: i32) -> Vec<Vec3> {
        Vec::new()
    }
    /// The authored bounding box (`[min, max]`, each divided by its w) of the model named `model`, in the model's own
    /// frame: the `.mmh`'s `MMHBoundingBoxMin`/`Max` (`ModelHierarchyReader::ReadNodeBoundingBox` 0x0058D2F0), which
    /// `ObjectBlueprint::Instantiate` (0x00568590) gives the model object as its bounds; none where the host cannot say.
    fn model_box(&self, _model: &str) -> Option<[Vec3; 2]> {
        None
    }
}

/// The default data source for a game without installed tables.
pub struct NoTables;

impl Data for NoTables {
    fn has_install(&self) -> bool {
        false
    }
}

pub static NO_TABLES: NoTables = NoTables;
