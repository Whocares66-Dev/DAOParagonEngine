// Paragon's C ABI over DAOLib's core (src/dao/core, lib-agent's, C++20).
// The core is a C++ API that changes without notice (lib-agent, 2026-10-17:
// the shim lives in Paragon and moves with Paragon's Rust), so this is the one
// place that knows its types. crates/daolib-sys declares the same functions.
//
// Every object is an opaque handle made by a *_parse or *_build function and
// released by its *_free. A parse copies the bytes it is given, so the caller's
// buffer may go at once. Strings come back as UTF-8, owned by the handle and
// valid until it is freed; a missing string is "", never null. A function that
// fails returns null or 0 and leaves a sentence in dl_last_error (per thread).
#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C"
{
#endif

    typedef struct dl_index dl_index;
    typedef struct dl_strings dl_strings;
    typedef struct dl_bytes dl_bytes;
    typedef struct dl_mesh dl_mesh;
    typedef struct dl_model dl_model;
    typedef struct dl_room dl_room;
    typedef struct dl_room_anim_tree dl_room_anim_tree;
    typedef struct dl_mao dl_mao;
    typedef struct dl_image dl_image;
    typedef struct dl_layout dl_layout;
    typedef struct dl_stage dl_stage;

    // A stage's (.stg) place: its tag, position and orientation (x, y, z, w) in the stage's frame,
    // and the camera that frames it.
    typedef struct dl_stage_place
    {
        const char *tag;
        float position[3];
        float orientation[4];
        const char *default_camera;
    } dl_stage_place;

    // A stage's camera: its tag, position and orientation in the stage's frame, its field of view
    // (degrees, as the file has it), and what it looks from and at (tags; empty for none).
    typedef struct dl_stage_camera
    {
        const char *tag;
        float position[3];
        float orientation[4];
        float fov;
        const char *looking_from;
        const char *looking_at;
        const char *looking_at_second;
        uint8_t looking_at_type;
    } dl_stage_camera;
    typedef struct dl_materials dl_materials;
    typedef struct dl_pass dl_pass;
    typedef struct dl_level dl_level;
    typedef struct dl_gff4 dl_gff4;
    typedef struct dl_grid dl_grid;
    typedef struct dl_clip dl_clip;
    typedef struct dl_gad dl_gad;
    typedef struct dl_profile dl_profile;
    typedef struct dl_gff3 dl_gff3;
    typedef struct dl_area dl_area;
    typedef struct dl_character dl_character;
    typedef struct dl_cube dl_cube;
    typedef struct dl_ncs dl_ncs;
    typedef struct dl_campaign dl_campaign;
    typedef struct dl_conversation dl_conversation;
    typedef struct dl_talk dl_talk;
    typedef struct dl_cutscene dl_cutscene;
    typedef struct dl_walk_patches dl_walk_patches;
    typedef struct dl_effect dl_effect;
    typedef struct dl_events dl_events;
    typedef struct dl_collision dl_collision;
    typedef struct dl_shapes dl_shapes;

    // A plot check or action (core's PlotCheck): a plot's flag tested or set (the plot by its GUID,
    // 32 hex digits; flag -1 for none; test as the file has it), or a script run with a parameter.
    typedef struct dl_plot_check
    {
        const char *plot;
        int32_t flag;
        uint8_t test;
        const char *script;
        int32_t parameter;
    } dl_plot_check;

    typedef struct dl_ldf dl_ldf;

    // A compiled script's instruction (core's ncs::Instruction), its operands as its opcode and
    // type byte have them, all others 0.
    typedef struct dl_ncs_instruction
    {
        uint32_t offset; // in the file; the code starts at 13
        uint8_t opcode;
        uint8_t type;
        uint32_t length;
        int32_t value;
        int32_t second;
        int32_t third;
        float real;
    } dl_ncs_instruction;
    typedef struct dl_morph dl_morph;
    typedef struct dl_row dl_row;
    typedef struct dl_morph_config dl_morph_config;

    // The last failure on this thread, as a sentence. One that is a file there but unreadable (core's ReadError,
    // never a missing file) begins "read error: " and names the file and the system's error.
    const char *dl_last_error(void);

    // Throws core's ReadError inside the shim's guard, for the tests: returns 0 with the "read error: " sentence.
    int dl_selftest_read_error(void);

    // -- The install: every copy of every resource, in the game's order (core's install::Index).

    // Builds the index of an install. documents and cache may be null or "".
    dl_index *dl_index_build(const char *game, const char *documents, const char *cache);
    // The same, with a folder of plain copies of the archives the index cannot read (core's
    // install::Options::archiveCopies: <folder>/<add-in uid>/<the archive's path, full name>/<file>);
    // archive_copies may be null or "" for none.
    dl_index *dl_index_build_copies(const char *game, const char *documents, const char *cache,
                                    const char *archive_copies);
    // The same, with the folder of packages\core\textures the index serves ("high" or "medium"; null or "" is
    // "high"): the game's BuildTextureFolders 0x005FB800 takes "high" at texture quality 2, "medium" otherwise.
    dl_index *dl_index_build_quality(const char *game, const char *documents, const char *cache,
                                     const char *archive_copies, const char *textures);
    // The same, with the language the options' Locale gives (+0x118: "en-us", "de-de"; null or "" keeps "en-us"), which
    // chooses the locale folders and the talk tables' language, the voice the options' VOLanguage gives (+0x140; null or
    // "" is the Locale's), which chooses the voice folders, and the loaded campaign as AddIns.xml's ExtendedModuleUID
    // names it (null keeps "Single Player"; "" is none, the main menu).
    dl_index *dl_index_build_options(const char *game, const char *documents, const char *cache,
                                     const char *archive_copies, const char *textures, const char *language,
                                     const char *voice, const char *campaign);
    // The two languages EclipseGame::SetUpFileAliases (0x0040F000) settles at start (core's install::SettledLanguages):
    // the Locale and VOLanguage given, each checked against the install's talk tables and voice folders, with the
    // setup's language (dl_setup_language) and en-us as the fallbacks. Both outs are valid until the next call on this
    // thread.
    void dl_settled_languages(const char *game, const char *locale, const char *voice, const char *setup,
                              const char **locale_out, const char **voice_out);
    // The language the game's setup recorded (core's install::SetupLanguage: HKLM\SOFTWARE\BioWare\Dragon Age's
    // Language, 0x00402270 and 0x00402390), as its code ("de-de"); "" for none. Valid until the next call on this thread.
    const char *dl_setup_language(void);
    // The player's Documents folder as the game finds it (SHGetKnownFolderPath FOLDERID_Documents, which
    // follows a redirection such as OneDrive's), UTF-8; "" if there is none. Valid until the next call on
    // this thread.
    const char *dl_documents_folder(void);
    // Whether an add-in is installed, enabled in AddIns.xml and has every copy readable (core's
    // Index::Whole): 1 or 0. uid in any case.
    int dl_index_whole(const dl_index *index, const char *uid);
    // The add-ins AddIns.xml lists (the exe's add-in manager's list, which IsPRCAvailable counts).
    uint32_t dl_index_addin_count(const dl_index *index);
    // An add-in of that list, in the file's order (the add-in manager's AddInRecord vector, which the credits' entries walk,
    // 0x0064D7A0): its name (the record's +0x1C, "PRC_CP1_Cailan"; valid while the index lives) and its title in a locale
    // (AddInRecord::GetLocalizedText 0x005EDEE0, core's TitleIn: the Title's text in the locale, en-us's for a locale it
    // has no slot for, "" where it has none; valid until the next call on this thread). "" past the end.
    const char *dl_index_addin_name(const dl_index *index, uint32_t at);
    const char *dl_index_addin_title(const dl_index *index, uint32_t at, const char *locale);
    void dl_index_free(dl_index *index);
    // The resources, by name in lower case, sorted.
    size_t dl_index_resource_count(const dl_index *index);
    const char *dl_index_resource_name(const dl_index *index, size_t at);
    // Reads the copy the game takes, any case. A level's own copy counts, as it does while that
    // level is loaded. Null if there is none, or it cannot be read (an enciphered archive).
    dl_bytes *dl_index_read(const dl_index *index, const char *name);
    // The same, passing over DAOLib plugins' overrides: the game's own file, whatever is deployed beside it.
    dl_bytes *dl_index_read_shipped(const dl_index *index, const char *name);
    // Whether dl_index_read would find a copy to read (not its reading: a file that is cut short still fails there).
    int dl_index_has(const dl_index *index, const char *name);
    // The whole path of the first copy the game takes that is a file of its own (a Bink movie), written when it fits
    // (NUL ended); its length, 0 for none.
    size_t dl_index_file(const dl_index *index, const char *name, char *out, size_t capacity);

    const uint8_t *dl_bytes_data(const dl_bytes *bytes);
    size_t dl_bytes_len(const dl_bytes *bytes);
    void dl_bytes_free(dl_bytes *bytes);

    // -- A mesh file (.msh): chunks of vertices and triangles (core's model::MeshOf).

    dl_mesh *dl_mesh_parse(const uint8_t *data, size_t len);
    void dl_mesh_free(dl_mesh *mesh);
    uint32_t dl_mesh_chunk_count(const dl_mesh *mesh);
    const char *dl_mesh_chunk_name(const dl_mesh *mesh, uint32_t chunk);
    uint32_t dl_mesh_chunk_vertex_count(const dl_mesh *mesh, uint32_t chunk);
    uint32_t dl_mesh_chunk_index_count(const dl_mesh *mesh, uint32_t chunk);
    // Writes an element's value for each vertex as four floats (vertex_count * 4), what Direct3D
    // fills for the components the file lacks. usage is D3DDECLUSAGE (0 position, 3 normal,
    // 5 texcoord, 6 tangent, 7 binormal, 1 blend weight, 10 colour). 0 if the chunk has none.
    int dl_mesh_chunk_floats(const dl_mesh *mesh, uint32_t chunk, uint8_t usage, uint8_t usage_index, float *out);
    // The chunk's box as the file keeps it (core's model::Bounds, the file's ChunkBounds, which MeshChunk::SetBounds
    // 0x0057E590 keeps): the least corner, then the most (six floats). 0 if the chunk has none.
    int dl_mesh_chunk_bounds(const dl_mesh *mesh, uint32_t chunk, float *out);
    // An element's D3DDECLTYPE (2 float3, 4 D3DCOLOR, 8 UBYTE4N, 14 DEC3N, 16 FLOAT16_4, ...), or -1
    // if the chunk has none: unsigned normalised formats come out of dl_mesh_chunk_floats in [0, 1].
    int dl_mesh_chunk_format(const dl_mesh *mesh, uint32_t chunk, uint8_t usage, uint8_t usage_index);
    // Writes the blend indices for each vertex as four shorts (vertex_count * 4). 0 if none.
    int dl_mesh_chunk_blend_indices(const dl_mesh *mesh, uint32_t chunk, int16_t *out);
    // Writes the chunk's triangles as indices into its own vertices (index_count).
    int dl_mesh_chunk_indices(const dl_mesh *mesh, uint32_t chunk, uint32_t *out);

    // -- A model hierarchy (.mmh): the node tree, bones, each mesh node's chunk and material, and each weapon
    // trail node's (wtrl) streak.

    typedef struct dl_node
    {
        int32_t parent; // -1 for a top node
        float translation[3];
        float rotation[4]; // x, y, z, w
        float scale;       // 1 where the file has none
        int32_t bone;      // its index among the model's bones, or -1
        int32_t has_mesh;
        int32_t has_trail;                // a wtrl node's weapon trail (core's Node::trail): the fields below
        float trail_segment_length;       // MMHWeapontrailSegmentLength, in metres
        float trail_duration;             // MMHWeapontrailDuration, in seconds
        int32_t trail_use_variation_tint; // MMHUseVariationTint
        int32_t cut_away;                 // a mesh node's MMHMeshCutAway (core's MeshRef::cutAway)
        int32_t use_variation_tint;       // a mesh node's MMHUseVariationTint (core's MeshRef::useVariationTint)
        int32_t casts_shadow;             // a mesh node's MMHMeshCastRuntimeShadow (core's MeshRef::castsRuntimeShadow)
    } dl_node;

    dl_model *dl_model_parse(const uint8_t *data, size_t len);
    void dl_model_free(dl_model *model);
    const char *dl_model_name(const dl_model *model);
    const char *dl_model_mesh_file(const dl_model *model); // the .msh, as the file names it
    uint32_t dl_model_node_count(const dl_model *model);
    // Nodes come in the file's order, each before its children.
    int dl_model_node(const dl_model *model, uint32_t node, dl_node *out);
    const char *dl_model_node_name(const dl_model *model, uint32_t node);
    const char *dl_model_node_kind(const dl_model *model, uint32_t node); // "node", "mshh", ...
    const char *dl_model_node_chunk(const dl_model *model, uint32_t node);
    // A mesh node's or a weapon trail's material: the .mao, no extension.
    const char *dl_model_node_material(const dl_model *model, uint32_t node);
    const char *dl_model_node_part(const dl_model *model, uint32_t node);
    // A mesh node's blend index → the model's bone index; returns the count.
    uint32_t dl_model_node_bones_used(const dl_model *model, uint32_t node, const int32_t **out);
    uint32_t dl_model_bone_count(const dl_model *model);

    // -- A cloth node (nclt, core's Node::cloth): a banner's or a flag's NxClothDesc, its attachments and its mesh at rest.
    typedef struct dl_cloth
    {
        float thickness, density, bending_stiffness, stretching_stiffness, damping, friction, pressure, tear_factor;
        float collision_response, attachment_response, attachment_tear_factor;
        uint32_t solver_iterations;
        float external_acceleration[3];
        float wake_up_counter, sleep_linear_velocity;
        // The flag fields as bits: 0 pressure, 1 static, 2 disable collision, 3 self collision, 4 visualization,
        // 5 gravity, 6 bending, 7 bending ortho, 8 damping, 9 two-way collision, 10 triangle collision, 11 tearable,
        // 12 hardware, 13 comdamping.
        uint32_t flags;
        uint32_t vertex_count, index_count, attachment_count;
    } dl_cloth;
    // 1 for a cloth node whose mesh at rest is whole; its material is dl_model_node_material.
    int dl_model_node_cloth(const dl_model *model, uint32_t node, dl_cloth *out);
    // The rest mesh in the node's frame: positions (3 floats a vertex), texture coordinates (2) and indices.
    int dl_model_node_cloth_rest(const dl_model *model, uint32_t node, float *positions, float *uvs, uint32_t *indices);
    // An attachment's type (MMHClothAttachmentType), vertex id (0xFFFFFFFF none) and two-way bit.
    int dl_model_node_cloth_attachment(const dl_model *model, uint32_t node, uint32_t at, uint32_t out[3]);
    // The rest of an attachment as the file gives it (core's model::ClothAttachment; the engine's reader is
    // ModelHierarchyReader::ReadClothAttachment 0x0058F3E0 and its user PhysicsCloth::AttachToShapes 0x008304F0): the
    // tearable flag (the attach flags' bit 1, as two-way is bit 0) and MMHClothAttachmentLocalPos, the place in the
    // shape's frame a type-3 vertex is attached at, where the file has one.
    typedef struct dl_cloth_attachment
    {
        uint32_t type, vertex; // as dl_model_node_cloth_attachment's
        uint8_t two_way, tearable, has_local_position;
        float local_position[3];
    } dl_cloth_attachment;
    int dl_model_node_cloth_attachment_whole(const dl_model *model, uint32_t node, uint32_t at,
                                             dl_cloth_attachment *out);
    // MMHClothAttachmentShapeName, the object's shape a type-2 or type-3 attachment names (FindShapeByName 0x008391A0),
    // as UTF-8 copied into `out` with its terminator, cut to `capacity` bytes; the name's whole length in bytes, 0 for
    // an attachment with no name.
    uint32_t dl_model_node_cloth_attachment_shape(const dl_model *model, uint32_t node, uint32_t at, char *out,
                                                  uint32_t capacity);
    // A bone's node, or -1 for a bone no node carries.
    int32_t dl_model_bone_node(const dl_model *model, uint32_t bone);

    // -- A room's definition (.rml): its place and the models placed in it, with lightmaps.

    typedef struct dl_placed
    {
        float at[3];
        float turn[4]; // x, y, z, w
        float scale;
        uint32_t part_count;
        // EnvModelCutAwayOverride (core's level::Placed::cutAwayOverride, DAOLib #241): 0 none, 1 and 2 override its
        // meshes' MMHMeshCutAway for the area's cutoff.
        uint8_t cut_away_override;
    } dl_placed;

    dl_room *dl_room_parse(const uint8_t *data, size_t len);
    void dl_room_free(dl_room *room);
    void dl_room_transform(const dl_room *room, float at[3], float turn[4]);
    uint32_t dl_room_sees(const dl_room *room, const uint32_t **out);
    // EnvRoomConnectivityList (3099): the rooms it opens onto; empty in most levels (outdoors always).
    uint32_t dl_room_connects(const dl_room *room, const uint32_t **out);
    // EnvRoomLightVisList (3164, core's level::Room::lightVis, DAOLib #243): the rooms its lights reach besides its own;
    // a single -1 reaches all. Empty where the file has none.
    uint32_t dl_room_light_vis(const dl_room *room, const int32_t **out);
    uint32_t dl_room_model_count(const dl_room *room);
    int dl_room_model(const dl_room *room, uint32_t model, dl_placed *out);
    const char *dl_room_model_file(const dl_room *room, uint32_t model); // no extension
    // A placed model's user params (core's level::Placed::userParams, DAOLib #212): the values its
    // emitters take by name, as "fire" = (1, 1, 1, 1), in the file's order. Null past the last.
    uint32_t dl_room_model_param_count(const dl_room *room, uint32_t model);
    const char *dl_room_model_param(const dl_room *room, uint32_t model, uint32_t param, float value[4]);
    // EnvModelInstanceID (3320, core's level::Placed::instanceId, DAOLib ccbd42e): the name part of a room model's own
    // lightmap, `lm` + this + a mesh node's MMHID + `.dds`, used only where it has no atlas (DAOLib dev/MATERIALS.md).
    const char *dl_room_model_instance_id(const dl_room *room, uint32_t model);
    // EnvModelDefaultAnimation (3504) and EnvModelBlendTreeName (3505), core's level::Placed::defaultAnimation and
    // blendTree (DAOLib #262): the node of the room's own tree (<blend tree>.anb) the model plays from the
    // start, as a windmill's wheel turns; "" for none. The tree is a dl_room_anim_tree.
    const char *dl_room_model_default_animation(const dl_room *room, uint32_t model);
    const char *dl_room_model_blend_tree(const dl_room *room, uint32_t model); // no extension
    const char *dl_room_part_name(const dl_room *room, uint32_t model, uint32_t part);
    const char *dl_room_part_atlas(const dl_room *room, uint32_t model, uint32_t part);
    // u and v offset, u and v scale into the atlas.
    int dl_room_part_offset_scale(const dl_room *room, uint32_t model, uint32_t part, float out[4]);

    // A SpeedTree tree or grass placed in the room (core's level::PlacedTree, DAOLib #182), in the
    // room's space.
    typedef struct dl_placed_tree
    {
        float at[3];
        float turn[4]; // x, y, z, w
        float scale;
        int32_t tree;  // an index into the level layout's trees (dl_level_tree)
        float tint[4]; // red, green, blue, alpha
        int32_t draw_distance; // the engine's step of how far it is drawn, 0 to 3
    } dl_placed_tree;

    uint32_t dl_room_tree_count(const dl_room *room);
    int dl_room_tree(const dl_room *room, uint32_t at, dl_placed_tree *out);

    // -- A room's animation tree (<room>.anb in the level's rim, XML; core's anb::RoomTreeOf, DAOLib #262): its nodes
    // with a clip, each named for what a placed model's default animation names.

    dl_room_anim_tree *dl_room_anim_tree_parse(const char *xml, size_t len);
    void dl_room_anim_tree_free(dl_room_anim_tree *tree);
    // The node of a name, in any case (core's RoomTree::Find): its clip's file (UTF-8, alive as long as the tree), its
    // Speed, and 1 in no_loop where its NoLoop is true. Null for no such node.
    const char *dl_room_anim_tree_find(const dl_room_anim_tree *tree, const char *node, float *speed, int *no_loop);

    // -- A material object (.mao, XML).

    dl_mao *dl_mao_parse(const char *text, size_t len);
    void dl_mao_free(dl_mao *mao);
    const char *dl_mao_material(const dl_mao *mao); // "Character.mat"
    const char *dl_mao_semantic(const dl_mao *mao);
    uint32_t dl_mao_texture_count(const dl_mao *mao);
    const char *dl_mao_texture_slot(const dl_mao *mao, uint32_t at); // "mml_tDiffuse"
    const char *dl_mao_texture_resource(const dl_mao *mao, uint32_t at);
    // RequiresID="true" on the texture (core mao::Texture::requiresId).
    int dl_mao_texture_requires_id(const dl_mao *mao, uint32_t at);
    uint32_t dl_mao_parameter_count(const dl_mao *mao);
    const char *dl_mao_parameter_type(const dl_mao *mao, uint32_t at);
    const char *dl_mao_parameter_name(const dl_mao *mao, uint32_t at);
    const char *dl_mao_parameter_value(const dl_mao *mao, uint32_t at);

    // -- A room's layout (<level>_<room>_ll.mmh): its lamps, ambient light and probes (core's
    // level::LayoutOf). Places are in the layout's space; the layout is a model the room places.

    typedef struct dl_lamp
    {
        float at[3];
        float colour[3]; // the game's shaders add it as it is; above 1 for a bright lamp
        float radius;    // metres
        float variation; // flicker, as the engine's RandomWaveController takes it; 0 steady
        float period;    // seconds
        float period_delta;
        int32_t is_static;
        // What it lights (core's affectDomain): 2 the level, as an _ll layout's lamps; 1 figures
        // alone, as an _lc layout's.
        int32_t affect_domain;
        int32_t can_be_occluded;
        int32_t version; // the blueprint's Version (bp+0x15D); 1 scores by brightness (0x0053D390)
    } dl_lamp;

    typedef struct dl_probe
    {
        float at[3];
        float irradiance[48]; // red, green and blue 4x4 matrices; all 0 where never baked
    } dl_probe;

    dl_stage *dl_stage_parse(const uint8_t *data, size_t len); // core's stage::StageOf
    void dl_stage_free(dl_stage *stage);
    uint32_t dl_stage_place_count(const dl_stage *stage);
    int dl_stage_place_at(const dl_stage *stage, uint32_t at, dl_stage_place *out);
    uint32_t dl_stage_camera_count(const dl_stage *stage);
    int dl_stage_camera_at(const dl_stage *stage, uint32_t at, dl_stage_camera *out);
    dl_layout *dl_layout_parse(const uint8_t *data, size_t len);
    void dl_layout_free(dl_layout *layout);
    uint32_t dl_layout_lamp_count(const dl_layout *layout);
    int dl_layout_lamp(const dl_layout *layout, uint32_t at, dl_lamp *out);
    const char *dl_layout_lamp_name(const dl_layout *layout, uint32_t at);
    // Writes the ambient light's colour; 0 if the layout has none.
    int dl_layout_ambient(const dl_layout *layout, float colour[3]);
    uint32_t dl_layout_probe_count(const dl_layout *layout);
    int dl_layout_probe(const dl_layout *layout, uint32_t at, dl_probe *out);
    const char *dl_layout_probe_cube(const dl_layout *layout, uint32_t at); // its reflection cube's .dds

    // -- The material definitions (packages/core/data/materials.erf, core's mat::Read), which the
    // resource manager does not serve: a material object names one and a semantic, and lists only
    // what it overrides of the pass's parameters.

    // Opens the definitions' archive of an install.
    dl_materials *dl_materials_open(const char *game);
    void dl_materials_free(dl_materials *materials);
    // Sets the graphics detail level (VideoOptions.GraphicsDetailLevel, 0 to 3; 3 until set) the blocks of a
    // semantic's logic are taken by (core's SelectTechnique, dev/MATERIALS.md).
    void dl_materials_set_detail(dl_materials *materials, int detail);
    int dl_materials_detail(const dl_materials *materials);
    // Whether the install's materials.erf has the definition ("Static.mat") and it parses. A pass and a draw group of a
    // definition it has not are those of Default_Missing.mat, as the engine draws a missing material.
    int dl_materials_has_definition(const dl_materials *materials, const char *definition);
    // The render state a pass draws under: DefaultState.sta's values with the named state file's over them
    // (core's sta::Effective, DAOLib #295). `device` and `device_set` take the 51 render states in the engine's order
    // (core's DeviceState), the values its own codes (DeviceValue); `sampler` and `sampler_set` the 16 stages' 12 sampler
    // states each (stage * 12 + type; SamplerType, SamplerValue). Samplers named by a texture parameter are not given
    // here, as no shader is bound: dl_pass_parameter_sampler gives each texture's.
    // Returns 0 where the file or the defaults are not there.
    int dl_materials_state(const dl_materials *materials, const char *name, uint32_t *device, uint8_t *device_set,
                           uint32_t *sampler, uint8_t *sampler_set);
    // The renderer's draw-order program (dadefaultsub, DAOLib #293): its groups in the order they are drawn, each by
    // its id ("SkyDome", "WaterPlanes", "TransparentGeometry").
    uint32_t dl_materials_group_count(const dl_materials *materials);
    const char *dl_materials_group_id(const dl_materials *materials, uint32_t at);
    // The group the program puts a material object of the definition and semantic in (the first class that takes
    // it), or -1 where none does or the definition is not there.
    int dl_materials_draw_group(const dl_materials *materials, const char *definition, const char *semantic);
    // The pass a material object draws with: of the definition ("Static.mat"), the semantic (the definition's default
    // where empty or not one it has), the technique SelectTechnique draws it with at the set detail, its first pass.
    // Null if the definition is not there (dl_materials_has_definition) or the engine draws nothing for it. Its
    // parameters are the pass's internal ones and, for the rest, the value each name and kind holds when an object
    // leaves it out, as ApplyMaterialDefaults fills them from every pass of every semantic (the last semantic's last
    // pass first), so a name found only in another pass is listed too.
    dl_pass *dl_materials_pass(const dl_materials *materials, const char *definition, const char *semantic);
    /// The same for the pass at `index` of the semantic's technique (0 is dl_materials_pass's): a material
    /// such as DistortionMaskDiffuse.mat draws several in order.
    dl_pass *dl_materials_pass_at(const dl_materials *materials, const char *definition, const char *semantic,
                                  uint32_t index);
    // Whether a resource is in the install, by its name in lower case ("static1.vsh.fxo"): what the engine's shader loads
    // find a pass's shaders by (core's TechniqueLoads, answered by the caller). The calls below that take one judge a
    // technique to load only where each pass's two shaders are found; without one every technique loads.
    typedef int (*dl_resource_exists)(void *user, const char *resource);
    // Whether the engine takes a material as valid (core's mat::Valid, Material::Validate 0x00503240): it has a semantic
    // that is. An object of one that is not draws Default_Miss01.mao instead (SetMaterialObject 0x004F49B0); one whose own
    // semantic is not valid but whose material is draws nothing. A definition the install lacks is Default_Missing.mat's.
    int dl_materials_valid(const dl_materials *materials, const char *definition, dl_resource_exists exists, void *user);
    // The same with a pass's index: dl_materials_pass_at, the technique chosen and its defaults filled by what loads.
    dl_pass *dl_materials_pass_loaded(const dl_materials *materials, const char *definition, const char *semantic,
                                      uint32_t index, dl_resource_exists exists, void *user);
    // Every semantic of a definition in file order with the technique it draws with ("" for none) and whether it is valid
    // (core's mat::Semantics). Null if the definition is not there.
    typedef struct dl_semantics dl_semantics;
    dl_semantics *dl_materials_semantics(const dl_materials *materials, const char *definition,
                                         dl_resource_exists exists, void *user);
    void dl_semantics_free(dl_semantics *semantics);
    uint32_t dl_semantics_count(const dl_semantics *semantics);
    const char *dl_semantics_name(const dl_semantics *semantics, uint32_t at);
    const char *dl_semantics_technique(const dl_semantics *semantics, uint32_t at);
    int dl_semantics_valid(const dl_semantics *semantics, uint32_t at);
    void dl_pass_free(dl_pass *pass);
    const char *dl_pass_vertex_shader(const dl_pass *pass); // "Static1.vsh"
    const char *dl_pass_pixel_shader(const dl_pass *pass);
    const char *dl_pass_state(const dl_pass *pass);        // the render state's file, "DAMshOpqe1S.sta"
    const char *dl_pass_render_class(const dl_pass *pass); // the semantic's, "Opaque,Static1"
    // Its parameters as the pass sees them, its own and its sets', each once.
    uint32_t dl_pass_parameter_count(const dl_pass *pass);
    const char *dl_pass_parameter_name(const dl_pass *pass, uint32_t at);
    const char *dl_pass_parameter_type(const dl_pass *pass, uint32_t at);
    const char *dl_pass_parameter_default(const dl_pass *pass, uint32_t at); // "" where none
    // The value the parameter holds where the material object does not give one (MATERIALS.md, "What an unset
    // parameter holds"): the numbers separated by spaces, a texture's default name; "" for an internal parameter.
    const char *dl_pass_parameter_unset(const dl_pass *pass, uint32_t at);
    int dl_pass_parameter_internal(const dl_pass *pass, uint32_t at);
    // A texture parameter's sampler: the unit the pass's pixel shader binds it to (its Stage, else the register of its
    // SamplerName in the shader's constant table: MaterialPass::ResolveParameters 0x00505150), returned, and that unit's
    // 12 sampler states as the pass's state sets them (core's sta::Effective, the state's sampler entries by name placed
    // at the shader's units) into `values` and `set` (by core's SamplerType; `set` 0 where nothing sets one). -1, with
    // nothing written, for a parameter that is not a texture of the pass or that its shader does not sample.
    int dl_pass_parameter_sampler(const dl_pass *pass, uint32_t at, uint32_t *values, uint8_t *set);

    // -- A level's layout (<level>.arl, core's level::LevelLayoutOf): its sun, sky, frame buffer
    // effects and atmosphere, fields as written.

    dl_level *dl_level_parse(const uint8_t *data, size_t len);
    void dl_level_free(dl_level *level);
    // The level's rooms (its layout's list): each its number (what rooms' visibility lists, placeables' RoomIDs and a
    // collision actor's room name) and its definition's name with no extension (lak303d_3672).
    uint32_t dl_level_room_count(const dl_level *level);
    int32_t dl_level_room_id(const dl_level *level, uint32_t at);
    int dl_level_chunked(const dl_level *level); // 1 for a chunked (terrain) area: EnvAreaChunkIsChunk (3122)
    // The cutoff system's fields: EnvAreaCutoffHeight (3129), an index into the explore camera's heights, and
    // EnvAreaCutoffSystemEnabled (3134); each 1 with its value written where the file has it, else 0.
    int dl_level_cutoff_height(const dl_level *level, int32_t *out);
    int dl_level_cutoff_enabled(const dl_level *level, int32_t *out);
    const char *dl_level_room_file(const dl_level *level, uint32_t at);
    const char *dl_level_sky_dome(const dl_level *level); // a model: sb_day; "" for none
    // The sun: the way its light travels and its colour (rgba), all 0 where the level has none.
    void dl_level_sun(const dl_level *level, float direction[3], float colour[4]);
    int dl_level_sun_char(const dl_level *level, float colour[4]); // SunlightColorChar; 0 if the file has none
    // EnvAreaSunlightCanBeOccludedChar (3148): 1 with its value written where the file has it, else 0.
    int dl_level_sun_occluded_char(const dl_level *level, int32_t *out);
    // LvlLightSubsetList (3800): how many subsets, and of one its entries as written (the walk grid's
    // AreaGridLightSubsetData8 indexes them; DAOLib's Grid.h).
    uint32_t dl_level_light_subset_count(const dl_level *level);
    uint32_t dl_level_light_subset(const dl_level *level, uint32_t at, const uint32_t **out);
    uint32_t dl_level_effect_count(const dl_level *level);
    const char *dl_level_effect_name(const dl_level *level, uint32_t effect); // "da_bloom"
    uint32_t dl_level_effect_parameter_count(const dl_level *level, uint32_t effect);
    // A parameter's name ("Brightness"), its value written to *value.
    const char *dl_level_effect_parameter(const dl_level *level, uint32_t effect, uint32_t at, float *value);
    // The atmosphere's values and then the clouds' (CloudDensity, ...), each a field's name (AtmoFogIntensity) and its floats.
    uint32_t dl_level_atmosphere_count(const dl_level *level);
    const char *dl_level_atmosphere_name(const dl_level *level, uint32_t at);
    uint32_t dl_level_atmosphere_floats(const dl_level *level, uint32_t at, const float **out);
    // The level's SpeedTree files, as the layout names them (EnvAreaTreecontrollerList), a room's
    // trees counting in this order; and their tint (EnvTreeColorLevelTint, rgba).
    uint32_t dl_level_tree_count(const dl_level *level);
    const char *dl_level_tree(const dl_level *level, uint32_t at);
    void dl_level_tree_tint(const dl_level *level, float tint[4]);
    // The level's wind file (EnvAreaGlobalwindResRef): a .wnd; "" for none.
    const char *dl_level_wind(const dl_level *level);
    // A .wnd read (core's wind::WindOf): strength, direction x y z, gust minimum and maximum strength, gust
    // frequency a second, gust minimum and maximum duration; 0 where it is not one.
    int dl_wind_read(const uint8_t *bytes, uint32_t size, float out[9]);
    // A .wnd's cloth block (core's Wind::cloth*): response, response limit, strength, gust strength min and max, gust
    // duration min and max, gust interval min and max, direction change, axis ratio x y z, then the wind's strength and
    // direction x y z (17 floats).
    int dl_wind_cloth_read(const uint8_t *bytes, uint32_t size, float out[17]);

    // -- A level's walk grid (core's navigation::GridOf, from its .arl): cells row by row, each a
    // byte (its kind the low four bits) and a height (in dl_grid_height_unit metres); and the
    // pathfinder's coarse levels: blocks of cells, their entrances, and edges between entrances.

    dl_grid *dl_grid_parse(const uint8_t *arl, size_t len);
    void dl_grid_free(dl_grid *grid);
    void dl_grid_size(const dl_grid *grid, int32_t *columns, int32_t *rows, float *cell_size, float base[3]);
    float dl_grid_padding(const dl_grid *grid); // AreaGridCellPadding: a cell's point from its corner
    float dl_grid_height_unit(void);
    // AreaGridClearance (3089) as written, 0 where absent: the grid's +0x34, read by the area's load 0x00A48900 (0x00A48AC9);
    // WalkLine's climb limit (0x00685790 through 0x0067C950 and 0x00A46830).
    float dl_grid_clearance(const dl_grid *grid);
    const uint8_t *dl_grid_cells(const dl_grid *grid);  // columns * rows
    const int16_t *dl_grid_heights(const dl_grid *grid); // columns * rows
    // AreaGridSoundData, a byte a cell (core's Grid::sounds, not a room: DAOLib #187), -1 at the
    // edges: the low nibble the footstep surface's row, the high the vegetation's.
    const int8_t *dl_grid_sounds(const dl_grid *grid);
    // AreaGridLightSubsetData8 (core's Grid::lightSubsets), a byte a cell, 255 for none: an index into the
    // layout's light subsets (dl_level_light_subset). Its length, which is 0 where the file has none.
    uint32_t dl_grid_light_subsets(const dl_grid *grid, const uint8_t **out);
    // AreaGridLightSubsetData16 (core's Grid::lightSubsets16), two bytes a cell, read only where the file has no
    // 8-bit list (AreaGridEntry::Load 0x00A48900). Its length, which is 0 where the file has none.
    uint32_t dl_grid_light_subsets16(const dl_grid *grid, const uint16_t **out);
    // EnvStatPhysData as written (the level's static physics, for dl_collision_add_level); *len 0 if none.
    const uint8_t *dl_grid_collision(const dl_grid *grid, size_t *len);
    // The coarse levels: how many, and of one its block size in cells and its blocks across and down.
    uint32_t dl_grid_level_count(const dl_grid *grid);
    void dl_grid_level(const dl_grid *grid, uint32_t level, int32_t *block_cells, int32_t *columns, int32_t *rows);
    // A block's entrances (blocks row by row): how many, and of one its cell and its edges.
    uint32_t dl_grid_entrance_count(const dl_grid *grid, uint32_t level, uint32_t block);
    // Writes the entrance's cell; returns its edge count.
    uint32_t dl_grid_entrance(const dl_grid *grid, uint32_t level, uint32_t block, uint32_t entrance, int32_t *column,
                              int32_t *row);
    // Writes an edge's far end: its block and that block's entrance.
    int dl_grid_edge(const dl_grid *grid, uint32_t level, uint32_t block, uint32_t entrance, uint32_t edge,
                     uint32_t *to_block, uint8_t *to_entrance);
    // An entrance's parent (DAOLib #215): on the first level of a two-level grid, the index of the covering
    // second-level entrance within its parent block ((col / 2) + second columns * (row / 2)); -1 otherwise.
    int32_t dl_grid_entrance_parent(const dl_grid *grid, uint32_t level, uint32_t block, uint32_t entrance);

    // -- An animation clip (.ani, core's clip::ClipOf): channels, each a node, what it drives and
    // keys. A key's value is a rotation's x, y, z, w, a vector's x, y, z and 0, a float and 0s.

    dl_clip *dl_clip_parse(const uint8_t *data, size_t len);
    void dl_clip_free(dl_clip *clip);
    float dl_clip_length(const dl_clip *clip); // seconds
    int dl_clip_additive(const dl_clip *clip);
    int dl_clip_override(const dl_clip *clip); // AnimationIsOverride (4012)
    // AnimationIgnoreScale (4040): the clip's translation keys are played unscaled by the object's animation scale
    // (Animation::ModelAnimation::Load 0x008160B0 reads it; ModelAnimationTree::CollectActiveClips 0x008149D0 tests it).
    int dl_clip_ignore_scale(const dl_clip *clip);
    uint32_t dl_clip_channel_count(const dl_clip *clip);
    const char *dl_clip_channel_node(const dl_clip *clip, uint32_t channel); // lower case: "head"
    const char *dl_clip_channel_what(const dl_clip *clip, uint32_t channel); // "rotation", "translation"
    int dl_clip_channel_is_rotation(const dl_clip *clip, uint32_t channel);
    uint32_t dl_clip_key_count(const dl_clip *clip, uint32_t channel);
    // Writes a channel's keys: key_count times, and key_count values of four floats.
    int dl_clip_keys(const dl_clip *clip, uint32_t channel, float *times, float *values);

    // -- A clip's root motion (.gad, core's gad::GadOf, DAOLib #287): the gob's translation and rotation keyed through
    // the clip, sampled as the engine samples them (the first key held before its time, the last after; a lerp, and a
    // slerp the short way, between).

    dl_gad *dl_gad_parse(const uint8_t *data, size_t len);
    void dl_gad_free(dl_gad *gad);
    float dl_gad_length(const dl_gad *gad); // seconds
    int dl_gad_has_gob_anim(const dl_gad *gad); // AnimationHasGobAnim (4008)
    // The summary (gad::SummaryOf): the last translation key less the first, and the turn from the first rotation key to
    // the last in degrees (Quaternion::Yaw: +y's heading, toward -x positive).
    void dl_gad_travel(const dl_gad *gad, float *xyz);
    float dl_gad_yaw_degrees(const dl_gad *gad);
    // The gob at a time (seconds): 1 with its translation (x, y, z) or rotation (x, y, z, w), 0 where it has no keys.
    int dl_gad_position_at(const dl_gad *gad, float time, float *xyz);
    int dl_gad_orientation_at(const dl_gad *gad, float time, float *xyzw);

    // -- The game's profile (Settings\Profile.dap, core's profile::Read, DAOLib #310, dev/SAVES.md "Achievements and the
    // profile"): the account in use (the one `lastUsed` names, else the first: 0x00480440) and its achievements. Read only.

    dl_profile *dl_profile_parse(const uint8_t *data, size_t len);
    void dl_profile_free(dl_profile *profile);
    // 1 with an account in the file, 0 without one (the lists below are then empty).
    int dl_profile_has_account(const dl_profile *profile);
    // The names the account's local achievement data holds with a count over 0 (the Achievements table's AchievementID).
    size_t dl_profile_unlocked_count(const dl_profile *profile);
    const char *dl_profile_unlocked(const dl_profile *profile, size_t index); // "" past the end
    // The account's ACHV records: the ID column of the Achievements table, New, Online and Count.
    size_t dl_profile_achievement_count(const dl_profile *profile);
    int dl_profile_achievement(const dl_profile *profile, size_t index, int32_t *id, int *is_new, int *online,
                               int32_t *count);

    // -- A face (FaceFX, core's facefx::, DAOLib #206): a line's animation set (.fxe) and an actor (.fxa: the
    // bones the face moves and the face graph). The engine plays a line's animation on the actor's bones.

    typedef struct dl_face_set dl_face_set;
    typedef struct dl_face_actor dl_face_actor;

    // A bone's transform after the face graph: the hand-over the engine gives its node (the turn from the
    // reference as x, y, z, w, and the move from it as the engine hands it to the node), and the transform itself.
    typedef struct dl_face_bone
    {
        float position[3];
        float rotation[4]; // x, y, z, w
        float scale[3];
        float rotation_delta[4]; // x, y, z, w: the turn from the reference
        float node_rotation[4];  // x, y, z, w: that turn as the engine hands it to the node
        float position_delta[3];
    } dl_face_bone;

    dl_face_set *dl_face_set_parse(const uint8_t *data, size_t len);
    void dl_face_set_free(dl_face_set *set);
    // The animations of all the set's groups, in order.
    uint32_t dl_face_set_anim_count(const dl_face_set *set);
    const char *dl_face_set_anim_name(const dl_face_set *set, uint32_t anim);
    // The latest key's time over the animation's curves, seconds.
    float dl_face_set_anim_end(const dl_face_set *set, uint32_t anim);
    // The earliest key's time over the animation's curves, seconds; negative when the face begins before its line's
    // voice (0 with no keys).
    float dl_face_set_anim_start(const dl_face_set *set, uint32_t anim);

    dl_face_actor *dl_face_actor_parse(const uint8_t *data, size_t len);
    void dl_face_actor_free(dl_face_actor *actor);
    uint32_t dl_face_actor_bone_count(const dl_face_actor *actor);
    const char *dl_face_actor_bone_name(const dl_face_actor *actor, uint32_t bone); // as the file names it
    // The face at a time of an animation: writes bone_count transforms to `bones` and the eight emotion weights
    // (mml_fEmotionsMapWeight) to `emotions`. 0 for an animation the set does not have.
    int dl_face_evaluate(const dl_face_actor *actor, const dl_face_set *set, uint32_t anim, float time,
                         dl_face_bone *bones, float *emotions);

    // -- A GFF3 file, its fields by a path of labels: "Appearance Data/HeadMorph", "Equip_ItemList[1]/TemplateResRef".
    // The generic access; the templates (creatures', items', placeables', stores' and triggers') have typed views
    // (dl_template_*), and only the comparison tests read both ways.

    // -- An area (.are; core's area::AreaOf): its level, its AREA_ID, and what it places, by kind
    // (0 creatures, 1 placeables, 2 waypoints, 3 stores, 4 stages, 5 triggers), each object's template, tag,
    // place, turn (x, y, z, w), active flag and variables (ints, floats, strings and resources).
    typedef struct dl_area_object
    {
        float at[3];
        float turn[4];
        int32_t active;
        int32_t importance;
    } dl_area_object;

    dl_area *dl_area_parse(const uint8_t *data, size_t len);
    void dl_area_free(dl_area *area);
    const char *dl_area_tag(const dl_area *area);
    const char *dl_area_layout(const dl_area *area);
    const char *dl_area_script(const dl_area *area); // its ScriptResRefID
    int dl_area_id(const dl_area *area, int32_t *out); // 0 if it has no AREA_ID
    uint32_t dl_area_name(const dl_area *area);        // its Name's string reference, 0xFFFFFFFF if none
    int32_t dl_area_north(const dl_area *area);        // its North (the map's turn, 0 to 3; CCArea::ReadAreaFields 0x00682A70)
    uint32_t dl_area_count(const dl_area *area, uint32_t kind);
    int dl_area_object_at(const dl_area *area, uint32_t kind, uint32_t at, dl_area_object *out);
    const char *dl_area_object_template(const dl_area *area, uint32_t kind, uint32_t at);
    const char *dl_area_object_tag(const dl_area *area, uint32_t kind, uint32_t at);
    uint32_t dl_area_object_var_count(const dl_area *area, uint32_t kind, uint32_t at);
    const char *dl_area_object_var_name(const dl_area *area, uint32_t kind, uint32_t at, uint32_t var);
    int dl_area_object_var_int(const dl_area *area, uint32_t kind, uint32_t at, uint32_t var, int64_t *out);
    // A variable's type as written (1 int, 2 float, 3 string, 12 resource), its float, and its text
    // (a string's or a resource's; null for one of another type).
    uint8_t dl_area_object_var_type(const dl_area *area, uint32_t kind, uint32_t at, uint32_t var);
    int dl_area_object_var_float(const dl_area *area, uint32_t kind, uint32_t at, uint32_t var, float *out);
    const char *dl_area_object_var_text(const dl_area *area, uint32_t kind, uint32_t at, uint32_t var);
    // A placeable's InitialState: 1 with it in `out`; 0, `out` untouched, for no such placeable or an instance without
    // the field (no .utp has one: DAOLib dev/PLACEABLES.md).
    int dl_area_placeable_state(const dl_area *area, uint32_t at, int32_t *out);
    int dl_area_placeable_rooms(const dl_area *area, uint32_t at, int32_t out[2]); // its RoomIDs, -1 for none
    // A waypoint's map note (HasMapNote, the note's string reference, MapNoteType, MapNoteEnabled).
    int dl_area_waypoint_note(const dl_area *area, uint32_t at, int32_t *has, uint32_t *text, int32_t *type,
                              int32_t *enabled);
    // A creature's or placeable's (kind 0 or 1) own fields which the engine's field reader takes over its template's
    // (#275): CCPlaceable::ReadFields 0x00750370 and CCCreature::ReadFields 0x006C06F0, run over the .are instance after
    // the template's load (0x0074EFE0 at 0x0074F0FA for a placeable), each read with the current value as its default
    // (0x00A37050 for an Int, 0x00A370C0 for a Float), so that only a field the instance has replaces the template's.
    // `present` has a DL_AREA_FIELD_* bit for each field the instance has; the others are 0.
    enum
    {
        DL_AREA_FIELD_TREASURE_CATEGORY = 1u << 0, // both kinds: +0x6C0 (placeable), +0xBD0 (creature)
        DL_AREA_FIELD_INTERACT_RADIUS = 1u << 1,   // both kinds, CCObject::ReadFields 0x0069AAD0: +0x3CC
        DL_AREA_FIELD_PICK_LOCK = 1u << 2,         // a placeable's: +0x5E0
        DL_AREA_FIELD_TRAP_DETECTION = 1u << 3,    // a placeable's: +0x644
        DL_AREA_FIELD_TRAP_DISARM = 1u << 4,       // a placeable's: +0x648
        DL_AREA_FIELD_IS_SELECTABLE = 1u << 5,     // a creature's: SetObjectInteractive (+0x42C)
        DL_AREA_FIELD_TRACKABLE = 1u << 6,         // a creature's: +0xB94
        DL_AREA_FIELD_TEAM = 1u << 7,              // both kinds, CCObject::ReadFields 0x0069AAD0: TeamId (+0x3C0/+0x3C4)
        DL_AREA_FIELD_RANK = 1u << 8,              // both kinds: Rank (a placeable's +0x6BC)
        DL_AREA_FIELD_USEABLE = 1u << 9,           // a placeable's: Useable, its interactive flag (+0x42C)
    };
    typedef struct dl_area_instance_fields
    {
        uint32_t present;
        int32_t treasure_category, pick_lock, trap_detection, trap_disarm, is_selectable, trackable;
        float interact_radius;
        int32_t team, rank, useable;
    } dl_area_instance_fields;
    int dl_area_object_fields(const dl_area *area, uint32_t kind, uint32_t at, dl_area_instance_fields *out);
    /* What CCObject::ReadFields (0x0069AAD0) reads of an instance over the object's own: EventScript (where written and not
       empty), IsDestroyable, Plot, Immortal, LastHostileActor (+0x3B4), GroupOverridden (+0x3B8), GroupForceHsti (+0x3BC),
       GroupId, AILevel and Conversation, each only where the instance has it (a bit of `present`; a string null where
       absent), the EventScripts' EnabledEvents' EventIds (`dl_area_object_enabled_events`) and the EventListeners (+0x298):
       a record's event type and the object ids listening to it. 0 for no such object. */
    enum
    {
        DL_AREA_REACTION_LAST_HOSTILE_ACTOR = 1u << 0,
        DL_AREA_REACTION_GROUP_OVERRIDDEN = 1u << 1,
        DL_AREA_REACTION_GROUP_FORCE_HOSTILE = 1u << 2,
        DL_AREA_REACTION_IS_DESTROYABLE = 1u << 3,
        DL_AREA_REACTION_PLOT = 1u << 4,
        DL_AREA_REACTION_IMMORTAL = 1u << 5,
        DL_AREA_REACTION_GROUP_ID = 1u << 6,
        DL_AREA_REACTION_AI_LEVEL = 1u << 7,
    };
    typedef struct dl_area_object_reactions
    {
        uint32_t present;
        uint32_t last_hostile_actor;
        int32_t group_overridden, group_force_hostile;
        uint32_t listener_count;
        int32_t is_destroyable, plot, immortal;
        uint32_t group_id;
        int32_t ai_level;
        uint32_t enabled_event_count;
        const char *event_script; /* null where the instance has none */
        const char *conversation; /* null where the instance has none */
    } dl_area_object_reactions;
    /* The EventScripts' EnabledEvents' EventIds, `count` of them, in the file's order; null for none or no such object. */
    const int32_t *dl_area_object_enabled_events(const dl_area *area, uint32_t kind, uint32_t at, uint32_t *count);
    int dl_area_object_reactions_at(const dl_area *area, uint32_t kind, uint32_t at, dl_area_object_reactions *out);
    /* Listener `index`'s event type and its `count` object ids; null past the list. */
    const int32_t *dl_area_object_listener(const dl_area *area, uint32_t kind, uint32_t at, uint32_t index,
                                           int32_t *event_type, uint32_t *count);
    /* A creature's WeaponsDrawn as the area places it: 1 drawn, 0 not or the instance has no such field (no template
       has it), -1 for no such creature. */
    int dl_area_creature_weapons_drawn(const dl_area *area, uint32_t at);
    // A trigger's kind (3 reverb, 4 sounds, 5 script; -1 for one placed from a template), its
    // region's script, and its outline's corners (from its place, not turned).
    int dl_area_trigger(const dl_area *area, uint32_t at, int32_t *kind, const char **script);
    uint32_t dl_area_trigger_point_count(const dl_area *area, uint32_t at);
    int dl_area_trigger_point(const dl_area *area, uint32_t at, uint32_t point, float out[3]);

    // -- A creature's models as the engine assembles them (core's character::Resolve): from its
    // template's bytes (.utc), its items read from the install and the merged tables. Names are
    // lower case without the level of detail's "_0".
    dl_character *dl_character_resolve(const dl_index *index, const uint8_t *utc, size_t len);
    // The same from a template's fields, for a creature the scripts have changed (the hero after
    // character creation): its appearance, gender, head morph (a .mor with its extension, or
    // empty), tints, head rows (face, eyes, hair, beard, neck, lashes; 0xFF for none) and
    // equipment (each item's inventory slot and .uti name without its extension; `looks`, null or
    // one for each, says what the item object holds over its template: a save's material, ammunition
    // the engine made, which has no template at all).
    typedef struct dl_item_look
    {
        int32_t base_item; // above 0: in place of the template's
        int32_t variation; // from 0: in place of the template's
        int32_t material;  // above 0: in place of the template's
        int32_t heraldry;  // from 0: in place of the template's
    } dl_item_look;
    typedef struct dl_character_fields
    {
        int32_t appearance;
        int32_t gender;
        const char *head_morph;
        int32_t hair_color, skin_tint, eyes_color, body_tint, body_tint_mask, tattoo_tint, tattoo;
        uint8_t head_rows[6];
        uint32_t equipment_count;
        const int32_t *slots;
        const char *const *items;
        const dl_item_look *looks;
    } dl_character_fields;
    dl_character *dl_character_resolve_fields(const dl_index *index, const dl_character_fields *fields);
    void dl_character_free(dl_character *character);
    int dl_character_is_parts(const dl_character *character); // 1 for a humanoid built from parts
    int32_t dl_character_appearance(const dl_character *character);
    int32_t dl_character_gender(const dl_character *character); // 1 male, 2 female, 3 other
    const char *dl_character_model(const dl_character *character); // a one-model creature's
    const char *dl_character_prefix(const dl_character *character); // "hm"
    const char *dl_character_head_morph(const dl_character *character);
    uint32_t dl_character_body_count(const dl_character *character);
    const char *dl_character_body_model(const dl_character *character, uint32_t at);
    int32_t dl_character_body_slot(const dl_character *character, uint32_t at);
    // A body part's item's material (a row of materialtypes.gda) and tint override (of
    // tint_override.gda); 0 for a bare part.
    int dl_character_body_item(const dl_character *character, uint32_t at, int32_t *material, int32_t *tint_override);
    int dl_character_weapon_item(const dl_character *character, uint32_t at, int32_t *material,
                                 int32_t *tint_override);
    // The appearance slot a weapon is in: 3 the main hand, 4 the off hand (core's character::Slot).
    int32_t dl_character_weapon_slot(const dl_character *character, uint32_t at);
    // A weapon's item's heraldry, a row of the heraldry table (CAppearance+0x13F, the item's +0x46C).
    int32_t dl_character_weapon_heraldry(const dl_character *character, uint32_t at);
    const char *dl_character_neck(const dl_character *character);
    // A head part's model for a creature without a head morph (core's Head: its template's
    // PartList rows of apr_base's head worksheets): 0 face, 1 eyes, 2 hair, 3 beard; "" for none.
    const char *dl_character_head_model(const dl_character *character, uint32_t part);
    const char *dl_character_helmet(const dl_character *character);
    // The helmet's item's material and tint override, as a body part's (core's Head::helmetItem, DAOLib
    // #214); 0 with no helmet.
    int dl_character_helmet_item(const dl_character *character, int32_t *material, int32_t *tint_override);
    // The tint files a morph-less head and body are drawn with (core's Character::tints): 0 skin,
    // 1 hair, 2 eyes, 3 tattoo, 4 tattoo mask, 5 body, 6 body mask; "" for none.
    const char *dl_character_tint(const dl_character *character, uint32_t which);
    // Bits: 1 full face, 2 face, 4 hair, 8 beard, 16 lashes.
    uint32_t dl_character_head_flags(const dl_character *character);
    uint32_t dl_character_weapon_count(const dl_character *character);
    const char *dl_character_weapon_model(const dl_character *character, uint32_t at);
    const char *dl_character_weapon_sheathed(const dl_character *character, uint32_t at);
    const char *dl_character_weapon_drawn(const dl_character *character, uint32_t at);
    // Its push off the body along +Y; bits 1 where sheathed, 2 where drawn.
    float dl_character_weapon_offset(const dl_character *character, uint32_t at, uint32_t *where);
    // -- An animation's clip for a creature (core's anb::ClipOf): the file of the node its row of the
    // animation tables (table 0) names, or its replacements', in the trees apr_base gives the
    // appearance (a female's "_fem" tree where there is one). The order the engine looks in its
    // trees is not read: the overrides first, then ModelTree, MovementTree, OverlayTree, then the
    // combat trees. 1 with the file in `out`, 0 for none.
    // An animation's clip file in one named tree (a placeable's BlendTree), without the
    // Replacement fallback (placeables take none: a missing node plays nothing); 0 for none.
    int dl_anim_clip_in_tree(const dl_index *index, const char *tree, int32_t animation, char *out, size_t capacity);
    // A node's clip file in one named tree by the node's name, in any case (core's anb::Tree::Find):
    // a cutscene's animation in its own blend tree; 0 for none.
    int dl_tree_node_clip(const dl_index *index, const char *tree, const char *node, char *out, size_t capacity);
    // The same with the creature's combat trees first (CombatModelTree, CombatMoveTree): its stance and
    // its moves in combat.
    int dl_anim_clip_combat(const dl_index *index, int32_t appearance, int32_t gender, int32_t animation, char *out,
                            size_t capacity);
    // The clip is the row's own, or once its Replacement's where the trees lack the row (CCObject::Play 0x0069B3D0 with
    // GetAnimReplacement 0x005CA6E0): a replacement's own replacement is not followed.
    int dl_anim_clip(const dl_index *index, int32_t appearance, int32_t gender, int32_t animation, char *out,
                     size_t capacity);
    // The same with no replacement: the row's own node alone (HasAnimation 0x00694E70).
    int dl_anim_clip_exact(const dl_index *index, int32_t appearance, int32_t gender, int32_t animation, char *out,
                           size_t capacity);
    // The flags of the node (.anb 4027; 1 plays once) that an animation's clip is in a creature's trees, as dl_anim_clip
    // finds it (ModelAnimationTree::IsLooping 0x00813CA0 answers ~flags & 1): -1 for a clip with no node, -2 where there
    // are no trees or tables (no model).
    int dl_anim_clip_loops(const dl_index *index, int32_t appearance, int32_t gender, int32_t animation);
    // The same for one named tree (a placeable's BlendTree), the clip found as dl_anim_clip_in_tree finds it: the node's flags,
    // INT_MIN for a clip with no node, -1 where the tree or the tables are missing.
    int dl_anim_clip_loops_in_tree(const dl_index *index, const char *tree, int32_t animation);
    // 1 where a creature first made as apr_base row `first` can take row `target`'s appearance (SETAPPEARANCETYPE
    // 0x00674C80: core's character::CanTakeAppearance over KindMask of the first row's ModelType), 0 where not, -1 where
    // either row or the table is missing or the first row has no kind (no animation base, so no test).
    int dl_model_takes_appearance(const dl_index *index, int32_t first, int32_t target);
    // A full-face helmet's eyes for an eyes model (core's FullFaceEyes).
    int dl_full_face_eyes(const char *eyes, char *out, size_t capacity);

    // -- A cube map's faces (core's dds::DecodeCube): six in Direct3D's order (+X, -X, +Y, -Y, +Z,
    // -Z), each with its pictures down from the largest, red, green, blue, alpha.
    dl_cube *dl_cube_decode(const uint8_t *data, size_t len);
    void dl_cube_free(dl_cube *cube);
    uint32_t dl_cube_pictures(const dl_cube *cube); // as many as every face has
    // A face's picture: its side in pixels, its bytes (side x side x 4); 0 where there is none.
    uint32_t dl_cube_picture(const dl_cube *cube, uint32_t face, uint32_t picture, const uint8_t **rgba);

    // -- A compiled script (core's ncs::ScriptOf): its instructions; whole is 0 where decoding
    // stopped early, at `stopped`.
    dl_ncs *dl_ncs_parse(const uint8_t *data, size_t len);
    void dl_ncs_free(dl_ncs *ncs);
    uint32_t dl_ncs_count(const dl_ncs *ncs);
    int dl_ncs_whole(const dl_ncs *ncs, uint32_t *stopped);
    void dl_ncs_instruction_at(const dl_ncs *ncs, uint32_t at, dl_ncs_instruction *out);
    const char *dl_ncs_text(const dl_ncs *ncs, uint32_t at); // CONST's string or resource
    const char *dl_ncs_disassemble(dl_ncs *ncs);           // one instruction a line

    // -- A campaign's info (.cif, core's campaign::CampaignOf): the module's script, where a new
    // game starts, and the module's variables (type 1 int, 2 float, 3 string, 12 resource; kind
    // 0 none written, 1 int, 2 float, 3 text).
    dl_campaign *dl_campaign_parse(const uint8_t *data, size_t len);
    void dl_campaign_free(dl_campaign *campaign);
    const char *dl_campaign_script(const dl_campaign *campaign);
    const char *dl_campaign_entry_area(const dl_campaign *campaign);
    void dl_campaign_entry(const dl_campaign *campaign, float position[3], float orientation[3]);
    // The tree's areas, in the tree's order: the area's resref, its tag and its area list (the tag of
    // the top-level group it is under: "pre01al_kings_camp"; its own for an area at the top).
    uint32_t dl_campaign_area_count(const dl_campaign *campaign);
    const char *dl_campaign_area(const dl_campaign *campaign, uint32_t at, const char **tag, const char **list);
    // The packages the campaign lists (CampaignCIFPackagesList, core's Campaign::packages), as written.
    uint32_t dl_campaign_package_count(const dl_campaign *campaign);
    const char *dl_campaign_package(const dl_campaign *campaign, uint32_t at);
    uint32_t dl_campaign_variable_count(const dl_campaign *campaign);
    const char *dl_campaign_variable(const dl_campaign *campaign, uint32_t at, uint8_t *type, uint8_t *kind,
                                     int32_t *integer, float *real, const char **text);

    // -- A conversation (core's ConversationFile, a .dlg): its lines by index, kind 0 the NPC's,
    // 1 the player's; text a string reference; children the lines that may follow.
    dl_conversation *dl_conversation_parse(const uint8_t *data, size_t len);
    void dl_conversation_free(dl_conversation *conversation);
    uint32_t dl_conversation_line_count(const dl_conversation *conversation);
    // The line at `at`; 0 where there is none.
    int dl_conversation_line(const dl_conversation *conversation, uint32_t at, uint8_t *kind, uint32_t *text,
                             const char **speaker, const char **listener, int32_t *icon, dl_plot_check *condition,
                             dl_plot_check *action, uint8_t *fast_path, uint8_t *skip);
    // How the line at `at` plays (DAOLib #174): spoken in the world as a bark, without its voice in
    // the game, its animation undone at its end, and its animation (a row of the Animations table;
    // 0xFFFFFFFF for none).
    int dl_conversation_line_play(const dl_conversation *conversation, uint32_t at, uint8_t *ambient, uint8_t *no_vo,
                                  uint8_t *revert, uint32_t *animation);
    // The line's Visibility (12206) as the file has it: 0 always offered, 1 once in a conversation, 2
    // once in a game (the engine's IsLineAvailable, 0x007F05B0 and 0x007F0C80); 0 where there is none.
    int32_t dl_conversation_line_visibility(const dl_conversation *conversation, uint32_t at);
    // A line's switches (DAOLib #178): how many, and each one's tag and value (0 none, 1 activate
    // at its start, 2 activate after it, 3 deactivate at its start, 4 deactivate after it).
    uint32_t dl_conversation_switch_count(const dl_conversation *conversation, uint32_t at);
    int32_t dl_conversation_switch(const dl_conversation *conversation, uint32_t at, uint32_t index, const char **tag);
    // Whether a line plays a cutscene (a named .cut or one held in the line).
    int dl_conversation_line_has_cutscene(const dl_conversation *conversation, uint32_t at);
    // A line's cut (DAOLib #179): the .cut it names ("" for none), its ConversationStageName (12100),
    // whether the stage is put at the speaker (StageAtCurrentLocation, 12104), and whether the line
    // holds its own cut (read with dl_conversation_line_cutscene); 0 where there is no line.
    int dl_conversation_line_cut(const dl_conversation *conversation, uint32_t at, const char **cutscene,
                                 const char **stage, uint8_t *at_current_location, uint8_t *in_line);
    // A line's slideshow picture (ConversationLineSlideShowTexture, 12218), "ss_shield.dds"; "" for none.
    const char *dl_conversation_line_slideshow(const dl_conversation *conversation, uint32_t at);
    // The cut a line holds in the file (core's ConversationFile::LineCutscene); null for none.
    dl_cutscene *dl_conversation_line_cutscene(const dl_conversation *conversation, uint32_t at);
    uint32_t dl_conversation_child_count(const dl_conversation *conversation, uint32_t at);
    uint32_t dl_conversation_child(const dl_conversation *conversation, uint32_t at, uint32_t child);
    // The conversation's voice bank (ConversationVOBank, 12004): the FMOD project and sample bank its
    // lines' voice is in, `<bank>/VO/<strref>_m` (DAOLib dev/PARAGON_AUDIO.md); empty where it has none.
    const char *dl_conversation_voice_bank(const dl_conversation *conversation);
    // Its end action (ConversationEnd, 12003; core's ConversationFile::End, with the engine's defaults for what the file
    // lacks): the same five fields as a line's action, `test` the value the flag is set to.
    void dl_conversation_end(const dl_conversation *conversation, dl_plot_check *end);
    uint32_t dl_conversation_start_count(const dl_conversation *conversation);
    uint32_t dl_conversation_start(const dl_conversation *conversation, uint32_t at);

    // -- A cutscene (core's cutscene::CutsceneOf, a .cut): its end script, run time in seconds, area,
    // whether an area must be current, and how many actors it has.
    dl_cutscene *dl_cutscene_parse(const uint8_t *data, size_t len);
    void dl_cutscene_free(dl_cutscene *cutscene);
    const char *dl_cutscene_end_script(const dl_cutscene *cutscene);
    const char *dl_cutscene_area(const dl_cutscene *cutscene);
    float dl_cutscene_run_time(const dl_cutscene *cutscene);
    int dl_cutscene_area_required(const dl_cutscene *cutscene);
    uint32_t dl_cutscene_actor_count(const dl_cutscene *cutscene);
    // Its frames a second (0 where the file has none: the engine takes 30), its own blend tree
    // (CutsceneBlendtree, an ANBT: "jowan_attacks.cub"), its stage (CutsceneStageResRef, "" for
    // none) and whether a line's cut waits on its voices (CutscenePlayUntilVoCompletes).
    uint32_t dl_cutscene_fps(const dl_cutscene *cutscene);
    const char *dl_cutscene_blend_tree(const dl_cutscene *cutscene);
    const char *dl_cutscene_stage(const dl_cutscene *cutscene);
    int dl_cutscene_play_until_vo(const dl_cutscene *cutscene);
    // CutsceneHenchmanTag (5050): the tag of the creature whose actor a stage camera's henchman
    // lookup follows ("" for none).
    const char *dl_cutscene_henchman_tag(const dl_cutscene *cutscene);
    // CutsceneShadowRadius (5020, 30.0 where unwritten) and CutsceneEnableLevelFBEs (5013, true where unwritten).
    float dl_cutscene_shadow_radius(const dl_cutscene *cutscene);
    int dl_cutscene_enable_level_fbes(const dl_cutscene *cutscene);
    // CutsceneLightOcclusion (5021, false where unwritten): the sun's shade under figures while the cut plays.
    int dl_cutscene_light_occlusion(const dl_cutscene *cutscene);
    // CutsceneHenchmanActions (5051): how many; each is read by the actor functions below (dl_cutscene_action_at, its
    // curves, gads and parameters) with the actor index dl_cutscene_actor_count (the one past the last actor).
    uint32_t dl_cutscene_henchman_action_count(const dl_cutscene *cutscene);
    // The player's LOD position (CutsceneLodCurves, CutsceneLodOriginPos, CutsceneLodOriginOri): the frame's place and
    // its turn (x, y, z, w), and the curves (x, y, z) by their base and vertices, as an action's curves are read.
    void dl_cutscene_lod_origin(const dl_cutscene *cutscene, float position[3], float orientation[4]);
    uint32_t dl_cutscene_lod_curve_count(const dl_cutscene *cutscene);
    uint32_t dl_cutscene_lod_curve(const dl_cutscene *cutscene, uint32_t curve, float *base);
    int dl_cutscene_lod_curve_vertex(const dl_cutscene *cutscene, uint32_t curve, uint32_t at, float vertex[2],
                                     uint8_t *type, float control1[2], float control2[2]);

    // An actor of a cutscene (core's cutscene::Actor): a camera, the master, or a figure, which a
    // mapping tag binds to the area's creature of that tag. Quaternions (x, y, z, w).
    typedef struct dl_cutscene_actor
    {
        const char *name;
        uint32_t id;
        const char *model;       // "tools_null" for a camera or the master
        const char *creature;    // its template; "" for none
        const char *mapping_tag; // "" for none
        int32_t camera_target;   // an actor's id; -1 for none
        int32_t pose;            // CutsceneActorPose: its pose clip pose_<n>; -1 for none
        float origin_position[3];
        float origin_orientation[4];
        float final_position[3];
        float final_orientation[4];
        uint8_t master;
        float scale;
        uint32_t actions;
        uint8_t inventory;     // CutsceneActorInventory: the slots it keeps on (Actor::ClearUnmaskedSlots)
        uint8_t pose_humanoid; // CutsceneActorPoseHumanoid (5213): 255 or 0, as written
        int32_t ambient_anim;  // CutsceneActorAmbientAnim (5225): -1 for none
        int32_t crust_parent;  // CutsceneActionApplycrustTargetID (5640): the actor it is a crust of; -1 for none
        float transition_delay; // CutsceneActorTransitionDelay (5218): the follower pose's start (+0x4D8, 0x007E02F7); 0 unwritten
        int32_t previous_pose;  // CutsceneActorPreviousPose (5219): the pose before the cut (+0x458); -1 for none
        int32_t lod;            // CutsceneActorLod (5224): the model level Bind forces (+0x4E8, 0x007E03F8); 0 unwritten
        float pose_speed;       // CutsceneActorPoseSpeed (5212): the pose loop's rate (+0x4D4, 0x007E0291); 1 unwritten
    } dl_cutscene_actor;
    int dl_cutscene_actor_at(const dl_cutscene *cutscene, uint32_t at, dl_cutscene_actor *out);

    // One of an actor's actions, in the file's order (core's cutscene::Action): the fields of its
    // own template, the others "", 0 or -1.
    typedef struct dl_cutscene_action
    {
        const char *kind;  // its template: "AANI", "TRAK", "ASLN"
        uint8_t type;      // CutsceneActionType: 4 an animation, 11 the active camera, 17 a position track
        float start, stop; // seconds; a stop of 1e10 is the cutscene's end
        uint8_t category;
        uint32_t curves;
        const char *animation; // AANI: its node in the cut's blend tree
        float speed, start_offset;
        uint32_t text;               // ASLN's line, AANF's (a string reference; 0xFFFFFFFF for none)
        const char *vo_bank;         // ASLN
        uint8_t no_vo_in_game;       // ASLN: CutsceneActionSpeakLineNoVOIngame (5565), 0 if unwritten (0x007DC2A7)
        uint8_t fa_head_move;        // AANF's CutsceneActionSpeakLineFaHeadMove (5564): its face's level
        const char *sound;           // ACSP
        int32_t actor;               // another actor's id: AACC's camera, ACHT's look, ALNK's target
        int32_t node;                // ALNK
        const char *tag;             // AJSC's and AJSP's stage tag
        const char *look_at;         // AJSP
        uint8_t visible;             // ACVI
        uint8_t draw_main, draw_off; // ADW_
        const char *effect;          // AFBE
        const char *movie;           // APBM
        // AJSC: how its tag finds the stage camera (0x007DC450; DAOLib #203): the place of that tag's
        // default camera (5570), the henchman's place's default camera (5571, first), else the tag.
        uint8_t stage_camera_default, stage_camera_henchman;
        // ACHT (ActionHeadtracking; DAOLib #245): the look-at multiplier set on its first frame (5621), the creature's
        // facing refreshed on its first frame (5628) and on each step while it runs (5629).
        float look_speed;
        uint8_t realign_start, realign_continue;
        // ASHK (a shake, 20; DAOLib #301): its type (1 turns the actor, 2 moves it), the noise's seed, frequency, kind
        // (0 white, 1 smooth, 2 fractal), whether it is correlated, its roughness, and the ramps in and out in seconds.
        uint8_t shake_type, shake_noise_type, shake_correlated;
        uint32_t shake_seed;
        float shake_frequency, shake_roughness, shake_ramp_in, shake_ramp_out;
        // ALNK (a link, 27): the target is a crust hook of its model; the actor's pose in its origin's frame is applied.
        uint8_t link_is_target_crust, link_use_offset;
        // ACTP (cloth physics, 36): the switch. AGOR (gore, 45): the level.
        uint8_t cloth_physics;
        float gore;
        // AFOG (fog, 46): whether the action has one, whether it is enabled, its colour, intensity, cap and zenith.
        uint8_t has_fog, fog_enabled;
        float fog_color[3], fog_intensity, fog_cap, fog_zenith;
        // AANI's travel (the cut's own GAD keys, DAOLib #287): PlayGad, BlendGad, ExtendGad, ApplyFutureGads.
        uint8_t play_gad, blend_gad, extend_gad, apply_future_gads;
        // AANI's CutsceneActionAnimLinkToMovement (5407, +0x6C): above 0 the clip's time follows the distance keys
        // (dl_cutscene_action_link_distances); 0 unwritten, and 0 under PlayGad as the constructor leaves it (DAOLib #340).
        float link_to_movement;
    } dl_cutscene_action;
    // An AANI's travel keys, cumulative from the clip's start: GadKeysPos as (time, x, y, z) and GadKeysOri as (time, x, y,
    // z, w), in the file's order. Writes up to `capacity` keys into `out` and answers how many the action has.
    uint32_t dl_cutscene_action_gad_positions(const dl_cutscene *cutscene, uint32_t actor, uint32_t action, float *out,
                                              uint32_t capacity);
    uint32_t dl_cutscene_action_gad_orientations(const dl_cutscene *cutscene, uint32_t actor, uint32_t action,
                                                 float *out, uint32_t capacity);
    // An AANI's CutsceneActionAnimLinkToMoveDist (5412, +0xC4/+0xC8): a key each 1/30 s, in the file's order. Writes up to
    // `capacity` into `out` and answers how many the action has.
    uint32_t dl_cutscene_action_link_distances(const dl_cutscene *cutscene, uint32_t actor, uint32_t action, float *out,
                                               uint32_t capacity);
    // Travel keys as above sampled at a time into the clip (core's gad::PositionAt and OrientationAt, which a clip's .gad is
    // sampled by); 0 for no keys.
    int dl_gad_keys_position_at(const float *keys, size_t count, float time, float *xyz);
    int dl_gad_keys_orientation_at(const float *keys, size_t count, float time, float *xyzw);
    int dl_cutscene_action_at(const dl_cutscene *cutscene, uint32_t actor, uint32_t at, dl_cutscene_action *out);
    // An AFBE action's effect parameters (core's EffectParameter): name, its own value, and the action's curve
    // that moves it (-1 for none) with the element of a vector parameter (-1 for none).
    uint32_t dl_cutscene_action_parameter_count(const dl_cutscene *cutscene, uint32_t actor, uint32_t action);
    const char *dl_cutscene_action_parameter(const dl_cutscene *cutscene, uint32_t actor, uint32_t action, uint32_t at,
                                             float *value, int32_t *curve, int32_t *vector);
    // One of an action's curves: its base (the value with no vertices) and how many vertices; each
    // vertex's (time, value), and the transition after it to the next (type 0 a 2-D Bezier, 1
    // linear, 2 step; the Bezier's controls absolute (time, value) points).
    uint32_t dl_cutscene_curve(const dl_cutscene *cutscene, uint32_t actor, uint32_t action, uint32_t curve,
                               float *base);
    int dl_cutscene_curve_vertex(const dl_cutscene *cutscene, uint32_t actor, uint32_t action, uint32_t curve,
                                 uint32_t at, float vertex[2], uint8_t *type, float control1[2], float control2[2]);

    // A curve sampled at a time on the cutscene's clock as the engine does (core's cutscene::ValueAt):
    // its base, and its vertices with the transition after each (the last vertex's is not read).
    typedef struct dl_curve_vertex
    {
        float time, value;
        uint8_t type; // 0 a 2-D Bezier, 1 linear, 2 step
        float control1[2], control2[2];
    } dl_curve_vertex;
    float dl_curve_value_at(float base, const dl_curve_vertex *vertices, size_t count, float time);

    // -- A placeable's walk-grid patches (core's navigation::PatchesOf, a .pwk), one a state in the
    // engine's order: each patch's size, cell size, base (x, y), padding, and its cells' kinds.
    dl_walk_patches *dl_walk_patches_parse(const uint8_t *data, size_t len);
    void dl_walk_patches_free(dl_walk_patches *patches);
    uint32_t dl_walk_patches_count(const dl_walk_patches *patches);
    int dl_walk_patch(const dl_walk_patches *patches, uint32_t state, int32_t *columns, int32_t *rows, float *cell_size,
                      float base[2], float *padding);
    const uint8_t *dl_walk_patch_cells(const dl_walk_patches *patches, uint32_t state); // columns * rows bytes

    // -- A talk table (core's TalkTableFile, a .tlk): a string by its reference, "" for none.
    dl_talk *dl_talk_parse(const uint8_t *data, size_t len);
    void dl_talk_free(dl_talk *talk);
    const char *dl_talk_string(dl_talk *talk, uint32_t id, int *found);

    // -- The talk tables as the game searches them (core's install::Strings, DAOLib #106): the add-ins' and
    // offers' included, in the game's order for a hero of this gender (female 1 puts the _f tables ahead).
    // Null with the error set where it cannot be built.
    dl_strings *dl_strings_build(const dl_index *index, int female);
    void dl_strings_free(dl_strings *strings);
    // The tables read, in the order searched: a name in lower case, and whether it is a _f table.
    size_t dl_strings_table_count(const dl_strings *strings);
    const char *dl_strings_table_name(const dl_strings *strings, size_t at, int *female);
    // An id's text from the first table that holds it; gender -1 any table, 0 a plain table only, 1 a _f table
    // only. *found is 0 and the text "" where none holds it; *table is its place in the order. The text is valid
    // until the next call on this thread.
    const char *dl_strings_lookup(const dl_strings *strings, uint32_t id, int gender, int *found, size_t *table);

    // -- script.ldf's declarations (core's ldf::LdfOf): each engine function by its command
    // number, its name, its return type and its parameters, "type name = default" each.
    dl_ldf *dl_ldf_parse(const char *text, size_t len);
    void dl_ldf_free(dl_ldf *ldf);
    uint32_t dl_ldf_count(const dl_ldf *ldf);
    // The function at `at`, in the file's order: its number and how many parameters it has.
    int32_t dl_ldf_number(const dl_ldf *ldf, uint32_t at, uint32_t *parameters);
    const char *dl_ldf_name(const dl_ldf *ldf, uint32_t at);
    const char *dl_ldf_returns(const dl_ldf *ldf, uint32_t at);
    const char *dl_ldf_parameter(dl_ldf *ldf, uint32_t at, uint32_t parameter);

    // -- A plot (core's plot::PlotOf, a .plo): the plot's own fields and its flags by index; text
    // in UTF-8, "" for none; name and journal string references (0xFFFFFFFF for none). A flag's
    // assists (the map's markers to its place) are not given here.
    typedef struct dl_plot dl_plot;
    dl_plot *dl_plot_parse(const uint8_t *data, size_t len); // null for a file that is not a plot
    void dl_plot_free(dl_plot *plot);
    const char *dl_plot_resref(const dl_plot *plot);
    const char *dl_plot_guid(const dl_plot *plot); // 32 hex digits
    uint32_t dl_plot_name(const dl_plot *plot);
    const char *dl_plot_script(const dl_plot *plot);
    int32_t dl_plot_priority(const dl_plot *plot);
    // PlotFlags1 to 4: flags 0 to 127 as the file sets them, flag n bit n % 32 of word n / 32.
    void dl_plot_stored(const dl_plot *plot, uint32_t stored[4]);
    const char *dl_plot_journal_image(const dl_plot *plot);
    const char *dl_plot_parent(const dl_plot *plot); // the parent plot's resref
    const char *dl_plot_parent_guid(const dl_plot *plot);
    int32_t dl_plot_entry_type(const dl_plot *plot);
    uint8_t dl_plot_allow_pausing(const dl_plot *plot);
    uint32_t dl_plot_flag_count(const dl_plot *plot);
    // A flag's PlotAssistList (13019): how many, and the tag of one (PlotAssistTag 13020) with its PlotAssistAdvancesPlot
    // (13021) as the file has it (255 for set); the marks the map points to.
    uint32_t dl_plot_flag_assist_count(const dl_plot *plot, uint32_t at);
    int dl_plot_flag_assist(const dl_plot *plot, uint32_t at, uint32_t assist, const char **tag, uint8_t *advances);
    // The flag at `at`, in the file's order: its number, returned (-1 where there is none), and
    // its fields; ends_plot and multi_reward as the file has them (255 for set).
    int32_t dl_plot_flag(const dl_plot *plot, uint32_t at, const char **name, int32_t *reward, uint32_t *journal,
                         uint8_t *ends_plot, uint8_t *multi_reward, const char **area_location_tag,
                         const char **offer_id);

    dl_gff3 *dl_gff3_parse(const uint8_t *data, size_t len);
    void dl_gff3_free(dl_gff3 *gff);
    // A text or resource reference field; writes "" and returns 0 if there is none.
    int dl_gff3_text(const dl_gff3 *gff, const char *path, char *out, size_t capacity);
    // A localised string field's string reference (0xFFFFFFFF where it has none).
    // A localised string field's string reference (0xFFFFFFFF where it has none).
    int dl_gff3_strref(const dl_gff3 *gff, const char *path, uint32_t *out);
    // A whole-number field.
    int dl_gff3_int(const dl_gff3 *gff, const char *path, int64_t *out);
    // How many structs a list field holds.
    uint32_t dl_gff3_count(const dl_gff3 *gff, const char *path);
    // A float field (or a double's) at a path; 0 where there is none.
    int dl_gff3_float(const dl_gff3 *gff, const char *path, double *out);
    // The struct ID of the struct a path names ("Equip_ItemList[1]": a creature template's equipped
    // item, whose ID is its INVENTORY_SLOT_*); 0 where there is none.
    int dl_gff3_struct_id(const dl_gff3 *gff, const char *path, uint32_t *out);

    // -- A creature (.utc) or item (.uti) template through core's typed views (templates::utc::Creature,
    // templates::uti::Item; dao/core/generated/Gff3Schema.h, DAOLib #106): the fields Paragon reads, by
    // the ids below. A field the file lacks, or has as another type than the schema's, reads as none (0
    // returned), so these are strict where dl_gff3_* is lenient. A placeable's (templates::utp::Placeable) and a
    // store's (templates::utm::Store; DAOLib #258) and a trigger's (templates::utt::Trigger) are among them.
    typedef struct dl_template dl_template;
    enum
    {
        DL_TEMPLATE_UTC = 0,
        DL_TEMPLATE_UTI = 1,
        DL_TEMPLATE_UTP = 2,
        DL_TEMPLATE_UTM = 3,
        DL_TEMPLATE_UTT = 4,
    };
    // Whole-number fields: .utc 1..15 its top struct's, 20..28 its Appearance Data's; .uti 101..110.
    enum
    {
        DL_UTC_GROUP_ID = 1,
        DL_UTC_TEAM_ID,
        DL_UTC_RANK,
        DL_UTC_TREASURE_CATEGORY,
        DL_UTC_PLOT,
        DL_UTC_IS_PLOT_GIVER,
        DL_UTC_HEALTH,
        DL_UTC_MAX_HEALTH,
        DL_UTC_IMMORTAL,
        DL_UTC_COMBATANT,
        DL_UTC_RACE,
        DL_UTC_PACKAGE,
        DL_UTC_PACKAGE_AI,
        DL_UTC_PERCEPTION_CLASS,
        DL_UTC_CHAR_TYPE, // CharType, the byte IsHero reads (creature +0x7D4)
        DL_UTC_GENDER = 20,
        DL_UTC_APPEARANCE_TYPE,
        DL_UTC_HAIR_COLOR,
        DL_UTC_SKIN_TINT,
        DL_UTC_EYES_COLOR,
        DL_UTC_BODY_TINT,
        DL_UTC_BODY_TINT_MASK,
        DL_UTC_TATTOO_TINT,
        DL_UTC_TATTOO,
        DL_UTI_BASE_ITEM = 101,
        DL_UTI_MATERIAL,
        DL_UTI_MATERIAL_PROGRESS,
        DL_UTI_COST,
        DL_UTI_PLOT,
        DL_UTI_UNIQUE,
        DL_UTI_DAMAGED,
        DL_UTI_HERALDRY,
        DL_UTI_ABILITY_ID,
        DL_UTI_CRAFTING_RECIPE_ID,
        DL_UTI_MODEL_VARIATION,
        DL_UTI_INV_SUBGROUP,
        // .utp 201..: a placeable's (templates::utp::Placeable)
        DL_UTP_GROUP_ID = 201,
        DL_UTP_TEAM_ID,
        DL_UTP_RANK,
        DL_UTP_TREASURE_CATEGORY,
        DL_UTP_PLOT,
        DL_UTP_HEALTH,
        DL_UTP_MAX_HEALTH,
        DL_UTP_APPEARANCE, // a row of placeable_types.gda
        DL_UTP_AUTO_REMOVE_KEY,
        DL_UTP_KEY_REQUIRED,
        DL_UTP_PICK_LOCK,
        DL_UTP_LOCKED,
        DL_UTP_USEABLE,
        DL_UTP_HAS_INVENTORY,
        DL_UTP_IS_BODY_BAG,
        DL_UTP_TYPE,
        DL_UTP_TRAP_FLAG, // +0x628
        // .utm 301..: a store's (templates::utm::Store)
        DL_UTM_MARK_UP = 301,
        DL_UTM_MARK_DOWN,
        // .utt 401..: a trigger's (templates::utt::Trigger)
        DL_UTT_GROUP_ID = 401,
    };
    // Text and resource-name fields.
    enum
    {
        DL_UTC_TAG = 1,
        DL_UTC_EVENT_SCRIPT,
        DL_UTC_DIALOG_RES_REF,
        DL_UTC_CONVERSATION,
        DL_UTC_SOUND_SET,
        DL_UTC_HEAD_MORPH, // Appearance Data's
        DL_UTI_TAG = 101,
        DL_UTI_ICON,
        DL_UTI_SCRIPT,
        DL_UTP_TAG = 201,
        DL_UTP_EVENT_SCRIPT,
        DL_UTP_CONVERSATION,
        DL_UTP_KEY_NAME,
        DL_UTM_TAG = 301,
        DL_UTM_EVENT_SCRIPT,
        DL_UTT_TAG = 401,
        DL_UTT_EVENT_SCRIPT,
    };
    // Localised strings (their string references).
    enum
    {
        DL_UTC_LOC_NAME = 1,
        DL_UTI_LOCALIZED_NAME = 101,
        DL_UTI_DESCRIPTION,
        DL_UTP_LOC_NAME = 201,
        DL_UTP_DESCRIPTION,
        DL_UTP_POPUP_TEXT, // LocPopupText
        DL_UTM_LOC_NAME = 301,
    };
    // Lists.
    enum
    {
        DL_UTC_PART_LIST = 1, // Appearance Data's: the entry's struct ID is the part
        DL_UTC_EQUIP_ITEM_LIST, // the entry's struct ID is its INVENTORY_SLOT_*
        DL_UTC_ITEM_LIST,
        DL_UTC_VAR_TABLE,
        DL_UTC_TALENT_LIST,
        DL_UTC_SPELL_LIST,
        DL_UTC_SKILL_LIST,
        DL_UTI_PROPERTIES_LIST = 101,
        DL_UTI_VAR_TABLE,
        DL_UTP_ITEM_LIST = 201, // the entry's struct ID is its slot
        DL_UTP_VAR_TABLE,
        DL_UTM_STOCK = 301, // the items of all its StoreList panels, the panels' in their order
        DL_UTM_WILL_NOT_BUY,
        DL_UTM_WILL_ONLY_BUY,
        DL_UTM_VAR_TABLE,
        DL_UTT_VAR_TABLE = 401,
    };
    // A list entry's whole-number fields, text fields and floats.
    enum
    {
        DL_ENTRY_PART_VARIATION = 1,
        DL_ENTRY_STEALABLE,
        DL_ENTRY_DROPPABLE,
        DL_ENTRY_SET_NUMBER, // an equipped item's
        DL_ENTRY_STACK_SIZE,
        DL_ENTRY_VAR_TYPE,
        DL_ENTRY_VAR_INT,
        DL_ENTRY_TALENT_NUMBER,
        DL_ENTRY_SPELL_NUMBER,
        DL_ENTRY_SKILL_ID,
        DL_ENTRY_PROPERTY_ID,
        DL_ENTRY_PROPERTY_POWER,
        DL_ENTRY_INFINITE, // a store's stock entry's
        DL_ENTRY_BASE_ITEM, // a WillNotBuy or WillOnlyBuy entry's
    };
    enum
    {
        DL_ENTRY_TEMPLATE_RES_REF = 1,
        DL_ENTRY_VAR_NAME,
        DL_ENTRY_VAR_TEXT, // a variable's Value as text (types 3 and 12): the schema types it int, the file holds it by Type
        DL_ENTRY_INVENTORY_RES, // a store's stock entry's
    };
    enum
    {
        DL_ENTRY_VAR_FLOAT = 1, // a variable's Value as float (type 2)
    };
    // Null where the bytes are no GFF3 file; `kind` is DL_TEMPLATE_UTC, _UTI, _UTP, _UTM or _UTT.
    dl_template *dl_template_parse(const uint8_t *data, size_t len, int kind);
    void dl_template_free(dl_template *t);
    int dl_template_int(const dl_template *t, uint32_t field, int64_t *out);
    int dl_template_text(const dl_template *t, uint32_t field, char *out, size_t capacity);
    int dl_template_strref(const dl_template *t, uint32_t field, uint32_t *out);
    // A localised string field's text as the game shows it (core's install::TextOf: the field's own text, the first
    // whatever its language, else its string reference's text from `strings`, else empty). Returns the text's length
    // in bytes (0 for empty; written up to capacity - 1 and ended), -1 where the template has no such field.
    int dl_template_loc_text(const dl_template *t, uint32_t field, const dl_strings *strings, char *out,
                             size_t capacity);
    uint32_t dl_template_count(const dl_template *t, uint32_t list);
    int dl_template_entry_int(const dl_template *t, uint32_t list, uint32_t at, uint32_t field, int64_t *out);
    int dl_template_entry_text(const dl_template *t, uint32_t list, uint32_t at, uint32_t field, char *out,
                               size_t capacity);
    int dl_template_entry_float(const dl_template *t, uint32_t list, uint32_t at, uint32_t field, double *out);
    // The entry's struct ID.
    int dl_template_entry_id(const dl_template *t, uint32_t list, uint32_t at, uint32_t *out);

    // -- A data table's cell as text or a number: of the table file the game takes (`table`,
    // "apr_base.gda") or of a merged table by its m2da_base ID, merged as the game merges it (core's
    // m2da). Returns 1 for a number (written to *number), 2 for text (written to text), 0 for none.
    int dl_table_cell(const dl_index *index, const char *table, int32_t row, const char *column, double *number,
                      char *text, size_t capacity);
    // The IDs of the rows of the table file the game takes (`table`, "ts_x.gda"), in the file's order: how
    // many there are, -1 for none; up to `capacity` are written.
    int64_t dl_table_rows(const dl_index *index, const char *table, int32_t *ids, size_t capacity);
    // The table files whose names start with `prefix` ("prcscr_", any case), each the copy the game takes, in the order
    // the game lists them (core's Index::SortFiles: their sources' order, then by name), as an M2DA built from a prefix
    // takes its parts (`M2DA::M2DA(L"PRCSCR_")`, 0x006FBA00). Their names, ".gda" kept, each ended by a newline, written to
    // `out` up to `capacity` bytes; returns the bytes the whole list takes, -1 on an error.
    int64_t dl_prefix_files(const dl_index *index, const char *prefix, char *out, size_t capacity);
    // The files of a type (`extension` with its dot: ".map"), each the copy the game takes, in the order the game lists
    // them (core's Index::Listed: their sources' order, then by name; DAOLib dev/FILES.md), as the world map loads its
    // .map files (`WorldMap::LoadMapResources` 0x00701990 through `ListNames` 0x004C56B0). Their names, each ended by a
    // newline, written to `out` up to `capacity` bytes; returns the bytes the whole list takes, -1 on an error.
    int64_t dl_listed_files(const dl_index *index, const char *extension, char *out, size_t capacity);
    int dl_worksheet_cell(const dl_index *index, int32_t worksheet, int32_t row, const char *column, double *number,
                          char *text, size_t capacity);

    // -- A merged table's shape, as the scripts' GetM2DARows, GetM2DARowIdFromRowIndex and
    // GetM2DAColumns ask it, and a cell by its column's hash (GetHashedM2DAInt; the hash is
    // dl_gda_column_hash's, core's GdaColumnHash: the CRC32 of the name lowercased, UTF-16LE). The
    // rows are the ones the game takes, in the merged table's order (core's m2da::Merged: part by
    // part, each in its file's order). dl_worksheet_rows writes the IDs of up to `capacity` rows
    // and returns how many there are; dl_worksheet_columns the hashes of up to `capacity` columns
    // (the ID column too) and returns how many there are; each -1 for a table there is not.
    uint32_t dl_gda_column_hash(const char *name);
    // An effect type's script constant, "EFFECT_TYPE_STUN" (DAOLib's generated ScriptConstants.h,
    // from script.ldf and effect_constants_h.nss); "" for a type no constant names.
    const char *dl_effect_type_name(int32_t type);
    int64_t dl_worksheet_rows(const dl_index *index, int32_t worksheet, int32_t *ids, size_t capacity);
    int64_t dl_worksheet_columns(const dl_index *index, int32_t worksheet, uint32_t *hashes, size_t capacity);
    // The columns of one table file as the game takes it ("bitm_base.gda", one part of a worksheet), in the file's
    // order (core's GdaFile::Columns()): each column's hash, and its GFF4 type as the rows' template holds it (0 u8,
    // 5 s32, 8 f32, 14 string; -1 where the template has no such field), up to `capacity` of each written to `hashes`
    // and `types`. Returns how many columns the file has, -1 for a file there is not or that is no table.
    int64_t dl_worksheet_column_types(const dl_index *index, const char *file, uint32_t *hashes, int32_t *types,
                                      size_t capacity);
    // As dl_worksheet_cell, the column by its hash.
    int dl_worksheet_cell_hashed(const dl_index *index, int32_t worksheet, int32_t row, uint32_t column,
                                 double *number, char *text, size_t capacity);
    // 1 when that cell is a float (its column's type 2, the M2DA's float read), 0 for any other cell or none: a
    // number's two kinds, which dl_worksheet_cell_hashed answers alike.
    int dl_worksheet_cell_is_float(const dl_index *index, int32_t worksheet, int32_t row, uint32_t column);

    // -- A data table's row read whole, by its ID: of the table file the game takes (dl_table_row, `table`
    // "statecnt_door.gda") or the row the game takes of a merged table by its m2da_base ID (dl_worksheet_row).
    // Null, the error set, for no table, no ID column or no such row; freed by dl_row_free.
    dl_row *dl_table_row(const dl_index *index, const char *table, int32_t id);
    dl_row *dl_worksheet_row(const dl_index *index, int32_t worksheet, int32_t id);
    // How many cells the row has: one a column, in the columns' order.
    size_t dl_row_count(const dl_row *row);
    // A cell of the row by its place: its column's hash (dl_gda_column_hash's) in *hash; returns 1 for a number
    // (in *number), 2 for text (*text, UTF-8, the row's own until it is freed), 0 for none.
    int dl_row_cell(const dl_row *row, size_t at, uint32_t *hash, double *number, const char **text);
    void dl_row_free(dl_row *row);

    // -- A head's morph (.mor, core's morph::MorphOf): the head models it is made for, and its
    // mesh nodes' vertices placed again (x, y, z, w each, in the chunk's order).

    dl_morph *dl_morph_parse(const uint8_t *data, size_t len);
    // The head a preset (.mop) makes (core's preset::ComposeHead): its parts, tints and the face's,
    // eyes' and lashes' vertices blended from its morph targets, read from the install; no bones.
    dl_morph *dl_head_compose(const dl_index *index, const uint8_t *data, size_t len);
    // A morph file (.mor) holding `morph` under `name` (core's morph::Write): a copy of `base`, any of the game's .mor
    // files, with its name, parts, tints and nodes replaced; dl_morph_parse reads it back as given. Null for a base that
    // is no morph.
    dl_bytes *dl_morph_write(const dl_morph *morph, const char *name, const uint8_t *base, size_t len);
    void dl_morph_free(dl_morph *morph);

    // -- A head preset (.mop, core's preset::PresetOf) as the appearance scene's editor changes it before it is composed
    // (core's preset::ComposeHead: "change the preset's model weights first for a head the sliders moved"): its morph
    // targets' weights, its parts, tint files, material values and textures.
    typedef struct dl_head_preset dl_head_preset;
    dl_head_preset *dl_head_preset_parse(const uint8_t *data, size_t len);
    void dl_head_preset_free(dl_head_preset *preset);
    uint32_t dl_head_preset_model_count(const dl_head_preset *preset);
    // The at-th morph target's model name, and its weight into *weight.
    const char *dl_head_preset_model(dl_head_preset *preset, uint32_t at, float *weight);
    // A target's weight by its model's name (no case): replaced, or added; a weight within 0.001 of 0 leaves it out, as
    // the engine's editor drops one (0x00807AE0).
    void dl_head_preset_set_model(dl_head_preset *preset, const char *model, float weight);
    // A part's model by its slot (0 face, 1 eyes, 2 hair, 3 beard, 4 neck, 5 lashes; "" for none), a tint file by its.
    void dl_head_preset_set_part(dl_head_preset *preset, uint32_t slot, const char *model);
    void dl_head_preset_set_tint(dl_head_preset *preset, uint32_t slot, const char *tint);
    // A material value (a component of a parameter's vectors, index / 4 the vector), a texture, by node and parameter:
    // replaced, or added.
    void dl_head_preset_set_value(dl_head_preset *preset, const char *node, const char *parameter, int32_t index,
                                  float value);
    void dl_head_preset_set_texture(dl_head_preset *preset, const char *node, const char *parameter, const char *texture);
    // The head it makes, as dl_head_compose's.
    dl_morph *dl_head_preset_compose(const dl_index *index, const dl_head_preset *preset);
    // Its tint files by slot (core's Morph::tints): [0] skin, [2] eyes, [3] hair, [10] and [11]
    // stubble, as lib-agent read the names; "" for an empty slot.
    uint32_t dl_morph_tint_count(const dl_morph *morph);
    const char *dl_morph_tint(const dl_morph *morph, uint32_t at);
    uint32_t dl_morph_part_count(const dl_morph *morph);
    const char *dl_morph_part(const dl_morph *morph, uint32_t at); // "" for an empty slot
    uint32_t dl_morph_node_count(const dl_morph *morph);
    const char *dl_morph_node_name(const dl_morph *morph, uint32_t at);
    // A mesh node's places; returns their count (0 for a face bone).
    uint32_t dl_morph_node_places(const dl_morph *morph, uint32_t at, const float **out);
    // A face bone's offset (core's Node::position), added to the bone's rest translation.
    int dl_morph_node_position(const dl_morph *morph, uint32_t at, float out[3]);
    // A node's material parameters, in place of its mesh's .mao's (core's Node textures, vectors,
    // floats): textures by parameter name, Vector4 lists (four floats each) and floats.
    uint32_t dl_morph_node_texture_count(const dl_morph *morph, uint32_t at);
    const char *dl_morph_node_texture_name(const dl_morph *morph, uint32_t at, uint32_t i);
    const char *dl_morph_node_texture(const dl_morph *morph, uint32_t at, uint32_t i);
    uint32_t dl_morph_node_vector_count(const dl_morph *morph, uint32_t at);
    const char *dl_morph_node_vector_name(const dl_morph *morph, uint32_t at, uint32_t i);
    uint32_t dl_morph_node_vector(const dl_morph *morph, uint32_t at, uint32_t i, const float **out);
    uint32_t dl_morph_node_float_count(const dl_morph *morph, uint32_t at);
    const char *dl_morph_node_float_name(const dl_morph *morph, uint32_t at, uint32_t i);
    float dl_morph_node_float(const dl_morph *morph, uint32_t at, uint32_t i);

    // -- What character creation's appearance scene offers (chargenmorphcfg.xml, core's
    // preset::ReadMorphConfig): the head presets, hairs, beards, colours, tattoos and skins, whose
    // counts are the appearance sliders' ranges. A list by its kind ("heads", "hair_colors") and,
    // for heads, hairs and beards, its race and gender (core's RaceGender: 0 human male, 1 human
    // female, 2 dwarf male, 3 dwarf female, 4 elf male, 5 elf female; ignored for a list for all).
    // "hairs" is the Hair slider's choices (core's HairChoices: a hair once per digit of its cut), "hair_cuts" their cuts
    // ("0" to "4").
    // dl_morph_config_entry writes the at-th entry's name (up to capacity) and returns the list's
    // length; -1 for a list there is not.
    dl_morph_config *dl_morph_config_parse(const uint8_t *data, size_t len);
    void dl_morph_config_free(dl_morph_config *config);
    int64_t dl_morph_config_entry(const dl_morph_config *config, const char *kind, int32_t race_gender, uint32_t at,
                                  char *name, size_t capacity);

    // -- Any GFF4 file, generically (core's gff4::File): fields by numeric label
    // (DAOLib's dev/gff4_fields.csv), reached through a path of struct fields from the top. A
    // stopgap for a format whose reader core does not have yet (the user, 2026-10-17: the walk
    // grid, until lib-agent's); a format's meaning still belongs in core's readers.

    dl_gff4 *dl_gff4_parse(const uint8_t *data, size_t len);
    void dl_gff4_free(dl_gff4 *gff);
    // A whole-number field (U8 to S64) at the struct the path names; 0 if there is none.
    int dl_gff4_int(const dl_gff4 *gff, const uint32_t *path, uint32_t depth, uint32_t label, int64_t *out);
    // A field made of floats (F32, vectors, quaternions, colours); writes at most `most`, returns
    // how many the field has.
    uint32_t dl_gff4_floats(const dl_gff4 *gff, const uint32_t *path, uint32_t depth, uint32_t label, float *out,
                            uint32_t most);
    // A list of whole numbers or floats as the file keeps them; element is the GFF4 type the field
    // has (0 U8, 1 S8, 2 U16, 3 S16, 4 U32, 5 S32, 8 F32; core's ListBytes). 0 if there is no such list.
    int dl_gff4_list_bytes(const dl_gff4 *gff, const uint32_t *path, uint32_t depth, uint32_t label, uint16_t element,
                           const uint8_t **out, size_t *len);

    // The same file walked struct by struct: a struct is a small value that points into the
    // file, which must stay alive. A stopgap for the save reader core does not have (the
    // game's saves are one GFF4 tree, DAOLib dev/SAVES.md).
    typedef struct dl_g4s
    {
        const dl_gff4 *gff;
        uint64_t index; // the struct's template
        uint64_t at;    // where it sits
    } dl_g4s;

    int dl_gff4_root(const dl_gff4 *gff, dl_g4s *out);
    int dl_g4s_child(const dl_g4s *s, uint32_t label, dl_g4s *out);
    // A list of structs: how many it has, and the first `most` of them written to `out`.
    uint32_t dl_g4s_list(const dl_g4s *s, uint32_t label, dl_g4s *out, uint32_t most);
    int dl_g4s_label(const dl_g4s *s, char *out, size_t capacity);
    int dl_g4s_int(const dl_g4s *s, uint32_t label, int64_t *out);
    uint32_t dl_g4s_floats(const dl_g4s *s, uint32_t label, float *out, uint32_t most);
    // A string as UTF-8: its length in `needed`, and written (with a NUL) if `capacity` is more than it.
    int dl_g4s_string(const dl_g4s *s, uint32_t label, char *out, size_t capacity, size_t *needed);
    // A list of strings, each followed by a NUL, all in `out` if `capacity` fits them; `needed` their bytes.
    int dl_g4s_strings(const dl_g4s *s, uint32_t label, char *out, size_t capacity, size_t *needed);
    // A list of whole numbers (U32 or S32).
    uint32_t dl_g4s_numbers(const dl_g4s *s, uint32_t label, uint32_t *out, uint32_t most);
    // A list as the file keeps it (element as dl_gff4_list_bytes: 0 U8, 4 U32, 5 S32, 8 F32, 12 Vector4), in the
    // file's bytes, alive as long as it is.
    int dl_g4s_bytes(const dl_g4s *s, uint32_t label, uint16_t element, const uint8_t **out, size_t *len);
    // A talk-table string's own text, where the file gives one (a character's name), as UTF-8.
    int dl_g4s_tlk_text(const dl_g4s *s, uint32_t label, char *out, size_t capacity, size_t *needed);
    // A talk-table string's reference.
    int dl_g4s_tlk(const dl_g4s *s, uint32_t label, uint32_t *strref);
    // Whether a struct's template has a field of this label (the exe's HasField).
    int dl_g4s_has(const dl_g4s *s, uint32_t label);
    // A struct's fields as its template lists them: each one's label, type and flags (Gff4.h's Field), up to `most`; the
    // count the template has.
    uint32_t dl_g4s_fields(const dl_g4s *s, uint32_t *labels, uint16_t *types, uint16_t *flags, uint32_t most);

    // The same file's fields set in a copy of its bytes, through core's gff4::Editor: a struct is named by the file's
    // own handle (dl_g4s), and the file must stay alive as long as the editor. Each call answers 0, setting nothing,
    // for a field the struct's template lacks or of another type.
    typedef struct dl_g4e dl_g4e;
    dl_g4e *dl_g4e_new(const dl_gff4 *gff);
    void dl_g4e_free(dl_g4e *e);
    // A whole number over a scalar field, at the field's own width and sign.
    int dl_g4e_number(dl_g4e *e, const dl_g4s *s, uint32_t label, int64_t value);
    // The floats of a field made of them: one for an F32, three for a Vector3, four for a Quaternion.
    int dl_g4e_floats(dl_g4e *e, const dl_g4s *s, uint32_t label, const float *values, uint32_t count);
    // A string (UTF-8) appended and the field pointed at it.
    int dl_g4e_string(dl_g4e *e, const dl_g4s *s, uint32_t label, const char *text);
    // A talk-table string: its reference, and its own text where `text` is not null.
    int dl_g4e_tlk(dl_g4e *e, const dl_g4s *s, uint32_t label, uint32_t strref, const char *text);
    // The edited file's bytes, alive until the next call on the editor.
    size_t dl_g4e_bytes(const dl_g4e *e, const uint8_t **out);

    // -- A saved game of the original, as core's typed reader gives it (core's savegame::Read, DAOLib
    // #202; the layout is DAOLib dev/SAVES.md). The save is opened once (dl_save_open) and read as views: plain
    // structs whose strings (UTF-8), lists and byte runs live in an arena the view's owner holds, alive until
    // that owner is freed. dl_save_top is the save without its areas (the campaign, the hero, the party, the
    // events), alive as long as the save is; dl_save_area_read is one area read whole (its objects, items and
    // effects), alive until dl_save_area_free, which a save of a long game wants one at a time (187 areas).
    // A field the save lacks (core's Opt) is given as the value Paragon's model takes for it, with a `has_` flag
    // where the absence matters to a reader; a creature's stats are `has_stats` 0 where core's are none, which
    // is the template's Combatant flag and means the template's stats stay, not that it was never active.

    typedef struct dl_save dl_save;
    typedef struct dl_save_area dl_save_area;

    typedef struct dl_sv_var
    {
        const char *name;
        int32_t kind; // 0 int, 1 float, 2 text, 3 object, 4 resource
        int32_t int_value;
        float float_value;
        uint32_t object_value;
        const char *text; // the text of a text or a resource variable
    } dl_sv_var;

    // A DTA1: the arrays an effect, a command or an event carries its data in.
    typedef struct dl_sv_data
    {
        const int32_t *ints;
        uint32_t int_count;
        const float *floats;
        uint32_t float_count;
        const uint8_t *bools;
        uint32_t bool_count;
        const uint32_t *objects;
        uint32_t object_count;
        const char *const *strings;
        uint32_t string_count;
        const float *vectors; // three floats each
        uint32_t vector_count;
        const float *quaternions; // four floats each: x, y, z, w
        uint32_t quaternion_count;
    } dl_sv_data;

    // A CMD1: a command of an object's queue, or the one under way (a CAQ1's current command). The sub-actions of the
    // CAQ1 are not carried.
    typedef struct dl_sv_command
    {
        uint8_t type; // SavegameCommandCommandid: commands.gda's row
        uint8_t is_static, player_issued;
        dl_sv_data data;
    } dl_sv_command;

    // A SAC1: a sub-action of the command under way, as saved (the engine puts them back raw: DAOLib dev/SAVES.md).
    typedef struct dl_sv_subaction
    {
        uint32_t id; // the sub-action's type
        uint8_t flag, interruptable;
        int32_t time_index; // elapsed ms
        int32_t last_time_index;
        int32_t length; // duration ms, 0 untimed
        int32_t start_time; // the delay still to spend, ms
        dl_sv_data data;
    } dl_sv_subaction;

    // A PTE1: one row of a creature's tactics.
    typedef struct dl_sv_tactic_entry
    {
        uint32_t target_object, condition_object;
        uint8_t enabled, target;
        uint16_t condition;
        int32_t command, command_param;
        const char *item_tag;
        const char *item_resref;
    } dl_sv_tactic_entry;

    typedef struct dl_sv_tactic_list
    {
        const dl_sv_tactic_entry *entries;
        uint32_t entry_count;
    } dl_sv_tactic_list;

    // A PTT1: a party member's tactics.
    typedef struct dl_sv_tactics
    {
        uint8_t enabled, dirty, preset_type, preset_index;
        const dl_sv_tactic_entry *entries;
        uint32_t entry_count;
        const uint8_t *preset_list;
        uint32_t preset_count;
        const dl_sv_tactic_list *custom;
        uint32_t custom_count;
    } dl_sv_tactics;

    typedef struct dl_sv_effect
    {
        int32_t id;
        int32_t type;
        int32_t duration_type;
        int32_t duration;
        int32_t time_index;
        int32_t animation;
        int32_t priority; // the priority the engine ends with (core's Effect::Priority)
        uint32_t creator;
        int32_t ability;
        int32_t flags;
        dl_sv_data engine;
        dl_sv_data data;
    } dl_sv_effect;

    typedef struct dl_sv_item
    {
        uint32_t id;
        const char *template_resref;
        const char *tag;
        float position[3]; // (slot, weapon set, 0) for an equipped item
        int32_t cost;
        int32_t base_cost;
        int32_t stack; // 0 where the save lacks it
        int32_t ability;
        const int32_t *properties;
        uint32_t property_count;
        const int32_t *powers;
        uint32_t power_count;
        const int32_t *property_effects;
        uint32_t property_effect_count;
        const char *const *subitems;
        uint32_t subitem_count;
        int32_t crafting_recipe;
        uint8_t droppable, damaged, irremovable, indestructible, stealable, infinite, plot;
        int32_t material;
        const struct dl_sv_var *vars;
        uint32_t var_count;
        const dl_sv_effect *effects;
        uint32_t effect_count;
        const int32_t *property_vfx; // ItemPropertyVFXID (1018): the visual effect each property put on its holder
        uint32_t property_vfx_count;
        int32_t has_current_vfx_property, current_vfx_property; // SavegameItemCurrentVFXPropertyID (16233, +0x6D8)
        int32_t has_current_vfx_power, current_vfx_power;       // SavegameItemCurrentVFXPropertyPower (16234, +0x6DC)
        int32_t has_heraldry, heraldry;                          // the item's heraldry byte (16237 = 0x3F6D, +0x46C)
    } dl_sv_item;

    typedef struct dl_sv_stat
    {
        int32_t property;
        float base;
        float modifier;
        int32_t has_current;
        float current;
        int32_t has_regen, regen;             // SavegameStatRegen (16304, +0x64): a depletable's regeneration property out of combat
        int32_t has_combat_regen, combat_regen; // SavegameStatComRegen (16303, +0x6C): in combat
    } dl_sv_stat;

    typedef struct dl_sv_quickslot
    {
        int32_t ability;
        const char *item_tag;
        const char *template_resref;
        int32_t number;     // SavegameQuickslotNumber (16331), when has_number
        uint8_t has_number; // 0 for a slot without one, which the load 0x0062C3D0 keys by its index in its list (DAOLib #248)
        int32_t bar; // 0 to 4: SavegameQuickslots, SavegameQuickslots1 to SavegameQuickslots4 (0x0062C3D0)
    } dl_sv_quickslot;

    typedef struct dl_sv_creature
    {
        uint8_t plot_giver;
        uint32_t id;
        const char *template_resref;
        const char *tag;
        float position[3];
        float orientation[4]; // x, y, z, w
        uint8_t active;
        /// SavegamePartyMembers (16203): the follower state as saved (0 none, 1 ACTIVE, 2 AVAILABLE, 3 UNAVAILABLE, 5 SUSPENDED, 7 LOCKEDACTIVE).
        uint8_t follower_state;
        const char *event_script;
        int32_t has_name_strref;
        uint32_t name_strref;
        const char *name; // the name the save gives in its own text (the hero's); "" for none
        uint8_t immortal, plot;
        int32_t group, team, race, rank, importance;
        uint8_t no_perm_death;
        int32_t time_since_death;
        // 1 where the save's struct has the field (SavegameCreatureNoPermDeath 0x4060, SavegameCreatureTimeSinceDeath
        // 0x4061), 0 where it lacks it: CCCreature::LoadFromStruct (0x006BE980) stores each only where the struct has it
        // and it is set (the tests before 0x006BF699), else the creature keeps what its template gave.
        uint8_t has_no_perm_death, has_time_since_death;
        int32_t body_bag_id; // the creature's body bag (SavegameCreatureBodybagId, +0x790), -1 for none
        int32_t stealth, can_level_up;
        uint8_t controllable, interactive, trackable, non_party;
        int32_t follower_substate;
        uint8_t follower_locked, follower_follow;
        float roam_radius;
        float roam_center[3];
        const char *pool_name;
        int32_t pool_available; // the pool member's availability byte (0x405F): -1 where the save has none, else 0 or 1
        int32_t has_stats; // 0: the template's stats stay
        const int32_t *spells;
        uint32_t spell_count;
        const int32_t *talents;
        uint32_t talent_count;
        const int32_t *skills;
        uint32_t skill_count;
        const int32_t *modal_abilities;
        uint32_t modal_ability_count;
        const dl_sv_stat *stats;
        uint32_t stat_count;
        const dl_sv_stat *heroic_stats;
        uint32_t heroic_stat_count;
        const dl_sv_stat *heroic_party_stats; // SavegameHeroicPartyStatList (16352): the party-wide set, in the hero's record only
        uint32_t heroic_party_stat_count;
        const dl_sv_quickslot *quickslots; // the five quick bars' slots, each with its bar
        uint32_t quickslot_count;
        uint8_t has_quickbar;      // a CPS1: the party's per-member data, with the quick bars
        int32_t current_quickbar;  // SavegameCurentQbar (16317), 0 where absent
        uint8_t quickbar_locked;   // SavegameLockQbar (16318)
        uint8_t auto_level_up;     // SavegameAutoLevelUp (16329), a signed byte: 0 off, 1 on, 2 forced (0x0062C3D0)
        const char *module_names;     // the party creature's module list (16339), "" where absent
        const char *module_overrides; // its override list (16340)
        int32_t has_appearance_type, appearance_type;
        int32_t has_appearance_gender, appearance_gender;
        int32_t has_appearance_original, appearance_original;
        float gore;
        uint8_t decapitated;
        const uint8_t *heraldry;
        uint32_t heraldry_count;
        const char *morph_name;
        int32_t equipment_set;
        const dl_sv_item *equipment;
        uint32_t equipment_count;
        const dl_sv_item *backpack;
        uint32_t backpack_count;
        const dl_sv_item *plot_items;
        uint32_t plot_item_count;
        int32_t money;
        const dl_sv_effect *effects;
        uint32_t effect_count;
        const struct dl_sv_var *vars;
        uint32_t var_count;
        const uint8_t *morph; // the hero's head, an embedded morph file
        uint32_t morph_size;
        const char *sound_set;
        const int32_t *class_ranks; // pairs of class id and rank
        uint32_t class_rank_count;
        const dl_sv_command *commands; // SavegameCommandList: the queue
        uint32_t command_count;
        const dl_sv_command *current_command; // the action queue's current command; null for none
        const dl_sv_subaction *subactions; // the action queue's, with the current command
        uint32_t subaction_count;
        int32_t has_action_queue; // the save has a CAQ1 (its list may be empty)
        const dl_sv_tactics *tactics; // null where the save has no table (SavegameTacticsHasTable is 0 or absent)
        uint8_t items_scaled; // SavegameCreatureItemsScaled (16474), the creature's ItemsScaled byte +0xCC4; 0 where absent
        // The hero's portrait camera (CRP1's SavegamePlayerPortrait*, 16332 to 16338): pitch, yaw, tint, expression,
        // distance, position H, position V; has_portrait 0 where the save has no distance.
        int32_t has_portrait;
        float portrait[7];
    } dl_sv_creature;

    typedef struct dl_sv_placeable
    {
        uint8_t plot_giver;
        uint32_t id;
        const char *template_resref;
        const char *tag;
        float position[3];
        float orientation[4];
        int32_t state;
        uint8_t useable, active, immortal, plot;
        float health, max_health;
        const char *event_script;
        const dl_sv_item *items;
        uint32_t item_count;
        int32_t has_max_items, max_items; // MaxItems (16226); has: the record keeps it (ListItemLocation::LoadItemList 0x007CA990)
        int32_t treasure_group, rank, team, pick_lock;
        uint8_t trap_detected;
        int32_t has_detect_check, detect_check; // SavegameObjectDCDetectCheck (16260, +0x644); has: the record keeps it
        int32_t has_disarm_check, disarm_check; // SavegameObjectDCDisarmCheck (16261, +0x648)
        int32_t has_name_strref;
        uint32_t name_strref;
        uint8_t body_bag;
        int32_t lootable_object; // a body bag's creature (SavegamePlaceableLootableObject, +0x664), -1 for none
        int32_t lootable_appearance; // its creature's appearance (SavegameObjectLootableCreatureAppearanceType, +0x668), -1 for none
        int32_t has_interaction_radius; // SavegameObjectInteractionRadius (16262, +0x3CC); has: the record keeps it
        float interaction_radius;
        const dl_sv_effect *effects;
        uint32_t effect_count;
        const struct dl_sv_var *vars;
        uint32_t var_count;
        const dl_sv_command *commands;
        uint32_t command_count;
        const dl_sv_command *current_command;
        const dl_sv_subaction *subactions;
        uint32_t subaction_count;
        int32_t has_action_queue;
    } dl_sv_placeable;

    // A SND1 (exe 0x007C2970 writes it, 0x007C2BE0 reads it): a sound object of an area, or of a sounds region (TRAV), as
    // left. The engine reads every field (a missing one is 0) and makes the object from the struct alone. The orientation's
    // w is written as 1.0 whatever it is (0x007C2970); `tag` is SoundTag (16900), which overrides the object's tag, and
    // `name` the event's path (SoundName 16902).
    typedef struct dl_sv_sound
    {
        uint32_t id;
        const char *tag;
        const char *name;
        float position[3];
        float orientation[4];
        int32_t active;
        float volume, pitch;
        int32_t fade_in, fade_out;
        float max_distance_mult, cone_inside, cone_outside, cone_volume;
        int32_t priority, occludable;
    } dl_sv_sound;

    // An AOE1 (CCAreaOfEffectObject::ReadFields 0x007E5060 over the save's struct; DAOLib dev/SAVE_WRITER.md, "AOEs").
    typedef struct dl_sv_aoe
    {
        uint32_t id;
        float position[3];
        float orientation[4];
        const char *event_script;
        const char *tag;
        int32_t row;
        uint8_t shape;
        float radius, width, length;
        int32_t creator;
        uint32_t duration_ms;
        int32_t duration_type;
        uint8_t linked;
        int32_t ability;
        int32_t flags;
        uint8_t stationary;
    } dl_sv_aoe;

    typedef struct dl_sv_trigger
    {
        uint32_t id;
        const char *kind; // TRGR, TRTP, TRAT, TRAR, TRAV or TRAM
        const char *template_resref;
        const char *tag;
        float position[3];
        float orientation[4];
        uint8_t active;
        const char *event_script;
        // SavegameAreaTriggerGeometry (16101): each point less the trigger's Position, x, y and z of each (point_count
        // of them), in a read and a write alike.
        const float *geometry;
        uint32_t point_count;
        const struct dl_sv_var *vars;
        uint32_t var_count;
        const dl_sv_command *commands;
        uint32_t command_count;
        const dl_sv_command *current_command;
        const dl_sv_subaction *subactions;
        uint32_t subaction_count;
        int32_t has_action_queue;
        // The audio triggers' fields (CCTriggerAudioReverb::LoadFromStruct 0x0079A9D0, CCTriggerAudioVolume 0x0079AB40 with
        // LoadSoundListFromSave 0x0079A620, CCTriggerAudioMusicVolume 0x0079AAA0): a reverb or sounds region's preset, a
        // sounds region's sound objects, a music region's states and delays (seconds, as the save holds them). A `has_`
        // of 0 is a field the trigger's kind does not have.
        int32_t has_reverb;
        const char *reverb;
        const dl_sv_sound *sounds;
        uint32_t sound_count;
        int32_t has_music;
        int32_t music_enter_state, music_exit_state;
        float music_enter_delay, music_exit_delay;
        // SavegameAreaTriggerType (16112), the class the engine makes (CCTrigger::Create 0x0067A690): 0 TRGR, 1 TRAT,
        // 2 TRTP, 3 TRAR, 4 TRAV, 5 TRAM (a read gives 0 for none, as the load reads it); -1 in a write where it is not known.
        int32_t type;
    } dl_sv_trigger;

    typedef struct dl_sv_waypoint
    {
        uint32_t id;
        const char *tag;
        float position[3];
        float orientation[4];
        uint8_t active;
        int32_t has_map_note;
        uint8_t map_note_enabled;
        int32_t map_note_type;
        uint32_t map_note_text; // a string reference, 0xFFFFFFFF for none
    } dl_sv_waypoint;

    // An STO1 (exe 0x007EB510 writes it, 0x007EC0B0 reads it; DAOLib dev/SAVES.md): a store as left. The engine reads no
    // ObjectID for a store (it gets a new one at each load) and no variables (the struct has none); a value the save
    // lacks is the template's (`has_` 0), and the buy lists are appended to the template's.
    typedef struct dl_sv_store
    {
        uint32_t id;
        const char *template_resref;
        const char *tag;
        float position[3];
        const char *event_script;
        int32_t has_markup, markup;
        int32_t has_markdown, markdown;
        int32_t has_gold, gold; // copper, -1 infinite
        int32_t has_max_buy_price, max_buy_price; // -1 no limit
        const uint32_t *will_not_buy; // base item rows
        uint32_t will_not_buy_count;
        const uint32_t *will_only_buy;
        uint32_t will_only_buy_count;
        const dl_sv_item *items;
        uint32_t item_count;
        int32_t has_max_items, max_items;
    } dl_sv_store;

    typedef struct dl_sv_area
    {
        const char *tag;
        uint32_t id;
        const dl_sv_placeable *placeables;
        uint32_t placeable_count;
        const dl_sv_creature *creatures;
        uint32_t creature_count;
        const dl_sv_trigger *triggers;
        uint32_t trigger_count;
        const dl_sv_waypoint *waypoints;
        uint32_t waypoint_count;
        const uint32_t *rooms_viewed;
        uint32_t room_viewed_count;
        const dl_sv_effect *effects;
        uint32_t effect_count;
        const struct dl_sv_var *vars;
        uint32_t var_count;
        uint32_t aoe_count, store_count, sound_count;
        const uint8_t *explored; // SavegameAreaMap: bit y * W + x, least significant first
        uint32_t explored_size;
        const dl_sv_store *stores; // store_count of them
        int32_t min_creature_importance; // AreaMinImportance (16020): the area's filter when it was saved
        const dl_sv_sound *sounds; // sound_count of them (SavegameAreaSounds 16019)
        const dl_sv_aoe *aoes;     // aoe_count of them (SavegameAreaAOEs 16013)
        // Whether the model holds the area's every list (always in a read): a write then gives the triggers, waypoints and
        // areas of effect as the model has them, dropping the file's it lacks, and keeps them where not.
        int32_t whole;
        // Whether min_creature_importance is the model's to write (a read always has it): the area's +0x23C written as
        // AreaMinImportance by CCArea::WriteToSave (0x00683C80, 0x00684092); not set, the file's stays.
        int32_t has_min_creature_importance;
    } dl_sv_area;

    typedef struct dl_sv_quest
    {
        const char *resref;
        const char *parent;
        const char *group;
        uint8_t completed;
        int32_t has_title;
        uint32_t title;
        int32_t has_text;
        uint32_t text;
        uint8_t updated;       // changed since the player last looked
        const char *area_tag;  // the tag of the area the quest sends the player to ("" for none)
        const char *offer_id;  // the quest's SavegameJournalOfferID ("" when the save has none)
    } dl_sv_quest;

    typedef struct dl_sv_group
    {
        int32_t id;
        const int32_t *hostiles;
        uint32_t hostile_count;
    } dl_sv_group;

    typedef struct dl_sv_plot_action
    {
        int32_t id, state, count, updated;
    } dl_sv_plot_action;

    typedef struct dl_sv_pin
    {
        const char *map;
        const char *tag;
        int32_t state;
        int32_t activated; // field 16792, the pin's "activated once" flag
        int32_t flash; // field 16789 (0x4195) == 1: the pin's flash attribute (+0x1A8, MapLocation::LoadFromSave 0x007F7090)
        uint32_t name_strref; // field 16798 (0x419E): the pin's saved name; 0xFFFFFFFF when its text is empty (not applied)
        int32_t last_state; // field 16793 (0x4199): the pin's LastState (+0x98), read by MapLocation::LoadFromSave 0x007F7090
                            // (0x007F7198) and written by MapLocation::SaveToStruct 0x007F6B60 (0x007F6BF7)
    } dl_sv_pin;

    typedef struct dl_sv_point
    {
        float x, y; // SavegameWorldmapMapTravelPointX, Y (16794, 16795)
    } dl_sv_point;

    typedef struct dl_sv_wm_map
    {
        const char *tag;    // SavegameWorldmapMapTag (16784)
        const char *player; // SavegameWorldmapMapPlayerLoc (16785): the area string (+0x158) of the player's pin, "" for none
        const dl_sv_point *before; // SavegameWorldmapMapTravelPathBefore (16796): the route up to a random encounter
        uint32_t before_count;
        const dl_sv_point *after; // SavegameWorldmapMapTravelPathAfter (16797): the route after it
        uint32_t after_count;
    } dl_sv_wm_map;

    typedef struct dl_sv_destination
    {
        const char *tag;
        const char *const *guids;
        uint32_t guid_count;
    } dl_sv_destination;

    // A group of the journal's PlotGroups (the GROU list, 16525: 0x408D; Journal::ReadFromSave 0x006F7290): its resref and the values
    // the load sets on it, its Priority (+0xD4, 16529), and whether it is open in the current and the completed list (+0xB4 and +0xC4)
    typedef struct dl_sv_journal_group
    {
        const char *resref;
        uint16_t priority;
        uint8_t open_in_current;
        uint8_t open_in_completed;
    } dl_sv_journal_group;

    typedef struct dl_sv_conv_line
    {
        uint32_t speaker; // the speaker's name strref, 0 for the player's line
        uint32_t text;    // the line's strref
        uint8_t reply;    // 1 for the player's
    } dl_sv_conv_line;

    // One of the journal's conversations (16517): its lines, in the order said.
    typedef struct dl_sv_conversation
    {
        const dl_sv_conv_line *lines;
        uint32_t line_count;
    } dl_sv_conversation;

    // A bark the ambient dialogue manager had under way (SavegameAmbientDialog*, 16530; CAmbientDialogManager::WriteToSave
    // 0x006FE900): its owner, its speaker, the conversation's resource and the strref of the line it is at.
    typedef struct dl_sv_ambient
    {
        uint32_t owner;
        uint32_t speaker;
        const char *conversation;
        uint32_t line;
    } dl_sv_ambient;

    typedef struct dl_sv_campaign
    {
        uint32_t id;
        const char *resource;
        int32_t creature_time_before_decay; // SavegameCreatureTimeBeforeDecay (16499): ms a corpse stays, 60000 by default
        const struct dl_sv_var *vars;
        uint32_t var_count;
        const char *entry_area;
        const char *entry_area_list;
        float entry_position[3];
        float entry_orientation[3];
        const dl_sv_group *groups;
        uint32_t group_count;
        const dl_sv_quest *active;
        uint32_t active_count;
        const dl_sv_quest *completed;
        uint32_t completed_count;
        const dl_sv_quest *bare; // the journal's third list (+0x44, 16522): parts filed before their quest
        uint32_t bare_count;
        const char *journal_marked; // the quest marked active (16510), "" for none
        uint32_t journal_story_text; // the journal's story text (16511, 0x407F; Journal+0x1A4), its strref, 0xFFFFFFFF for none
        const dl_sv_destination *destinations; // the journal's plot destinations (16513 to 16515)
        uint32_t destination_count;
        const dl_sv_conversation *conversations; // the journal's conversations (16516), the newest first
        uint32_t conversation_count;
        const dl_sv_journal_group *journal_groups; // the journal's PlotGroups (16525)
        uint32_t journal_group_count;
        const dl_sv_plot_action *plot_actions;
        uint32_t plot_action_count;
        uint8_t plot_actions_enabled;
        int32_t plot_actions_set; // the set shown (16842), 0 for none
        const char *world_map; // the primary map
        int32_t world_map_gui;
        const dl_sv_pin *pins;
        uint32_t pin_count;
        const dl_sv_wm_map *maps; // each map's player pin and route (MapObject's saver 0x007C61B0, loader 0x007C7DD0)
        uint32_t map_count;
        const char *world_map_secondary; // the secondary map (SavegameWorldmapSecondaryMap 16782), "" for none
        const struct dl_sv_ambient *ambient; // the ambient dialogue manager's barks (16530)
        uint32_t ambient_count;
        uint32_t world_map_last_pin; // the last pin clicked (SavegameWorldmapLastPinClicked 16791, WorldMap +0xB8)
    } dl_sv_campaign;

    typedef struct dl_sv_plot
    {
        const char *guid;
        uint32_t words[4];
    } dl_sv_plot;

    typedef struct dl_sv_approval
    {
        int32_t id, level;
        uint32_t desc_strref; /* 0xFFFFFFFF: none */
    } dl_sv_approval;

    // A PTIT (16288): an item the party took from a member or from its backpack, and where it goes back (CCParty +0x434).
    typedef struct dl_sv_stored_item
    {
        uint32_t item, owner, slot, weapon_set;
    } dl_sv_stored_item;

    typedef struct dl_sv_party
    {
        uint32_t id;
        const dl_sv_creature *pool;
        uint32_t pool_count;
        const dl_sv_item *backpack;
        uint32_t backpack_count;
        const dl_sv_item *plot_items;
        uint32_t plot_item_count;
        int32_t money;
        int32_t has_max_items, max_items; // MaxItems (16226); has: the record keeps it (0x007CA990)
        const int32_t *recipes;
        uint32_t recipe_count;
        uint32_t selected, leader;
        const dl_sv_approval *approvals;
        uint32_t approval_count;
        uint8_t hold_positions, run_in_drive_mode, quickbar_locked, auto_level_default;
        // Whether the file has each of those four fields: CCParty::Load (0x00637D50) applies each only where present.
        uint8_t has_hold_positions, has_run_in_drive_mode, has_quickbar_locked, has_auto_level_default;
        // The scripts' PP_GUI_STATUS (SetPartyPickerGUIStatus): 0 no use, 1 read only, 2 use (a save without it: 2).
        int32_t picker_gui_status;
        const dl_sv_plot *plots;
        uint32_t plot_count;
        const uint32_t *seen_lines;
        uint32_t seen_line_count;
        const char *const *unread_codex; // SavegameJournalUnreadCodexList (16521) of the plot manager's PLMR
        uint32_t unread_codex_count;
        // CCParty::Load 0x00637D50: the backpack's sort (16299, 0 where absent), the quick bar's expansion (16310, 0.0
        // where absent), the stored items (16288) and the ids of the newly acquired items (16290).
        int32_t backpack_sort;
        float quickbar_expand;
        const dl_sv_stored_item *stored_items;
        uint32_t stored_item_count;
        const uint32_t *new_items;
        uint32_t new_item_count;
    } dl_sv_party;

    typedef struct dl_sv_event
    {
        const char *kind; // EBAS or ESCR
        int32_t day, time;
        uint32_t caller, target;
        int32_t id;
        int32_t has_script;
        int32_t script_type;
        uint32_t script_creator, script_target;
        const char *script_name;
        dl_sv_data script_data;
    } dl_sv_event;

    // An add-in the save was made with (SavegameAddIns 16006, core's AddIn): its uid and its name in each AddInLanguage,
    // English first (an older save's string list gives the uid as each).
    typedef struct dl_sv_add_in
    {
        const char *uid;
        const char *names[10];
    } dl_sv_add_in;

    // One of the world database's id pools as a save holds it (SavegameWorldDatabase 16500): the pool's number and its last id.
    typedef struct dl_sv_id_pool
    {
        uint32_t group;
        uint32_t last_id;
    } dl_sv_id_pool;

    typedef struct dl_sv_top
    {
        dl_sv_campaign campaign;
        dl_sv_creature hero;
        // The save has a PartyList (16003); without one `party` is empty (GetPartyListStruct 0x00642F60 answers no struct).
        uint8_t has_party;
        dl_sv_party party;
        int32_t seconds_played;
        int32_t build;
        const char *const *area_tags;
        uint32_t area_tag_count;
        int32_t world_day, world_time;
        int32_t next_effect_id;
        uint32_t last_object_id; // the last id of the world database's group 0
        const dl_sv_event *events;
        uint32_t event_count;
        int32_t save_version; // SaveVersionInternal (16771), which a load needs at 0 or more (0x00645510)
        uint8_t cheat_used;   // SavegameCheatUsed (16007 = 0x3E87, VERS), set by SetCheatUsedFlag (0x00643570)
        float map_zoom;       // PLYR's SavegamePlayerMapZoom (16295)
        uint8_t map_legend;   // PLYR's SavegamePlayerMapLegend (16296)
        const dl_sv_add_in *add_ins; // SavegameAddIns (16006), read only: a write keeps the original's
        uint32_t add_in_count;
        const dl_sv_id_pool *id_pools; // every pool the save holds, in file order, read only
        uint32_t id_pool_count;
    } dl_sv_top;

    // The save in a .das's bytes (core's savegame::Read); null if they are not a save with a hero, with the
    // reason in dl_last_error.
    dl_save *dl_save_open(const uint8_t *data, size_t len);
    void dl_save_free(dl_save *save);
    const dl_sv_top *dl_save_top(const dl_save *save);
    // The area of that tag (compared without regard to case), read whole; null if the save keeps none.
    dl_save_area *dl_save_area_read(const dl_save *save, const char *tag);
    const dl_sv_area *dl_save_area_view(const dl_save_area *area);
    void dl_save_area_free(dl_save_area *area);

    // A save's metadata (<name>.das.met, core's SaveMeta): what the load screen shows, its text as UTF-8 and whole. The
    // engine holds every one of these strings at any length (`SaveGame::WriteMetadata` 0x00648110 sets each with
    // `Gff4::BlockRef::SetStringById` from a wstring or a LocString's text), so none is cut to a buffer here.
    typedef struct dl_save_meta
    {
        int32_t seconds_played, level, character_class, gender, race, background;
        const char *area;
        const char *character;
        const char *name;
        // The journal's story so far (16511, `SaveLoadProxy::ReadMetaStoryText` 0x006CC270), read only: a write leaves the
        // file's.
        const char *story;
        // The modules the save was made in (16809, "single player;") and their overrides (16810, "SP;"), which
        // `SaveLoadProxy::RefreshHeroes` (0x006CFB60) reads for the hero import; a write sets both when `modules` is not empty (as
        // `SaveGame::WriteMetadata` 0x00648110 does), else leaves the file's. The list grows by a module each time one is
        // played (`CreatureAbilities::GetModuleListWithCurrent` 0x0062A3B0 appends to a wstring), so it has no bound.
        const char *modules;
        const char *module_overrides;
    } dl_save_meta;

    // A save's metadata read (core's SaveMeta::Parse): its view's strings live as long as it does. Null if the bytes are
    // not a save's metadata, with the reason in dl_last_error.
    typedef struct dl_save_meta_read dl_save_meta_read;
    dl_save_meta_read *dl_save_meta_parse(const uint8_t *data, size_t len);
    const dl_save_meta *dl_save_meta_view(const dl_save_meta_read *meta);
    void dl_save_meta_free(dl_save_meta_read *meta);

    // -- A saved game written in the original's format (core's savegame::Write, DAOLib #221): the original's .das
    // bytes with Paragon's state, given as the views above (daolib-sys fills them from its Saved* model), laid over
    // what core read of them. An object is matched with the file's by its id; what Paragon does not carry stays as
    // the file has it, and an object of the views the file lacks is made, with a fresh id if its own is taken. The
    // areas given are laid over those of the original of the same tag. Null for an original that is not a save.
    typedef struct dl_save_written dl_save_written;
    dl_save_written *dl_save_write(const uint8_t *original, size_t len, const dl_sv_top *top, const dl_sv_area *areas,
                                   uint32_t area_count);
    const uint8_t *dl_save_written_bytes(const dl_save_written *w, size_t *len);
    // What could not be written (core's `unwritten`), one line each, and the notes of the mapping.
    const char *dl_save_written_report(const dl_save_written *w);
    // The object ids the written save holds more than once.
    const uint32_t *dl_save_written_duplicates(const dl_save_written *w, uint32_t *count);
    // Objects made, objects left out (gone from the views), objects given a fresh id, and members not written.
    void dl_save_written_counts(const dl_save_written *w, uint32_t *created, uint32_t *removed, uint32_t *renumbered,
                                uint32_t *unwritten);
    void dl_save_written_free(dl_save_written *w);
    // A save with nothing in it (core's savegame::Blank), as the bytes of a written save: to give dl_save_write as
    // `original` for a game that was not loaded from a save. Null if core made none.
    dl_save_written *dl_save_blank(void);
    // The metadata of a save written: the original's .das.met, or with len 0 core's blank metadata (SaveMeta::Blank), with
    // the time played, level, area, name, character, class, gender, race and background set. A null string is written
    // as empty; `story` is not read.
    dl_save_written *dl_save_meta_write(const uint8_t *original, size_t len, const dl_save_meta *meta);

    // -- An area's colour grade, as its row of areadata.gda (Area Data) gives it, read by
    // lib-agent in play and in the exe (2026-10-17): the curve texture the frame's last pass
    // (da_hsvmatrix) reads per channel, and the HSV values written over the pass's own.

    typedef struct dl_area_grade
    {
        char curve[64];     // ColorCurves: the texture's name (cc_bhm100); "" where the row has none
        float brightness;   // HSVBrightness
        float contrast;     // HSVContrast
        float hue;          // HSVHue, degrees
        float saturation;   // HSVSaturation
    } dl_area_grade;

    // The grade of the area whose AREA_ID is `area` (the area's local int); 0 if the table or the
    // row is not there.
    int dl_area_grade_of(const dl_index *index, int32_t area, dl_area_grade *out);

    // -- A data table's number (core's GdaFile): the cell of the row whose ID is `id` in the column
    // named `column`, from the table file the game takes (its base file; a merged table's other
    // parts are not read here). 0 if there is no such table, row or column, or the cell is text.
    int dl_table_number(const dl_index *index, const char *table, int32_t id, const char *column, double *out);

    // -- A texture's picture (core's dds::Decode), for converting it to another layout.

    // Decodes a DDS file's largest picture (side_most 0) or the largest no more than side_most
    // pixels a side, as rows of red, green, blue, alpha from the top. With normals, a normal map
    // in the game's layout (x in alpha, y in green) comes out as x, y, z in red, green and blue
    // (core's dds::Normals).
    dl_image *dl_image_decode(const uint8_t *data, size_t len, uint32_t side_most, int normals);
    void dl_image_free(dl_image *image);
    uint32_t dl_image_width(const dl_image *image);
    uint32_t dl_image_height(const dl_image *image);
    const uint8_t *dl_image_pixels(const dl_image *image); // width * height * 4 bytes

    // -- A visual effect (core's effect::RowOf and effect::EffectOf, DAOLib #181, dev/EFFECTS.md):
    // the visual effects table's row (table 8) naming its model and tree, and the model's nodes,
    // each with its transform, its exports (what a clip's channels drive) and what its kind makes
    // it: an emitter ("nemt") with every parameter and its age map, a point light ("nplt"), a
    // crust hook ("crst"). Any model hierarchy parses: a creature's gives its own crust hooks.

    typedef struct dl_effect_row
    {
        int64_t id;
        char label[64];
        char type[8];   // "D" duration, "F" fire and forget, "T", "C"
        char model[64]; // ModelName, without .mmh, as written; "" for none
        char tree[64];  // BlendTreeName, without .anb; "" for none
        int32_t crust;  // CrustEffect
        int32_t fixed_orientation;
        int32_t align_to_ground;
        int32_t pause_animate;
        char sound_impact[128];
        char sound_duration[128];
        char sound_cessation[128];
        // ModelName1 to 3 with Size1 to 3, those that name a model (core's Row::sizes): what the
        // engine loads, by the owner's size (it never reads ModelName).
        uint32_t model_count;
        char models[3][64];
        float sizes[3];
        char tint[32]; // Tint as written: "0xAARRGGBB" or decimal; "" or "0" for none
        int32_t show_in_paper_doll; // ShowInPaperDoll: the paperdoll copies the effect (CopyEquipmentToPaperCreature 0x007B8950)
    } dl_effect_row;

    // The row of the visual effects table the game takes for `id`; 0 for none.
    int dl_effect_row_of(const dl_index *index, int64_t id, dl_effect_row *out);

    typedef struct dl_effect_item
    {
        int32_t parent; // the item's index of its parent node, -1 for a top node
        float translation[3];
        float rotation[4]; // x, y, z, w
        float scale;       // 1 where the file has none
        int32_t crust_hook; // a "crst"'s MMHNodeCrustHookID, else -1
        int32_t has_emitter;
        int32_t has_light;
        uint32_t export_count;
    } dl_effect_item;

    // An emitter's numbers and switches, as core's effect::Emitter names them (angles in degrees as
    // the file has them, rotation speeds in revolutions a second).
    typedef struct dl_emitter
    {
        uint32_t type; // 0 emits at its rate, 1 a burst an event arms
        float birth_rate, birth_rate_range;
        float life, life_range;
        float scale_range;
        float initial_speed, initial_speed_range;
        float acceleration;
        float initial_rotation, initial_rotation_range;
        float initial_rotation_speed, initial_rotation_speed_range;
        float rotational_acceleration;
        float inv_movement_spread_update_delay;
        float spawn_spread_x, spawn_spread_y;
        float movement_spread_x, movement_spread_y;
        float gravity_multiplier;
        float world_axis_acceleration[3];
        int32_t object_space_acceleration;
        int32_t birth_rate_per_meter;
        int32_t link_particles_together;
        int32_t update_only_when_visible;
        int32_t inherit_velocity_instead_of_pos;
        uint32_t orientation_behavior;
        uint32_t particle_inheritance;
        uint32_t flipbook_type;
        float flipbook_frames_per_second;
        uint32_t flipbook_rows, flipbook_columns;
        int32_t flipbook_random_start_frame;
        float target_attraction, target_radius;
        int32_t kill_particle_when_target_hit;
        int32_t has_mesh_particle; // a mesh particle's model is named (dl_effect_emitter_text 2)
        float age_map_colour_multiplier[4];
        float age_map_scale_x_multiplier, age_map_scale_y_multiplier;
        uint32_t age_key_count;
        // Its spawn volume: -1 none, 0 a mesh, 1 a sphere, 2 a cylinder, 3 a box.
        int32_t volume_type;
        int32_t spawn_within_volume;
        int32_t invert_volume_normals;
        int32_t normals_as_direction;
        float volume_radius;
        float cylinder_length;
        float cylinder_axis[3];
        float box_min[3], box_max[3];
        uint32_t uv_distribution_size; // a ribbon's v repeats every so many joints; 0 the whole
        uint32_t lod;                  // MMHNodeEmitLod: its distance fade's class, 0 to 2
        int32_t use_variation_tint;    // MMHUseVariationTint: the effect's tint is its colour multiplier
        // Its first attachment ("emat": what its particles are born on): 0 none, else the type (1 the owner's
        // physics shapes, 4 a scene-level source); whether they are born on the surface, and fly along the normal.
        int32_t attach_type;
        int32_t attach_surface;
        int32_t attach_use_normal;
        // MMHEmitterIsPhysicsEmitter and its contact's numbers (blueprint +0x130 bit 0, +0x2A4, +0x2A8).
        int32_t is_physics_emitter;
        float bounciness, friction;
        // A mesh particle's axes (blueprint +0x2D0 and +0x2E0: UpAxis 6302, RollAxis 6303).
        float mesh_up_axis[3], mesh_roll_axis[3];
        // MMHNodeEmitCanParticlesSplat, and its splat's width (+0x210; 0 with no splat).
        int32_t spawn_direction_tracks_target;
        int32_t can_particles_splat;
        float splat_width;
    } dl_emitter;

    // An age map key: the share of a particle's life, its scale x and y, its colour r, g, b, a.
    typedef struct dl_age_key
    {
        float life_elapsed;
        float scale_x, scale_y;
        float colour[4];
    } dl_age_key;

    typedef struct dl_effect_light
    {
        float colour[4];
        float radius;
        float intensity_variation, intensity_period, intensity_period_delta;
        uint32_t affect_domain;
        int32_t use_variation_tint; // its colour times the effect's tint
    } dl_effect_light;

    dl_effect *dl_effect_parse(const uint8_t *data, size_t len);
    void dl_effect_free(dl_effect *effect);
    float dl_effect_presimulate_time(const dl_effect *effect); // seconds
    // The remote material the effect lays on what it is a crust of (MMHRemoteMaterial*, but not its decal's name,
    // which is White.dds in the 23 models that have one): its tint, fresnel falloff, inverted fresnel and alpha;
    // 0 where the model has none.
    int dl_effect_remote_material(const dl_effect *effect, float tint[4], float *falloff, int32_t *invert,
                                  float *alpha);
    // The remote material's decal (MMHRemoteMaterialDecalName), "" where it names none: White.dds for most models,
    // rock_body for fxa_crt_pet_c (Rock Armor's).
    const char *dl_effect_remote_decal(const dl_effect *effect);
    uint32_t dl_effect_item_count(const dl_effect *effect);
    // Items come in the model's node order, each before its children.
    int dl_effect_item_at(const dl_effect *effect, uint32_t item, dl_effect_item *out);
    const char *dl_effect_item_name(const dl_effect *effect, uint32_t item);
    const char *dl_effect_item_kind(const dl_effect *effect, uint32_t item); // "nemt", "crst", ...
    // An export's name ("rays_birthrate", what a clip's channel goes by) and what it drives (core's
    // effect::Parameter, the MMHExportTagVariableType).
    const char *dl_effect_export_name(const dl_effect *effect, uint32_t item, uint32_t at);
    uint32_t dl_effect_export_parameter(const dl_effect *effect, uint32_t item, uint32_t at);
    // An emitter's numbers; 0 for an item that is none.
    int dl_effect_emitter(const dl_effect *effect, uint32_t item, dl_emitter *out);
    // An emitter's text: 0 its material object (a .mao's name), 1 its material library, 2 its mesh
    // particle's model, 3 its user parameter's name, 4 its target's name, 5 its splat's material.
    const char *dl_effect_emitter_text(const dl_effect *effect, uint32_t item, uint32_t which);
    // An emitter's splat ("spla"): its numbers, 0 where it has none; its material through dl_effect_emitter_text 5, its
    // age map through dl_effect_emitter_splat_age_map.
    typedef struct dl_splat
    {
        float width, height;
        uint32_t samples_width, samples_height;
        float orientation_range;
        float life;
        uint32_t flipbook_type;
        float flipbook_frames_per_second;
        uint32_t flipbook_rows, flipbook_columns;
        int32_t flipbook_random_start_frame;
        int32_t hold_last_frame;
        float colour_multiplier[4];
        uint32_t age_key_count;
    } dl_splat;
    int dl_effect_emitter_splat(const dl_effect *effect, uint32_t item, dl_splat *out);
    int dl_effect_emitter_splat_age_map(const dl_effect *effect, uint32_t item, dl_age_key *out);
    // Writes an emitter's age map keys (age_key_count), in the file's order.
    int dl_effect_emitter_age_map(const dl_effect *effect, uint32_t item, dl_age_key *out);
    int dl_effect_light_of(const dl_effect *effect, uint32_t item, dl_effect_light *out);
    // A mesh spawn volume's own points (x, y, z each) and triangle list indices into them; returns
    // the point count, 0 for an emitter with no mesh volume.
    uint32_t dl_effect_volume_mesh(const dl_effect *effect, uint32_t item, const float **points,
                                   const uint16_t **indices, uint32_t *index_count);

    // -- A clip's events (<clip>.evt, core's clip::EventsOf): each its time in seconds, id,
    // target and the text it names (an effect's emitter).

    dl_events *dl_events_parse(const uint8_t *data, size_t len);
    void dl_events_free(dl_events *events);
    uint32_t dl_events_count(const dl_events *events);
    int dl_events_event(const dl_events *events, uint32_t at, double *time, uint32_t *id, uint32_t *target);
    const char *dl_events_text(const dl_events *events, uint32_t at);

    // -- Collision: DAOLib's collision::StaticPhysicsOf and ShapesOf supply decoded assets; CPU PhysX supplies
    // cooked mesh and analytic primitive queries, accelerated by the SDK's BVHs. A ray meets a shape when
    // (bits0 & mask) != 0. Points are the game's (z up). DAOLib dev/COLLISION.md.

    typedef struct dl_collision_hit
    {
        float point[3];
        float distance; // metres from the ray's start
        uint32_t bits0; // of the shape met
        int32_t prop;   // the placeable met (dl_collision_add_prop's result), -1 for the level
        int32_t room;   // the room id of the level's actor met (its record's EnvRoomID), -1 for none and placeables
        float normal[3]; // the unit normal of the triangle met, on its upper side
        int32_t sound;   // the level's actor met: its record's fourth word, a sound_geometry_mat_types row; a placeable's shape: its model's
        // sound material (MMHNodeSoundMaterial, Hierarchy::SoundMaterial); 0 otherwise
        // The ray report's edge angle in degrees (RaycastReportAll::onHit 0x00828400, record +0x30): for a sphere, box (at most 45)
        // or capsule, how close the ray passes to the shape's edge seen from its start; 0 for a mesh.
        float edge_angle;
    } dl_collision_hit;

    // -- A model's physics shapes (core's collision::ShapesOf over its .phy): what an effect's emitters are born on
    // (MMHShapeAllowEmitterSpawn, weighted by MMHShapeVolume). Positions and rotations are in the shape's node's frame,
    // the local pose the engine hands PhysX: the file's, with a capsule's own frame inside it (a turn of -pi/2 about x
    // and radius + height / 2 up its z, CapsuleShapePrototype 0x005AF440, SetShapeRadius 0x005AF750, SetShapeHeight
    // 0x005AF7E0, composed by 0x0081B420), so that a capsule lies along its y as PhysX's does.
    typedef struct dl_shape
    {
        int32_t kind; // 1 sphere, 2 box, 3 capsule, 4 convex, 5 mesh, 0 unknown
        float position[3];
        float rotation[4]; // x, y, z, w
        float dimensions[3]; // a box's half extents
        float radius, height;
        int32_t allow_emitter_spawn;
        float volume;
        uint32_t mask; // bits0, built from the MMHShapeCollisionMask* flags as the engine builds it (0x00589DB0)
    } dl_shape;

    // Null for bytes that are no .phy.
    dl_shapes *dl_shapes_parse(const uint8_t *phy, size_t len);
    void dl_shapes_free(dl_shapes *shapes);
    uint32_t dl_shapes_count(const dl_shapes *shapes);
    int dl_shapes_at(const dl_shapes *shapes, uint32_t at, dl_shape *out);
    // The name of the node the shape hangs under ("Chest1", "GOB").
    const char *dl_shapes_node(const dl_shapes *shapes, uint32_t at);

    // Stateless CPU PhysX primitives, posed in any one consistent coordinate frame.
    // A sphere's centre is a; a box's centre is a and half extents b; a capsule's
    // spine endpoints are a and b (equal for a sphere). Only a box uses rotation.
    typedef struct dl_geometry
    {
        int32_t kind; // 1 sphere, 2 box, 3 capsule
        float a[3], b[3], rotation[4]; // quaternion x, y, z, w
        float radius;
    } dl_geometry;
    // Surface-entry distance in metres, 0 when starting inside (SDK semantics).
    // Direction is normalized internally; reach 0 tests containment at from.
    // 0 return for a miss or invalid input.
    int dl_geometry_ray(const dl_geometry *geometry, const float from[3], const float direction[3], float reach,
                         float *distance);
    int dl_geometry_overlaps_sphere(const dl_geometry *geometry, const float centre[3], float radius);
    int dl_geometry_overlaps(const dl_geometry *a, const dl_geometry *b);

    dl_collision *dl_collision_new(void);
    void dl_collision_free(dl_collision *collision);
    // Adds a level's static shapes from an .opf's bytes; returns the shapes made, -1 and an error
    // for what core cannot read (an .arl's binary stream gives records alone).
    int64_t dl_collision_add_level(dl_collision *collision, const uint8_t *opf, size_t len);
    // Adds a placeable's shapes from its model's .phy, placed at `at` turned by the quaternion
    // `turn` (x, y, z, w); returns its id, -1 for a model with no shapes. `mmh` (null or empty for none) is the model's
    // hierarchy: each shape is taken in the frame of the model node it hangs under.
    int64_t dl_collision_add_prop(dl_collision *collision, const uint8_t *phy, size_t len, const uint8_t *mmh,
                                  size_t mmh_len, const float at[3], const float turn[4]);
    // A SpeedTree collision object as the DLL gives it (CSpeedTreeRT::GetCollisionObject): kind 0 sphere, 1 capsule,
    // 2 box; dimensions a sphere's radius, a capsule's radius and height, a box's three; angles in degrees.
    typedef struct dl_tree_object
    {
        int32_t kind;
        float position[3];
        float dimensions[3];
        float angles[3];
    } dl_tree_object;
    // One tree instance: its collision objects (not owned), its place, heading about z and scale.
    typedef struct dl_tree_instance
    {
        const dl_tree_object *objects;
        size_t count;
        float at[3];
        float yaw;
        float scale;
    } dl_tree_instance;
    // Adds the static actors SpeedTreeInstance::CreatePhysicsActor (0x005313E0) makes for each tree, one shape per
    // collision object at mask 0x01001020, to the level's solids; returns the shapes added.
    int64_t dl_collision_add_trees(dl_collision *collision, const dl_tree_instance *trees, size_t count);
    // Switches a placeable's shapes off and on (a door's state).
    void dl_collision_prop_enable(dl_collision *collision, uint32_t prop, int enabled);
    // The model nodes a placeable's kinematic shapes hang under (a cobj's MMHNodeCollisionObjType 1, a door's leaf),
    // lower case, each once: the count, and the name at `at` ("" past the end).
    uint32_t dl_collision_prop_node_count(const dl_collision *collision, uint32_t prop);
    const char *dl_collision_prop_node(const dl_collision *collision, uint32_t prop, uint32_t at);
    // Puts a placeable's kinematic shapes under `node` (lower case) where the node is now, its pose in the model given
    // as a quaternion `turn` (x, y, z, w) and a place `at`: a kinematic actor follows its node's world matrix on every
    // node update (ObjectNode::UpdateWorldTransform 0x0055E9D0 -> PhysicsActor::SetGlobalPose 0x0081E860; DAOLib
    // dev/COLLISION.md section 2), so through its state's animation.
    void dl_collision_prop_set_node_pose(dl_collision *collision, uint32_t prop, const char *node, const float turn[4],
                                         const float at[3]);
    // Writes `mask` over every one of a placeable's shapes' groups masks (PhysicsActor::SetGroupsMask 0x0081E5F0, as a
    // door's CCPlaceable::SetCollisionBlocking 0x0074D350 does); 0 gives each shape its own again.
    void dl_collision_prop_set_mask(dl_collision *collision, uint32_t prop, uint32_t mask);
    // The OR of a placeable's shapes' own masks (the engine's placeable +0x6D8); 0 for no such placeable.
    uint32_t dl_collision_prop_own_mask(const dl_collision *collision, uint32_t prop);
    // The box shapes of a placeable whose own groups mask has a bit of `mask_bit` and whose trigger twin
    // a creature's capsule overlaps: each box with `margin` added to every half-extent (CCPlaceable::AddToScene 0x0074F7A0
    // -> PhysicsActor::CreateTriggerShapes 0x00820120, 0.2). Writes the shapes' indexes among the prop's solids to `out`,
    // up to `capacity`; returns how many overlap.
    uint32_t dl_collision_prop_trigger_overlaps(const dl_collision *collision, uint32_t prop, const float feet[3],
                                                float radius, float height, float centre_above, float margin,
                                                uint32_t mask_bit, uint32_t *out, uint32_t capacity);
    // Actual asset mesh triangles; analytic primitives do not generate proxy triangles.
    uint64_t dl_collision_triangle_count(const dl_collision *collision);
    // Whether any of the level's own shapes (not the placeables') meets a ray of this mask.
    int dl_collision_level_meets(const dl_collision *collision, uint32_t mask);
    // The nearest hit of the segment from -> to; 1 with `hit` written, else 0.
    int dl_collision_cast(const dl_collision *collision, const float from[3], const float to[3], uint32_t mask,
                          dl_collision_hit *hit);
    // Whether a creature's capsule at `feet` overlaps a shape the mask meets (Physics::PhysicsScene::OverlapCapsule
    // 0x0082EC20, asked by 0x006B1600; DAOLib dev/COLLISION.md section 5, #233): a vertical capsule of `radius` whose
    // cylinder is `height` long and whose centre is `centre_above` over the feet. Spheres, boxes and capsules count as
    // solids, so a capsule wholly inside one overlaps it; a mesh is met by its triangles. A placeable's shapes count
    // while it is enabled. 1 for an overlap, else 0.
    int dl_collision_overlap_capsule(const dl_collision *collision, const float feet[3], float radius, float height,
                                     float centre_above, uint32_t mask);
    // Whether a sphere at `centre` of `radius` overlaps a shape the mask meets (Physics::PhysicsScene::OverlapSphere
    // 0x0082E980, as World::OverlapSphereNearest 0x006493E0 asks it): shapes as dl_collision_overlap_capsule's, a mesh
    // by its triangles alone (the capsule query's box test is not the sphere's). 1 for an overlap, else 0.
    int dl_collision_overlap_sphere(const dl_collision *collision, const float centre[3], float radius, uint32_t mask);
    // A capsule of `radius` from `from` to `from` + (0, 0, `height`) swept along `to` - `from` against the shapes the mask
    // meets (Physics::PhysicsScene::SweepCapsule 0x0082F600, as the explore camera casts it through 0x006490B0 with a
    // height of 0.1 m; DAOLib dev/COLLISION.md section 6): 1 with `centre` the swept segment's point that touched first,
    // where it touches (to within a millionth of the sweep), `from` itself where it overlaps there, else 0. Shapes as
    // dl_collision_overlap_capsule's.
    int dl_collision_sweep_capsule(const dl_collision *collision, const float from[3], const float to[3], float radius,
                                   float height, uint32_t mask, float centre[3]);
    // Where a capsule first touches anything, for a character controller's sweep (the nearest of what it meets,
    // as PhysX's `CollideGeoms` keeps it; crates/paragon/src/ground/controller.rs, DAOParagonEngine #72): the capsule
    // from `p0` to `p0` + (0, 0, height) of `radius` moved by `motion`, against the shapes the mask meets (as
    // dl_collision_overlap_capsule takes them) and against `count` other capsules, five floats each (its p0 x, y, z,
    // its height up from p0, its radius). 1 with `hit` the earliest touch, else 0. Geometry sweeps use the pinned
    // CPU PhysX SDK (#306); a contact at distance 0 is ignored, preserving the controller's no-recovery policy.
    typedef struct dl_sweep_hit
    {
        float t;               // along the motion: 0 at its start, 1 at its end
        float point[3];        // the touch, on the shape's surface
        float normal[3];       // unit, out of the surface toward the capsule
        uint32_t bits0;        // the shape's mask; 0 for another capsule
        int32_t other;         // which of `others` was touched; -1 for a shape of the scene
        int32_t starts_inside; // the capsule touched it at its start (t is 0)
    } dl_sweep_hit;
    int dl_collision_sweep_first(const dl_collision *collision, const float p0[3], float height, float radius,
                                 const float motion[3], uint32_t mask, const float *others, uint32_t count,
                                 dl_sweep_hit *hit);
    // A sphere of `radius` at `centre` moved by `motion` against the level's static shapes alone, whatever their bits0
    // (mask 0xFFFFFFFF) and not the placeables': an effect's physics particle collides with the statics (group 5) and
    // nothing else, never a creature, a placeable or another particle (DAOLib dev/COLLISION.md section 7, d141ece;
    // collision::SweepAll over StaticPhysics). 1 with `hit` the earliest touch past the start (as sweep_first drops a
    // touch at distance 0); 2 with `hit` t 0 and its normal up where the sphere already overlaps a shape at its start
    // (the normal PhysX 2.8 reports there is unread, inferred); else 0. A zero `motion` asks only the overlap.
    int dl_collision_sweep_static(const dl_collision *collision, const float centre[3], float radius,
                                  const float motion[3], dl_sweep_hit *hit);
    // Unmodified SDK PxCapsuleController::move, in DAO's z-up coordinates.
    // The scene is initialized lazily and invalidated when collision shapes/door masks change.
    typedef struct dl_controller_move
    {
        float centre[3], radius, height, motion[3];
        float step, skin, slope, min_distance, dt;
        uint32_t mask;
    } dl_controller_move;
    // Other controllers: p0 x/y/z, height, radius as in sweep_first.
    // 1 on success, centre/flags written; 0 and last_error on failure. Flags are SDK sides=1/up=2/down=4.
    int dl_collision_controller_move(dl_collision *collision, const dl_controller_move *move, const float *others,
                                      uint32_t count, float centre[3], uint32_t *flags);
    // The rooms IAreaLayout::RoomAt (0x005D1E00) considers at a point: a ray down from 2 m above `at` under the static
    // geometry's mask, each hit in order whose actor has a room id and whose shape's groups lack bit 2 (Placeables), the
    // ids written up to capacity; returns how many. The engine takes the first its room list holds (GetRoomById 0x005CFAF0),
    // else the layout chunk.
    uint32_t dl_collision_room_hits(const dl_collision *collision, const float at[3], int32_t *rooms,
                                    uint32_t capacity);
    // The first of those, -1 when there is none.
    int32_t dl_collision_room_at(const dl_collision *collision, const float at[3]);
    // Every hit along the segment, nearest first, up to capacity; returns how many.
    uint32_t dl_collision_cast_all(const dl_collision *collision, const float from[3], const float to[3],
                                   uint32_t mask, dl_collision_hit *hits, uint32_t capacity);
    // The same, but a triangle seen from its back is no hit: a mesh shape is single-sided to a ray and a solid is hit
    // from outside only (the cursor's ray; inferred, PhysX 2.8's NX_MESH_DOUBLE_SIDED off).
    uint32_t dl_collision_cast_all_front(const dl_collision *collision, const float from[3], const float to[3],
                                         uint32_t mask, dl_collision_hit *hits, uint32_t capacity);

    // -- Sound (#30). An area's music preset (`music\Mage Origin`: a project and an event group of
    // music.fev), its reverb preset, its sound objects (a SoundList entry: an event's path, placed)
    // and a trigger's: a reverb or sounds region's preset and sounds, a music region's states.
    typedef struct dl_area_sound
    {
        float at[3];
        float turn[4];
        int32_t active;
        float volume; // decibels
        float pitch;
        int32_t fade_in; // ms
        int32_t fade_out;
        float max_distance_mult;
        float cone_inside;
        float cone_outside;
        float cone_volume;
        // Which of the four above the struct holds (the others read 0, as the engine reads them): bit 0 MaxDistanceMult,
        // 1 ConeInside, 2 ConeOutside, 3 ConeVolume.
        int32_t present;
        int32_t priority;
        int32_t occludable;
        int32_t object_id; // the SoundList entry's ObjectId (CCArea::ReadSoundList 0x0067DA40); -1 where it has none
    } dl_sound_object;

    typedef struct dl_area_music_trigger
    {
        int32_t enter_state;
        int32_t enter_delay_ms;
        int32_t exit_state;
        int32_t exit_delay_ms;
    } dl_area_music_trigger;

    const char *dl_area_music_preset(const dl_area *area);
    const char *dl_area_reverb_preset(const dl_area *area);
    uint32_t dl_area_sound_count(const dl_area *area);
    int dl_area_sound(const dl_area *area, uint32_t at, dl_sound_object *out);
    const char *dl_area_sound_event(const dl_area *area, uint32_t at);
    const char *dl_area_sound_tag(const dl_area *area, uint32_t at);
    uint32_t dl_area_trigger_sound_count(const dl_area *area, uint32_t trigger);
    int dl_area_trigger_sound(const dl_area *area, uint32_t trigger, uint32_t at, dl_sound_object *out);
    const char *dl_area_trigger_sound_event(const dl_area *area, uint32_t trigger, uint32_t at);
    const char *dl_area_trigger_reverb(const dl_area *area, uint32_t trigger);
    int dl_area_trigger_music(const dl_area *area, uint32_t trigger, dl_area_music_trigger *out);

    // -- An FMOD event project (.fev; core's fev::ProjectOf): events by index in file order, each
    // with its path, fixed properties, parameters, layers of sound-definition instances and the
    // definitions' entries (a wave: its bank and sample index).
    typedef struct dl_fev dl_fev;

    typedef struct dl_fev_event_info
    {
        float volume; // linear
        float pitch;  // octaves
        float pitch_randomization;
        float volume_randomization;
        uint32_t max_playbacks;
        uint32_t mode; // FMOD_MODE bits
        float min_distance;
        float max_distance;
        float cone_inside;
        float cone_outside;
        float cone_outside_volume;
        uint32_t fade_in_ms;
        uint32_t fade_out_ms;
        float pan_level;
        uint32_t simple;
        uint32_t layers;
        uint32_t parameters;
    } dl_fev_event_info;

    typedef struct dl_fev_instance_info
    {
        uint32_t sound_definition;
        float start; // fractions of the layer's parameter range
        float length;
        uint32_t loop_mode;
        int32_t loop_count; // -1 without a limit
        uint32_t unknown1;  // 0, 1 or 2: the loop mode, by its values (oneshot, loop and cancel, loop and play to end)
    } dl_fev_instance_info;

    typedef struct dl_fev_definition_info
    {
        uint32_t entries;
        uint32_t play_mode; // 0 sequential, 1 random, 2 random no repeat, 3 sequential no repeat, 4 shuffle, 5 programmer
        float volume;
        float pitch;
        float volume_randomization;
        float pitch_randomization;
        uint32_t spawn_min; // ms
        uint32_t spawn_max;
        uint32_t max_spawned;
        uint32_t unknown1[3];
        uint32_t unknown2[3];
    } dl_fev_definition_info;

    typedef struct dl_fev_entry_info
    {
        uint32_t type; // 0 wave, 1 oscillator, 2 silence
        uint32_t weight;
        uint32_t sample_index;
        uint32_t length_ms;
    } dl_fev_entry_info;

    dl_fev *dl_fev_parse(const uint8_t *data, size_t len);
    void dl_fev_free(dl_fev *fev);
    const char *dl_fev_name(const dl_fev *fev);
    uint32_t dl_fev_bank_count(const dl_fev *fev);
    const char *dl_fev_bank_name(const dl_fev *fev, uint32_t at);
    uint32_t dl_fev_event_count(const dl_fev *fev);
    const char *dl_fev_event_path(const dl_fev *fev, uint32_t at);
    const char *dl_fev_event_category(const dl_fev *fev, uint32_t at);
    int dl_fev_event(const dl_fev *fev, uint32_t at, dl_fev_event_info *out);
    const char *dl_fev_parameter(const dl_fev *fev, uint32_t at, uint32_t parameter, float *min, float *max);
    int dl_fev_layer(const dl_fev *fev, uint32_t at, uint32_t layer, int32_t *parameter, uint32_t *instances);
    int dl_fev_instance(const dl_fev *fev, uint32_t at, uint32_t layer, uint32_t instance, dl_fev_instance_info *out);
    // A layer's envelopes: curves over a parameter (-1 for none) that drive a DSP effect, or the event's
    // volume when `dsp` is empty. A point is x in the parameter's units, y, and the curve's shape.
    uint32_t dl_fev_envelope_count(const dl_fev *fev, uint32_t at, uint32_t layer);
    const char *dl_fev_envelope(const dl_fev *fev, uint32_t at, uint32_t layer, uint32_t envelope, int32_t *parameter,
                                uint32_t *points, uint32_t *flags);
    int dl_fev_envelope_point(const dl_fev *fev, uint32_t at, uint32_t layer, uint32_t envelope, uint32_t point,
                              float *x, float *y, uint32_t *curve);
    uint32_t dl_fev_definition_count(const dl_fev *fev);
    int dl_fev_definition(const dl_fev *fev, uint32_t at, dl_fev_definition_info *out);
    const char *dl_fev_definition_name(const dl_fev *fev, uint32_t at);
    int dl_fev_entry(const dl_fev *fev, uint32_t definition, uint32_t entry, dl_fev_entry_info *out);
    const char *dl_fev_entry_bank(const dl_fev *fev, uint32_t definition, uint32_t entry);
    const char *dl_fev_entry_file(const dl_fev *fev, uint32_t definition, uint32_t entry);

    // The user properties of the project's top-level event groups (core's fev::Group::properties), in file order: a
    // project's group "VO" carries Disable2DAProbabilities for a creature's sound set (SoundManager::LoadSoundSet
    // 0x005B80B0 asking CContentBank_FMOD::GetGroupProperty). `type` is core's Property::type (0 integer,
    // 1 float, 2 string); the strings stay valid until the project is freed.
    typedef struct dl_fev_group_property_info
    {
        const char *group;
        const char *name;
        uint32_t type;
        int32_t integer;
        float real;
        const char *text;
    } dl_fev_group_property_info;
    uint32_t dl_fev_group_property_count(const dl_fev *fev);
    int dl_fev_group_property(const dl_fev *fev, uint32_t at, dl_fev_group_property_info *out);
    // The user properties of event `at` (core's fev::Event::properties), in file order, as the group's are given: `group`
    // is the event's path. The exe reads them by name (`CContent_FMOD` slot +0x84, `UseMaxPlaybacksFix` in
    // SoundEventInstance::Resolve 0x005BA530).
    uint32_t dl_fev_event_property_count(const dl_fev *fev, uint32_t at);
    int dl_fev_event_property(const dl_fev *fev, uint32_t at, uint32_t property, dl_fev_group_property_info *out);

    // The reverb presets of master_reverb.fev (core's fev::Reverb), in file order: the name and the
    // fourteen values (room, roomHF, roomRolloff, decayTime, decayHFRatio, reflections, reflectDelay, reverb,
    // reverbDelay, diffusion, density, hfReference, roomLF, lfReference) as ints in `i` and floats in `f`.
    typedef struct dl_fev_reverb_info
    {
        int32_t room, room_hf, reflections, reverb, room_lf;
        float room_rolloff, decay_time, decay_hf_ratio, reflect_delay, reverb_delay, diffusion, density,
            hf_reference, lf_reference;
    } dl_fev_reverb_info;
    uint32_t dl_fev_reverb_count(const dl_fev *fev);
    const char *dl_fev_reverb_name(const dl_fev *fev, uint32_t at);
    int dl_fev_reverb(const dl_fev *fev, uint32_t at, dl_fev_reverb_info *out);

    // -- An FMOD sample bank (.fsb, FSB4; core's fsb::Bank): opened by its file with the headers
    // alone read (the music's is 310 MB), a sample's bytes read when asked. Codec: 0 PCM8, 1 PCM16,
    // 2 IMA ADPCM, 3 MPEG (bytes as stored), 4 other.
    typedef struct dl_fsb dl_fsb;

    typedef struct dl_fsb_sample_info
    {
        uint32_t frames;
        uint32_t size;
        int32_t rate;
        uint32_t channels;
        uint32_t mode;
        uint32_t codec;
        uint32_t loop_start;
        uint32_t loop_end;
        float min_distance;
        float max_distance;
        uint32_t sync_points;
    } dl_fsb_sample_info;

    dl_fsb *dl_fsb_open(const char *path);
    void dl_fsb_free(dl_fsb *bank);
    uint32_t dl_fsb_count(const dl_fsb *bank);
    int32_t dl_fsb_find(const dl_fsb *bank, const char *name); // -1 for none
    const char *dl_fsb_name(const dl_fsb *bank, uint32_t at);
    int dl_fsb_sample(const dl_fsb *bank, uint32_t at, dl_fsb_sample_info *out);
    uint32_t dl_fsb_sync_point(const dl_fsb *bank, uint32_t at, uint32_t point); // in frames
    // The bytes as stored: the count written, the size alone when `out` is null, -1 on failure.
    int64_t dl_fsb_read(const dl_fsb *bank, uint32_t at, uint8_t *out, size_t capacity);
    // IMA ADPCM decoded, channels interleaved: the frames written, -1 on failure.
    int64_t dl_fsb_decode_ima(const dl_fsb *bank, uint32_t at, int16_t *out, size_t capacity_samples);

    // Bink movies (native/video.cpp: FFmpeg's Bink demuxer and decoders). A step decodes on to the
    // next frame of video (1), block of audio (2), the end (0) or fails (-1); the time and the
    // data of what it made are read after it, valid until the next step. Frames are RGBA, audio
    // interleaved floats of the info's channels. Errors are dl_video_last_error's, per thread.
    typedef struct dl_video dl_video;
    typedef struct dl_video_info_t
    {
        uint32_t width, height;
        double fps;                          // 0 if unknown
        double duration;                     // seconds, 0 if unknown
        uint32_t audio_rate, audio_channels; // 0 without sound
    } dl_video_info_t;
    const char *dl_video_last_error(void);
    dl_video *dl_video_open_path(const char *utf8);
    dl_video *dl_video_open_bytes(const uint8_t *data, size_t len); // copied
    void dl_video_free(dl_video *video);
    int dl_video_info(const dl_video *video, dl_video_info_t *out);
    int dl_video_step(dl_video *video);
    double dl_video_time(const dl_video *video);                                // seconds; -1 for a frame with none
    int dl_video_rgba(const dl_video *video, uint8_t *out, size_t capacity);    // width * height * 4
    size_t dl_video_audio(const dl_video *video, float *out, size_t capacity); // samples; the count alone for null

    // -- A frame effect file (.ffx.xml, core's ffx::Read, DAOLib #292): its effects in file order, as the engine's builder
    // holds them. Strings live as long as the handle.
    typedef struct dl_ffx dl_ffx;
    typedef struct dl_ffx_effect_info
    {
        const char *id;
        int32_t layer, min_lod;
        int32_t cinematics; // domain="cinematics", read with the engine's flag off: empty
        int32_t available;  // availability > 0
        uint32_t resources, requirements, stages;
    } dl_ffx_effect_info;
    // kind: 0 SetResource (name, value), 1 ParameterFromResource (name, other the resource, number its kind),
    // 2 TextureFromResource (name, other the resource), 3 ParameterValue (name, value), 4 ParameterSize (name, other the
    // target, flag 1 for height), 5 Copy (name the source, other the destination, number the filter, flag from the back
    // buffer), 6 Bind (name the resource, number the slot, flag 0 a resource, 1 the back buffer, 2 unbind, viewport),
    // 7 Run (name the semantic), 8 Dump (name the target, other the path).
    typedef struct dl_ffx_instruction_info
    {
        int32_t kind;
        const char *name;
        const char *other;
        float value;
        int32_t number, flag, viewport;
    } dl_ffx_instruction_info;
    dl_ffx *dl_ffx_read(const char *text, size_t len, int cinematics_allowed);
    void dl_ffx_free(dl_ffx *ffx);
    uint32_t dl_ffx_effect_count(const dl_ffx *ffx);
    int dl_ffx_effect(const dl_ffx *ffx, uint32_t effect, dl_ffx_effect_info *out);
    // A resource: its kind by the engine's number (0 target, 1 back buffer, 3 float, 4 vector4f, 5 runtime), id, a back
    // buffer's own index, and how many attributes, kept as written.
    int dl_ffx_resource(const dl_ffx *ffx, uint32_t effect, uint32_t at, int32_t *kind, const char **id, int32_t *index,
                        uint32_t *attributes);
    int dl_ffx_resource_attribute(const dl_ffx *ffx, uint32_t effect, uint32_t resource, uint32_t at, const char **name,
                                  const char **value);
    int dl_ffx_requirement(const dl_ffx *ffx, uint32_t effect, uint32_t at, const char **id, const char **effect_id);
    // A stage: its event by the engine's number (0 start, 1 stop, 2 beginframe, 3 endframe, 5 and 6 static geometry's start
    // and end, 7 and 8 motion geometry's, 9 distortionmaskend, 10 userdefined, 11 other).
    int dl_ffx_stage(const dl_ffx *ffx, uint32_t effect, uint32_t at, const char **id, int32_t *event, uint32_t *filters);
    int dl_ffx_filter(const dl_ffx *ffx, uint32_t effect, uint32_t stage, uint32_t at, const char **id,
                      const char **material, uint32_t *instructions);
    int dl_ffx_instruction(const dl_ffx *ffx, uint32_t effect, uint32_t stage, uint32_t filter, uint32_t at,
                           dl_ffx_instruction_info *out);

#ifdef __cplusplus
}
#endif
