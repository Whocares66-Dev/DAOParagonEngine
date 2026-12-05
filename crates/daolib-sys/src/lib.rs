//! DAOLib's core (the game's file formats, read in C++ by lib-agent's
//! `src/dao/core`) through Paragon's C ABI shim, `native/daolib_shim.h`.
//!
//! [`ffi`] is the shim as declared there; the rest are owning wrappers, one per
//! handle, freed on drop. The core's types never cross: each wrapper copies what
//! it gives out into Rust values.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;

mod collision;
mod geometry;
pub use geometry::Geometry;
mod video;
pub use video::{Decoded, Video, VideoInfo};
pub mod player_profile;
pub mod profile;
pub mod save;
pub use collision::{Collision, ControllerMove, ControllerMoved, Hit, SweepHit, TreeActor, TreeObject};
mod sound;
pub use sound::{
    AreaSound, Codec, Fev, FevDefinition, FevEntry, FevEnvelope, FevEvent, FevGroupProperty, FevInstance, FevLayer,
    FevParameter, FevPropertyValue, FevReverb, Fsb, FsbSample, MusicRegion,
};
mod face;
pub use face::{Face, FaceActor, FaceBone, FaceSet};
mod gad;
pub use gad::Gad;
pub use player_profile::{Profile, ProfileAchievement};
mod frame_effect;
pub use frame_effect::{
    BindSubject, Event as FrameEffectEvent, Filter as FrameEffectFilter, FrameEffectFile,
    Instruction as FrameEffectInstruction, Resource as FrameEffectResource, ResourceKind as FrameEffectResourceKind,
    Stage as FrameEffectStage, read_frame_effects,
};
mod effect;
pub use effect::{
    AgeKey, Attachment, ClipEvent, Effect, EffectExport, EffectItem, EffectLight, EffectRow, Emitter, RemoteMaterial,
    SpawnVolume, Splat, clip_events, load_row,
};
mod physics;
pub use physics::{PhysicsShape, ShapeKind, physics_object_get_groups_mask, physics_shapes};

/// The shim's functions, as `native/daolib_shim.h` declares them.
pub mod ffi {
    use std::ffi::c_char;

    #[repr(C)]
    pub struct Opaque {
        _private: [u8; 0],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_ffx_effect_info {
        pub id: *const c_char,
        pub layer: i32,
        pub min_lod: i32,
        pub cinematics: i32,
        pub available: i32,
        pub resources: u32,
        pub requirements: u32,
        pub stages: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_ffx_instruction_info {
        pub kind: i32,
        pub name: *const c_char,
        pub other: *const c_char,
        pub value: f32,
        pub number: i32,
        pub flag: i32,
        pub viewport: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_node {
        pub parent: i32,
        pub translation: [f32; 3],
        pub rotation: [f32; 4],
        pub scale: f32,
        pub bone: i32,
        pub has_mesh: i32,
        pub has_trail: i32,
        pub trail_segment_length: f32,
        pub trail_duration: f32,
        pub trail_use_variation_tint: i32,
        pub cut_away: i32,
        pub use_variation_tint: i32,
        pub casts_shadow: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_cloth_attachment {
        pub type_: u32,
        pub vertex: u32,
        pub two_way: u8,
        pub tearable: u8,
        pub has_local_position: u8,
        pub local_position: [f32; 3],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_cloth {
        pub thickness: f32,
        pub density: f32,
        pub bending_stiffness: f32,
        pub stretching_stiffness: f32,
        pub damping: f32,
        pub friction: f32,
        pub pressure: f32,
        pub tear_factor: f32,
        pub collision_response: f32,
        pub attachment_response: f32,
        pub attachment_tear_factor: f32,
        pub solver_iterations: u32,
        pub external_acceleration: [f32; 3],
        pub wake_up_counter: f32,
        pub sleep_linear_velocity: f32,
        pub flags: u32,
        pub vertex_count: u32,
        pub index_count: u32,
        pub attachment_count: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_placed {
        pub at: [f32; 3],
        pub turn: [f32; 4],
        pub scale: f32,
        pub part_count: u32,
        pub cut_away_override: u8,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_placed_tree {
        pub at: [f32; 3],
        pub turn: [f32; 4],
        pub scale: f32,
        pub tree: i32,
        pub tint: [f32; 4],
        pub draw_distance: i32,
    }

    /// A struct of a GFF4 file walked struct by struct (`dl_g4s`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_g4s {
        pub gff: *const Gff4,
        pub index: u64,
        pub at: u64,
    }

    pub type Index = Opaque;
    pub type Bytes = Opaque;
    pub type Mesh = Opaque;
    pub type Model = Opaque;
    pub type Room = Opaque;
    pub type RoomAnimTree = Opaque;
    pub type Mao = Opaque;
    pub type Image = Opaque;
    pub type Layout = Opaque;
    pub type Stage = Opaque;

    #[repr(C)]
    pub struct dl_stage_place {
        pub tag: *const c_char,
        pub position: [f32; 3],
        pub orientation: [f32; 4],
        pub default_camera: *const c_char,
    }

    #[repr(C)]
    pub struct dl_stage_camera {
        pub tag: *const c_char,
        pub position: [f32; 3],
        pub orientation: [f32; 4],
        pub fov: f32,
        pub looking_from: *const c_char,
        pub looking_at: *const c_char,
        pub looking_at_second: *const c_char,
        pub looking_at_type: u8,
    }
    pub type Materials = Opaque;
    pub type Pass = Opaque;
    pub type Semantics = Opaque;
    pub type ResourceExists = unsafe extern "C" fn(user: *mut std::ffi::c_void, resource: *const c_char) -> i32;
    pub type Level = Opaque;
    pub type Gff4 = Opaque;
    pub type Gff4Editor = Opaque;
    pub type Grid = Opaque;
    pub type Clip = Opaque;
    pub type Gad = Opaque;
    pub type Profile = Opaque;
    pub type Ffx = Opaque;
    pub type FaceSet = Opaque;
    pub type FaceActor = Opaque;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_face_bone {
        pub position: [f32; 3],
        pub rotation: [f32; 4],
        pub scale: [f32; 3],
        pub rotation_delta: [f32; 4],
        pub node_rotation: [f32; 4],
        pub position_delta: [f32; 3],
    }
    pub type Gff3 = Opaque;
    pub type Template = Opaque;
    pub type Area = Opaque;
    pub type Character = Opaque;
    pub type Cube = Opaque;
    pub type Ncs = Opaque;
    pub type Campaign = Opaque;
    pub type Conversation = Opaque;
    pub type Talk = Opaque;
    pub type Strings = Opaque;
    pub type Cutscene = Opaque;
    pub type WalkPatches = Opaque;

    #[repr(C)]
    pub struct PlotCheck {
        pub plot: *const c_char,
        pub flag: i32,
        pub test: u8,
        pub script: *const c_char,
        pub parameter: i32,
    }

    #[repr(C)]
    pub struct CutsceneActor {
        pub name: *const c_char,
        pub id: u32,
        pub model: *const c_char,
        pub creature: *const c_char,
        pub mapping_tag: *const c_char,
        pub camera_target: i32,
        pub pose: i32,
        pub origin_position: [f32; 3],
        pub origin_orientation: [f32; 4],
        pub final_position: [f32; 3],
        pub final_orientation: [f32; 4],
        pub master: u8,
        pub scale: f32,
        pub actions: u32,
        pub inventory: u8,
        pub pose_humanoid: u8,
        pub ambient_anim: i32,
        pub crust_parent: i32,
        pub transition_delay: f32,
        pub previous_pose: i32,
        pub lod: i32,
        pub pose_speed: f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct dl_curve_vertex {
        pub time: f32,
        pub value: f32,
        pub kind: u8,
        pub control1: [f32; 2],
        pub control2: [f32; 2],
    }

    #[repr(C)]
    pub struct CutsceneAction {
        pub kind: *const c_char,
        pub kind_type: u8,
        pub start: f32,
        pub stop: f32,
        pub category: u8,
        pub curves: u32,
        pub animation: *const c_char,
        pub speed: f32,
        pub start_offset: f32,
        pub text: u32,
        pub vo_bank: *const c_char,
        pub no_vo_in_game: u8,
        pub fa_head_move: u8,
        pub sound: *const c_char,
        pub actor: i32,
        pub node: i32,
        pub tag: *const c_char,
        pub look_at: *const c_char,
        pub visible: u8,
        pub draw_main: u8,
        pub draw_off: u8,
        pub effect: *const c_char,
        pub movie: *const c_char,
        pub stage_camera_default: u8,
        pub stage_camera_henchman: u8,
        pub look_speed: f32,
        pub realign_start: u8,
        pub realign_continue: u8,
        pub shake_type: u8,
        pub shake_noise_type: u8,
        pub shake_correlated: u8,
        pub shake_seed: u32,
        pub shake_frequency: f32,
        pub shake_roughness: f32,
        pub shake_ramp_in: f32,
        pub shake_ramp_out: f32,
        pub link_is_target_crust: u8,
        pub link_use_offset: u8,
        pub cloth_physics: u8,
        pub gore: f32,
        pub has_fog: u8,
        pub fog_enabled: u8,
        pub fog_color: [f32; 3],
        pub fog_intensity: f32,
        pub fog_cap: f32,
        pub fog_zenith: f32,
        pub play_gad: u8,
        pub blend_gad: u8,
        pub extend_gad: u8,
        pub apply_future_gads: u8,
        pub link_to_movement: f32,
    }

    pub type Ldf = Opaque;
    pub type Plot = Opaque;

    #[repr(C)]
    pub struct CharacterFields {
        pub appearance: i32,
        pub gender: i32,
        pub head_morph: *const c_char,
        pub hair_color: i32,
        pub skin_tint: i32,
        pub eyes_color: i32,
        pub body_tint: i32,
        pub body_tint_mask: i32,
        pub tattoo_tint: i32,
        pub tattoo: i32,
        pub head_rows: [u8; 6],
        pub equipment_count: u32,
        pub slots: *const i32,
        pub items: *const *const c_char,
        pub looks: *const ItemLook,
    }

    /// `dl_item_look`.
    #[repr(C)]
    pub struct ItemLook {
        pub base_item: i32,
        pub variation: i32,
        pub material: i32,
        pub heraldry: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct NcsInstruction {
        pub offset: u32,
        pub opcode: u8,
        pub kind: u8,
        pub length: u32,
        pub value: i32,
        pub second: i32,
        pub third: i32,
        pub real: f32,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_area_object {
        pub at: [f32; 3],
        pub turn: [f32; 4],
        pub active: i32,
        pub importance: i32,
    }

    /// `dl_area_object_reactions` (daolib_shim.h's DL_AREA_REACTION_*); its strings are null where absent, so its
    /// `Default` is written out.
    #[repr(C)]
    pub struct dl_area_object_reactions {
        pub present: u32,
        pub last_hostile_actor: u32,
        pub group_overridden: i32,
        pub group_force_hostile: i32,
        pub listener_count: u32,
        pub is_destroyable: i32,
        pub plot: i32,
        pub immortal: i32,
        pub group_id: u32,
        pub ai_level: i32,
        pub enabled_event_count: u32,
        pub event_script: *const c_char,
        pub conversation: *const c_char,
    }

    impl Default for dl_area_object_reactions {
        fn default() -> Self {
            Self {
                present: 0,
                last_hostile_actor: 0,
                group_overridden: 0,
                group_force_hostile: 0,
                listener_count: 0,
                is_destroyable: 0,
                plot: 0,
                immortal: 0,
                group_id: 0,
                ai_level: 0,
                enabled_event_count: 0,
                event_script: std::ptr::null(),
                conversation: std::ptr::null(),
            }
        }
    }

    /// A creature's or placeable's own fields over its template's, with a bit of `present` for each the instance has
    /// (daolib_shim.h's DL_AREA_FIELD_*).
    #[repr(C)]
    #[derive(Default)]
    pub struct dl_area_instance_fields {
        pub present: u32,
        pub treasure_category: i32,
        pub pick_lock: i32,
        pub trap_detection: i32,
        pub trap_disarm: i32,
        pub is_selectable: i32,
        pub trackable: i32,
        pub interact_radius: f32,
        pub team: i32,
        pub rank: i32,
        pub useable: i32,
    }
    pub type Morph = Opaque;
    pub type HeadPreset = Opaque;
    pub type TableRow = Opaque;

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_area_grade {
        pub curve: [c_char; 64],
        pub brightness: f32,
        pub contrast: f32,
        pub hue: f32,
        pub saturation: f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_lamp {
        pub at: [f32; 3],
        pub colour: [f32; 3],
        pub radius: f32,
        pub variation: f32,
        pub period: f32,
        pub period_delta: f32,
        pub is_static: i32,
        pub affect_domain: i32,
        pub can_be_occluded: i32,
        pub version: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_probe {
        pub at: [f32; 3],
        pub irradiance: [f32; 48],
    }

    unsafe extern "C" {
        pub fn dl_last_error() -> *const c_char;
        pub fn dl_selftest_read_error() -> i32;

        pub fn dl_index_build(game: *const c_char, documents: *const c_char, cache: *const c_char) -> *mut Index;
        pub fn dl_index_build_copies(
            game: *const c_char,
            documents: *const c_char,
            cache: *const c_char,
            copies: *const c_char,
        ) -> *mut Index;
        pub fn dl_index_build_quality(
            game: *const c_char,
            documents: *const c_char,
            cache: *const c_char,
            copies: *const c_char,
            textures: *const c_char,
        ) -> *mut Index;
        pub fn dl_index_build_options(
            game: *const c_char,
            documents: *const c_char,
            cache: *const c_char,
            copies: *const c_char,
            textures: *const c_char,
            language: *const c_char,
            voice: *const c_char,
            campaign: *const c_char,
        ) -> *mut Index;
        pub fn dl_settled_languages(
            game: *const c_char,
            locale: *const c_char,
            voice: *const c_char,
            setup: *const c_char,
            locale_out: *mut *const c_char,
            voice_out: *mut *const c_char,
        );
        pub fn dl_setup_language() -> *const c_char;
        pub fn dl_index_whole(index: *const Index, uid: *const c_char) -> i32;
        pub fn dl_index_addin_count(index: *const Index) -> u32;
        pub fn dl_index_addin_name(index: *const Index, at: u32) -> *const c_char;
        pub fn dl_index_addin_title(index: *const Index, at: u32, locale: *const c_char) -> *const c_char;
        pub fn dl_documents_folder() -> *const c_char;
        pub fn dl_index_free(index: *mut Index);
        pub fn dl_index_resource_count(index: *const Index) -> usize;
        pub fn dl_index_resource_name(index: *const Index, at: usize) -> *const c_char;
        pub fn dl_index_read(index: *const Index, name: *const c_char) -> *mut Bytes;
        pub fn dl_index_read_shipped(index: *const Index, name: *const c_char) -> *mut Bytes;
        pub fn dl_index_file(index: *const Index, name: *const c_char, out: *mut c_char, capacity: usize) -> usize;
        pub fn dl_index_has(index: *const Index, name: *const c_char) -> i32;
        pub fn dl_bytes_data(bytes: *const Bytes) -> *const u8;
        pub fn dl_bytes_len(bytes: *const Bytes) -> usize;
        pub fn dl_bytes_free(bytes: *mut Bytes);

        pub fn dl_mesh_parse(data: *const u8, len: usize) -> *mut Mesh;
        pub fn dl_mesh_free(mesh: *mut Mesh);
        pub fn dl_mesh_chunk_count(mesh: *const Mesh) -> u32;
        pub fn dl_mesh_chunk_name(mesh: *const Mesh, chunk: u32) -> *const c_char;
        pub fn dl_mesh_chunk_vertex_count(mesh: *const Mesh, chunk: u32) -> u32;
        pub fn dl_mesh_chunk_index_count(mesh: *const Mesh, chunk: u32) -> u32;
        pub fn dl_mesh_chunk_floats(mesh: *const Mesh, chunk: u32, usage: u8, usage_index: u8, out: *mut f32) -> i32;
        pub fn dl_mesh_chunk_bounds(mesh: *const Mesh, chunk: u32, out: *mut f32) -> i32;
        pub fn dl_mesh_chunk_format(mesh: *const Mesh, chunk: u32, usage: u8, usage_index: u8) -> i32;
        pub fn dl_mesh_chunk_blend_indices(mesh: *const Mesh, chunk: u32, out: *mut i16) -> i32;
        pub fn dl_mesh_chunk_indices(mesh: *const Mesh, chunk: u32, out: *mut u32) -> i32;

        pub fn dl_model_parse(data: *const u8, len: usize) -> *mut Model;
        pub fn dl_model_free(model: *mut Model);
        pub fn dl_model_name(model: *const Model) -> *const c_char;
        pub fn dl_model_mesh_file(model: *const Model) -> *const c_char;
        pub fn dl_model_node_count(model: *const Model) -> u32;
        pub fn dl_model_node(model: *const Model, node: u32, out: *mut dl_node) -> i32;
        pub fn dl_model_node_name(model: *const Model, node: u32) -> *const c_char;
        pub fn dl_model_node_kind(model: *const Model, node: u32) -> *const c_char;
        pub fn dl_model_node_chunk(model: *const Model, node: u32) -> *const c_char;
        pub fn dl_model_node_material(model: *const Model, node: u32) -> *const c_char;
        pub fn dl_model_node_part(model: *const Model, node: u32) -> *const c_char;
        pub fn dl_model_node_bones_used(model: *const Model, node: u32, out: *mut *const i32) -> u32;
        pub fn dl_model_bone_count(model: *const Model) -> u32;
        pub fn dl_model_bone_node(model: *const Model, bone: u32) -> i32;
        pub fn dl_model_node_cloth(model: *const Model, node: u32, out: *mut dl_cloth) -> i32;
        pub fn dl_model_node_cloth_rest(
            model: *const Model,
            node: u32,
            positions: *mut f32,
            uvs: *mut f32,
            indices: *mut u32,
        ) -> i32;
        pub fn dl_model_node_cloth_attachment(model: *const Model, node: u32, at: u32, out: *mut u32) -> i32;
        pub fn dl_model_node_cloth_attachment_whole(
            model: *const Model,
            node: u32,
            at: u32,
            out: *mut dl_cloth_attachment,
        ) -> i32;
        pub fn dl_model_node_cloth_attachment_shape(
            model: *const Model,
            node: u32,
            at: u32,
            out: *mut c_char,
            capacity: u32,
        ) -> u32;
        pub fn dl_wind_cloth_read(bytes: *const u8, size: u32, out: *mut f32) -> i32;

        pub fn dl_room_parse(data: *const u8, len: usize) -> *mut Room;
        pub fn dl_room_free(room: *mut Room);
        pub fn dl_room_transform(room: *const Room, at: *mut f32, turn: *mut f32);
        pub fn dl_room_sees(room: *const Room, out: *mut *const u32) -> u32;
        pub fn dl_room_connects(room: *const Room, out: *mut *const u32) -> u32;
        pub fn dl_room_light_vis(room: *const Room, out: *mut *const i32) -> u32;
        pub fn dl_room_model_count(room: *const Room) -> u32;
        pub fn dl_room_model(room: *const Room, model: u32, out: *mut dl_placed) -> i32;
        pub fn dl_room_model_instance_id(room: *const Room, model: u32) -> *const c_char;
        pub fn dl_room_model_file(room: *const Room, model: u32) -> *const c_char;
        pub fn dl_room_model_default_animation(room: *const Room, model: u32) -> *const c_char;
        pub fn dl_room_model_blend_tree(room: *const Room, model: u32) -> *const c_char;
        pub fn dl_room_anim_tree_parse(xml: *const c_char, len: usize) -> *mut RoomAnimTree;
        pub fn dl_room_anim_tree_free(tree: *mut RoomAnimTree);
        pub fn dl_room_anim_tree_find(
            tree: *const RoomAnimTree,
            node: *const c_char,
            speed: *mut f32,
            no_loop: *mut i32,
        ) -> *const c_char;
        pub fn dl_room_model_param_count(room: *const Room, model: u32) -> u32;
        pub fn dl_room_model_param(room: *const Room, model: u32, param: u32, value: *mut f32) -> *const c_char;
        pub fn dl_room_part_name(room: *const Room, model: u32, part: u32) -> *const c_char;
        pub fn dl_room_part_atlas(room: *const Room, model: u32, part: u32) -> *const c_char;
        pub fn dl_room_part_offset_scale(room: *const Room, model: u32, part: u32, out: *mut f32) -> i32;
        pub fn dl_room_tree_count(room: *const Room) -> u32;
        pub fn dl_room_tree(room: *const Room, at: u32, out: *mut dl_placed_tree) -> i32;

        pub fn dl_mao_parse(text: *const c_char, len: usize) -> *mut Mao;
        pub fn dl_mao_free(mao: *mut Mao);
        pub fn dl_mao_material(mao: *const Mao) -> *const c_char;
        pub fn dl_mao_semantic(mao: *const Mao) -> *const c_char;
        pub fn dl_mao_texture_count(mao: *const Mao) -> u32;
        pub fn dl_mao_texture_slot(mao: *const Mao, at: u32) -> *const c_char;
        pub fn dl_mao_texture_resource(mao: *const Mao, at: u32) -> *const c_char;
        pub fn dl_mao_texture_requires_id(mao: *const Mao, at: u32) -> i32;
        pub fn dl_mao_parameter_count(mao: *const Mao) -> u32;
        pub fn dl_mao_parameter_type(mao: *const Mao, at: u32) -> *const c_char;
        pub fn dl_mao_parameter_name(mao: *const Mao, at: u32) -> *const c_char;
        pub fn dl_mao_parameter_value(mao: *const Mao, at: u32) -> *const c_char;

        pub fn dl_layout_parse(data: *const u8, len: usize) -> *mut Layout;
        pub fn dl_stage_parse(data: *const u8, len: usize) -> *mut Stage;
        pub fn dl_stage_free(stage: *mut Stage);
        pub fn dl_stage_place_count(stage: *const Stage) -> u32;
        pub fn dl_stage_place_at(stage: *const Stage, at: u32, out: *mut dl_stage_place) -> i32;
        pub fn dl_stage_camera_count(stage: *const Stage) -> u32;
        pub fn dl_stage_camera_at(stage: *const Stage, at: u32, out: *mut dl_stage_camera) -> i32;
        pub fn dl_layout_free(layout: *mut Layout);
        pub fn dl_layout_lamp_count(layout: *const Layout) -> u32;
        pub fn dl_layout_lamp(layout: *const Layout, at: u32, out: *mut dl_lamp) -> i32;
        pub fn dl_layout_lamp_name(layout: *const Layout, at: u32) -> *const c_char;
        pub fn dl_layout_ambient(layout: *const Layout, colour: *mut f32) -> i32;
        pub fn dl_layout_probe_count(layout: *const Layout) -> u32;
        pub fn dl_layout_probe(layout: *const Layout, at: u32, out: *mut dl_probe) -> i32;
        pub fn dl_layout_probe_cube(layout: *const Layout, at: u32) -> *const c_char;

        pub fn dl_materials_open(game: *const c_char) -> *mut Materials;
        pub fn dl_materials_free(materials: *mut Materials);
        pub fn dl_materials_set_detail(materials: *mut Materials, detail: i32);
        pub fn dl_materials_detail(materials: *const Materials) -> i32;
        pub fn dl_materials_has_definition(materials: *const Materials, definition: *const c_char) -> i32;
        pub fn dl_materials_state(
            materials: *const Materials,
            name: *const c_char,
            device: *mut u32,
            device_set: *mut u8,
            sampler: *mut u32,
            sampler_set: *mut u8,
        ) -> i32;
        pub fn dl_materials_group_count(materials: *const Materials) -> u32;
        pub fn dl_materials_group_id(materials: *const Materials, at: u32) -> *const c_char;
        pub fn dl_materials_draw_group(
            materials: *const Materials,
            definition: *const c_char,
            semantic: *const c_char,
        ) -> i32;
        pub fn dl_materials_pass(
            materials: *const Materials,
            definition: *const c_char,
            semantic: *const c_char,
        ) -> *mut Pass;
        pub fn dl_materials_pass_at(
            materials: *const Materials,
            definition: *const c_char,
            semantic: *const c_char,
            index: u32,
        ) -> *mut Pass;
        pub fn dl_materials_valid(
            materials: *const Materials,
            definition: *const c_char,
            exists: Option<ResourceExists>,
            user: *mut std::ffi::c_void,
        ) -> i32;
        pub fn dl_materials_pass_loaded(
            materials: *const Materials,
            definition: *const c_char,
            semantic: *const c_char,
            index: u32,
            exists: Option<ResourceExists>,
            user: *mut std::ffi::c_void,
        ) -> *mut Pass;
        pub fn dl_materials_semantics(
            materials: *const Materials,
            definition: *const c_char,
            exists: Option<ResourceExists>,
            user: *mut std::ffi::c_void,
        ) -> *mut Semantics;
        pub fn dl_semantics_free(semantics: *mut Semantics);
        pub fn dl_semantics_count(semantics: *const Semantics) -> u32;
        pub fn dl_semantics_name(semantics: *const Semantics, at: u32) -> *const c_char;
        pub fn dl_semantics_technique(semantics: *const Semantics, at: u32) -> *const c_char;
        pub fn dl_semantics_valid(semantics: *const Semantics, at: u32) -> i32;
        pub fn dl_pass_free(pass: *mut Pass);
        pub fn dl_pass_vertex_shader(pass: *const Pass) -> *const c_char;
        pub fn dl_pass_pixel_shader(pass: *const Pass) -> *const c_char;
        pub fn dl_pass_state(pass: *const Pass) -> *const c_char;
        pub fn dl_pass_render_class(pass: *const Pass) -> *const c_char;
        pub fn dl_pass_parameter_count(pass: *const Pass) -> u32;
        pub fn dl_pass_parameter_name(pass: *const Pass, at: u32) -> *const c_char;
        pub fn dl_pass_parameter_type(pass: *const Pass, at: u32) -> *const c_char;
        pub fn dl_pass_parameter_default(pass: *const Pass, at: u32) -> *const c_char;
        pub fn dl_pass_parameter_unset(pass: *const Pass, at: u32) -> *const c_char;
        pub fn dl_pass_parameter_internal(pass: *const Pass, at: u32) -> i32;
        pub fn dl_pass_parameter_sampler(pass: *const Pass, at: u32, values: *mut u32, set: *mut u8) -> i32;

        pub fn dl_level_parse(data: *const u8, len: usize) -> *mut Level;
        pub fn dl_level_room_count(level: *const Level) -> u32;
        pub fn dl_level_chunked(level: *const Level) -> i32;
        pub fn dl_level_cutoff_height(level: *const Level, out: *mut i32) -> i32;
        pub fn dl_level_cutoff_enabled(level: *const Level, out: *mut i32) -> i32;
        pub fn dl_level_room_id(level: *const Level, at: u32) -> i32;
        pub fn dl_level_room_file(level: *const Level, at: u32) -> *const c_char;
        pub fn dl_level_free(level: *mut Level);
        pub fn dl_level_sky_dome(level: *const Level) -> *const c_char;
        pub fn dl_level_sun(level: *const Level, direction: *mut f32, colour: *mut f32);
        pub fn dl_level_sun_char(level: *const Level, colour: *mut f32) -> i32;
        pub fn dl_level_sun_occluded_char(level: *const Level, out: *mut i32) -> i32;
        pub fn dl_level_light_subset_count(level: *const Level) -> u32;
        pub fn dl_level_light_subset(level: *const Level, at: u32, out: *mut *const u32) -> u32;
        pub fn dl_level_effect_count(level: *const Level) -> u32;
        pub fn dl_level_effect_name(level: *const Level, effect: u32) -> *const c_char;
        pub fn dl_level_effect_parameter_count(level: *const Level, effect: u32) -> u32;
        pub fn dl_level_effect_parameter(level: *const Level, effect: u32, at: u32, value: *mut f32) -> *const c_char;
        pub fn dl_level_atmosphere_count(level: *const Level) -> u32;
        pub fn dl_level_atmosphere_name(level: *const Level, at: u32) -> *const c_char;
        pub fn dl_level_atmosphere_floats(level: *const Level, at: u32, out: *mut *const f32) -> u32;
        pub fn dl_level_tree_count(level: *const Level) -> u32;
        pub fn dl_level_tree(level: *const Level, at: u32) -> *const c_char;
        pub fn dl_level_tree_tint(level: *const Level, tint: *mut f32);
        pub fn dl_level_wind(level: *const Level) -> *const c_char;
        pub fn dl_wind_read(bytes: *const u8, size: u32, out: *mut f32) -> i32;

        pub fn dl_grid_parse(arl: *const u8, len: usize) -> *mut Grid;
        pub fn dl_grid_free(grid: *mut Grid);
        pub fn dl_grid_size(grid: *const Grid, columns: *mut i32, rows: *mut i32, cell_size: *mut f32, base: *mut f32);
        pub fn dl_grid_height_unit() -> f32;
        pub fn dl_grid_clearance(grid: *const Grid) -> f32;
        pub fn dl_grid_padding(grid: *const Grid) -> f32;
        pub fn dl_grid_cells(grid: *const Grid) -> *const u8;
        pub fn dl_grid_heights(grid: *const Grid) -> *const i16;
        pub fn dl_grid_sounds(grid: *const Grid) -> *const i8;
        pub fn dl_grid_light_subsets(grid: *const Grid, out: *mut *const u8) -> u32;
        pub fn dl_grid_light_subsets16(grid: *const Grid, out: *mut *const u16) -> u32;
        pub fn dl_grid_collision(grid: *const Grid, len: *mut usize) -> *const u8;
        pub fn dl_grid_level_count(grid: *const Grid) -> u32;
        pub fn dl_grid_level(grid: *const Grid, level: u32, block_cells: *mut i32, columns: *mut i32, rows: *mut i32);
        pub fn dl_grid_entrance_count(grid: *const Grid, level: u32, block: u32) -> u32;
        pub fn dl_grid_entrance(
            grid: *const Grid,
            level: u32,
            block: u32,
            entrance: u32,
            column: *mut i32,
            row: *mut i32,
        ) -> u32;
        pub fn dl_grid_entrance_parent(grid: *const Grid, level: u32, block: u32, entrance: u32) -> i32;
        pub fn dl_grid_edge(
            grid: *const Grid,
            level: u32,
            block: u32,
            entrance: u32,
            edge: u32,
            to_block: *mut u32,
            to_entrance: *mut u8,
        ) -> i32;

        pub fn dl_clip_parse(data: *const u8, len: usize) -> *mut Clip;
        pub fn dl_clip_free(clip: *mut Clip);
        pub fn dl_clip_length(clip: *const Clip) -> f32;
        pub fn dl_clip_additive(clip: *const Clip) -> i32;
        pub fn dl_clip_override(clip: *const Clip) -> i32;
        pub fn dl_clip_ignore_scale(clip: *const Clip) -> i32;
        pub fn dl_clip_channel_count(clip: *const Clip) -> u32;
        pub fn dl_clip_channel_node(clip: *const Clip, channel: u32) -> *const c_char;
        pub fn dl_clip_channel_what(clip: *const Clip, channel: u32) -> *const c_char;
        pub fn dl_clip_channel_is_rotation(clip: *const Clip, channel: u32) -> i32;
        pub fn dl_clip_key_count(clip: *const Clip, channel: u32) -> u32;
        pub fn dl_clip_keys(clip: *const Clip, channel: u32, times: *mut f32, values: *mut f32) -> i32;

        pub fn dl_ffx_read(text: *const c_char, len: usize, cinematics_allowed: i32) -> *mut Ffx;
        pub fn dl_ffx_free(ffx: *mut Ffx);
        pub fn dl_ffx_effect_count(ffx: *const Ffx) -> u32;
        pub fn dl_ffx_effect(ffx: *const Ffx, effect: u32, out: *mut dl_ffx_effect_info) -> i32;
        pub fn dl_ffx_resource(
            ffx: *const Ffx,
            effect: u32,
            at: u32,
            kind: *mut i32,
            id: *mut *const c_char,
            index: *mut i32,
            attributes: *mut u32,
        ) -> i32;
        pub fn dl_ffx_resource_attribute(
            ffx: *const Ffx,
            effect: u32,
            resource: u32,
            at: u32,
            name: *mut *const c_char,
            value: *mut *const c_char,
        ) -> i32;
        pub fn dl_ffx_requirement(
            ffx: *const Ffx,
            effect: u32,
            at: u32,
            id: *mut *const c_char,
            effect_id: *mut *const c_char,
        ) -> i32;
        pub fn dl_ffx_stage(
            ffx: *const Ffx,
            effect: u32,
            at: u32,
            id: *mut *const c_char,
            event: *mut i32,
            filters: *mut u32,
        ) -> i32;
        pub fn dl_ffx_filter(
            ffx: *const Ffx,
            effect: u32,
            stage: u32,
            at: u32,
            id: *mut *const c_char,
            material: *mut *const c_char,
            instructions: *mut u32,
        ) -> i32;
        pub fn dl_ffx_instruction(
            ffx: *const Ffx,
            effect: u32,
            stage: u32,
            filter: u32,
            at: u32,
            out: *mut dl_ffx_instruction_info,
        ) -> i32;

        pub fn dl_gad_parse(data: *const u8, len: usize) -> *mut Gad;
        pub fn dl_gad_free(gad: *mut Gad);
        pub fn dl_profile_parse(data: *const u8, len: usize) -> *mut Profile;
        pub fn dl_profile_free(profile: *mut Profile);
        pub fn dl_profile_has_account(profile: *const Profile) -> i32;
        pub fn dl_profile_unlocked_count(profile: *const Profile) -> usize;
        pub fn dl_profile_unlocked(profile: *const Profile, index: usize) -> *const c_char;
        pub fn dl_profile_achievement_count(profile: *const Profile) -> usize;
        pub fn dl_profile_achievement(
            profile: *const Profile,
            index: usize,
            id: *mut i32,
            is_new: *mut i32,
            online: *mut i32,
            count: *mut i32,
        ) -> i32;
        pub fn dl_gad_length(gad: *const Gad) -> f32;
        pub fn dl_gad_has_gob_anim(gad: *const Gad) -> i32;
        pub fn dl_gad_travel(gad: *const Gad, xyz: *mut f32);
        pub fn dl_gad_yaw_degrees(gad: *const Gad) -> f32;
        pub fn dl_gad_position_at(gad: *const Gad, time: f32, xyz: *mut f32) -> i32;
        pub fn dl_gad_orientation_at(gad: *const Gad, time: f32, xyzw: *mut f32) -> i32;

        pub fn dl_gff3_parse(data: *const u8, len: usize) -> *mut Gff3;
        pub fn dl_gff3_free(gff: *mut Gff3);
        pub fn dl_gff3_text(gff: *const Gff3, path: *const c_char, out: *mut c_char, capacity: usize) -> i32;
        pub fn dl_gff3_strref(gff: *const Gff3, path: *const c_char, out: *mut u32) -> i32;
        pub fn dl_gff3_int(gff: *const Gff3, path: *const c_char, out: *mut i64) -> i32;
        pub fn dl_gff3_count(gff: *const Gff3, path: *const c_char) -> u32;
        pub fn dl_conversation_parse(data: *const u8, len: usize) -> *mut Conversation;
        pub fn dl_conversation_free(conversation: *mut Conversation);
        pub fn dl_conversation_line_count(conversation: *const Conversation) -> u32;
        pub fn dl_conversation_line(
            conversation: *const Conversation,
            at: u32,
            kind: *mut u8,
            text: *mut u32,
            speaker: *mut *const c_char,
            listener: *mut *const c_char,
            icon: *mut i32,
            condition: *mut PlotCheck,
            action: *mut PlotCheck,
            fast_path: *mut u8,
            skip: *mut u8,
        ) -> i32;
        pub fn dl_conversation_switch_count(conversation: *const Conversation, at: u32) -> u32;
        pub fn dl_conversation_switch(
            conversation: *const Conversation,
            at: u32,
            index: u32,
            tag: *mut *const c_char,
        ) -> i32;
        pub fn dl_conversation_line_has_cutscene(conversation: *const Conversation, at: u32) -> i32;
        pub fn dl_conversation_line_play(
            conversation: *const Conversation,
            at: u32,
            ambient: *mut u8,
            no_vo: *mut u8,
            revert: *mut u8,
            animation: *mut u32,
        ) -> i32;
        pub fn dl_conversation_line_visibility(conversation: *const Conversation, at: u32) -> i32;
        pub fn dl_conversation_child_count(conversation: *const Conversation, at: u32) -> u32;
        pub fn dl_conversation_child(conversation: *const Conversation, at: u32, child: u32) -> u32;
        pub fn dl_conversation_voice_bank(conversation: *const Conversation) -> *const c_char;
        pub fn dl_conversation_end(conversation: *const Conversation, end: *mut PlotCheck);
        pub fn dl_conversation_start_count(conversation: *const Conversation) -> u32;
        pub fn dl_conversation_start(conversation: *const Conversation, at: u32) -> u32;
        pub fn dl_walk_patches_parse(data: *const u8, len: usize) -> *mut WalkPatches;
        pub fn dl_walk_patches_free(patches: *mut WalkPatches);
        pub fn dl_walk_patches_count(patches: *const WalkPatches) -> u32;
        pub fn dl_walk_patch(
            patches: *const WalkPatches,
            state: u32,
            columns: *mut i32,
            rows: *mut i32,
            cell_size: *mut f32,
            base: *mut f32,
            padding: *mut f32,
        ) -> i32;
        pub fn dl_walk_patch_cells(patches: *const WalkPatches, state: u32) -> *const u8;
        pub fn dl_cutscene_parse(data: *const u8, len: usize) -> *mut Cutscene;
        pub fn dl_cutscene_free(cutscene: *mut Cutscene);
        pub fn dl_cutscene_end_script(cutscene: *const Cutscene) -> *const c_char;
        pub fn dl_cutscene_area(cutscene: *const Cutscene) -> *const c_char;
        pub fn dl_cutscene_run_time(cutscene: *const Cutscene) -> f32;
        pub fn dl_cutscene_area_required(cutscene: *const Cutscene) -> i32;
        pub fn dl_cutscene_actor_count(cutscene: *const Cutscene) -> u32;
        pub fn dl_cutscene_fps(cutscene: *const Cutscene) -> u32;
        pub fn dl_cutscene_blend_tree(cutscene: *const Cutscene) -> *const c_char;
        pub fn dl_cutscene_stage(cutscene: *const Cutscene) -> *const c_char;
        pub fn dl_cutscene_play_until_vo(cutscene: *const Cutscene) -> i32;
        pub fn dl_cutscene_henchman_tag(cutscene: *const Cutscene) -> *const c_char;
        pub fn dl_cutscene_shadow_radius(cutscene: *const Cutscene) -> f32;
        pub fn dl_cutscene_enable_level_fbes(cutscene: *const Cutscene) -> i32;
        pub fn dl_cutscene_light_occlusion(cutscene: *const Cutscene) -> i32;
        pub fn dl_cutscene_henchman_action_count(cutscene: *const Cutscene) -> u32;
        pub fn dl_cutscene_actor_at(cutscene: *const Cutscene, at: u32, out: *mut CutsceneActor) -> i32;
        pub fn dl_cutscene_action_at(cutscene: *const Cutscene, actor: u32, at: u32, out: *mut CutsceneAction) -> i32;
        pub fn dl_cutscene_action_gad_positions(
            cutscene: *const Cutscene,
            actor: u32,
            action: u32,
            out: *mut f32,
            capacity: u32,
        ) -> u32;
        pub fn dl_cutscene_action_gad_orientations(
            cutscene: *const Cutscene,
            actor: u32,
            action: u32,
            out: *mut f32,
            capacity: u32,
        ) -> u32;
        pub fn dl_cutscene_action_link_distances(
            cutscene: *const Cutscene,
            actor: u32,
            action: u32,
            out: *mut f32,
            capacity: u32,
        ) -> u32;
        pub fn dl_gad_keys_position_at(keys: *const f32, count: usize, time: f32, xyz: *mut f32) -> i32;
        pub fn dl_gad_keys_orientation_at(keys: *const f32, count: usize, time: f32, xyzw: *mut f32) -> i32;
        pub fn dl_cutscene_action_parameter_count(cutscene: *const Cutscene, actor: u32, action: u32) -> u32;
        pub fn dl_cutscene_action_parameter(
            cutscene: *const Cutscene,
            actor: u32,
            action: u32,
            at: u32,
            value: *mut f32,
            curve: *mut i32,
            vector: *mut i32,
        ) -> *const c_char;
        pub fn dl_cutscene_curve(cutscene: *const Cutscene, actor: u32, action: u32, curve: u32, base: *mut f32)
        -> u32;
        pub fn dl_cutscene_lod_origin(cutscene: *const Cutscene, position: *mut f32, orientation: *mut f32);
        pub fn dl_cutscene_lod_curve_count(cutscene: *const Cutscene) -> u32;
        pub fn dl_cutscene_lod_curve(cutscene: *const Cutscene, curve: u32, base: *mut f32) -> u32;
        pub fn dl_cutscene_lod_curve_vertex(
            cutscene: *const Cutscene,
            curve: u32,
            at: u32,
            vertex: *mut f32,
            kind: *mut u8,
            control1: *mut f32,
            control2: *mut f32,
        ) -> i32;
        pub fn dl_cutscene_curve_vertex(
            cutscene: *const Cutscene,
            actor: u32,
            action: u32,
            curve: u32,
            at: u32,
            vertex: *mut f32,
            kind: *mut u8,
            control1: *mut f32,
            control2: *mut f32,
        ) -> i32;
        pub fn dl_curve_value_at(base: f32, vertices: *const dl_curve_vertex, count: usize, time: f32) -> f32;
        pub fn dl_conversation_line_cut(
            conversation: *const Conversation,
            at: u32,
            cutscene: *mut *const c_char,
            stage: *mut *const c_char,
            at_current_location: *mut u8,
            in_line: *mut u8,
        ) -> i32;
        pub fn dl_conversation_line_slideshow(conversation: *const Conversation, at: u32) -> *const c_char;
        pub fn dl_conversation_line_cutscene(conversation: *const Conversation, at: u32) -> *mut Cutscene;
        pub fn dl_tree_node_clip(
            index: *const Index,
            tree: *const c_char,
            node: *const c_char,
            out: *mut c_char,
            capacity: usize,
        ) -> i32;
        pub fn dl_talk_parse(data: *const u8, len: usize) -> *mut Talk;
        pub fn dl_talk_free(talk: *mut Talk);
        pub fn dl_talk_string(talk: *mut Talk, id: u32, found: *mut i32) -> *const c_char;
        pub fn dl_strings_build(index: *const Index, female: i32) -> *mut Strings;
        pub fn dl_strings_free(strings: *mut Strings);
        pub fn dl_strings_table_count(strings: *const Strings) -> usize;
        pub fn dl_strings_table_name(strings: *const Strings, at: usize, female: *mut i32) -> *const c_char;
        pub fn dl_strings_lookup(
            strings: *const Strings,
            id: u32,
            gender: i32,
            found: *mut i32,
            table: *mut usize,
        ) -> *const c_char;
        pub fn dl_campaign_parse(data: *const u8, len: usize) -> *mut Campaign;
        pub fn dl_campaign_free(campaign: *mut Campaign);
        pub fn dl_campaign_script(campaign: *const Campaign) -> *const c_char;
        pub fn dl_campaign_entry_area(campaign: *const Campaign) -> *const c_char;
        pub fn dl_campaign_entry(campaign: *const Campaign, position: *mut f32, orientation: *mut f32);
        pub fn dl_campaign_package_count(campaign: *const Campaign) -> u32;
        pub fn dl_campaign_package(campaign: *const Campaign, at: u32) -> *const c_char;
        pub fn dl_campaign_area_count(campaign: *const Campaign) -> u32;
        pub fn dl_campaign_area(
            campaign: *const Campaign,
            at: u32,
            tag: *mut *const c_char,
            list: *mut *const c_char,
        ) -> *const c_char;
        pub fn dl_campaign_variable_count(campaign: *const Campaign) -> u32;
        pub fn dl_campaign_variable(
            campaign: *const Campaign,
            at: u32,
            kind: *mut u8,
            held: *mut u8,
            integer: *mut i32,
            real: *mut f32,
            text: *mut *const c_char,
        ) -> *const c_char;
        pub fn dl_ncs_parse(data: *const u8, len: usize) -> *mut Ncs;
        pub fn dl_ldf_parse(text: *const c_char, len: usize) -> *mut Ldf;
        pub fn dl_ldf_free(ldf: *mut Ldf);
        pub fn dl_ldf_count(ldf: *const Ldf) -> u32;
        pub fn dl_ldf_number(ldf: *const Ldf, at: u32, parameters: *mut u32) -> i32;
        pub fn dl_ldf_name(ldf: *const Ldf, at: u32) -> *const c_char;
        pub fn dl_ldf_returns(ldf: *const Ldf, at: u32) -> *const c_char;
        pub fn dl_ldf_parameter(ldf: *mut Ldf, at: u32, parameter: u32) -> *const c_char;
        pub fn dl_plot_parse(data: *const u8, len: usize) -> *mut Plot;
        pub fn dl_plot_free(plot: *mut Plot);
        pub fn dl_plot_resref(plot: *const Plot) -> *const c_char;
        pub fn dl_plot_guid(plot: *const Plot) -> *const c_char;
        pub fn dl_plot_name(plot: *const Plot) -> u32;
        pub fn dl_plot_script(plot: *const Plot) -> *const c_char;
        pub fn dl_plot_priority(plot: *const Plot) -> i32;
        pub fn dl_plot_stored(plot: *const Plot, stored: *mut u32);
        pub fn dl_plot_journal_image(plot: *const Plot) -> *const c_char;
        pub fn dl_plot_parent(plot: *const Plot) -> *const c_char;
        pub fn dl_plot_parent_guid(plot: *const Plot) -> *const c_char;
        pub fn dl_plot_entry_type(plot: *const Plot) -> i32;
        pub fn dl_plot_allow_pausing(plot: *const Plot) -> u8;
        pub fn dl_plot_flag_count(plot: *const Plot) -> u32;
        pub fn dl_plot_flag_assist_count(plot: *const Plot, at: u32) -> u32;
        pub fn dl_plot_flag_assist(
            plot: *const Plot,
            at: u32,
            assist: u32,
            tag: *mut *const c_char,
            advances: *mut u8,
        ) -> i32;
        pub fn dl_plot_flag(
            plot: *const Plot,
            at: u32,
            name: *mut *const c_char,
            reward: *mut i32,
            journal: *mut u32,
            ends_plot: *mut u8,
            multi_reward: *mut u8,
            area_location_tag: *mut *const c_char,
            offer_id: *mut *const c_char,
        ) -> i32;
        pub fn dl_ncs_free(ncs: *mut Ncs);
        pub fn dl_ncs_count(ncs: *const Ncs) -> u32;
        pub fn dl_ncs_whole(ncs: *const Ncs, stopped: *mut u32) -> i32;
        pub fn dl_ncs_instruction_at(ncs: *const Ncs, at: u32, out: *mut NcsInstruction);
        pub fn dl_ncs_text(ncs: *const Ncs, at: u32) -> *const c_char;
        pub fn dl_ncs_disassemble(ncs: *mut Ncs) -> *const c_char;
        pub fn dl_cube_decode(data: *const u8, len: usize) -> *mut Cube;
        pub fn dl_cube_free(cube: *mut Cube);
        pub fn dl_cube_pictures(cube: *const Cube) -> u32;
        pub fn dl_cube_picture(cube: *const Cube, face: u32, picture: u32, rgba: *mut *const u8) -> u32;
        pub fn dl_character_resolve(index: *const Index, utc: *const u8, len: usize) -> *mut Character;
        pub fn dl_character_resolve_fields(index: *const Index, fields: *const CharacterFields) -> *mut Character;
        pub fn dl_character_free(character: *mut Character);
        pub fn dl_character_is_parts(character: *const Character) -> i32;
        pub fn dl_character_appearance(character: *const Character) -> i32;
        pub fn dl_character_gender(character: *const Character) -> i32;
        pub fn dl_anim_clip_in_tree(
            index: *const Index,
            tree: *const c_char,
            animation: i32,
            out: *mut c_char,
            capacity: usize,
        ) -> i32;
        pub fn dl_anim_clip_combat(
            index: *const Index,
            appearance: i32,
            gender: i32,
            animation: i32,
            out: *mut c_char,
            capacity: usize,
        ) -> i32;
        pub fn dl_anim_clip(
            index: *const Index,
            appearance: i32,
            gender: i32,
            animation: i32,
            out: *mut c_char,
            capacity: usize,
        ) -> i32;
        pub fn dl_anim_clip_exact(
            index: *const Index,
            appearance: i32,
            gender: i32,
            animation: i32,
            out: *mut c_char,
            capacity: usize,
        ) -> i32;
        pub fn dl_anim_clip_loops(index: *const Index, appearance: i32, gender: i32, animation: i32) -> i32;
        pub fn dl_anim_clip_loops_in_tree(index: *const Index, tree: *const c_char, animation: i32) -> i32;
        pub fn dl_model_takes_appearance(index: *const Index, first: i32, target: i32) -> i32;
        pub fn dl_character_model(character: *const Character) -> *const c_char;
        pub fn dl_character_prefix(character: *const Character) -> *const c_char;
        pub fn dl_character_head_morph(character: *const Character) -> *const c_char;
        pub fn dl_character_body_count(character: *const Character) -> u32;
        pub fn dl_character_body_model(character: *const Character, at: u32) -> *const c_char;
        pub fn dl_character_body_item(
            character: *const Character,
            at: u32,
            material: *mut i32,
            tint_override: *mut i32,
        ) -> i32;
        pub fn dl_character_weapon_item(
            character: *const Character,
            at: u32,
            material: *mut i32,
            tint_override: *mut i32,
        ) -> i32;
        pub fn dl_character_weapon_slot(character: *const Character, at: u32) -> i32;
        pub fn dl_character_weapon_heraldry(character: *const Character, at: u32) -> i32;
        pub fn dl_character_neck(character: *const Character) -> *const c_char;
        pub fn dl_character_head_model(character: *const Character, part: u32) -> *const c_char;
        pub fn dl_character_tint(character: *const Character, which: u32) -> *const c_char;
        pub fn dl_character_helmet(character: *const Character) -> *const c_char;
        pub fn dl_character_helmet_item(
            character: *const Character,
            material: *mut i32,
            tint_override: *mut i32,
        ) -> i32;
        pub fn dl_character_head_flags(character: *const Character) -> u32;
        pub fn dl_character_weapon_count(character: *const Character) -> u32;
        pub fn dl_character_weapon_model(character: *const Character, at: u32) -> *const c_char;
        pub fn dl_character_weapon_sheathed(character: *const Character, at: u32) -> *const c_char;
        pub fn dl_character_weapon_drawn(character: *const Character, at: u32) -> *const c_char;
        pub fn dl_character_weapon_offset(character: *const Character, at: u32, place: *mut u32) -> f32;
        pub fn dl_full_face_eyes(eyes: *const c_char, out: *mut c_char, capacity: usize) -> i32;
        pub fn dl_area_parse(data: *const u8, len: usize) -> *mut Area;
        pub fn dl_area_free(area: *mut Area);
        pub fn dl_area_tag(area: *const Area) -> *const c_char;
        pub fn dl_area_layout(area: *const Area) -> *const c_char;
        pub fn dl_area_trigger(area: *const Area, at: u32, kind: *mut i32, script: *mut *const c_char) -> i32;
        pub fn dl_area_trigger_point_count(area: *const Area, at: u32) -> u32;
        pub fn dl_area_trigger_point(area: *const Area, at: u32, point: u32, out: *mut f32) -> i32;
        pub fn dl_area_script(area: *const Area) -> *const c_char;
        pub fn dl_area_id(area: *const Area, out: *mut i32) -> i32;
        pub fn dl_area_name(area: *const Area) -> u32;
        pub fn dl_area_north(area: *const Area) -> i32;
        pub fn dl_area_count(area: *const Area, kind: u32) -> u32;
        pub fn dl_area_object_at(area: *const Area, kind: u32, at: u32, out: *mut dl_area_object) -> i32;
        pub fn dl_area_object_template(area: *const Area, kind: u32, at: u32) -> *const c_char;
        pub fn dl_area_object_tag(area: *const Area, kind: u32, at: u32) -> *const c_char;
        pub fn dl_area_object_var_count(area: *const Area, kind: u32, at: u32) -> u32;
        pub fn dl_area_object_var_name(area: *const Area, kind: u32, at: u32, var: u32) -> *const c_char;
        pub fn dl_area_object_var_int(area: *const Area, kind: u32, at: u32, var: u32, out: *mut i64) -> i32;
        pub fn dl_area_object_var_type(area: *const Area, kind: u32, at: u32, var: u32) -> u8;
        pub fn dl_area_object_var_float(area: *const Area, kind: u32, at: u32, var: u32, out: *mut f32) -> i32;
        pub fn dl_area_object_var_text(area: *const Area, kind: u32, at: u32, var: u32) -> *const c_char;
        pub fn dl_area_placeable_state(area: *const Area, at: u32, out: *mut i32) -> i32;
        pub fn dl_area_placeable_rooms(area: *const Area, at: u32, out: *mut i32) -> i32;
        pub fn dl_area_waypoint_note(
            area: *const Area,
            at: u32,
            has: *mut i32,
            text: *mut u32,
            kind: *mut i32,
            enabled: *mut i32,
        ) -> i32;
        pub fn dl_area_object_fields(area: *const Area, kind: u32, at: u32, out: *mut dl_area_instance_fields) -> i32;
        pub fn dl_area_creature_weapons_drawn(area: *const Area, at: u32) -> i32;
        pub fn dl_area_object_reactions_at(
            area: *const Area,
            kind: u32,
            at: u32,
            out: *mut dl_area_object_reactions,
        ) -> i32;
        pub fn dl_area_object_enabled_events(area: *const Area, kind: u32, at: u32, count: *mut u32) -> *const i32;
        pub fn dl_area_object_listener(
            area: *const Area,
            kind: u32,
            at: u32,
            index: u32,
            event_type: *mut i32,
            count: *mut u32,
        ) -> *const i32;
        pub fn dl_gff3_float(gff: *const Gff3, path: *const c_char, out: *mut f64) -> i32;
        pub fn dl_template_parse(data: *const u8, len: usize, kind: i32) -> *mut Template;
        pub fn dl_template_free(t: *mut Template);
        pub fn dl_template_int(t: *const Template, field: u32, out: *mut i64) -> i32;
        pub fn dl_template_text(t: *const Template, field: u32, out: *mut c_char, capacity: usize) -> i32;
        pub fn dl_template_strref(t: *const Template, field: u32, out: *mut u32) -> i32;
        pub fn dl_template_loc_text(
            t: *const Template,
            field: u32,
            strings: *const Strings,
            out: *mut c_char,
            capacity: usize,
        ) -> i32;
        pub fn dl_template_count(t: *const Template, list: u32) -> u32;
        pub fn dl_template_entry_int(t: *const Template, list: u32, at: u32, field: u32, out: *mut i64) -> i32;
        pub fn dl_template_entry_text(
            t: *const Template,
            list: u32,
            at: u32,
            field: u32,
            out: *mut c_char,
            capacity: usize,
        ) -> i32;
        pub fn dl_template_entry_float(t: *const Template, list: u32, at: u32, field: u32, out: *mut f64) -> i32;
        pub fn dl_template_entry_id(t: *const Template, list: u32, at: u32, out: *mut u32) -> i32;
        pub fn dl_gff3_struct_id(gff: *const Gff3, path: *const c_char, out: *mut u32) -> i32;
        pub fn dl_table_cell(
            index: *const Index,
            table: *const c_char,
            row: i32,
            column: *const c_char,
            number: *mut f64,
            text: *mut c_char,
            capacity: usize,
        ) -> i32;
        pub fn dl_worksheet_cell(
            index: *const Index,
            worksheet: i32,
            row: i32,
            column: *const c_char,
            number: *mut f64,
            text: *mut c_char,
            capacity: usize,
        ) -> i32;
        pub fn dl_gda_column_hash(name: *const c_char) -> u32;
        pub fn dl_worksheet_cell_is_float(index: *const Index, worksheet: i32, row: i32, column: u32) -> i32;
        pub fn dl_effect_type_name(kind: i32) -> *const c_char;
        pub fn dl_table_rows(index: *const Index, table: *const c_char, ids: *mut i32, capacity: usize) -> i64;
        pub fn dl_prefix_files(index: *const Index, prefix: *const c_char, out: *mut c_char, capacity: usize) -> i64;
        pub fn dl_listed_files(index: *const Index, extension: *const c_char, out: *mut c_char, capacity: usize)
        -> i64;
        pub fn dl_worksheet_rows(index: *const Index, worksheet: i32, ids: *mut i32, capacity: usize) -> i64;
        pub fn dl_worksheet_columns(index: *const Index, worksheet: i32, hashes: *mut u32, capacity: usize) -> i64;
        pub fn dl_worksheet_column_types(
            index: *const Index,
            file: *const c_char,
            hashes: *mut u32,
            types: *mut i32,
            capacity: usize,
        ) -> i64;
        pub fn dl_worksheet_cell_hashed(
            index: *const Index,
            worksheet: i32,
            row: i32,
            column: u32,
            number: *mut f64,
            text: *mut c_char,
            capacity: usize,
        ) -> i32;
        pub fn dl_table_row(index: *const Index, table: *const c_char, id: i32) -> *mut TableRow;
        pub fn dl_worksheet_row(index: *const Index, worksheet: i32, id: i32) -> *mut TableRow;
        pub fn dl_row_count(row: *const TableRow) -> usize;
        pub fn dl_row_cell(
            row: *const TableRow,
            at: usize,
            hash: *mut u32,
            number: *mut f64,
            text: *mut *const c_char,
        ) -> i32;
        pub fn dl_row_free(row: *mut TableRow);
        pub fn dl_head_compose(index: *const Index, data: *const u8, len: usize) -> *mut Morph;
        pub fn dl_head_preset_parse(data: *const u8, len: usize) -> *mut HeadPreset;
        pub fn dl_head_preset_free(preset: *mut HeadPreset);
        pub fn dl_head_preset_model_count(preset: *const HeadPreset) -> u32;
        pub fn dl_head_preset_model(preset: *mut HeadPreset, at: u32, weight: *mut f32) -> *const c_char;
        pub fn dl_head_preset_set_model(preset: *mut HeadPreset, model: *const c_char, weight: f32);
        pub fn dl_head_preset_set_part(preset: *mut HeadPreset, slot: u32, model: *const c_char);
        pub fn dl_head_preset_set_tint(preset: *mut HeadPreset, slot: u32, tint: *const c_char);
        pub fn dl_head_preset_set_value(
            preset: *mut HeadPreset,
            node: *const c_char,
            parameter: *const c_char,
            index: i32,
            value: f32,
        );
        pub fn dl_head_preset_set_texture(
            preset: *mut HeadPreset,
            node: *const c_char,
            parameter: *const c_char,
            texture: *const c_char,
        );
        pub fn dl_head_preset_compose(index: *const Index, preset: *const HeadPreset) -> *mut Morph;
        pub fn dl_morph_parse(data: *const u8, len: usize) -> *mut Morph;
        pub fn dl_morph_write(morph: *const Morph, name: *const c_char, base: *const u8, len: usize) -> *mut Bytes;
        pub fn dl_morph_free(morph: *mut Morph);
        pub fn dl_morph_tint_count(morph: *const Morph) -> u32;
        pub fn dl_morph_tint(morph: *const Morph, at: u32) -> *const c_char;
        pub fn dl_morph_part_count(morph: *const Morph) -> u32;
        pub fn dl_morph_part(morph: *const Morph, at: u32) -> *const c_char;
        pub fn dl_morph_node_count(morph: *const Morph) -> u32;
        pub fn dl_morph_node_name(morph: *const Morph, at: u32) -> *const c_char;
        pub fn dl_morph_node_places(morph: *const Morph, at: u32, out: *mut *const f32) -> u32;
        pub fn dl_morph_node_position(morph: *const Morph, at: u32, out: *mut f32) -> i32;
        pub fn dl_morph_node_texture_count(morph: *const Morph, at: u32) -> u32;
        pub fn dl_morph_node_texture_name(morph: *const Morph, at: u32, i: u32) -> *const c_char;
        pub fn dl_morph_node_texture(morph: *const Morph, at: u32, i: u32) -> *const c_char;
        pub fn dl_morph_node_vector_count(morph: *const Morph, at: u32) -> u32;
        pub fn dl_morph_node_vector_name(morph: *const Morph, at: u32, i: u32) -> *const c_char;
        pub fn dl_morph_node_vector(morph: *const Morph, at: u32, i: u32, out: *mut *const f32) -> u32;
        pub fn dl_morph_node_float_count(morph: *const Morph, at: u32) -> u32;
        pub fn dl_morph_node_float_name(morph: *const Morph, at: u32, i: u32) -> *const c_char;
        pub fn dl_morph_node_float(morph: *const Morph, at: u32, i: u32) -> f32;

        pub fn dl_face_set_parse(data: *const u8, len: usize) -> *mut FaceSet;
        pub fn dl_face_set_free(set: *mut FaceSet);
        pub fn dl_face_set_anim_count(set: *const FaceSet) -> u32;
        pub fn dl_face_set_anim_name(set: *const FaceSet, anim: u32) -> *const c_char;
        pub fn dl_face_set_anim_end(set: *const FaceSet, anim: u32) -> f32;
        pub fn dl_face_set_anim_start(set: *const FaceSet, anim: u32) -> f32;
        pub fn dl_face_actor_parse(data: *const u8, len: usize) -> *mut FaceActor;
        pub fn dl_face_actor_free(actor: *mut FaceActor);
        pub fn dl_face_actor_bone_count(actor: *const FaceActor) -> u32;
        pub fn dl_face_actor_bone_name(actor: *const FaceActor, bone: u32) -> *const c_char;
        pub fn dl_face_evaluate(
            actor: *const FaceActor,
            set: *const FaceSet,
            anim: u32,
            time: f32,
            bones: *mut dl_face_bone,
            emotions: *mut f32,
        ) -> i32;

        pub fn dl_gff4_parse(data: *const u8, len: usize) -> *mut Gff4;
        pub fn dl_gff4_free(gff: *mut Gff4);
        pub fn dl_gff4_int(gff: *const Gff4, path: *const u32, depth: u32, label: u32, out: *mut i64) -> i32;
        pub fn dl_gff4_floats(
            gff: *const Gff4,
            path: *const u32,
            depth: u32,
            label: u32,
            out: *mut f32,
            most: u32,
        ) -> u32;
        pub fn dl_gff4_list_bytes(
            gff: *const Gff4,
            path: *const u32,
            depth: u32,
            label: u32,
            element: u16,
            out: *mut *const u8,
            len: *mut usize,
        ) -> i32;

        pub fn dl_gff4_root(gff: *const Gff4, out: *mut dl_g4s) -> i32;
        pub fn dl_g4s_child(s: *const dl_g4s, label: u32, out: *mut dl_g4s) -> i32;
        pub fn dl_g4s_list(s: *const dl_g4s, label: u32, out: *mut dl_g4s, most: u32) -> u32;
        pub fn dl_g4s_label(s: *const dl_g4s, out: *mut c_char, capacity: usize) -> i32;
        pub fn dl_g4s_int(s: *const dl_g4s, label: u32, out: *mut i64) -> i32;
        pub fn dl_g4s_floats(s: *const dl_g4s, label: u32, out: *mut f32, most: u32) -> u32;
        pub fn dl_g4s_string(
            s: *const dl_g4s,
            label: u32,
            out: *mut c_char,
            capacity: usize,
            needed: *mut usize,
        ) -> i32;
        pub fn dl_g4s_strings(
            s: *const dl_g4s,
            label: u32,
            out: *mut c_char,
            capacity: usize,
            needed: *mut usize,
        ) -> i32;
        pub fn dl_g4s_numbers(s: *const dl_g4s, label: u32, out: *mut u32, most: u32) -> u32;
        pub fn dl_g4s_bytes(s: *const dl_g4s, label: u32, element: u16, out: *mut *const u8, len: *mut usize) -> i32;
        pub fn dl_g4s_tlk_text(
            s: *const dl_g4s,
            label: u32,
            out: *mut c_char,
            capacity: usize,
            needed: *mut usize,
        ) -> i32;
        pub fn dl_g4s_tlk(s: *const dl_g4s, label: u32, strref: *mut u32) -> i32;
        pub fn dl_g4s_has(s: *const dl_g4s, label: u32) -> i32;
        pub fn dl_g4s_fields(s: *const dl_g4s, labels: *mut u32, types: *mut u16, flags: *mut u16, most: u32) -> u32;
        pub fn dl_g4e_floats(e: *mut Gff4Editor, s: *const dl_g4s, label: u32, values: *const f32, count: u32) -> i32;
        pub fn dl_g4e_new(gff: *const Gff4) -> *mut Gff4Editor;
        pub fn dl_g4e_free(e: *mut Gff4Editor);
        pub fn dl_g4e_number(e: *mut Gff4Editor, s: *const dl_g4s, label: u32, value: i64) -> i32;
        pub fn dl_g4e_string(e: *mut Gff4Editor, s: *const dl_g4s, label: u32, text: *const c_char) -> i32;
        pub fn dl_g4e_tlk(e: *mut Gff4Editor, s: *const dl_g4s, label: u32, strref: u32, text: *const c_char) -> i32;
        pub fn dl_g4e_bytes(e: *const Gff4Editor, out: *mut *const u8) -> usize;

        pub fn dl_area_grade_of(index: *const Index, area: i32, out: *mut dl_area_grade) -> i32;
        pub fn dl_table_number(
            index: *const Index,
            table: *const c_char,
            id: i32,
            column: *const c_char,
            out: *mut f64,
        ) -> i32;

        pub fn dl_image_decode(data: *const u8, len: usize, side_most: u32, normals: i32) -> *mut Image;
        pub fn dl_image_free(image: *mut Image);
        pub fn dl_image_width(image: *const Image) -> u32;
        pub fn dl_image_height(image: *const Image) -> u32;
        pub fn dl_image_pixels(image: *const Image) -> *const u8;
    }

    // A visual effect and a clip's events (native/daolib_shim.h's last sections).

    pub type Effect = Opaque;
    pub type Events = Opaque;
    pub type Collision = Opaque;
    pub type Shapes = Opaque;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_shape {
        pub kind: i32,
        pub position: [f32; 3],
        pub rotation: [f32; 4],
        pub dimensions: [f32; 3],
        pub radius: f32,
        pub height: f32,
        pub allow_emitter_spawn: i32,
        pub volume: f32,
        pub mask: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_tree_object {
        pub kind: i32,
        pub position: [f32; 3],
        pub dimensions: [f32; 3],
        pub angles: [f32; 3],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_tree_instance {
        pub objects: *const dl_tree_object,
        pub count: usize,
        pub at: [f32; 3],
        pub yaw: f32,
        pub scale: f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_geometry {
        pub kind: i32,
        pub a: [f32; 3],
        pub b: [f32; 3],
        pub rotation: [f32; 4],
        pub radius: f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_controller_move {
        pub centre: [f32; 3],
        pub radius: f32,
        pub height: f32,
        pub motion: [f32; 3],
        pub step: f32,
        pub skin: f32,
        pub slope: f32,
        pub min_distance: f32,
        pub dt: f32,
        pub mask: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_collision_hit {
        pub point: [f32; 3],
        pub distance: f32,
        pub bits0: u32,
        pub prop: i32,
        pub room: i32,
        pub normal: [f32; 3],
        pub sound: i32,
        pub edge_angle: f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_sweep_hit {
        pub t: f32,
        pub point: [f32; 3],
        pub normal: [f32; 3],
        pub bits0: u32,
        pub other: i32,
        pub starts_inside: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct dl_effect_row {
        pub id: i64,
        pub label: [c_char; 64],
        pub kind: [c_char; 8],
        pub model: [c_char; 64],
        pub tree: [c_char; 64],
        pub crust: i32,
        pub fixed_orientation: i32,
        pub align_to_ground: i32,
        pub pause_animate: i32,
        pub sound_impact: [c_char; 128],
        pub sound_duration: [c_char; 128],
        pub sound_cessation: [c_char; 128],
        pub model_count: u32,
        pub models: [[c_char; 64]; 3],
        pub sizes: [f32; 3],
        pub tint: [c_char; 32],
        pub show_in_paper_doll: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_effect_item {
        pub parent: i32,
        pub translation: [f32; 3],
        pub rotation: [f32; 4],
        pub scale: f32,
        pub crust_hook: i32,
        pub has_emitter: i32,
        pub has_light: i32,
        pub export_count: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_emitter {
        pub kind: u32,
        pub birth_rate: f32,
        pub birth_rate_range: f32,
        pub life: f32,
        pub life_range: f32,
        pub scale_range: f32,
        pub initial_speed: f32,
        pub initial_speed_range: f32,
        pub acceleration: f32,
        pub initial_rotation: f32,
        pub initial_rotation_range: f32,
        pub initial_rotation_speed: f32,
        pub initial_rotation_speed_range: f32,
        pub rotational_acceleration: f32,
        pub inv_movement_spread_update_delay: f32,
        pub spawn_spread_x: f32,
        pub spawn_spread_y: f32,
        pub movement_spread_x: f32,
        pub movement_spread_y: f32,
        pub gravity_multiplier: f32,
        pub world_axis_acceleration: [f32; 3],
        pub object_space_acceleration: i32,
        pub birth_rate_per_meter: i32,
        pub link_particles_together: i32,
        pub update_only_when_visible: i32,
        pub inherit_velocity_instead_of_pos: i32,
        pub orientation_behavior: u32,
        pub particle_inheritance: u32,
        pub flipbook_type: u32,
        pub flipbook_frames_per_second: f32,
        pub flipbook_rows: u32,
        pub flipbook_columns: u32,
        pub flipbook_random_start_frame: i32,
        pub target_attraction: f32,
        pub target_radius: f32,
        pub kill_particle_when_target_hit: i32,
        pub has_mesh_particle: i32,
        pub age_map_colour_multiplier: [f32; 4],
        pub age_map_scale_x_multiplier: f32,
        pub age_map_scale_y_multiplier: f32,
        pub age_key_count: u32,
        pub volume_type: i32,
        pub spawn_within_volume: i32,
        pub invert_volume_normals: i32,
        pub normals_as_direction: i32,
        pub volume_radius: f32,
        pub cylinder_length: f32,
        pub cylinder_axis: [f32; 3],
        pub box_min: [f32; 3],
        pub box_max: [f32; 3],
        pub uv_distribution_size: u32,
        pub lod: u32,
        pub use_variation_tint: i32,
        pub attach_type: i32,
        pub attach_surface: i32,
        pub attach_use_normal: i32,
        pub is_physics_emitter: i32,
        pub bounciness: f32,
        pub friction: f32,
        pub mesh_up_axis: [f32; 3],
        pub mesh_roll_axis: [f32; 3],
        pub spawn_direction_tracks_target: i32,
        pub can_particles_splat: i32,
        pub splat_width: f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_splat {
        pub width: f32,
        pub height: f32,
        pub samples_width: u32,
        pub samples_height: u32,
        pub orientation_range: f32,
        pub life: f32,
        pub flipbook_type: u32,
        pub flipbook_frames_per_second: f32,
        pub flipbook_rows: u32,
        pub flipbook_columns: u32,
        pub flipbook_random_start_frame: i32,
        pub hold_last_frame: i32,
        pub colour_multiplier: [f32; 4],
        pub age_key_count: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_age_key {
        pub life_elapsed: f32,
        pub scale_x: f32,
        pub scale_y: f32,
        pub colour: [f32; 4],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_effect_light {
        pub colour: [f32; 4],
        pub radius: f32,
        pub intensity_variation: f32,
        pub intensity_period: f32,
        pub intensity_period_delta: f32,
        pub affect_domain: u32,
        pub use_variation_tint: i32,
    }

    unsafe extern "C" {
        pub fn dl_effect_row_of(index: *const Index, id: i64, out: *mut dl_effect_row) -> i32;
        pub fn dl_effect_parse(data: *const u8, len: usize) -> *mut Effect;
        pub fn dl_effect_free(effect: *mut Effect);
        pub fn dl_effect_presimulate_time(effect: *const Effect) -> f32;
        pub fn dl_effect_remote_material(
            effect: *const Effect,
            tint: *mut f32,
            falloff: *mut f32,
            invert: *mut i32,
            alpha: *mut f32,
        ) -> i32;
        pub fn dl_effect_remote_decal(effect: *const Effect) -> *const c_char;
        pub fn dl_effect_item_count(effect: *const Effect) -> u32;
        pub fn dl_effect_item_at(effect: *const Effect, item: u32, out: *mut dl_effect_item) -> i32;
        pub fn dl_effect_item_name(effect: *const Effect, item: u32) -> *const c_char;
        pub fn dl_effect_item_kind(effect: *const Effect, item: u32) -> *const c_char;
        pub fn dl_effect_export_name(effect: *const Effect, item: u32, at: u32) -> *const c_char;
        pub fn dl_effect_export_parameter(effect: *const Effect, item: u32, at: u32) -> u32;
        pub fn dl_effect_emitter(effect: *const Effect, item: u32, out: *mut dl_emitter) -> i32;
        pub fn dl_effect_emitter_text(effect: *const Effect, item: u32, which: u32) -> *const c_char;
        pub fn dl_effect_emitter_splat(effect: *const Effect, item: u32, out: *mut dl_splat) -> i32;
        pub fn dl_effect_emitter_splat_age_map(effect: *const Effect, item: u32, out: *mut dl_age_key) -> i32;
        pub fn dl_effect_emitter_age_map(effect: *const Effect, item: u32, out: *mut dl_age_key) -> i32;
        pub fn dl_effect_light_of(effect: *const Effect, item: u32, out: *mut dl_effect_light) -> i32;
        pub fn dl_effect_volume_mesh(
            effect: *const Effect,
            item: u32,
            points: *mut *const f32,
            indices: *mut *const u16,
            index_count: *mut u32,
        ) -> u32;
        pub fn dl_events_parse(data: *const u8, len: usize) -> *mut Events;
        pub fn dl_events_free(events: *mut Events);
        pub fn dl_events_count(events: *const Events) -> u32;
        pub fn dl_events_event(events: *const Events, at: u32, time: *mut f64, id: *mut u32, target: *mut u32) -> i32;
        pub fn dl_events_text(events: *const Events, at: u32) -> *const c_char;

        pub fn dl_shapes_parse(phy: *const u8, len: usize) -> *mut Shapes;
        pub fn dl_shapes_free(shapes: *mut Shapes);
        pub fn dl_shapes_count(shapes: *const Shapes) -> u32;
        pub fn dl_shapes_at(shapes: *const Shapes, at: u32, out: *mut dl_shape) -> i32;
        pub fn dl_shapes_node(shapes: *const Shapes, at: u32) -> *const c_char;
        pub fn dl_geometry_ray(
            geometry: *const dl_geometry,
            from: *const f32,
            direction: *const f32,
            reach: f32,
            distance: *mut f32,
        ) -> i32;
        pub fn dl_geometry_overlaps_sphere(geometry: *const dl_geometry, centre: *const f32, radius: f32) -> i32;
        pub fn dl_geometry_overlaps(a: *const dl_geometry, b: *const dl_geometry) -> i32;
        pub fn dl_collision_new() -> *mut Collision;
        pub fn dl_collision_free(collision: *mut Collision);
        pub fn dl_collision_add_level(collision: *mut Collision, opf: *const u8, len: usize) -> i64;
        pub fn dl_collision_add_trees(collision: *mut Collision, trees: *const dl_tree_instance, count: usize) -> i64;
        pub fn dl_collision_add_prop(
            collision: *mut Collision,
            phy: *const u8,
            len: usize,
            mmh: *const u8,
            mmh_len: usize,
            at: *const f32,
            turn: *const f32,
        ) -> i64;
        pub fn dl_collision_prop_enable(collision: *mut Collision, prop: u32, enabled: i32);
        pub fn dl_collision_prop_set_mask(collision: *mut Collision, prop: u32, mask: u32);
        pub fn dl_collision_prop_own_mask(collision: *const Collision, prop: u32) -> u32;
        pub fn dl_collision_prop_trigger_overlaps(
            collision: *const Collision,
            prop: u32,
            feet: *const f32,
            radius: f32,
            height: f32,
            centre_above: f32,
            margin: f32,
            mask_bit: u32,
            out: *mut u32,
            capacity: u32,
        ) -> u32;
        pub fn dl_collision_prop_node_count(collision: *const Collision, prop: u32) -> u32;
        pub fn dl_collision_prop_node(collision: *const Collision, prop: u32, at: u32) -> *const c_char;
        pub fn dl_collision_prop_set_node_pose(
            collision: *mut Collision,
            prop: u32,
            node: *const c_char,
            turn: *const f32,
            at: *const f32,
        );
        pub fn dl_collision_triangle_count(collision: *const Collision) -> u64;
        pub fn dl_collision_level_meets(collision: *const Collision, mask: u32) -> i32;
        pub fn dl_collision_cast(
            collision: *const Collision,
            from: *const f32,
            to: *const f32,
            mask: u32,
            hit: *mut dl_collision_hit,
        ) -> i32;
        pub fn dl_collision_overlap_capsule(
            collision: *const Collision,
            feet: *const f32,
            radius: f32,
            height: f32,
            centre_above: f32,
            mask: u32,
        ) -> i32;
        pub fn dl_collision_overlap_sphere(
            collision: *const Collision,
            centre: *const f32,
            radius: f32,
            mask: u32,
        ) -> i32;
        pub fn dl_collision_sweep_capsule(
            collision: *const Collision,
            from: *const f32,
            to: *const f32,
            radius: f32,
            height: f32,
            mask: u32,
            centre: *mut f32,
        ) -> i32;
        pub fn dl_collision_sweep_first(
            collision: *const Collision,
            p0: *const f32,
            height: f32,
            radius: f32,
            motion: *const f32,
            mask: u32,
            others: *const f32,
            count: u32,
            hit: *mut dl_sweep_hit,
        ) -> i32;
        pub fn dl_collision_sweep_static(
            collision: *const Collision,
            centre: *const f32,
            radius: f32,
            motion: *const f32,
            hit: *mut dl_sweep_hit,
        ) -> i32;
        pub fn dl_collision_room_at(collision: *const Collision, at: *const f32) -> i32;
        pub fn dl_collision_room_hits(
            collision: *const Collision,
            at: *const f32,
            rooms: *mut i32,
            capacity: u32,
        ) -> u32;
        pub fn dl_collision_controller_move(
            collision: *mut Collision,
            movement: *const dl_controller_move,
            others: *const f32,
            count: u32,
            centre: *mut f32,
            flags: *mut u32,
        ) -> i32;
        pub fn dl_collision_cast_all(
            collision: *const Collision,
            from: *const f32,
            to: *const f32,
            mask: u32,
            hits: *mut dl_collision_hit,
            capacity: u32,
        ) -> u32;
        pub fn dl_collision_cast_all_front(
            collision: *const Collision,
            from: *const f32,
            to: *const f32,
            mask: u32,
            hits: *mut dl_collision_hit,
            capacity: u32,
        ) -> u32;
    }
}

/// A failure the shim reported, with its sentence.
#[derive(Debug, Clone)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl Error {
    /// What the shim's sentence begins with when core threw `ReadError` (DAOLib b2f1c21): a file that is there but
    /// whose open or read failed, which the shim catches at its entry points and names in `dl_last_error`.
    pub const READ_ERROR_PREFIX: &'static str = "read error: ";

    /// Whether this is such a file that could not be read, as against one that is not there or does not parse. A caller
    /// treating a failed read as "absent" would hide it (an item's .uti unread leaves the creature without its armour).
    pub fn is_read_error(&self) -> bool {
        self.0.starts_with(Self::READ_ERROR_PREFIX)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn last_error() -> Error {
    Error(text(unsafe { ffi::dl_last_error() }))
}

fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn c_path(path: Option<&Path>) -> CString {
    CString::new(path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()).unwrap_or_default()
}

macro_rules! handle {
    ($name:ident, $raw:ty, $free:path) => {
        pub struct $name(*mut $raw);
        // Each handle is immutable after it's made, and the core reads it without shared state.
        unsafe impl Send for $name {}
        unsafe impl Sync for $name {}
        impl Drop for $name {
            fn drop(&mut self) {
                unsafe { $free(self.0) }
            }
        }
    };
}

handle!(Index, ffi::Index, ffi::dl_index_free);
handle!(Mesh, ffi::Mesh, ffi::dl_mesh_free);
handle!(Model, ffi::Model, ffi::dl_model_free);
handle!(Room, ffi::Room, ffi::dl_room_free);
handle!(RoomAnimTree, ffi::RoomAnimTree, ffi::dl_room_anim_tree_free);
handle!(Mao, ffi::Mao, ffi::dl_mao_free);
handle!(Materials, ffi::Materials, ffi::dl_materials_free);
handle!(Gff4, ffi::Gff4, ffi::dl_gff4_free);
handle!(Gff3, ffi::Gff3, ffi::dl_gff3_free);
handle!(Creature, ffi::Template, ffi::dl_template_free);
handle!(Item, ffi::Template, ffi::dl_template_free);
handle!(Placeable, ffi::Template, ffi::dl_template_free);
handle!(Store, ffi::Template, ffi::dl_template_free);
handle!(Trigger, ffi::Template, ffi::dl_template_free);

/// The player's Documents folder as the game finds it (the known folder, following a redirection such as
/// OneDrive's); none where Windows gives none.
pub fn documents_folder() -> Option<std::path::PathBuf> {
    let found = text(unsafe { ffi::dl_documents_folder() });
    (!found.is_empty()).then(|| std::path::PathBuf::from(found))
}

/// The player's profile, the one folder the game keeps its settings, characters and saves in: `BioWare\Dragon Age` under the
/// Documents folder ([`documents_folder`]); PARAGON_DOCUMENTS names another in its place (a test's scratch profile).
pub fn profile_folder() -> Option<std::path::PathBuf> {
    std::env::var_os("PARAGON_DOCUMENTS")
        .map(std::path::PathBuf::from)
        .or_else(|| documents_folder().map(|d| d.join("BioWare").join("Dragon Age")))
}

/// An add-in AddIns.xml lists (core's `AddIn`, what the add-in manager's `AddInRecord` holds): its name and its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddInRecord {
    /// The record's name (+0x1C): "PRC_CP1_Cailan".
    pub name: String,
    /// Its title in the game's language (`AddInRecord::GetLocalizedText` 0x005EDEE0, core's `TitleIn`): the Title's text
    /// in the Locale, en-us's for a Locale it has no slot for, never the DefaultText; empty where it has none.
    pub title: String,
}

impl Index {
    /// Reads an install: every source, every archive's directory, in the game's order.
    /// `cache` keeps the directories between runs (seconds saved each start).
    pub fn build(game: &Path, documents: Option<&Path>, cache: Option<&Path>) -> Result<Self> {
        Self::build_with_copies(game, documents, cache, None)
    }

    /// [`Index::build`] with a local folder of plain copies of the archives core cannot read (the add-ins'),
    /// laid out `<folder>/<add-in uid>/<the archive's path, full name>/<file>` (core's
    /// `install::Options::archiveCopies`, DAOLib #211): each copy stays the archive's, at its place in the
    /// order; only its bytes come from the plain file. The folder is the player's own; nothing in the
    /// repository makes it.
    pub fn build_with_copies(
        game: &Path,
        documents: Option<&Path>,
        cache: Option<&Path>,
        copies: Option<&Path>,
    ) -> Result<Self> {
        let _phase = profile::phase("core Index::build");
        let (g, d, c, k) = (c_path(Some(game)), c_path(documents), c_path(cache), c_path(copies));
        let folder = CString::new(texture_folder()).expect("a folder name has no NUL");
        let language = CString::new(language()).expect("a language has no NUL");
        let voice = CString::new(voice()).expect("a language has no NUL");
        let campaign = CString::new(campaign()).expect("a campaign has no NUL");
        let raw = unsafe {
            ffi::dl_index_build_options(
                g.as_ptr(),
                d.as_ptr(),
                c.as_ptr(),
                k.as_ptr(),
                folder.as_ptr(),
                language.as_ptr(),
                voice.as_ptr(),
                campaign.as_ptr(),
            )
        };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    /// Whether an add-in is installed, enabled in AddIns.xml and wholly readable (core's `Index::Whole`):
    /// what the scripts' GetPRCEnabled and IsPackageLoaded ask. `uid` in any case ("DAO_PRC_CP_1").
    pub fn whole(&self, uid: &str) -> bool {
        let Ok(uid) = std::ffi::CString::new(uid) else {
            return false;
        };
        unsafe { ffi::dl_index_whole(self.0, uid.as_ptr()) != 0 }
    }

    /// How many add-ins AddIns.xml lists (the exe's add-in manager's list, which `IsPRCAvailable` counts).
    pub fn addin_count(&self) -> u32 {
        unsafe { ffi::dl_index_addin_count(self.0) }
    }

    /// The add-ins AddIns.xml lists, in its order (the add-in manager's records, which the credits' entries walk, 0x0064D7A0):
    /// each one's name (the record's +0x1C) and title in the game's language ([`language`], the options' Locale as
    /// `AddInRecord::GetLocalizedText` 0x005EDEE0 takes it).
    pub fn addins(&self) -> Vec<AddInRecord> {
        self.addins_in(&language())
    }

    /// [`Index::addins`] with the options' Locale given: `AddInRecord::GetLocalizedText` (0x005EDEE0) lowercases it (A to
    /// Z only, 0x004C3970) and takes the title slot of the language it names whole (fr-fr, it-it, de-de, es-es, pl-pl,
    /// ru-ru, pseudo, cs-cz, hu-hu; 0x005EDF5F to 0x005EE051), en-us's for any other (0x005EE059), as the slot stands:
    /// empty where the Title has no text in it, never the DefaultText (core's `TitleIn`).
    pub fn addins_in(&self, locale: &str) -> Vec<AddInRecord> {
        let locale = CString::new(locale).expect("a language has no NUL");
        (0..self.addin_count())
            .map(|at| unsafe {
                AddInRecord {
                    name: text(ffi::dl_index_addin_name(self.0, at)),
                    title: text(ffi::dl_index_addin_title(self.0, at, locale.as_ptr())),
                }
            })
            .collect()
    }

    /// Every resource's name, lower case, sorted.
    pub fn names(&self) -> impl Iterator<Item = String> + '_ {
        let count = unsafe { ffi::dl_index_resource_count(self.0) };
        (0..count).map(move |i| text(unsafe { ffi::dl_index_resource_name(self.0, i) }))
    }

    /// Whether [`Index::read`] finds a copy of the resource to read (the read itself can still fail).
    pub fn has(&self, name: &str) -> bool {
        let Ok(name) = CString::new(name) else { return false };
        unsafe { ffi::dl_index_has(self.0, name.as_ptr()) != 0 }
    }

    /// The path of the first copy the game takes that is a file of its own (a Bink movie: the engine finds those among
    /// its folder sources, never in an archive).
    pub fn file(&self, name: &str) -> Option<std::path::PathBuf> {
        let name = CString::new(name).ok()?;
        let n = unsafe { ffi::dl_index_file(self.0, name.as_ptr(), std::ptr::null_mut(), 0) };
        if n == 0 {
            return None;
        }
        let mut out = vec![0u8; n + 1];
        let n = unsafe { ffi::dl_index_file(self.0, name.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
        out.truncate(n);
        String::from_utf8(out).ok().map(std::path::PathBuf::from)
    }

    /// The bytes of the copy the game takes (a level's own copies count).
    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let _phase = profile::phase("core Index::read");
        let name = CString::new(name).map_err(|_| Error("a name with a NUL".into()))?;
        let raw = unsafe { ffi::dl_index_read(self.0, name.as_ptr()) };
        Self::bytes_of(raw)
    }

    /// The bytes of the copy the game takes with no DAOLib plugin installed: what the vanilla path's frame effects are
    /// made of, where a plugin (DAOElgaraShaders) overrides them with passes of its own.
    pub fn read_shipped(&self, name: &str) -> Result<Vec<u8>> {
        let name = CString::new(name).map_err(|_| Error("a name with a NUL".into()))?;
        let raw = unsafe { ffi::dl_index_read_shipped(self.0, name.as_ptr()) };
        Self::bytes_of(raw)
    }

    fn bytes_of(raw: *mut ffi::Bytes) -> Result<Vec<u8>> {
        if raw.is_null() {
            return Err(last_error());
        }
        // A resource of no length has no data to point at (the shim hands back null), and a slice may not be made of a
        // null pointer whatever its length.
        let (data, len) = unsafe { (ffi::dl_bytes_data(raw), ffi::dl_bytes_len(raw)) };
        let bytes = if data.is_null() || len == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(data, len) }.to_vec()
        };
        unsafe { ffi::dl_bytes_free(raw) };
        Ok(bytes)
    }
}

/// D3DDECLUSAGE: what a vertex element is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Usage {
    Position = 0,
    BlendWeight = 1,
    BlendIndices = 2,
    Normal = 3,
    TexCoord = 5,
    Tangent = 6,
    Binormal = 7,
    Color = 10,
}

impl Mesh {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Mesh::parse");
        let raw = unsafe { ffi::dl_mesh_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    pub fn chunk_count(&self) -> u32 {
        unsafe { ffi::dl_mesh_chunk_count(self.0) }
    }

    pub fn chunk_name(&self, chunk: u32) -> String {
        text(unsafe { ffi::dl_mesh_chunk_name(self.0, chunk) })
    }

    pub fn vertex_count(&self, chunk: u32) -> u32 {
        unsafe { ffi::dl_mesh_chunk_vertex_count(self.0, chunk) }
    }

    /// An element's value per vertex as four floats, or None if the chunk has none.
    pub fn floats(&self, chunk: u32, usage: Usage, usage_index: u8) -> Option<Vec<[f32; 4]>> {
        let mut out = vec![[0f32; 4]; self.vertex_count(chunk) as usize];
        let ok = unsafe { ffi::dl_mesh_chunk_floats(self.0, chunk, usage as u8, usage_index, out.as_mut_ptr().cast()) };
        (ok != 0).then_some(out)
    }

    /// The chunk's box as the file keeps it (the least corner, the most), none where the chunk has none.
    pub fn bounds(&self, chunk: u32) -> Option<([f32; 3], [f32; 3])> {
        let mut out = [0f32; 6];
        let ok = unsafe { ffi::dl_mesh_chunk_bounds(self.0, chunk, out.as_mut_ptr()) };
        (ok != 0).then(|| ([out[0], out[1], out[2]], [out[3], out[4], out[5]]))
    }

    /// An element's D3DDECLTYPE, or None if the chunk has none.
    pub fn format(&self, chunk: u32, usage: Usage, usage_index: u8) -> Option<u8> {
        u8::try_from(unsafe { ffi::dl_mesh_chunk_format(self.0, chunk, usage as u8, usage_index) }).ok()
    }

    pub fn blend_indices(&self, chunk: u32) -> Option<Vec<[i16; 4]>> {
        let mut out = vec![[0i16; 4]; self.vertex_count(chunk) as usize];
        let ok = unsafe { ffi::dl_mesh_chunk_blend_indices(self.0, chunk, out.as_mut_ptr().cast()) };
        (ok != 0).then_some(out)
    }

    /// The chunk's triangles, three indices each into its own vertices.
    pub fn indices(&self, chunk: u32) -> Result<Vec<u32>> {
        let mut out = vec![0u32; unsafe { ffi::dl_mesh_chunk_index_count(self.0, chunk) } as usize];
        let ok = unsafe { ffi::dl_mesh_chunk_indices(self.0, chunk, out.as_mut_ptr()) };
        if ok != 0 { Ok(out) } else { Err(last_error()) }
    }
}

/// A cloth's attachment (core's model::ClothAttachment), as `PhysicsCloth::AttachToShapes` (0x008304F0) reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClothAttachment {
    /// MMHClothAttachmentType: 1 in the banners.
    pub kind: u32,
    /// MMHClothAttachmentVertexID, None for the file's null.
    pub vertex: Option<u32>,
    /// MMHClothAttachmentFlagTwoWayAttachment: bit 0 of the flags handed to PhysX.
    pub two_way: bool,
    /// MMHClothAttachmentFlagTearableAttachment: bit 1 of those flags.
    pub tearable: bool,
    /// MMHClothAttachmentShapeName: the object's shape a type-2 or type-3 attachment names, "" for none.
    pub shape: String,
    /// MMHClothAttachmentLocalPos: where in that shape's frame a type-3 vertex is attached, where the file has one.
    pub local_position: Option<[f32; 3]>,
}

/// A cloth node's cloth (core's model::Cloth): the parts of PhysX 2.x's NxClothDesc the simulation uses, with the mesh
/// at rest in the node's frame.
#[derive(Clone, Debug)]
pub struct Cloth {
    /// MMHMaterialObject, the .mao with no extension.
    pub material: String,
    pub stretching_stiffness: f32,
    pub bending_stiffness: f32,
    pub damping: f32,
    pub density: f32,
    pub solver_iterations: u32,
    pub external_acceleration: [f32; 3],
    /// The flag fields as bits, see [`Cloth::GRAVITY`] and the others.
    pub flags: u32,
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub attachments: Vec<ClothAttachment>,
}

impl Cloth {
    pub const GRAVITY: u32 = 1 << 5;
    pub const BENDING: u32 = 1 << 6;
    pub const DAMPING: u32 = 1 << 8;
}

/// A node of a model's tree.
#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub kind: String,
    pub parent: Option<usize>,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: f32,
    pub bone: Option<u32>,
    pub mesh: Option<MeshRef>,
    /// A weapon trail node's (wtrl) streak.
    pub trail: Option<WeaponTrail>,
}

/// A weapon trail node's material and how long a streak it draws (core's model::WeaponTrail).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponTrail {
    /// MMHMaterialObject, the .mao with no extension.
    pub material: String,
    /// MMHWeapontrailSegmentLength: the edge's length along the node's z, in metres.
    pub segment_length: f32,
    /// MMHWeapontrailDuration, in seconds.
    pub duration: f32,
    /// MMHUseVariationTint.
    pub use_variation_tint: bool,
}

/// A mesh node's chunk, material and bones.
#[derive(Clone, Debug)]
pub struct MeshRef {
    pub chunk: String,
    pub material: String,
    pub part: String,
    pub bones_used: Vec<i32>,
    /// MMHMeshCutAway: a mesh the area's cutoff fades and hides (a roof, an upper floor).
    pub cut_away: bool,
    /// MMHUseVariationTint: a visual effect's tint reaches this mesh's material (`Object::SetTint`, 0x00546700).
    pub use_variation_tint: bool,
    /// MMHMeshCastRuntimeShadow (6176): the mesh casts into the sun's shadow maps (`ReadMeshBlueprint` 0x00594F5A into
    /// the blueprint's +0x1A4, the node's casts-shadow slot 0x0055B450; DAOLib #322).
    pub casts_shadow: bool,
}

impl Model {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Model::parse");
        let raw = unsafe { ffi::dl_model_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    pub fn name(&self) -> String {
        text(unsafe { ffi::dl_model_name(self.0) })
    }

    /// The .msh the model's chunks are in, as the file names it.
    pub fn mesh_file(&self) -> String {
        text(unsafe { ffi::dl_model_mesh_file(self.0) })
    }

    /// The nodes in the file's order, each before its children.
    pub fn nodes(&self) -> Vec<Node> {
        let count = unsafe { ffi::dl_model_node_count(self.0) };
        (0..count)
            .map(|i| {
                let mut raw = ffi::dl_node::default();
                unsafe { ffi::dl_model_node(self.0, i, &mut raw) };
                let mesh = (raw.has_mesh != 0).then(|| {
                    let mut bones: *const i32 = std::ptr::null();
                    let n = unsafe { ffi::dl_model_node_bones_used(self.0, i, &mut bones) };
                    MeshRef {
                        chunk: text(unsafe { ffi::dl_model_node_chunk(self.0, i) }),
                        material: text(unsafe { ffi::dl_model_node_material(self.0, i) }),
                        part: text(unsafe { ffi::dl_model_node_part(self.0, i) }),
                        bones_used: if n == 0 {
                            Vec::new()
                        } else {
                            unsafe { std::slice::from_raw_parts(bones, n as usize) }.to_vec()
                        },
                        cut_away: raw.cut_away != 0,
                        use_variation_tint: raw.use_variation_tint != 0,
                        casts_shadow: raw.casts_shadow != 0,
                    }
                });
                let trail = (raw.has_trail != 0).then(|| WeaponTrail {
                    material: text(unsafe { ffi::dl_model_node_material(self.0, i) }),
                    segment_length: raw.trail_segment_length,
                    duration: raw.trail_duration,
                    use_variation_tint: raw.trail_use_variation_tint != 0,
                });
                Node {
                    name: text(unsafe { ffi::dl_model_node_name(self.0, i) }),
                    kind: text(unsafe { ffi::dl_model_node_kind(self.0, i) }),
                    parent: usize::try_from(raw.parent).ok(),
                    translation: raw.translation,
                    rotation: raw.rotation,
                    scale: raw.scale,
                    bone: u32::try_from(raw.bone).ok(),
                    mesh,
                    trail,
                }
            })
            .collect()
    }

    /// A cloth node's (nclt) cloth: its NxClothDesc, its attachments and its mesh at rest, in the node's frame. None
    /// for a node that is no cloth or whose mesh is not whole.
    pub fn cloth(&self, node: usize) -> Option<Cloth> {
        let at = u32::try_from(node).ok()?;
        let mut raw = ffi::dl_cloth::default();
        if unsafe { ffi::dl_model_node_cloth(self.0, at, &mut raw) } == 0 {
            return None;
        }
        let mut positions = vec![0f32; raw.vertex_count as usize * 3];
        let mut uvs = vec![0f32; raw.vertex_count as usize * 2];
        let mut indices = vec![0u32; raw.index_count as usize];
        let read = unsafe {
            ffi::dl_model_node_cloth_rest(
                self.0,
                at,
                positions.as_mut_ptr(),
                uvs.as_mut_ptr(),
                indices.as_mut_ptr(),
            )
        };
        if read == 0 {
            return None;
        }
        let attachments = (0..raw.attachment_count)
            .filter_map(|i| {
                let mut out = ffi::dl_cloth_attachment::default();
                if unsafe { ffi::dl_model_node_cloth_attachment_whole(self.0, at, i, &mut out) } == 0 {
                    return None;
                }
                // A shape's name is a model node's: far under this many bytes.
                let mut name: [c_char; 256] = [0; 256];
                unsafe {
                    ffi::dl_model_node_cloth_attachment_shape(self.0, at, i, name.as_mut_ptr(), name.len() as u32);
                }
                Some(ClothAttachment {
                    kind: out.type_,
                    vertex: (out.vertex != u32::MAX).then_some(out.vertex),
                    two_way: out.two_way != 0,
                    tearable: out.tearable != 0,
                    shape: text(name.as_ptr()),
                    local_position: (out.has_local_position != 0).then_some(out.local_position),
                })
            })
            .collect();
        Some(Cloth {
            material: text(unsafe { ffi::dl_model_node_material(self.0, at) }),
            stretching_stiffness: raw.stretching_stiffness,
            bending_stiffness: raw.bending_stiffness,
            damping: raw.damping,
            density: raw.density,
            solver_iterations: raw.solver_iterations,
            external_acceleration: raw.external_acceleration,
            flags: raw.flags,
            positions: positions.as_chunks::<3>().0.to_vec(),
            uvs: uvs.as_chunks::<2>().0.to_vec(),
            indices,
            attachments,
        })
    }

    /// Each bone's node, None for a bone no node carries.
    pub fn bones(&self) -> Vec<Option<usize>> {
        let count = unsafe { ffi::dl_model_bone_count(self.0) };
        (0..count)
            .map(|b| usize::try_from(unsafe { ffi::dl_model_bone_node(self.0, b) }).ok())
            .collect()
    }
}

/// A lightmapped part of a placed model.
#[derive(Clone, Debug)]
pub struct LightmapPart {
    pub part: String,
    pub atlas: String,
    /// u and v offset, u and v scale into the atlas.
    pub offset_scale: [f32; 4],
}

/// A model placed in a room.
#[derive(Clone, Debug)]
pub struct Placed {
    pub file: String,
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub scale: f32,
    pub parts: Vec<LightmapPart>,
    /// EnvModelInstanceID (3320, core's level::Placed::instanceId): the name part of its own lightmap where it has no
    /// atlas (DAOLib dev/MATERIALS.md, "The texture variant"); empty where the file gives none.
    pub instance_id: String,
    /// The values its emitters take by name (core's level::Placed::userParams, DAOLib #212), as
    /// "fire" = (1, 1, 1, 1), in the file's order; a name not given is (0, 0, 0, 1).
    pub user_params: Vec<(String, [f32; 4])>,
    /// EnvModelCutAwayOverride (core's level::Placed::cutAwayOverride, DAOLib #241): 0 none, 1 none of its meshes cut
    /// away, 2 all of them and its effects faded by the area's cutoff (DAOLib dev/CAMERA.md, "Object flag 8").
    pub cut_away_override: u8,
    /// EnvModelDefaultAnimation (3504, core's level::Placed::defaultAnimation, DAOLib #262): the node of its blend tree
    /// it plays from the start, a windmill's wheel turning (`fhec_windmillwhl_0.wind`); empty for none.
    pub default_animation: String,
    /// EnvModelBlendTreeName (3505, core's level::Placed::blendTree): that tree, `<this>.anb`, the room's own
    /// ([`RoomAnimTree`]); empty for none.
    pub blend_tree: String,
}

/// A node of a room's animation tree ([`RoomAnimTree::find`]): its clip, Speed and NoLoop.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomAnimNode {
    /// The clip's file, `fhec_windmillwhl_0.wind.ani`.
    pub clip: String,
    pub speed: f32,
    pub no_loop: bool,
}

impl RoomAnimTree {
    /// A room's animation tree (`<room>.anb` in the level's rim, XML; core's anb::RoomTreeOf, DAOLib #262).
    pub fn parse(xml: &[u8]) -> Result<Self> {
        let raw = unsafe { ffi::dl_room_anim_tree_parse(xml.as_ptr().cast(), xml.len()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    /// The node of a name, in any case (core's RoomTree::Find); none for a name no node with a clip has.
    pub fn find(&self, node: &str) -> Option<RoomAnimNode> {
        let node = CString::new(node).ok()?;
        let (mut speed, mut no_loop) = (0f32, 0i32);
        let clip = unsafe { ffi::dl_room_anim_tree_find(self.0, node.as_ptr(), &mut speed, &mut no_loop) };
        (!clip.is_null()).then(|| RoomAnimNode {
            clip: text(clip),
            speed,
            no_loop: no_loop != 0,
        })
    }
}

/// A SpeedTree tree or grass placed in a room (core's level::PlacedTree, DAOLib #182), in the
/// room's space.
#[derive(Clone, Copy, Debug)]
pub struct PlacedTree {
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub scale: f32,
    /// Its model: an index into the level layout's trees ([`LevelLayout::trees`]).
    pub tree: i32,
    /// Red, green, blue, alpha.
    pub tint: [f32; 4],
    /// The engine's step of how far it is drawn, 0 to 3.
    pub draw_distance: i32,
}

impl Room {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Room::parse");
        let raw = unsafe { ffi::dl_room_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    /// The room's place and turn (x, y, z, w) in the level.
    pub fn transform(&self) -> ([f32; 3], [f32; 4]) {
        let (mut at, mut turn) = ([0f32; 3], [0f32; 4]);
        unsafe { ffi::dl_room_transform(self.0, at.as_mut_ptr(), turn.as_mut_ptr()) };
        (at, turn)
    }

    /// The numbers of the rooms seen from this one.
    pub fn sees(&self) -> Vec<u32> {
        let mut p: *const u32 = std::ptr::null();
        let n = unsafe { ffi::dl_room_sees(self.0, &mut p) };
        if n == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(p, n as usize) }.to_vec()
        }
    }

    /// The numbers of the rooms it opens onto (EnvRoomConnectivityList, 3099); empty in most levels.
    pub fn connects(&self) -> Vec<u32> {
        let mut p: *const u32 = std::ptr::null();
        let n = unsafe { ffi::dl_room_connects(self.0, &mut p) };
        if n == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(p, n as usize) }.to_vec()
        }
    }

    /// EnvRoomLightVisList (3164, core's level::Room::lightVis, DAOLib #243): the rooms its lights reach besides its
    /// own; a single -1 reaches all. Empty where the file has none.
    pub fn light_vis(&self) -> Vec<i32> {
        let mut p: *const i32 = std::ptr::null();
        let n = unsafe { ffi::dl_room_light_vis(self.0, &mut p) };
        if n == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(p, n as usize) }.to_vec()
        }
    }

    pub fn models(&self) -> Vec<Placed> {
        let count = unsafe { ffi::dl_room_model_count(self.0) };
        (0..count)
            .map(|m| {
                let mut raw = ffi::dl_placed::default();
                unsafe { ffi::dl_room_model(self.0, m, &mut raw) };
                let parts = (0..raw.part_count)
                    .map(|p| {
                        let mut offset_scale = [0f32, 0., 1., 1.];
                        unsafe { ffi::dl_room_part_offset_scale(self.0, m, p, offset_scale.as_mut_ptr()) };
                        LightmapPart {
                            part: text(unsafe { ffi::dl_room_part_name(self.0, m, p) }),
                            atlas: text(unsafe { ffi::dl_room_part_atlas(self.0, m, p) }),
                            offset_scale,
                        }
                    })
                    .collect();
                let user_params = (0..unsafe { ffi::dl_room_model_param_count(self.0, m) })
                    .map(|i| {
                        let mut value = [0f32, 0., 0., 1.];
                        let name = text(unsafe { ffi::dl_room_model_param(self.0, m, i, value.as_mut_ptr()) });
                        (name, value)
                    })
                    .collect();
                Placed {
                    file: text(unsafe { ffi::dl_room_model_file(self.0, m) }),
                    at: raw.at,
                    turn: raw.turn,
                    scale: raw.scale,
                    parts,
                    instance_id: text(unsafe { ffi::dl_room_model_instance_id(self.0, m) }),
                    user_params,
                    cut_away_override: raw.cut_away_override,
                    default_animation: text(unsafe { ffi::dl_room_model_default_animation(self.0, m) }),
                    blend_tree: text(unsafe { ffi::dl_room_model_blend_tree(self.0, m) }),
                }
            })
            .collect()
    }

    /// The room's SpeedTree trees and grass.
    pub fn trees(&self) -> Vec<PlacedTree> {
        let count = unsafe { ffi::dl_room_tree_count(self.0) };
        (0..count)
            .map(|t| {
                let mut raw = ffi::dl_placed_tree::default();
                unsafe { ffi::dl_room_tree(self.0, t, &mut raw) };
                PlacedTree {
                    at: raw.at,
                    turn: raw.turn,
                    scale: raw.scale,
                    tree: raw.tree,
                    tint: raw.tint,
                    draw_distance: raw.draw_distance,
                }
            })
            .collect()
    }
}

/// A texture in a material's slot.
#[derive(Clone, Debug)]
pub struct MaoTexture {
    pub slot: String,
    pub resource: String,
    /// RequiresID="true": a texture request, not a texture parameter (the builder's branch at 0x0050789C calls
    /// AddTextureRequest 0x00500DF0, which `paragon_core::rendering::material_instance::add_texture_request` is).
    pub requires_id: bool,
}

/// A material's parameter, as written.
#[derive(Clone, Debug)]
pub struct MaoParameter {
    pub kind: String,
    pub name: String,
    pub value: String,
}

impl Mao {
    pub fn parse(text_bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Mao::parse");
        let raw = unsafe { ffi::dl_mao_parse(text_bytes.as_ptr().cast(), text_bytes.len()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    /// The material definition it uses: "Character.mat".
    pub fn material(&self) -> String {
        text(unsafe { ffi::dl_mao_material(self.0) })
    }

    pub fn semantic(&self) -> String {
        text(unsafe { ffi::dl_mao_semantic(self.0) })
    }

    pub fn textures(&self) -> Vec<MaoTexture> {
        let count = unsafe { ffi::dl_mao_texture_count(self.0) };
        (0..count)
            .map(|i| MaoTexture {
                slot: text(unsafe { ffi::dl_mao_texture_slot(self.0, i) }),
                resource: text(unsafe { ffi::dl_mao_texture_resource(self.0, i) }),
                requires_id: unsafe { ffi::dl_mao_texture_requires_id(self.0, i) } != 0,
            })
            .collect()
    }

    pub fn parameters(&self) -> Vec<MaoParameter> {
        let count = unsafe { ffi::dl_mao_parameter_count(self.0) };
        (0..count)
            .map(|i| MaoParameter {
                kind: text(unsafe { ffi::dl_mao_parameter_type(self.0, i) }),
                name: text(unsafe { ffi::dl_mao_parameter_name(self.0, i) }),
                value: text(unsafe { ffi::dl_mao_parameter_value(self.0, i) }),
            })
            .collect()
    }
}

/// The texture quality set ([`set_texture_quality`]).
pub fn texture_quality() -> i32 {
    TEXTURE_QUALITY.load(std::sync::atomic::Ordering::Relaxed)
}

/// The texture quality option (`VideoOptions.TexturePack`, 0 to 2; the game's `g_textureQuality`, set by
/// `SetTextureQuality` 0x00459060 from `EclipseGame::InitializeGraphics`). 2, the file's default, until set.
static TEXTURE_QUALITY: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(2);

/// Sets the texture quality. Set it before the index is built (it chooses the folder) and before textures are decoded
/// (it chooses the mips skipped); the game reloads every live texture at a change, so a change later is the caller's
/// to follow with its own reloads.
pub fn set_texture_quality(quality: i32) {
    TEXTURE_QUALITY.store(quality, std::sync::atomic::Ordering::Relaxed);
}

/// What the game is taken to be doing, which chooses some of the files it reads (core's `install::Options`): the language
/// (the options' Locale, +0x118: the locale folders, the talk tables), the voice (the options' VOLanguage, +0x140: the
/// voice folders) and the loaded campaign (the module's folders). Set before the index is built.
static LANGUAGE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static VOICE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static CAMPAIGN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Sets the language ("de-de"); an empty one is "en-us".
pub fn set_language(language: &str) {
    *LANGUAGE.lock().unwrap() = Some(language.trim().to_owned()).filter(|l| !l.is_empty());
}

/// The language the index is built for: "en-us" until set.
pub fn language() -> String {
    LANGUAGE.lock().unwrap().clone().unwrap_or_else(|| "en-us".into())
}

/// Sets the voice's language ("en-us"); an empty one is the [`language`]'s.
pub fn set_voice(voice: &str) {
    *VOICE.lock().unwrap() = Some(voice.trim().to_owned()).filter(|l| !l.is_empty());
}

/// The language whose voice folders (`audio\vo\<voice>`, the aliases AUDIO_VO 0x0041058A and CAMP_AUDIO_VO 0x00410916)
/// the game plays: the one set, else the [`language`]'s.
pub fn voice() -> String {
    VOICE.lock().unwrap().clone().unwrap_or_else(language)
}

/// The two languages the game plays in, as `EclipseGame::SetUpFileAliases` (0x0040F000) settles them at start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Languages {
    /// The text's (the options' Locale, +0x118): the talk tables and the locale folders.
    pub locale: String,
    /// The voice's (the options' VOLanguage, +0x140): the voice folders.
    pub voice: String,
}

/// The languages `EclipseGame::SetUpFileAliases` (0x0040F000) settles on (core's `install::SettledLanguages`): `locale`
/// and `voice` as DragonAge.ini gives them, each checked against the install (`ECFileAccess::FindLanguageEntry`
/// 0x00409EA0): the voice against `packages\core\audio\vo`'s entries, the locale as `core_<locale>.tlk` against
/// `packages\core\data\talktables`'s, in any case. One found is kept; else the first found of `setup` (the setup's
/// language, [`setup_language`]) and en-us, else the folder's first entry; a missing or empty folder keeps it as given.
pub fn settled_languages(game: &Path, locale: &str, voice: &str, setup: &str) -> Languages {
    let g = c_path(Some(game));
    let c_string = |s: &str| CString::new(s).unwrap_or_default();
    let (l, v, s) = (c_string(locale), c_string(voice), c_string(setup));
    let (mut locale_out, mut voice_out) = (std::ptr::null(), std::ptr::null());
    unsafe {
        ffi::dl_settled_languages(
            g.as_ptr(),
            l.as_ptr(),
            v.as_ptr(),
            s.as_ptr(),
            &mut locale_out,
            &mut voice_out,
        );
    }
    Languages {
        locale: text(locale_out),
        voice: text(voice_out),
    }
}

/// The language the game's setup recorded (`Language::ReadInstalledCode` 0x00402270 and `CodeToLocaleName` 0x00402390,
/// core's `install::SetupLanguage`), as its code ("de-de"); empty where there is none.
pub fn setup_language() -> String {
    text(unsafe { ffi::dl_setup_language() })
}

/// Sets the campaign ("Single Player", "Awakening" as AddIns.xml's ExtendedModuleUID names it; empty for none).
pub fn set_campaign(campaign: &str) {
    *CAMPAIGN.lock().unwrap() = Some(campaign.to_owned());
}

/// The campaign the index is built for: "Single Player" until set.
pub fn campaign() -> String {
    CAMPAIGN
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_else(|| "Single Player".into())
}

/// The folder of `packages\core\textures` the quality reads: "high" at 2, "medium" otherwise
/// (`ModuleResourceManager::BuildTextureFolders` 0x005FB800).
pub fn texture_folder() -> &'static str {
    if TEXTURE_QUALITY.load(std::sync::atomic::Ordering::Relaxed) == 2 {
        "high"
    } else {
        "medium"
    }
}

/// The mips the quality drops from the top of every texture: `SetTextureQuality` gives `TextureManager::SetMipSkip`
/// (0x00844F70) 2 - (quality != 0), and the loaders (`CreateCompressedTexture2DFromDDS`, the texture manager's field
/// +0xAC counting from 1) drop that less one: one at quality 0, none otherwise.
pub fn mip_skip() -> u32 {
    u32::from(TEXTURE_QUALITY.load(std::sync::atomic::Ordering::Relaxed) == 0)
}

/// The side the loader's mip skip leaves of a DDS file's largest picture, as `Picture::decode`'s `side_most` (0: the
/// largest, nothing skipped). The block-compressed loader stops dropping while a halved side is not a multiple of 4
/// (0x0084BFA0's loop; an uncompressed file is taken alike, INFERRED: that loader, 0x0084B0xx's variants, is unread).
fn skipped_side(dds: &[u8], skip: u32) -> u32 {
    let word = |at: usize| {
        dds.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (Some(height), Some(width)) = (word(12), word(16)) else {
        return 0;
    };
    let mut side = height.max(width);
    let (mut h, mut w) = (height, width);
    for _ in 0..skip {
        let (nh, nw) = (h / 2, w / 2);
        if nh == 0 || nw == 0 || nh % 4 != 0 || nw % 4 != 0 {
            break;
        }
        (h, w, side) = (nh, nw, nh.max(nw));
    }
    if (h, w) == (height, width) { 0 } else { side }
}

/// A texture's picture decoded to plain pixels: rows of red, green, blue, alpha from the top.
#[derive(Clone, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    /// Decodes a DDS file's largest picture less the texture quality's mip skip ([`mip_skip`]). With `normals`, a normal map in the game's layout
    /// (x in alpha, y in green) comes out as x, y, z in red, green and blue.
    pub fn decode(dds: &[u8], normals: bool) -> Result<Self> {
        let _phase = profile::phase("core Picture::decode");
        let side = skipped_side(dds, mip_skip());
        let raw = unsafe { ffi::dl_image_decode(dds.as_ptr(), dds.len(), side, i32::from(normals)) };
        if raw.is_null() {
            return Err(last_error());
        }
        let (width, height) = unsafe { (ffi::dl_image_width(raw), ffi::dl_image_height(raw)) };
        let len = width as usize * height as usize * 4;
        let rgba = unsafe { std::slice::from_raw_parts(ffi::dl_image_pixels(raw), len) }.to_vec();
        unsafe { ffi::dl_image_free(raw) };
        Ok(Self { width, height, rgba })
    }
}

/// A point light of a room's layout, in the layout's space.
#[derive(Clone, Debug)]
pub struct Lamp {
    pub name: String,
    pub at: [f32; 3],
    pub colour: [f32; 3],
    pub radius: f32,
    /// Flicker as the engine's RandomWaveController takes it; a variation of 0 is steady.
    pub variation: f32,
    pub period: f32,
    pub period_delta: f32,
    pub is_static: bool,
    /// What it lights: 2 the level (an _ll layout's lamps), 1 figures alone (an _lc layout's).
    pub affect_domain: u8,
    pub can_be_occluded: bool,
    /// The blueprint's Version: 0 for most; 38 of the 9024 lamps of the install's room layouts are not (Version 1 scores by
    /// its brightness, render-32 item 3).
    pub version: u8,
}

/// A light probe of a room's layout.
#[derive(Clone, Debug)]
pub struct Probe {
    pub at: [f32; 3],
    /// Its reflection cube's file.
    pub cube: String,
    /// Red, green and blue 4x4 irradiance matrices; all 0 where never baked.
    pub irradiance: [f32; 48],
}

/// A stage's (`.stg`) place, in the stage's frame (core's stage::Place).
#[derive(Clone, Debug, PartialEq)]
pub struct StagePlace {
    pub tag: String,
    pub position: [f32; 3],
    /// A quaternion (x, y, z, w).
    pub orientation: [f32; 4],
    /// The tag of the camera that frames it.
    pub default_camera: String,
}

/// A stage's camera, in the stage's frame (core's stage::Camera).
#[derive(Clone, Debug, PartialEq)]
pub struct StageCamera {
    pub tag: String,
    pub position: [f32; 3],
    /// A quaternion (x, y, z, w); the camera looks along its local +Y.
    pub orientation: [f32; 4],
    /// StageCameraFOV, degrees, as the file has it.
    pub fov: f32,
    pub looking_from: String,
    pub looking_at: String,
    pub looking_at_second: String,
    pub looking_at_type: u8,
}

/// A stage (`.stg`): the places a cutscene's actors are put at and the cameras it cuts to
/// (core's stage::StageOf, DAOLib #196; dev/CUTSCENES.md).
#[derive(Clone, Debug, Default)]
pub struct Stage {
    pub places: Vec<StagePlace>,
    pub cameras: Vec<StageCamera>,
}

impl Stage {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Stage::parse");
        let raw = unsafe { ffi::dl_stage_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let places = (0..unsafe { ffi::dl_stage_place_count(raw) })
            .filter_map(|i| {
                // SAFETY: a plain C struct of numbers and pointers, all zero a valid value.
                let mut p: ffi::dl_stage_place = unsafe { std::mem::zeroed() };
                (unsafe { ffi::dl_stage_place_at(raw, i, &mut p) } != 0).then(|| StagePlace {
                    tag: text(p.tag),
                    position: p.position,
                    orientation: p.orientation,
                    default_camera: text(p.default_camera),
                })
            })
            .collect();
        let cameras = (0..unsafe { ffi::dl_stage_camera_count(raw) })
            .filter_map(|i| {
                // SAFETY: as above.
                let mut c: ffi::dl_stage_camera = unsafe { std::mem::zeroed() };
                (unsafe { ffi::dl_stage_camera_at(raw, i, &mut c) } != 0).then(|| StageCamera {
                    tag: text(c.tag),
                    position: c.position,
                    orientation: c.orientation,
                    fov: c.fov,
                    looking_from: text(c.looking_from),
                    looking_at: text(c.looking_at),
                    looking_at_second: text(c.looking_at_second),
                    looking_at_type: c.looking_at_type,
                })
            })
            .collect();
        unsafe { ffi::dl_stage_free(raw) };
        Ok(Self { places, cameras })
    }

    /// A place by its tag, exactly, as core's FindPlace.
    pub fn place(&self, tag: &str) -> Option<&StagePlace> {
        self.places.iter().find(|p| p.tag == tag)
    }

    /// A camera by its tag, exactly, as core's FindCamera.
    pub fn camera(&self, tag: &str) -> Option<&StageCamera> {
        self.cameras.iter().find(|c| c.tag == tag)
    }
}

/// A room's layout (`<level>_<room>_ll.mmh`): its lamps, ambient light and probes.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub lamps: Vec<Lamp>,
    pub ambient: Option<[f32; 3]>,
    pub probes: Vec<Probe>,
}

impl Layout {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Layout::parse");
        let raw = unsafe { ffi::dl_layout_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let lamps = (0..unsafe { ffi::dl_layout_lamp_count(raw) })
            .map(|i| {
                let mut lamp = ffi::dl_lamp::default();
                unsafe { ffi::dl_layout_lamp(raw, i, &mut lamp) };
                Lamp {
                    name: text(unsafe { ffi::dl_layout_lamp_name(raw, i) }),
                    at: lamp.at,
                    colour: lamp.colour,
                    radius: lamp.radius,
                    variation: lamp.variation,
                    period: lamp.period,
                    period_delta: lamp.period_delta,
                    is_static: lamp.is_static != 0,
                    affect_domain: lamp.affect_domain as u8,
                    can_be_occluded: lamp.can_be_occluded != 0,
                    version: lamp.version as u8,
                }
            })
            .collect();
        let mut colour = [0f32; 3];
        let ambient = (unsafe { ffi::dl_layout_ambient(raw, colour.as_mut_ptr()) } != 0).then_some(colour);
        let probes = (0..unsafe { ffi::dl_layout_probe_count(raw) })
            .map(|i| {
                let mut probe = ffi::dl_probe {
                    at: [0.0; 3],
                    irradiance: [0.0; 48],
                };
                unsafe { ffi::dl_layout_probe(raw, i, &mut probe) };
                Probe {
                    at: probe.at,
                    cube: text(unsafe { ffi::dl_layout_probe_cube(raw, i) }),
                    irradiance: probe.irradiance,
                }
            })
            .collect();
        unsafe { ffi::dl_layout_free(raw) };
        Ok(Self { lamps, ambient, probes })
    }
}

/// The render states in the engine's order (core's `sta::DeviceState`).
pub const STATE_COUNT: usize = 51;
/// A stage's sampler states (core's `sta::SamplerType`).
pub const SAMPLER_STATE_COUNT: usize = 12;
/// The sampler stages.
pub const SAMPLER_STAGES: usize = 16;

/// A pass's effective render state (DAOLib #295, `sta::Effective`): the defaults' values with the pass's named ones over
/// them, each in the engine's own code (`sta::DeviceValue`, `sta::SamplerValue`), `None` where nothing sets it.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderState {
    /// By `sta::DeviceState`: 0 ZEnable, 3 ZWriteEnable, 5 SrcBlend, 6 DestBlend, 7 CullMode, 8 ZFunc, 11 AlphaBlendEnable,
    /// 32 ColorWriteMask, 33 BlendOp, 47 SeparateAlphaBlendEnable, 48 SrcBlendAlpha, 49 DestBlendAlpha, 50 BlendOpAlpha.
    pub device: [Option<u32>; STATE_COUNT],
    /// By stage, then `sta::SamplerType`: 0 AddressU, 1 AddressV, 2 AddressW, 3 MagFilter, 4 MinFilter, 5 MipFilter.
    pub samplers: [[Option<u32>; SAMPLER_STATE_COUNT]; SAMPLER_STAGES],
}

/// A parameter of a pass, with the definition's default.
#[derive(Clone, Debug)]
pub struct PassParameter {
    pub name: String,
    pub kind: String,
    /// As written ("0 0 1.5 1.5", "Default_Missing"); empty where the definition gives none.
    pub default: String,
    /// What the parameter holds where the material object gives none (ApplyParamDefaults, 0x005028C0): the numbers
    /// separated by spaces, a texture's default name; empty for an internal parameter.
    pub unset: String,
    /// Filled by the engine (a matrix, a shadow map), not by the material.
    pub internal: bool,
    /// For a texture its pass's pixel shader samples, its sampler there; `None` for any other parameter.
    pub sampler: Option<TextureSampler>,
}

/// A texture's sampler in a pass: the unit its pixel shader binds it to (its Stage, else the register its SamplerName
/// has in the shader: `MaterialPass::ResolveParameters` 0x00505150) and that unit's sampler states as the pass's state
/// sets them (core's `sta::Effective`, the state's entries by sampler name placed at the shader's units).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureSampler {
    pub unit: u8,
    /// By `sta::SamplerType` (0 AddressU, 1 AddressV, 2 AddressW, 3 MagFilter, 4 MinFilter, 5 MipFilter, 11
    /// BorderColor), each in the engine's code (`sta::SamplerValue`); `None` where nothing sets it.
    pub states: [Option<u32>; SAMPLER_STATE_COUNT],
}

/// The pass a material object draws with: its shaders, render state and parameters.
#[derive(Clone, Debug)]
pub struct Pass {
    pub vertex_shader: String,
    pub pixel_shader: String,
    pub state: String,
    pub render_class: String,
    pub parameters: Vec<PassParameter>,
}

impl Materials {
    /// Opens an install's material definitions (packages/core/data/materials.erf).
    pub fn open(game: &Path) -> Result<Self> {
        let _phase = profile::phase("core Materials::open");
        let g = c_path(Some(game));
        let raw = unsafe { ffi::dl_materials_open(g.as_ptr()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    /// Sets the graphics detail level, 0 to 3 (VideoOptions.GraphicsDetailLevel), the technique of a semantic is
    /// chosen by (3 until set). Shader model 3 is the device's.
    ///
    /// Takes `&self`: the level is held in an atomic, and the technique is chosen at each `pass` (the engine chooses again
    /// when the option changes, `SetGraphicsDetailLevel` 0x00458EB0 -> `MaterialManager::RebindMaterials` 0x004F7BF0).
    pub fn set_detail(&self, detail: i32) {
        unsafe { ffi::dl_materials_set_detail(self.0, detail) };
    }

    /// The level the techniques are chosen by now.
    pub fn detail(&self) -> i32 {
        unsafe { ffi::dl_materials_detail(self.0) }
    }

    /// The render state a pass draws under, given its state file's name ("Clouds.sta"): the defaults' values with the
    /// file's over them (core's `sta::Effective`). `None` where the file is not in states.erf.
    ///
    /// The file is found as `MaterialStateManager::Load` (0x004FC720) finds it (core's `sta::FileNameFor`): the name
    /// with ".xml" appended, or DefaultState.sta's file where that is over 0x20 characters or has a character outside
    /// 0-9 a-z A-Z _ - ( ) . (`IsValidResourceName` 0x004F7AA0). A file that is missing or does not parse gives `None`.
    pub fn state(&self, name: &str) -> Option<RenderState> {
        let n = CString::new(name).ok()?;
        let mut state = RenderState {
            device: [None; STATE_COUNT],
            samplers: [[None; SAMPLER_STATE_COUNT]; SAMPLER_STAGES],
        };
        let (mut device, mut device_set) = ([0u32; STATE_COUNT], [0u8; STATE_COUNT]);
        let (mut sampler, mut sampler_set) = (
            [0u32; SAMPLER_STAGES * SAMPLER_STATE_COUNT],
            [0u8; SAMPLER_STAGES * SAMPLER_STATE_COUNT],
        );
        let found = unsafe {
            ffi::dl_materials_state(
                self.0,
                n.as_ptr(),
                device.as_mut_ptr(),
                device_set.as_mut_ptr(),
                sampler.as_mut_ptr(),
                sampler_set.as_mut_ptr(),
            )
        };
        if found == 0 {
            return None;
        }
        for i in 0..STATE_COUNT {
            state.device[i] = (device_set[i] != 0).then_some(device[i]);
        }
        for stage in 0..SAMPLER_STAGES {
            for kind in 0..SAMPLER_STATE_COUNT {
                let at = stage * SAMPLER_STATE_COUNT + kind;
                state.samplers[stage][kind] = (sampler_set[at] != 0).then_some(sampler[at]);
            }
        }
        Some(state)
    }

    /// Whether the install has the material definition ("Water.mat") and it parses; a pass that fails where this is true
    /// has no technique the engine draws.
    pub fn has_definition(&self, definition: &str) -> bool {
        CString::new(definition).is_ok_and(|d| unsafe { ffi::dl_materials_has_definition(self.0, d.as_ptr()) } != 0)
    }

    /// The renderer's draw-order program's groups (dadefaultsub), by id, in the order they are drawn.
    pub fn draw_groups(&self) -> Vec<String> {
        (0..unsafe { ffi::dl_materials_group_count(self.0) })
            .map(|i| text(unsafe { ffi::dl_materials_group_id(self.0, i) }))
            .collect()
    }

    /// The index in [`Self::draw_groups`] of the group the program draws a material object of this definition and
    /// semantic ("" for the definition's default) in, or `None` where no group takes it.
    pub fn draw_group(&self, definition: &str, semantic: &str) -> Option<usize> {
        let d = CString::new(definition).ok()?;
        let s = CString::new(semantic).ok()?;
        usize::try_from(unsafe { ffi::dl_materials_draw_group(self.0, d.as_ptr(), s.as_ptr()) }).ok()
    }

    /// The pass of a definition ("Static.mat") and semantic ("" for "Default") of the technique the engine draws.
    pub fn pass(&self, definition: &str, semantic: &str) -> Result<Pass> {
        self.pass_at(definition, semantic, 0)
    }

    /// The pass at `index` of the same technique, in the order the definition draws them (a distortion material's
    /// second is its distortion pass). Every technique is taken to load its shaders ([`Self::pass_loaded`]).
    pub fn pass_at(&self, definition: &str, semantic: &str, index: u32) -> Result<Pass> {
        self.pass_loaded(definition, semantic, index, None)
    }

    /// [`Self::pass_at`] where a technique whose shaders `exists` does not find (each pass's two, by their resource's
    /// name in lower case, "static1.vsh.fxo") is passed over for the next block, as `ValidatePasses` 0x00506E40 does
    /// (core's `SelectTechnique` with its `TechniqueLoads`); the defaults are those of the techniques that load.
    pub fn pass_loaded(
        &self,
        definition: &str,
        semantic: &str,
        index: u32,
        exists: Option<&dyn Fn(&str) -> bool>,
    ) -> Result<Pass> {
        let d = CString::new(definition).map_err(|_| Error("a name with a NUL".into()))?;
        let s = CString::new(semantic).map_err(|_| Error("a name with a NUL".into()))?;
        let raw = with_exists(exists, |f, user| unsafe {
            ffi::dl_materials_pass_loaded(self.0, d.as_ptr(), s.as_ptr(), index, f, user)
        });
        if raw.is_null() {
            return Err(last_error());
        }
        let parameters = (0..unsafe { ffi::dl_pass_parameter_count(raw) })
            .map(|i| PassParameter {
                name: text(unsafe { ffi::dl_pass_parameter_name(raw, i) }),
                kind: text(unsafe { ffi::dl_pass_parameter_type(raw, i) }),
                default: text(unsafe { ffi::dl_pass_parameter_default(raw, i) }),
                unset: text(unsafe { ffi::dl_pass_parameter_unset(raw, i) }),
                internal: unsafe { ffi::dl_pass_parameter_internal(raw, i) } != 0,
                sampler: pass_parameter_sampler(raw, i),
            })
            .collect();
        let pass = Pass {
            vertex_shader: text(unsafe { ffi::dl_pass_vertex_shader(raw) }),
            pixel_shader: text(unsafe { ffi::dl_pass_pixel_shader(raw) }),
            state: text(unsafe { ffi::dl_pass_state(raw) }),
            render_class: text(unsafe { ffi::dl_pass_render_class(raw) }),
            parameters,
        };
        unsafe { ffi::dl_pass_free(raw) };
        Ok(pass)
    }
}

/// The sampler of a pass's parameter `at` as the shim gives it (`dl_pass_parameter_sampler`); `None` for one that is not a
/// texture its pixel shader samples.
fn pass_parameter_sampler(raw: *const ffi::Pass, at: u32) -> Option<TextureSampler> {
    let (mut values, mut set) = ([0u32; SAMPLER_STATE_COUNT], [0u8; SAMPLER_STATE_COUNT]);
    let unit = unsafe { ffi::dl_pass_parameter_sampler(raw, at, values.as_mut_ptr(), set.as_mut_ptr()) };
    u8::try_from(unit).ok().map(|unit| TextureSampler {
        unit,
        states: std::array::from_fn(|t| (set[t] != 0).then_some(values[t])),
    })
}

/// A resource lookup as the shim's callback takes it: the function and its user pointer, which live for `body`.
fn with_exists<T>(
    exists: Option<&dyn Fn(&str) -> bool>,
    body: impl FnOnce(Option<ffi::ResourceExists>, *mut c_void) -> T,
) -> T {
    unsafe extern "C" fn call(user: *mut c_void, resource: *const c_char) -> i32 {
        let exists = unsafe { &*user.cast::<&dyn Fn(&str) -> bool>() };
        i32::from(exists(&text(resource)))
    }
    match exists {
        Some(exists) => {
            let mut exists = exists;
            body(Some(call), std::ptr::from_mut(&mut exists).cast())
        }
        None => body(None, std::ptr::null_mut()),
    }
}

/// A semantic of a material definition as the engine builds it (core's `mat::SemanticState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticState {
    pub name: String,
    /// The technique it draws with; empty where it draws nothing.
    pub technique: String,
    /// It has a name, a tree that is valid and a technique (`MaterialSemantic::Validate` 0x004F6CD0).
    pub valid: bool,
}

impl Materials {
    /// Whether the engine takes a definition as valid (`Material::Validate` 0x00503240): it has a valid semantic. A
    /// material object of one that is not draws Default_Miss01.mao in its place (`SetMaterialObject` 0x004F49B0). A
    /// definition the install lacks is Default_Missing.mat's. `exists` as in [`Self::pass_loaded`].
    pub fn valid(&self, definition: &str, exists: Option<&dyn Fn(&str) -> bool>) -> bool {
        let Ok(d) = CString::new(definition) else { return false };
        with_exists(
            exists,
            |f, user| unsafe { ffi::dl_materials_valid(self.0, d.as_ptr(), f, user) } != 0,
        )
    }

    /// Every semantic of a definition in file order, as the engine built them (core's `mat::Semantics`).
    pub fn semantics(&self, definition: &str, exists: Option<&dyn Fn(&str) -> bool>) -> Result<Vec<SemanticState>> {
        let d = CString::new(definition).map_err(|_| Error("a name with a NUL".into()))?;
        let raw = with_exists(exists, |f, user| unsafe {
            ffi::dl_materials_semantics(self.0, d.as_ptr(), f, user)
        });
        if raw.is_null() {
            return Err(last_error());
        }
        let all = (0..unsafe { ffi::dl_semantics_count(raw) })
            .map(|i| SemanticState {
                name: text(unsafe { ffi::dl_semantics_name(raw, i) }),
                technique: text(unsafe { ffi::dl_semantics_technique(raw, i) }),
                valid: unsafe { ffi::dl_semantics_valid(raw, i) } != 0,
            })
            .collect();
        unsafe { ffi::dl_semantics_free(raw) };
        Ok(all)
    }
}

/// A frame buffer effect a level turns on, with its parameters' values.
#[derive(Clone, Debug)]
pub struct FrameEffect {
    /// "da_bloom", "da_hsvmatrix", "da_fade", "da_dof".
    pub name: String,
    pub parameters: Vec<(String, f32)>,
}

impl FrameEffect {
    pub fn parameter(&self, name: &str) -> Option<f32> {
        self.parameters
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| *v)
    }
}

/// A level's layout (`<level>.arl`): its sun, sky dome, frame buffer effects and atmosphere.
#[derive(Clone, Debug, Default)]
pub struct LevelLayout {
    pub sky_dome: String,
    /// The area's wind file (a .wnd, EnvAreaGlobalwindResRef); empty for none.
    pub wind: String,
    /// The way the sun's light travels, in the level's space; zero where there is no sun.
    pub sun_direction: [f32; 3],
    /// rgba, all 0 where the level has no sun.
    pub sun_colour: [f32; 4],
    /// The sun's colour on figures (EnvAreaSunlightColorChar), where the file gives one.
    pub sun_colour_char: Option<[f32; 4]>,
    pub effects: Vec<FrameEffect>,
    /// The atmosphere's values by field name: "AtmoFogColor", "AtmoFogIntensity", ...
    pub atmosphere: Vec<(String, Vec<f32>)>,
    /// The level's SpeedTree files (`.spt`, as the layout names them); a room's trees count in
    /// this order.
    pub trees: Vec<String>,
    /// Their tint, rgba (EnvTreeColorLevelTint).
    pub tree_tint: [f32; 4],
    /// The level's rooms: each its number (the one a room's `sees`, a placeable's RoomIDs and a collision actor's
    /// room use) and its definition's name with no extension.
    pub rooms: Vec<(i32, String)>,
    /// A chunked (terrain) area: EnvAreaChunkIsChunk (3122), the engine's ChunkManager +0x7C, which
    /// chooses GroundHeight's mask (lib-agent-2).
    pub chunked: bool,
    /// The cutoff system's: EnvAreaCutoffHeight (3129), which of the explore camera's heights the roofs fade
    /// above, and EnvAreaCutoffSystemEnabled (3134), where the file gives them.
    pub cutoff_height: Option<i32>,
    pub cutoff_enabled: Option<bool>,
    /// EnvAreaSunlightCanBeOccludedChar (3148), where the file gives it: whether a figure's share of the sun
    /// follows the light subset of the cell it stands on.
    pub sun_occluded_char: Option<bool>,
    /// LvlLightSubsetList (3800): each subset's entries as written, which the walk grid's
    /// [`Grid::light_subsets`] index.
    pub light_subsets: Vec<Vec<u32>>,
}

impl LevelLayout {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core LevelLayout::parse");
        let raw = unsafe { ffi::dl_level_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let (mut sun_direction, mut sun_colour) = ([0f32; 3], [0f32; 4]);
        unsafe { ffi::dl_level_sun(raw, sun_direction.as_mut_ptr(), sun_colour.as_mut_ptr()) };
        let effects = (0..unsafe { ffi::dl_level_effect_count(raw) })
            .map(|e| FrameEffect {
                name: text(unsafe { ffi::dl_level_effect_name(raw, e) }),
                parameters: (0..unsafe { ffi::dl_level_effect_parameter_count(raw, e) })
                    .map(|p| {
                        let mut value = 0f32;
                        let name = text(unsafe { ffi::dl_level_effect_parameter(raw, e, p, &mut value) });
                        (name, value)
                    })
                    .collect(),
            })
            .collect();
        let atmosphere = (0..unsafe { ffi::dl_level_atmosphere_count(raw) })
            .map(|i| {
                let mut floats: *const f32 = std::ptr::null();
                let n = unsafe { ffi::dl_level_atmosphere_floats(raw, i, &mut floats) };
                let values = if n == 0 {
                    Vec::new()
                } else {
                    unsafe { std::slice::from_raw_parts(floats, n as usize) }.to_vec()
                };
                (text(unsafe { ffi::dl_level_atmosphere_name(raw, i) }), values)
            })
            .collect();
        let trees = (0..unsafe { ffi::dl_level_tree_count(raw) })
            .map(|i| text(unsafe { ffi::dl_level_tree(raw, i) }))
            .collect();
        let mut tree_tint = [1f32; 4];
        unsafe { ffi::dl_level_tree_tint(raw, tree_tint.as_mut_ptr()) };
        let rooms = (0..unsafe { ffi::dl_level_room_count(raw) })
            .map(|i| {
                (
                    unsafe { ffi::dl_level_room_id(raw, i) },
                    text(unsafe { ffi::dl_level_room_file(raw, i) }),
                )
            })
            .collect();
        let layout = Self {
            rooms,
            chunked: unsafe { ffi::dl_level_chunked(raw) } != 0,
            cutoff_height: {
                let mut h = 0i32;
                (unsafe { ffi::dl_level_cutoff_height(raw, &mut h) } != 0).then_some(h)
            },
            cutoff_enabled: {
                let mut e = 0i32;
                (unsafe { ffi::dl_level_cutoff_enabled(raw, &mut e) } != 0).then_some(e != 0)
            },
            sky_dome: text(unsafe { ffi::dl_level_sky_dome(raw) }),
            wind: text(unsafe { ffi::dl_level_wind(raw) }),
            sun_direction,
            sun_colour,
            sun_colour_char: {
                let mut c = [0f32; 4];
                (unsafe { ffi::dl_level_sun_char(raw, c.as_mut_ptr()) } != 0).then_some(c)
            },
            sun_occluded_char: {
                let mut o = 0i32;
                (unsafe { ffi::dl_level_sun_occluded_char(raw, &mut o) } != 0).then_some(o != 0)
            },
            light_subsets: (0..unsafe { ffi::dl_level_light_subset_count(raw) })
                .map(|i| {
                    let mut p: *const u32 = std::ptr::null();
                    let n = unsafe { ffi::dl_level_light_subset(raw, i, &mut p) };
                    if n == 0 || p.is_null() {
                        Vec::new()
                    } else {
                        unsafe { std::slice::from_raw_parts(p, n as usize) }.to_vec()
                    }
                })
                .collect(),
            effects,
            atmosphere,
            trees,
            tree_tint,
        };
        unsafe { ffi::dl_level_free(raw) };
        Ok(layout)
    }

    /// An atmosphere value's floats, by field name.
    pub fn atmosphere(&self, name: &str) -> Option<&[f32]> {
        self.atmosphere
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_slice())
    }

    pub fn effect(&self, name: &str) -> Option<&FrameEffect> {
        self.effects.iter().find(|e| e.name.eq_ignore_ascii_case(name))
    }
}

/// A GFF4 list's element type, for [`Gff4::list_bytes`].
#[derive(Clone, Copy, Debug)]
#[repr(u16)]
pub enum Element {
    U8 = 0,
    S8 = 1,
    U16 = 2,
    S16 = 3,
    U32 = 4,
    S32 = 5,
    F32 = 8,
    Vector4 = 12,
}

/// Any GFF4 file, read generically through core's reader: fields by numeric label (DAOLib's
/// dev/gff4_fields.csv), reached through a path of struct fields from the top. A stopgap for a
/// format core has no reader of yet; a format's meaning belongs in core.
impl Gff4 {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Gff4::parse");
        let raw = unsafe { ffi::dl_gff4_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    pub fn int(&self, path: &[u32], label: u32) -> Option<i64> {
        let mut out = 0i64;
        let ok = unsafe { ffi::dl_gff4_int(self.0, path.as_ptr(), path.len() as u32, label, &mut out) };
        (ok != 0).then_some(out)
    }

    pub fn floats(&self, path: &[u32], label: u32) -> Vec<f32> {
        let mut out = [0f32; 16];
        let n = unsafe { ffi::dl_gff4_floats(self.0, path.as_ptr(), path.len() as u32, label, out.as_mut_ptr(), 16) };
        out[..(n as usize).min(16)].to_vec()
    }

    /// A list's elements as the file keeps them, little-endian.
    pub fn list_bytes(&self, path: &[u32], label: u32, element: Element) -> Option<Vec<u8>> {
        let (mut p, mut len): (*const u8, usize) = (std::ptr::null(), 0);
        let ok = unsafe {
            ffi::dl_gff4_list_bytes(
                self.0,
                path.as_ptr(),
                path.len() as u32,
                label,
                element as u16,
                &mut p,
                &mut len,
            )
        };
        (ok != 0).then(|| unsafe { std::slice::from_raw_parts(p, len) }.to_vec())
    }
}

/// A struct of a [`Gff4`] file, read by field label: the file walked struct by struct (a save is read
/// this way, until core has a reader of its own). It borrows the file.
#[derive(Clone, Copy)]
pub struct Gff4Node<'a> {
    raw: ffi::dl_g4s,
    file: std::marker::PhantomData<&'a Gff4>,
}

impl Gff4 {
    /// The top struct.
    pub fn root(&self) -> Option<Gff4Node<'_>> {
        let mut raw = ffi::dl_g4s {
            gff: std::ptr::null(),
            index: 0,
            at: 0,
        };
        (unsafe { ffi::dl_gff4_root(self.0, &mut raw) } != 0).then_some(Gff4Node {
            raw,
            file: std::marker::PhantomData,
        })
    }
}

impl<'a> Gff4Node<'a> {
    fn wrap(raw: ffi::dl_g4s) -> Self {
        Self {
            raw,
            file: std::marker::PhantomData,
        }
    }

    /// The template's four-letter label.
    pub fn label(&self) -> String {
        let mut out = [0 as c_char; 16];
        if unsafe { ffi::dl_g4s_label(&self.raw, out.as_mut_ptr(), out.len()) } == 0 {
            return String::new();
        }
        unsafe { CStr::from_ptr(out.as_ptr()) }.to_string_lossy().into_owned()
    }

    pub fn child(&self, label: u32) -> Option<Self> {
        let mut raw = self.raw;
        (unsafe { ffi::dl_g4s_child(&self.raw, label, &mut raw) } != 0).then(|| Self::wrap(raw))
    }

    /// A list of structs: every element `Gff4::BlockRef::GetStructListElement` (0x004DB2E0) gives for the indices under
    /// the list's count (`GetListCount` 0x004DB2A0). Element i is at the list's offset + 4 (the count word, ADD at
    /// 0x004DB327) + i times the element's size (IMUL at 0x004DB311; `File::GetTypeSize` 0x004DA630: a reference's
    /// slot is 4 bytes, a generic reference's 8, a struct in place its template's size), a struct of the list's
    /// template; a field with no list block (`Block::FindChild` 0x004D9DB0 finds none, JZ at 0x004DB2FE) gives none.
    /// DAOLib's `Struct::Structs` (src/dao/core/Gff4.cpp) is that rule, over the file's bytes.
    ///
    /// Left: the exe never checks the index against the count (its callers loop under `GetListCount`); here only the
    /// counted elements exist. `GetTypeSize`'s list-bit answer (0x004DA63C) is not reached: the word a list's
    /// reference carries is its element's type.
    pub fn list(&self, label: u32) -> Vec<Self> {
        let n = unsafe { ffi::dl_g4s_list(&self.raw, label, std::ptr::null_mut(), 0) } as usize;
        let mut out = vec![self.raw; n];
        let got = unsafe { ffi::dl_g4s_list(&self.raw, label, out.as_mut_ptr(), n as u32) } as usize;
        out.truncate(got.min(n));
        out.into_iter().map(Self::wrap).collect()
    }

    pub fn int(&self, label: u32) -> Option<i64> {
        let mut out = 0i64;
        (unsafe { ffi::dl_g4s_int(&self.raw, label, &mut out) } != 0).then_some(out)
    }

    pub fn float(&self, label: u32) -> Option<f32> {
        self.floats(label).first().copied()
    }

    pub fn floats(&self, label: u32) -> Vec<f32> {
        let mut out = [0f32; 16];
        let n = unsafe { ffi::dl_g4s_floats(&self.raw, label, out.as_mut_ptr(), 16) } as usize;
        out[..n.min(16)].to_vec()
    }

    pub fn string(&self, label: u32) -> Option<String> {
        let mut needed = 0usize;
        if unsafe { ffi::dl_g4s_string(&self.raw, label, std::ptr::null_mut(), 0, &mut needed) } == 0 {
            return None;
        }
        let mut out = vec![0u8; needed + 1];
        unsafe { ffi::dl_g4s_string(&self.raw, label, out.as_mut_ptr().cast(), out.len(), &mut needed) };
        out.truncate(needed);
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    pub fn strings(&self, label: u32) -> Vec<String> {
        let mut needed = 0usize;
        unsafe { ffi::dl_g4s_strings(&self.raw, label, std::ptr::null_mut(), 0, &mut needed) };
        if needed == 0 {
            return Vec::new();
        }
        let mut out = vec![0u8; needed];
        unsafe { ffi::dl_g4s_strings(&self.raw, label, out.as_mut_ptr().cast(), out.len(), &mut needed) };
        out.split(|b| *b == 0)
            .take(out.iter().filter(|b| **b == 0).count())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect()
    }

    /// A list of whole numbers (U32 or S32), as 32-bit values.
    pub fn numbers(&self, label: u32) -> Vec<u32> {
        let n = unsafe { ffi::dl_g4s_numbers(&self.raw, label, std::ptr::null_mut(), 0) } as usize;
        let mut out = vec![0u32; n];
        unsafe { ffi::dl_g4s_numbers(&self.raw, label, out.as_mut_ptr(), n as u32) };
        out
    }

    /// A list of elements as the file keeps them, little-endian (a Vector3 as 16 bytes).
    pub fn list_bytes(&self, label: u32, element: Element) -> Vec<u8> {
        let (mut p, mut len): (*const u8, usize) = (std::ptr::null(), 0);
        if unsafe { ffi::dl_g4s_bytes(&self.raw, label, element as u16, &mut p, &mut len) } == 0 {
            return Vec::new();
        }
        unsafe { std::slice::from_raw_parts(p, len) }.to_vec()
    }

    /// A list of bytes (U8).
    pub fn bytes(&self, label: u32) -> Vec<u8> {
        self.list_bytes(label, Element::U8)
    }

    /// A list of floats (F32).
    pub fn float_list(&self, label: u32) -> Vec<f32> {
        self.list_bytes(label, Element::F32)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect()
    }

    /// A talk-table string's own text, where the file gives one (a character's name).
    pub fn tlk_text(&self, label: u32) -> Option<String> {
        let mut needed = 0usize;
        if unsafe { ffi::dl_g4s_tlk_text(&self.raw, label, std::ptr::null_mut(), 0, &mut needed) } == 0 {
            return None;
        }
        let mut out = vec![0u8; needed + 1];
        unsafe { ffi::dl_g4s_tlk_text(&self.raw, label, out.as_mut_ptr().cast(), out.len(), &mut needed) };
        out.truncate(needed);
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    /// A talk-table string's reference.
    pub fn strref(&self, label: u32) -> Option<u32> {
        let mut out = 0u32;
        (unsafe { ffi::dl_g4s_tlk(&self.raw, label, &mut out) } != 0).then_some(out)
    }
}

impl Gff4Node<'_> {
    /// Whether the struct's template has a field of this label (the exe's `HasField`).
    pub fn has(&self, label: u32) -> bool {
        unsafe { ffi::dl_g4s_has(&self.raw, label) != 0 }
    }

    /// The struct's fields as its template lists them, in its order.
    pub fn fields(&self) -> Vec<Gff4Field> {
        let n = unsafe {
            ffi::dl_g4s_fields(
                &self.raw,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        } as usize;
        let (mut labels, mut types, mut flags) = (vec![0u32; n], vec![0u16; n], vec![0u16; n]);
        let got = unsafe {
            ffi::dl_g4s_fields(
                &self.raw,
                labels.as_mut_ptr(),
                types.as_mut_ptr(),
                flags.as_mut_ptr(),
                n as u32,
            )
        } as usize;
        (0..got.min(n))
            .map(|i| Gff4Field {
                label: labels[i],
                kind: types[i],
                flags: flags[i],
            })
            .collect()
    }

    /// The struct kept with its file, for a holder that outlives this borrow; none where the node is not of `file`.
    pub fn owned(&self, file: &std::sync::Arc<Gff4>) -> Option<Gff4Struct> {
        std::ptr::eq(self.raw.gff, file.0.cast_const()).then(|| Gff4Struct {
            _file: file.clone(),
            raw: self.raw,
        })
    }
}

/// A field of a struct's template (core's `gff4::Field`): its label, its type (core's `gff4::Type`, or a template's
/// index where the flags say it is a struct) and its flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gff4Field {
    pub label: u32,
    pub kind: u16,
    pub flags: u16,
}

/// A struct of a [`Gff4`] file held with the file, so that it can be kept where a [`Gff4Node`]'s borrow cannot (a saved
/// object's record, between the save's read and the object's load).
#[derive(Clone)]
pub struct Gff4Struct {
    /// The file the struct is in, held so that it lives as long as the struct.
    _file: std::sync::Arc<Gff4>,
    raw: ffi::dl_g4s,
}

// The file is immutable after it is parsed and the struct is a place in it.
unsafe impl Send for Gff4Struct {}
unsafe impl Sync for Gff4Struct {}

impl Gff4Struct {
    /// The struct, to read.
    pub fn node(&self) -> Gff4Node<'_> {
        Gff4Node::wrap(self.raw)
    }
}

impl std::fmt::Debug for Gff4Struct {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Gff4Struct({} at {})", self.node().label(), self.raw.at)
    }
}

/// Two holders are equal by their own fields: the struct a record was read from is where it came from, not part of it.
impl PartialEq for Gff4Struct {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A [`Gff4`] file's fields set in a copy of its bytes (core's `gff4::Editor`): each struct named by the file's own
/// [`Gff4Node`], each set answering false, with nothing set, for a field the struct's template lacks or of another type.
/// It borrows the file.
pub struct Gff4Editor<'a> {
    raw: *mut ffi::Gff4Editor,
    file: std::marker::PhantomData<&'a Gff4>,
}

impl Drop for Gff4Editor<'_> {
    fn drop(&mut self) {
        unsafe { ffi::dl_g4e_free(self.raw) }
    }
}

impl Gff4 {
    /// An editor over the file.
    pub fn editor(&self) -> Result<Gff4Editor<'_>> {
        let raw = unsafe { ffi::dl_g4e_new(self.0) };
        if raw.is_null() {
            return Err(last_error());
        }
        Ok(Gff4Editor {
            raw,
            file: std::marker::PhantomData,
        })
    }
}

impl Gff4Editor<'_> {
    /// A whole number over a scalar field, at the field's own width and sign.
    pub fn number(&mut self, at: &Gff4Node<'_>, label: u32, value: i64) -> bool {
        unsafe { ffi::dl_g4e_number(self.raw, &at.raw, label, value) != 0 }
    }

    /// The floats of a field made of them: one for an F32, three for a Vector3, four for a Quaternion.
    pub fn floats(&mut self, at: &Gff4Node<'_>, label: u32, values: &[f32]) -> bool {
        unsafe { ffi::dl_g4e_floats(self.raw, &at.raw, label, values.as_ptr(), values.len() as u32) != 0 }
    }

    /// A string field pointed at the text, appended.
    pub fn string(&mut self, at: &Gff4Node<'_>, label: u32, text: &str) -> bool {
        let Ok(text) = CString::new(text) else {
            return false;
        };
        unsafe { ffi::dl_g4e_string(self.raw, &at.raw, label, text.as_ptr()) != 0 }
    }

    /// A talk-table string field: its strref, and its own text where one is given.
    pub fn tlk(&mut self, at: &Gff4Node<'_>, label: u32, strref: u32, text: Option<&str>) -> bool {
        let text = match text.map(CString::new) {
            Some(Ok(t)) => Some(t),
            Some(Err(_)) => return false,
            None => None,
        };
        let p = text.as_ref().map_or(std::ptr::null(), |t| t.as_ptr());
        unsafe { ffi::dl_g4e_tlk(self.raw, &at.raw, label, strref, p) != 0 }
    }

    /// The edited file's bytes.
    pub fn bytes(&self) -> Vec<u8> {
        let mut p: *const u8 = std::ptr::null();
        let n = unsafe { ffi::dl_g4e_bytes(self.raw, &mut p) };
        if p.is_null() {
            return Vec::new();
        }
        unsafe { std::slice::from_raw_parts(p, n) }.to_vec()
    }
}

/// An area's colour grade, its row of areadata.gda: the curve texture the frame's last pass reads
/// per channel, and the HSV values that pass's matrix takes.
#[derive(Clone, Debug)]
pub struct AreaGrade {
    /// The curve texture's name (cc_bhm100), with no extension; empty where the row has none.
    pub curve: String,
    pub brightness: f32,
    pub contrast: f32,
    /// Degrees.
    pub hue: f32,
    pub saturation: f32,
}

impl Index {
    /// A number of a data table: the cell of the row whose ID is `id` in the column named `column`,
    /// from the table file the game takes ("apr_base.gda"); its base file only, not a merge.
    pub fn table_number(&self, table: &str, id: i32, column: &str) -> Result<f64> {
        let _phase = profile::phase("core table_number");
        let (t, c) = (
            CString::new(table).map_err(|_| Error("a name with a NUL".into()))?,
            CString::new(column).map_err(|_| Error("a name with a NUL".into()))?,
        );
        let mut out = 0f64;
        if unsafe { ffi::dl_table_number(self.0, t.as_ptr(), id, c.as_ptr(), &mut out) } == 0 {
            return Err(last_error());
        }
        Ok(out)
    }

    /// The colour grade of the area whose AREA_ID is `area`.
    pub fn area_grade(&self, area: i32) -> Result<AreaGrade> {
        let mut raw = ffi::dl_area_grade {
            curve: [0; 64],
            brightness: 1.0,
            contrast: 1.0,
            hue: 0.0,
            saturation: 1.0,
        };
        if unsafe { ffi::dl_area_grade_of(self.0, area, &mut raw) } == 0 {
            return Err(last_error());
        }
        Ok(AreaGrade {
            curve: text(raw.curve.as_ptr()),
            brightness: raw.brightness,
            contrast: raw.contrast,
            hue: raw.hue,
            saturation: raw.saturation,
        })
    }
}

/// An entrance of a block of the pathfinder's coarse grid: its cell, and its edges to entrances of
/// neighbouring blocks, each (block, entrance).
#[derive(Clone, Debug)]
pub struct Entrance {
    pub column: i32,
    pub row: i32,
    pub edges: Vec<(u32, u8)>,
    /// On the first level of a two-level grid, the index of the covering second-level entrance within its parent block
    /// (the block (column / 2) + second level's columns * (row / 2)); -1 otherwise (DAOLib #215).
    pub parent: i32,
}

/// A coarse level of the pathfinder's: blocks of `block_cells` cells a side, `columns` by `rows`
/// of them, each with its entrances (blocks row by row).
#[derive(Clone, Debug)]
pub struct GridLevel {
    pub block_cells: i32,
    pub columns: i32,
    pub rows: i32,
    pub blocks: Vec<Vec<Entrance>>,
}

/// A level's walk grid (core's navigation::GridOf, from its .arl): cells row by row.
#[derive(Clone, Debug)]
pub struct Grid {
    pub columns: i32,
    pub rows: i32,
    pub cell_size: f32,
    /// Cell (0, 0)'s corner in the level's space; its z is not the floor's.
    pub base: [f32; 3],
    /// A byte a cell: its kind the low four bits.
    pub cells: Vec<u8>,
    /// A height a cell, in `height_unit` metres above z = 0.
    pub heights: Vec<i16>,
    pub height_unit: f32,
    /// AreaGridClearance (3089) as written, 0 where the file has none: the engine's grid +0x34 (the load 0x00A48900 at
    /// 0x00A48AC9), the climb WalkLine (0x00685920) allows a segment; 1.0 for a grid without positive columns and rows
    /// ([`get_clearance`]).
    pub clearance: f32,
    /// AreaGridCellPadding (3120): a cell's point from its corner, across and up; half a cell where the file has none.
    pub padding: f32,
    /// AreaGridSoundData, a byte a cell (-1 at the edges): the low nibble the footstep surface's
    /// row, the high the vegetation's (DAOLib #187: not a room, as xoreos had it).
    pub sounds: Vec<i8>,
    /// A cell's light subset, an index into the layout's [`LevelLayout::light_subsets`], one a cell:
    /// AreaGridLightSubsetData8 where the file has it, else AreaGridLightSubsetData16, as
    /// `Pathfinding::Grid::GetLightSubset` (0x00A49010) reads the 8-bit list when there is one and the 16-bit one
    /// otherwise. 255 is none in both: the exe compares a 16-bit entry with 0xFF too (0x00A49056), so 0xFFFF is an
    /// index. Empty where the file has neither.
    pub light_subsets: Vec<u16>,
    /// EnvStatPhysData as written: the level's static physics, the same collection as its `.opf`
    /// (NXU's binary form; DAOLib #197), for [`Collision::add_level`]. Empty where it has none.
    pub collision: Vec<u8>,
    /// The pathfinder's coarse levels: the first, and the second where the file has one.
    pub levels: Vec<GridLevel>,
}

/// `Pathfinding::Grid::GetClearance`'s result before anything is read: `FLD1` at 0x00A46830.
const DEFAULT_CLEARANCE: f32 = 1.0;

/// `Pathfinding::Grid::GetClearance` (0x00A46830): the grid entry's +0x34 only when its columns (+0x20) and rows (+0x24) are
/// both above 0 (the compares at 0x00A46852 on), else the 1.0 the result starts as (`FLD1`, 0x00A46830).
pub fn get_clearance(columns: i32, rows: i32, stored: f32) -> f32 {
    if columns > 0 && rows > 0 {
        stored
    } else {
        DEFAULT_CLEARANCE
    }
}

impl Grid {
    /// Reads the walk grid of a level's layout (`<level>.arl`).
    pub fn parse(arl: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Grid::parse");
        let raw = unsafe { ffi::dl_grid_parse(arl.as_ptr(), arl.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let (mut columns, mut rows, mut cell_size, mut base) = (0i32, 0i32, 0f32, [0f32; 3]);
        unsafe { ffi::dl_grid_size(raw, &mut columns, &mut rows, &mut cell_size, base.as_mut_ptr()) };
        let count = (columns.max(0) * rows.max(0)) as usize;
        let copy = |p: *const u8| {
            if count == 0 {
                Vec::new()
            } else {
                unsafe { std::slice::from_raw_parts(p, count) }.to_vec()
            }
        };
        let cells = copy(unsafe { ffi::dl_grid_cells(raw) });
        let heights = if count == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(ffi::dl_grid_heights(raw), count) }.to_vec()
        };
        let sounds = if count == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(ffi::dl_grid_sounds(raw), count) }.to_vec()
        };
        // The 8-bit list when the file has one (the grid's +0x48, which GetLightSubset 0x00A49010 tests first), else
        // the 16-bit one (+0x4C).
        let light_subsets: Vec<u16> = {
            let mut p: *const u8 = std::ptr::null();
            let n = unsafe { ffi::dl_grid_light_subsets(raw, &mut p) };
            if n != 0 && !p.is_null() {
                unsafe { std::slice::from_raw_parts(p, n as usize) }
                    .iter()
                    .map(|&s| u16::from(s))
                    .collect()
            } else {
                let mut p: *const u16 = std::ptr::null();
                let n = unsafe { ffi::dl_grid_light_subsets16(raw, &mut p) };
                if n == 0 || p.is_null() {
                    Vec::new()
                } else {
                    unsafe { std::slice::from_raw_parts(p, n as usize) }.to_vec()
                }
            }
        };
        let levels = (0..unsafe { ffi::dl_grid_level_count(raw) })
            .map(|l| {
                let (mut block_cells, mut lc, mut lr) = (0i32, 0i32, 0i32);
                unsafe { ffi::dl_grid_level(raw, l, &mut block_cells, &mut lc, &mut lr) };
                let blocks = (0..(lc.max(0) * lr.max(0)) as u32)
                    .map(|b| {
                        (0..unsafe { ffi::dl_grid_entrance_count(raw, l, b) })
                            .map(|e| {
                                let (mut column, mut row) = (0i32, 0i32);
                                let n = unsafe { ffi::dl_grid_entrance(raw, l, b, e, &mut column, &mut row) };
                                let edges = (0..n)
                                    .map(|k| {
                                        let (mut to_block, mut to_entrance) = (0u32, 0u8);
                                        unsafe { ffi::dl_grid_edge(raw, l, b, e, k, &mut to_block, &mut to_entrance) };
                                        (to_block, to_entrance)
                                    })
                                    .collect();
                                let parent = unsafe { ffi::dl_grid_entrance_parent(raw, l, b, e) };
                                Entrance {
                                    column,
                                    row,
                                    edges,
                                    parent,
                                }
                            })
                            .collect()
                    })
                    .collect();
                GridLevel {
                    block_cells,
                    columns: lc,
                    rows: lr,
                    blocks,
                }
            })
            .collect();
        let grid = Self {
            columns,
            rows,
            cell_size,
            base,
            cells,
            heights,
            height_unit: unsafe { ffi::dl_grid_height_unit() },
            clearance: get_clearance(columns, rows, unsafe { ffi::dl_grid_clearance(raw) }), // CALL 0x0067C96B
            padding: unsafe { ffi::dl_grid_padding(raw) },
            sounds,
            light_subsets,
            collision: {
                let mut len = 0usize;
                let p = unsafe { ffi::dl_grid_collision(raw, &mut len) };
                if p.is_null() || len == 0 {
                    Vec::new()
                } else {
                    unsafe { std::slice::from_raw_parts(p, len) }.to_vec()
                }
            },
            levels,
        };
        unsafe { ffi::dl_grid_free(raw) };
        Ok(grid)
    }
}

/// A channel of an animation clip: the node it drives (lower case), what of it, and its keys, each
/// (seconds, value): a rotation's x, y, z, w, a vector's x, y, z and 0, a float and 0s.
#[derive(Clone, Debug)]
pub struct ClipChannel {
    pub node: String,
    pub what: String,
    pub is_rotation: bool,
    pub keys: Vec<(f32, [f32; 4])>,
}

/// An animation clip (`.ani`): its length in seconds, whether it adds to what plays (AnimationIsAdditive, 4011) or overrides
/// it (AnimationIsOverride, 4012), whether its translation keys are played unscaled by the figure's animation scale
/// (AnimationIgnoreScale, 4040), its channels.
#[derive(Clone, Debug)]
pub struct Clip {
    pub length: f32,
    pub additive: bool,
    pub is_override: bool,
    pub ignore_scale: bool,
    pub channels: Vec<ClipChannel>,
}

impl Clip {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Clip::parse");
        let raw = unsafe { ffi::dl_clip_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let channels = (0..unsafe { ffi::dl_clip_channel_count(raw) })
            .map(|c| {
                let n = unsafe { ffi::dl_clip_key_count(raw, c) } as usize;
                let (mut times, mut values) = (vec![0f32; n], vec![[0f32; 4]; n]);
                if n > 0 {
                    unsafe { ffi::dl_clip_keys(raw, c, times.as_mut_ptr(), values.as_mut_ptr().cast()) };
                }
                ClipChannel {
                    node: text(unsafe { ffi::dl_clip_channel_node(raw, c) }),
                    what: text(unsafe { ffi::dl_clip_channel_what(raw, c) }),
                    is_rotation: unsafe { ffi::dl_clip_channel_is_rotation(raw, c) } != 0,
                    keys: times.into_iter().zip(values).collect(),
                }
            })
            .collect();
        let clip = Self {
            length: unsafe { ffi::dl_clip_length(raw) },
            additive: unsafe { ffi::dl_clip_additive(raw) } != 0,
            is_override: unsafe { ffi::dl_clip_override(raw) } != 0,
            ignore_scale: unsafe { ffi::dl_clip_ignore_scale(raw) } != 0,
            channels,
        };
        unsafe { ffi::dl_clip_free(raw) };
        Ok(clip)
    }
}

fn c_text(text: &str) -> Result<CString> {
    CString::new(text).map_err(|_| Error("a name with a NUL".into()))
}

/// A data table's cell.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Number(f64),
    Text(String),
}

impl Cell {
    pub fn number(&self) -> Option<f64> {
        if let Cell::Number(n) = self { Some(*n) } else { None }
    }

    pub fn text(&self) -> Option<&str> {
        if let Cell::Text(t) = self { Some(t) } else { None }
    }
}

/// A data table's row read whole (`Index::table_row`, `Index::worksheet_row`): each cell with its column's hash, in the
/// columns' order; a cell that is neither number nor text left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Row(Vec<(u32, Cell)>);

impl Row {
    /// The cell of a column by its name, in any case.
    pub fn get(&self, column: &str) -> Option<&Cell> {
        self.hashed(gda_column_hash(column))
    }

    /// The cell of a column by its hash (`gda_column_hash`).
    pub fn hashed(&self, column: u32) -> Option<&Cell> {
        self.0.iter().find(|(hash, _)| *hash == column).map(|(_, cell)| cell)
    }

    /// The row's handle read into cells and freed.
    fn take(raw: *mut ffi::TableRow) -> Result<Row> {
        if raw.is_null() {
            return Err(last_error());
        }
        let count = unsafe { ffi::dl_row_count(raw) };
        let cells = (0..count)
            .filter_map(|at| {
                let (mut hash, mut number, mut text_at) = (0u32, 0f64, std::ptr::null());
                match unsafe { ffi::dl_row_cell(raw, at, &mut hash, &mut number, &mut text_at) } {
                    1 => Some((hash, Cell::Number(number))),
                    2 => Some((hash, Cell::Text(text(text_at)))),
                    _ => None,
                }
            })
            .collect();
        unsafe { ffi::dl_row_free(raw) };
        Ok(Row(cells))
    }
}

fn cell_of(kind: i32, number: f64, text_buffer: &[c_char]) -> Option<Cell> {
    match kind {
        1 => Some(Cell::Number(number)),
        2 => Some(Cell::Text(text(text_buffer.as_ptr()))),
        _ => None,
    }
}

impl Index {
    /// A cell of the table file the game takes ("apr_base.gda"), by its row's ID and the column's name.
    pub fn table_cell(&self, table: &str, row: i32, column: &str) -> Result<Cell> {
        let _phase = profile::phase("core table_cell");
        let (t, c) = (c_text(table)?, c_text(column)?);
        let (mut number, mut buffer) = (0f64, [0 as c_char; 256]);
        let kind = unsafe {
            ffi::dl_table_cell(
                self.0,
                t.as_ptr(),
                row,
                c.as_ptr(),
                &mut number,
                buffer.as_mut_ptr(),
                buffer.len(),
            )
        };
        cell_of(kind, number, &buffer).ok_or_else(last_error)
    }

    /// A row of the table file the game takes ("statecnt_door.gda") by its ID, every cell at once: for a caller that
    /// wants several of a row's cells.
    pub fn table_row(&self, table: &str, id: i32) -> Result<Row> {
        let _phase = profile::phase("core table_row");
        let t = c_text(table)?;
        Row::take(unsafe { ffi::dl_table_row(self.0, t.as_ptr(), id) })
    }

    /// The row the game takes of a merged table by its m2da_base ID, by the row's ID, every cell at once.
    pub fn worksheet_row(&self, worksheet: i32, id: i32) -> Result<Row> {
        let _phase = profile::phase("core worksheet_row");
        Row::take(unsafe { ffi::dl_worksheet_row(self.0, worksheet, id) })
    }

    /// An animation's clip file for a creature of an appearance and gender (core's anb::ClipOf over
    /// the trees apr_base gives it; the order they are looked in is provisional, the shim says).
    /// An animation's clip file in one named tree (a placeable's BlendTree), without the
    /// Replacement fallback.
    pub fn anim_clip_in_tree(&self, tree: &str, animation: i32) -> Option<String> {
        let _phase = profile::phase("core anim_clip_in_tree");
        let tree = c_text(tree).ok()?;
        let mut buffer = [0 as c_char; 256];
        (unsafe { ffi::dl_anim_clip_in_tree(self.0, tree.as_ptr(), animation, buffer.as_mut_ptr(), buffer.len()) } != 0)
            .then(|| text(buffer.as_ptr()))
    }

    /// The same with the creature's combat trees first: its stance and moves in combat.
    /// A node's clip file in one named tree by the node's name, in any case (a cutscene's
    /// animation in its own blend tree, its `.cub`).
    pub fn tree_node_clip(&self, tree: &str, node: &str) -> Option<String> {
        let (tree, node) = (c_text(tree).ok()?, c_text(node).ok()?);
        let mut buffer = [0 as c_char; 256];
        (unsafe { ffi::dl_tree_node_clip(self.0, tree.as_ptr(), node.as_ptr(), buffer.as_mut_ptr(), buffer.len()) }
            != 0)
            .then(|| text(buffer.as_ptr()))
    }

    pub fn anim_clip_combat(&self, appearance: i32, gender: i32, animation: i32) -> Option<String> {
        let _phase = profile::phase("core anim_clip_combat");
        let mut buffer = [0 as c_char; 256];
        (unsafe { ffi::dl_anim_clip_combat(self.0, appearance, gender, animation, buffer.as_mut_ptr(), buffer.len()) }
            != 0)
            .then(|| text(buffer.as_ptr()))
    }

    /// [`Index::anim_clip`] with no replacement: the row's own node alone (`HasAnimation` 0x00694E70).
    pub fn anim_clip_exact(&self, appearance: i32, gender: i32, animation: i32) -> Option<String> {
        let _phase = profile::phase("core anim_clip_exact");
        let mut buffer = [0 as c_char; 256];
        (unsafe { ffi::dl_anim_clip_exact(self.0, appearance, gender, animation, buffer.as_mut_ptr(), buffer.len()) }
            != 0)
            .then(|| text(buffer.as_ptr()))
    }

    /// An animation's clip as `CCObject::Play` (0x0069B3D0) finds it: the row's own, or once its `Replacement`'s
    /// (`GetAnimReplacement` 0x005CA6E0) where the creature's trees lack the row.
    pub fn anim_clip(&self, appearance: i32, gender: i32, animation: i32) -> Option<String> {
        let _phase = profile::phase("core anim_clip");
        let mut buffer = [0 as c_char; 256];
        (unsafe { ffi::dl_anim_clip(self.0, appearance, gender, animation, buffer.as_mut_ptr(), buffer.len()) } != 0)
            .then(|| text(buffer.as_ptr()))
    }

    /// The flags of the node an animation's clip is in a creature's trees (the .anb's 4027: 1 plays once, as
    /// `ModelAnimationTree::IsLooping` 0x00813CA0 reads it), found as `anim_clip` finds it: `None`
    /// where there are no trees (no model), `Some(None)` for a clip with no node.
    pub fn anim_clip_flags(&self, appearance: i32, gender: i32, animation: i32) -> Option<Option<u32>> {
        let _phase = profile::phase("core anim_clip_flags");
        match unsafe { ffi::dl_anim_clip_loops(self.0, appearance, gender, animation) } {
            -2 => None,
            flags if flags < 0 => Some(None),
            flags => Some(Some(flags as u32)),
        }
    }

    /// The flags of the node an animation's clip is in one named tree (a placeable's BlendTree): `None` where the tree is
    /// missing, `Some(None)` for a clip with no node.
    pub fn anim_clip_flags_in_tree(&self, tree: &str, animation: i32) -> Option<Option<u32>> {
        let tree = c_text(tree).ok()?;
        match unsafe { ffi::dl_anim_clip_loops_in_tree(self.0, tree.as_ptr(), animation) } {
            -1 => None,
            i32::MIN => Some(None),
            flags => Some(Some(flags as u32)),
        }
    }

    /// Whether a creature first made as apr_base row `first` can take the appearance of row `target` (core's
    /// `character::CanTakeAppearance` over `KindMask` of the first row's ModelType, as `SETAPPEARANCETYPE` 0x00674C80 tests
    /// it); `None` where either row is missing.
    pub fn model_takes_appearance(&self, first: i32, target: i32) -> Option<bool> {
        match unsafe { ffi::dl_model_takes_appearance(self.0, first, target) } {
            -1 => None,
            taken => Some(taken != 0),
        }
    }

    /// A cell of a merged table by its m2da_base ID, merged as the game merges it.
    pub fn worksheet_cell(&self, worksheet: i32, row: i32, column: &str) -> Result<Cell> {
        let _phase = profile::phase("core worksheet_cell");
        let c = c_text(column)?;
        let (mut number, mut buffer) = (0f64, [0 as c_char; 256]);
        let kind = unsafe {
            ffi::dl_worksheet_cell(
                self.0,
                worksheet,
                row,
                c.as_ptr(),
                &mut number,
                buffer.as_mut_ptr(),
                buffer.len(),
            )
        };
        cell_of(kind, number, &buffer).ok_or_else(last_error)
    }
}

/// The wind a `.wnd` gives the trees (core's wind::WindOf; DAOLib dev/TREES.md 5): what the exe hands each tree
/// CSpeedWind (`LoadWinds` 0x005369C0): strength, direction, the gusts' strengths and durations, the frequency a second.
pub fn wind_read(bytes: &[u8]) -> Option<[f32; 9]> {
    let mut out = [0f32; 9];
    let n = u32::try_from(bytes.len()).ok()?;
    (unsafe { ffi::dl_wind_read(bytes.as_ptr(), n, out.as_mut_ptr()) } != 0).then_some(out)
}

/// A `.wnd`'s cloth block and the wind's own strength and direction (core's wind::Wind), the numbers a cloth's first
/// update takes from the level (`SampleWorldWind` 0x005865F0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClothWindBlock {
    pub response: f32,
    pub response_limit: f32,
    pub strength: f32,
    pub gust_strength: [f32; 2],
    pub gust_duration: [f32; 2],
    pub gust_interval: [f32; 2],
    pub gust_direction_change: f32,
    pub gust_axis_ratio: [f32; 3],
    /// The wind's own strength (WndStrength) and direction.
    pub world_strength: f32,
    pub world_direction: [f32; 3],
}

pub fn wind_cloth_read(bytes: &[u8]) -> Option<ClothWindBlock> {
    let mut o = [0f32; 17];
    let n = u32::try_from(bytes.len()).ok()?;
    (unsafe { ffi::dl_wind_cloth_read(bytes.as_ptr(), n, o.as_mut_ptr()) } != 0).then_some(ClothWindBlock {
        response: o[0],
        response_limit: o[1],
        strength: o[2],
        gust_strength: [o[3], o[4]],
        gust_duration: [o[5], o[6]],
        gust_interval: [o[7], o[8]],
        gust_direction_change: o[9],
        gust_axis_ratio: [o[10], o[11], o[12]],
        world_strength: o[13],
        world_direction: [o[14], o[15], o[16]],
    })
}

/// A data table's column as the game names it (core's GdaColumnHash): the CRC32 of the name in lower
/// case as UTF-16LE, what a table stores and the scripts' `HASH_*` constants give.
pub fn gda_column_hash(name: &str) -> u32 {
    c_text(name).map_or(0, |n| unsafe { ffi::dl_gda_column_hash(n.as_ptr()) })
}

/// A table column's GFF4 type (DAOLib's `gff4::Type`) as [`Index::worksheet_column_types`] gives it: the byte a
/// `GetBool` reads.
pub const GFF4_U8: u16 = 0;
/// The 32-bit integer a `GetInt` reads.
pub const GFF4_S32: u16 = 5;
/// The float a `GetFloat` reads.
pub const GFF4_F32: u16 = 8;
/// The text a `GetString` reads.
pub const GFF4_STRING: u16 = 14;

/// An effect type's script constant, "EFFECT_TYPE_STUN" (DAOLib's generated ScriptConstants.h, from script.ldf and
/// effect_constants_h.nss, as Eluvian names them); none for a type no constant names.
pub fn effect_type_name(kind: i32) -> Option<String> {
    Some(text(unsafe { ffi::dl_effect_type_name(kind) })).filter(|n| !n.is_empty())
}

impl Index {
    /// The IDs of a merged table's rows the game takes, by its m2da_base ID, sorted by ID as the engine's one row vector is
    /// (DAOLib dev/FILES.md:96): a row index is a place in this list.
    pub fn worksheet_rows(&self, worksheet: i32) -> Result<Vec<i32>> {
        let count = unsafe { ffi::dl_worksheet_rows(self.0, worksheet, std::ptr::null_mut(), 0) };
        let Ok(count) = usize::try_from(count) else {
            return Err(last_error());
        };
        let mut ids = vec![0i32; count];
        unsafe { ffi::dl_worksheet_rows(self.0, worksheet, ids.as_mut_ptr(), ids.len()) };
        Ok(ids)
    }

    /// The table files whose names start with `prefix` (any case), in the order the game lists them (their sources', then
    /// by name: core's `SortFiles`), each the copy the game takes: the parts of an M2DA the engine builds from a prefix
    /// alone, as `M2DA::M2DA(L"PRCSCR_")` (0x006FBA00) does. The names keep ".gda".
    pub fn prefix_files(&self, prefix: &str) -> Result<Vec<String>> {
        let c = c_text(prefix)?;
        let size = unsafe { ffi::dl_prefix_files(self.0, c.as_ptr(), std::ptr::null_mut(), 0) };
        let Ok(size) = usize::try_from(size) else {
            return Err(last_error());
        };
        let mut bytes = vec![0u8; size];
        unsafe { ffi::dl_prefix_files(self.0, c.as_ptr(), bytes.as_mut_ptr().cast(), bytes.len()) };
        Ok(String::from_utf8_lossy(&bytes).lines().map(str::to_owned).collect())
    }

    /// The files of a type (`extension` with its dot, any case: ".map"), each the copy the game takes, in the order the
    /// game lists them: by source (add-ins, then the core, then the offers), then by name in lower case (core's
    /// `Index::Listed`, DAOLib dev/FILES.md). The order the world map loads its `.map` files in
    /// (`WorldMap::LoadMapResources` 0x00701990, through `ListNames` 0x004C56B0).
    pub fn listed_files(&self, extension: &str) -> Result<Vec<String>> {
        let c = c_text(extension)?;
        let size = unsafe { ffi::dl_listed_files(self.0, c.as_ptr(), std::ptr::null_mut(), 0) };
        let Ok(size) = usize::try_from(size) else {
            return Err(last_error());
        };
        let mut bytes = vec![0u8; size];
        unsafe { ffi::dl_listed_files(self.0, c.as_ptr(), bytes.as_mut_ptr().cast(), bytes.len()) };
        Ok(String::from_utf8_lossy(&bytes).lines().map(str::to_owned).collect())
    }

    /// The IDs of the rows of a table file the game takes (`ts_x.gda`), in the file's order.
    pub fn table_rows(&self, table: &str) -> Result<Vec<i32>> {
        let c = c_text(table)?;
        let count = unsafe { ffi::dl_table_rows(self.0, c.as_ptr(), std::ptr::null_mut(), 0) };
        let Ok(count) = usize::try_from(count) else {
            return Err(last_error());
        };
        let mut ids = vec![0i32; count];
        unsafe { ffi::dl_table_rows(self.0, c.as_ptr(), ids.as_mut_ptr(), ids.len()) };
        Ok(ids)
    }

    /// The hashes of a merged table's columns (`gda_column_hash`), the ID column too, by its
    /// m2da_base ID.
    pub fn worksheet_columns(&self, worksheet: i32) -> Result<Vec<u32>> {
        let count = unsafe { ffi::dl_worksheet_columns(self.0, worksheet, std::ptr::null_mut(), 0) };
        let Ok(count) = usize::try_from(count) else {
            return Err(last_error());
        };
        let mut hashes = vec![0u32; count];
        unsafe { ffi::dl_worksheet_columns(self.0, worksheet, hashes.as_mut_ptr(), hashes.len()) };
        Ok(hashes)
    }

    /// The columns of one table file as the game takes it (`bitm_base.gda`), in the file's order: each its hash
    /// (`gda_column_hash`) and its GFF4 type as the rows' template holds it ([`GFF4_U8`], [`GFF4_S32`], [`GFF4_F32`],
    /// [`GFF4_STRING`], ...), none where the template has no such field.
    pub fn worksheet_column_types(&self, file: &str) -> Result<Vec<(u32, Option<u16>)>> {
        let c = c_text(file)?;
        let null = std::ptr::null_mut();
        let count = unsafe { ffi::dl_worksheet_column_types(self.0, c.as_ptr(), null, null.cast(), 0) };
        let Ok(count) = usize::try_from(count) else {
            return Err(last_error());
        };
        let mut hashes = vec![0u32; count];
        let mut types = vec![0i32; count];
        unsafe { ffi::dl_worksheet_column_types(self.0, c.as_ptr(), hashes.as_mut_ptr(), types.as_mut_ptr(), count) };
        Ok(hashes
            .into_iter()
            .zip(types)
            .map(|(hash, kind)| (hash, u16::try_from(kind).ok()))
            .collect())
    }

    /// Whether a cell of a merged table is a float, its column's type 2 (`Gui_Get2DACellAsString` 0x0051C580 reads those through
    /// the M2DA's float slot, and writes them with `%f`); an int, a bool, a string or no cell is not.
    pub fn worksheet_cell_is_float(&self, worksheet: i32, row: i32, column: u32) -> bool {
        unsafe { ffi::dl_worksheet_cell_is_float(self.0, worksheet, row, column) == 1 }
    }

    /// A cell of a merged table by its m2da_base ID, its row's ID and its column's hash
    /// (`gda_column_hash`).
    pub fn worksheet_cell_hashed(&self, worksheet: i32, row: i32, column: u32) -> Result<Cell> {
        let (mut number, mut buffer) = (0f64, [0 as c_char; 256]);
        let kind = unsafe {
            ffi::dl_worksheet_cell_hashed(
                self.0,
                worksheet,
                row,
                column,
                &mut number,
                buffer.as_mut_ptr(),
                buffer.len(),
            )
        };
        cell_of(kind, number, &buffer).ok_or_else(last_error)
    }
}

/// A conversation line's condition or action (core's PlotCheck): a plot's flag tested or set (the
/// plot by its GUID; flag 0 where none is written; the test as the file has it), or a script with a parameter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlotCheck {
    pub plot: String,
    pub flag: i32,
    pub test: u8,
    pub script: String,
    pub parameter: i32,
}

impl PlotCheck {
    pub fn is_empty(&self) -> bool {
        self.plot.is_empty() && self.script.is_empty()
    }
}

/// A conversation's line (core's ConversationLine).
#[derive(Clone, Debug, Default)]
pub struct ConversationLine {
    /// Whether the player says it (an RPLY), else the NPC (an NTRY).
    pub player: bool,
    /// Its text's string reference (0xFFFFFFFF for none).
    pub text: u32,
    /// Who speaks it and to whom: a tag, OWNER or PLAYER.
    pub speaker: String,
    pub listener: String,
    pub icon: i32,
    pub condition: PlotCheck,
    pub action: PlotCheck,
    pub children: Vec<u32>,
    pub fast_path: bool,
    pub skip: bool,
    /// Spoken in the world as a bark, not in dialogue mode (a conversation whose opening line is so
    /// is ambient throughout, lib-agent-2's reading).
    pub ambient: bool,
    pub no_vo_in_game: bool,
    pub revert_animation: bool,
    /// Its Visibility (12206): 0 offered always, 1 once in a conversation, 2 once in a game (the
    /// engine's IsLineAvailable and PlayLine, 0x007F05B0, 0x007F0C80, 0x007F1640, 0x007F1700).
    pub visibility: i32,
    /// A row of the Animations table played with it; None for none.
    pub animation: Option<u32>,
    /// The objects it activates or deactivates, each a tag and when (1 activate at its start, 2
    /// after it, 3 deactivate at its start, 4 after it).
    pub switches: Vec<(String, i32)>,
    /// Whether it plays a cutscene.
    pub cutscene: bool,
    /// Its cut (DAOLib #179): the .cut it names (empty for none, or for one it holds itself:
    /// `cutscene_in_line`, read with Cutscene::of_line), its ConversationStageName, and whether the
    /// stage is put at the speaker (StageAtCurrentLocation).
    pub cutscene_name: String,
    pub cutscene_in_line: bool,
    pub stage: String,
    pub stage_at_speaker: bool,
    /// Its slideshow picture (ConversationLineSlideShowTexture, 12218), "ss_shield.dds"; empty for none.
    pub slideshow: String,
}

/// A conversation (core's ConversationFile, a .dlg): its lines by index (None where one does not
/// read), and the lines it may open with, first to last.
#[derive(Clone, Debug, Default)]
pub struct Conversation {
    pub lines: Vec<Option<ConversationLine>>,
    pub starts: Vec<u32>,
    /// Its voice bank (ConversationVOBank, 12004): a line's voice is `<bank>/VO/<strref>_m` (or
    /// `_f`); empty where it has none.
    pub voice_bank: String,
    /// Its end action (ConversationEnd, 12003; core's `ConversationFile::End`): the plot's flag set to `test` and the script
    /// run with `parameter`. Built by `parse` with the engine's defaults where the file lacks it (no plot, no script, flag 0,
    /// the value true); a `Default` conversation has an empty one.
    pub end: PlotCheck,
}

impl Conversation {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Conversation::parse");
        let raw = unsafe { ffi::dl_conversation_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let check = |c: &ffi::PlotCheck| PlotCheck {
            plot: text(c.plot),
            flag: c.flag,
            test: c.test,
            script: text(c.script),
            parameter: c.parameter,
        };
        let empty = || ffi::PlotCheck {
            plot: std::ptr::null(),
            flag: 0,
            test: 0,
            script: std::ptr::null(),
            parameter: 0,
        };
        let lines = (0..unsafe { ffi::dl_conversation_line_count(raw) })
            .map(|i| {
                let (mut kind, mut t, mut icon, mut fast, mut skip) = (0u8, 0u32, 0i32, 0u8, 0u8);
                let (mut speaker, mut listener): (*const c_char, *const c_char) = (std::ptr::null(), std::ptr::null());
                let (mut condition, mut action) = (empty(), empty());
                let read = unsafe {
                    ffi::dl_conversation_line(
                        raw,
                        i,
                        &mut kind,
                        &mut t,
                        &mut speaker,
                        &mut listener,
                        &mut icon,
                        &mut condition,
                        &mut action,
                        &mut fast,
                        &mut skip,
                    )
                };
                let (mut ambient, mut no_vo, mut revert, mut animation) = (0u8, 0u8, 0u8, u32::MAX);
                unsafe {
                    ffi::dl_conversation_line_play(raw, i, &mut ambient, &mut no_vo, &mut revert, &mut animation)
                };
                let (mut cut, mut stage, mut at_speaker, mut in_line): (*const c_char, *const c_char, u8, u8) =
                    (std::ptr::null(), std::ptr::null(), 0, 0);
                unsafe { ffi::dl_conversation_line_cut(raw, i, &mut cut, &mut stage, &mut at_speaker, &mut in_line) };
                (read != 0).then(|| ConversationLine {
                    player: kind == 1,
                    text: t,
                    speaker: text(speaker),
                    listener: text(listener),
                    icon,
                    condition: check(&condition),
                    action: check(&action),
                    children: (0..unsafe { ffi::dl_conversation_child_count(raw, i) })
                        .map(|c| unsafe { ffi::dl_conversation_child(raw, i, c) })
                        .collect(),
                    fast_path: fast != 0,
                    skip: skip != 0,
                    ambient: ambient != 0,
                    no_vo_in_game: no_vo != 0,
                    revert_animation: revert != 0,
                    visibility: unsafe { ffi::dl_conversation_line_visibility(raw, i) },
                    animation: (animation != u32::MAX).then_some(animation),
                    switches: (0..unsafe { ffi::dl_conversation_switch_count(raw, i) })
                        .filter_map(|k| {
                            let mut tag: *const c_char = std::ptr::null();
                            let value = unsafe { ffi::dl_conversation_switch(raw, i, k, &mut tag) };
                            (value != 0).then(|| (text(tag), value))
                        })
                        .collect(),
                    cutscene: unsafe { ffi::dl_conversation_line_has_cutscene(raw, i) } != 0,
                    cutscene_name: text(cut),
                    cutscene_in_line: in_line != 0,
                    stage: text(stage),
                    stage_at_speaker: at_speaker != 0,
                    slideshow: text(unsafe { ffi::dl_conversation_line_slideshow(raw, i) }),
                })
            })
            .collect();
        let starts = (0..unsafe { ffi::dl_conversation_start_count(raw) })
            .map(|i| unsafe { ffi::dl_conversation_start(raw, i) })
            .collect();
        let voice_bank = text(unsafe { ffi::dl_conversation_voice_bank(raw) });
        let mut end = empty();
        unsafe { ffi::dl_conversation_end(raw, &mut end) };
        let end = check(&end);
        unsafe { ffi::dl_conversation_free(raw) };
        Ok(Self {
            lines,
            starts,
            voice_bank,
            end,
        })
    }
}

/// One state's walk-grid patch of a placeable: its cells (row by row, a byte each, the kind the
/// low four bits) in the placeable's own space, a cell's point base + index * cell + padding.
#[derive(Clone, Debug, Default)]
pub struct WalkPatch {
    pub columns: i32,
    pub rows: i32,
    pub cell: f32,
    pub base: [f32; 2],
    pub padding: f32,
    pub cells: Vec<u8>,
}

/// A placeable's walk-grid patches (core's navigation::PatchesOf, a .pwk), one a state, in the
/// engine's order.
pub fn walk_patches(bytes: &[u8]) -> Result<Vec<WalkPatch>> {
    let raw = unsafe { ffi::dl_walk_patches_parse(bytes.as_ptr(), bytes.len()) };
    if raw.is_null() {
        return Err(last_error());
    }
    let out = (0..unsafe { ffi::dl_walk_patches_count(raw) })
        .map(|state| {
            let mut p = WalkPatch::default();
            unsafe {
                ffi::dl_walk_patch(
                    raw,
                    state,
                    &mut p.columns,
                    &mut p.rows,
                    &mut p.cell,
                    p.base.as_mut_ptr(),
                    &mut p.padding,
                )
            };
            let n = (p.columns.max(0) * p.rows.max(0)) as usize;
            let cells = unsafe { ffi::dl_walk_patch_cells(raw, state) };
            if !cells.is_null() && n > 0 {
                p.cells = unsafe { std::slice::from_raw_parts(cells, n) }.to_vec();
            }
            p
        })
        .collect();
    unsafe { ffi::dl_walk_patches_free(raw) };
    Ok(out)
}

/// A cutscene (core's cutscene::CutsceneOf, a .cut): the script run when it ends or is skipped, its
/// length, its area (and whether one must be current), its frames a second (0 for none: the engine
/// takes 30), its own blend tree, its stage, and its actors with their actions.
#[derive(Clone, Debug, Default)]
pub struct Cutscene {
    pub end_script: String,
    pub run_time: f32,
    pub area: String,
    pub area_required: bool,
    pub fps: u32,
    pub blend_tree: String,
    pub stage: String,
    pub play_until_vo: bool,
    /// CutsceneHenchmanTag: the creature whose actor a stage camera's henchman lookup follows.
    pub henchman_tag: String,
    /// CutsceneShadowRadius (5020): the shadows' range while the cut plays, 30.0 where unwritten.
    pub shadow_radius: f32,
    /// CutsceneEnableLevelFBEs (5013): the area's own frame-buffer effects stay on while the cut plays; true where
    /// unwritten.
    pub enable_level_fbes: bool,
    /// CutsceneLightOcclusion (5021): the sun's shade under figures (the light manager's subset switch) while the cut
    /// plays; false where unwritten.
    pub light_occlusion: bool,
    /// The cut's field 5012 (0x1394) as the file has it, a byte; None where unwritten. `CutscenePlayer::Load` (0x007E1910)
    /// reads it into the player's +0x11B, whether its clips' events are fired (core's `cutscene::load_fires_clip_events`).
    /// `parse` and `of_line` take it from the file by its label, through the generic reader ([`Gff4`]).
    pub clip_events: Option<u8>,
    /// The cut's field 5008 (0x1390): a movie of its own, the name without its extension, empty for none.
    /// `CutscenePlayer::Load` (0x007E1910) reads it into the player's +0x124 (PUSH 0x1390 at 0x007E1955, empty where unwritten:
    /// the default `DAT_00ADEF14`); `CutscenePlayer::Update` (0x007E3D30) plays it in place of the cut (core's
    /// `cutscene::update_cut_movie`). `parse` and `of_line` take it from the file by its label, through the generic reader
    /// ([`Gff4`]).
    pub movie: String,
    /// CutsceneHenchmanActions (5051): actions added to the henchman's actor, read as an actor's are.
    pub henchman_actions: Vec<CutsceneAction>,
    /// The player's LOD position by time (CutsceneLodCurves: x, y and z in the origin's frame; none, or not three, for a
    /// cut without), and that frame's place and turn (a quaternion, x, y, z, w).
    pub lod_curves: Vec<CutsceneCurve>,
    pub lod_origin_position: [f32; 3],
    pub lod_origin_orientation: [f32; 4],
    pub actors: Vec<CutsceneActor>,
}

/// A cutscene's actor (core's cutscene::Actor): a camera, the master, or a figure, which a mapping
/// tag binds to the area's creature of that tag. Quaternions (x, y, z, w).
#[derive(Clone, Debug, Default)]
pub struct CutsceneActor {
    pub name: String,
    pub id: u32,
    /// "tools_null" for a camera or the master.
    pub model: String,
    /// Its template; empty for none.
    pub creature: String,
    pub mapping_tag: String,
    /// The actor's id the camera is aimed at; None for none.
    pub camera_target: Option<u32>,
    /// CutsceneActorPose: its pose clip pose_<n>.
    pub pose: Option<i32>,
    pub origin_position: [f32; 3],
    pub origin_orientation: [f32; 4],
    pub final_position: [f32; 3],
    pub final_orientation: [f32; 4],
    pub master: bool,
    pub scale: f32,
    /// CutsceneActorInventory (5217): the inventory slots it keeps on, by bit (the engine's
    /// Actor::ClearUnmaskedSlots, 0x007CD1C0).
    pub inventory: u8,
    /// CutsceneActorPoseHumanoid (5213, written 255 or 0): one of the follower animation hack's tests (ApplyFollowerAniHack
    /// 0x007E33C0, +0x451).
    pub pose_humanoid: bool,
    /// CutsceneActorAmbientAnim (5225, -1 for none): the AMBIENT_ANIM_PATTERN a conversation's release of the actor restores when
    /// it is above 0 (`ReleaseParticipant` 0x007F0790; the actor's +0x4EC, read in `EC::Cutscene::Actor::Actor` 0x007DFC60).
    pub ambient_anim: i32,
    /// CutsceneActionApplycrustTargetID (5640): the id of the actor it is a crust of, none for -1 (`EC::Cutscene::Actor::Actor`
    /// reads it into +0x508 at 0x007E03C3, -1 for an actor without it); `CutscenePlayer::MoveCrustActorsToEnd` (0x007D80A0)
    /// binds such actors after the others.
    pub crust_parent: Option<i32>,
    /// CutsceneActorTransitionDelay (5218, 0 where unwritten): the follower pose's start (`EC::Cutscene::Actor::Actor` stores it
    /// at +0x4D8, 0x007E02F7).
    pub transition_delay: f32,
    /// CutsceneActorPreviousPose (5219, -1 where unwritten): the pose the creature stood in before the cut
    /// (`EC::Cutscene::Actor::Actor` stores it at +0x458, 0x007E032A); None for -1.
    pub previous_pose: Option<i32>,
    /// CutsceneActorLod (5224, 0 where unwritten, as stored): the model level `Actor::Bind` forces on the actor's model
    /// (`EC::Cutscene::Actor::Actor` stores it at +0x4E8, 0x007E03F8; `ForceModelLevel` 0x007CD160 reads it, every value).
    pub lod: i32,
    /// CutsceneActorPoseSpeed (5212, 1 where unwritten): the rate of its pose loop (`EC::Cutscene::Actor::Actor` 0x007DFC60
    /// stores it at +0x4D4, 0x007E0291; `UpdateFollowerAniHack` 0x007D6140 plays the loop at `((t - length) - delay) * rate +
    /// offset`). DAOLib #340.
    pub pose_speed: f32,
    pub actions: Vec<CutsceneAction>,
}

/// One of an actor's actions (core's cutscene::Action): the fields of its own template, the others
/// empty, 0 or -1.
#[derive(Clone, Debug, Default)]
pub struct CutsceneAction {
    /// Its template: "AANI", "TRAK", "ASLN".
    pub kind: String,
    /// CutsceneActionType: 4 an animation, 11 the active camera, 13 the field of view, 17 a
    /// position track, 18 an orientation track, 23 a spoken line, 47 a skip marker.
    pub kind_type: u8,
    /// Seconds into the cutscene; a stop of 1e10 is its end.
    pub start: f32,
    pub stop: f32,
    pub category: u8,
    pub curves: Vec<CutsceneCurve>,
    pub animation: String,
    pub speed: f32,
    pub start_offset: f32,
    /// A spoken line's string reference (0xFFFFFFFF for none).
    pub text: u32,
    pub vo_bank: String,
    /// AnimateFace's CutsceneActionSpeakLineFaHeadMove: the face player's level (0 or 1).
    pub fa_head_move: bool,
    /// ASLN's CutsceneActionSpeakLineNoVOIngame (5565): the line's voice is not played in the game; 0 if unwritten (0x007DC2A7).
    pub no_vo_in_game: bool,
    pub sound: String,
    /// Another actor's id: the active camera's, a look's, a link's; -1 for none.
    pub actor: i32,
    pub node: i32,
    pub tag: String,
    pub look_at: String,
    pub visible: bool,
    pub draw_main: bool,
    pub draw_off: bool,
    pub effect: String,
    pub movie: String,
    /// AJSC (JumpToCamera): its tag is a place's, whose default camera is the camera (5570).
    pub stage_camera_default: bool,
    /// AJSC: the camera is the default camera of the henchman's first place (5571; first).
    pub stage_camera_henchman: bool,
    /// ACHT (ActionHeadtracking; DAOLib #245): the look-at multiplier set on its first frame (5621).
    pub look_speed: f32,
    /// ACHT: the creature's facing refreshed on its first frame (5628), and on each step while it runs (5629).
    pub realign_start: bool,
    pub realign_continue: bool,
    /// ASHK (a shake, 20; DAOLib #301): 1 turns the actor, 2 moves it, any other does nothing (5600).
    pub shake_type: u8,
    pub shake_seed: u32,
    pub shake_frequency: f32,
    /// 0 white, 1 smooth, 2 fractal (5605).
    pub shake_noise_type: u8,
    pub shake_correlated: bool,
    pub shake_roughness: f32,
    pub shake_ramp_in: f32,
    pub shake_ramp_out: f32,
    /// ALNK (a link, 27): the target is a crust hook of its model (5636), and the actor's pose in its origin's frame is
    /// applied (5637). Its target is `actor`, its node `node` (a weaponparts.gda row).
    pub link_is_target_crust: bool,
    pub link_use_offset: bool,
    /// ACTP (36): the cloth physics switch. AGOR (45): the gore level.
    pub cloth_physics: bool,
    pub gore: f32,
    /// AFOG (46): none for another action.
    pub fog: Option<CutFog>,
    /// AANI's travel (DAOLib #287, the cut's own GAD keys): PlayGad (5405), BlendGad (5410), ExtendGad (5411) and
    /// ApplyFutureGads (5413).
    pub play_gad: bool,
    pub blend_gad: bool,
    pub extend_gad: bool,
    pub apply_future_gads: bool,
    /// CutsceneActionAnimLinkToMovement (5407, the action's +0x6C; 0 where unwritten and under PlayGad, DAOLib #340): above 0 the
    /// clip's time follows [`CutsceneAction::link_distances`], not the clock (`ActionPlayAnimation::Update` 0x007DB400,
    /// 0x007DB5AD-0x007DB642).
    pub link_to_movement: f32,
    /// CutsceneActionAnimLinkToMoveDist (5412, +0xC4/+0xC8): a key each 1/30 s, in the file's order.
    pub link_distances: Vec<f32>,
    /// GadKeysPos (5408) as (time, x, y, z) and GadKeysOri (5409) as (time, x, y, z, w), flat, in the file's order:
    /// where the clip's root has gone, cumulative from its start. Sampled by [`CutsceneAction::travel_at`].
    pub gad_positions: Vec<f32>,
    pub gad_orientations: Vec<f32>,
    /// AFBE: the effect's parameters, each with the curve that moves it.
    pub parameters: Vec<EffectParameter>,
}

/// Keys read through the shim (a travel's, the link's distances): the count asked first, then the keys, `width` floats each.
fn gad_keys(width: usize, read: impl Fn(*mut f32, u32) -> u32) -> Vec<f32> {
    let count = read(std::ptr::null_mut(), 0) as usize;
    let mut keys = vec![0.0f32; count * width];
    if count > 0 {
        read(keys.as_mut_ptr(), u32::try_from(count).unwrap_or(u32::MAX));
    }
    keys
}

impl CutsceneAction {
    /// How far the clip's travel has taken its actor at a time on the cut's clock: its position keys and orientation keys
    /// sampled at the time since its start, by core's `gad::PositionAt` and `OrientationAt` (the sampler a clip's .gad
    /// uses, `Gad::position_at`; the engine's `0x00A38DE0`, `0x00A38D20`): the first key before the first and the last after
    /// the last. None for no keys.
    pub fn travel_at(&self, time: f32) -> (Option<[f32; 3]>, Option<[f32; 4]>) {
        let local = time - self.start;
        let mut xyz = [0.0f32; 3];
        let mut xyzw = [0.0f32; 4];
        let position = (unsafe {
            ffi::dl_gad_keys_position_at(
                self.gad_positions.as_ptr(),
                self.gad_positions.len() / 4,
                local,
                xyz.as_mut_ptr(),
            )
        } != 0)
            .then_some(xyz);
        let orientation = (unsafe {
            ffi::dl_gad_keys_orientation_at(
                self.gad_orientations.as_ptr(),
                self.gad_orientations.len() / 5,
                local,
                xyzw.as_mut_ptr(),
            )
        } != 0)
            .then_some(xyzw);
        (position, orientation)
    }
}

/// An AFOG action's fog (the global override 0x005389B0 takes it): whether it is on, its colour, intensity, cap and zenith.
#[derive(Clone, Copy, Debug, Default)]
pub struct CutFog {
    pub enabled: bool,
    pub color: [f32; 3],
    pub intensity: f32,
    pub cap: f32,
    pub zenith: f32,
}

/// An AFBE action's effect parameter: its name, its own value, and the action's curve that moves it.
#[derive(Clone, Debug, Default)]
pub struct EffectParameter {
    pub name: String,
    pub value: f32,
    /// The action's curve; None for none.
    pub curve: Option<usize>,
    /// The element of a vector parameter.
    pub vector: Option<usize>,
}

/// A curve of an action: its base (its value with no vertices) and its vertices on the cutscene's
/// clock.
#[derive(Clone, Debug, Default)]
pub struct CutsceneCurve {
    pub base: f32,
    pub vertices: Vec<CurveVertex>,
}

/// A curve's vertex (time, value) and the transition after it to the next: 0 a 2-D cubic Bezier
/// whose controls are absolute (time, value) points, 1 linear, 2 step.
#[derive(Clone, Copy, Debug, Default)]
pub struct CurveVertex {
    pub time: f32,
    pub value: f32,
    pub transition: u8,
    pub control1: [f32; 2],
    pub control2: [f32; 2],
}

impl CutsceneCurve {
    /// The curve's value at a time on the cutscene's clock, as the engine samples it (core's
    /// cutscene::ValueAt, DAOLib #184).
    pub fn value_at(&self, time: f32) -> f32 {
        let vertices: Vec<ffi::dl_curve_vertex> = self
            .vertices
            .iter()
            .map(|v| ffi::dl_curve_vertex {
                time: v.time,
                value: v.value,
                kind: v.transition,
                control1: v.control1,
                control2: v.control2,
            })
            .collect();
        unsafe { ffi::dl_curve_value_at(self.base, vertices.as_ptr(), vertices.len(), time) }
    }
}

/// The label of the cut's field `CutscenePlayer::Load` reads into the player's +0x11B (PUSH 0x1394 at 0x007E20A6).
const CUTSCENE_CLIP_EVENTS: u32 = 5012;
/// The label of the cut's own movie, which `CutscenePlayer::Load` reads into the player's +0x124 (PUSH 0x1390 at 0x007E1955).
const CUTSCENE_MOVIE: u32 = 5008;
/// The label of a conversation's list of lines (0x2EE2, `Conversation::GetLine` 0x0068D840).
const CONVERSATION_LINES: u32 = 12002;
/// The label of a line's own cut struct (0x2FB3, `Conversation::GetLineCut` 0x007EFCC0).
const CONVERSATION_LINE_CUT: u32 = 12211;

impl Cutscene {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Cutscene::parse");
        let raw = unsafe { ffi::dl_cutscene_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let mut out = Self::of(raw);
        unsafe { ffi::dl_cutscene_free(raw) };
        let file = Gff4::parse(bytes).ok();
        let root = file.as_ref().and_then(|file| file.root());
        out.clip_events = root
            .as_ref()
            .and_then(|root| root.int(CUTSCENE_CLIP_EVENTS))
            .map(|byte| byte as u8);
        out.movie = root.and_then(|root| root.string(CUTSCENE_MOVIE)).unwrap_or_default();
        Ok(out)
    }

    /// The cut a conversation's line holds in its own file (ConversationFile::LineCutscene), from
    /// the conversation's bytes.
    pub fn of_line(conversation: &[u8], line: u32) -> Result<Self> {
        let raw = unsafe { ffi::dl_conversation_parse(conversation.as_ptr(), conversation.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let cut = unsafe { ffi::dl_conversation_line_cutscene(raw, line) };
        let out = if cut.is_null() {
            Err(last_error())
        } else {
            let mut out = Self::of(cut);
            unsafe { ffi::dl_cutscene_free(cut) };
            // The line's cut where the engine finds it: the line of that index in the conversation's list
            // (`Conversation::GetLine` 0x0068D840), its cut struct (`Conversation::GetLineCut` 0x007EFCC0).
            let file = Gff4::parse(conversation).ok();
            let cut = file.as_ref().and_then(|file| {
                file.root()?
                    .list(CONVERSATION_LINES)
                    .get(line as usize)?
                    .child(CONVERSATION_LINE_CUT)
            });
            out.clip_events = cut
                .as_ref()
                .and_then(|cut| cut.int(CUTSCENE_CLIP_EVENTS))
                .map(|byte| byte as u8);
            out.movie = cut.and_then(|cut| cut.string(CUTSCENE_MOVIE)).unwrap_or_default();
            Ok(out)
        };
        unsafe { ffi::dl_conversation_free(raw) };
        out
    }

    fn of(raw: *const ffi::Cutscene) -> Self {
        let actors = (0..unsafe { ffi::dl_cutscene_actor_count(raw) })
            .filter_map(|a| {
                let mut f: ffi::CutsceneActor = unsafe { std::mem::zeroed() };
                if unsafe { ffi::dl_cutscene_actor_at(raw, a, &mut f) } == 0 {
                    return None;
                }
                let actions = (0..f.actions).filter_map(|n| cutscene_action(raw, a, n)).collect();
                Some(CutsceneActor {
                    name: text(f.name),
                    id: f.id,
                    model: text(f.model),
                    creature: text(f.creature),
                    mapping_tag: text(f.mapping_tag),
                    camera_target: u32::try_from(f.camera_target).ok(),
                    pose: (f.pose >= 0).then_some(f.pose),
                    origin_position: f.origin_position,
                    origin_orientation: f.origin_orientation,
                    final_position: f.final_position,
                    final_orientation: f.final_orientation,
                    master: f.master != 0,
                    scale: f.scale,
                    inventory: f.inventory,
                    pose_humanoid: f.pose_humanoid != 0,
                    ambient_anim: f.ambient_anim,
                    crust_parent: (f.crust_parent != -1).then_some(f.crust_parent),
                    transition_delay: f.transition_delay,
                    previous_pose: (f.previous_pose != -1).then_some(f.previous_pose),
                    lod: f.lod,
                    pose_speed: f.pose_speed,
                    actions,
                })
            })
            .collect();
        let (mut lod_origin_position, mut lod_origin_orientation) = ([0f32; 3], [0f32; 4]);
        unsafe {
            ffi::dl_cutscene_lod_origin(
                raw,
                lod_origin_position.as_mut_ptr(),
                lod_origin_orientation.as_mut_ptr(),
            )
        };
        Self {
            end_script: text(unsafe { ffi::dl_cutscene_end_script(raw) }),
            run_time: unsafe { ffi::dl_cutscene_run_time(raw) },
            area: text(unsafe { ffi::dl_cutscene_area(raw) }),
            area_required: unsafe { ffi::dl_cutscene_area_required(raw) } != 0,
            fps: unsafe { ffi::dl_cutscene_fps(raw) },
            blend_tree: text(unsafe { ffi::dl_cutscene_blend_tree(raw) }),
            stage: text(unsafe { ffi::dl_cutscene_stage(raw) }),
            play_until_vo: unsafe { ffi::dl_cutscene_play_until_vo(raw) } != 0,
            henchman_tag: text(unsafe { ffi::dl_cutscene_henchman_tag(raw) }),
            shadow_radius: unsafe { ffi::dl_cutscene_shadow_radius(raw) },
            enable_level_fbes: unsafe { ffi::dl_cutscene_enable_level_fbes(raw) } != 0,
            light_occlusion: unsafe { ffi::dl_cutscene_light_occlusion(raw) } != 0,
            // Read from the file by the callers (`parse`, `of_line`).
            clip_events: None,
            movie: String::new(),
            // The shim keeps the list as the actor one past the last.
            henchman_actions: (0..unsafe { ffi::dl_cutscene_henchman_action_count(raw) })
                .filter_map(|n| cutscene_action(raw, unsafe { ffi::dl_cutscene_actor_count(raw) }, n))
                .collect(),
            lod_curves: (0..unsafe { ffi::dl_cutscene_lod_curve_count(raw) })
                .map(|c| {
                    let mut base = 0.0;
                    let count = unsafe { ffi::dl_cutscene_lod_curve(raw, c, &mut base) };
                    let vertices = (0..count)
                        .map(|k| {
                            let (mut v, mut c1, mut c2, mut kind) = ([0f32; 2], [0f32; 2], [0f32; 2], 0u8);
                            unsafe {
                                ffi::dl_cutscene_lod_curve_vertex(
                                    raw,
                                    c,
                                    k,
                                    v.as_mut_ptr(),
                                    &mut kind,
                                    c1.as_mut_ptr(),
                                    c2.as_mut_ptr(),
                                )
                            };
                            CurveVertex {
                                time: v[0],
                                value: v[1],
                                transition: kind,
                                control1: c1,
                                control2: c2,
                            }
                        })
                        .collect();
                    CutsceneCurve { base, vertices }
                })
                .collect(),
            lod_origin_position,
            lod_origin_orientation,
            actors,
        }
    }
}

/// An actor's action of a cutscene handle, with its curves; None where there is none.
fn cutscene_action(raw: *const ffi::Cutscene, actor: u32, at: u32) -> Option<CutsceneAction> {
    let mut g: ffi::CutsceneAction = unsafe { std::mem::zeroed() };
    if unsafe { ffi::dl_cutscene_action_at(raw, actor, at, &mut g) } == 0 {
        return None;
    }
    let curves = (0..g.curves)
        .map(|c| {
            let mut base = 0.0;
            let count = unsafe { ffi::dl_cutscene_curve(raw, actor, at, c, &mut base) };
            let vertices = (0..count)
                .map(|k| {
                    let (mut v, mut c1, mut c2, mut kind) = ([0f32; 2], [0f32; 2], [0f32; 2], 0u8);
                    unsafe {
                        ffi::dl_cutscene_curve_vertex(
                            raw,
                            actor,
                            at,
                            c,
                            k,
                            v.as_mut_ptr(),
                            &mut kind,
                            c1.as_mut_ptr(),
                            c2.as_mut_ptr(),
                        )
                    };
                    CurveVertex {
                        time: v[0],
                        value: v[1],
                        transition: kind,
                        control1: c1,
                        control2: c2,
                    }
                })
                .collect();
            CutsceneCurve { base, vertices }
        })
        .collect();
    Some(CutsceneAction {
        kind: text(g.kind),
        kind_type: g.kind_type,
        start: g.start,
        stop: g.stop,
        category: g.category,
        curves,
        animation: text(g.animation),
        speed: g.speed,
        start_offset: g.start_offset,
        text: g.text,
        vo_bank: text(g.vo_bank),
        fa_head_move: g.fa_head_move != 0,
        no_vo_in_game: g.no_vo_in_game != 0,
        sound: text(g.sound),
        actor: g.actor,
        node: g.node,
        tag: text(g.tag),
        look_at: text(g.look_at),
        visible: g.visible != 0,
        draw_main: g.draw_main != 0,
        draw_off: g.draw_off != 0,
        effect: text(g.effect),
        movie: text(g.movie),
        stage_camera_default: g.stage_camera_default != 0,
        stage_camera_henchman: g.stage_camera_henchman != 0,
        look_speed: g.look_speed,
        realign_start: g.realign_start != 0,
        realign_continue: g.realign_continue != 0,
        shake_type: g.shake_type,
        shake_seed: g.shake_seed,
        shake_frequency: g.shake_frequency,
        shake_noise_type: g.shake_noise_type,
        shake_correlated: g.shake_correlated != 0,
        shake_roughness: g.shake_roughness,
        shake_ramp_in: g.shake_ramp_in,
        shake_ramp_out: g.shake_ramp_out,
        link_is_target_crust: g.link_is_target_crust != 0,
        link_use_offset: g.link_use_offset != 0,
        cloth_physics: g.cloth_physics != 0,
        gore: g.gore,
        fog: (g.has_fog != 0).then_some(CutFog {
            enabled: g.fog_enabled != 0,
            color: g.fog_color,
            intensity: g.fog_intensity,
            cap: g.fog_cap,
            zenith: g.fog_zenith,
        }),
        play_gad: g.play_gad != 0,
        blend_gad: g.blend_gad != 0,
        extend_gad: g.extend_gad != 0,
        apply_future_gads: g.apply_future_gads != 0,
        link_to_movement: g.link_to_movement,
        link_distances: gad_keys(1, |out, capacity| unsafe {
            ffi::dl_cutscene_action_link_distances(raw, actor, at, out, capacity)
        }),
        gad_positions: gad_keys(4, |out, capacity| unsafe {
            ffi::dl_cutscene_action_gad_positions(raw, actor, at, out, capacity)
        }),
        gad_orientations: gad_keys(5, |out, capacity| unsafe {
            ffi::dl_cutscene_action_gad_orientations(raw, actor, at, out, capacity)
        }),
        parameters: (0..unsafe { ffi::dl_cutscene_action_parameter_count(raw, actor, at) })
            .filter_map(|p| {
                let (mut value, mut curve, mut vector) = (0.0, -1, -1);
                let name = unsafe {
                    ffi::dl_cutscene_action_parameter(raw, actor, at, p, &mut value, &mut curve, &mut vector)
                };
                (!name.is_null()).then(|| EffectParameter {
                    name: text(name),
                    value,
                    curve: usize::try_from(curve).ok(),
                    vector: usize::try_from(vector).ok(),
                })
            })
            .collect(),
    })
}

/// A talk table (core's TalkTableFile, a .tlk): its strings by reference.
pub struct Talk(*mut ffi::Talk);

// The table is read-only after parsing but for the shim's last-string buffer, used under &mut.
unsafe impl Send for Talk {}
unsafe impl Sync for Talk {}

impl std::fmt::Debug for Talk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Talk")
    }
}

impl Talk {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Talk::parse");
        let raw = unsafe { ffi::dl_talk_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    /// The string of a reference, None where the table has none.
    pub fn string(&mut self, id: u32) -> Option<String> {
        let mut found = 0;
        let s = text(unsafe { ffi::dl_talk_string(self.0, id, &mut found) });
        (found != 0).then_some(s)
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        unsafe { ffi::dl_talk_free(self.0) };
    }
}

/// The talk tables of an install in the order the game searches them (core's `install::Strings`, DAOLib
/// #106): the core's, the add-ins' and offers' and the campaign's, with the female tables ahead for a female hero.
/// Built from an [`Index`], which it does not keep.
pub struct Strings(*mut ffi::Strings);

// Read-only after it is built; the shim's lookups answer through a buffer of the calling thread.
unsafe impl Send for Strings {}
unsafe impl Sync for Strings {}

impl std::fmt::Debug for Strings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Strings")
    }
}

/// Which tables a lookup may answer from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableKind {
    /// The first table that holds the id, as the game answers.
    Any,
    /// The first table that is not a `_f` one.
    Plain,
    /// The first `_f` table.
    Female,
}

impl Strings {
    /// Reads the tables for a hero of this gender (the `_f` tables are searched first for a female hero).
    pub fn build(index: &Index, female: bool) -> Result<Self> {
        let _phase = profile::phase("core Strings::build");
        let raw = unsafe { ffi::dl_strings_build(index.0, i32::from(female)) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    /// The tables read, in the order searched: a name in lower case ("core_en-us.tlk") and whether it is a `_f` one.
    pub fn tables(&self) -> Vec<(String, bool)> {
        let count = unsafe { ffi::dl_strings_table_count(self.0) };
        (0..count)
            .map(|at| {
                let mut female = 0;
                let name = text(unsafe { ffi::dl_strings_table_name(self.0, at, &mut female) });
                (name, female != 0)
            })
            .collect()
    }

    /// An id's text and its table's place in [`Strings::tables`], from the first table of this kind that holds it.
    pub fn lookup_in(&self, id: u32, kind: TableKind) -> Option<(String, usize)> {
        let gender = match kind {
            TableKind::Any => -1,
            TableKind::Plain => 0,
            TableKind::Female => 1,
        };
        let (mut found, mut table) = (0, 0);
        let s = text(unsafe { ffi::dl_strings_lookup(self.0, id, gender, &mut found, &mut table) });
        (found != 0).then_some((s, table))
    }

    /// An id's text from the first table that holds it, as the game shows it.
    pub fn lookup(&self, id: u32) -> Option<String> {
        self.lookup_in(id, TableKind::Any).map(|(s, _)| s)
    }
}

impl Drop for Strings {
    fn drop(&mut self) {
        unsafe { ffi::dl_strings_free(self.0) };
    }
}

/// A module variable's value as a campaign writes it.
#[derive(Clone, Debug, PartialEq)]
pub enum CampaignValue {
    None,
    Int(i32),
    Float(f32),
    Text(String),
}

/// A campaign's info (core's campaign::CampaignOf, a .cif): the module's script, where a new game
/// starts (its area, position and facing direction), and the module's variables (name, the
/// scripts' type: 1 int, 2 float, 3 string, 12 resource; value), and its tree's areas.
#[derive(Clone, Debug)]
pub struct Campaign {
    pub script: String,
    pub entry_area: String,
    pub entry_position: [f32; 3],
    pub entry_orientation: [f32; 3],
    pub variables: Vec<(String, u8, CampaignValue)>,
    /// Each area of the tree: its resref, its tag, and its area list, the tag of the top-level
    /// group it is under (the single player campaign's "pre01al_kings_camp", whose RIM is
    /// al_pre01al_kings_camp).
    pub areas: Vec<CampaignArea>,
    /// The packages its .cif lists (`CampaignCIFPackagesList`, as written): what `IsPackageLoaded` answers from. Most
    /// files list none.
    pub packages: Vec<String>,
}

/// An area of a campaign's tree (`Campaign::areas`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignArea {
    pub resref: String,
    pub tag: String,
    pub list: String,
}

impl Campaign {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Campaign::parse");
        let raw = unsafe { ffi::dl_campaign_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let (mut entry_position, mut entry_orientation) = ([0f32; 3], [0f32; 3]);
        unsafe { ffi::dl_campaign_entry(raw, entry_position.as_mut_ptr(), entry_orientation.as_mut_ptr()) };
        let variables = (0..unsafe { ffi::dl_campaign_variable_count(raw) })
            .map(|i| {
                let (mut kind, mut held, mut integer, mut real) = (0u8, 0u8, 0i32, 0f32);
                let mut t: *const c_char = std::ptr::null();
                let name = text(unsafe {
                    ffi::dl_campaign_variable(raw, i, &mut kind, &mut held, &mut integer, &mut real, &mut t)
                });
                let value = match held {
                    1 => CampaignValue::Int(integer),
                    2 => CampaignValue::Float(real),
                    3 => CampaignValue::Text(text(t)),
                    _ => CampaignValue::None,
                };
                (name, kind, value)
            })
            .collect();
        let areas = (0..unsafe { ffi::dl_campaign_area_count(raw) })
            .map(|i| {
                let (mut tag, mut list): (*const c_char, *const c_char) = (std::ptr::null(), std::ptr::null());
                let resref = text(unsafe { ffi::dl_campaign_area(raw, i, &mut tag, &mut list) });
                CampaignArea {
                    resref,
                    tag: text(tag),
                    list: text(list),
                }
            })
            .collect();
        let out = Self {
            script: text(unsafe { ffi::dl_campaign_script(raw) }),
            entry_area: text(unsafe { ffi::dl_campaign_entry_area(raw) }),
            entry_position,
            entry_orientation,
            variables,
            areas,
            packages: (0..unsafe { ffi::dl_campaign_package_count(raw) })
                .map(|i| text(unsafe { ffi::dl_campaign_package(raw, i) }))
                .collect(),
        };
        unsafe { ffi::dl_campaign_free(raw) };
        Ok(out)
    }
}

/// A compiled script's instruction (core's ncs::Instruction), as decoded: its offset in the
/// file (the code starts at 13), opcode, type byte, length, and operands (all others 0), with
/// CONST's string or resource.
#[derive(Clone, Debug, Default)]
pub struct NcsInstruction {
    pub offset: u32,
    pub opcode: u8,
    pub kind: u8,
    pub length: u32,
    pub value: i32,
    pub second: i32,
    pub third: i32,
    pub real: f32,
    pub text: String,
}

/// A compiled script (core's ncs::ScriptOf): its instructions, whether every byte decoded (else
/// where it stopped), and its disassembly.
#[derive(Clone, Debug)]
pub struct Ncs {
    pub code: Vec<NcsInstruction>,
    pub whole: bool,
    pub stopped: u32,
    pub disassembly: String,
}

impl Ncs {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Ncs::parse");
        let raw = unsafe { ffi::dl_ncs_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let code = (0..unsafe { ffi::dl_ncs_count(raw) })
            .map(|i| {
                let mut out = ffi::NcsInstruction::default();
                unsafe { ffi::dl_ncs_instruction_at(raw, i, &mut out) };
                NcsInstruction {
                    offset: out.offset,
                    opcode: out.opcode,
                    kind: out.kind,
                    length: out.length,
                    value: out.value,
                    second: out.second,
                    third: out.third,
                    real: out.real,
                    text: text(unsafe { ffi::dl_ncs_text(raw, i) }),
                }
            })
            .collect();
        let mut stopped = 0;
        let whole = unsafe { ffi::dl_ncs_whole(raw, &mut stopped) } != 0;
        let disassembly = text(unsafe { ffi::dl_ncs_disassemble(raw) });
        unsafe { ffi::dl_ncs_free(raw) };
        Ok(Self {
            code,
            whole,
            stopped,
            disassembly,
        })
    }
}

/// One engine function as script.ldf declares it (core's ldf::Function): its command number,
/// name, return type, and parameters as written ("int nType = 0").
#[derive(Clone, Debug, Default)]
pub struct LdfFunction {
    pub number: i32,
    pub name: String,
    pub returns: String,
    pub parameters: Vec<String>,
}

/// script.ldf's declarations (core's ldf::LdfOf): the engine functions, in the file's order.
pub fn ldf_functions(source: &[u8]) -> Result<Vec<LdfFunction>> {
    let raw = unsafe { ffi::dl_ldf_parse(source.as_ptr().cast(), source.len()) };
    if raw.is_null() {
        return Err(last_error());
    }
    let functions = (0..unsafe { ffi::dl_ldf_count(raw) })
        .map(|at| {
            let mut count = 0;
            let number = unsafe { ffi::dl_ldf_number(raw, at, &mut count) };
            LdfFunction {
                number,
                name: text(unsafe { ffi::dl_ldf_name(raw, at) }),
                returns: text(unsafe { ffi::dl_ldf_returns(raw, at) }),
                parameters: (0..count)
                    .map(|p| text(unsafe { ffi::dl_ldf_parameter(raw, at, p) }))
                    .collect(),
            }
        })
        .collect();
    unsafe { ffi::dl_ldf_free(raw) };
    Ok(functions)
}

/// A plot's flag (core's plot::Flag): numbered 0 to 127 for one the plot stores, 256 and up for
/// one its script computes (a defined flag).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlotFlag {
    pub id: i32,
    /// The scripts' constant, "AOA_DARKSPAWN_GENS_STARTED".
    pub name: String,
    pub reward: i32,
    /// Its journal entry's string reference (u32::MAX for none).
    pub journal: u32,
    pub ends_plot: bool,
    pub multi_reward: bool,
    pub area_location_tag: String,
    pub offer_id: String,
    /// Its PlotAssistList (13019): the tags of the objects the map points to, each with whether reaching it advances
    /// the plot (the engine removes such a destination as the flag is set, adds the others).
    pub assists: Vec<(String, bool)>,
}

impl PlotFlag {
    /// Whether the plot's script computes the flag rather than the plot storing it (core's
    /// plot::kFirstDefined, 128).
    pub fn defined(&self) -> bool {
        self.id >= 128
    }
}

/// A plot (core's plot::PlotOf, a .plo, plt_<resref>.plo): its GUID, as a conversation's plot
/// check names it, its script, its stored state and its flags. A flag's assists are not read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plot {
    /// "aoa100pt_darkspawn_gens".
    pub resref: String,
    /// 32 hex digits.
    pub guid: String,
    /// Its name's string reference (u32::MAX for none).
    pub name: u32,
    /// "plot_core", or the plot's own.
    pub script: String,
    pub priority: i32,
    /// PlotFlags1 to 4: flags 0 to 127 as the file sets them.
    pub stored: [u32; 4],
    /// The parent plot's resref and GUID; empty for none.
    pub parent: String,
    pub parent_guid: String,
    pub entry_type: i32,
    pub journal_image: String,
    pub allow_pausing: bool,
    pub flags: Vec<PlotFlag>,
}

impl Plot {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Plot::parse");
        let raw = unsafe { ffi::dl_plot_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let mut stored = [0u32; 4];
        unsafe { ffi::dl_plot_stored(raw, stored.as_mut_ptr()) };
        let flags = (0..unsafe { ffi::dl_plot_flag_count(raw) })
            .map(|at| {
                let (mut name, mut tag, mut offer): (*const c_char, *const c_char, *const c_char) =
                    (std::ptr::null(), std::ptr::null(), std::ptr::null());
                let (mut reward, mut journal, mut ends, mut multi) = (0i32, u32::MAX, 0u8, 0u8);
                let id = unsafe {
                    ffi::dl_plot_flag(
                        raw,
                        at,
                        &mut name,
                        &mut reward,
                        &mut journal,
                        &mut ends,
                        &mut multi,
                        &mut tag,
                        &mut offer,
                    )
                };
                PlotFlag {
                    id,
                    name: text(name),
                    reward,
                    journal,
                    ends_plot: ends != 0,
                    multi_reward: multi != 0,
                    area_location_tag: text(tag),
                    offer_id: text(offer),
                    assists: (0..unsafe { ffi::dl_plot_flag_assist_count(raw, at) })
                        .filter_map(|i| {
                            let (mut tag, mut advances): (*const c_char, u8) = (std::ptr::null(), 0);
                            (unsafe { ffi::dl_plot_flag_assist(raw, at, i, &mut tag, &mut advances) } != 0)
                                .then(|| (text(tag), advances != 0))
                        })
                        .collect(),
                }
            })
            .collect();
        let plot = unsafe {
            Self {
                resref: text(ffi::dl_plot_resref(raw)),
                guid: text(ffi::dl_plot_guid(raw)),
                name: ffi::dl_plot_name(raw),
                script: text(ffi::dl_plot_script(raw)),
                priority: ffi::dl_plot_priority(raw),
                stored,
                parent: text(ffi::dl_plot_parent(raw)),
                parent_guid: text(ffi::dl_plot_parent_guid(raw)),
                entry_type: ffi::dl_plot_entry_type(raw),
                journal_image: text(ffi::dl_plot_journal_image(raw)),
                allow_pausing: ffi::dl_plot_allow_pausing(raw) != 0,
                flags,
            }
        };
        unsafe { ffi::dl_plot_free(raw) };
        Ok(plot)
    }

    /// Whether a stored flag (0 to 127) is set in the file's state: flag n is bit n % 32 of word
    /// n / 32, as core's Plot::Stored reads it; false for a defined flag or one out of range.
    pub fn stored(&self, flag: i32) -> bool {
        if !(0..128).contains(&flag) {
            return false;
        }
        (self.stored[(flag / 32) as usize] >> (flag % 32)) & 1 != 0
    }

    /// The flag of a number; None for none.
    pub fn flag(&self, id: i32) -> Option<&PlotFlag> {
        self.flags.iter().find(|f| f.id == id)
    }
}

/// A cube map (core's dds::DecodeCube): its largest picture's side, and each face's pictures (red,
/// green, blue, alpha), largest first, in Direct3D's order: +X, -X, +Y, -Y, +Z, -Z.
#[derive(Clone, Debug)]
pub struct Cube {
    pub side: u32,
    pub faces: [Vec<Vec<u8>>; 6],
}

impl Cube {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Cube::decode");
        let raw = unsafe { ffi::dl_cube_decode(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let pictures = unsafe { ffi::dl_cube_pictures(raw) };
        let mut side = 0;
        let faces = std::array::from_fn(|face| {
            (0..pictures)
                .map(|picture| {
                    let mut p: *const u8 = std::ptr::null();
                    let s = unsafe { ffi::dl_cube_picture(raw, face as u32, picture, &mut p) };
                    if picture == 0 && face == 0 {
                        side = s;
                    }
                    if p.is_null() {
                        Vec::new()
                    } else {
                        unsafe { std::slice::from_raw_parts(p, (s * s * 4) as usize) }.to_vec()
                    }
                })
                .collect()
        });
        unsafe { ffi::dl_cube_free(raw) };
        Ok(Self { side, faces })
    }
}

/// A weapon or shield as core's resolver hangs it: its model, its nodes sheathed and drawn, and its
/// push off the body along the creature's +y where its node asks for one.
#[derive(Clone, Debug)]
pub struct ResolvedWeapon {
    pub model: String,
    pub sheathed: String,
    pub drawn: String,
    /// The push sheathed (0 where the sheathed node asks for none).
    pub sheathed_offset: f32,
    pub drawn_offset: f32,
    /// Its item's material (a row of materialtypes.gda) and tint override (tint_override.gda).
    pub material: i32,
    pub tint_override: i32,
    /// The appearance slot: 3 the main hand, 4 the off hand.
    pub slot: i32,
    /// Its item's heraldry, a row of the heraldry table; 0 for none.
    pub heraldry: i32,
}

/// An item a creature wears as its looks take it: its inventory slot (INVENTORY_SLOT_*), its .uti name without its
/// extension (empty for ammunition the engine made, which has none), and what the item object holds over the template.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LookItem {
    pub slot: i32,
    pub template: String,
    /// Above 0: in place of the template's.
    pub base_item: i32,
    /// From 0: in place of the template's.
    pub variation: i32,
    /// Above 0: in place of the template's.
    pub material: i32,
    /// From 0: in place of the template's.
    pub heraldry: i32,
}

impl LookItem {
    /// An item as its template has it.
    pub fn of_template(slot: i32, template: impl Into<String>) -> Self {
        Self {
            slot,
            template: template.into(),
            base_item: 0,
            variation: -1,
            material: 0,
            heraldry: -1,
        }
    }
}

/// What a creature template says of how the creature looks (core's character::Template), for
/// resolving one the scripts have changed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    pub appearance: i32,
    pub gender: i32,
    /// A .mor with its extension, or empty.
    pub head_morph: String,
    pub hair_color: i32,
    pub skin_tint: i32,
    pub eyes_color: i32,
    pub body_tint: i32,
    pub body_tint_mask: i32,
    pub tattoo_tint: i32,
    pub tattoo: i32,
    /// Face, eyes, hair, beard, neck and lashes' rows of their worksheets; 0xFF for none.
    pub head_rows: [u8; 6],
    pub equipment: Vec<LookItem>,
}

/// A creature's models as the engine assembles them (core's character::Resolve, DAOLib #161):
/// names lower case, without the level of detail's "_0".
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    /// A humanoid built from parts; else `model` is the creature's one model.
    pub parts: bool,
    pub appearance: i32,
    /// 1 male, 2 female, 3 other.
    pub gender: i32,
    pub model: String,
    pub prefix: String,
    pub head_morph: String,
    /// Chest, gloves and boots, as many as are drawn (the chest first).
    pub body: Vec<String>,
    /// Each body part's item's material and tint override; None for a bare part.
    pub body_items: Vec<Option<(i32, i32)>>,
    pub neck: String,
    /// A creature without a head morph: its face, eyes, hair and beard models ("" for none).
    pub head_models: [String; 4],
    pub helmet: String,
    /// The helmet's item's material and tint override, as a body part's; None with no helmet.
    pub helmet_item: Option<(i32, i32)>,
    pub full_face: bool,
    pub face: bool,
    pub hair: bool,
    pub beard: bool,
    pub lashes: bool,
    pub weapons: Vec<ResolvedWeapon>,
    /// The tint files a morph-less head and body are drawn with (core's Character::tints): skin,
    /// hair, eyes, tattoo, tattoo mask, body, body mask; empty for none.
    pub tints: [String; 7],
}

impl Resolved {
    /// The creature a template's bytes (.utc) describe, its items and tables read from `index`.
    pub fn resolve(index: &Index, utc: &[u8]) -> Result<Self> {
        Self::of(unsafe { ffi::dl_character_resolve(index.0, utc.as_ptr(), utc.len()) })
    }

    /// The same from a template's fields, for a creature the scripts have changed (the hero after
    /// character creation).
    pub fn resolve_look(index: &Index, look: &Look) -> Result<Self> {
        let morph = c_text(&look.head_morph)?;
        let names = look
            .equipment
            .iter()
            .map(|item| c_text(&item.template))
            .collect::<Result<Vec<_>>>()?;
        let pointers: Vec<*const c_char> = names.iter().map(|n| n.as_ptr()).collect();
        let slots: Vec<i32> = look.equipment.iter().map(|item| item.slot).collect();
        let looks: Vec<ffi::ItemLook> = look
            .equipment
            .iter()
            .map(|item| ffi::ItemLook {
                base_item: item.base_item,
                variation: item.variation,
                material: item.material,
                heraldry: item.heraldry,
            })
            .collect();
        let fields = ffi::CharacterFields {
            appearance: look.appearance,
            gender: look.gender,
            head_morph: morph.as_ptr(),
            hair_color: look.hair_color,
            skin_tint: look.skin_tint,
            eyes_color: look.eyes_color,
            body_tint: look.body_tint,
            body_tint_mask: look.body_tint_mask,
            tattoo_tint: look.tattoo_tint,
            tattoo: look.tattoo,
            head_rows: look.head_rows,
            equipment_count: slots.len() as u32,
            slots: slots.as_ptr(),
            items: pointers.as_ptr(),
            looks: looks.as_ptr(),
        };
        Self::of(unsafe { ffi::dl_character_resolve_fields(index.0, &fields) })
    }

    fn of(raw: *mut ffi::Character) -> Result<Self> {
        if raw.is_null() {
            return Err(last_error());
        }
        let flags = unsafe { ffi::dl_character_head_flags(raw) };
        let out = Self {
            parts: unsafe { ffi::dl_character_is_parts(raw) } != 0,
            appearance: unsafe { ffi::dl_character_appearance(raw) },
            gender: unsafe { ffi::dl_character_gender(raw) },
            model: text(unsafe { ffi::dl_character_model(raw) }),
            prefix: text(unsafe { ffi::dl_character_prefix(raw) }),
            head_morph: text(unsafe { ffi::dl_character_head_morph(raw) }),
            body: (0..unsafe { ffi::dl_character_body_count(raw) })
                .map(|i| text(unsafe { ffi::dl_character_body_model(raw, i) }))
                .collect(),
            body_items: (0..unsafe { ffi::dl_character_body_count(raw) })
                .map(|i| {
                    let (mut material, mut tint_override) = (0i32, 0i32);
                    (unsafe { ffi::dl_character_body_item(raw, i, &mut material, &mut tint_override) } != 0)
                        .then_some((material, tint_override))
                })
                .collect(),
            neck: text(unsafe { ffi::dl_character_neck(raw) }),
            head_models: std::array::from_fn(|i| text(unsafe { ffi::dl_character_head_model(raw, i as u32) })),
            helmet: text(unsafe { ffi::dl_character_helmet(raw) }),
            helmet_item: {
                let (mut material, mut tint_override) = (0i32, 0i32);
                (unsafe { ffi::dl_character_helmet_item(raw, &mut material, &mut tint_override) } != 0)
                    .then_some((material, tint_override))
            },
            full_face: flags & 1 != 0,
            face: flags & 2 != 0,
            hair: flags & 4 != 0,
            beard: flags & 8 != 0,
            lashes: flags & 16 != 0,
            tints: std::array::from_fn(|i| text(unsafe { ffi::dl_character_tint(raw, i as u32) })),
            weapons: (0..unsafe { ffi::dl_character_weapon_count(raw) })
                .map(|i| {
                    let mut place = 0u32;
                    let offset = unsafe { ffi::dl_character_weapon_offset(raw, i, &mut place) };
                    let (mut material, mut tint_override) = (0i32, 0i32);
                    unsafe { ffi::dl_character_weapon_item(raw, i, &mut material, &mut tint_override) };
                    ResolvedWeapon {
                        model: text(unsafe { ffi::dl_character_weapon_model(raw, i) }),
                        sheathed: text(unsafe { ffi::dl_character_weapon_sheathed(raw, i) }),
                        drawn: text(unsafe { ffi::dl_character_weapon_drawn(raw, i) }),
                        sheathed_offset: if place & 1 != 0 { offset } else { 0.0 },
                        drawn_offset: if place & 2 != 0 { offset } else { 0.0 },
                        material,
                        tint_override,
                        slot: unsafe { ffi::dl_character_weapon_slot(raw, i) },
                        heraldry: unsafe { ffi::dl_character_weapon_heraldry(raw, i) },
                    }
                })
                .collect(),
        };
        unsafe { ffi::dl_character_free(raw) };
        Ok(out)
    }

    /// The eyes a full-face helmet swaps in for an eyes model (core's FullFaceEyes).
    pub fn full_face_eyes(eyes: &str) -> Option<String> {
        let c = c_text(eyes).ok()?;
        let mut out = vec![0u8; eyes.len() + 8];
        (unsafe { ffi::dl_full_face_eyes(c.as_ptr(), out.as_mut_ptr().cast(), out.len()) } != 0)
            .then(|| text(out.as_ptr().cast()))
    }
}

/// Something an area places (core's area::Placed): its template (empty for a waypoint), tag,
/// place and turn (x, y, z, w) in the level, whether it is active, and the ints of its own
/// VarTable, which the area sets over its template's.
#[derive(Clone, Debug)]
pub struct AreaObject {
    pub template: String,
    pub tag: String,
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub active: bool,
    /// Its Importance (0, or 1 for a creature only the harder difficulties add: CCArea::ReadCreatureList 0x00683820); 0 where
    /// the instance has none.
    pub importance: i32,
    pub vars: Vec<(String, i64)>,
    /// The floats of its own VarTable (type 2).
    pub floats: Vec<(String, f32)>,
    /// The texts of its own VarTable: (name, type, text), type 3 a string and 12 a resource (a talk
    /// trigger's TRIG_TALK_SPEAKER, an ambient trigger's AMBIENT_TARGET_FILTER).
    pub texts: Vec<(String, u8, String)>,
    /// A placeable's InitialState; 0 for the other kinds and for an instance without the field (no .utp has one, DAOLib
    /// dev/PLACEABLES.md; inferred: the constructor's value of +0x658 is unread, taken as 0).
    pub state: i32,
    /// A placeable's RoomIDs (the rooms it stands between), -1 for none; (-1, -1) for the other kinds.
    pub rooms: (i32, i32),
    /// A creature's WeaponsDrawn as the area places it (core's area::Creature::weaponsDrawn); false for the other kinds
    /// and for an instance without the field (no template has it).
    pub weapons_drawn: bool,
    /// A waypoint's map note (HasMapNote, MapNoteEnabled, MapNoteType, the note's string reference); none for the other
    /// kinds and for a waypoint with no note.
    pub map_note: Option<MapNote>,
    /// A creature's or placeable's own fields which the engine takes over its template's (#275); all none for the other
    /// kinds.
    pub fields: InstanceFields,
    /// What `CCObject::ReadFields` (0x0069AAD0) reads of the instance besides: its reaction override, last hostile actor and
    /// event listeners.
    pub reactions: ObjectReactions,
}

/// A creature's or placeable's own fields as the area places it, each of which the engine's field reader takes over the
/// template's where the instance has it (CCPlaceable::ReadFields 0x00750370 and CCCreature::ReadFields 0x006C06F0 over
/// the .are instance after the template's load, every field read with the current value as its default, 0x00A37050 and
/// 0x00A370C0); none where it has none (core's area::Creature and area::Placeable, DAOLib cc9b742).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InstanceFields {
    /// TreasureCategory (a placeable's +0x6C0, a creature's +0xBD0).
    pub treasure_category: Option<i32>,
    /// InteractRadius (CCObject::ReadFields 0x0069AAD0, +0x3CC).
    pub interact_radius: Option<f32>,
    /// A placeable's PickLock (+0x5E0), its lock's difficulty.
    pub pick_lock: Option<i32>,
    /// A placeable's TrapDetection (+0x644) and TrapDisarm (+0x648), its trap's difficulties.
    pub trap_detection: Option<i32>,
    pub trap_disarm: Option<i32>,
    /// A creature's IsSelectable: its interactive flag (SetObjectInteractive, +0x42C).
    pub is_selectable: Option<bool>,
    /// A creature's Trackable (+0xB94).
    pub trackable: Option<i32>,
    /// TeamId (CCObject::ReadFields 0x0069AAD0, +0x3C0/+0x3C4) and Rank (a placeable's +0x6BC): the plots find a team by
    /// GetTeam (the Fade's spirit wolves are team 4 in the .are, -1 in their template).
    pub team: Option<i32>,
    pub rank: Option<i32>,
    /// A placeable's Useable: its interactive flag (SetObjectInteractive, +0x42C; the Fade's weapon racks, fire and
    /// portal are 0 in the .are).
    pub useable: Option<bool>,
}

/// The fields `CCObject::ReadFields` (0x0069AAD0) reads of an instance with the object's own value as the default, none
/// where the instance lacks one (core's area::Placed, DAOLib 2e5037f).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectReactions {
    /// LastHostileActor (+0x3B4).
    pub last_hostile_actor: Option<u32>,
    /// GroupOverridden (+0x3B8).
    pub group_overridden: Option<i32>,
    /// GroupForceHsti (+0x3BC).
    pub group_force_hostile: Option<i32>,
    /// EventListeners (+0x298): each record's event type and the ids listening to it, in the file's order.
    pub listeners: Vec<(i32, Vec<u32>)>,
    /// EventScript, where written and not empty (DAOLib 2b52bba).
    pub event_script: Option<String>,
    /// IsDestroyable (+0x2BC).
    pub is_destroyable: Option<bool>,
    /// Plot.
    pub plot: Option<bool>,
    /// Immortal.
    pub immortal: Option<u8>,
    /// The EventScripts' EnabledEvents' EventIds, in the file's order: added to the object's set (+0x28C).
    pub enabled_events: Vec<i32>,
    /// GroupId.
    pub group_id: Option<u32>,
    /// AILevel: one written is also locked against later changes.
    pub ai_level: Option<i32>,
    /// Conversation.
    pub conversation: Option<String>,
}

impl ObjectReactions {
    fn of(raw: *const ffi::Area, kind: u32, at: u32) -> Self {
        let mut r = ffi::dl_area_object_reactions::default();
        if unsafe { ffi::dl_area_object_reactions_at(raw, kind, at, &mut r) } == 0 {
            return Self::default();
        }
        const LAST_HOSTILE_ACTOR: u32 = 1;
        const GROUP_OVERRIDDEN: u32 = LAST_HOSTILE_ACTOR << 1;
        const GROUP_FORCE_HOSTILE: u32 = GROUP_OVERRIDDEN << 1;
        const IS_DESTROYABLE: u32 = GROUP_FORCE_HOSTILE << 1;
        const PLOT: u32 = IS_DESTROYABLE << 1;
        const IMMORTAL: u32 = PLOT << 1;
        const GROUP_ID: u32 = IMMORTAL << 1;
        const AI_LEVEL: u32 = GROUP_ID << 1;
        let text = |p: *const c_char| {
            (!p.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned())
        };
        let enabled_events = {
            let mut count = 0u32;
            let ids = unsafe { ffi::dl_area_object_enabled_events(raw, kind, at, &mut count) };
            if ids.is_null() || count == 0 {
                Vec::new()
            } else {
                unsafe { std::slice::from_raw_parts(ids, count as usize) }.to_vec()
            }
        };
        // Each index is below the count, so the call answers; an empty record's data pointer may be null.
        let listeners = (0..r.listener_count)
            .map(|index| {
                let (mut event_type, mut count) = (0i32, 0u32);
                let ids = unsafe { ffi::dl_area_object_listener(raw, kind, at, index, &mut event_type, &mut count) };
                let ids = if ids.is_null() || count == 0 {
                    Vec::new()
                } else {
                    unsafe { std::slice::from_raw_parts(ids, count as usize) }
                        .iter()
                        .map(|&id| id as u32)
                        .collect()
                };
                (event_type, ids)
            })
            .collect();
        Self {
            last_hostile_actor: (r.present & LAST_HOSTILE_ACTOR != 0).then_some(r.last_hostile_actor),
            group_overridden: (r.present & GROUP_OVERRIDDEN != 0).then_some(r.group_overridden),
            group_force_hostile: (r.present & GROUP_FORCE_HOSTILE != 0).then_some(r.group_force_hostile),
            listeners,
            event_script: text(r.event_script),
            is_destroyable: (r.present & IS_DESTROYABLE != 0).then_some(r.is_destroyable != 0),
            plot: (r.present & PLOT != 0).then_some(r.plot != 0),
            immortal: (r.present & IMMORTAL != 0).then_some(r.immortal as u8),
            enabled_events,
            group_id: (r.present & GROUP_ID != 0).then_some(r.group_id),
            ai_level: (r.present & AI_LEVEL != 0).then_some(r.ai_level),
            conversation: text(r.conversation),
        }
    }
}

impl InstanceFields {
    fn of(raw: *const ffi::Area, kind: u32, at: u32) -> Self {
        let mut f = ffi::dl_area_instance_fields::default();
        if unsafe { ffi::dl_area_object_fields(raw, kind, at, &mut f) } == 0 {
            return Self::default();
        }
        let has = |bit: u32| f.present & bit != 0;
        Self {
            treasure_category: has(1).then_some(f.treasure_category),
            interact_radius: has(1 << 1).then_some(f.interact_radius),
            pick_lock: has(1 << 2).then_some(f.pick_lock),
            trap_detection: has(1 << 3).then_some(f.trap_detection),
            trap_disarm: has(1 << 4).then_some(f.trap_disarm),
            is_selectable: has(1 << 5).then_some(f.is_selectable != 0),
            trackable: has(1 << 6).then_some(f.trackable),
            team: has(1 << 7).then_some(f.team),
            rank: has(1 << 8).then_some(f.rank),
            useable: has(1 << 9).then_some(f.useable != 0),
        }
    }
}

/// A waypoint's map note, as its area places it (core's area::Waypoint).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MapNote {
    pub enabled: bool,
    /// A row of waypointtypes (table 106): its Icon is the pin's picture.
    pub kind: i32,
    /// The note's text, a string reference (u32::MAX for none).
    pub text: u32,
}

/// An area (`.are`), as core's area::AreaOf reads it: its level's layout, its row of
/// areadata.gda (AREA_ID), and what it places.
#[derive(Clone, Debug, Default)]
pub struct Area {
    pub tag: String,
    pub layout: String,
    /// The script its events go to (ScriptResRefID).
    pub script: String,
    pub area_id: Option<i32>,
    /// Its own VarTable (AREA_PARTY_CAMP, PARTY_PICKER_ENABLED, AREA_ID and the rest): the variables the engine puts on the area
    /// object when it is first made.
    pub variables: AreaVars,
    /// Its display name's string reference (the Name field; none where it has none).
    pub name: Option<u32>,
    /// Its `North` (0 to 3): the quarter turns its map is laid at (`CCArea::ReadAreaFields` 0x00682A70, `Area.North`).
    pub north: i32,
    pub creatures: Vec<AreaObject>,
    pub placeables: Vec<AreaObject>,
    pub waypoints: Vec<AreaObject>,
    pub stores: Vec<AreaObject>,
    pub stages: Vec<AreaObject>,
    pub triggers: Vec<AreaTrigger>,
    /// Its MusicPreset (`music\Mage Origin`) and ReverbPreset, and its sound objects (SoundList).
    pub music_preset: String,
    pub reverb_preset: String,
    pub sounds: Vec<AreaSound>,
}

/// An area's own VarTable by type.
#[derive(Clone, Debug, Default)]
pub struct AreaVars {
    pub ints: Vec<(String, i64)>,
    pub floats: Vec<(String, f32)>,
    /// (name, type, text): type 3 a string, 12 a resource.
    pub texts: Vec<(String, u8, String)>,
}

/// A trigger an area places: the object, its kind (3 reverb, 4 sounds, 5 music; -1 for one placed
/// from a template, whose .utt gives its script), its region's script, and its outline's corners
/// from its place (not turned).
#[derive(Clone, Debug)]
pub struct AreaTrigger {
    pub object: AreaObject,
    pub kind: i32,
    pub script: String,
    pub outline: Vec<[f32; 3]>,
    /// A reverb or sounds region's preset, a sounds region's sounds, a music region's states.
    pub reverb: String,
    pub sounds: Vec<AreaSound>,
    pub music: MusicRegion,
}

impl Area {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Area::parse");
        let raw = unsafe { ffi::dl_area_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let objects = |kind: u32| -> Vec<AreaObject> {
            (0..unsafe { ffi::dl_area_count(raw, kind) })
                .filter_map(|i| {
                    let mut o = ffi::dl_area_object::default();
                    (unsafe { ffi::dl_area_object_at(raw, kind, i, &mut o) } != 0).then(|| {
                        let vars = (0..unsafe { ffi::dl_area_object_var_count(raw, kind, i) })
                            .filter_map(|v| {
                                let mut value = 0i64;
                                (unsafe { ffi::dl_area_object_var_int(raw, kind, i, v, &mut value) } != 0)
                                    .then(|| (text(unsafe { ffi::dl_area_object_var_name(raw, kind, i, v) }), value))
                            })
                            .collect();
                        let count = unsafe { ffi::dl_area_object_var_count(raw, kind, i) };
                        let name = |v: u32| text(unsafe { ffi::dl_area_object_var_name(raw, kind, i, v) });
                        let floats = (0..count)
                            .filter_map(|v| {
                                let mut value = 0f32;
                                (unsafe { ffi::dl_area_object_var_float(raw, kind, i, v, &mut value) } != 0)
                                    .then(|| (name(v), value))
                            })
                            .collect();
                        let texts = (0..count)
                            .filter_map(|v| {
                                let p = unsafe { ffi::dl_area_object_var_text(raw, kind, i, v) };
                                (!p.is_null()).then(|| {
                                    (
                                        name(v),
                                        unsafe { ffi::dl_area_object_var_type(raw, kind, i, v) },
                                        text(p),
                                    )
                                })
                            })
                            .collect();
                        let mut state = 0i32;
                        if kind == 1 {
                            unsafe { ffi::dl_area_placeable_state(raw, i, &mut state) };
                        }
                        let mut rooms = [-1i32; 2];
                        if kind == 1 {
                            unsafe { ffi::dl_area_placeable_rooms(raw, i, rooms.as_mut_ptr()) };
                        }
                        AreaObject {
                            template: text(unsafe { ffi::dl_area_object_template(raw, kind, i) }),
                            tag: text(unsafe { ffi::dl_area_object_tag(raw, kind, i) }),
                            at: o.at,
                            turn: o.turn,
                            active: o.active != 0,
                            importance: o.importance,
                            vars,
                            floats,
                            texts,
                            state,
                            rooms: (rooms[0], rooms[1]),
                            weapons_drawn: kind == 0 && unsafe { ffi::dl_area_creature_weapons_drawn(raw, i) } == 1,
                            fields: InstanceFields::of(raw, kind, i),
                            reactions: ObjectReactions::of(raw, kind, i),
                            map_note: (kind == 2)
                                .then(|| {
                                    let (mut has, mut text, mut note, mut enabled) = (0i32, u32::MAX, 0i32, 0i32);
                                    unsafe {
                                        ffi::dl_area_waypoint_note(raw, i, &mut has, &mut text, &mut note, &mut enabled)
                                    };
                                    (has != 0).then_some(MapNote {
                                        enabled: enabled != 0,
                                        kind: note,
                                        text,
                                    })
                                })
                                .flatten(),
                        }
                    })
                })
                .collect()
        };
        let mut id = 0i32;
        // Kind 6 of the variable accessors is the area's own VarTable.
        let variables = {
            let count = unsafe { ffi::dl_area_object_var_count(raw, 6, 0) };
            let name = |v: u32| text(unsafe { ffi::dl_area_object_var_name(raw, 6, 0, v) });
            let mut vars = AreaVars::default();
            for v in 0..count {
                let (mut int, mut float) = (0i64, 0f32);
                if unsafe { ffi::dl_area_object_var_int(raw, 6, 0, v, &mut int) } != 0 {
                    vars.ints.push((name(v), int));
                } else if unsafe { ffi::dl_area_object_var_float(raw, 6, 0, v, &mut float) } != 0 {
                    vars.floats.push((name(v), float));
                } else {
                    let p = unsafe { ffi::dl_area_object_var_text(raw, 6, 0, v) };
                    if !p.is_null() {
                        vars.texts
                            .push((name(v), unsafe { ffi::dl_area_object_var_type(raw, 6, 0, v) }, text(p)));
                    }
                }
            }
            vars
        };
        let audio = sound::area_audio(raw);
        let area = Self {
            tag: text(unsafe { ffi::dl_area_tag(raw) }),
            layout: text(unsafe { ffi::dl_area_layout(raw) }),
            script: text(unsafe { ffi::dl_area_script(raw) }),
            area_id: (unsafe { ffi::dl_area_id(raw, &mut id) } != 0).then_some(id),
            variables,
            name: Some(unsafe { ffi::dl_area_name(raw) }).filter(|n| *n != u32::MAX),
            north: unsafe { ffi::dl_area_north(raw) },
            creatures: objects(0),
            placeables: objects(1),
            waypoints: objects(2),
            stores: objects(3),
            stages: objects(4),
            triggers: objects(5)
                .into_iter()
                .enumerate()
                .map(|(i, object)| {
                    let i = i as u32;
                    let (mut kind, mut script): (i32, *const c_char) = (-1, std::ptr::null());
                    unsafe { ffi::dl_area_trigger(raw, i, &mut kind, &mut script) };
                    let outline = (0..unsafe { ffi::dl_area_trigger_point_count(raw, i) })
                        .map(|p| {
                            let mut out = [0f32; 3];
                            unsafe { ffi::dl_area_trigger_point(raw, i, p, out.as_mut_ptr()) };
                            out
                        })
                        .collect();
                    let (reverb, sounds, music) = sound::trigger_audio(raw, i);
                    AreaTrigger {
                        object,
                        kind,
                        script: text(script),
                        outline,
                        reverb,
                        sounds,
                        music,
                    }
                })
                .collect(),
            music_preset: audio.music_preset,
            reverb_preset: audio.reverb_preset,
            sounds: audio.sounds,
        };
        unsafe { ffi::dl_area_free(raw) };
        Ok(area)
    }
}

/// A GFF3 file, its fields by a path of labels ("Appearance Data/HeadMorph", "Equip_ItemList[1]/TemplateResRef"). The
/// templates with a typed view in core (`Creature`, `Item`, `Placeable`, `Store`, `Trigger`) are read through them;
/// this is the comparison tests' generic reading, and the worn items' body tints (creature/character.rs) and a creature
/// template's NoPermDeath and IsSelectable (paragon-data's `template_script`), which no typed view carries, are read through it.
impl Gff3 {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Gff3::parse");
        let raw = unsafe { ffi::dl_gff3_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    pub fn text(&self, path: &str) -> Option<String> {
        let p = c_text(path).ok()?;
        let mut buffer = [0 as c_char; 256];
        let ok = unsafe { ffi::dl_gff3_text(self.0, p.as_ptr(), buffer.as_mut_ptr(), buffer.len()) };
        (ok != 0).then(|| text(buffer.as_ptr()))
    }

    /// A localised string field's string reference (none where it has none: 0xFFFFFFFF).
    pub fn strref(&self, path: &str) -> Option<u32> {
        let p = c_text(path).ok()?;
        let mut out = 0u32;
        (unsafe { ffi::dl_gff3_strref(self.0, p.as_ptr(), &mut out) } != 0 && out != u32::MAX).then_some(out)
    }

    pub fn int(&self, path: &str) -> Option<i64> {
        let p = c_text(path).ok()?;
        let mut out = 0i64;
        (unsafe { ffi::dl_gff3_int(self.0, p.as_ptr(), &mut out) } != 0).then_some(out)
    }

    pub fn count(&self, path: &str) -> u32 {
        c_text(path).map_or(0, |p| unsafe { ffi::dl_gff3_count(self.0, p.as_ptr()) })
    }

    pub fn float(&self, path: &str) -> Option<f64> {
        let p = c_text(path).ok()?;
        let mut out = 0f64;
        (unsafe { ffi::dl_gff3_float(self.0, p.as_ptr(), &mut out) } != 0).then_some(out)
    }

    /// The struct ID of the struct a path names ("Equip_ItemList[1]": an equipped item's
    /// INVENTORY_SLOT_*).
    pub fn struct_id(&self, path: &str) -> Option<u32> {
        let p = c_text(path).ok()?;
        let mut out = 0u32;
        (unsafe { ffi::dl_gff3_struct_id(self.0, p.as_ptr(), &mut out) } != 0).then_some(out)
    }
}

/// A creature template's whole-number fields (core's typed view, `templates::utc::Creature`; the ids are the
/// shim's `DL_UTC_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum CreatureInt {
    GroupId = 1,
    TeamId,
    Rank,
    TreasureCategory,
    Plot,
    IsPlotGiver,
    Health,
    MaxHealth,
    Immortal,
    Combatant,
    Race,
    Package,
    PackageAI,
    PerceptionClass,
    /// CharType: 1 for a hero (the creature's +0x7D4, which IsHero reads); in one shipped template alone.
    CharType,
    /// Appearance Data's.
    Gender = 20,
    AppearanceType,
    HairColor,
    SkinTint,
    EyesColor,
    BodyTint,
    BodyTintMask,
    TattooTint,
    Tattoo,
}

/// A creature template's text and resource-name fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum CreatureText {
    Tag = 1,
    EventScript,
    DialogResRef,
    Conversation,
    SoundSet,
    /// Appearance Data's.
    HeadMorph,
}

/// An item template's whole-number fields (core's `templates::uti::Item`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ItemInt {
    BaseItem = 101,
    Material,
    MaterialProgress,
    Cost,
    Plot,
    Unique,
    Damaged,
    Heraldry,
    AbilityID,
    CraftingRecipeID,
    ModelVariation,
    InvSubgroup,
}

/// An item template's text fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ItemText {
    Tag = 101,
    Icon,
    Script,
}

/// An item template's localised strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ItemLoc {
    LocalizedName = 101,
    Description,
}

/// A placeable template's whole-number fields (core's `templates::utp::Placeable`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PlaceableInt {
    GroupId = 201,
    TeamId,
    Rank,
    TreasureCategory,
    Plot,
    Health,
    MaxHealth,
    /// A row of placeable_types.gda.
    Appearance,
    AutoRemoveKey,
    KeyRequired,
    PickLock,
    Locked,
    Useable,
    HasInventory,
    IsBodyBag,
    Type,
    /// TrapFlag (+0x628): the placeable has a trap.
    TrapFlag,
}

/// A placeable template's text and resource-name fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PlaceableText {
    Tag = 201,
    EventScript,
    Conversation,
    KeyName,
}

/// A placeable template's localised strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PlaceableLoc {
    LocName = 201,
    Description,
    PopupText,
}

/// A store template's text fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum StoreText {
    Tag = 301,
    EventScript,
}

const UTP_ITEM_LIST: u32 = 201;
const UTP_VAR_TABLE: u32 = 202;
const UTM_STOCK: u32 = 301;
const UTM_WILL_NOT_BUY: u32 = 302;
const UTM_WILL_ONLY_BUY: u32 = 303;
const UTM_VAR_TABLE: u32 = 304;
const UTM_MARK_UP: u32 = 301;
const UTM_MARK_DOWN: u32 = 302;
const UTM_LOC_NAME: u32 = 301;
const UTT_GROUP_ID: u32 = 401;
const UTT_TAG: u32 = 401;
const UTT_EVENT_SCRIPT: u32 = 402;
const UTT_VAR_TABLE: u32 = 401;
const ENTRY_INFINITE: u32 = 13;
const ENTRY_BASE_ITEM: u32 = 14;
const ENTRY_INVENTORY_RES: u32 = 4;

const UTC_PART_LIST: u32 = 1;
const UTC_EQUIP_ITEM_LIST: u32 = 2;
const UTC_ITEM_LIST: u32 = 3;
const UTC_VAR_TABLE: u32 = 4;
const UTC_TALENT_LIST: u32 = 5;
const UTC_SPELL_LIST: u32 = 6;
const UTC_SKILL_LIST: u32 = 7;
const UTI_PROPERTIES_LIST: u32 = 101;
const UTI_VAR_TABLE: u32 = 102;

const ENTRY_PART_VARIATION: u32 = 1;
const ENTRY_STEALABLE: u32 = 2;
const ENTRY_DROPPABLE: u32 = 3;
const ENTRY_SET_NUMBER: u32 = 4;
const ENTRY_STACK_SIZE: u32 = 5;
const ENTRY_VAR_TYPE: u32 = 6;
const ENTRY_VAR_INT: u32 = 7;
const ENTRY_TALENT_NUMBER: u32 = 8;
const ENTRY_SPELL_NUMBER: u32 = 9;
const ENTRY_SKILL_ID: u32 = 10;
const ENTRY_PROPERTY_ID: u32 = 11;
const ENTRY_PROPERTY_POWER: u32 = 12;
const ENTRY_TEMPLATE_RES_REF: u32 = 1;
const ENTRY_VAR_NAME: u32 = 2;
const ENTRY_VAR_TEXT: u32 = 3;
const ENTRY_VAR_FLOAT: u32 = 1;

/// A template's variable (`VarTable`) by its type: 1 int, 2 float, 3 string, 4 object, 12 resource.
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateVar {
    Int(i32),
    Float(f32),
    String(String),
    /// An object variable: declared with no value of its own, since the template loader always loads it as
    /// OBJECT_INVALID (the -1 passed at 0x00704520, DAOLib dev/script_commands/vars.md).
    Object,
    Resource(String),
}

/// `VarTable`'s `Type` of an object variable: case 4 of the template loader's type switch (`JMP [EAX*4 + 0x704894]` at
/// 0x00704416 in 0x00704240), whose case declares it through 0x00703E70 with -1 (0x00704520).
pub const VAR_TYPE_OBJECT: i64 = 4;

/// An entry of a creature's `ItemList` or `Equip_ItemList`; a field the entry lacks is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemEntry {
    /// The entry's GFF3 struct ID: an equipped item's INVENTORY_SLOT_*.
    pub id: u32,
    pub template: Option<String>,
    pub stack_size: Option<i64>,
    /// Equipped items only.
    pub set_number: Option<i64>,
    pub droppable: Option<i64>,
    pub stealable: Option<i64>,
}

fn template_int(raw: *const ffi::Template, field: u32) -> Option<i64> {
    let mut out = 0i64;
    (unsafe { ffi::dl_template_int(raw, field, &mut out) } != 0).then_some(out)
}

fn template_text(raw: *const ffi::Template, field: u32) -> Option<String> {
    let mut buffer = [0 as c_char; 256];
    let ok = unsafe { ffi::dl_template_text(raw, field, buffer.as_mut_ptr(), buffer.len()) };
    (ok != 0).then(|| text(buffer.as_ptr()))
}

fn template_strref(raw: *const ffi::Template, field: u32) -> Option<u32> {
    let mut out = 0u32;
    (unsafe { ffi::dl_template_strref(raw, field, &mut out) } != 0 && out != u32::MAX).then_some(out)
}

fn entry_int(raw: *const ffi::Template, list: u32, at: u32, field: u32) -> Option<i64> {
    let mut out = 0i64;
    (unsafe { ffi::dl_template_entry_int(raw, list, at, field, &mut out) } != 0).then_some(out)
}

fn entry_text(raw: *const ffi::Template, list: u32, at: u32, field: u32) -> Option<String> {
    let mut buffer = [0 as c_char; 256];
    let ok = unsafe { ffi::dl_template_entry_text(raw, list, at, field, buffer.as_mut_ptr(), buffer.len()) };
    (ok != 0).then(|| text(buffer.as_ptr()))
}

fn entry_id(raw: *const ffi::Template, list: u32, at: u32) -> Option<u32> {
    let mut out = 0u32;
    (unsafe { ffi::dl_template_entry_id(raw, list, at, &mut out) } != 0).then_some(out)
}

fn template_count(raw: *const ffi::Template, list: u32) -> u32 {
    unsafe { ffi::dl_template_count(raw, list) }
}

/// A `VarTable`'s variables as the game's scripts read them: by name, an entry without a name or of another
/// type left out; a value the entry lacks is 0, 0.0 or "".
fn template_vars(raw: *const ffi::Template, list: u32) -> Vec<(String, TemplateVar)> {
    (0..template_count(raw, list))
        .filter_map(|i| {
            let name = entry_text(raw, list, i, ENTRY_VAR_NAME)?;
            let value = match entry_int(raw, list, i, ENTRY_VAR_TYPE)? {
                1 => TemplateVar::Int(entry_int(raw, list, i, ENTRY_VAR_INT).unwrap_or(0) as i32),
                2 => {
                    let mut out = 0f64;
                    let ok = unsafe { ffi::dl_template_entry_float(raw, list, i, ENTRY_VAR_FLOAT, &mut out) };
                    TemplateVar::Float(if ok != 0 { out as f32 } else { 0.0 })
                }
                3 => TemplateVar::String(entry_text(raw, list, i, ENTRY_VAR_TEXT).unwrap_or_default()),
                VAR_TYPE_OBJECT => TemplateVar::Object,
                12 => TemplateVar::Resource(entry_text(raw, list, i, ENTRY_VAR_TEXT).unwrap_or_default()),
                _ => return None,
            };
            Some((name, value))
        })
        .collect()
}

/// A localised string field's text as the game shows it (core's `install::TextOf`): the field's own text, else its
/// string reference's from the tables, else "". None where the template has no such field.
fn template_loc_text(raw: *const ffi::Template, field: u32, strings: &Strings) -> Option<String> {
    let mut buffer = vec![0 as c_char; 256];
    loop {
        let n = unsafe { ffi::dl_template_loc_text(raw, field, strings.0, buffer.as_mut_ptr(), buffer.len()) };
        let n = usize::try_from(n).ok()?;
        if n < buffer.len() {
            return Some(text(buffer.as_ptr()));
        }
        buffer = vec![0 as c_char; n + 1];
    }
}

/// The entries of a template's list of items: a creature's or a placeable's.
fn item_entries(raw: *const ffi::Template, list: u32) -> Vec<ItemEntry> {
    (0..template_count(raw, list))
        .filter_map(|i| {
            Some(ItemEntry {
                id: entry_id(raw, list, i)?,
                template: entry_text(raw, list, i, ENTRY_TEMPLATE_RES_REF),
                stack_size: entry_int(raw, list, i, ENTRY_STACK_SIZE),
                set_number: entry_int(raw, list, i, ENTRY_SET_NUMBER),
                droppable: entry_int(raw, list, i, ENTRY_DROPPABLE),
                stealable: entry_int(raw, list, i, ENTRY_STEALABLE),
            })
        })
        .collect()
}

fn template_parse(bytes: &[u8], kind: i32) -> Result<*mut ffi::Template> {
    let _phase = profile::phase("core template parse");
    let raw = unsafe { ffi::dl_template_parse(bytes.as_ptr(), bytes.len(), kind) };
    if raw.is_null() { Err(last_error()) } else { Ok(raw) }
}

/// A creature template (`.utc`) through core's typed view (`templates::utc::Creature`): a field the file lacks, or
/// holds as another type than the schema's, is none.
impl Creature {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        template_parse(bytes, 0).map(Self)
    }

    pub fn int(&self, field: CreatureInt) -> Option<i64> {
        template_int(self.0, field as u32)
    }

    pub fn text(&self, field: CreatureText) -> Option<String> {
        template_text(self.0, field as u32)
    }

    /// Its LocName's string reference (none where it has none: 0xFFFFFFFF).
    pub fn name_strref(&self) -> Option<u32> {
        template_strref(self.0, 1)
    }

    /// Appearance Data's PartList: each entry's struct ID (the part) and its PartVariation.
    pub fn parts(&self) -> Vec<(u32, Option<i64>)> {
        (0..template_count(self.0, UTC_PART_LIST))
            .filter_map(|i| {
                Some((
                    entry_id(self.0, UTC_PART_LIST, i)?,
                    entry_int(self.0, UTC_PART_LIST, i, ENTRY_PART_VARIATION),
                ))
            })
            .collect()
    }

    /// Its LocName's text as the game shows it (`install::TextOf`): its own, else its string reference's from the
    /// tables, else "".
    pub fn name_text(&self, strings: &Strings) -> Option<String> {
        template_loc_text(self.0, 1, strings)
    }

    fn items_of(&self, list: u32) -> Vec<ItemEntry> {
        item_entries(self.0, list)
    }

    /// Its Equip_ItemList.
    pub fn equipped(&self) -> Vec<ItemEntry> {
        self.items_of(UTC_EQUIP_ITEM_LIST)
    }

    /// Its ItemList (the backpack).
    pub fn carried(&self) -> Vec<ItemEntry> {
        self.items_of(UTC_ITEM_LIST)
    }

    /// Its VarTable's variables.
    pub fn vars(&self) -> Vec<(String, TemplateVar)> {
        template_vars(self.0, UTC_VAR_TABLE)
    }

    /// Its list of one kind of ability, by the kind's number as `LoadTemplateAbilityList` (0x0071ECD0) takes it: 1
    /// TalentList's TalentNumbers, 2 SpellList's SpellNumbers, 3 SkillList's SkillIDs, in the list's order (an entry
    /// without the field left out); any other kind none.
    pub fn ability_list(&self, kind: i32) -> Vec<i64> {
        let (list, field) = match kind {
            1 => (UTC_TALENT_LIST, ENTRY_TALENT_NUMBER),
            2 => (UTC_SPELL_LIST, ENTRY_SPELL_NUMBER),
            3 => (UTC_SKILL_LIST, ENTRY_SKILL_ID),
            _ => return Vec::new(),
        };
        (0..template_count(self.0, list))
            .filter_map(|i| entry_int(self.0, list, i, field))
            .collect()
    }
}

/// An item template (`.uti`) through core's typed view (`templates::uti::Item`).
impl Item {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        template_parse(bytes, 1).map(Self)
    }

    pub fn int(&self, field: ItemInt) -> Option<i64> {
        template_int(self.0, field as u32)
    }

    pub fn text(&self, field: ItemText) -> Option<String> {
        template_text(self.0, field as u32)
    }

    /// A localised string's string reference (none where it has none: 0xFFFFFFFF).
    pub fn strref(&self, field: ItemLoc) -> Option<u32> {
        template_strref(self.0, field as u32)
    }

    /// A localised string's text as the game shows it (`install::TextOf`).
    pub fn loc_text(&self, field: ItemLoc, strings: &Strings) -> Option<String> {
        template_loc_text(self.0, field as u32, strings)
    }

    /// Its PropertiesList: each entry's PropertyID and PropertyPower.
    pub fn properties(&self) -> Vec<(Option<i64>, Option<i64>)> {
        (0..template_count(self.0, UTI_PROPERTIES_LIST))
            .map(|i| {
                (
                    entry_int(self.0, UTI_PROPERTIES_LIST, i, ENTRY_PROPERTY_ID),
                    entry_int(self.0, UTI_PROPERTIES_LIST, i, ENTRY_PROPERTY_POWER),
                )
            })
            .collect()
    }

    /// Its VarTable's variables.
    pub fn vars(&self) -> Vec<(String, TemplateVar)> {
        template_vars(self.0, UTI_VAR_TABLE)
    }
}

/// A placeable template (`.utp`) through core's typed view (`templates::utp::Placeable`): a field the file lacks, or
/// holds as another type than the schema's, is none.
impl Placeable {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        template_parse(bytes, 2).map(Self)
    }

    pub fn int(&self, field: PlaceableInt) -> Option<i64> {
        template_int(self.0, field as u32)
    }

    pub fn text(&self, field: PlaceableText) -> Option<String> {
        template_text(self.0, field as u32)
    }

    /// A localised string's string reference (none where it has none: 0xFFFFFFFF).
    pub fn strref(&self, field: PlaceableLoc) -> Option<u32> {
        template_strref(self.0, field as u32)
    }

    /// A localised string's text as the game shows it (`install::TextOf`).
    pub fn loc_text(&self, field: PlaceableLoc, strings: &Strings) -> Option<String> {
        template_loc_text(self.0, field as u32, strings)
    }

    /// Its ItemList: each entry's struct ID (its slot), TemplateResRef and StackSize.
    pub fn items(&self) -> Vec<ItemEntry> {
        item_entries(self.0, UTP_ITEM_LIST)
    }

    /// Its VarTable's variables.
    pub fn vars(&self) -> Vec<(String, TemplateVar)> {
        template_vars(self.0, UTP_VAR_TABLE)
    }
}

/// An item a store stocks: its StoreList panels' ItemList entries, the panels' in their order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreItem {
    pub inventory_res: Option<String>,
    pub stack_size: Option<i64>,
    pub infinite: Option<i64>,
}

/// A store template (`.utm`) through core's typed view (`templates::utm::Store`).
impl Store {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        template_parse(bytes, 3).map(Self)
    }

    pub fn text(&self, field: StoreText) -> Option<String> {
        template_text(self.0, field as u32)
    }

    pub fn mark_up(&self) -> Option<i64> {
        template_int(self.0, UTM_MARK_UP)
    }

    pub fn mark_down(&self) -> Option<i64> {
        template_int(self.0, UTM_MARK_DOWN)
    }

    /// Its LocName's string reference (none where it has none: 0xFFFFFFFF).
    pub fn name_strref(&self) -> Option<u32> {
        template_strref(self.0, UTM_LOC_NAME)
    }

    /// Its LocName's text as the game shows it (`install::TextOf`).
    pub fn name_text(&self, strings: &Strings) -> Option<String> {
        template_loc_text(self.0, UTM_LOC_NAME, strings)
    }

    /// The items of its StoreList's panels.
    pub fn stock(&self) -> Vec<StoreItem> {
        (0..template_count(self.0, UTM_STOCK))
            .map(|i| StoreItem {
                inventory_res: entry_text(self.0, UTM_STOCK, i, ENTRY_INVENTORY_RES),
                stack_size: entry_int(self.0, UTM_STOCK, i, ENTRY_STACK_SIZE),
                infinite: entry_int(self.0, UTM_STOCK, i, ENTRY_INFINITE),
            })
            .collect()
    }

    /// The BaseItem of each WillNotBuy entry, 0 for an entry without one (`Store::ReadFields` 0x007EBED2 reads it with
    /// the default 0 and pushes every entry).
    pub fn will_not_buy(&self) -> Vec<i64> {
        (0..template_count(self.0, UTM_WILL_NOT_BUY))
            .map(|i| entry_int(self.0, UTM_WILL_NOT_BUY, i, ENTRY_BASE_ITEM).unwrap_or(0))
            .collect()
    }

    /// The BaseItem of each WillOnlyBuy entry, 0 for an entry without one (`Store::ReadFields` 0x007EBF66, as
    /// WillNotBuy's).
    pub fn will_only_buy(&self) -> Vec<i64> {
        (0..template_count(self.0, UTM_WILL_ONLY_BUY))
            .map(|i| entry_int(self.0, UTM_WILL_ONLY_BUY, i, ENTRY_BASE_ITEM).unwrap_or(0))
            .collect()
    }

    /// Its VarTable's variables.
    pub fn vars(&self) -> Vec<(String, TemplateVar)> {
        template_vars(self.0, UTM_VAR_TABLE)
    }
}

/// A trigger template (`.utt`) through core's typed view (`templates::utt::Trigger`).
impl Trigger {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        template_parse(bytes, 4).map(Self)
    }

    pub fn group_id(&self) -> Option<i64> {
        template_int(self.0, UTT_GROUP_ID)
    }

    pub fn tag(&self) -> Option<String> {
        template_text(self.0, UTT_TAG)
    }

    pub fn event_script(&self) -> Option<String> {
        template_text(self.0, UTT_EVENT_SCRIPT)
    }

    /// Its VarTable's variables.
    pub fn vars(&self) -> Vec<(String, TemplateVar)> {
        template_vars(self.0, UTT_VAR_TABLE)
    }
}

/// A head's morph (`.mor`): the head models it is made for, and its mesh nodes' vertices placed
/// again (in their chunk's order; x, y, z, w).
#[derive(Clone, Debug)]
pub struct Morph {
    pub parts: Vec<String>,
    /// Its tint files by slot: [0] skin, [2] eyes, [3] hair, [10] and [11] stubble; "" for none.
    pub tints: Vec<String>,
    pub meshes: Vec<(String, Vec<[f32; 4]>)>,
    /// Its face bones' offsets, added to each bone's rest translation (the engine's
    /// ObjectNode, lib-agent-2): the nodes with no vertices of their own.
    pub bones: Vec<(String, [f32; 3])>,
    /// Its nodes' material parameters, in place of their meshes' .mao's, by node name.
    pub parameters: Vec<(String, MorphParameters)>,
}

/// A morph node's material parameters by name: textures (no extension), Vector4 lists, floats.
#[derive(Clone, Debug, Default)]
pub struct MorphParameters {
    pub textures: Vec<(String, String)>,
    pub vectors: Vec<(String, Vec<[f32; 4]>)>,
    pub floats: Vec<(String, f32)>,
}

impl Morph {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Morph::parse");
        Self::of(unsafe { ffi::dl_morph_parse(bytes.as_ptr(), bytes.len()) })
    }

    /// The head a preset (`.mop`) makes (core's preset::ComposeHead): its parts, tints and the
    /// face's, eyes' and lashes' vertices blended from its morph targets; no bones.
    pub fn compose(index: &Index, preset: &[u8]) -> Result<Self> {
        Self::of(unsafe { ffi::dl_head_compose(index.0, preset.as_ptr(), preset.len()) })
    }

    fn of(raw: *mut ffi::Morph) -> Result<Self> {
        if raw.is_null() {
            return Err(last_error());
        }
        let parts = (0..unsafe { ffi::dl_morph_part_count(raw) })
            .map(|i| text(unsafe { ffi::dl_morph_part(raw, i) }))
            .collect();
        let tints = (0..unsafe { ffi::dl_morph_tint_count(raw) })
            .map(|i| text(unsafe { ffi::dl_morph_tint(raw, i) }))
            .collect();
        let meshes = (0..unsafe { ffi::dl_morph_node_count(raw) })
            .filter_map(|i| {
                let mut p: *const f32 = std::ptr::null();
                let n = unsafe { ffi::dl_morph_node_places(raw, i, &mut p) } as usize;
                (n > 0).then(|| {
                    let places = unsafe { std::slice::from_raw_parts(p.cast::<[f32; 4]>(), n) }.to_vec();
                    (text(unsafe { ffi::dl_morph_node_name(raw, i) }), places)
                })
            })
            .collect();
        let parameters = (0..unsafe { ffi::dl_morph_node_count(raw) })
            .filter_map(|i| {
                let textures: Vec<_> = (0..unsafe { ffi::dl_morph_node_texture_count(raw, i) })
                    .map(|t| unsafe {
                        (
                            text(ffi::dl_morph_node_texture_name(raw, i, t)),
                            text(ffi::dl_morph_node_texture(raw, i, t)),
                        )
                    })
                    .collect();
                let vectors: Vec<_> = (0..unsafe { ffi::dl_morph_node_vector_count(raw, i) })
                    .map(|v| {
                        let mut p: *const f32 = std::ptr::null();
                        let n = unsafe { ffi::dl_morph_node_vector(raw, i, v, &mut p) } as usize;
                        let values = if n == 0 {
                            Vec::new()
                        } else {
                            unsafe { std::slice::from_raw_parts(p.cast::<[f32; 4]>(), n) }.to_vec()
                        };
                        (text(unsafe { ffi::dl_morph_node_vector_name(raw, i, v) }), values)
                    })
                    .collect();
                let floats: Vec<_> = (0..unsafe { ffi::dl_morph_node_float_count(raw, i) })
                    .map(|f| unsafe {
                        (
                            text(ffi::dl_morph_node_float_name(raw, i, f)),
                            ffi::dl_morph_node_float(raw, i, f),
                        )
                    })
                    .collect();
                (!textures.is_empty() || !vectors.is_empty() || !floats.is_empty()).then(|| {
                    let name = text(unsafe { ffi::dl_morph_node_name(raw, i) });
                    (
                        name,
                        MorphParameters {
                            textures,
                            vectors,
                            floats,
                        },
                    )
                })
            })
            .collect();
        let bones = (0..unsafe { ffi::dl_morph_node_count(raw) })
            .filter_map(|i| {
                let mut p: *const f32 = std::ptr::null();
                if unsafe { ffi::dl_morph_node_places(raw, i, &mut p) } > 0 {
                    return None;
                }
                let mut at = [0.0f32; 3];
                (unsafe { ffi::dl_morph_node_position(raw, i, at.as_mut_ptr()) } != 0)
                    .then(|| (text(unsafe { ffi::dl_morph_node_name(raw, i) }), at))
            })
            .collect();
        unsafe { ffi::dl_morph_free(raw) };
        Ok(Self {
            parts,
            tints,
            meshes,
            bones,
            parameters,
        })
    }
}

/// A head preset (`.mop`, core's preset::PresetOf) as the appearance scene's editor changes it, then composed into the head
/// it makes (core's preset::ComposeHead).
pub struct HeadPreset(*mut ffi::HeadPreset);
// The handle is owned and changed through `&mut self` alone.
unsafe impl Send for HeadPreset {}

impl Drop for HeadPreset {
    fn drop(&mut self) {
        unsafe { ffi::dl_head_preset_free(self.0) }
    }
}

impl HeadPreset {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let raw = unsafe { ffi::dl_head_preset_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        Ok(Self(raw))
    }

    /// Its morph targets: each model's name, as written, and its weight.
    pub fn models(&mut self) -> Vec<(String, f32)> {
        (0..unsafe { ffi::dl_head_preset_model_count(self.0) })
            .map(|at| {
                let mut weight = 0.0f32;
                let name = text(unsafe { ffi::dl_head_preset_model(self.0, at, &mut weight) });
                (name, weight)
            })
            .collect()
    }

    /// A target's weight by its model's name (no case), replaced or added; one within 0.001 of 0 is left out.
    pub fn set_model(&mut self, model: &str, weight: f32) {
        if let Ok(m) = c_text(model) {
            unsafe { ffi::dl_head_preset_set_model(self.0, m.as_ptr(), weight) };
        }
    }

    /// A part's model by its slot (0 face, 1 eyes, 2 hair, 3 beard, 4 neck, 5 lashes; "" for none).
    pub fn set_part(&mut self, slot: u32, model: &str) {
        if let Ok(m) = c_text(model) {
            unsafe { ffi::dl_head_preset_set_part(self.0, slot, m.as_ptr()) };
        }
    }

    /// A tint file by its slot ("" for none).
    pub fn set_tint(&mut self, slot: u32, tint: &str) {
        if let Ok(t) = c_text(tint) {
            unsafe { ffi::dl_head_preset_set_tint(self.0, slot, t.as_ptr()) };
        }
    }

    /// A material value, a component of a node's parameter's vectors (`index / 4` the vector).
    pub fn set_value(&mut self, node: &str, parameter: &str, index: i32, value: f32) {
        if let (Ok(n), Ok(p)) = (c_text(node), c_text(parameter)) {
            unsafe { ffi::dl_head_preset_set_value(self.0, n.as_ptr(), p.as_ptr(), index, value) };
        }
    }

    /// A texture a node's material takes in place of its own.
    pub fn set_texture(&mut self, node: &str, parameter: &str, texture: &str) {
        if let (Ok(n), Ok(p), Ok(t)) = (c_text(node), c_text(parameter), c_text(texture)) {
            unsafe { ffi::dl_head_preset_set_texture(self.0, n.as_ptr(), p.as_ptr(), t.as_ptr()) };
        }
    }

    /// The head it makes, as [`Morph::compose`]'s.
    pub fn compose(&self, index: &Index) -> Result<Morph> {
        let _phase = profile::phase("core preset::ComposeHead");
        Morph::of(unsafe { ffi::dl_head_preset_compose(index.0, self.0) })
    }

    /// The head it makes, and that head as a morph file (`.mor`) named `name`: a copy of `base`, any of the game's .mor
    /// files, with the head in it (core's morph::Write), which [`Morph::parse`] reads back as the head.
    pub fn compose_file(&self, index: &Index, base: &[u8], name: &str) -> Result<(Morph, Vec<u8>)> {
        let _phase = profile::phase("core preset::ComposeHead");
        let raw = unsafe { ffi::dl_head_preset_compose(index.0, self.0) };
        if raw.is_null() {
            return Err(last_error());
        }
        let file = c_text(name).and_then(|name| {
            let written = unsafe { ffi::dl_morph_write(raw, name.as_ptr(), base.as_ptr(), base.len()) };
            if written.is_null() {
                return Err(last_error());
            }
            let bytes =
                unsafe { std::slice::from_raw_parts(ffi::dl_bytes_data(written), ffi::dl_bytes_len(written)) }.to_vec();
            unsafe { ffi::dl_bytes_free(written) };
            Ok(bytes)
        });
        let morph = Morph::of(raw)?;
        Ok((morph, file?))
    }
}

/// What character creation's appearance scene offers, as `chargenmorphcfg.xml` lists it: the head presets, hairs,
/// beards, colours, tattoos and skins, whose counts are the appearance sliders' ranges.
///
/// The engine's `GUI::CharGenMorphConfig` (GOG): `Get` 0x008042D0 loads the file once into a global (`Load` 0x00802290, the
/// parser's `StartElementCallback` 0x00802260 and `EndElementCallback` 0x007FFA60 over `HandleElement` 0x00800B20, which
/// reads each `resource`'s `name` by `LookupKeyword` 0x007FFD70, a case-folded key search, and pops the element in
/// `HandleEndElement` 0x007FF990), read here as it reads it ([`MorphConfig::load`]). A hair's `cut` makes one entry per
/// digit 0 to 4, a hair with an empty one one entry and no cut; after the load every list but the beards has at least
/// one entry, an empty name, and each race has a cut per hair (`Load`'s tail). Its constructor and destructor
/// (0x00802CD0, 0x007FFC10) are the lists' storage.
#[derive(Clone, Debug, Default)]
pub struct MorphConfig {
    /// Each list's entries by its kind and its race and gender (core's RaceGender, 0 human male to 5
    /// elf female; none for a list for all). The hairs are the Hair slider's choices (a hair once per
    /// digit of its cut).
    pub lists: Vec<(String, Option<u8>, Vec<String>)>,
}

impl MorphConfig {
    /// The lists by race and gender (heads, hairs, beards; "hair_cuts" each Hair choice's cut, "0" to "4") and the ones
    /// for all, as the engine numbers them (DAOLib dev/CHARGEN.md, "chargenmorphcfg.xml as the engine reads it").
    pub const BY_RACE: [&str; 4] = ["heads", "hairs", "hair_cuts", "beards"];
    pub const FOR_ALL: [&str; 11] = [
        "hair_colors",
        "skin_colors",
        "eyes_colors",
        "eyes_makeup_colors",
        "blush_makeup_colors",
        "lip_makeup_colors",
        "brow_stubble_colors",
        "crew_cut_colors",
        "tattoo_colors",
        "tattoos",
        "skins",
    ];

    /// The race elements in `HandleElement`'s order (0x00800B20): each one's kind is its place, which is the race and
    /// gender its lists are kept under (human_male 0 at 0x00800E43 to elf_female 5 at 0x00801247).
    pub const RACES: [&str; 6] = [
        "human_male",
        "human_female",
        "dwarf_male",
        "dwarf_female",
        "elf_male",
        "elf_female",
    ];

    /// `GUI::CharGenMorphConfig::Load` (0x00802290): `chargenmorphcfg.xml`'s bytes (none where the file is not found:
    /// the parse is skipped at 0x008022E3) read into the lists, `HandleElement` (0x00800B20) making them for each
    /// opening tag and `HandleEndElement` (0x007FF990) unmaking them for each closing one. The parser's answer is not
    /// looked at (0x0080233B): where the text goes wrong, what was read before stays. Then each race's heads and hairs
    /// and each list for all with no entry get one, an empty name (0x00802390, 0x008023DE, 0x008024B4 to 0x00802810),
    /// and each race's cuts are made as many as its hairs, cut 0 added at the end (0x00802473); the beards are left.
    pub fn load(text: &[u8]) -> Self {
        let text = morph_config_text(text);
        let mut reader = MorphConfigReader::default();
        // The parser stops at its error; the elements handled before it are kept.
        let _ = xml_elements(&text, &mut reader);
        let one_empty = |names: &mut Vec<String>| {
            if names.is_empty() {
                names.push(String::new());
            }
        };
        for r in 0..MorphConfig::RACES.len() {
            one_empty(&mut reader.heads[r]);
            one_empty(&mut reader.hairs[r]);
            reader.cuts[r].resize(reader.hairs[r].len(), 0);
        }
        reader.for_all.iter_mut().for_each(one_empty);
        let mut lists = Vec::new();
        for race_gender in 0..6u8 {
            let r = usize::from(race_gender);
            lists.push((
                "heads".to_owned(),
                Some(race_gender),
                std::mem::take(&mut reader.heads[r]),
            ));
            lists.push((
                "hairs".to_owned(),
                Some(race_gender),
                std::mem::take(&mut reader.hairs[r]),
            ));
            let cuts = reader.cuts[r].iter().map(u32::to_string).collect();
            lists.push(("hair_cuts".to_owned(), Some(race_gender), cuts));
            lists.push((
                "beards".to_owned(),
                Some(race_gender),
                std::mem::take(&mut reader.beards[r]),
            ));
        }
        for (kind, names) in Self::FOR_ALL.into_iter().zip(reader.for_all) {
            lists.push((kind.to_owned(), None, names));
        }
        Self { lists }
    }

    /// A list's entries: by its race and gender for heads, hairs, cuts and beards, else the list for all; none for a
    /// kind the config has no list of.
    pub fn list(&self, kind: &str, race_gender: u8) -> &[String] {
        self.lists
            .iter()
            .find(|(k, g, _)| k == kind && g.is_none_or(|g| g == race_gender))
            .map_or(&[], |(_, _, names)| names.as_slice())
    }
}

/// The root element's kind on `HandleElement`'s element stack: pushed for `morph_config` when the stack is empty (0x00801BA0).
const MORPH_ROOT: u32 = 6;
/// A `resource`'s kind (0x00800D10).
const MORPH_RESOURCE: u32 = 7;
/// `heads`' kind (0x00801AAF), the first of the lists (the bound `CMP 0x8` at 0x00800C89).
const MORPH_HEADS: u32 = 8;
/// `hairs`' kind (0x00801A1F).
const MORPH_HAIRS: u32 = 9;
/// `beards`' kind (0x00801983).
const MORPH_BEARDS: u32 = 10;
/// `hair_colors`' kind (0x008018E8), the first list for all; the others follow in [`MorphConfig::FOR_ALL`]'s order to
/// `skins`' (0x008012E3).
const MORPH_FOR_ALL: u32 = 0xB;
/// The last list's kind, `skins`' (the bound `CMP 0x15` at 0x00800CB4).
const MORPH_LAST_LIST: u32 = 0x15;
/// The last race's kind, `elf_female`'s (the bound `CMP 0x5` at 0x00800D07).
const MORPH_LAST_RACE: u32 = 5;
/// What an element that pushed nothing else pushes, so its closing tag pops only it (0x00801BCD).
const MORPH_OTHER: u32 = 0x16;
/// The lowest and highest digit of a hair's cut that makes a hair (0x00801DFD `CMP 0x30`, 0x00801E14 `CMP 0x34`).
const MORPH_CUT_DIGITS: std::ops::RangeInclusive<char> = '0'..='4';

/// What `GUI::CharGenMorphConfig` holds as it reads (its constructor 0x00802CD0): the element stack (+0x0), each race's
/// heads (+0x10), hairs (+0x70), hairs' cuts (+0xD0) and beards (+0x130), and the lists for all (+0x190 to +0x230).
#[derive(Default)]
struct MorphConfigReader {
    stack: Vec<u32>,
    heads: [Vec<String>; 6],
    hairs: [Vec<String>; 6],
    cuts: [Vec<u32>; 6],
    beards: [Vec<String>; 6],
    for_all: [Vec<String>; 11],
}

/// `GUI::CharGenMorphConfig::LookupKeyword` (0x007FFD70): the value of the first attribute whose name is `key` in any case
/// (`String::EqualsNoCase` 0x00851E00), none where no attribute is.
fn lookup_keyword<'a>(attributes: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| value.as_str())
}

impl MorphConfigReader {
    /// `GUI::CharGenMorphConfig::HandleElement` (0x00800B20): an opening tag, its element's kind pushed where it may stand
    /// (a resource under a race or a list, a race under a list, a list under the root, the root first); where it pushed
    /// nothing, 0x16 ([`MORPH_OTHER`], 0x00801BCD). A resource's `name` is then put in the list it stands in.
    fn handle_element(&mut self, name: &str, attributes: &[(String, String)]) {
        let before = self.stack.len();
        let top = self.stack.last().copied();
        let is = |keyword: &str| name.eq_ignore_ascii_case(keyword);
        let is_list = |k: u32| (MORPH_HEADS..=MORPH_LAST_LIST).contains(&k);
        let kind = if is("resource") {
            top.filter(|&t| t <= MORPH_LAST_RACE || is_list(t))
                .map(|_| MORPH_RESOURCE)
        } else if let Some(race) = MorphConfig::RACES.iter().position(|r| is(r)) {
            top.filter(|&t| is_list(t)).map(|_| race as u32)
        } else {
            let list = ["heads", "hairs", "beards"]
                .iter()
                .position(|l| is(l))
                .map(|i| MORPH_HEADS + i as u32)
                .or_else(|| {
                    MorphConfig::FOR_ALL
                        .iter()
                        .position(|l| is(l))
                        .map(|i| MORPH_FOR_ALL + i as u32)
                });
            list.filter(|_| top == Some(MORPH_ROOT))
        };
        if let Some(kind) = kind {
            self.stack.push(kind);
        }
        if is("morph_config") && self.stack.is_empty() {
            self.stack.push(MORPH_ROOT);
        }
        if self.stack.len() == before {
            self.stack.push(MORPH_OTHER);
        }
        if self.stack.last() != Some(&MORPH_RESOURCE) {
            return;
        }
        let Some(value) = lookup_keyword(attributes, "name") else {
            return;
        };
        // The resource's parent and the parent's parent (0x00801C52 to 0x00801C72; 0x00801C8C to 0x00801CAE).
        let mut above = self.stack.iter().rev().skip(1).copied();
        let parent = above.next().unwrap_or(MORPH_OTHER);
        let grandparent = above.next().unwrap_or(MORPH_OTHER);
        if parent <= MORPH_LAST_RACE {
            let race = parent as usize;
            match grandparent {
                MORPH_HEADS => self.heads[race].push(value.to_owned()),
                MORPH_BEARDS => self.beards[race].push(value.to_owned()),
                MORPH_HAIRS => {
                    let cut = lookup_keyword(attributes, "cut").unwrap_or_default();
                    if cut.is_empty() {
                        self.hairs[race].push(value.to_owned());
                    }
                    for digit in cut.chars().filter(|c| MORPH_CUT_DIGITS.contains(c)) {
                        self.hairs[race].push(value.to_owned());
                        self.cuts[race].push(u32::from(digit) - u32::from('0'));
                    }
                }
                _ => {}
            }
        } else if (MORPH_FOR_ALL..=MORPH_LAST_LIST).contains(&parent) {
            self.for_all[(parent - MORPH_FOR_ALL) as usize].push(value.to_owned());
        }
    }

    /// `GUI::CharGenMorphConfig::HandleEndElement` (0x007FF990): a closing tag pops the innermost element, if any.
    fn handle_end_element(&mut self) {
        self.stack.pop();
    }
}

/// `chargenmorphcfg.xml`'s bytes as text: UTF-16 by its byte order mark (or a NUL after its first byte), else UTF-8 (its
/// mark dropped).
fn morph_config_text(bytes: &[u8]) -> String {
    let utf16 = |little: bool, body: &[u8]| {
        let units: Vec<u16> = body
            .as_chunks::<{ size_of::<u16>() }>()
            .0
            .iter()
            .map(|p| {
                if little {
                    u16::from_le_bytes([p[0], p[1]])
                } else {
                    u16::from_be_bytes([p[0], p[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    // The mark as each UTF-16 byte order writes it (it is in the basic plane, one unit).
    let mut unit = [0; 1];
    let mark: u16 = BYTE_ORDER_MARK.encode_utf16(&mut unit)[0];
    if let Some(rest) = bytes.strip_prefix(&mark.to_le_bytes()) {
        return utf16(true, rest);
    }
    if let Some(rest) = bytes.strip_prefix(&mark.to_be_bytes()) {
        return utf16(false, rest);
    }
    match bytes {
        [_, 0, ..] => utf16(true, bytes),
        [0, _, ..] => utf16(false, bytes),
        _ => {
            let text = String::from_utf8_lossy(bytes);
            text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&text).to_owned()
        }
    }
}

/// Unicode's byte order mark, which a text may begin with: its bytes tell UTF-16 of either order from UTF-8. It is the
/// standard's character, not a number of the game's: the exe's parser is made with no encoding named (the null
/// pushed at 0x008514F8), so it takes the encoding from the text's first bytes.
const BYTE_ORDER_MARK: char = '\u{FEFF}';

/// The base of a `&#xN;` character reference's digits, XML's own; the parser made at 0x008514FC reads the reference
/// before `StartElementCallback` (0x00802260) is given the attribute.
const XML_HEX_RADIX: u32 = 16;

/// An XML attribute value or text with its references read (`&amp;`, `&lt;`, `&gt;`, `&quot;`, `&apos;`, `&#N;`, `&#xN;`).
fn xml_unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';') else { break };
        let entity = &rest[1..end];
        let c = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .map(|h| u32::from_str_radix(h, XML_HEX_RADIX))
                .or_else(|| entity.strip_prefix('#').map(str::parse::<u32>))
                .and_then(|n| n.ok())
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The elements of an XML text in order, each opening tag (its name and attributes) handed to the reader's
/// `handle_element` and each closing one (a self-closed element's too) to its `handle_end_element`, as the exe's parser
/// calls `StartElementCallback` (0x00802260) and `EndElementCallback` (0x007FFA60). Declarations, comments, doctypes and
/// CDATA are passed over; text is not an element.
fn xml_elements(text: &str, reader: &mut MorphConfigReader) -> Result<()> {
    let bad = |what: &str| Error(format!("chargenmorphcfg.xml: {what}"));
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        let skip = |rest: &str, close: &str| rest.find(close).map(|e| e + close.len());
        if rest.starts_with("<?") {
            rest = &rest[skip(rest, "?>").ok_or_else(|| bad("an unclosed declaration"))?..];
            continue;
        }
        if rest.starts_with("<!--") {
            rest = &rest[skip(rest, "-->").ok_or_else(|| bad("an unclosed comment"))?..];
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            rest = &rest[skip(rest, "]]>").ok_or_else(|| bad("an unclosed CDATA section"))?..];
            continue;
        }
        if rest.starts_with("<!") {
            rest = &rest[skip(rest, ">").ok_or_else(|| bad("an unclosed doctype"))?..];
            continue;
        }
        if let Some(tail) = rest.strip_prefix("</") {
            let end = tail.find('>').ok_or_else(|| bad("an unclosed closing tag"))?;
            reader.handle_end_element();
            rest = &tail[end + 1..];
            continue;
        }
        // An opening tag: its name, then its attributes (name = "value" or 'value') to `>` or `/>`.
        let mut s = &rest[1..];
        let name_end = s
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .ok_or_else(|| bad("an unclosed tag"))?;
        let name = &s[..name_end];
        if name.is_empty() {
            return Err(bad("a tag without a name"));
        }
        s = &s[name_end..];
        let mut attributes = Vec::new();
        let closed = loop {
            s = s.trim_start();
            if let Some(after) = s.strip_prefix("/>") {
                s = after;
                break true;
            }
            if let Some(after) = s.strip_prefix('>') {
                s = after;
                break false;
            }
            let eq = s.find('=').ok_or_else(|| bad("an attribute without a value"))?;
            let key = s[..eq].trim();
            let value = s[eq + 1..].trim_start();
            let quote = value.chars().next().filter(|q| *q == '"' || *q == '\'');
            let quote = quote.ok_or_else(|| bad("an attribute value without quotes"))?;
            let body = &value[1..];
            let close = body.find(quote).ok_or_else(|| bad("an unclosed attribute value"))?;
            attributes.push((key.to_owned(), xml_unescape(&body[..close])));
            s = &body[close + 1..];
        };
        reader.handle_element(name, &attributes);
        if closed {
            reader.handle_end_element();
        }
        rest = s;
    }
    Ok(())
}

#[cfg(test)]
mod morph_config_tests {
    use super::MorphConfig;

    fn entries(config: &MorphConfig, kind: &str, race_gender: u8) -> Vec<String> {
        config.list(kind, race_gender).to_vec()
    }

    /// `HandleEndElement` (0x007FF990): a closing tag pops the innermost open element, so the elements after it are read
    /// against its parent again. After `</human_male>` a sibling `human_female` is read under `heads` (a race element is
    /// taken only under a list, 0x00800B20); after `</heads>`, `hair_colors` is read under `morph_config` (a list for all
    /// is taken only under the root, 6).
    #[test]
    fn a_closing_tag_returns_to_the_parent_element() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <human_male><resource name="a"/></human_male>
                    <human_female><resource name="b"/></human_female>
                </heads>
                <hair_colors><resource name="c"/></hair_colors>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 0), ["a"]);
        assert_eq!(entries(&config, "heads", 1), ["b"]);
        assert_eq!(entries(&config, "hair_colors", 0), ["c"]);
    }

    /// `HandleEndElement` (0x007FF990) pops one element whatever closes: an element `HandleElement` does not know still
    /// pushes one (0x16, when nothing else was pushed), so its closing tag pops only it and the list it sits in is still
    /// the open one. The resource after it is the list's, and the list after the list is read under the root.
    #[test]
    fn a_closing_tag_pops_only_the_innermost_element() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <human_male>
                        <resource name="a"/>
                        <unknown><other/></unknown>
                        <resource name="b"/>
                    </human_male>
                </heads>
                <skins><resource name="s"/></skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 0), ["a", "b"]);
        assert_eq!(entries(&config, "skins", 0), ["s"]);
    }

    /// `EndElementCallback` (0x007FFA60) hands every closing tag to `HandleEndElement` (0x007FF990), whatever it closes: a
    /// `resource` (self-closed or not), an unknown element two deep, a race, a list. Each pops one element, so the
    /// resources after each are read against the same race, the next race under the same list, and the list after
    /// it under the root.
    #[test]
    fn every_closing_tag_pops_one_element_whatever_it_closes() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <dwarf_male>
                        <resource name="a" cut="0"></resource>
                        <resource name="b" cut="0"/>
                        <unknown><deeper><deepest/></deeper></unknown>
                        <resource name="c" cut="0"/>
                    </dwarf_male>
                    <dwarf_female><resource name="d" cut="0"/></dwarf_female>
                </hairs>
                <tattoos><resource name="t"/></tattoos>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 2), ["a", "b", "c"]);
        assert_eq!(entries(&config, "hairs", 3), ["d"]);
        assert_eq!(entries(&config, "tattoos", 0), ["t"]);
    }

    /// The parser that calls `EndElementCallback` (0x007FFA60) is made with no encoding named (0x008514F8), so it takes
    /// the file's own: a UTF-16 file's closing tags are reported and pop as an 8-bit file's do, and a hexadecimal
    /// character reference in a name is read as its character.
    #[test]
    fn closing_tags_of_a_utf16_file_pop_as_an_8_bit_files_do() {
        let text = r#"<morph_config><heads><elf_male><resource name="&#x61;"/><other></other><resource name="b"/></elf_male></heads><skins><resource name="s"/></skins></morph_config>"#;
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let config = MorphConfig::load(&bytes);
        assert_eq!(entries(&config, "heads", 4), ["a", "b"]);
        assert_eq!(entries(&config, "skins", 0), ["s"]);
    }

    /// `LookupKeyword` (0x007FFD70) finds a resource's `name` among its attributes in any case (`String::EqualsNoCase`
    /// 0x00851E00): `NAME` and `Name` give the entry as `name` does.
    #[test]
    fn a_resources_name_is_found_in_any_case() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <resource name="a"/>
                    <resource NAME="b"/>
                    <resource Name="c"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a", "b", "c"]);
    }

    /// `LookupKeyword` (0x007FFD70) answers at the first attribute whose name matches (0x007FFEBF): of `name` and `NAME`
    /// on one resource, the one written first gives the entry.
    #[test]
    fn the_first_attribute_of_the_name_gives_the_entry() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <resource name="a" NAME="b"/>
                    <resource NAME="c" name="d"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a", "c"]);
    }

    /// With no attribute of the key's name `LookupKeyword` (0x007FFD70) answers 0 (0x007FFED6), and `HandleElement`
    /// (0x00800B20) then adds nothing: a resource without a `name`, in any case, is no entry of its list.
    #[test]
    fn a_resource_without_a_name_adds_no_entry() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <human_male>
                        <resource name="a"/>
                        <resource label="x"/>
                        <resource/>
                        <resource name="b"/>
                    </human_male>
                </heads>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 0), ["a", "b"]);
    }

    /// `HandleElement` (0x00800B20) finds a hair's `cut` by `LookupKeyword` (0x007FFD70) too (0x00801D40): `CUT` is found
    /// as `cut` is, and of `cut` and `CUT` on one hair the one written first gives the cuts.
    #[test]
    fn a_hairs_cut_is_found_in_any_case_the_first_written() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <elf_female>
                        <resource name="a" CUT="01"/>
                        <resource Cut="2" NAME="b" cut="34"/>
                    </elf_female>
                </hairs>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 5), ["a", "a", "b"]);
        assert_eq!(entries(&config, "hair_cuts", 5), ["0", "1", "2"]);
    }

    /// `HandleElement` (0x00800B20) matches element names in any case (`String::EqualsNoCase` 0x00851E00): the root, a
    /// list, a race and a resource in capitals or mixed case read as their lower-case forms.
    #[test]
    fn element_names_are_matched_in_any_case() {
        let config = MorphConfig::load(
            br#"<MORPH_CONFIG>
                <Heads><Human_Male><RESOURCE name="a"/></Human_Male></Heads>
                <SKINS><Resource name="s"/></SKINS>
            </MORPH_CONFIG>"#,
        );
        assert_eq!(entries(&config, "heads", 0), ["a"]);
        assert_eq!(entries(&config, "skins", 0), ["s"]);
    }

    /// `HandleElement` (0x00800B20) takes a list (a list for all, heads, hairs, beards) only directly under the root
    /// (`== 6`, 0x008012D6 and the like): one nested in another list reads nothing, and the list around it gets nothing
    /// of what is inside either.
    #[test]
    fn a_list_is_read_only_directly_under_the_root() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <tattoos><resource name="x"/></tattoos>
                </skins>
                <hair_colors>
                    <heads><human_male><resource name="y"/></human_male></heads>
                </hair_colors>
                <eyes_colors><resource name="e"/></eyes_colors>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "tattoos", 0), [""]);
        assert_eq!(entries(&config, "skins", 0), [""]);
        assert_eq!(entries(&config, "heads", 0), [""]);
        assert_eq!(entries(&config, "hair_colors", 0), [""]);
        assert_eq!(entries(&config, "eyes_colors", 0), ["e"]);
    }

    /// `HandleElement` (0x00800B20) takes a race element only under a list (8 to 0x15): straight under the root it is
    /// not, and the resources inside it add nothing.
    #[test]
    fn a_race_is_read_only_under_a_list() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <human_male><resource name="x"/></human_male>
                <heads><human_male><resource name="a"/></human_male></heads>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 0), ["a"]);
    }

    /// `HandleElement` (0x00800B20) takes a `resource` only under a race (0 to 5) or a list (8 to 0x15): one inside a
    /// resource, or straight under the root, adds nothing.
    #[test]
    fn a_resource_is_read_only_under_a_race_or_a_list() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <resource name="root"/>
                <skins>
                    <resource name="a"><resource name="inner"/></resource>
                    <resource name="b"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a", "b"]);
    }

    /// `HandleElement` (0x00800B20) takes `morph_config` as the root only when no element is open (0x00801B99): one inside
    /// a list is no root, so a list inside it is pushed as 0x16 (0x00801BCD) and its resources add nothing, and its closing tag returns to the list around it.
    #[test]
    fn morph_config_is_the_root_only_when_nothing_is_open() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <morph_config>
                        <tattoos><resource name="x"/></tattoos>
                        <resource name="y"/>
                    </morph_config>
                    <resource name="s"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "tattoos", 0), [""]);
        assert_eq!(entries(&config, "skins", 0), ["s"]);
    }

    /// An element `HandleElement` (0x00800B20) does not take is still one open element (0x16, 0x00801BCD): a resource
    /// inside it is pushed as 0x16 too and adds nothing to the list or the race around it, and so is a race inside it.
    #[test]
    fn what_is_inside_an_element_not_taken_is_not_read() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <unknown><resource name="x"/></unknown>
                    <resource name="s"/>
                </skins>
                <heads>
                    <human_male>
                        <unknown><resource name="y"/></unknown>
                        <resource name="h"/>
                    </human_male>
                    <unknown><human_female><resource name="z"/></human_female></unknown>
                </heads>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["s"]);
        assert_eq!(entries(&config, "heads", 0), ["h"]);
        assert_eq!(entries(&config, "heads", 1), [""]);
    }

    /// `HandleElement` (0x00800B20) puts a resource under a race under `heads` in that race's list ((race + 1) * 0x10),
    /// the races numbered human_male 0, human_female 1, dwarf_male 2, dwarf_female 3, elf_male 4, elf_female 5.
    #[test]
    fn a_head_goes_to_its_races_list() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <elf_female><resource name="ef"/></elf_female>
                    <human_male><resource name="hm"/></human_male>
                    <dwarf_female><resource name="df"/></dwarf_female>
                    <human_female><resource name="hf"/></human_female>
                    <elf_male><resource name="em"/></elf_male>
                    <dwarf_male><resource name="dm"/></dwarf_male>
                </heads>
            </morph_config>"#,
        );
        for (race_gender, name) in ["hm", "hf", "dm", "df", "em", "ef"].into_iter().enumerate() {
            assert_eq!(entries(&config, "heads", race_gender as u8), [name]);
        }
    }

    /// `HandleElement` (0x00800B20) puts a resource under a race under `beards` in that race's beards ((race + 0x13) *
    /// 0x10); the other races' beards stay empty (the one list `Load` gives no empty entry).
    #[test]
    fn a_beard_goes_to_its_races_list() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <beards>
                    <dwarf_male><resource name="b1"/><resource name="b2"/></dwarf_male>
                    <human_male><resource name="b3"/></human_male>
                </beards>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "beards", 2), ["b1", "b2"]);
        assert_eq!(entries(&config, "beards", 0), ["b3"]);
        assert!(entries(&config, "beards", 4).is_empty());
    }

    /// A resource straight under `heads`, `hairs` or `beards`, with no race between, adds nothing: its parent (8 to 10)
    /// is no case of `HandleElement`'s switch (0x00801C85).
    #[test]
    fn a_resource_under_a_list_by_race_with_no_race_adds_nothing() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads><resource name="h"/></heads>
                <hairs><resource name="r" cut="0"/></hairs>
                <beards><resource name="b"/></beards>
            </morph_config>"#,
        );
        for race_gender in 0..6u8 {
            assert_eq!(entries(&config, "heads", race_gender), [""]);
            assert_eq!(entries(&config, "hairs", race_gender), [""]);
            assert!(entries(&config, "beards", race_gender).is_empty());
        }
    }

    /// `HandleElement` (0x00800B20) puts a resource straight under a list for all in that list (+0x190 + (kind - 0xB) *
    /// 0x10), in the file's order: each of the eleven its own.
    #[test]
    fn a_resource_under_a_list_for_all_goes_to_that_list() {
        let mut text = String::from("<morph_config>");
        for kind in MorphConfig::FOR_ALL {
            text += &format!(r#"<{kind}><resource name="{kind}1"/><resource name="{kind}2"/></{kind}>"#);
        }
        text += "</morph_config>";
        let config = MorphConfig::load(text.as_bytes());
        for kind in MorphConfig::FOR_ALL {
            assert_eq!(entries(&config, kind, 0), [format!("{kind}1"), format!("{kind}2")]);
        }
    }

    /// A race inside a list for all is taken (it is under a list), but the resources under it add nothing: their
    /// grandparent (0xB to 0x15) is no list by race (0x00801CB3).
    #[test]
    fn a_race_inside_a_list_for_all_adds_nothing() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <resource name="a"/>
                    <human_male><resource name="x"/></human_male>
                    <resource name="b"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a", "b"]);
        assert_eq!(entries(&config, "heads", 0), [""]);
    }

    /// Under a race under `hairs`, each character '0' to '4' of the resource's `cut` makes one hair of its name and one
    /// cut of that digit, in the cut's order, a repeat again (0x00801DFD, 0x00801E14); any other character is skipped.
    #[test]
    fn each_cut_digit_makes_one_hair() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <elf_male>
                        <resource name="a" cut="4x05"/>
                        <resource name="b" cut="11"/>
                    </elf_male>
                </hairs>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 4), ["a", "a", "b", "b"]);
        assert_eq!(entries(&config, "hair_cuts", 4), ["4", "0", "1", "1"]);
    }

    /// A hair whose `cut` has characters but none '0' to '4' makes no hair at all (the loop at 0x00801DF0 pushes only
    /// for those digits).
    #[test]
    fn a_cut_with_no_digit_0_to_4_makes_no_hair() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <human_female>
                        <resource name="a" cut="1"/>
                        <resource name="b" cut="59z"/>
                        <resource name="c" cut="2"/>
                    </human_female>
                </hairs>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 1), ["a", "c"]);
        assert_eq!(entries(&config, "hair_cuts", 1), ["1", "2"]);
    }

    /// A hair with an empty `cut` makes one hair of its name and no cut (0x00801D6A: the name alone pushed to the hairs,
    /// nothing to the cuts at (race + 0xD) * 0x10); `Load` (0x00802473) then gives the race a cut per hair, so its cut
    /// is 0.
    #[test]
    fn an_empty_cut_makes_one_hair_whose_cut_is_0() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <dwarf_female><resource name="a" cut=""/></dwarf_female>
                </hairs>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 3), ["a"]);
        assert_eq!(entries(&config, "hair_cuts", 3), ["0"]);
    }

    /// `StartElementCallback` (0x00802260) hands every opening tag to `HandleElement` (0x00800B20) once, in the text's
    /// order, a self-closed one as one written open and closed: the resources' entries keep the file's order whichever
    /// way each is written.
    #[test]
    fn every_opening_tag_is_handed_on_once_in_order() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <heads>
                    <dwarf_male>
                        <resource name="a"/>
                        <resource name="b"></resource>
                        <resource name="c" />
                        <resource name="d"></resource>
                    </dwarf_male>
                </heads>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 2), ["a", "b", "c", "d"]);
    }

    /// `StartElementCallback` (0x00802260) hands on the tag's attributes as the parser read them, character references
    /// read and either quote taken: a resource's `name` is found after any other attributes, its value as written.
    #[test]
    fn the_name_is_found_after_other_attributes_its_references_read() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <skins>
                    <resource label="x" cut = '1' name="a&amp;b"/>
                    <resource other='y' name = 'c&#100;&lt;'/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a&b", "cd<"]);
    }

    /// `HandleElement` (0x00800B20) searches the attributes up to the parser's count of those written in the tag
    /// (`XML_GetSpecifiedAttributeCount` 0x008528C0, called at 0x00802268): a resource with none written finds no
    /// `name`, even where a doctype gives `name` a default.
    #[test]
    fn a_resource_with_no_attribute_written_adds_no_entry_whatever_the_doctype() {
        let config = MorphConfig::load(
            br#"<!DOCTYPE morph_config [<!ATTLIST resource name CDATA "dflt">]>
            <morph_config>
                <skins>
                    <resource name="a"/>
                    <resource/>
                    <resource name="b"/>
                </skins>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "skins", 0), ["a", "b"]);
    }

    /// `~CharGenMorphConfig` (0x007FFC10) releases every list the config holds: the lists for all and each race's and
    /// gender's heads, hairs and beards. A config read after one is gone holds its own file's entries alone, none of
    /// the earlier one's, in any list for any race and gender.
    #[test]
    fn a_config_read_after_another_holds_none_of_its_entries() {
        let first = MorphConfig::load(
            br#"<morph_config>
                <heads><human_male><resource name="old_head"/></human_male></heads>
                <hairs><elf_female><resource name="old_hair" cut="0"/></elf_female></hairs>
                <beards><dwarf_male><resource name="old_beard"/></dwarf_male></beards>
                <skin_colors><resource name="old_skin"/></skin_colors>
                <tattoos><resource name="old_tattoo"/></tattoos>
            </morph_config>"#,
        );
        assert_eq!(entries(&first, "heads", 0), ["old_head"]);
        drop(first);
        let second = MorphConfig::load(
            br#"<morph_config>
                <heads><human_male><resource name="new_head"/></human_male></heads>
                <tattoos><resource name="new_tattoo"/></tattoos>
            </morph_config>"#,
        );
        assert_eq!(entries(&second, "heads", 0), ["new_head"]);
        assert_eq!(entries(&second, "tattoos", 0), ["new_tattoo"]);
        for kind in MorphConfig::BY_RACE.into_iter().chain(MorphConfig::FOR_ALL) {
            for race_gender in 0..6u8 {
                assert!(
                    entries(&second, kind, race_gender)
                        .iter()
                        .all(|e| !e.starts_with("old_")),
                    "{kind} for {race_gender} keeps an entry of the config before"
                );
            }
        }
    }

    /// With no file `Load` (0x00802290) skips the parse (0x008022E3) but still fills the lists: every race's heads and
    /// hairs and every list for all one empty name, every race's cuts one cut 0, the beards none.
    #[test]
    fn without_a_file_every_list_but_the_beards_holds_one_empty_entry() {
        let config = MorphConfig::load(&[]);
        for race_gender in 0..6u8 {
            assert_eq!(entries(&config, "heads", race_gender), [""]);
            assert_eq!(entries(&config, "hairs", race_gender), [""]);
            assert_eq!(entries(&config, "hair_cuts", race_gender), ["0"]);
            assert!(entries(&config, "beards", race_gender).is_empty());
        }
        for kind in MorphConfig::FOR_ALL {
            assert_eq!(entries(&config, kind, 0), [""], "{kind}");
        }
    }

    /// `Load` (0x00802390) gives a race's heads an empty name only where none was read: a race with heads keeps just its
    /// own, the others get the one empty name.
    #[test]
    fn a_race_without_heads_gets_one_empty_head() {
        let config = MorphConfig::load(
            br#"<morph_config><heads><elf_male><resource name="a"/><resource name="b"/></elf_male></heads></morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 4), ["a", "b"]);
        for race_gender in [0, 1, 2, 3, 5] {
            assert_eq!(entries(&config, "heads", race_gender), [""]);
        }
    }

    /// `Load` (0x008023DE) gives a race's hairs an empty name where none was read, and then that race's cuts are one cut
    /// 0 (0x00802473); a race with hairs keeps its own hairs and cuts.
    #[test]
    fn a_race_without_hairs_gets_one_empty_hair_of_cut_0() {
        let config = MorphConfig::load(
            br#"<morph_config><hairs><human_female><resource name="a" cut="23"/></human_female></hairs></morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 1), ["a", "a"]);
        assert_eq!(entries(&config, "hair_cuts", 1), ["2", "3"]);
        for race_gender in [0, 2, 3, 4, 5] {
            assert_eq!(entries(&config, "hairs", race_gender), [""]);
            assert_eq!(entries(&config, "hair_cuts", race_gender), ["0"]);
        }
    }

    /// `Load` makes a race's cuts as many as its hairs (0x00802447, 0x00802473): the hairs with an empty cut made no cut,
    /// so cut 0 is added at the end for each, the cuts read keeping their order and not their hairs' places.
    #[test]
    fn the_cuts_are_made_as_many_as_the_hairs_with_0_at_the_end() {
        let config = MorphConfig::load(
            br#"<morph_config>
                <hairs>
                    <dwarf_male>
                        <resource name="a" cut=""/>
                        <resource name="b" cut="3"/>
                        <resource name="c" cut=""/>
                        <resource name="d" cut="12"/>
                    </dwarf_male>
                </hairs>
            </morph_config>"#,
        );
        assert_eq!(entries(&config, "hairs", 2), ["a", "b", "c", "d", "d"]);
        assert_eq!(entries(&config, "hair_cuts", 2), ["3", "1", "2", "0", "0"]);
    }

    /// `Load` (0x008024B4 to 0x00802810) gives each of the eleven lists for all an empty name where none was read; a list
    /// with entries keeps just its own.
    #[test]
    fn a_list_for_all_without_entries_gets_one_empty_entry() {
        let config = MorphConfig::load(
            br#"<morph_config><tattoos><resource name="t"/></tattoos><skin_colors><resource name="s"/></skin_colors></morph_config>"#,
        );
        for kind in MorphConfig::FOR_ALL {
            let want: &[&str] = match kind {
                "tattoos" => &["t"],
                "skin_colors" => &["s"],
                _ => &[""],
            };
            assert_eq!(entries(&config, kind, 0), want, "{kind}");
        }
    }

    /// `Load` gives the beards no empty entry: a race with none read has none, one with beards keeps just its own.
    #[test]
    fn a_race_without_beards_has_none() {
        let config = MorphConfig::load(
            br#"<morph_config><beards><human_male><resource name="b"/></human_male></beards></morph_config>"#,
        );
        assert_eq!(entries(&config, "beards", 0), ["b"]);
        for race_gender in 1..6u8 {
            assert!(entries(&config, "beards", race_gender).is_empty());
        }
    }

    /// The constructor (0x00802CD0) makes every list empty: a file of one head for one race gives that race that head
    /// alone, and every other list only what `Load`'s tail puts in (an empty name, a cut 0, no beard).
    #[test]
    fn a_new_config_holds_only_what_its_file_gives() {
        let config = MorphConfig::load(
            br#"<morph_config><heads><dwarf_female><resource name="h"/></dwarf_female></heads></morph_config>"#,
        );
        assert_eq!(entries(&config, "heads", 3), ["h"]);
        for race_gender in 0..6u8 {
            if race_gender != 3 {
                assert_eq!(entries(&config, "heads", race_gender), [""]);
            }
            assert_eq!(entries(&config, "hairs", race_gender), [""]);
            assert_eq!(entries(&config, "hair_cuts", race_gender), ["0"]);
            assert!(entries(&config, "beards", race_gender).is_empty());
        }
        for kind in MorphConfig::FOR_ALL {
            assert_eq!(entries(&config, kind, 0), [""], "{kind}");
        }
    }

    /// The constructor (0x00802CFA) starts the element stack empty, so a `morph_config` written first is read with
    /// nothing open and taken as the root: the lists in it are read.
    #[test]
    fn the_first_morph_config_is_the_root() {
        let config = MorphConfig::load(br#"<morph_config><skins><resource name="s"/></skins></morph_config>"#);
        assert_eq!(entries(&config, "skins", 0), ["s"]);
    }

    /// `Load` does not look at the parser's answer (0x0080233B): a text with no `morph_config` root is still a config,
    /// its lists filled; a text that goes wrong partway keeps what was read before the fault.
    #[test]
    fn a_text_without_a_root_or_gone_wrong_still_gives_the_lists() {
        let rootless = MorphConfig::load(br#"<other><skins><resource name="x"/></skins></other>"#);
        assert_eq!(entries(&rootless, "skins", 0), [""]);
        assert_eq!(entries(&rootless, "heads", 0), [""]);
        let broken =
            MorphConfig::load(br#"<morph_config><skins><resource name="s"/></skins><tattoos><resource name="t"#);
        assert_eq!(entries(&broken, "skins", 0), ["s"]);
        assert_eq!(entries(&broken, "tattoos", 0), [""]);
        assert!(entries(&broken, "beards", 0).is_empty());
    }
}

#[cfg(test)]
mod read_error_tests {
    use super::{Error, ffi, last_error};

    /// The shim's catch: a `ReadError` thrown inside an entry point's guard comes back as a failure, not an abort, and
    /// its text is told from a missing file's.
    #[test]
    fn a_read_error_thrown_in_the_shim_is_caught_and_told_apart() {
        assert_eq!(unsafe { ffi::dl_selftest_read_error() }, 0);
        let error = last_error();
        assert!(error.is_read_error(), "{error}");
        assert!(error.0.contains("selftest.uti"), "{error}");
    }

    #[test]
    fn only_the_read_errors_prefix_makes_one() {
        assert!(Error(format!("{}cannot open x.uti", Error::READ_ERROR_PREFIX)).is_read_error());
        assert!(!Error("no readable copy of x.uti".into()).is_read_error());
        assert!(!Error("no table apr_base.gda".into()).is_read_error());
    }
}

#[cfg(test)]
mod add_in_record_get_localized_text_tests {
    use super::*;

    /// The nine languages `AddInRecord::GetLocalizedText` (0x005EDEE0) names (0x00B01828 down to 0x00B017C4), in the
    /// order it tries them; en-us is the slot left for any other Locale (+0x17C).
    const NAMED: [&str; 9] = [
        "fr-fr", "it-it", "de-de", "es-es", "pl-pl", "ru-ru", "pseudo", "cs-cz", "hu-hu",
    ];

    /// The titles `locale` gives two add-ins of an AddIns.xml made here, over an install with nothing else in it: `Full`,
    /// whose Title has a text in every language ("Full in <language>"), and `Sparse`, whose Title has a DefaultText and a
    /// German text only.
    fn titles(locale: &str) -> (String, String) {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "paragon-localized-text-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let (game, documents) = (root.join("game"), root.join("documents"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(documents.join("Settings")).unwrap();
        let every: String = std::iter::once("en-us")
            .chain(NAMED)
            .map(|language| format!("<{language}>Full in {language}</{language}>"))
            .collect();
        let xml = format!(
            concat!(
                "<AddInsList>\n",
                "<AddInItem UID=\"paragon_full\" Name=\"Full\" Enabled=\"0\">\n",
                "<Title DefaultText=\"Default Full\">{every}</Title>\n",
                "</AddInItem>\n",
                "<AddInItem UID=\"paragon_sparse\" Name=\"Sparse\" Enabled=\"0\">\n",
                "<Title DefaultText=\"Default Sparse\"><de-de>Sparse in de-de</de-de></Title>\n",
                "</AddInItem>\n",
                "</AddInsList>\n"
            ),
            every = every
        );
        std::fs::write(documents.join("Settings").join("AddIns.xml"), xml).unwrap();
        let records = {
            let index = Index::build(&game, Some(&documents), None).expect("index");
            index.addins_in(locale)
        };
        let _ = std::fs::remove_dir_all(&root);
        let names: Vec<&str> = records.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Full", "Sparse"], "the records, in the file's order");
        (records[0].title.clone(), records[1].title.clone())
    }

    /// A Locale naming one of the nine languages gives the record's text in it (0x005EDF75 to 0x005EE051).
    #[test]
    fn a_named_locale_gives_the_text_in_its_language() {
        for language in NAMED {
            assert_eq!(titles(language).0, format!("Full in {language}"), "{language}");
        }
    }

    /// Any other Locale gives the en-us text, the +0x17C slot (0x005EE059): en-us itself, none, a language with no slot.
    #[test]
    fn any_other_locale_gives_the_en_us_text() {
        for locale in ["en-us", "", "ja-jp", "en-gb"] {
            assert_eq!(titles(locale).0, "Full in en-us", "{locale:?}");
        }
    }

    /// The Locale is lowercased before it is matched (0x004C3970 at 0x005EDF3D), and matched whole (0x004C0E10): a part
    /// of a language's name, or more than it, is no language and gives en-us's.
    #[test]
    fn the_locale_is_matched_whole_in_any_case() {
        assert_eq!(titles("DE-DE").0, "Full in de-de");
        assert_eq!(titles("De-dE").0, "Full in de-de");
        assert_eq!(titles("Pseudo").0, "Full in pseudo");
        for locale in ["de", "de-de-x", "de-de ", "xde-de", "de_de"] {
            assert_eq!(titles(locale).0, "Full in en-us", "{locale:?}");
        }
    }

    /// The slot is returned as it stands: a record with no text in the language has no title there, neither its
    /// DefaultText nor another language's, and the fall to en-us's slot is as empty where en-us has none.
    #[test]
    fn a_slot_with_no_text_gives_none_and_never_the_default_text() {
        assert_eq!(titles("de-de").1, "Sparse in de-de");
        for locale in ["en-us", "fr-fr", "hu-hu", "ja-jp", ""] {
            assert_eq!(titles(locale).1, "", "{locale:?}");
        }
    }

    /// [`Index::addins`] hands the options' Locale ([`language`]) to the same rule: what it gives is what
    /// [`Index::addins_in`] gives for that language.
    #[test]
    fn the_add_ins_of_the_game_are_those_in_its_language() {
        let root = std::env::temp_dir().join(format!("paragon-localized-text-own-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Settings")).unwrap();
        std::fs::create_dir_all(root.join("game")).unwrap();
        std::fs::write(
            root.join("Settings").join("AddIns.xml"),
            "<AddInsList><AddInItem UID=\"paragon_one\" Name=\"One\" Enabled=\"0\"><Title DefaultText=\"Default\">\
             <fr-fr>Une</fr-fr></Title></AddInItem></AddInsList>",
        )
        .unwrap();
        let index = Index::build(&root.join("game"), Some(&root), None).expect("index");
        // Another test sets the language for a moment: either reading of it gives this record no title but fr-fr's.
        let own = index.addins();
        drop(index);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].name, "One");
        assert_eq!(
            own[0].title, "",
            "en-us (or de-de) has no text; the DefaultText is not taken"
        );
    }
}

#[cfg(test)]
mod texture_quality_tests {
    use super::{
        Languages, VOICE, campaign, language, set_language, set_voice, settled_languages, skipped_side, voice,
    };

    fn dds(width: u32, height: u32) -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[12..16].copy_from_slice(&height.to_le_bytes());
        b[16..20].copy_from_slice(&width.to_le_bytes());
        b
    }

    #[test]
    fn a_skip_drops_the_top_mip_while_the_halves_stay_blocks() {
        assert_eq!(skipped_side(&dds(1024, 512), 1), 512);
        assert_eq!(skipped_side(&dds(1024, 512), 0), 0);
        // 4 -> 2 is not a multiple of 4 (0x0084BFA0 stops): nothing dropped.
        assert_eq!(skipped_side(&dds(4, 4), 1), 0);
        assert_eq!(skipped_side(&dds(8, 8), 1), 4);
        assert_eq!(skipped_side(&dds(256, 8), 1), 128);
        assert_eq!(skipped_side(&dds(256, 4), 1), 0);
    }

    /// The index is built for the language the options name and for en-us where they name none (install::Options::language).
    #[test]
    fn the_language_is_the_options_and_en_us_by_default() {
        assert_eq!((language().as_str(), campaign().as_str()), ("en-us", "Single Player"));
        set_language("de-de");
        assert_eq!(language(), "de-de");
        set_language(" ");
        assert_eq!(language(), "en-us");
    }

    /// The voice folders are the VOLanguage's where it is set, else the Locale's (install::Options::voice).
    #[test]
    fn the_voice_is_its_own_where_set() {
        set_voice("fr-fr");
        assert_eq!(voice(), "fr-fr");
        set_voice(" ");
        assert_eq!(*VOICE.lock().unwrap(), None, "an empty voice is the Locale's");
    }

    /// `SetUpFileAliases` (0x0040F000) over an install whose text is Czech and whose voice is English only, as the game's
    /// text-only localizations shipped: the Locale cs-cz is kept (its talk table is there), the VOLanguage cs-cz gives way
    /// to en-us (no such voice folder), an unset Locale takes the setup's language, and a missing folder keeps what is
    /// given.
    #[test]
    fn the_languages_settle_on_what_the_install_has() {
        let game = std::env::temp_dir().join(format!("paragon-languages-{}", std::process::id()));
        let vo = game
            .join("packages")
            .join("core")
            .join("audio")
            .join("vo")
            .join("en-us");
        let tables = game.join("packages").join("core").join("data").join("talktables");
        std::fs::create_dir_all(&vo).unwrap();
        std::fs::create_dir_all(&tables).unwrap();
        for table in ["core_cs-cz.tlk", "core_en-us.tlk", "core_en-us_f.tlk"] {
            std::fs::write(tables.join(table), b"").unwrap();
        }
        let settled = |locale: &str, voice: &str, setup: &str| settled_languages(&game, locale, voice, setup);
        assert_eq!(
            settled("cs-cz", "cs-cz", ""),
            Languages {
                locale: "cs-cz".into(),
                voice: "en-us".into()
            }
        );
        // Unset, each takes the setup's language where the install has it, else en-us.
        assert_eq!(
            settled("", "", "cs-cz"),
            Languages {
                locale: "cs-cz".into(),
                voice: "en-us".into()
            }
        );
        // Matched in any case of the letters, and kept as given.
        assert_eq!(settled("EN-US", "En-Us", "").locale, "EN-US");
        let none = std::env::temp_dir().join(format!("paragon-languages-none-{}", std::process::id()));
        assert_eq!(
            settled_languages(&none, "de-de", "pl-pl", "cs-cz"),
            Languages {
                locale: "de-de".into(),
                voice: "pl-pl".into()
            }
        );
        std::fs::remove_dir_all(&game).unwrap();
    }

    /// The tests below set the one texture quality the process has; they take turns.
    static QUALITY: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// `BuildTextureFolders` (0x005FB800): quality 2 reads the "high" folder (0x005FB85A's JZ to L"high", 0xADE3A8).
    #[test]
    fn quality_two_reads_the_high_folder() {
        let _turn = QUALITY.lock().unwrap_or_else(|e| e.into_inner());
        super::set_texture_quality(2);
        assert_eq!(super::texture_folder(), "high");
    }

    /// `BuildTextureFolders` (0x005FB800): every other quality reads "medium" (L"medium", 0xADE3B4), those outside 0 to
    /// 2 as well: the exe asks only whether it is 2.
    #[test]
    fn every_other_quality_reads_the_medium_folder() {
        let _turn = QUALITY.lock().unwrap_or_else(|e| e.into_inner());
        for quality in [0, 1, 3, -1] {
            super::set_texture_quality(quality);
            assert_eq!(super::texture_folder(), "medium", "quality {quality}");
        }
        super::set_texture_quality(2);
    }

    /// `SetTextureQuality` (0x00459060) hands `SetMipSkip` (0x00844F70) 2 at quality 0 (NEG/SBB/ADD 2 at 0x0045908C),
    /// stored at +0xAC; the loaders drop that less one: one mip.
    #[test]
    fn quality_zero_drops_one_mip() {
        let _turn = QUALITY.lock().unwrap_or_else(|e| e.into_inner());
        super::set_texture_quality(0);
        assert_eq!(super::mip_skip(), 1);
        super::set_texture_quality(2);
    }

    /// `SetTextureQuality` (0x00459060) hands `SetMipSkip` (0x00844F70) 1 at qualities 1 and 2: no mip dropped.
    #[test]
    fn qualities_one_and_two_drop_no_mip() {
        let _turn = QUALITY.lock().unwrap_or_else(|e| e.into_inner());
        for quality in [1, 2] {
            super::set_texture_quality(quality);
            assert_eq!(super::mip_skip(), 0, "quality {quality}");
        }
        super::set_texture_quality(2);
    }

    /// `SetMipSkip` (0x00844F70) stores over the old value (0x00844F7C): the last quality set rules the skip.
    #[test]
    fn the_last_quality_set_rules_the_mip_skip() {
        let _turn = QUALITY.lock().unwrap_or_else(|e| e.into_inner());
        super::set_texture_quality(0);
        super::set_texture_quality(2);
        assert_eq!(super::mip_skip(), 0, "0 then 2");
        super::set_texture_quality(2);
        super::set_texture_quality(0);
        assert_eq!(super::mip_skip(), 1, "2 then 0");
        super::set_texture_quality(2);
    }

    /// `SetMipSkip` (0x00844F70) leaves +0xAC as it is when handed the value it holds (the JZ at 0x00844F7A).
    #[test]
    fn setting_the_held_quality_again_keeps_the_mip_skip() {
        let _turn = QUALITY.lock().unwrap_or_else(|e| e.into_inner());
        for (quality, skip) in [(0, 1), (2, 0)] {
            super::set_texture_quality(quality);
            super::set_texture_quality(quality);
            assert_eq!(super::mip_skip(), skip, "quality {quality} twice");
        }
        super::set_texture_quality(2);
    }

    /// `SetTextureQuality` (0x00459060) asks only whether the quality is 0 (NEG/SBB at 0x0045908C): a quality outside 0 to
    /// 2 hands `SetMipSkip` 1, so no mip is dropped.
    #[test]
    fn a_quality_outside_the_range_drops_no_mip() {
        let _turn = QUALITY.lock().unwrap_or_else(|e| e.into_inner());
        for quality in [-1, 3] {
            super::set_texture_quality(quality);
            assert_eq!(super::mip_skip(), 0, "quality {quality}");
        }
        super::set_texture_quality(2);
    }
}

#[cfg(test)]
mod sample_rotation_keys_tests {
    //! `AnimClip::SampleRotationKeys` (0x00A38D20), as a cut's travel samples its orientation keys
    //! ([`super::CutsceneAction::travel_at`]): keys of (time, x, y, z, w).
    use super::CutsceneAction;

    const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    /// A turn of `degrees` about y as (x, y, z, w).
    fn about_y(degrees: f32) -> [f32; 4] {
        let half = degrees.to_radians() / 2.0;
        [0.0, half.sin(), 0.0, half.cos()]
    }

    /// The orientation sampled at `time` from keys of (time, quaternion), the action starting at 0.
    fn sample(keys: &[(f32, [f32; 4])], time: f32) -> [f32; 4] {
        let action = CutsceneAction {
            gad_orientations: keys.iter().flat_map(|(t, q)| std::iter::once(*t).chain(*q)).collect(),
            ..Default::default()
        };
        action.travel_at(time).1.expect("orientation keys sample")
    }

    fn assert_near(got: [f32; 4], want: [f32; 4], what: &str) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-5, "{what}: {got:?} is not {want:?}");
        }
    }

    /// 0x00A38D36: a first key later than the time answers the first key's value, unblended.
    #[test]
    fn a_time_before_the_first_key_answers_the_first_key() {
        let keys = [(2.0, about_y(30.0)), (4.0, about_y(90.0))];
        assert_near(sample(&keys, 1.0), about_y(30.0), "before the first");
        assert_near(sample(&keys, -5.0), about_y(30.0), "well before the first");
    }

    /// 0x00A38D3C: one key answers itself before, on and after its time.
    #[test]
    fn a_single_key_answers_itself_at_any_time() {
        let keys = [(1.0, about_y(45.0))];
        for time in [0.0, 1.0, 3.0] {
            assert_near(sample(&keys, time), about_y(45.0), &format!("time {time}"));
        }
    }

    /// 0x00A38D55 to 0x00A38D7C: no key after the time leaves the walk on the last key, whose value is answered.
    #[test]
    fn a_time_at_or_after_the_last_key_answers_the_last_key() {
        let keys = [(0.0, IDENTITY), (1.0, about_y(45.0)), (2.0, about_y(90.0))];
        assert_near(sample(&keys, 2.0), about_y(90.0), "on the last");
        assert_near(sample(&keys, 7.0), about_y(90.0), "after the last");
    }

    /// `InterpolateRotationKeys` (0x00A38BF0): the slerp from the earlier key at (time - t0) / (t1 - t0).
    #[test]
    fn a_time_between_keys_slerps_by_the_fraction_of_the_span() {
        let keys = [(2.0, IDENTITY), (6.0, about_y(90.0))];
        assert_near(sample(&keys, 3.0), about_y(22.5), "a quarter of the way");
        assert_near(sample(&keys, 4.0), about_y(45.0), "half the way");
    }

    /// 0x00A38D5B: the later key is the first strictly after the time, so a time on a key answers that key.
    #[test]
    fn a_time_on_a_key_answers_that_key() {
        let keys = [(0.0, IDENTITY), (1.0, about_y(90.0)), (2.0, about_y(180.0))];
        assert_near(sample(&keys, 0.0), IDENTITY, "on the first");
        assert_near(sample(&keys, 1.0), about_y(90.0), "on an inner key");
    }

    /// 0x00A38C1A to 0x00A38C39: a dot below 0 negates the later key, so the blend takes the short way round.
    #[test]
    fn a_later_key_on_the_far_side_is_negated_for_the_short_way() {
        let [x, y, z, w] = about_y(90.0);
        let keys = [(0.0, IDENTITY), (1.0, [-x, -y, -z, -w])];
        assert_near(sample(&keys, 0.5), about_y(45.0), "the short way to the same turn");
    }

    /// 0x00A38C2A: the JP takes a dot of exactly 0 as not below 0, so the later key is blended as written.
    #[test]
    fn a_dot_of_exactly_zero_is_not_negated() {
        let keys = [(0.0, IDENTITY), (1.0, [0.0, 1.0, 0.0, 0.0])];
        assert_near(sample(&keys, 0.5), about_y(90.0), "half of the half turn as written");
    }

    /// `ApplyGadStep` (0x007D92E0) samples at the time into the clip: the cut's clock less the action's start.
    #[test]
    fn the_keys_are_sampled_at_the_time_since_the_action_started() {
        let action = CutsceneAction {
            start: 10.0,
            gad_orientations: [0.0, 0.0, 0.0, 0.0, 1.0]
                .into_iter()
                .chain([1.0])
                .chain(about_y(90.0))
                .collect(),
            ..Default::default()
        };
        assert_near(action.travel_at(10.5).1.unwrap(), about_y(45.0), "half a second in");
        assert_near(action.travel_at(9.0).1.unwrap(), IDENTITY, "before the start");
    }
}

#[cfg(test)]
mod sample_vector_keys_tests {
    //! `AnimClip::SampleVectorKeys` (0x00A38DE0), as a cut's travel samples its position keys
    //! ([`super::CutsceneAction::travel_at`]): keys of (time, x, y, z).
    use super::CutsceneAction;

    /// The position sampled at `time` from keys of (time, position), the action starting at 0.
    fn sample(keys: &[(f32, [f32; 3])], time: f32) -> [f32; 3] {
        let action = CutsceneAction {
            gad_positions: keys.iter().flat_map(|(t, p)| std::iter::once(*t).chain(*p)).collect(),
            ..Default::default()
        };
        action.travel_at(time).0.expect("position keys sample")
    }

    fn assert_near(got: [f32; 3], want: [f32; 3], what: &str) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-5, "{what}: {got:?} is not {want:?}");
        }
    }

    /// 0x00A38DFA: a first key later than the time answers the first key's value, unblended.
    #[test]
    fn a_time_before_the_first_key_answers_the_first_key() {
        let keys = [(2.0, [1.0, 2.0, 3.0]), (4.0, [5.0, 6.0, 7.0])];
        assert_near(sample(&keys, 1.0), [1.0, 2.0, 3.0], "before the first");
        assert_near(sample(&keys, -5.0), [1.0, 2.0, 3.0], "well before the first");
    }

    /// 0x00A38DFF: one key answers itself before, on and after its time.
    #[test]
    fn a_single_key_answers_itself_at_any_time() {
        let keys = [(1.0, [4.0, -2.0, 0.5])];
        for time in [0.0, 1.0, 3.0] {
            assert_near(sample(&keys, time), [4.0, -2.0, 0.5], &format!("time {time}"));
        }
    }

    /// 0x00A38E18 to 0x00A38E3E: no key after the time leaves the walk on the last key, whose value is answered.
    #[test]
    fn a_time_at_or_after_the_last_key_answers_the_last_key() {
        let keys = [(0.0, [0.0, 0.0, 0.0]), (1.0, [1.0, 0.0, 0.0]), (2.0, [3.0, 4.0, 5.0])];
        assert_near(sample(&keys, 2.0), [3.0, 4.0, 5.0], "on the last");
        assert_near(sample(&keys, 7.0), [3.0, 4.0, 5.0], "after the last");
    }

    /// `InterpolateVectorKeys` (0x00A38C60): ((t1 - time) v0 + (time - t0) v1) / (t1 - t0), each axis on its own.
    #[test]
    fn a_time_between_keys_blends_in_a_straight_line() {
        let keys = [(2.0, [0.0, 10.0, -4.0]), (6.0, [8.0, 2.0, 4.0])];
        assert_near(sample(&keys, 3.0), [2.0, 8.0, -2.0], "a quarter of the way");
        assert_near(sample(&keys, 4.0), [4.0, 6.0, 0.0], "half the way");
    }

    /// 0x00A38E1E: the later key is the first strictly after the time, so a time on a key answers that key.
    #[test]
    fn a_time_on_a_key_answers_that_key() {
        let keys = [(0.0, [1.0, 1.0, 1.0]), (1.0, [2.0, 3.0, 4.0]), (2.0, [9.0, 9.0, 9.0])];
        assert_near(sample(&keys, 0.0), [1.0, 1.0, 1.0], "on the first");
        assert_near(sample(&keys, 1.0), [2.0, 3.0, 4.0], "on an inner key");
    }

    /// 0x00A38C60 has no dot test (unlike `InterpolateRotationKeys` 0x00A38BF0): opposite keys blend through the origin.
    #[test]
    fn opposite_keys_blend_through_the_origin_unflipped() {
        let keys = [(0.0, [1.0, 2.0, 3.0]), (1.0, [-1.0, -2.0, -3.0])];
        assert_near(sample(&keys, 0.5), [0.0, 0.0, 0.0], "halfway");
        assert_near(sample(&keys, 0.75), [-0.5, -1.0, -1.5], "three quarters");
    }

    /// `ApplyGadStep` (0x007D92E0) samples at the time into the clip: the cut's clock less the action's start.
    #[test]
    fn the_keys_are_sampled_at_the_time_since_the_action_started() {
        let action = CutsceneAction {
            start: 10.0,
            gad_positions: vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 6.0],
            ..Default::default()
        };
        assert_near(action.travel_at(10.5).0.unwrap(), [1.0, 2.0, 3.0], "half a second in");
        assert_near(action.travel_at(9.0).0.unwrap(), [0.0, 0.0, 0.0], "before the start");
    }
}

#[cfg(test)]
mod grid_clearance_tests {
    use super::{DEFAULT_CLEARANCE, get_clearance};

    /// `Grid::GetClearance` (0x00A46830): with columns and rows both above 0 the stored +0x34 is answered as written,
    /// 0.0 and values above 1.0 included (0x00A4685E).
    #[test]
    fn a_grid_with_columns_and_rows_answers_its_stored_clearance() {
        assert_eq!(get_clearance(4, 4, 0.5), 0.5);
        assert_eq!(get_clearance(1, 1, 0.0), 0.0);
        assert_eq!(get_clearance(4, 2, 2.5), 2.5);
    }

    /// `Grid::GetClearance` (0x00A46830): columns of 0 or fewer (the signed `JLE` at 0x00A46856) answer the 1.0 of the
    /// `FLD1`, whatever is stored.
    #[test]
    fn a_grid_without_positive_columns_answers_one() {
        assert_eq!(get_clearance(0, 4, 0.5), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(-1, 4, 0.5), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(i32::MIN, 4, 2.5), DEFAULT_CLEARANCE);
        assert_eq!(DEFAULT_CLEARANCE, 1.0);
    }

    /// `Grid::GetClearance` (0x00A46830): rows of 0 or fewer (the signed `JLE` at 0x00A4685C) answer the 1.0 of the
    /// `FLD1`, whatever is stored.
    #[test]
    fn a_grid_without_positive_rows_answers_one() {
        assert_eq!(get_clearance(4, 0, 0.5), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(4, -1, 0.0), DEFAULT_CLEARANCE);
        assert_eq!(get_clearance(0, 0, 2.5), DEFAULT_CLEARANCE);
    }
}

#[cfg(test)]
mod load_material_tests {
    //! `MaterialManager::LoadMaterial` (0x004F8150) and its caller `GetMaterial` (0x004F8370), as [`Materials`] draws a
    //! definition name with. They read the install's materials.erf and pass where there is none.
    use super::{Materials, Pass};
    use std::path::PathBuf;

    /// Fixture: the default material the engine draws in place of a name it cannot load (0x00C30974).
    const DEFAULT_MATERIAL: &str = "Default_Missing.mat";
    /// Fixture: a definition the install has.
    const STATIC: &str = "Static.mat";
    /// Fixture: a definition the install has whose ".xml" name is 29 characters.
    const LONG_ONE: &str = "DistortionMaskDiffuse.mat";

    fn materials() -> Option<Materials> {
        let game = std::env::var("PARAGON_GAME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
        game.join("bin_ship")
            .exists()
            .then(|| Materials::open(&game).expect("materials.erf"))
    }

    fn drawn(pass: &Pass) -> (String, String, String, String) {
        (
            pass.vertex_shader.clone(),
            pass.pixel_shader.clone(),
            pass.state.clone(),
            pass.render_class.clone(),
        )
    }

    fn drawn_as(materials: &Materials, name: &str) -> (String, String, String, String) {
        drawn(&materials.pass(name, "").unwrap_or_else(|e| panic!("{name}: {e:?}")))
    }

    /// The resource of a name is the name with ".xml" appended (0x004F81A8): "Static.mat" is read from
    /// "static.mat.xml", and a name given with ".xml" is looked up as "static.mat.xml.xml", which the install lacks.
    #[test]
    fn load_material_0x004f8150_reads_the_name_with_xml_appended() {
        let Some(materials) = materials() else { return };
        assert!(materials.has_definition(STATIC));
        assert!(!materials.has_definition("Static.mat.xml"));
        assert_ne!(drawn_as(&materials, STATIC), drawn_as(&materials, DEFAULT_MATERIAL));
    }

    /// A name whose ".xml" resource name is over 32 characters is drawn as the default material (0x004F81AD, JBE
    /// 0x004F81BB, 0x004F81BD); one of 32 or fewer is its own.
    #[test]
    fn load_material_0x004f8150_a_name_over_32_with_xml_is_the_default() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        // 29 characters with ".xml": kept.
        assert!(LONG_ONE.len() + ".xml".len() <= 32);
        assert_ne!(drawn_as(&materials, LONG_ONE), default);
        // 33 characters with ".xml": the default.
        let long = format!("{}.mat", "a".repeat(25));
        assert_eq!(long.len() + ".xml".len(), 33);
        assert_eq!(drawn_as(&materials, &long), default);
    }

    /// A name with a character outside 0-9 a-z A-Z _ - ( ) . (IsValidResourceName 0x004F7AA0, called at 0x004F81DD)
    /// is drawn as the default material (0x004F81E9), every time it is asked for (it is registered under the asked
    /// name, 0x004F8309, 0x004F831E).
    #[test]
    fn load_material_0x004f8150_a_name_with_an_invalid_character_is_the_default() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        for name in ["Static mat", "Static/.mat", "Static!.mat"] {
            assert_eq!(drawn_as(&materials, name), default, "{name}");
            assert_eq!(drawn_as(&materials, name), default, "{name} again");
        }
    }

    /// A name whose resource exists is built from its XML and drawn as itself (0x004F8262-0x004F82B2).
    #[test]
    fn load_material_0x004f8150_a_name_the_install_has_is_its_own_material() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        for name in [STATIC, "Water.mat", "Clouds.mat", LONG_ONE] {
            assert!(materials.has_definition(name), "{name}");
            assert_ne!(drawn_as(&materials, name), default, "{name}");
        }
    }

    /// A name the install lacks loads nothing (the handle stays null, 0x004F821D, JZ 0x004F8248), and GetMaterial
    /// draws it as the default material (0x004F845A); the default is asked for as itself (0x004F8444).
    #[test]
    fn load_material_0x004f8150_a_name_the_install_lacks_is_the_default() {
        let Some(materials) = materials() else { return };
        assert!(!materials.has_definition("NoSuchMaterial.mat"));
        assert!(materials.has_definition(DEFAULT_MATERIAL));
        assert_eq!(
            drawn_as(&materials, "NoSuchMaterial.mat"),
            drawn_as(&materials, DEFAULT_MATERIAL)
        );
    }

    /// A loaded material is kept (AddMaterial 0x004F80F0 at 0x004F831E) and found again by its name without regard to
    /// case (GetMaterial's EqualsNoCase, 0x004F8406): asking again, in any case, draws the same material.
    #[test]
    fn load_material_0x004f8150_a_loaded_material_is_found_again_in_any_case() {
        let Some(materials) = materials() else { return };
        let first = drawn_as(&materials, STATIC);
        assert_eq!(drawn_as(&materials, STATIC), first);
        assert_eq!(drawn_as(&materials, "STATIC.MAT"), first);
        assert_eq!(drawn_as(&materials, "static.mat"), first);
        assert!(materials.has_definition("STATIC.MAT"));
    }

    /// GetMaterial (0x004F8370) answers the default material's own name, in any case, with the default itself: it is
    /// not asked for again when its name is compared without regard to case (0x004F8444, JNZ 0x004F844B).
    #[test]
    fn get_material_0x004f8370_the_default_name_in_any_case_is_the_default_itself() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        assert_eq!(drawn_as(&materials, &DEFAULT_MATERIAL.to_uppercase()), default);
        assert_eq!(drawn_as(&materials, &DEFAULT_MATERIAL.to_lowercase()), default);
    }

    /// GetMaterial (0x004F8370) keeps only a material that loads (LoadMaterial adds it at 0x004F831E): a name that
    /// loads nothing is answered with the default every time, and asking for it changes nothing a held name draws.
    #[test]
    fn get_material_0x004f8370_a_name_that_loads_nothing_is_the_default_each_time() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, DEFAULT_MATERIAL);
        let held = drawn_as(&materials, STATIC);
        for _ in 0..2 {
            assert_eq!(drawn_as(&materials, "NoSuchMaterial.mat"), default);
            assert_eq!(drawn_as(&materials, "NOSUCHMATERIAL.MAT"), default);
        }
        assert_eq!(drawn_as(&materials, STATIC), held);
        assert!(!materials.has_definition("NoSuchMaterial.mat"));
    }
}

#[cfg(test)]
mod material_state_load_tests {
    //! `MaterialStateManager::Load` (0x004FC720), as [`Materials::state`] reads a pass's state by its name (core's
    //! `sta::FileNameFor`, then the shim's read of states.erf). Each test makes its own install folder: an empty
    //! materials.erf and a states.erf of its own state files.
    use super::Materials;
    use std::path::{Path, PathBuf};

    /// The most characters a state's file name may have, ".xml" counted (the CMP at 0x004FC79A).
    const LONGEST_FILE_NAME: usize = 0x20;
    /// The extension the loader appends to the asked name (0x00C31010).
    const EXTENSION: &str = ".xml";
    /// The state the loader reads in place of a name it refuses (0x00C3102C).
    const DEFAULT_STATE: &str = "DefaultState.sta";
    /// `sta::DeviceState::AlphaRef`, the device state these tests tell their files apart by.
    const ALPHA_REF: usize = 9;
    /// Fixture: the alpha reference the tests' default state sets.
    const DEFAULT_REF: u32 = 7;

    /// An archive of version 2.0 (DAOLib's Erf.cpp): "ERF V2.0" as UTF-16, the count, twelve bytes unread, then an
    /// entry of 72 bytes a file (the name as 32 UTF-16 units, where its bytes start, how many) and the files' bytes.
    fn erf(files: &[(&str, &str)]) -> Vec<u8> {
        let mut bytes: Vec<u8> = "ERF V2.0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        bytes.extend((files.len() as u32).to_le_bytes());
        bytes.extend([0u8; 12]);
        let mut at = (32 + 72 * files.len()) as u32;
        for (name, text) in files {
            let mut units: Vec<u16> = name.encode_utf16().collect();
            assert!(units.len() <= 32, "{name} does not fit an entry");
            units.resize(32, 0);
            bytes.extend(units.into_iter().flat_map(u16::to_le_bytes));
            bytes.extend(at.to_le_bytes());
            bytes.extend((text.len() as u32).to_le_bytes());
            at += text.len() as u32;
        }
        for (_, text) in files {
            bytes.extend(text.as_bytes());
        }
        bytes
    }

    /// A state file that sets the alpha reference alone.
    fn state_file(alpha_ref: u32) -> String {
        format!(r#"<MaterialState Name="made"><DeviceState State="DS_ALPHAREF" Value="{alpha_ref}"/></MaterialState>"#)
    }

    /// An install folder of the test's own, holding the default state and the files given (name, text).
    struct Install(PathBuf);

    impl Install {
        fn new(test: &str, files: &[(&str, String)]) -> Self {
            let game = std::env::temp_dir().join(format!("paragon-state-load-{test}-{}", std::process::id()));
            let data = game.join("packages").join("core").join("data");
            std::fs::create_dir_all(&data).unwrap();
            let default = (format!("{DEFAULT_STATE}{EXTENSION}"), state_file(DEFAULT_REF));
            let mut held: Vec<(&str, &str)> = vec![(default.0.as_str(), default.1.as_str())];
            held.extend(files.iter().map(|(name, text)| (*name, text.as_str())));
            std::fs::write(data.join("materials.erf"), erf(&[])).unwrap();
            std::fs::write(data.join("states.erf"), erf(&held)).unwrap();
            Self(game)
        }

        fn materials(&self) -> Materials {
            Materials::open(Path::new(&self.0)).expect("the test's materials.erf")
        }
    }

    impl Drop for Install {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The alpha reference a name's state draws with, `None` where the name gives no state.
    fn alpha_ref(materials: &Materials, name: &str) -> Option<u32> {
        materials
            .state(name)
            .map(|state| state.device[ALPHA_REF].expect("every test file sets it"))
    }

    /// The resource read is the asked name with the extension appended (0x004FC77F-0x004FC795): "Mine.sta" is read
    /// from "Mine.sta.xml", and a name given with the extension is looked up with it twice, which nothing holds.
    #[test]
    fn load_0x004fc720_reads_the_name_with_the_extension_appended() {
        let install = Install::new("appended", &[("Mine.sta.xml", state_file(21))]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "Mine.sta"), Some(21));
        assert_eq!(alpha_ref(&materials, "Mine.sta.xml"), None);
    }

    /// A file name over 0x20 characters, the extension counted, is the default state's (JBE at 0x004FC79F); one of
    /// exactly 0x20 is read as itself.
    #[test]
    fn load_0x004fc720_a_file_name_over_32_characters_is_the_default_state() {
        let fits = "TwentyFourCharactersLong.sta";
        let over = "TwentyFourCharactersLongX.sta";
        assert_eq!(fits.len() + EXTENSION.len(), LONGEST_FILE_NAME);
        assert_eq!(over.len() + EXTENSION.len(), LONGEST_FILE_NAME + 1);
        let file = format!("{fits}{EXTENSION}");
        let install = Install::new("length", &[(file.as_str(), state_file(21))]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, fits), Some(21));
        assert_eq!(alpha_ref(&materials, over), Some(DEFAULT_REF));
    }

    /// A file name with a character outside 0-9 a-z A-Z _ - ( ) . is the default state's (IsValidResourceName at
    /// 0x004FC7C1, JNZ at 0x004FC7CB), though a file of that very name is there; the characters it takes read as asked.
    #[test]
    fn load_0x004fc720_a_name_with_an_invalid_character_is_the_default_state() {
        let install = Install::new(
            "characters",
            &[
                ("My State.sta.xml", state_file(21)),
                ("My!State.sta.xml", state_file(22)),
                ("My_State-(2).sta.xml", state_file(23)),
            ],
        );
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "My State.sta"), Some(DEFAULT_REF));
        assert_eq!(alpha_ref(&materials, "My!State.sta"), Some(DEFAULT_REF));
        assert_eq!(alpha_ref(&materials, "My_State-(2).sta"), Some(23));
    }

    /// A valid name whose file the resources do not hold gives no state (the null of 0x004FC801 kept by the JZ at
    /// 0x004FC831): it is not answered with the default state.
    #[test]
    fn load_0x004fc720_a_missing_file_gives_no_state() {
        let install = Install::new("missing", &[]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "Absent.sta"), None);
        assert_eq!(alpha_ref(&materials, "Absent.sta"), None, "asked again");
        assert_eq!(alpha_ref(&materials, DEFAULT_STATE), Some(DEFAULT_REF));
    }

    /// A file that is there but does not parse gives no state, as a missing one (the parser's answer tested at
    /// 0x004FC888 skips the build).
    #[test]
    fn load_0x004fc720_a_file_that_does_not_parse_gives_no_state() {
        let install = Install::new("unparsed", &[("Broken.sta.xml", "no state is written here".to_owned())]);
        let materials = install.materials();
        assert_eq!(alpha_ref(&materials, "Broken.sta"), None);
    }

    /// A loaded state is held under the asked name (SetName at 0x004FC8F9, Register at 0x004FC911): a name that fell
    /// back draws the default state's values each time it is asked, and neither it nor a missing name changes what a
    /// name with its own file draws.
    #[test]
    fn load_0x004fc720_a_state_is_held_under_the_asked_name() {
        let install = Install::new("held", &[("Mine.sta.xml", state_file(21))]);
        let materials = install.materials();
        for _ in 0..2 {
            assert_eq!(alpha_ref(&materials, "Mine.sta"), Some(21));
            assert_eq!(alpha_ref(&materials, "Not Mine.sta"), Some(DEFAULT_REF));
            assert_eq!(alpha_ref(&materials, "Absent.sta"), None);
            assert_eq!(alpha_ref(&materials, DEFAULT_STATE), Some(DEFAULT_REF));
        }
    }
}

#[cfg(test)]
mod find_semantic_tests {
    //! `Material::FindSemanticByName` (0x00503140), the search [`Materials::pass`] makes for an object's semantic
    //! (core's `Definition::SemanticNamed`). They read the install's materials.erf and pass where there is none.
    use super::{Materials, Pass};
    use std::path::PathBuf;

    /// Fixture: a definition with "Default" (Water0.psh) and "NoSpec" (Water0NoSpec.psh) semantics.
    const WATER: &str = "Water.mat";

    fn materials() -> Option<Materials> {
        let game = std::env::var("PARAGON_GAME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
        game.join("bin_ship")
            .exists()
            .then(|| Materials::open(&game).expect("materials.erf"))
    }

    fn drawn(pass: &Pass) -> (String, String, String, String) {
        (
            pass.vertex_shader.clone(),
            pass.pixel_shader.clone(),
            pass.state.clone(),
            pass.render_class.clone(),
        )
    }

    fn drawn_as(materials: &Materials, definition: &str, semantic: &str) -> (String, String, String, String) {
        drawn(
            &materials
                .pass(definition, semantic)
                .unwrap_or_else(|e| panic!("{definition} {semantic}: {e:?}")),
        )
    }

    /// A semantic is found by its name in any case (`EqualsNoCase` 0x004C0A50 at 0x0050318E): "noSPEC" and "NOSPEC"
    /// are Water.mat's NoSpec, not its default.
    #[test]
    fn find_semantic_by_name_0x00503140_matches_the_name_in_any_case() {
        let Some(materials) = materials() else { return };
        let no_spec = drawn_as(&materials, WATER, "NoSpec");
        assert!(no_spec.1.eq_ignore_ascii_case("Water0NoSpec.psh"), "{no_spec:?}");
        assert_eq!(drawn_as(&materials, WATER, "noSPEC"), no_spec);
        assert_eq!(drawn_as(&materials, WATER, "NOSPEC"), no_spec);
        assert_ne!(drawn_as(&materials, WATER, ""), no_spec);
    }

    /// A name that no semantic has finds nothing (0x00503197 to 0x0050319E), and the caller draws the definition's
    /// default in its place (0x00507BB2): Water.mat's Default, not its NoSpec or any other.
    #[test]
    fn find_semantic_by_name_0x00503140_a_name_no_semantic_has_finds_nothing() {
        let Some(materials) = materials() else { return };
        let default = drawn_as(&materials, WATER, "");
        assert_eq!(drawn_as(&materials, WATER, "NoSuchSemantic"), default);
        assert_eq!(drawn_as(&materials, WATER, "NoSpe"), default);
        assert_eq!(drawn_as(&materials, WATER, "NoSpecX"), default);
        assert_eq!(drawn_as(&materials, WATER, "Default"), default);
        assert_ne!(drawn_as(&materials, WATER, "NoSpec"), default);
    }
}

#[cfg(test)]
mod gff4_has_field_tests {
    use super::Gff4;

    /// A GFF4 field's type flag: the field holds a struct (DAOLib dao/core/Gff4.h `kStruct`).
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned 32-bit number (`Element::U32`).
    pub(super) const U32: u32 = super::Element::U32 as u32;

    pub(super) type Field = (u32, u32, u32);

    /// A GFF4 file built as the game lays one out: the header, each template (label, size, fields as
    /// (id, type | flags << 16, offset)), then the data block.
    pub(super) fn file(templates: &[(&[u8; 4], u32, &[Field])], data: &[u8]) -> Vec<u8> {
        let mut b = b"GFF V4.0PC  TESTV1.0".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(*label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in list.iter() {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(data);
        b
    }

    /// The top struct (template 0) lists fields 100 and 101 and two struct fields: 200, a struct of the empty template 1,
    /// and 300, a struct of template 5, which the file does not have. Field 100 holds 7 and field 101 holds 0.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (100, U32, 0),
            (101, U32, 4),
            (200, 1 | (STRUCT << 16), 8),
            (300, 5 | (STRUCT << 16), 12),
        ];
        let mut data = Vec::new();
        for v in [7u32, 0, 0, 0] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        let empty: &[Field] = &[];
        Gff4::parse(&file(&[(b"ROOT", 16, root), (b"EMPT", 4, empty)], &data)).expect("a GFF4 file")
    }

    /// `Gff4::BlockRef::HasField` (0x004D9F90): a field the struct's template lists is found (`FindFieldById` 0x004D5230
    /// gives its entry), wherever it sits in the template's field list.
    #[test]
    fn a_field_the_template_lists_is_there() {
        let file = sample();
        let root = file.root().expect("the top struct");
        assert_eq!(root.int(100), Some(7));
        assert!(root.child(200).is_some());
    }

    /// `HasField` (0x004D9F90): an id the template does not list is not there, even next to ids it does list. The compare is
    /// an exact 32-bit equality (0x004D5288).
    #[test]
    fn an_id_the_template_does_not_list_is_absent() {
        let file = sample();
        let root = file.root().expect("the top struct");
        assert_eq!(root.int(99), None);
        assert_eq!(root.int(102), None);
        assert_eq!(root.int(100 | 0x1_0000), None);
        assert_eq!(root.int(u32::MAX), None);
    }

    /// `HasField` (0x004D9F90): a struct whose template has no fields has none of them (`FindFieldById` returns null at
    /// 0x004D523F / 0x004D5255).
    #[test]
    fn a_template_with_no_fields_has_none() {
        let file = sample();
        let empty = file
            .root()
            .and_then(|r| r.child(200))
            .expect("the struct of the empty template");
        assert_eq!(empty.label(), "EMPT");
        for id in [0, 100, 101, 200, 300] {
            assert_eq!(empty.int(id), None);
            assert!(empty.child(id).is_none());
        }
    }

    /// `HasField` (0x004D9F90): a template index past the file's templates reads as the empty default template
    /// (`GetTemplateView` 0x004D9D77, 0x00C1D050), so nothing can be found through it; a file with no templates has no struct.
    #[test]
    fn a_template_the_file_does_not_have_has_no_fields() {
        let gff = sample();
        let root = gff.root().expect("the top struct");
        assert!(root.child(300).is_none());
        let none = Gff4::parse(&file(&[], &[])).expect("a GFF4 file with no templates");
        assert!(none.root().is_none());
    }

    /// `HasField` (0x004D9F90): the answer is the template's, not the value's. A listed field holding 0 is there just as
    /// one holding 7 is.
    #[test]
    fn a_field_holding_zero_is_still_there() {
        let file = sample();
        let root = file.root().expect("the top struct");
        assert_eq!(root.int(101), Some(0));
    }
}

#[cfg(test)]
mod gff4_flat_ref_template_view_tests {
    //! `Gff4::FlatRef::GetTemplateView` (0x00A2AE90): a struct reference reads through its file's template at the index it
    //! carries (`File::GetTemplateView` 0x004D9D50), or through the empty default template (0x00C1D050) where the file has
    //! no template at that index.
    use super::Gff4;
    use super::gff4_has_field_tests::{Field, file};

    /// A GFF4 field's type flag: the field holds a struct (DAOLib dao/core/Gff4.h `kStruct`).
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned 32-bit number (`Element::U32`).
    const U32: u32 = super::Element::U32 as u32;

    /// The root's struct fields: of template 1, of template 2, of template 3 (the file's template count, the first index
    /// it lacks) and of template 4.
    const FIRST: u32 = 10;
    const SECOND: u32 = 11;
    const AT_COUNT: u32 = 12;
    const PAST_COUNT: u32 = 13;
    /// The two element templates' field ids.
    const A: u32 = 100;
    const B: u32 = 101;

    /// Three templates: the root (20 bytes), FRST (4 bytes: A at 0) and SCND (8 bytes: B at 0, A at 4). The root holds a
    /// FRST at 0, a SCND at 4, and structs of templates 3 and 4 at 12 and 16. The data words are 7, 8, 9, 0, 0, so FRST's
    /// A is 7, SCND's B is 8 and SCND's A is 9.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (FIRST, 1 | (STRUCT << 16), 0),
            (SECOND, 2 | (STRUCT << 16), 4),
            (AT_COUNT, 3 | (STRUCT << 16), 12),
            (PAST_COUNT, 4 | (STRUCT << 16), 16),
        ];
        let first: &[Field] = &[(A, U32, 0)];
        let second: &[Field] = &[(B, U32, 0), (A, U32, 4)];
        let data: Vec<u8> = [7u32, 8, 9, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect();
        Gff4::parse(&file(
            &[(b"ROOT", 20, root), (b"FRST", 4, first), (b"SCND", 8, second)],
            &data,
        ))
        .expect("a GFF4 file")
    }

    /// The view is of the file's template at the reference's own index (templates + index * 0x20 at 0x004D9D6E): each
    /// struct reads the fields its template lists, at that template's offsets, and none of another template's.
    #[test]
    fn get_template_view_0x00a2ae90_a_struct_reads_through_its_own_template() {
        let f = sample();
        let root = f.root().expect("the top struct");
        assert_eq!(root.label(), "ROOT");
        assert_eq!(root.int(A), None);
        let first = root.child(FIRST).expect("the FRST struct");
        assert_eq!(first.label(), "FRST");
        assert_eq!(first.int(A), Some(7));
        assert_eq!(first.int(B), None);
        let second = root.child(SECOND).expect("the SCND struct");
        assert_eq!(second.label(), "SCND");
        assert_eq!(second.int(B), Some(8));
        assert_eq!(second.int(A), Some(9));
    }

    /// An index at or past the file's template count (JNC at 0x004D9D6C: the count itself is already out) reads as the
    /// empty default template (0x004D9D77), so nothing is found through it.
    #[test]
    fn get_template_view_0x00a2ae90_an_index_the_file_lacks_finds_nothing() {
        let f = sample();
        let root = f.root().expect("the top struct");
        for label in [AT_COUNT, PAST_COUNT] {
            if let Some(s) = root.child(label) {
                for id in [A, B, FIRST, SECOND] {
                    assert_eq!(s.int(id), None);
                    assert!(s.child(id).is_none());
                }
            }
        }
    }

    /// A file with no templates (JZ at 0x004D9D5C) has only the empty default template, so nothing is found in it: it has
    /// no struct with a field.
    #[test]
    fn get_template_view_0x00a2ae90_a_file_with_no_templates_has_no_fields() {
        let none = Gff4::parse(&file(&[], &[])).expect("a GFF4 file with no templates");
        if let Some(root) = none.root() {
            for id in [A, B, FIRST, SECOND] {
                assert_eq!(root.int(id), None);
                assert!(root.child(id).is_none());
            }
        }
    }
}

#[cfg(test)]
mod gff4_struct_list_element_tests {
    //! `Gff4::BlockRef::GetStructListElement` (0x004DB2E0): element i of a struct list is at the list's offset + 4 + i
    //! times the element's size (`GetTypeSize` 0x004DA630), a struct of the list's template.
    use super::Gff4;
    use super::gff4_has_field_tests::{Field, file};

    /// A GFF4 field's flags: a list, a struct, and a reference whose slot is an offset into the data (DAOLib
    /// dao/core/Gff4.h `kList`, `kStruct`, `kReference`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    /// A GFF4 field's types: an unsigned 32-bit number and a generic field, each element naming its own type (DAOLib
    /// dao/core/Gff4.h `Type::U32`, `Type::Generic`).
    const U32: u32 = super::Element::U32 as u32;
    const GENERIC: u32 = 0xFFFF;
    /// What a list's slot holds when the struct has no list (DAOLib dao/core/Gff4.cpp `kNull`).
    const NULL: u32 = 0xFFFF_FFFF;

    /// The root's lists: of structs in place, of struct references, one with no data, and a generic list of references.
    const IN_PLACE: u32 = 10;
    const REFERENCES: u32 = 11;
    const ABSENT: u32 = 12;
    const GENERIC_REFERENCES: u32 = 13;
    /// The element template's fields.
    const A: u32 = 100;
    const B: u32 = 101;
    /// The element template's index.
    const ELEM: u32 = 1;

    /// The root (16 bytes) holds the four lists. The in-place list (at 16) holds three 8-byte ELEMs, (1, 10), (2, 20),
    /// (3, 30). The two ELEMs (5, 50) at 76 and (6, 60) at 84 are what the reference list (at 44, slots 84 then 76) and
    /// the generic list (at 56, each element a type word then the slot: 76 then 84) refer to.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (IN_PLACE, ELEM | ((LIST | STRUCT) << 16), 0),
            (REFERENCES, ELEM | ((LIST | STRUCT | REFERENCE) << 16), 4),
            (ABSENT, ELEM | ((LIST | STRUCT) << 16), 8),
            (GENERIC_REFERENCES, GENERIC | ((LIST | REFERENCE) << 16), 12),
        ];
        let elem: &[Field] = &[(A, U32, 0), (B, U32, 4)];
        let generic_elem = ELEM | (STRUCT << 16);
        #[rustfmt::skip]
        let words: &[u32] = &[
            16, 44, NULL, 56,
            3, 1, 10, 2, 20, 3, 30,
            2, 84, 76,
            2, generic_elem, 76, generic_elem, 84,
            5, 50,
            6, 60,
        ];
        let data: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        Gff4::parse(&file(&[(b"ROOT", 16, root), (b"ELEM", 8, elem)], &data)).expect("a GFF4 file")
    }

    fn pairs(file: &Gff4, label: u32) -> Vec<(Option<i64>, Option<i64>)> {
        let root = file.root().expect("the top struct");
        root.list(label).iter().map(|e| (e.int(A), e.int(B))).collect()
    }

    /// Element i of a list of structs in place is at the list + 4 + i * the template's size (IMUL at 0x004DB311,
    /// `GetStructSize` 0x004D51F0, ADD 4 at 0x004DB327): the count is skipped and each element reads its own fields.
    #[test]
    fn get_struct_list_element_0x004db2e0_in_place_elements_are_a_template_size_apart() {
        let f = sample();
        assert_eq!(
            pairs(&f, IN_PLACE),
            [(Some(1), Some(10)), (Some(2), Some(20)), (Some(3), Some(30))]
        );
    }

    /// A reference list's slots are 4 apart (`GetTypeSize` 0x004DA64E) and each element is the struct its slot gives,
    /// in the slots' order, not the structs' order in the file.
    #[test]
    fn get_struct_list_element_0x004db2e0_a_reference_element_is_the_struct_its_slot_gives() {
        let f = sample();
        assert_eq!(pairs(&f, REFERENCES), [(Some(6), Some(60)), (Some(5), Some(50))]);
    }

    /// A generic reference list's elements are 8 apart, a type word then the slot (`GetTypeSize` 0x004DA65B: 4 + 4 for
    /// type 0xFFFF).
    #[test]
    fn get_struct_list_element_0x004db2e0_generic_reference_elements_are_8_apart() {
        let f = sample();
        assert_eq!(
            pairs(&f, GENERIC_REFERENCES),
            [(Some(5), Some(50)), (Some(6), Some(60))]
        );
    }

    /// Each element is a struct of the list's template (the list's type word kept at 0x004DB316): it reads that
    /// template's fields and none of the root's.
    #[test]
    fn get_struct_list_element_0x004db2e0_an_element_is_of_the_lists_template() {
        let f = sample();
        let root = f.root().expect("the top struct");
        for label in [IN_PLACE, REFERENCES] {
            let elements = root.list(label);
            assert!(!elements.is_empty());
            for e in elements {
                assert_eq!(e.label(), "ELEM");
                assert!(e.int(A).is_some());
                assert!(e.list(IN_PLACE).is_empty());
            }
        }
    }

    /// A list with no data block (`FindChild` 0x004D9DB0 finds none, JZ at 0x004DB2FE) gives an empty reference: no
    /// element at all.
    #[test]
    fn get_struct_list_element_0x004db2e0_a_list_with_no_block_gives_nothing() {
        let f = sample();
        let root = f.root().expect("the top struct");
        assert!(root.list(ABSENT).is_empty());
    }
}

#[cfg(test)]
mod gff4_root_ref_tests {
    //! `Gff4::File::GetRootRef` (0x004DAAA0): the root is the file's own, at offset 0 of its data, typed by the label of
    //! template 0.
    use super::Gff4;
    use super::gff4_has_field_tests::{Field, U32, file};

    /// The data block as little-endian 32-bit numbers.
    fn data(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// The root's struct type is template 0's label (`GetTemplateViewRef(0)` at 0x004DAAAD, `GetLabel` at 0x004DAAB6),
    /// whatever that label is and wherever a template named ROOT sits.
    #[test]
    fn the_root_is_labelled_by_template_zero() {
        let fields: &[Field] = &[(100, U32, 0)];
        let first =
            Gff4::parse(&file(&[(b"ROOT", 4, fields), (b"OTHR", 4, fields)], &data(&[1]))).expect("a GFF4 file");
        assert_eq!(first.root().expect("the root").label(), "ROOT");
        let swapped =
            Gff4::parse(&file(&[(b"OTHR", 4, fields), (b"ROOT", 4, fields)], &data(&[1]))).expect("a GFF4 file");
        assert_eq!(swapped.root().expect("the root").label(), "OTHR");
    }

    /// `GetLabel` (0x004D51D0) reads the template's own label, which a template with no fields still has: the view's
    /// first-field pointer (0x004D9D2B) plays no part.
    #[test]
    fn a_root_template_with_no_fields_keeps_its_label() {
        let none: &[Field] = &[];
        let gff = Gff4::parse(&file(&[(b"PSAV", 4, none)], &data(&[0]))).expect("a GFF4 file");
        let root = gff.root().expect("the root");
        assert_eq!(root.label(), "PSAV");
        assert_eq!(root.int(100), None);
    }

    /// The root's offset is 0 (0x004DAAC6): its fields are read from the start of the data block, each at its own
    /// offset from there.
    #[test]
    fn the_root_starts_at_the_start_of_the_data() {
        let fields: &[Field] = &[(100, U32, 0), (101, U32, 4)];
        let gff = Gff4::parse(&file(&[(b"ROOT", 8, fields)], &data(&[9, 5]))).expect("a GFF4 file");
        let root = gff.root().expect("the root");
        assert_eq!(root.int(100), Some(9));
        assert_eq!(root.int(101), Some(5));
    }

    /// The root names the file it was taken from (this+0x30 stored at 0x004DAAC4): two files of the same layout give roots
    /// that each read their own data.
    #[test]
    fn the_root_reads_its_own_file() {
        let fields: &[Field] = &[(100, U32, 0)];
        let a = Gff4::parse(&file(&[(b"ROOT", 4, fields)], &data(&[3]))).expect("a GFF4 file");
        let b = Gff4::parse(&file(&[(b"ROOT", 4, fields)], &data(&[8]))).expect("a GFF4 file");
        assert_eq!(a.root().expect("a's root").int(100), Some(3));
        assert_eq!(b.root().expect("b's root").int(100), Some(8));
    }
}

#[cfg(test)]
mod gff4_get_uint8_tests {
    //! `Gff4::BlockRef::GetUInt8` (0x0062AB60): a field the struct's template lists answers its byte in the struct's
    //! data; one it does not list answers the caller's default. Here the reader is [`Gff4Node::int`](super::Gff4Node::int)
    //! and the caller gives the default where it answers `None`, as [`get_uint8`] does.
    use super::gff4_has_field_tests::{Field, file};
    use super::{Gff4, Gff4Node};

    /// A GFF4 field's type flag: the field holds a struct (DAOLib dao/core/Gff4.h `kStruct`).
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned byte (`Element::U8`).
    const U8: u32 = super::Element::U8 as u32;

    /// The read as the exe's callers make it: the field's byte, or the default handed in.
    fn get_uint8(node: &Gff4Node<'_>, field: u32, default: u8) -> u8 {
        node.int(field).map_or(default, |v| v as u8)
    }

    /// The top struct lists byte fields 100, 101 and 102 at offsets 0, 1 and 3, and at offset 4 field 200, a struct of
    /// template 1, which lists byte fields 100, 103 and 104 at offsets 0, 2 and 3 of its own.
    fn sample() -> Gff4 {
        let root: &[Field] = &[(100, U8, 0), (101, U8, 1), (102, U8, 3), (200, 1 | (STRUCT << 16), 4)];
        let item: &[Field] = &[(100, U8, 0), (103, U8, 2), (104, U8, 3)];
        let data = [0x11, 0x22, 0x00, 0x33, 0x44, 0x00, 0x55, 0xFF];
        Gff4::parse(&file(&[(b"ROOT", 8, root), (b"ITEM", 4, item)], &data)).expect("a GFF4 file")
    }

    /// A listed field answers the byte stored for it (0x0062AB8A to 0x0062AB9D), whatever default the caller passed and
    /// wherever the field sits in the template.
    #[test]
    fn get_uint8_0x0062ab60_a_listed_field_answers_its_byte() {
        let gff = sample();
        let root = gff.root().expect("the top struct");
        assert_eq!(get_uint8(&root, 100, 9), 0x11);
        assert_eq!(get_uint8(&root, 101, 9), 0x22);
        assert_eq!(get_uint8(&root, 102, 9), 0x33);
    }

    /// A field the template does not list answers the caller's default (`JZ` at 0x0062AB88, the byte read at
    /// 0x0062ABAD), whichever default that is, even next to fields the template lists.
    #[test]
    fn get_uint8_0x0062ab60_an_unlisted_field_answers_the_default() {
        let gff = sample();
        let root = gff.root().expect("the top struct");
        assert_eq!(get_uint8(&root, 103, 9), 9);
        assert_eq!(get_uint8(&root, 99, 0), 0);
        assert_eq!(get_uint8(&root, 99, 0xFF), 0xFF);
    }

    /// The byte is read at the struct's own offset plus the field's (`ADD ECX,EAX` at 0x0062AB98): a struct that starts
    /// 4 bytes into the data reads its fields from there, not from the top struct's bytes, and by its own template.
    #[test]
    fn get_uint8_0x0062ab60_the_byte_is_at_the_structs_offset_plus_the_fields() {
        let gff = sample();
        let item = gff.root().and_then(|r| r.child(200)).expect("the inner struct");
        assert_eq!(get_uint8(&item, 100, 9), 0x44);
        assert_eq!(get_uint8(&item, 103, 9), 0x55);
        // 101 is the top struct's field, not this template's.
        assert_eq!(get_uint8(&item, 101, 9), 9);
    }

    /// The answer is the template's, then the data's: a listed field holding 0 answers 0, not the default (the default
    /// is read only on the `JZ` at 0x0062AB88).
    #[test]
    fn get_uint8_0x0062ab60_a_listed_field_holding_zero_answers_zero() {
        let zero: &[Field] = &[(100, U8, 0)];
        let gff = Gff4::parse(&file(&[(b"ROOT", 4, zero)], &[0, 7, 7, 7])).expect("a GFF4 file");
        assert_eq!(get_uint8(&gff.root().expect("the top struct"), 100, 9), 0);
    }

    /// The byte is unsigned (`uchar`, `MOV AL` at 0x0062A1AB): 0xFF answers 255, not -1.
    #[test]
    fn get_uint8_0x0062ab60_the_byte_is_unsigned() {
        let gff = sample();
        let item = gff.root().and_then(|r| r.child(200)).expect("the inner struct");
        assert_eq!(item.int(104), Some(255));
        assert_eq!(get_uint8(&item, 104, 9), 0xFF);
    }
}

#[cfg(test)]
mod gff4_get_list_element_dword_tests {
    //! `Gff4::BlockRef::GetListElementDword` (0x0067D330): element n of a struct's 32-bit list, as its raw bits; 0 where the
    //! struct has no list or the element lies past it. Paragon reads the list whole ([`super::Gff4Node::numbers`]).
    use super::{Element, Gff4, Gff4Node};

    /// A GFF4 field's flag: the field holds a list (DAOLib dao/core/Gff4.h `kList`).
    const LIST: u32 = 0x8000;
    /// A GFF4 field's types: unsigned and signed 32-bit numbers (`Element::U32`, `Element::S32`).
    const U32: u32 = Element::U32 as u32;
    const S32: u32 = Element::S32 as u32;
    /// What a list's slot holds when the struct has no list (DAOLib dao/core/Gff4.cpp `kNull`).
    const NULL: u32 = 0xFFFF_FFFF;
    /// The list fields of the top struct [`with_list`] writes.
    const VALUES: u32 = 100;
    const MISSING: u32 = 101;

    /// A GFF4 file built as the game lays one out: the header, each template (label, size, fields as
    /// (id, type | flags << 16, offset)), then the data block.
    fn file(templates: &[(&[u8; 4], u32, &[(u32, u32, u32)])], data: &[u8]) -> Vec<u8> {
        let mut b = b"GFF V4.0PC  TESTV1.0".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(*label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in list.iter() {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(data);
        b
    }

    /// A file whose top struct has field [`VALUES`], a list of `element` holding `values` (no list where `None`), and
    /// field [`MISSING`], a list slot holding [`NULL`].
    fn with_list(element: u32, values: Option<&[u32]>) -> Gff4 {
        let root: &[(u32, u32, u32)] = &[
            (VALUES, element | (LIST << 16), 0),
            (MISSING, element | (LIST << 16), 4),
        ];
        let mut data = Vec::new();
        data.extend(values.map_or(NULL, |_| 8).to_le_bytes());
        data.extend(NULL.to_le_bytes());
        if let Some(values) = values {
            data.extend((values.len() as u32).to_le_bytes());
            for v in values {
                data.extend(v.to_le_bytes());
            }
        }
        Gff4::parse(&file(&[(b"ROOT", 8, root)], &data)).expect("a GFF4 file")
    }

    fn root(file: &Gff4) -> Gff4Node<'_> {
        file.root().expect("the top struct")
    }

    /// A list the struct does not have gives nothing (FindChild 0x004D9DB0 finds no block; 0x0067D380 returns 0): a slot
    /// holding the null offset, and a field the template does not list.
    #[test]
    fn get_list_element_dword_0x0067d330_a_list_the_struct_lacks_gives_nothing() {
        let file = with_list(U32, None);
        let root = root(&file);
        assert!(root.numbers(VALUES).is_empty());
        assert!(root.numbers(MISSING).is_empty());
        assert!(root.numbers(999).is_empty());
    }

    /// Element n is the little-endian value at 4 + 4n in the list's block, past its count (0x0067D361, 0x0067D36C).
    #[test]
    fn get_list_element_dword_0x0067d330_element_n_is_the_nth_value_past_the_count() {
        let file = with_list(U32, Some(&[7, 0x0102_0304, 0]));
        let list = root(&file).numbers(VALUES);
        assert_eq!(list[0], 7);
        assert_eq!(list[1], 0x0102_0304);
        assert_eq!(list[2], 0);
    }

    /// The stride is the element type's size (GetTypeSize 0x004DA630): a U32 and an S32 list both step 4 bytes, so each
    /// element is its own value, in the list's order.
    #[test]
    fn get_list_element_dword_0x0067d330_u32_and_s32_lists_step_four_bytes() {
        let values = [10, 20, 30, 40];
        for element in [U32, S32] {
            let file = with_list(element, Some(&values));
            assert_eq!(root(&file).numbers(VALUES), values);
        }
    }

    /// An element past the list: `ReadUint32Checked` (0x00479A90) answers 0 when the element's 4 bytes end beyond the
    /// block's size (`CMP EDX, [ECX + 0xC]; JA` at 0x00479A97, EAX cleared at 0x00479AA9). Paragon's list holds its count's
    /// elements alone, so an index past it gives none.
    #[test]
    fn get_list_element_dword_0x0067d330_nothing_past_the_list_is_read() {
        let file = with_list(U32, Some(&[5, 6]));
        let list = root(&file).numbers(VALUES);
        assert_eq!(list.len(), 2);
        assert_eq!(list.get(2), None);
        let empty = with_list(U32, Some(&[]));
        assert!(root(&empty).numbers(VALUES).is_empty());
    }

    /// The value is the raw 32 bits, unsigned: an S32 list's -1 and minimum come back as their two's-complement patterns.
    #[test]
    fn get_list_element_dword_0x0067d330_a_negative_s32_comes_back_as_its_bits() {
        let file = with_list(S32, Some(&[(-1i32) as u32, i32::MIN as u32, 3]));
        assert_eq!(root(&file).numbers(VALUES), [0xFFFF_FFFF, 0x8000_0000, 3]);
    }
}

#[cfg(test)]
mod gff4_read_list_by_id_tests {
    //! `Gff4::StructReader::ReadListById` (0x00456B40): a struct's list by field id. The template view
    //! (`GetTemplateView` 0x004D54D0) finds the field (`FindFieldById` 0x004D5230), and `ReadList` (0x00456990) gives
    //! the list at the file's data block plus the offset the struct holds, as the field's type. A field the template
    //! does not list, or a slot holding -1, gives an empty list. Paragon reads the list whole
    //! ([`super::Gff4Node::list`], [`super::Gff4Node::numbers`], [`super::Gff4Node::list_bytes`]).
    use super::{Element, Gff4, Gff4Node};

    /// A GFF4 field's flags: a list, and a struct (DAOLib dao/core/Gff4.h `kList`, `kStruct`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's type: an unsigned 32-bit number (`Element::U32`).
    const U32: u32 = Element::U32 as u32;
    /// What a list's slot holds when the struct has no list (`CMP EAX, -0x1` at 0x004569A5).
    const NULL: u32 = 0xFFFF_FFFF;
    /// The top struct's fields in [`sample`]: a list of numbers, a list slot holding [`NULL`], a list of structs and a
    /// plain number.
    const NUMBERS: u32 = 10;
    const MISSING: u32 = 11;
    const STRUCTS: u32 = 12;
    const PLAIN: u32 = 13;
    /// The field of each struct in the [`STRUCTS`] list.
    const ELEMENT_VALUE: u32 = 1;

    type Field = (u32, u32, u32);

    /// A GFF4 file built as the game lays one out: the header, each template (label, size, fields as
    /// (id, type | flags << 16, offset)), then the data block.
    fn file(templates: &[(&[u8; 4], u32, &[Field])], data: &[u8]) -> Vec<u8> {
        let mut b = b"GFF V4.0PC  TESTV1.0".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(*label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in list.iter() {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(data);
        b
    }

    /// The top struct (16 bytes) holds [`NUMBERS`], a U32 list of 5 and 6 at data offset 16; [`MISSING`], [`NULL`];
    /// [`STRUCTS`], a list of two ELEM structs (template 1) at data offset 28, whose [`ELEMENT_VALUE`] fields hold 70 and
    /// 80; and [`PLAIN`], 9. The struct-list field is listed first, so fields are found by id, not by place.
    fn sample() -> Gff4 {
        let root: &[Field] = &[
            (STRUCTS, 1 | ((LIST | STRUCT) << 16), 8),
            (NUMBERS, U32 | (LIST << 16), 0),
            (MISSING, U32 | (LIST << 16), 4),
            (PLAIN, U32, 12),
        ];
        let element: &[Field] = &[(ELEMENT_VALUE, U32, 0)];
        let mut data = Vec::new();
        for v in [16u32, NULL, 28, 9, 2, 5, 6, 2, 70, 80] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        Gff4::parse(&file(&[(b"ROOT", 16, root), (b"ELEM", 4, element)], &data)).expect("a GFF4 file")
    }

    fn root(file: &Gff4) -> Gff4Node<'_> {
        file.root().expect("the top struct")
    }

    /// A listed field whose slot is not -1 gives its list: the elements at the data block plus the slot's offset
    /// (0x004569AE to 0x004569BE), past the count.
    #[test]
    fn read_list_by_id_a_listed_field_gives_its_list() {
        let file = sample();
        let root = root(&file);
        assert_eq!(root.numbers(NUMBERS), [5, 6]);
        let structs = root.list(STRUCTS);
        assert_eq!(structs.len(), 2);
        assert_eq!(structs[0].int(ELEMENT_VALUE), Some(70));
        assert_eq!(structs[1].int(ELEMENT_VALUE), Some(80));
    }

    /// The list is read as the field's type (`MOVZX ESI, word ptr [EDX + 0x4]` at 0x004569AA): a U32 list's elements are
    /// 4 bytes each, little-endian; a struct list's elements are structs of the template the field names.
    #[test]
    fn read_list_by_id_the_list_takes_the_fields_type() {
        let file = sample();
        let root = root(&file);
        assert_eq!(root.list_bytes(NUMBERS, Element::U32), [5, 0, 0, 0, 6, 0, 0, 0]);
        assert!(root.list(STRUCTS).iter().all(|s| s.label() == "ELEM"));
    }

    /// An id the template does not list gives an empty list (`FindFieldById` returns null; `JZ` at 0x0045699A).
    #[test]
    fn read_list_by_id_an_unlisted_id_gives_an_empty_list() {
        let file = sample();
        let root = root(&file);
        for id in [0, 14, 99, u32::MAX] {
            assert!(root.numbers(id).is_empty());
            assert!(root.list(id).is_empty());
            assert!(root.list_bytes(id, Element::U32).is_empty());
        }
    }

    /// A listed field whose slot holds -1 gives an empty list (`CMP EAX, -0x1; JZ` at 0x004569A5).
    #[test]
    fn read_list_by_id_a_slot_holding_minus_one_gives_an_empty_list() {
        let file = sample();
        let root = root(&file);
        assert!(root.numbers(MISSING).is_empty());
        assert!(root.list_bytes(MISSING, Element::U32).is_empty());
    }

    /// The field is found by its id among the struct's others (0x00456B4B to 0x00456B5A), wherever the template lists
    /// it: each id gives its own list, and a plain field beside them is still read as itself.
    #[test]
    fn read_list_by_id_each_id_finds_its_own_field() {
        let file = sample();
        let root = root(&file);
        assert_eq!(root.numbers(NUMBERS), [5, 6]);
        assert_eq!(root.list(STRUCTS).len(), 2);
        assert!(root.numbers(MISSING).is_empty());
        assert_eq!(root.int(PLAIN), Some(9));
    }
}

#[cfg(test)]
mod gff4_list_element_byte_tests {
    //! `Gff4::BlockRef::GetListElementByte` (0x0047C940): element i of a list is the byte at 4 + i * the element type's size
    //! in the list's block, 0 where the struct has no such list or the byte lies past the block. Paragon reads the list
    //! whole ([`Gff4Node::list_bytes`]) and its callers take element i from it.
    use super::conversation_end_plot_guid_tests::{Field, file};
    use super::{Element, Gff4};

    /// A GFF4 field's flag: the field holds a list (DAOLib dao/core/Gff4.h `kList`).
    const LIST: u32 = 0x8000;
    /// The byte list's field id, the 16-bit list's, and one the root does not list.
    const BYTES: u32 = 100;
    const WORDS: u32 = 101;
    const ABSENT: u32 = 102;

    /// A file whose root holds a U8 list of `bytes` (field 100) and a U16 list of `words` (field 101). Each field's slot is
    /// the list's offset in the data; a list is its count dword, then its elements. The words' list follows the bytes'.
    fn with_lists(bytes: &[u8], words: &[u16]) -> Gff4 {
        let root: &[Field] = &[
            (BYTES, Element::U8 as u32 | (LIST << 16), 0),
            (WORDS, Element::U16 as u32 | (LIST << 16), 4),
        ];
        let bytes_at = 8u32;
        let words_at = bytes_at + 4 + bytes.len() as u32;
        let mut data = bytes_at.to_le_bytes().to_vec();
        data.extend(words_at.to_le_bytes());
        data.extend((bytes.len() as u32).to_le_bytes());
        data.extend_from_slice(bytes);
        data.extend((words.len() as u32).to_le_bytes());
        for w in words {
            data.extend(w.to_le_bytes());
        }
        Gff4::parse(&file(&[(b"ROOT", 8, root)], &data)).expect("a GFF4 file")
    }

    /// Element i as a caller takes it from the list read whole: the byte at i, 0 where the list has none.
    fn element(list: &[u8], i: usize) -> u8 {
        list.get(i).copied().unwrap_or(0)
    }

    /// A list the struct does not have (`FindChild` 0x004D9DB0 false, JZ at 0x0047C95E) reads 0 at every index
    /// (XOR AL,AL at 0x0047C990).
    #[test]
    fn get_list_element_byte_0x0047c940_a_missing_list_reads_zero() {
        let gff = with_lists(&[5, 6, 7], &[]);
        let root = gff.root().expect("the top struct");
        let absent = root.bytes(ABSENT);
        assert!(absent.is_empty());
        for i in 0..7 {
            assert_eq!(element(&absent, i), 0);
        }
    }

    /// Element i is the byte at 4 + i * size (IMUL at 0x0047C971, ADD EAX,0x4 at 0x0047C97C): the count dword is
    /// skipped, so element 0 is the first byte saved, not the count.
    #[test]
    fn get_list_element_byte_0x0047c940_skips_the_count_dword() {
        let gff = with_lists(&[5, 6, 7], &[]);
        let list = gff.root().expect("the top struct").bytes(BYTES);
        assert_eq!(list, [5, 6, 7]);
        assert_eq!(element(&list, 0), 5);
        assert_eq!(element(&list, 2), 7);
    }

    /// The stride is the list's element type's size (`GetTypeSizeFwd` 0x004DAB10 on the ref's type): a byte list's
    /// elements are consecutive bytes, and a 16-bit list's element i starts at byte 2 * i, its low byte first.
    #[test]
    fn get_list_element_byte_0x0047c940_strides_by_the_element_type_size() {
        let gff = with_lists(&[1, 2, 3, 4], &[0x0102, 0x0304]);
        let root = gff.root().expect("the top struct");
        let bytes = root.bytes(BYTES);
        for i in 0..4 {
            assert_eq!(element(&bytes, i), i as u8 + 1);
        }
        let words = root.list_bytes(WORDS, Element::U16);
        assert_eq!(words, [0x02, 0x01, 0x04, 0x03]);
        assert_eq!(element(&words, 2), 0x04);
    }

    /// A byte past the list's block reads 0 (`ReadByteChecked` 0x00479AB0: offset + 1 > block size, JA at 0x00479ABA, XOR
    /// AL,AL at 0x00479AC9), never the count or the elements of the list that follows it in the file. An empty list
    /// reads 0 at index 0.
    #[test]
    fn get_list_element_byte_0x0047c940_past_the_list_reads_zero() {
        let gff = with_lists(&[9, 8], &[0x0707, 0x0707]);
        let list = gff.root().expect("the top struct").bytes(BYTES);
        assert_eq!(list.len(), 2);
        for i in 2..7 {
            assert_eq!(element(&list, i), 0);
        }
        let empty = with_lists(&[], &[0x0707]);
        let none = empty.root().expect("the top struct").bytes(BYTES);
        assert!(none.is_empty());
        assert_eq!(element(&none, 0), 0);
    }

    /// An element in range is its stored byte unchanged, every value included: 0xFF reads 0xFF and 0 reads 0 (the
    /// byte `ReadByte` 0x0062A1A0 loads at 0x0062A1AB, returned in AL).
    #[test]
    fn get_list_element_byte_0x0047c940_returns_the_stored_byte_unchanged() {
        let gff = with_lists(&[0xFF, 0, 0x80, 0x7F], &[]);
        let list = gff.root().expect("the top struct").bytes(BYTES);
        assert_eq!(list, [0xFF, 0, 0x80, 0x7F]);
        assert_eq!(element(&list, 0), 0xFF);
        assert_eq!(element(&list, 1), 0);
    }
}

#[cfg(test)]
mod gff4_block_ref_read_dword_tests {
    //! `Gff4::BlockRef::ReadDword` (0x004DB360): the dword at a reference's own offset in its block, whole. For a generic
    //! reference that dword is its type word, the template it holds in the low half and the field flags in the high
    //! (`ResolveStruct` 0x00642D10 tests bit 30 of it). Paragon reads it in DAOLib's reader; a conversation line's cut is
    //! such a reference, and which template the line's cut resolves to shows the word that was read.
    use super::Conversation;
    use super::conversation_end_plot_guid_tests::{Field, file, text};

    /// ConversationLineCut, a line's generic reference (`PUSH 0x2fb3` at 0x007EFC37).
    const LINE_CUT: u32 = 0x2FB3;
    /// ConversationLineCutResRef, a CUTR's .cut by name (DAOLib dao/core/Conversation.h `kLineCutResRef`).
    const LINE_CUT_RES_REF: u32 = 12210;
    /// The root's list of lines (DAOLib dao/core/Conversation.h `kLineList`).
    const LINE_LIST: u32 = 12002;
    /// A GFF4 field's flags (DAOLib dao/core/Gff4.h `kList`, `kStruct`, `kReference`). `STRUCT` in a type word's high
    /// half is the word's bit 30, the one `ResolveStruct` tests (SHR EAX,0x1E at 0x00642D42).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    /// A GFF4 field's types: generic and string (DAOLib dao/core/Gff4.h `Type::Generic`, `Type::String`).
    const GENERIC: u32 = 0xFFFF;
    const STRING: u32 = 14;

    /// The templates' indices in the file [`conversation`] writes.
    const NTRY: u32 = 1;
    const CUTR: u32 = 2;
    const CUT: u32 = 3;

    /// What a line's cut refers to.
    enum Body<'a> {
        /// A CUTR's body: its name.
        Named(&'a str),
        /// A CUT's body.
        Held,
    }

    /// The file of a conversation whose lines each hold a generic reference: the four bytes given as its type word, then
    /// the offset of the body. The lines' slots follow one another, so one line's type word sits right after the line
    /// before's offset.
    fn conversation(lines: &[([u8; 4], Body)]) -> Vec<u8> {
        let root: &[Field] = &[(LINE_LIST, NTRY | ((LIST | STRUCT | REFERENCE) << 16), 0)];
        let line: &[Field] = &[(LINE_CUT, GENERIC | (REFERENCE << 16), 0)];
        let cutr: &[Field] = &[(LINE_CUT_RES_REF, STRING, 0)];
        let cut: &[Field] = &[];
        let n = lines.len() as u32;
        let lines_at = 8 + 4 * n;
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(n.to_le_bytes());
        for i in 0..n {
            data.extend((lines_at + 8 * i).to_le_bytes());
        }
        let mut bodies = Vec::new();
        let mut body_at = lines_at + 8 * n;
        for (word, body) in lines {
            let b = match body {
                Body::Named(name) => {
                    let mut b = (body_at + 4).to_le_bytes().to_vec();
                    b.extend(text(name));
                    b
                }
                Body::Held => 0u32.to_le_bytes().to_vec(),
            };
            data.extend(word);
            data.extend(body_at.to_le_bytes());
            body_at += b.len() as u32;
            bodies.extend(b);
        }
        data.extend(bodies);
        file(
            &[
                (b"ROOT", 4, root),
                (b"NTRY", 8, line),
                (b"CUTR", 4, cutr),
                (b"CUT ", 4, cut),
            ],
            &data,
        )
    }

    /// A type word as the file holds it: the template's index and the struct flag.
    fn word(template: u32) -> [u8; 4] {
        (template | (STRUCT << 16)).to_le_bytes()
    }

    /// Each line's cut as read: whether the line holds the cutscene itself (a CUT) and the .cut it names (a CUTR).
    fn cuts(bytes: &[u8]) -> Vec<(bool, String)> {
        let c = Conversation::parse(bytes).expect("a conversation");
        c.lines
            .iter()
            .map(|l| {
                let l = l.as_ref().expect("a line");
                assert!(l.cutscene);
                (l.cutscene_in_line, l.cutscene_name.clone())
            })
            .collect()
    }

    /// The dword read is the one at the reference's own offset (the block's data plus the ref's offset, MOV EAX,[EDX+ECX]
    /// at 0x004785EB): each line resolves by its own type word, not by the offset after it (the dword `ResolveStruct`
    /// looks up at offset + 4, 0x00642D1E) nor by the dword before it, the line before's.
    #[test]
    fn read_dword_0x004db360_reads_the_dword_at_the_references_own_offset() {
        let bytes = conversation(&[
            (word(CUTR), Body::Named("a")),
            (word(CUT), Body::Held),
            (word(CUTR), Body::Named("b")),
        ]);
        assert_eq!(
            cuts(&bytes),
            [
                (false, "a".to_string()),
                (true, String::new()),
                (false, "b".to_string())
            ]
        );
    }

    /// The four bytes are one little-endian dword (the 32-bit MOV at 0x004785EB): the byte at the offset is the low
    /// byte, so it names the template, and the byte at offset + 3 is the high one, holding bit 30.
    #[test]
    fn read_dword_0x004db360_reads_the_bytes_little_endian() {
        let held = conversation(&[([CUT as u8, 0, 0, 0x40], Body::Held)]);
        assert_eq!(cuts(&held), [(true, String::new())]);
        let named = conversation(&[([CUTR as u8, 0, 0, 0x40], Body::Named("c"))]);
        assert_eq!(cuts(&named), [(false, "c".to_string())]);
    }

    /// The value reaches the caller whole (MOV [ECX],EAX at 0x004DB378, nothing masked): two words that differ in one low
    /// bit, both with bit 30 set, resolve to the two templates they name.
    #[test]
    fn read_dword_0x004db360_returns_every_bit_as_stored() {
        assert_eq!(word(CUTR)[0] ^ word(CUT)[0], 1);
        assert_eq!(word(CUTR)[3], 0x40);
        let bytes = conversation(&[(word(CUT), Body::Held), (word(CUTR), Body::Named("d"))]);
        assert_eq!(cuts(&bytes), [(true, String::new()), (false, "d".to_string())]);
    }

    /// Reading stores only to the caller's out (0x004DB378): the file is as it was and a second read gives the same
    /// value (`ResolveStruct` reads twice, 0x00642D3B and 0x00642D50; its AND 0xBFFFFFFF at 0x00642D55 is on its local).
    #[test]
    fn read_dword_0x004db360_changes_nothing_it_reads() {
        let bytes = conversation(&[(word(CUT), Body::Held), (word(CUTR), Body::Named("e"))]);
        let before = bytes.clone();
        let first = cuts(&bytes);
        let second = cuts(&bytes);
        assert_eq!(bytes, before);
        assert_eq!(first, second);
        assert_eq!(first, [(true, String::new()), (false, "e".to_string())]);
    }
}

#[cfg(test)]
mod conversation_line_has_cut_tests {
    //! `Conversation::LineHasCut` (0x007EFC30): a line has a cut where its ConversationLineCut reference is not -1.
    use super::Conversation;
    use super::conversation_end_plot_guid_tests::{Field, file, text};

    /// ConversationLineCut, the line's generic field holding its cut (`PUSH 0x2fb3` at 0x007EFC37).
    const LINE_CUT: u32 = 0x2FB3;
    /// ConversationLineCutResRef, a CUTR's .cut by name (DAOLib dao/core/Conversation.h `kLineCutResRef`).
    const LINE_CUT_RES_REF: u32 = 12210;
    /// The root's list of lines (DAOLib dao/core/Conversation.h `kLineList`).
    const LINE_LIST: u32 = 12002;
    /// A GFF4 field's flags: a list, a struct, and a reference whose slot is an offset into the data (DAOLib dao/core/Gff4.h
    /// `kList`, `kStruct`, `kReference`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    /// A GFF4 field's types: a generic field, each element naming its own type (DAOLib dao/core/Gff4.h `Type::Generic`),
    /// and a string (`Type::String`).
    const GENERIC: u32 = 0xFFFF;
    const STRING: u32 = 14;
    /// What a reference holds when it refers to nothing (DAOLib dao/core/Gff4.cpp `kNull`).
    const NULL: u32 = 0xFFFF_FFFF;

    /// The templates' indices in the file [`with_cuts`] writes.
    const NTRY: u32 = 1;
    const CUTR: u32 = 2;
    const CUT: u32 = 3;

    /// A line's ConversationLineCut.
    enum Cut<'a> {
        /// The reference is -1: the field holds nothing.
        Empty,
        /// A CUTR naming a .cut.
        ByName(&'a str),
        /// A CUTR whose name is a null string.
        Unnamed,
        /// A CUT, a cutscene the line holds itself.
        Held,
    }

    /// A conversation of NPC lines, each with the cut given.
    fn with_cuts(cuts: &[Cut]) -> Conversation {
        let root: &[Field] = &[(LINE_LIST, NTRY | ((LIST | STRUCT | REFERENCE) << 16), 0)];
        let line: &[Field] = &[(LINE_CUT, GENERIC | (REFERENCE << 16), 0)];
        let cutr: &[Field] = &[(LINE_CUT_RES_REF, STRING, 0)];
        let cut: &[Field] = &[];
        let n = cuts.len() as u32;
        let lines_at = 8 + 4 * n;
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(n.to_le_bytes());
        for i in 0..n {
            data.extend((lines_at + 8 * i).to_le_bytes());
        }
        let mut bodies = Vec::new();
        let mut body_at = lines_at + 8 * n;
        for c in cuts {
            let (element, body) = match c {
                Cut::Empty => (CUTR, None),
                Cut::ByName(name) => {
                    let mut b = (body_at + 4).to_le_bytes().to_vec();
                    b.extend(text(name));
                    (CUTR, Some(b))
                }
                Cut::Unnamed => (CUTR, Some(NULL.to_le_bytes().to_vec())),
                Cut::Held => (CUT, Some(0u32.to_le_bytes().to_vec())),
            };
            data.extend((element | (STRUCT << 16)).to_le_bytes());
            match body {
                None => data.extend(NULL.to_le_bytes()),
                Some(b) => {
                    data.extend(body_at.to_le_bytes());
                    body_at += b.len() as u32;
                    bodies.extend(b);
                }
            }
        }
        data.extend(bodies);
        Conversation::parse(&file(
            &[
                (b"ROOT", 4, root),
                (b"NTRY", 8, line),
                (b"CUTR", 4, cutr),
                (b"CUT ", 4, cut),
            ],
            &data,
        ))
        .expect("a conversation")
    }

    /// Whether each line has a cut.
    fn has_cut(c: &Conversation) -> Vec<bool> {
        c.lines.iter().map(|l| l.as_ref().expect("a line").cutscene).collect()
    }

    /// A reference to a CUTR is not -1 (`CMP [EAX+8],-1`, `SETNZ` at 0x007EFC55): the line has a cut.
    #[test]
    fn line_has_cut_0x007efc30_a_cut_by_name_is_a_cut() {
        let c = with_cuts(&[Cut::ByName("390762")]);
        assert_eq!(has_cut(&c), [true]);
        let l = c.lines[0].as_ref().expect("a line");
        assert_eq!(l.cutscene_name, "390762");
        assert!(!l.cutscene_in_line);
    }

    /// A reference to a CUT, a cutscene the line holds itself, is a cut too.
    #[test]
    fn line_has_cut_0x007efc30_a_cut_held_in_the_line_is_a_cut() {
        let c = with_cuts(&[Cut::Held]);
        assert_eq!(has_cut(&c), [true]);
        assert!(c.lines[0].as_ref().expect("a line").cutscene_in_line);
    }

    /// A reference of -1 (`SETNZ` at 0x007EFC59 gives 0): the line has no cut.
    #[test]
    fn line_has_cut_0x007efc30_an_empty_cut_field_is_no_cut() {
        let c = with_cuts(&[Cut::Empty]);
        assert_eq!(has_cut(&c), [false]);
        assert_eq!(c.lines[0].as_ref().expect("a line").cutscene_name, "");
    }

    /// Only the reference is tested (0x007EFC55 reads the value ref's +8 and nothing it refers to): a CUTR naming no .cut
    /// is still a cut.
    #[test]
    fn line_has_cut_0x007efc30_only_the_reference_is_tested() {
        let c = with_cuts(&[Cut::Unnamed]);
        assert_eq!(has_cut(&c), [true]);
        assert_eq!(c.lines[0].as_ref().expect("a line").cutscene_name, "");
    }

    /// The answer is the line's own field (GetLine 0x0068D840 at 0x007EFC47, then the field on that line's struct): a line
    /// between two with cuts has none, and one after a line with none has its own.
    #[test]
    fn line_has_cut_0x007efc30_each_line_answers_for_its_own_cut() {
        let c = with_cuts(&[Cut::Empty, Cut::ByName("a"), Cut::Empty, Cut::Held]);
        assert_eq!(has_cut(&c), [false, true, false, true]);
    }
}

#[cfg(test)]
mod conversation_is_line_skip_tests {
    //! `Conversation::IsLineSkip` (0x007EFC70): a line is skipped where its ConversationLineSkip byte is not 0.
    use super::Conversation;
    use super::conversation_end_plot_guid_tests::{Field, file};

    /// ConversationLineSkip, the line's byte saying it is skipped (`PUSH 0x2fb6` at 0x007EFC8A).
    const LINE_SKIP: u32 = 0x2FB6;
    /// The root's list of lines (DAOLib dao/core/Conversation.h `kLineList`).
    const LINE_LIST: u32 = 12002;
    /// A GFF4 field's flags: a list, a struct, and a reference whose slot is an offset into the data (DAOLib dao/core/Gff4.h
    /// `kList`, `kStruct`, `kReference`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    /// A GFF4 field's type: an unsigned byte (DAOLib dao/core/Gff4.h `Type::U8`).
    const U8: u32 = 0;
    /// The line template's index in the file [`with_skips`] writes.
    const NTRY: u32 = 1;

    /// A conversation of NPC lines, each holding the skip byte given; `None` gives a line template without the field.
    fn with_skips(skips: Option<&[u8]>) -> Conversation {
        let root: &[Field] = &[(LINE_LIST, NTRY | ((LIST | STRUCT | REFERENCE) << 16), 0)];
        let with_field: &[Field] = &[(LINE_SKIP, U8, 0)];
        let line: &[Field] = if skips.is_some() { with_field } else { &[] };
        let bytes = skips.unwrap_or(&[0]);
        let n = bytes.len() as u32;
        let lines_at = 8 + 4 * n;
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(n.to_le_bytes());
        for i in 0..n {
            data.extend((lines_at + 4 * i).to_le_bytes());
        }
        for b in bytes {
            data.extend([*b, 0, 0, 0]);
        }
        Conversation::parse(&file(&[(b"ROOT", 4, root), (b"NTRY", 4, line)], &data)).expect("a conversation")
    }

    /// Whether each line is skipped.
    fn skipped(c: &Conversation) -> Vec<bool> {
        c.lines.iter().map(|l| l.as_ref().expect("a line").skip).collect()
    }

    /// Any byte but 0 is a skip (`NEG AL`, `SBB`, `NEG` at 0x007EFCAF-0x007EFCB4 make it 1).
    #[test]
    fn is_line_skip_0x007efc70_a_nonzero_byte_is_a_skip() {
        assert_eq!(skipped(&with_skips(Some(&[1, 2, 0xFF]))), [true, true, true]);
    }

    /// A byte of 0 is no skip.
    #[test]
    fn is_line_skip_0x007efc70_a_zero_byte_is_no_skip() {
        assert_eq!(skipped(&with_skips(Some(&[0]))), [false]);
    }

    /// A line without the field is no skip: the byte read into starts at 0 (0x007EFC7E) and is left so.
    #[test]
    fn is_line_skip_0x007efc70_a_line_without_the_field_is_no_skip() {
        assert_eq!(skipped(&with_skips(None)), [false]);
    }

    /// The answer is the line's own byte (GetLine 0x0068D840 at 0x007EFC83, then the field on that line's struct).
    #[test]
    fn is_line_skip_0x007efc70_each_line_answers_for_its_own_byte() {
        assert_eq!(skipped(&with_skips(Some(&[0, 1, 0, 3]))), [false, true, false, true]);
    }
}

#[cfg(test)]
mod conversation_get_line_active_count_tests {
    //! `Conversation::GetLineActiveCount` (0x007EFE90): a line's switches are the entries of its ConversationLineActive list,
    //! none where it has no list.
    use super::Conversation;
    use super::conversation_end_plot_guid_tests::{Field, file};

    /// ConversationLineActive, the line's list of switches (`PUSH 0x30d4` at 0x007EFEA5).
    const LINE_ACTIVE: u32 = 0x30D4;
    /// A switch's value, when it acts (DAOLib dao/core/Conversation.h `kSwitchValue`).
    const SWITCH_VALUE: u32 = 12103;
    /// The root's list of lines (DAOLib dao/core/Conversation.h `kLineList`).
    const LINE_LIST: u32 = 12002;
    /// A GFF4 field's flags: a list, a struct, and a reference whose slot is an offset into the data (DAOLib dao/core/Gff4.h
    /// `kList`, `kStruct`, `kReference`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    /// A GFF4 field's type: a signed 32-bit number (DAOLib dao/core/Gff4.h `Type::S32`).
    const S32: u32 = 5;
    /// The templates' indices in the file [`with_switches`] writes.
    const NTRY: u32 = 1;
    const SWCH: u32 = 2;

    /// A conversation of NPC lines, each with a ConversationLineActive list of the switch values given; `None` gives a line
    /// template without the field.
    fn with_switches(lines: Option<Vec<Vec<i32>>>) -> Conversation {
        let root: &[Field] = &[(LINE_LIST, NTRY | ((LIST | STRUCT | REFERENCE) << 16), 0)];
        let with_field: &[Field] = &[(LINE_ACTIVE, SWCH | ((LIST | STRUCT) << 16), 0)];
        let line: &[Field] = if lines.is_some() { with_field } else { &[] };
        let switch: &[Field] = &[(SWITCH_VALUE, S32, 0)];
        let lists = lines.unwrap_or_else(|| vec![vec![]]);
        let n = lists.len() as u32;
        let lines_at = 8 + 4 * n;
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(n.to_le_bytes());
        for i in 0..n {
            data.extend((lines_at + 4 * i).to_le_bytes());
        }
        let mut list_at = lines_at + 4 * n;
        let mut bodies = Vec::new();
        for values in &lists {
            data.extend(list_at.to_le_bytes());
            bodies.extend((values.len() as u32).to_le_bytes());
            for v in values.iter() {
                bodies.extend(v.to_le_bytes());
            }
            list_at += 4 + 4 * values.len() as u32;
        }
        data.extend(bodies);
        Conversation::parse(&file(
            &[(b"ROOT", 4, root), (b"NTRY", 4, line), (b"SWCH", 4, switch)],
            &data,
        ))
        .expect("a conversation")
    }

    /// How many switches each line has.
    fn counts(c: &Conversation) -> Vec<usize> {
        c.lines
            .iter()
            .map(|l| l.as_ref().expect("a line").switches.len())
            .collect()
    }

    /// The count is the list's leading dword (`MOV EAX,[EAX]` at 0x007EFED3): one switch for each entry.
    #[test]
    fn get_line_active_count_0x007efe90_is_the_lists_entries() {
        let c = with_switches(Some(vec![vec![1, 2, 4]]));
        assert_eq!(counts(&c), [3]);
        let values: Vec<i32> = c.lines[0]
            .as_ref()
            .expect("a line")
            .switches
            .iter()
            .map(|s| s.1)
            .collect();
        assert_eq!(values, [1, 2, 4]);
    }

    /// A line without the list counts none: ReadList leaves the pointer null and 0x007EFEDB returns 0.
    #[test]
    fn get_line_active_count_0x007efe90_a_line_without_the_list_has_none() {
        assert_eq!(counts(&with_switches(None)), [0]);
    }

    /// A list of no entries counts none.
    #[test]
    fn get_line_active_count_0x007efe90_an_empty_list_has_none() {
        assert_eq!(counts(&with_switches(Some(vec![vec![]]))), [0]);
    }

    /// Each line counts its own list (GetLine 0x0068D840 at 0x007EFE9E, then the field on that line's struct).
    #[test]
    fn get_line_active_count_0x007efe90_each_line_counts_its_own_list() {
        let c = with_switches(Some(vec![vec![1], vec![], vec![3, 4], vec![2]]));
        assert_eq!(counts(&c), [1, 0, 2, 1]);
    }
}

#[cfg(test)]
mod conversation_get_line_active_key_tag_tests {
    //! `Conversation::GetLineActiveKeyTag` (0x007EFEF0): a line's switch `index` acts on the tag of entry `index` of its
    //! ConversationLineActive list.
    use super::Conversation;
    use super::conversation_end_plot_guid_tests::{Field, file, text};

    /// ConversationLineActive, the line's list of switches (`PUSH 0x30d4` at 0x007EFF0D).
    const LINE_ACTIVE: u32 = 0x30D4;
    /// A switch's tag, the object it acts on (`PUSH 0x2f46` at 0x007EFF45).
    const SWITCH_TAG: u32 = 0x2F46;
    /// A switch's value, when it acts (DAOLib dao/core/Conversation.h `kSwitchValue`).
    const SWITCH_VALUE: u32 = 12103;
    /// The root's list of lines (DAOLib dao/core/Conversation.h `kLineList`).
    const LINE_LIST: u32 = 12002;
    /// A GFF4 field's flags: a list, a struct, and a reference whose slot is an offset into the data (DAOLib dao/core/Gff4.h
    /// `kList`, `kStruct`, `kReference`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    /// A GFF4 field's types: a signed 32-bit number and a string, its slot an offset into the data (DAOLib dao/core/Gff4.h
    /// `Type::S32`, `Type::String`).
    const S32: u32 = 5;
    const STRING: u32 = 14;
    /// The templates' indices in the file [`with_tags`] writes.
    const NTRY: u32 = 1;
    const SWCH: u32 = 2;

    /// A conversation of NPC lines, each with a ConversationLineActive list of (tag, value) switches. With `tagged` false
    /// the switch template has no tag field, and the tags given are not written.
    fn with_tags(lines: &[Vec<(&str, i32)>], tagged: bool) -> Conversation {
        let root: &[Field] = &[(LINE_LIST, NTRY | ((LIST | STRUCT | REFERENCE) << 16), 0)];
        let line: &[Field] = &[(LINE_ACTIVE, SWCH | ((LIST | STRUCT) << 16), 0)];
        let both: &[Field] = &[(SWITCH_TAG, STRING, 0), (SWITCH_VALUE, S32, 4)];
        let value_only: &[Field] = &[(SWITCH_VALUE, S32, 4)];
        let switch = if tagged { both } else { value_only };
        let n = lines.len() as u32;
        let lines_at = 8 + 4 * n;
        let lists_at = lines_at + 4 * n;
        let mut strings_at = lists_at + lines.iter().map(|l| 4 + 8 * l.len() as u32).sum::<u32>();
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(n.to_le_bytes());
        for i in 0..n {
            data.extend((lines_at + 4 * i).to_le_bytes());
        }
        let mut list_at = lists_at;
        for l in lines {
            data.extend(list_at.to_le_bytes());
            list_at += 4 + 8 * l.len() as u32;
        }
        let mut strings = Vec::new();
        for l in lines {
            data.extend((l.len() as u32).to_le_bytes());
            for (tag, value) in l {
                let t = text(tag);
                data.extend(strings_at.to_le_bytes());
                strings_at += t.len() as u32;
                strings.extend(t);
                data.extend(value.to_le_bytes());
            }
        }
        data.extend(strings);
        Conversation::parse(&file(
            &[(b"ROOT", 4, root), (b"NTRY", 4, line), (b"SWCH", 8, switch)],
            &data,
        ))
        .expect("a conversation")
    }

    /// Each line's switches, tag and value.
    fn switches(c: &Conversation) -> Vec<Vec<(String, i32)>> {
        c.lines
            .iter()
            .map(|l| l.as_ref().expect("a line").switches.clone())
            .collect()
    }

    /// The entry's 0x2F46 string is its tag (ReadStringPtr at 0x007EFF67 on GetStructElement's entry).
    #[test]
    fn get_line_active_key_tag_0x007efef0_is_the_entrys_tag() {
        let c = with_tags(&[vec![("gate", 1)]], true);
        assert_eq!(switches(&c), [vec![("gate".to_string(), 1)]]);
    }

    /// An entry without the tag field has the empty string (the out pointer starts at 0x00ADEF14, 0x007EFEFE).
    #[test]
    fn get_line_active_key_tag_0x007efef0_an_entry_without_a_tag_has_the_empty_tag() {
        let c = with_tags(&[vec![("gate", 1), ("door", 3)]], false);
        assert_eq!(switches(&c), [vec![(String::new(), 1), (String::new(), 3)]]);
    }

    /// An entry whose tag slot holds -1 has the empty string too (ReadStringPtrAt 0x00456140: `CMP EAX,-0x1` at 0x0045614B
    /// gives 0x00ADEF14), and is still an entry with its value.
    #[test]
    fn get_line_active_key_tag_0x007efef0_a_tag_reference_of_minus_one_is_the_empty_tag() {
        let root: &[Field] = &[(LINE_LIST, NTRY | ((LIST | STRUCT | REFERENCE) << 16), 0)];
        let line: &[Field] = &[(LINE_ACTIVE, SWCH | ((LIST | STRUCT) << 16), 0)];
        let switch: &[Field] = &[(SWITCH_TAG, STRING, 0), (SWITCH_VALUE, S32, 4)];
        // The root's list at 4 (one line, its struct at 12), the line's list at 16 (one switch: tag slot, value).
        let words: [u32; 7] = [4, 1, 12, 16, 1, u32::MAX, 2];
        let data: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let c = Conversation::parse(&file(
            &[(b"ROOT", 4, root), (b"NTRY", 4, line), (b"SWCH", 8, switch)],
            &data,
        ))
        .expect("a conversation");
        assert_eq!(switches(&c), [vec![(String::new(), 2)]]);
    }

    /// Tag `index` is entry `index`'s (GetStructElement at 0x007EFF40), so it goes with that entry's value.
    #[test]
    fn get_line_active_key_tag_0x007efef0_each_entry_has_its_own_tag() {
        let c = with_tags(&[vec![("a", 1), ("b", 2), ("c", 4)]], true);
        assert_eq!(
            switches(&c),
            [vec![("a".to_string(), 1), ("b".to_string(), 2), ("c".to_string(), 4)]]
        );
    }

    /// Each line's tags are its own list's (GetLine 0x0068D840 at 0x007EFF06).
    #[test]
    fn get_line_active_key_tag_0x007efef0_each_line_has_its_own_tags() {
        let c = with_tags(&[vec![("a", 1)], vec![], vec![("b", 3)]], true);
        assert_eq!(
            switches(&c),
            [vec![("a".to_string(), 1)], vec![], vec![("b".to_string(), 3)]]
        );
    }
}

#[cfg(test)]
mod conversation_get_line_speaker_tag_tests {
    //! `Conversation::GetLineSpeakerTag` (0x007F03D0): a line's speaker tag is its field 0x2FAA string as written, the
    //! empty string where it has none.
    use super::Conversation;
    use super::conversation_end_plot_guid_tests::{Field, file, text};

    /// A line's speaker tag (`PUSH 0x2faa` at 0x007F03F0).
    const SPEAKER: u32 = 0x2FAA;
    /// The root's list of lines (DAOLib dao/core/Conversation.h `kLineList`).
    const LINE_LIST: u32 = 12002;
    /// A GFF4 field's flags: a list, a struct, and a reference whose slot is an offset into the data (DAOLib dao/core/Gff4.h
    /// `kList`, `kStruct`, `kReference`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    /// A GFF4 field's type: a string, its slot an offset into the data (DAOLib dao/core/Gff4.h `Type::String`).
    const STRING: u32 = 14;
    /// The line template's index in the files these tests write.
    const NTRY: u32 = 1;

    /// A conversation of lines whose speaker slots hold the given offsets into the data, followed by `strings`; with
    /// `field` false the line template has no speaker field.
    fn with_slots(slots: &[u32], strings: &[u8], field: bool) -> Conversation {
        let root: &[Field] = &[(LINE_LIST, NTRY | ((LIST | STRUCT | REFERENCE) << 16), 0)];
        let with_speaker: &[Field] = &[(SPEAKER, STRING, 0)];
        let line: &[Field] = if field { with_speaker } else { &[] };
        let n = slots.len() as u32;
        let lines_at = 8 + 4 * n;
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(n.to_le_bytes());
        for i in 0..n {
            data.extend((lines_at + 4 * i).to_le_bytes());
        }
        for s in slots {
            data.extend(s.to_le_bytes());
        }
        data.extend(strings);
        Conversation::parse(&file(&[(b"ROOT", 4, root), (b"NTRY", 4, line)], &data)).expect("a conversation")
    }

    /// A conversation of lines with the given speaker tags.
    fn with_speakers(tags: &[&str]) -> Conversation {
        let n = tags.len() as u32;
        let mut at = 8 + 8 * n;
        let mut slots = Vec::new();
        let mut strings = Vec::new();
        for tag in tags {
            let t = text(tag);
            slots.push(at);
            at += t.len() as u32;
            strings.extend(t);
        }
        with_slots(&slots, &strings, true)
    }

    /// Each line's speaker tag.
    fn speakers(c: &Conversation) -> Vec<String> {
        c.lines
            .iter()
            .map(|l| l.as_ref().expect("a line").speaker.clone())
            .collect()
    }

    /// The tag is the field's string as written (ReadStringPtr 0x00456370 at 0x007F0410): nothing resolved, case kept.
    #[test]
    fn get_line_speaker_tag_0x007f03d0_is_the_fields_string_as_written() {
        let c = with_speakers(&["OWNER", "PLAYER", "Guard_01"]);
        assert_eq!(speakers(&c), ["OWNER", "PLAYER", "Guard_01"]);
    }

    /// A line without the field has the empty tag (the out pointer starts at 0x00ADEF14, 0x007F03E1).
    #[test]
    fn get_line_speaker_tag_0x007f03d0_a_line_without_the_field_has_the_empty_tag() {
        let c = with_slots(&[0, 0], &[], false);
        assert_eq!(speakers(&c), ["", ""]);
    }

    /// A reference of -1 is the empty tag (ReadStringPtrAt 0x00456140: `CMP EAX,-0x1` at 0x0045614B gives 0x00ADEF14).
    #[test]
    fn get_line_speaker_tag_0x007f03d0_a_reference_of_minus_one_is_the_empty_tag() {
        let c = with_slots(&[u32::MAX], &[], true);
        assert_eq!(speakers(&c), [""]);
    }

    /// Each line has its own tag (GetLine 0x0068D840 at 0x007F03E9 on the line's index).
    #[test]
    fn get_line_speaker_tag_0x007f03d0_each_line_has_its_own_tag() {
        let c = with_speakers(&["a", "", "b"]);
        assert_eq!(speakers(&c), ["a", "", "b"]);
    }
}

#[cfg(test)]
mod conversation_get_line_active_value_tag_tests {
    //! `Conversation::GetLineActiveValueTag` (0x007EFF80): a line's switch `index` has as its value the dword of field 0x2F47
    //! of entry `index` of its ConversationLineActive list, 0 where the entry has no such field.
    use super::Conversation;
    use super::conversation_end_plot_guid_tests::{Field, file, text};

    /// ConversationLineActive, the line's list of switches (`PUSH 0x30d4` at 0x007EFF9D).
    const LINE_ACTIVE: u32 = 0x30D4;
    /// A switch's tag (DAOLib dao/core/Conversation.h `kSwitchTag`, `PUSH 0x2f46` at 0x007EFF45).
    const SWITCH_TAG: u32 = 0x2F46;
    /// A switch's value, when it acts (`PUSH 0x2f47` at 0x007EFFD5).
    const SWITCH_VALUE: u32 = 0x2F47;
    /// The root's list of lines (DAOLib dao/core/Conversation.h `kLineList`).
    const LINE_LIST: u32 = 12002;
    /// A GFF4 field's flags: a list, a struct, and a reference whose slot is an offset into the data (DAOLib dao/core/Gff4.h
    /// `kList`, `kStruct`, `kReference`).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    /// A GFF4 field's types: a signed 32-bit number and a string (DAOLib dao/core/Gff4.h `Type::S32`, `Type::String`).
    const S32: u32 = 5;
    const STRING: u32 = 14;
    /// The templates' indices in the file [`with_values`] writes.
    const NTRY: u32 = 1;
    const SWCH: u32 = 2;

    /// A conversation of NPC lines, each with a ConversationLineActive list of (tag, value) switches. With `valued` false
    /// the switch template has no value field: FindFieldById (0x004D5230 at 0x007EFFEA) finds none for 0x2F47, and
    /// ReadDword with no field (0x004E433A) answers the 0 the out dword starts at (0x007EFF8E), whatever the entry's data
    /// holds.
    fn with_values(lines: &[Vec<(&str, i32)>], valued: bool) -> Conversation {
        let root: &[Field] = &[(LINE_LIST, NTRY | ((LIST | STRUCT | REFERENCE) << 16), 0)];
        let line: &[Field] = &[(LINE_ACTIVE, SWCH | ((LIST | STRUCT) << 16), 0)];
        let both: &[Field] = &[(SWITCH_TAG, STRING, 0), (SWITCH_VALUE, S32, 4)];
        let tag_only: &[Field] = &[(SWITCH_TAG, STRING, 0)];
        let switch = if valued { both } else { tag_only };
        let n = lines.len() as u32;
        let lines_at = 8 + 4 * n;
        let lists_at = lines_at + 4 * n;
        let mut strings_at = lists_at + lines.iter().map(|l| 4 + 8 * l.len() as u32).sum::<u32>();
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(n.to_le_bytes());
        for i in 0..n {
            data.extend((lines_at + 4 * i).to_le_bytes());
        }
        let mut list_at = lists_at;
        for l in lines {
            data.extend(list_at.to_le_bytes());
            list_at += 4 + 8 * l.len() as u32;
        }
        let mut strings = Vec::new();
        for l in lines {
            data.extend((l.len() as u32).to_le_bytes());
            for (tag, value) in l {
                let t = text(tag);
                data.extend(strings_at.to_le_bytes());
                strings_at += t.len() as u32;
                strings.extend(t);
                data.extend(value.to_le_bytes());
            }
        }
        data.extend(strings);
        Conversation::parse(&file(
            &[(b"ROOT", 4, root), (b"NTRY", 4, line), (b"SWCH", 8, switch)],
            &data,
        ))
        .expect("a conversation")
    }

    /// Each line's switch values, in its list's order.
    fn values(c: &Conversation) -> Vec<Vec<i32>> {
        c.lines
            .iter()
            .map(|l| l.as_ref().expect("a line").switches.iter().map(|s| s.1).collect())
            .collect()
    }

    /// The value is the entry's 0x2F47 dword (ReadDword 0x004E4300 at 0x007EFFF7 on GetStructElement's entry).
    #[test]
    fn get_line_active_value_tag_0x007eff80_is_the_entrys_dword() {
        let c = with_values(&[vec![("gate", 3)]], true);
        assert_eq!(values(&c), [vec![3]]);
    }

    /// The whole dword is the value: ReadDwordAt (0x004EBCF0) reads 32 bits and EAX is returned untouched (0x007F0000), so
    /// a value past 16 bits or a negative one is kept as it is.
    #[test]
    fn get_line_active_value_tag_0x007eff80_is_the_whole_dword() {
        let c = with_values(&[vec![("a", 0x0001_0001), ("b", -1)]], true);
        assert_eq!(values(&c), [vec![0x0001_0001, -1]]);
    }

    /// An entry without the value field has 0 (the out dword zeroed at 0x007EFF8E, returned by ReadDword with no field at
    /// 0x004E433A): no switch of it acts.
    #[test]
    fn get_line_active_value_tag_0x007eff80_an_entry_without_the_field_has_0() {
        let c = with_values(&[vec![("gate", 1), ("door", 4)]], false);
        assert!(values(&c).iter().flatten().all(|&v| v == 0), "{:?}", values(&c));
    }

    /// Value `index` is entry `index`'s (GetStructElement 0x004D5470 at 0x007EFFD0) and each line's are its own list's
    /// (GetLine 0x0068D840 at 0x007EFF96).
    #[test]
    fn get_line_active_value_tag_0x007eff80_each_entry_and_line_has_its_own_values() {
        let c = with_values(&[vec![("a", 1), ("b", 2), ("c", 4)], vec![], vec![("d", 3)]], true);
        assert_eq!(values(&c), [vec![1, 2, 4], vec![], vec![3]]);
    }
}

#[cfg(test)]
mod conversation_end_plot_guid_tests {
    //! `ConversationFile::EndPlotGuid` (0x007EEF90): the end action's plot, read from the root's ConversationEnd struct.
    use super::Conversation;

    /// ConversationEnd, the root's struct holding the end action (`PUSH 0x2ee3` at 0x007EEF9D).
    const CONVERSATION_END: u32 = 0x2EE3;
    /// The plot's GUID in an action struct (`PUSH 0x300c` at 0x007EEFCD).
    const PLOT_GUID: u32 = 0x300C;
    /// The plot's flag in an action struct (DAOLib dao/core/Conversation.h `kPlotFlag`).
    const PLOT_FLAG: u32 = 12301;
    /// A GFF4 field's type flag: the field holds a struct (DAOLib dao/core/Gff4.h `kStruct`).
    const STRUCT: u32 = 0x4000;
    /// A GFF4 field's types: a string, its slot an offset into the data (DAOLib dao/core/Gff4.h `Type::String`), and a
    /// signed 32-bit number (`Type::S32`).
    const STRING: u32 = 14;
    const S32: u32 = 5;

    pub(super) type Field = (u32, u32, u32);

    /// A conversation file (a CONV GFF4): the header, each template (label, size, fields as (id, type | flags << 16,
    /// offset)), then the data block, the root struct at its start.
    pub(super) fn file(templates: &[(&[u8; 4], u32, &[Field])], data: &[u8]) -> Vec<u8> {
        let mut b = b"GFF V4.0PC  CONVV0.2".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(*label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in list.iter() {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(data);
        b
    }

    /// A string as the data block holds it: its length in characters, then UTF-16.
    pub(super) fn text(s: &str) -> Vec<u8> {
        let chars: Vec<u16> = s.encode_utf16().collect();
        let mut b = (chars.len() as u32).to_le_bytes().to_vec();
        for c in chars {
            b.extend_from_slice(&c.to_le_bytes());
        }
        b
    }

    /// The root holds a ConversationEnd struct inline at its start, and the end struct holds the plot GUID, its slot pointing
    /// just past it.
    #[test]
    fn end_plot_guid_0x007eef90_the_end_structs_plot_guid_is_the_end_plot() {
        let root: &[Field] = &[(CONVERSATION_END, 1 | (STRUCT << 16), 0)];
        let end: &[Field] = &[(PLOT_GUID, STRING, 0)];
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(text("plt_den200_end"));
        let c = Conversation::parse(&file(&[(b"ROOT", 4, root), (b"END ", 4, end)], &data)).expect("a conversation");
        assert_eq!(c.end.plot, "plt_den200_end");
    }

    /// 0x007EEFCB: with no ConversationEnd struct at the root, the plot is the empty string (0x007EF001, 0x00ADEF14).
    #[test]
    fn end_plot_guid_0x007eef90_no_end_struct_gives_an_empty_plot() {
        let none: &[Field] = &[];
        let c = Conversation::parse(&file(&[(b"ROOT", 4, none)], &[0; 4])).expect("a conversation");
        assert_eq!(c.end.plot, "");
    }

    /// 0x007EEFDB: an end struct with no plot GUID field reads as the default, the empty string at 0x00ADEF14; the struct is
    /// still read (its flag is there).
    #[test]
    fn end_plot_guid_0x007eef90_an_end_struct_without_the_field_gives_an_empty_plot() {
        let root: &[Field] = &[(CONVERSATION_END, 1 | (STRUCT << 16), 0)];
        let end: &[Field] = &[(PLOT_FLAG, S32, 0)];
        let c = Conversation::parse(&file(&[(b"ROOT", 4, root), (b"END ", 4, end)], &4i32.to_le_bytes()))
            .expect("a conversation");
        assert_eq!(c.end.plot, "");
        assert_eq!(c.end.flag, 4);
    }

    /// The GUID is looked up in the end struct only (0x007EEFD7 reads from the struct GetStructField gave): a plot GUID field
    /// on the root itself, with no ConversationEnd struct, is not the end plot.
    #[test]
    fn end_plot_guid_0x007eef90_a_plot_guid_on_the_root_is_not_the_end_plot() {
        let root: &[Field] = &[(PLOT_GUID, STRING, 0)];
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(text("plt_root"));
        let c = Conversation::parse(&file(&[(b"ROOT", 4, root)], &data)).expect("a conversation");
        assert_eq!(c.end.plot, "");
    }

    /// The script in an action struct (`PUSH 0x300f` at 0x007EF04D, ConversationFile::EndScript 0x007EF010).
    const SCRIPT: u32 = 0x300F;

    /// EndScript (0x007EF04D-0x007EF078): the end struct's script string is the end action's script.
    #[test]
    fn end_script_0x007ef010_the_end_structs_script_is_the_end_script() {
        let root: &[Field] = &[(CONVERSATION_END, 1 | (STRUCT << 16), 0)];
        let end: &[Field] = &[(SCRIPT, STRING, 0)];
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(text("den200_end"));
        let c = Conversation::parse(&file(&[(b"ROOT", 4, root), (b"END ", 4, end)], &data)).expect("a conversation");
        assert_eq!(c.end.script, "den200_end");
    }

    /// EndScript 0x007EF04B: with no ConversationEnd struct the script is the empty string (0x007EF081, 0x00ADEF14).
    #[test]
    fn end_script_0x007ef010_no_end_struct_gives_no_script() {
        let none: &[Field] = &[];
        let c = Conversation::parse(&file(&[(b"ROOT", 4, none)], &[0; 4])).expect("a conversation");
        assert_eq!(c.end.script, "");
    }

    /// EndScript 0x007EF05B: an end struct without the script field gives no script (the exe's null default); the struct
    /// is still read (its flag is there).
    #[test]
    fn end_script_0x007ef010_an_end_struct_without_the_field_gives_no_script() {
        let root: &[Field] = &[(CONVERSATION_END, 1 | (STRUCT << 16), 0)];
        let end: &[Field] = &[(PLOT_FLAG, S32, 0)];
        let c = Conversation::parse(&file(&[(b"ROOT", 4, root), (b"END ", 4, end)], &4i32.to_le_bytes()))
            .expect("a conversation");
        assert_eq!(c.end.script, "");
        assert_eq!(c.end.flag, 4);
    }

    /// EndScript 0x007EF074 reads through the struct GetStructField gave: a script field on the root itself is not the end
    /// script.
    #[test]
    fn end_script_0x007ef010_a_script_on_the_root_is_not_the_end_script() {
        let root: &[Field] = &[(SCRIPT, STRING, 0)];
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(text("root_script"));
        let c = Conversation::parse(&file(&[(b"ROOT", 4, root)], &data)).expect("a conversation");
        assert_eq!(c.end.script, "");
    }

    /// The end plot flag in an action struct (`PUSH 0x300d` at 0x007EF1CD, ConversationFile::EndPlotFlag 0x007EF190).
    const END_PLOT_FLAG: u32 = 0x300D;

    /// A conversation whose root holds a ConversationEnd struct with the plot flag set to `flag`.
    fn with_end_flag(flag: i32) -> Conversation {
        let root: &[Field] = &[(CONVERSATION_END, 1 | (STRUCT << 16), 0)];
        let end: &[Field] = &[(END_PLOT_FLAG, S32, 0)];
        Conversation::parse(&file(&[(b"ROOT", 4, root), (b"END ", 4, end)], &flag.to_le_bytes()))
            .expect("a conversation")
    }

    /// EndPlotFlag 0x007EF1CD-0x007EF1F8: the end struct's 0x300D field, read as a dword, is the end action's flag.
    #[test]
    fn end_plot_flag_0x007ef190_the_end_structs_flag_is_the_end_flag() {
        assert_eq!(with_end_flag(7).end.flag, 7);
    }

    /// EndPlotFlag 0x007EF1CB: with no ConversationEnd struct at the root the flag is 0 (0x007EF201).
    #[test]
    fn end_plot_flag_0x007ef190_no_end_struct_gives_flag_zero() {
        let none: &[Field] = &[];
        let c = Conversation::parse(&file(&[(b"ROOT", 4, none)], &[0; 4])).expect("a conversation");
        assert_eq!(c.end.flag, 0);
    }

    /// EndPlotFlag 0x007EF1DB: an end struct without the flag field reads the default, 0; the struct is still read (its
    /// script is there).
    #[test]
    fn end_plot_flag_0x007ef190_an_end_struct_without_the_field_gives_flag_zero() {
        let root: &[Field] = &[(CONVERSATION_END, 1 | (STRUCT << 16), 0)];
        let end: &[Field] = &[(SCRIPT, STRING, 0)];
        let mut data = 4u32.to_le_bytes().to_vec();
        data.extend(text("den200_end"));
        let c = Conversation::parse(&file(&[(b"ROOT", 4, root), (b"END ", 4, end)], &data)).expect("a conversation");
        assert_eq!(c.end.script, "den200_end");
        assert_eq!(c.end.flag, 0);
    }

    /// EndPlotFlag 0x007EF1D2 looks the flag up in the struct GetStructField gave (0x007EF1C1): a flag field on the root
    /// itself, with no ConversationEnd struct, is not the end flag.
    #[test]
    fn end_plot_flag_0x007ef190_a_flag_on_the_root_is_not_the_end_flag() {
        let root: &[Field] = &[(END_PLOT_FLAG, S32, 0)];
        let c = Conversation::parse(&file(&[(b"ROOT", 4, root)], &9i32.to_le_bytes())).expect("a conversation");
        assert_eq!(c.end.flag, 0);
    }

    /// EndPlotFlag 0x007EF1F8-0x007EF200: ReadDword's whole 32-bit value is returned, so a flag past 16 bits is kept.
    #[test]
    fn end_plot_flag_0x007ef190_the_whole_dword_is_kept() {
        assert_eq!(with_end_flag(0x0001_0005).end.flag, 0x0001_0005);
    }

    /// The end plot test in an action struct (`PUSH 0x300e` at 0x007EF24D, ConversationFile::EndPlotTest 0x007EF210).
    const END_PLOT_TEST: u32 = 0x300E;
    /// A GFF4 field's type: an unsigned byte (DAOLib dao/core/Gff4.h `Type::U8`), what ReadByte (0x004EBFC0) reads.
    const U8: u32 = 0;

    /// A conversation whose root holds a ConversationEnd struct with the plot test set to `test`.
    fn with_end_test(test: u8) -> Conversation {
        let root: &[Field] = &[(CONVERSATION_END, 1 | (STRUCT << 16), 0)];
        let end: &[Field] = &[(END_PLOT_TEST, U8, 0)];
        Conversation::parse(&file(&[(b"ROOT", 4, root), (b"END ", 4, end)], &[test, 0, 0, 0])).expect("a conversation")
    }

    /// EndPlotTest 0x007EF24D-0x007EF276: the end struct's 0x300E byte is the end action's test; 1 is true.
    #[test]
    fn end_plot_test_0x007ef210_the_end_structs_byte_is_the_end_test() {
        assert_eq!(with_end_test(1).end.test, 1);
    }

    /// EndPlotTest 0x007EF276: a 0 byte in the end struct is returned as it is, so the flag is to be cleared.
    #[test]
    fn end_plot_test_0x007ef210_a_zero_byte_gives_false() {
        assert_eq!(with_end_test(0).end.test, 0);
    }

    /// EndPlotTest 0x007EF24B: with no ConversationEnd struct at the root the test is true (MOV AL,1 at 0x007EF27F).
    #[test]
    fn end_plot_test_0x007ef210_no_end_struct_gives_true() {
        let none: &[Field] = &[];
        let c = Conversation::parse(&file(&[(b"ROOT", 4, none)], &[0; 4])).expect("a conversation");
        assert_eq!(c.end.test, 1);
    }

    /// EndPlotTest 0x007EF25B: an end struct without the test field reads ReadByte's default, 1, so true; the struct is
    /// still read (its flag is there).
    #[test]
    fn end_plot_test_0x007ef210_an_end_struct_without_the_field_gives_true() {
        let c = with_end_flag(4);
        assert_eq!(c.end.test, 1);
        assert_eq!(c.end.flag, 4);
    }

    /// EndPlotTest 0x007EF272 reads through the struct GetStructField gave (0x007EF241): a 0 test field on the root itself,
    /// with no ConversationEnd struct, leaves the test true.
    #[test]
    fn end_plot_test_0x007ef210_a_test_on_the_root_is_not_the_end_test() {
        let root: &[Field] = &[(END_PLOT_TEST, U8, 0)];
        let c = Conversation::parse(&file(&[(b"ROOT", 4, root)], &[0; 4])).expect("a conversation");
        assert_eq!(c.end.test, 1);
    }

    /// The end script's parameter in an action struct (`PUSH 0x3010` at 0x007EF2CD, ConversationFile::EndScriptParameter
    /// 0x007EF290).
    const END_SCRIPT_PARAMETER: u32 = 0x3010;

    /// A conversation whose root holds a ConversationEnd struct with the script parameter set to `parameter`.
    fn with_end_parameter(parameter: i32) -> Conversation {
        let root: &[Field] = &[(CONVERSATION_END, 1 | (STRUCT << 16), 0)];
        let end: &[Field] = &[(END_SCRIPT_PARAMETER, S32, 0)];
        Conversation::parse(&file(
            &[(b"ROOT", 4, root), (b"END ", 4, end)],
            &parameter.to_le_bytes(),
        ))
        .expect("a conversation")
    }

    /// EndScriptParameter 0x007EF2CD-0x007EF2F8: the end struct's 0x3010 field, read as a dword, is the end script's
    /// parameter.
    #[test]
    fn end_script_parameter_0x007ef290_the_end_structs_parameter_is_the_end_parameter() {
        assert_eq!(with_end_parameter(3).end.parameter, 3);
    }

    /// EndScriptParameter 0x007EF2CB: with no ConversationEnd struct at the root the parameter is 0 (XOR EAX,EAX at
    /// 0x007EF301).
    #[test]
    fn end_script_parameter_0x007ef290_no_end_struct_gives_zero() {
        let none: &[Field] = &[];
        let c = Conversation::parse(&file(&[(b"ROOT", 4, none)], &[0; 4])).expect("a conversation");
        assert_eq!(c.end.parameter, 0);
    }

    /// EndScriptParameter 0x007EF2DB: an end struct without the parameter field reads the default, 0; the struct is still
    /// read (its flag is there).
    #[test]
    fn end_script_parameter_0x007ef290_an_end_struct_without_the_field_gives_zero() {
        let c = with_end_flag(4);
        assert_eq!(c.end.parameter, 0);
        assert_eq!(c.end.flag, 4);
    }

    /// EndScriptParameter 0x007EF2F8 (ReadDwordAt 0x004EBCF8): the whole 32-bit value is returned, so a parameter past
    /// 16 bits is kept and a negative one stays negative.
    #[test]
    fn end_script_parameter_0x007ef290_the_whole_dword_is_kept() {
        assert_eq!(with_end_parameter(0x0001_0005).end.parameter, 0x0001_0005);
        assert_eq!(with_end_parameter(-2).end.parameter, -2);
    }

    /// EndScriptParameter 0x007EF2D7 looks the parameter up in the struct GetStructField gave (0x007EF2C1): a parameter
    /// field on the root itself, with no ConversationEnd struct, is not the end parameter.
    #[test]
    fn end_script_parameter_0x007ef290_a_parameter_on_the_root_is_not_the_end_parameter() {
        let root: &[Field] = &[(END_SCRIPT_PARAMETER, S32, 0)];
        let c = Conversation::parse(&file(&[(b"ROOT", 4, root)], &9i32.to_le_bytes())).expect("a conversation");
        assert_eq!(c.end.parameter, 0);
    }
}

#[cfg(test)]
mod room_anim_tree_tests {
    //! A room's animation tree (core's anb::RoomTreeOf), as room model creation (0x0053A510) plays a placed model's
    //! DefaultAnimation from its BlendTreeName + ".anb".
    use super::{RoomAnimNode, RoomAnimTree};

    /// Fixture: Redcliffe's water-wheel room's tree as the game ships it (lak100d_4_4_0.anb), with a third node added
    /// that plays once at half speed, to tell Speed and NoLoop from their defaults.
    const TREE: &str = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        "\r\n<!-- Exported by EditorLvl --><ModelAnimationTree Name=\"lak100d_4_4_0\">\r\n",
        "\t<AnimationTree Name=\"VectorBlend\" Type=\"Vector3\">\r\n",
        "\t\t<AnimationNode Name=\"RootAnimationNode\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"1.0\">\r\n",
        "\t\t\t<AnimationNode Name=\"FHE_WtrWhl_0.Turn\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"1.0\" NoLoop=\"False\" Animation=\"FHE_WtrWhl_0.Turn.ani\"/>\r\n",
        "\t\t\t<AnimationNode Name=\"prp_rowboat01_0.boat\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"1.0\" NoLoop=\"False\" Animation=\"prp_rowboat01_0.boat.ani\"/>\r\n",
        "\t\t\t<AnimationNode Name=\"once\" WeightType=\"Dynamic\" StartWeight=\"1.0\" EndWeight=\"1.0\" ",
        "Speed=\"0.5\" NoLoop=\"True\" Animation=\"once.ani\"/>\r\n",
        "\t\t</AnimationNode>\r\n\t</AnimationTree>\r\n</ModelAnimationTree>"
    );

    /// A placed model's DefaultAnimation names its node in any case, and the node gives its clip, its Speed and whether
    /// it loops.
    #[test]
    fn a_default_animation_finds_its_node_in_any_case() {
        let tree = RoomAnimTree::parse(TREE.as_bytes()).expect("a room tree");
        let wheel = RoomAnimNode {
            clip: "FHE_WtrWhl_0.Turn.ani".into(),
            speed: 1.0,
            no_loop: false,
        };
        assert_eq!(tree.find("fhe_wtrwhl_0.turn"), Some(wheel));
        let once = tree.find("ONCE").expect("the node that plays once");
        assert_eq!((once.clip.as_str(), once.speed, once.no_loop), ("once.ani", 0.5, true));
    }

    /// A node with no clip of its own (the tree's root, which holds the others) is no animation to play, and a name no
    /// node has finds none.
    #[test]
    fn a_node_without_a_clip_or_a_name_not_there_is_none() {
        let tree = RoomAnimTree::parse(TREE.as_bytes()).expect("a room tree");
        assert_eq!(tree.find("RootAnimationNode"), None);
        assert_eq!(tree.find("fhec_windmillwhl_0.wind"), None);
    }

    /// Text that is no ModelAnimationTree is refused, rather than taken as a tree with no nodes.
    #[test]
    fn text_that_is_no_room_tree_is_refused() {
        assert!(RoomAnimTree::parse(b"<MaterialObject Name=\"x\"/>").is_err());
    }
}

#[cfg(test)]
mod select_technique_tests {
    //! `MaterialLogicBlock::SelectTechnique` (0x005073C0), the walk [`Materials::semantics`] and [`Materials::pass_loaded`]
    //! choose a semantic's technique by (core's `mat::Select`), on a shader model 3 device. Each test writes its own
    //! materials.erf of one definition under the temporary directory; none reads the install.
    use super::Materials;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Fixture: the definition each archive holds, and its one semantic.
    const DEFINITION: &str = "M.mat";
    const SEMANTIC: &str = "S";
    /// Fixture: the shader of a technique whose passes do not load (`ValidatePasses` 0x00506E40 false).
    const GONE: &str = "gone";
    /// Fixture: the shader of a technique whose passes load.
    const THERE: &str = "there";

    /// A version 2.0 archive of one file (DAOLib dao/core/Erf.cpp: "ERF V2.0" as UTF-16, the count at 16, entries of 72
    /// bytes from 32: the name as 32 UTF-16 units, where the bytes start, how many).
    fn archive(name: &str, bytes: &[u8]) -> Vec<u8> {
        let utf16 = |text: &str, units: usize| {
            let mut out: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            out.resize(units * 2, 0);
            out
        };
        let mut out = utf16("ERF V2.0", 8);
        out.extend(1u32.to_le_bytes());
        out.extend([0u8; 12]);
        out.extend(utf16(name, 32));
        out.extend(104u32.to_le_bytes());
        out.extend(u32::try_from(bytes.len()).expect("a small file").to_le_bytes());
        assert_eq!(out.len(), 104);
        out.extend(bytes);
        out
    }

    /// The technique the semantic of a definition whose tree is `logic` draws with at `detail`, and whether the semantic
    /// is valid; "" for no technique. A shader named [`GONE`] is not found, every other is.
    fn chosen(logic: &str, detail: i32) -> (String, bool) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let game: PathBuf = std::env::temp_dir().join(format!(
            "paragon_select_technique_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let data = game.join("packages").join("core").join("data");
        std::fs::create_dir_all(&data).expect("a temporary directory");
        let xml = format!(r#"<Material Name="M"><Semantic Name="{SEMANTIC}">{logic}</Semantic></Material>"#);
        std::fs::write(
            data.join("materials.erf"),
            archive(&format!("{DEFINITION}.xml").to_ascii_lowercase(), xml.as_bytes()),
        )
        .expect("the archive written");
        let found = {
            let materials = Materials::open(&game).expect("the archive opened");
            materials.set_detail(detail);
            let exists = |resource: &str| !resource.starts_with(GONE);
            let semantics = materials
                .semantics(DEFINITION, Some(&exists))
                .unwrap_or_else(|e| panic!("{logic}: {e:?}"));
            assert_eq!(semantics.len(), 1, "{logic}");
            assert_eq!(semantics[0].name, SEMANTIC);
            (semantics[0].technique.clone(), semantics[0].valid)
        };
        let _ = std::fs::remove_dir_all(&game);
        found
    }

    /// A technique called `name` of one pass whose two shaders are `shader`'s.
    fn technique(name: &str, shader: &str) -> String {
        format!(
            r#"<Technique Name="{name}"><Pass Name="P" VertexShader="{shader}.vsh" PixelShader="{shader}.psh" State="a.sta"/></Technique>"#
        )
    }

    /// A block with the test `test` ("" for none) holding the technique `name`, whose passes load.
    fn leaf(test: &str, name: &str) -> String {
        leaf_of(test, name, THERE)
    }

    /// [`leaf`] with the technique's shaders named `shader`.
    fn leaf_of(test: &str, name: &str, shader: &str) -> String {
        let test = if test.is_empty() {
            String::new()
        } else {
            format!("<LogicTest {test}/>")
        };
        format!("<Logic>{test}{}</Logic>", technique(name, shader))
    }

    /// A block whose tests fail gives nothing and the blocks inside it are not walked (0x005073D0): a shader model 2
    /// block fails on the shader model 3 device above detail 0 (`TestsPass` 0x00507280), with the block inside that
    /// would have given a technique; at detail 0 the same tree gives it.
    #[test]
    fn select_technique_0x005073c0_a_block_whose_tests_fail_gives_nothing_with_its_blocks() {
        let tree = format!(r#"<Logic><LogicTest ShaderModel="2"/>{}</Logic>"#, leaf("", "inner"));
        assert_eq!(chosen(&tree, 3), (String::new(), false));
        assert_eq!(chosen(&tree, 0), ("inner".to_owned(), true));
    }

    /// A block whose tests pass gives its own technique when its passes load (0x005073EC), with a test or with none.
    #[test]
    fn select_technique_0x005073c0_a_block_gives_its_technique_when_its_passes_load() {
        assert_eq!(chosen(&leaf(r#"ShaderModel="3""#, "own"), 3), ("own".to_owned(), true));
        assert_eq!(chosen(&leaf("", "own"), 3), ("own".to_owned(), true));
    }

    /// A block whose technique's passes do not load gives nothing (0x005073E0 to 0x005073E9), and the semantic is left
    /// without a technique.
    #[test]
    fn select_technique_0x005073c0_a_technique_whose_passes_do_not_load_gives_nothing() {
        assert_eq!(chosen(&leaf_of("", "own", GONE), 3), (String::new(), false));
        assert_eq!(
            chosen(&leaf_of(r#"ShaderModel="3""#, "own", GONE), 3),
            (String::new(), false)
        );
    }

    /// A block with no technique gives the first technique the blocks inside it give, in the file's order; one whose
    /// tests fail and one whose passes do not load do not stop the ones after them (0x00507437 to 0x00507440).
    #[test]
    fn select_technique_0x005073c0_the_first_inner_block_that_gives_a_technique_is_taken() {
        let tree = format!(
            "<Logic>{}{}{}{}</Logic>",
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf_of("", "unloaded", GONE),
            leaf("", "first"),
            leaf("", "second"),
        );
        assert_eq!(chosen(&tree, 3), ("first".to_owned(), true));
    }

    /// The walk goes into a block inside a block (the call to itself at 0x00507432): the inner one's technique comes
    /// back through both, ahead of a later block of the root; an inner block none of whose own gives one hands on to
    /// the root's next.
    #[test]
    fn select_technique_0x005073c0_an_inner_blocks_inner_block_is_walked() {
        let tree = format!(
            r#"<Logic><Logic><LogicTest ShaderModel="3"/>{}{}</Logic>{}</Logic>"#,
            leaf_of("", "unloaded", GONE),
            leaf("", "deep"),
            leaf("", "later"),
        );
        assert_eq!(chosen(&tree, 3), ("deep".to_owned(), true));
        let tree = format!(
            "<Logic><Logic>{}{}</Logic>{}</Logic>",
            leaf_of("", "unloaded", GONE),
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf("", "later"),
        );
        assert_eq!(chosen(&tree, 3), ("later".to_owned(), true));
    }

    /// A block with no technique, none of whose inner blocks gives one, gives nothing (0x00507442 to 0x00507446), and
    /// the semantic it is the tree of is not valid.
    #[test]
    fn select_technique_0x005073c0_no_inner_block_giving_one_gives_nothing() {
        let tree = format!(
            "<Logic>{}{}</Logic>",
            leaf(r#"ShaderModel="2""#, "fails"),
            leaf_of("", "unloaded", GONE),
        );
        assert_eq!(chosen(&tree, 3), (String::new(), false));
    }

    /// The blocks are taken by `TestsPass` 0x00507280 at the graphics detail: of blocks for HIGH, MEDIUM, LOW and shader
    /// model 2 in that order, detail 3 takes the first, 2 the MEDIUM one (HIGH is admitted at 3 alone), 1 the LOW one,
    /// and 0, where every detail test and shader model 3 test fails, the shader model 2 one.
    #[test]
    fn select_technique_0x005073c0_the_detail_level_picks_the_first_block_it_admits() {
        let tree = format!(
            "<Logic>{}{}{}{}</Logic>",
            leaf(r#"ShaderModel="3" Detail="HIGH""#, "high"),
            leaf(r#"ShaderModel="3" Detail="MEDIUM""#, "medium"),
            leaf(r#"ShaderModel="3" Detail="LOW""#, "low"),
            leaf(r#"ShaderModel="2""#, "sm2"),
        );
        for (detail, wanted) in [(3, "high"), (2, "medium"), (1, "low"), (0, "sm2")] {
            assert_eq!(chosen(&tree, detail), (wanted.to_owned(), true), "detail {detail}");
        }
    }
}
