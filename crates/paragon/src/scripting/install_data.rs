//! The data the game's rules ask of their host (core's `paragon_core::world::game::Data`), as the running game answers
//! it. The install's files are paragon-data's reading (`paragon_data::install_data::InstallData`: the data tables, the
//! talk tables, the templates); [`InstallData`] here wraps that reader and adds what only the app holds: the level
//! being played (sight, the ground's height, the walk grid's free spots and safe locations), the
//! player's DragonAge.ini (ui/options.rs) and a projectile model's box, composed with Bevy's matrices.
//!
//! In the file's order: `InstallData`; the calls that give a rule the data with no script running (a save's restore, a
//! placeable's items, a body bag); the trait, first the install's answers handed on to paragon-data's reader, then the
//! running game's own; and the projectile model's box.

use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};
use paragon_core::world::World;
use paragon_core::world::game::Data;

/// Core's data for the running game: the install's files (`files`, paragon-data's reader) and, in the trait's own
/// methods below, the level being played.
pub(crate) struct InstallData<'a> {
    install: &'a paragon_assets::Index,
    files: paragon_data::install_data::InstallData<'a>,
}

/// Functions over the world with the install's data tables and no scripts: what the host's own work
/// (a save's restore) needs to ask the game's tables.
pub fn with_install_data<T>(
    world: &mut World,
    install: &paragon_assets::Index,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> T {
    let data = InstallData::new(install, None);
    let mut functions = paragon_core::scripting::delivery::functions(world);
    functions.game.tables = Some(&data);
    let answer = call(&mut functions);
    for line in functions.game.take_printed() {
        info!("script: {line}");
    }
    answer
}

/// A dead creature's lootable body bag ([`paragon_core::game::items::loot::lootable_body_bag`]) with the install's
/// state controllers.
pub(crate) fn lootable_body_bag(world: &World, install: &paragon_assets::Index, creature: u32) -> Option<u32> {
    let data = InstallData::new(install, None);
    paragon_core::game::items::loot::lootable_body_bag(world, &data, creature)
}

impl<'a> InstallData<'a> {
    /// The length and the width of a prj_base row's model (`CProjectile::LoadModel` 0x007E7390).
    fn projectile_box(&self, projectile: i32) -> Option<(f32, f32)> {
        let name = self
            .m2da_string(
                paragon_core::game::combat::ability::TABLE_PROJECTILES,
                "ModelName",
                projectile,
                "",
            )?
            .trim()
            .to_ascii_lowercase();
        let model = paragon_assets::Model::parse(&self.install.read(&format!("{name}.mmh")).ok()?).ok()?;
        let mut file = model.mesh_file().trim().to_ascii_lowercase();
        if !file.ends_with(".msh") {
            file.push_str(".msh");
        }
        let mesh = paragon_assets::Mesh::parse(&self.install.read(&file).ok()?).ok()?;
        let nodes = model.nodes();
        let bounds = |chunk: &str| {
            let c = (0..mesh.chunk_count()).find(|&c| mesh.chunk_name(c).eq_ignore_ascii_case(chunk))?;
            mesh.bounds(c)
        };
        Some((model_length(&nodes, bounds), model_width(&nodes, bounds)))
    }

    pub(crate) fn new(
        install: &'a paragon_assets::Index,
        talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    ) -> Self {
        Self {
            install,
            files: paragon_data::install_data::InstallData::new(install, talks.map(std::ops::Deref::deref)),
        }
    }

    /// The data of the install a world holds (`crate::world::level::Install::of`), none before it is read; core's
    /// rules take it through [`as_data`].
    pub(crate) fn of(install: Option<&'a paragon_assets::Index>) -> Option<Self> {
        install.map(|install| Self::new(install, None))
    }
}

/// An install's data where there is one ([`InstallData::of`]), as core's rules take it.
pub(crate) fn as_data<'d>(data: Option<&'d InstallData<'_>>) -> Option<&'d dyn Data> {
    data.map(|d| d as &dyn Data)
}

impl paragon_core::world::game::Data for InstallData<'_> {
    // -- The install's files: paragon-data's answers, handed on. Every method its `InstallData` answers is handed on
    // here; one it gains is added here too, else the running game gives the trait's default for it.

    fn list_scripts(&self) -> Vec<(i32, String, String)> {
        self.files.list_scripts()
    }

    fn animation_length(&self, appearance: i32, gender: i32, row: i32) -> Option<f32> {
        self.files.animation_length(appearance, gender, row)
    }

    fn visual_clip_seconds(&self, row: i32) -> Option<paragon_core::rendering::visual_effect::phases::ClipLengths> {
        self.files.visual_clip_seconds(row)
    }

    fn clip_loops(
        &self,
        trees: &paragon_core::animation::trees::TreeSet,
        row: i32,
    ) -> paragon_core::animation::ClipNodeLoops {
        self.files.clip_loops(trees, row)
    }

    fn model_takes_appearance(&self, first: i32, new: i32) -> Option<bool> {
        self.files.model_takes_appearance(first, new)
    }

    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        self.files.placeable_state(appearance, state)
    }

    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        self.files.placeable_state_count(appearance)
    }

    fn walk_patch(
        &self,
        appearance: i32,
        state: i32,
    ) -> Option<paragon_core::ai::pathfinding::placeable_patch::WalkPatch> {
        self.files.walk_patch(appearance, state)
    }

    fn placeable_groups_mask(&self, appearance: i32) -> Option<u32> {
        self.files.placeable_groups_mask(appearance)
    }

    fn placeable_transition(
        &self,
        appearance: i32,
        from: i32,
        to: i32,
    ) -> Option<paragon_core::world::game::PlaceableTransition> {
        self.files.placeable_transition(appearance, from, to)
    }

    fn use_points(&self, appearance: i32) -> Vec<CoreVec3> {
        self.files.use_points(appearance)
    }

    fn addin_whole(&self, uid: &str) -> bool {
        self.files.addin_whole(uid)
    }

    fn addin_count(&self) -> usize {
        self.files.addin_count()
    }

    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        self.files.decay_behaviour(appearance)
    }

    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.files.m2da_int(table, column, row, file)
    }

    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.files.m2da_float(table, column, row, file)
    }

    fn m2da_string(&self, table: i32, column: &str, row: i32, file: &str) -> Option<String> {
        self.files.m2da_string(table, column, row, file)
    }

    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        self.files.projectile_model_loads(projectile)
    }

    fn string(&self, id: i32) -> Option<String> {
        self.files.string(id)
    }

    fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
        self.files.m2da_rows(table, file)
    }

    fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
        self.files.m2da_row_id(table, index, file)
    }

    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        self.files.m2da_int_hashed(table, column_hash, row)
    }

    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        self.files.m2da_float_hashed(table, column_hash, row)
    }

    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        self.files.m2da_string_hashed(table, column_hash, row)
    }

    fn m2da_columns(&self, table: i32) -> Option<i32> {
        self.files.m2da_columns(table)
    }

    fn conversation_opens(&self, name: &str) -> bool {
        self.files.conversation_opens(name)
    }

    fn object_template(&self, resref: &str) -> Option<paragon_core::world::game::ObjectTemplate> {
        self.files.object_template(resref)
    }

    fn with_template_fields(
        &self,
        resref: &str,
        read: &mut dyn FnMut(&dyn paragon_core::world::state::record::Source),
    ) -> bool {
        self.files.with_template_fields(resref, read)
    }

    fn store_template(&self, resref: &str) -> Option<paragon_core::game::store::StoreTemplate> {
        self.files.store_template(resref)
    }

    fn item_template(&self, resref: &str) -> Option<paragon_core::game::items::ItemTemplate> {
        self.files.item_template(resref)
    }

    fn creature_items(&self, resref: &str) -> Option<paragon_core::game::items::TemplateItems> {
        self.files.creature_items(resref)
    }

    fn placeable_items(&self, resref: &str) -> Vec<paragon_core::game::items::TemplateItem> {
        self.files.placeable_items(resref)
    }

    // -- The running game's own: the player's settings, the level being played, a projectile model's box.

    fn ini_value(&self, section: &str, key: &str) -> Option<String> {
        crate::ui::options::game_ini_value(section, key)
    }

    fn line_of_sight(&self, from: CoreVec3, to: CoreVec3) -> Option<bool> {
        crate::movement::ground::current().map(|g| g.line_of_sight(from.to_array(), to.to_array()))
    }

    fn attack_line_of_sight(
        &self,
        from: CoreVec3,
        to: CoreVec3,
        ignore: u32,
        end: CoreVec3,
        mask: u32,
    ) -> Option<bool> {
        crate::movement::ground::current()
            .map(|g| g.attack_sight(from.to_array(), to.to_array(), ignore, end.to_array(), mask))
    }

    fn room_views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> Option<bool> {
        crate::movement::ground::walk_scene().map(|g| g.views(world, a, b))
    }

    fn rooms_seen(&self, world: &paragon_core::world::World, id: u32) -> Option<paragon_core::world::rooms::RoomMask> {
        crate::movement::ground::walk_scene().map(|g| g.rooms_seen(world, id))
    }

    fn ground_height(&self, at: CoreVec3) -> Option<f32> {
        crate::movement::ground::walk_scene().map(|g| g.height(at.to_array()))
    }

    fn free_formation_spot(&self, spot: CoreVec3, toward: CoreVec3) -> Option<CoreVec3> {
        // `SlotLocation`'s cleanup as the follow makes it: `IsFree` (`CircleClear`, CALL 0x00A46FC0 at 0x00A62AD4) then
        // `NearestFree`.
        crate::movement::walk::current().and_then(|grid| crate::movement::follow::free_toward(&grid, spot, toward)) // CALL 0x0073E7F0 at 0x00760703
    }

    fn walk_straight(
        &self,
        from: CoreVec3,
        to: CoreVec3,
        mover: paragon_core::ai::pathfinding::area_grids::PathfinderMover,
    ) -> Option<bool> {
        // `MovementPath::Direct(1, 1)` (0x00A626F0 over `CanWalkStraight` 0x00A46710): both flags set.
        crate::movement::walk::current().map(|grid| grid.straight_walk(from, to, mover.size, mover.class, true, true))
    }

    fn safe_search_beyond(
        &self,
        at: CoreVec3,
        min_radius: f32,
        max_radius: f32,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<paragon_core::world::placement::SafeSearch> {
        // `PartyFollow::SlotLocation`'s call (0x007607CD): reachable 1, snap 0; the radius the probe's.
        let ask = paragon_core::ai::pathfinding::placement::SafeLocationAsk {
            min_radius,
            max_radius,
            reachable: true,
            snap: false,
        };
        crate::movement::walk::current()
            .map(|grid| crate::movement::walk::safe_location::get_safe_location(&grid, at.to_array(), ask, probe))
    }

    fn safe_location(
        &self,
        at: CoreVec3,
        max_radius: f32,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<Option<CoreVec3>> {
        match self.safe_search(at, max_radius, probe)? {
            paragon_core::world::placement::SafeSearch::Found(spot) => Some(Some(spot)),
            paragon_core::world::placement::SafeSearch::Stopped(_)
            | paragon_core::world::placement::SafeSearch::Nothing => Some(None),
        }
    }

    fn safe_search(
        &self,
        at: CoreVec3,
        max_radius: f32,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<paragon_core::world::placement::SafeSearch> {
        // Reachable 1: the callers through here are a safe SetPosition, a jump and GETSAFELOCATION.
        let ask = paragon_core::ai::pathfinding::placement::SafeLocationAsk {
            min_radius: 0.0,
            max_radius,
            reachable: true,
            snap: true,
        };
        crate::movement::walk::current()
            .map(|grid| crate::movement::walk::safe_location::get_safe_location(&grid, at.to_array(), ask, probe))
    }

    fn snap_location(
        &self,
        at: CoreVec3,
        max_radius: f32,
        toward: Option<CoreVec2>,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<Option<CoreVec3>> {
        crate::movement::walk::current().map(|grid| {
            crate::movement::walk::safe_location::safe_spot(
                &grid,
                at.to_array(),
                max_radius,
                false,
                toward.glam(),
                probe,
            )
            .map(CoreVec3::from_array)
        })
    }

    fn location_safe(&self, at: CoreVec3, probe: &paragon_core::world::placement::SafeProbe) -> Option<bool> {
        crate::movement::walk::current()
            .map(|grid| crate::movement::walk::safe_location::is_location_safe(&grid, at.to_array(), probe))
    }

    fn capsule_overlaps(&self, feet: CoreVec3, radius: f32, height: f32, above: f32) -> Option<bool> {
        crate::movement::ground::walk_scene().map(|g| g.overlaps_capsule(feet.to_array(), radius, height, above))
    }

    fn controller_extents_overlap(&self, feet: CoreVec3, radius: f32, height: f32, above: f32) -> Option<bool> {
        crate::movement::ground::walk_scene()
            .map(|g| g.controller_extents_overlap(feet.to_array(), radius, height, above))
    }

    fn controllers_overlap(
        &self,
        a: paragon_core::world::placement::Placed,
        b: paragon_core::world::placement::Placed,
    ) -> Option<bool> {
        Some(crate::movement::ground::controller_geometry(a).overlaps(crate::movement::ground::controller_geometry(b)))
    }

    /// `CProjectile::LoadModel` (0x007E7390) keeps the model's bounding box's length (+0x46C) and width (+0x470), for a
    /// projectile a script fires as for an arrow: both are `CProjectile`s of a prj_base row, and `UpdateFlying`
    /// (0x007E9170) stops either by `ComputeStuckPosition` (0x007E6A80). See [`model_length`] for the box.
    fn projectile_length(&self, projectile: i32) -> Option<f32> {
        self.projectile_box(projectile).map(|(length, _)| length)
    }

    /// The model's width (+0x470, 0x007E7633), see [`model_width`].
    fn projectile_width(&self, projectile: i32) -> Option<f32> {
        self.projectile_box(projectile).map(|(_, width)| width)
    }
}

/// A projectile model's length, what `CProjectile::LoadModel` (0x007E7390) keeps at +0x46C: the distance between two
/// corners of the model's bounding box that differ along Y (`Object::GetWorldBoundingBoxCorners`, 0x00543010, the
/// object's slot 0xB0: corner 0 the box's most, corner 1 its x most, y least, z most), so the box's extent along Y, the
/// axis a projectile flies along, at the object's scale of 1. The box is `Object::ComputeBoundsFromMeshNodes`
/// (0x00549140, cached by `Object::GetBounds` 0x00549B80): the union over the mesh nodes of each chunk's stored box
/// (`MeshChunk::GetBounds` 0x0057E640, the file's, not the vertices') moved by the node's place (the translation of its
/// composed transform, the object's own taken off; not its rotation or scale), and of a model with no mesh node that
/// has a box, zero (the out-parameters' initial 0). `bounds_of` gives a chunk's box by its name. The corners read the
/// object's cached box (+0x13C min, +0x14C max) without computing it (`GetWorldBoundingBoxCorners` 0x00543010); the
/// cache holds the constructor's empty box (0x0054FB5F) until `GetBounds` (0x00549B80, its only writer, 0x00549C0C)
/// runs, and its only caller is the shadow casters' cull (`CShadowCasterCuller::TestObject` 0x00A24E57, slot 0x14 of
/// the object's second vtable). INFERRED (#169): that the cache is filled when `LoadModel` reads it (the arrow's
/// measured stop depth, 0.68 to 0.46 m, says it is: a model copied from one the cull has measured would carry its box)
/// and the object's orientation at that moment is the identity (a projectile is placed before it turns).
fn model_length(nodes: &[paragon_assets::Node], bounds_of: impl Fn(&str) -> Option<([f32; 3], [f32; 3])>) -> f32 {
    model_extent(nodes, bounds_of, LENGTH_AXIS)
}

/// A projectile model's width, what `CProjectile::LoadModel` keeps at +0x470 (0x007E7633): the distance between corner
/// 1 and corner 2 of the same box (`GetWorldBoundingBoxCorners` 0x00543010: corner 1 the box's x most, y least, z most,
/// corner 2 its x least, y least, z most), the box's extent along X, across the flight. See [`model_length`] for the
/// box.
fn model_width(nodes: &[paragon_assets::Node], bounds_of: impl Fn(&str) -> Option<([f32; 3], [f32; 3])>) -> f32 {
    model_extent(nodes, bounds_of, WIDTH_AXIS)
}

/// The axes of `LoadModel`'s two box differences: the length's corners (0 and 1) differ in y, the width's (1 and 2) in
/// x.
const LENGTH_AXIS: usize = 1;
const WIDTH_AXIS: usize = 0;

fn model_extent(
    nodes: &[paragon_assets::Node],
    bounds_of: impl Fn(&str) -> Option<([f32; 3], [f32; 3])>,
    axis: usize,
) -> f32 {
    let mut places: Vec<Mat4> = Vec::with_capacity(nodes.len());
    let mut boxes: Vec<paragon_core::rendering::scene_object::NodeBox> = Vec::new();
    for node in nodes {
        let local = Mat4::from_scale_rotation_translation(
            Vec3::splat(node.scale),
            Quat::from_xyzw(node.rotation[0], node.rotation[1], node.rotation[2], node.rotation[3]).normalize(),
            Vec3::from_array(node.translation),
        );
        let place = node
            .parent
            .and_then(|p| places.get(p).copied())
            .unwrap_or(Mat4::IDENTITY)
            * local;
        places.push(place);
        // Only a mesh node takes part (its slot 0x1C answers 1, 0x0054927D); one with no box is passed over.
        if let Some(mesh) = node.mesh.as_ref() {
            boxes.push(paragon_core::rendering::scene_object::NodeBox {
                bounds: bounds_of(&mesh.chunk)
                    .map(|(low, high)| (CoreVec3::from_array(low), CoreVec3::from_array(high))),
                world_translation: place.w_axis.truncate().core(),
            });
        }
    }
    // The model's own frame: the object's place is its origin.
    let (low, high) = paragon_core::rendering::scene_object::bounds_from_mesh_nodes(CoreVec3::ZERO, &boxes);
    high.to_array()[axis] - low.to_array()[axis]
}

#[cfg(test)]
mod model_length_tests {
    use super::{model_length, model_width};

    fn node(parent: Option<usize>, at: [f32; 3], chunk: Option<&str>) -> paragon_assets::Node {
        paragon_assets::Node {
            name: String::new(),
            kind: String::new(),
            parent,
            translation: at,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone: None,
            mesh: chunk.map(|c| paragon_assets::MeshRef {
                chunk: c.to_owned(),
                material: String::new(),
                part: String::new(),
                bones_used: Vec::new(),
                cut_away: false,
                use_variation_tint: false,
                casts_shadow: false,
            }),
            trail: None,
        }
    }

    /// An arrow embeds by a part of what `LoadModel` keeps as its length (`ComputeStuckPosition` 0x007E6A80), the box
    /// of its chunks along the way it flies (Y): the chunk's stored box, wherever its vertices lie in it, and a mesh
    /// node moved off its parent's origin moves its box. A node that draws nothing adds nothing; a model with no box is
    /// 0.
    #[test]
    fn a_projectiles_length_is_its_boxs_extent_along_y() {
        let shaft = ([-0.02, -0.5, -0.02], [0.02, 0.4, 0.02]);
        let head = ([-0.05, -0.1, -0.05], [0.05, 0.1, 0.05]);
        let boxes = |c: &str| match c {
            "shaft" => Some(shaft),
            "head" => Some(head),
            _ => None,
        };
        let one = [node(None, [0.0; 3], Some("shaft"))];
        assert!((model_length(&one, boxes) - 0.9).abs() < 1e-6);
        // A head 0.6 along from the shaft's node reaches past the shaft's end: the union, from -0.5 to 0.7.
        let two = [
            node(None, [0.0; 3], Some("shaft")),
            node(Some(0), [0.0, 0.6, 0.0], Some("head")),
            node(Some(0), [0.0, 9.0, 0.0], None),
        ];
        assert!((model_length(&two, boxes) - 1.2).abs() < 1e-6);
        assert_eq!(model_length(&[node(None, [0.0; 3], Some("unknown"))], boxes), 0.0);
        assert_eq!(model_length(&[], boxes), 0.0);
    }

    /// Fixture: a shaft chunk's stored box, low and high corners.
    const SHAFT: ([f32; 3], [f32; 3]) = ([-0.02, -0.5, -0.02], [0.02, 0.4, 0.02]);
    /// Fixture: a fin chunk's stored box.
    const FIN: ([f32; 3], [f32; 3]) = ([-0.3, -0.1, -0.05], [0.3, 0.1, 0.05]);
    /// Fixture: how far out along x the fin's node sits, m.
    const FIN_OUT: f32 = 0.5;
    /// Fixture: the tolerance of the sums compared, m.
    const EPSILON: f32 = 1e-6;

    /// `LoadModel` (0x007E7390) keeps the distance of corners 1 and 2 of the same box at +0x470 (0x007E7633): corner 1
    /// the box's x most, corner 2 its x least, both y least and z most (`GetWorldBoundingBoxCorners` 0x00543010), so
    /// its extent along X, moved by a node's place as the length is.
    #[test]
    fn a_projectiles_width_is_its_boxs_extent_along_x() {
        let (shaft, fin) = (SHAFT, FIN);
        let boxes = |c: &str| match c {
            "shaft" => Some(shaft),
            "fin" => Some(fin),
            _ => None,
        };
        let one = [node(None, [0.0; 3], Some("shaft"))];
        assert!((model_width(&one, boxes) - (SHAFT.1[0] - SHAFT.0[0])).abs() < EPSILON);
        // A fin out along x from the shaft's node: the union, from the shaft's low edge to the fin's high edge moved
        // out.
        let two = [
            node(None, [0.0; 3], Some("shaft")),
            node(Some(0), [FIN_OUT, 0.0, 0.0], Some("fin")),
        ];
        assert!((model_width(&two, boxes) - (FIN.1[0] + FIN_OUT - SHAFT.0[0])).abs() < EPSILON);
        assert_eq!(model_width(&[], boxes), 0.0);
    }
}

#[cfg(test)]
mod death_loot_tests {
    use super::InstallData;

    /// The install's own values the fight rules read (skipped where there is no install): the difficulty table's
    /// bonuses for the party (Normal +5 attack and defence, applied to CREATURE_RANK_PLAYER alone: core_difficulty_h),
    /// and the clips the engine's animation lengths give (DAOLib COMBAT.md, "An instant effect with an animation
    /// becomes temporary"; PARTY.md, "Activating with an animation queues a Wait").
    #[test]
    fn the_installs_difficulty_and_animation_lengths() {
        use paragon_core::world::game::Data as _;
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let data = InstallData::new(&index, None);
        assert_eq!(data.m2da_float(211, "DefenseBonus", 1, ""), Some(5.0));
        assert_eq!(data.m2da_float(211, "AttackBonus", 1, ""), Some(5.0));
        // The Harrowing's demon (apr_base 27) appears over 4.1667 s (row 648); a male human's knockdown clip is 1.367
        // s.
        let appear = data.animation_length(27, 1, 648).expect("the demon's appear clip");
        assert!((appear - 4.1667).abs() < 0.01, "{appear}");
        let fall = data.animation_length(1, 1, 148).expect("a human's knockdown clip");
        assert!((fall - 1.367).abs() < 0.01, "{fall}");
        // The Harrowing's rage demon is knocked down for 1.166 s in the original (Eluvian, ability 90019): its own
        // tree's clip.
        let demon_fall = data.animation_length(27, 1, 148).expect("the demon's knockdown clip");
        assert!((demon_fall - 7.0 / 6.0).abs() < 0.01, "{demon_fall}");
        // The Harrowing bear's Rage (CastAnim 2023): its cast impact is the clip's event (1.25 s in Eluvian).
        let file = index.anim_clip(9, 1, 2023).expect("the bear's rage file");
        let impact =
            crate::scripting::abilities::cast_events(&index, &file)[0].expect("the rage clip's cast impact event");
        assert!((impact - 1.25).abs() < 0.1, "{impact}");
    }

    /// The arrow's embedding in vanilla was measured at 0.6845 m (roll 0) to 0.4584 m (roll 99): 0.75 and 0.5 of a
    /// model length of 0.9126 m, the box of its chunks along Y (`LoadModel` 0x007E7390). The value is the point.
    #[test]
    fn the_arrows_length_is_what_vanilla_embeds_it_by() {
        use paragon_core::world::game::Data as _;
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let arrow = InstallData::new(&index, None)
            .projectile_length(1)
            .expect("prj_base row 1's model");
        assert!((arrow - 0.9126).abs() < 1e-3, "{arrow}");
    }
}
