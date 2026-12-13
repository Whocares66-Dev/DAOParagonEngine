//! Room loading, cached membership, and visibility masks.

use super::Ground;
use crate::scripting::install_data::InstallData;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::game::combat::CreatureData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::rooms::RoomMasks;
use paragon_core::world::state::object::{Object, ObjectType, model_state::ModelState, place::Place};
use paragon_core::world::state::object_table::Objects;

/// Typed ECS parameters for [`Ground::room_of_parts`], avoiding a whole-`World` schedule barrier.
#[derive(SystemParam)]
pub(crate) struct RoomLookup<'w, 's> {
    table: Res<'w, Objects>,
    objects: Query<
        'w,
        's,
        (
            &'static Object,
            Option<&'static Place>,
            Option<&'static ModelState>,
            Option<&'static CreatureData>,
        ),
    >,
}

impl RoomLookup<'_, '_> {
    pub(crate) fn room_of(&self, ground: &Ground, id: u32) -> Option<i32> {
        let entity = self.table.entity(id)?;
        let (object, place, model, creature) = self.objects.get(entity).ok()?;
        let place = place?;
        let area_valid = self
            .table
            .entity(place.area)
            .and_then(|area| self.objects.get(area).ok())
            .is_some_and(|(area, ..)| area.kind == ObjectType::Area);
        ground.room_of_parts(id, object, place, area_valid, model, creature)
    }
}

impl Ground {
    /// The room a creature stands in (see the module), cast once while it stays where it is; none for an object in no
    /// area. The ray starts the object's `GetHeight(0)` above it (`UpdateRoom` 0x00695DA5,
    /// [`paragon_core::world::objects::get_height`]: a placeable has a model where its type names one, as the level
    /// draws it). `CCObject::UpdateRoom` (0x00695D70) casts it only for an object in an area (its slot 0xA0,
    /// `CCObject::GetArea` 0x00695CD0: the object its +0x254 names, as an area); one in none gets no room (0x00695D8E,
    /// `SetRoom(0)`).
    pub fn room_of(&self, world: &paragon_core::world::World, id: u32) -> Option<i32> {
        let o = world.get(id)?;
        let place = world.place(id)?;
        // 0x00695D8C `TEST EDI, EDI`: no area, no room.
        world
            .get(place.area)
            .filter(|a| a.kind == paragon_core::world::state::object::ObjectType::Area)?;
        let at = place.position;
        let mut kept = self.0.rooms.lock().ok()?;
        if let Some(&(was, room)) = kept.get(&id)
            && was == at
        {
            return Some(room);
        }
        let height = self.0.install.as_deref().map_or(0.0, |install| {
            let data = InstallData::new(install, None);
            let has_model = o.kind != paragon_core::world::state::object::ObjectType::Placeable
                || crate::world::area::placeable_model(install, &o.resref).is_some();
            paragon_core::world::objects::get_height(world, &data, id, has_model)
        });
        let CoreVec3 { x, y, z } = at;
        let room = self.room_at([x, y, z + height]);
        kept.insert(id, (at, room));
        Some(room)
    }

    /// Typed-ECS counterpart to [`Self::room_of`] so systems do not need a whole-`World` barrier.
    pub fn room_of_parts(
        &self,
        id: u32,
        object: &paragon_core::world::state::object::Object,
        place: &paragon_core::world::state::object::place::Place,
        area_valid: bool,
        model: Option<&paragon_core::world::state::object::model_state::ModelState>,
        creature: Option<&paragon_core::game::combat::CreatureData>,
    ) -> Option<i32> {
        use paragon_core::world::state::object::ObjectType;

        if !area_valid {
            return None;
        }
        let at = place.position;
        let mut kept = self.0.rooms.lock().ok()?;
        if let Some(&(was, room)) = kept.get(&id)
            && was == at
        {
            return Some(room);
        }
        let height = self.0.install.as_deref().map_or(0.0, |install| {
            let data = InstallData::new(install, None);
            let Some(model) = model else { return 0.0 };
            match object.kind {
                ObjectType::Creature => creature.and_then(|c| c.appearance_height).unwrap_or_else(|| {
                    let gender = paragon_core::world::creature::appearance::gender(creature);
                    paragon_core::world::area::apr_base_height(&data, model.appearance, gender)
                }),
                ObjectType::Placeable => {
                    let h = if crate::world::area::placeable_model(install, &object.resref).is_some() {
                        let table = paragon_core::tables::placeable_types::height(&data, model.appearance);
                        paragon_core::world::objects::placeables::model_top_height(table, None, place.position.z)
                    } else {
                        0.0
                    };
                    // Keep the room probe safely above the floor plane so floor-snapped decayed body
                    // bags (`gen_ip_bodybag`, empty `ModelName`) never miss the floor triangle by epsilon.
                    h.max(0.25)
                }
                _ => 0.0,
            }
        });
        let CoreVec3 { x, y, z } = at;
        let room = self.room_at([x, y, z + height]);
        kept.insert(id, (at, room));
        Some(room)
    }

    /// The room of a point (as [`Ground::room_of`] casts it for a creature), uncached: for a figure with no script
    /// object. `IAreaLayout::RoomAt` (0x005D1E00): the first hit of the ray (a placeable's shape skipped) whose room id
    /// the area's room list holds (`GetRoomById` 0x005CFAF0: the rooms, or a chunked area's chunks, its load made from
    /// the layout's list, whether or not a room's `.rml` was read), else the layout chunk (`GetLayoutChunk`
    /// 0x005CA100), whose id is [`paragon_core::world::rooms::LAYOUT_CHUNK`]. Always a room.
    pub fn room_at(&self, at: [f32; 3]) -> i32 {
        use paragon_core::world::rooms::LAYOUT_CHUNK;

        if self.0.room_masks.is_empty() {
            return LAYOUT_CHUNK;
        }
        let Ok(collision) = self.0.collision.read() else {
            return LAYOUT_CHUNK;
        };
        let Some(nearest) = collision.room_at(at) else {
            return LAYOUT_CHUNK;
        };
        let known = |room| self.0.room_masks.contains_key(&room);
        if known(nearest) {
            return nearest;
        }
        paragon_core::world::rooms::room_from_hits(&collision.room_hits(at), &known)
    }

    /// Each room's `sees` and `connects` (rooms.rs).
    pub fn room_lists(&self) -> (&HashMap<i32, Vec<i32>>, &HashMap<i32, Vec<i32>>) {
        (&self.0.sees, &self.0.connects)
    }

    /// A chunked (terrain) area: every cell is in view (rooms.rs).
    pub fn chunked(&self) -> bool {
        self.0.chunked
    }

    /// The room test of the area query (0x00685B50): the second creature stands in the first's room or one it sees; the
    /// first in no room sees no one.
    ///
    /// The query tests the candidate's own bits (room +0x278) against the perceiver room's visible mask (+0x288)
    /// through 0x0067A3C0, and a candidate in no room (+0x41C null) never passes (0x00685B50). In a chunked (terrain)
    /// area every room is a terrain chunk whose masks are all ones, so any two creatures that each stand in a chunk
    /// pass (#240); a level whose list has no rooms has everyone in the layout chunk, whose masks are all ones too. The
    /// masks are the ones the load built ([`paragon_core::world::rooms::build_room_masks`]).
    pub fn views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        let Some(from) = self.room_of(world, a) else {
            return false;
        };
        let Some(to) = self.room_of(world, b) else { return false };
        self.seen_from(from).intersects(self.own_of(to))
    }

    /// A room's own mask (room +0x278, the half `CRoom::SeesRoom` 0x00A285D0 tests of the room seen), as the load built
    /// it ([`paragon_core::world::rooms::RoomMasks::of`]): none for a room the layout does not hold.
    pub fn own_of(&self, room: i32) -> paragon_core::world::rooms::RoomMask {
        RoomMasks::of(&self.0.room_masks, room).own
    }

    /// The rooms a room sees, as its mask holds them (room +0x288, the half `KDCreatureBranch::Set` 0x0067F960 keeps of
    /// what `KDCreatureBranch::GetNodeMasks` 0x0067E420 hands it, and the half a query of the creature tree is made
    /// with), as the load built it ([`paragon_core::world::rooms::RoomMasks::of`]).
    pub fn seen_from(&self, room: i32) -> paragon_core::world::rooms::RoomMask {
        RoomMasks::of(&self.0.room_masks, room).seen
    }

    /// [`Ground::seen_from`] a creature's room as it stands now
    /// ([`paragon_core::world::area::creature_tree::RoomsSeen`]); no room for a creature in none (`GetNodeMasks`
    /// 0x0067E499).
    pub fn rooms_seen(&self, world: &paragon_core::world::World, id: u32) -> paragon_core::world::rooms::RoomMask {
        self.room_of(world, id)
            .map_or_else(Default::default, |room| self.seen_from(room))
    }

    /// The room walk the newcomer scan asks of a hostile candidate (0x006B8540, at 0x006B88B5-0x006B88C8): where the
    /// perceiver's room number (room +0x14) differs from the candidate's (+0x150), 0x00687EC0(perceiver's room, the
    /// candidate's number) must pass ([`crate::world::rooms::room_test`], `blocked` saying the registered doors between
    /// two rooms all block sight), or the candidate is skipped (unless the party's tracking has it). True in a chunked
    /// area (a chunk's slot 0x54 is `mov al, 1`, 0x00722AE0) and in one room (a level whose list has no rooms has
    /// everyone in the layout chunk). A creature in no room is [`Ground::views`]' to refuse.
    pub fn walks(
        &self,
        world: &paragon_core::world::World,
        a: u32,
        b: u32,
        blocked: &dyn Fn(i32, i32) -> bool,
    ) -> bool {
        if self.0.chunked {
            return true;
        }
        let (Some(from), Some(to)) = (self.room_of(world, a), self.room_of(world, b)) else {
            return true;
        };
        let graph = crate::world::rooms::Graph {
            sees: &self.0.sees,
            connects: &self.0.connects,
        };
        from == to || crate::world::rooms::room_test(&graph, blocked, from, to)
    }
}

/// Each room's number and the rooms it sees and opens onto: the layout's room list (`<level>.arl`) gives each room's
/// number and its definition, whose EnvRoomVisibilityList and EnvRoomConnectivityList name rooms by those numbers
/// (core's level.h, `Room`).
pub(super) type RoomLists = (HashMap<i32, Vec<i32>>, HashMap<i32, Vec<i32>>);

/// The room files `EC::ChunkManager::LoadInteriorRooms` (0x005C8F90) reads: for each room of the layout's list, in
/// order, the file named by the room's name lowercased (`CResRef::FromWString` 0x00A2A2B0) with `.rml` after it
/// (0x005C9089), read by `CRoom::LoadRml` (0x005D3750, the room's slot 0xC at 0x005C90CE). A room whose file is
/// missing keeps its place in the layout: `LoadRml` answers false (0x005D3805) and the caller tests the room's load
/// state alone after the call (0x005C90D0), then stores the room (0x005C90F3). So the room has its own bit and lists
/// no room: here it has an index and no entry. The masks are built once every room is
/// made (`BuildRoomMasks` 0x005C87F0 at 0x005C9127), and a layout of no rooms builds none (0x005C9018).
///
/// Left: the room deleted where its load state (+0x264) is 3 (0x005C90D0-0x005C90FF). The constructor leaves 2
/// (0x005D36EB); 3 is stored by `CRoom::TakeInObjects` alone (0x005D2AC5), for a room with placements none of which
/// was placed, and that is called by `CRoom::Load` (0x005D2F00, three arguments) and `CRoom::Update` (0x005D2E60,
/// two) alone. Between the constructor and the test run the room's slot 8, called with no argument (0x005C8E0C) and
/// before the room has a placement, and `LoadRml`, which calls neither and writes no state: the state is never 3
/// there.
pub(super) fn room_visibility(install: &Index, layout: &paragon_assets::LevelLayout) -> RoomLists {
    let mut sees = HashMap::default();
    let mut connects = HashMap::default();
    for (id, file) in &layout.rooms {
        if let Ok(room) = install
            .read(&paragon_core::world::rooms::interior_room_file(file))
            .and_then(|bytes| paragon_assets::Room::parse(&bytes))
        {
            sees.insert(
                *id,
                room.sees().into_iter().filter_map(|n| i32::try_from(n).ok()).collect(),
            );
            connects.insert(
                *id,
                room.connects()
                    .into_iter()
                    .filter_map(|n| i32::try_from(n).ok())
                    .collect(),
            );
        }
    }
    (sees, connects)
}
