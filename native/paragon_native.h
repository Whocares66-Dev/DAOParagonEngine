// Standalone, DAOLib-free C ABI and C++ physics POD types for Paragon's native
// PhysX 5.9.1 (physx_queries.cpp, paragon_native.cpp) and FFmpeg Bink (video.cpp) layer.
#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
#include <array>
#include <cmath>
#include <cstdint>

namespace paragon::physics
{
using Point = std::array<float, 3>;

struct Triangle
{
    Point a{};
    Point b{};
    Point c{};
};

struct Capsule
{
    Point p0{};
    Point p1{};
    float radius = 0.0F;
};

struct SweepHit
{
    float t = 0.0F;
    Point point{};
    Point normal{0.0F, 0.0F, 1.0F};
    bool startsInside = false;
};

enum class Kind : std::uint32_t
{
    Unknown = 0,
    Sphere = 1,
    Box = 2,
    Capsule = 3,
    Convex = 4,
    Mesh = 5,
};

// 3x3 row-major rotation matrix + translation: p' = rotation * p + translation.
struct Pose
{
    std::array<float, 9> rotation{1.0F, 0.0F, 0.0F, 0.0F, 1.0F, 0.0F, 0.0F, 0.0F, 1.0F};
    Point translation{0.0F, 0.0F, 0.0F};
};

// Static geometry mask used by IAreaLayout::RoomAt.
inline constexpr std::uint32_t kRoomMask = 0x20U;

inline constexpr bool Meets(std::uint32_t bits0, std::uint32_t mask)
{
    return (bits0 & mask) != 0U;
}

inline Point Apply(const Pose &pose, const Point &point)
{
    return {
        pose.rotation[0] * point[0] + pose.rotation[1] * point[1] + pose.rotation[2] * point[2] + pose.translation[0],
        pose.rotation[3] * point[0] + pose.rotation[4] * point[1] + pose.rotation[5] * point[2] + pose.translation[1],
        pose.rotation[6] * point[0] + pose.rotation[7] * point[1] + pose.rotation[8] * point[2] + pose.translation[2],
    };
}

inline Pose Compose(const Pose &outer, const Pose &local)
{
    Pose out{};
    for (std::size_t row = 0; row < 3; ++row)
    {
        for (std::size_t col = 0; col < 3; ++col)
        {
            out.rotation[row * 3 + col] = outer.rotation[row * 3 + 0] * local.rotation[0 * 3 + col] +
                                          outer.rotation[row * 3 + 1] * local.rotation[1 * 3 + col] +
                                          outer.rotation[row * 3 + 2] * local.rotation[2 * 3 + col];
        }
    }
    out.translation = Apply(outer, local.translation);
    return out;
}

inline Pose PoseOf(const std::array<float, 4> &q, const Point &t)
{
    const float x = q[0], y = q[1], z = q[2], w = q[3];
    const float n = std::sqrt(x * x + y * y + z * z + w * w);
    Pose pose;
    pose.translation = t;
    if (n < 1e-6F)
        return pose;
    const float a = x / n, b = y / n, c = z / n, d = w / n;
    pose.rotation = {1.0F - 2.0F * (b * b + c * c), 2.0F * (a * b - c * d),        2.0F * (a * c + b * d),
                     2.0F * (a * b + c * d),        1.0F - 2.0F * (a * a + c * c), 2.0F * (b * c - a * d),
                     2.0F * (a * c - b * d),        2.0F * (b * c + a * d),        1.0F - 2.0F * (a * a + b * b)};
    return pose;
}

inline Capsule CreatureCapsule(const Point &feet, float radius, float height, float centreAbove)
{
    const float centre = feet[2] + centreAbove;
    return {{feet[0], feet[1], centre - height * 0.5F}, {feet[0], feet[1], centre + height * 0.5F}, radius};
}

inline Capsule SphereAt(const Point &centre, float radius)
{
    return {centre, centre, radius};
}
} // namespace paragon::physics

extern "C"
{
#endif

    // Thread-local error message set when a physics/collision call fails.
    const char *dl_last_error(void);

    // -- Collision scene: CPU PhysX queries over pre-parsed level static shapes, SpeedTree actors, and placeables.
    typedef struct dl_collision dl_collision;

    typedef struct dl_collision_hit
    {
        float point[3];
        float distance;  // metres from the ray's start
        uint32_t bits0;  // mask of the shape met
        int32_t prop;    // placeable id, -1 for the level
        int32_t room;    // level actor's EnvRoomID, -1 for none and placeables
        float normal[3]; // unit normal on upper side (z >= 0)
        int32_t sound;   // sound_geometry_mat_types row (level actor record or placeable model sound material)
        float edge_angle;
    } dl_collision_hit;

    typedef struct dl_tree_object
    {
        int32_t kind; // 0 sphere, 1 capsule, 2 box
        float position[3];
        float dimensions[3];
        float angles[3]; // degrees
    } dl_tree_object;

    typedef struct dl_tree_instance
    {
        const dl_tree_object *objects;
        size_t count;
        float at[3];
        float yaw; // radians about z
        float scale;
    } dl_tree_instance;

    typedef struct dl_sweep_hit
    {
        float t;               // along the motion: 0 at start, 1 at end
        float point[3];        // touch point on the surface
        float normal[3];       // unit normal out of the surface toward the capsule
        uint32_t bits0;        // shape mask; 0 for another capsule
        int32_t other;         // index into others[]; -1 for a shape of the scene
        int32_t starts_inside; // non-zero if overlapping at t == 0
    } dl_sweep_hit;

    typedef struct dl_controller_move
    {
        float centre[3], radius, height, motion[3];
        float step, skin, slope, min_distance, dt;
        uint32_t mask;
    } dl_controller_move;

    // -- Pre-parsed ingestion structs (fed from Rust paragon_formats::collision)

    // Indexed triangle mesh in its own local frame (borrowed pointers, valid for the duration of the call).
    typedef struct dl_parsed_mesh
    {
        const float *points;     // 3 floats per vertex (x, y, z)
        size_t point_count;      // number of vertices
        const uint32_t *indices; // 3 uint32_t per triangle
        size_t triangle_count;   // number of triangles
    } dl_parsed_mesh;

    // One static level shape with its already-composed world pose (actor.globalPose * shape.localPose).
    typedef struct dl_parsed_level_shape
    {
        uint32_t kind;        // 1 sphere, 2 box, 3 capsule, 5 mesh
        uint32_t bits0;       // shape groupsMask[0]
        int32_t room;         // actor's EnvRoomID, -1 for none
        int32_t sound;        // actor record's sound material, 0 for none
        int32_t mesh_index;   // index into meshes[] when kind == 5, -1 otherwise
        float dimensions[3];  // box half extents
        float radius;         // sphere or capsule radius
        float height;         // capsule height
        float rotation[9];    // world pose 3x3 row-major rotation
        float translation[3]; // world pose translation
        int32_t double_sided; // non-zero: a mesh shape's NX_MESH_DOUBLE_SIDED (its mesh flags' bit 1)
        uint32_t flags;       // the shape's NxShapeFlag
        int32_t recorded;     // non-zero: the shape has a user record (its userProperties token is not -1)
    } dl_parsed_level_shape;

    // One placeable shape from a model's .phy (with optional .mmh hierarchy already applied).
    typedef struct dl_parsed_prop_shape
    {
        uint32_t kind;              // 1 sphere, 2 box, 3 capsule, 5 mesh
        uint32_t mask;              // shape's own bits0 mask
        float dimensions[3];        // box half extents
        float radius;               // sphere or capsule radius
        float height;               // capsule height
        float local_rotation[9];    // model-space LocalPoseOf(shape) 3x3 row-major rotation
        float local_translation[3]; // model-space LocalPoseOf(shape) translation
        dl_parsed_mesh mesh;        // triangle mesh in shape's own frame (used when kind == 5)
        int32_t is_kinematic;       // non-zero if kinematic follower (object_type == 1 with hierarchy & node)
        const char *node;           // UTF-8 node name when is_kinematic != 0, as the file gives it, else null
        float inner_rotation[9];    // node-local pose (LocalPoseOf without node frame) 3x3 row-major rotation
        float inner_translation[3]; // node-local pose translation
    } dl_parsed_prop_shape;

    dl_collision *dl_collision_new(void);
    void dl_collision_free(dl_collision *collision);

    // Adds pre-parsed level static meshes and primitive shapes; returns shapes added, or -1 on error.
    int64_t dl_collision_add_level_parsed(dl_collision *collision, const dl_parsed_mesh *meshes, size_t mesh_count,
                                          const dl_parsed_level_shape *shapes, size_t shape_count);

    // Adds pre-parsed placeable shapes at `at` turned by quaternion `turn` (x, y, z, w); returns prop id, or -1 if no
    // valid shapes were added (or on error). `mesh_cache_key` (0 to disable caching) shares cooked meshes across
    // placements of the same model.
    int64_t dl_collision_add_prop_parsed(dl_collision *collision, const dl_parsed_prop_shape *shapes,
                                         size_t shape_count, const float at[3], const float turn[4],
                                         int32_t sound_material, uint64_t mesh_cache_key);

    int64_t dl_collision_add_trees(dl_collision *collision, const dl_tree_instance *trees, size_t count);
    void dl_collision_prop_enable(dl_collision *collision, uint32_t prop, int enabled);
    // Writes `mask` over every shape of a placeable where `written` is non-zero; else each shape has its own again.
    void dl_collision_prop_set_mask(dl_collision *collision, uint32_t prop, uint32_t mask, int written);
    // Gives each box of a placeable its trigger twin, the box grown by `margin` on every half extent, a shape of the
    // placeable's that the rays and the overlaps meet and the sweeps and the controller do not (CreateTriggerShapes
    // 0x00820120); 0 takes the twins away.
    void dl_collision_prop_set_trigger_margin(dl_collision *collision, uint32_t prop, float margin);
    void dl_collision_prop_set_pose(dl_collision *collision, uint32_t prop, const float at[3], const float turn[4]);
    uint32_t dl_collision_prop_own_mask(const dl_collision *collision, uint32_t prop);
    uint32_t dl_collision_prop_node_count(const dl_collision *collision, uint32_t prop);
    const char *dl_collision_prop_node(const dl_collision *collision, uint32_t prop, uint32_t at);
    void dl_collision_prop_set_node_pose(dl_collision *collision, uint32_t prop, const char *node, const float turn[4],
                                         const float at[3]);
    uint64_t dl_collision_triangle_count(const dl_collision *collision);
    int dl_collision_level_meets(const dl_collision *collision, uint32_t mask);
    int dl_collision_cast(const dl_collision *collision, const float from[3], const float to[3], uint32_t mask,
                          dl_collision_hit *hit);
    // Writes the nearest `capacity` hits and answers how many there are (dl_collision_room_hits likewise).
    // `dl_collision_cast_all` matches RaycastAllSegment (0x0082E420, RaycastReportAll 0x00828400: requires a user
    // record and segment length^2 > 1e-6); `dl_collision_cast_all_ray` matches RaycastAllRay (0x0082E830,
    // RaycastReportRay 0x00829900: includes shapes without a user record).
    uint32_t dl_collision_cast_all(const dl_collision *collision, const float from[3], const float to[3],
                                   uint32_t mask, dl_collision_hit *hits, uint32_t capacity);
    uint32_t dl_collision_cast_all_ray(const dl_collision *collision, const float from[3], const float to[3],
                                       uint32_t mask, dl_collision_hit *hits, uint32_t capacity);
    uint32_t dl_collision_room_hits(const dl_collision *collision, const float at[3], int32_t *rooms,
                                    uint32_t capacity);
    int32_t dl_collision_room_at(const dl_collision *collision, const float at[3]);
    int dl_collision_overlap_capsule(const dl_collision *collision, const float feet[3], float radius, float height,
                                     float centre_above, uint32_t mask);
    int dl_collision_overlap_sphere(const dl_collision *collision, const float centre[3], float radius, uint32_t mask);
    // SweepCapsule's report (0x0082F600): writes the first `capacity` touches and answers how many there are.
    uint32_t dl_collision_sweep_capsule(const dl_collision *collision, const float from[3], const float to[3],
                                        float radius, float height, uint32_t mask, dl_sweep_hit *hits,
                                        uint32_t capacity);
    int dl_collision_sweep_first(const dl_collision *collision, const float p0[3], float height, float radius,
                                 const float motion[3], uint32_t mask, const float *others, uint32_t count,
                                 dl_sweep_hit *hit);
    int dl_collision_sweep_static(const dl_collision *collision, const float centre[3], float radius,
                                  const float motion[3], dl_sweep_hit *hit);
    int dl_collision_controller_move(dl_collision *collision, const dl_controller_move *move, const float *others,
                                     uint32_t count, float centre[3], uint32_t *flags);

    // -- Bink movies (native/video.cpp: FFmpeg's Bink demuxer and decoders).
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
    void dl_video_free(dl_video *video);
    int dl_video_info(const dl_video *video, dl_video_info_t *out);
    int dl_video_step(dl_video *video);
    double dl_video_time(const dl_video *video);                                // seconds; -1 for a frame with none
    int dl_video_rgba(const dl_video *video, uint8_t *out, size_t capacity);    // width * height * 4
    size_t dl_video_audio(const dl_video *video, float *out, size_t capacity); // samples; the count alone for null

#ifdef __cplusplus
} // extern "C"
#endif
