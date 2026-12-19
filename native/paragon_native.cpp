// Standalone, DAOLib-free C ABI implementation for Paragon's PhysX 5.9.1 collision
// and geometry queries (declared in paragon_native.h, backed by physx_queries.h).
#include "paragon_native.h"
#include "physx_queries.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <deque>
#include <exception>
#include <limits>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace physics = paragon::physics;

namespace
{

thread_local std::string lastError;

void Fail(const char *what) noexcept
{
    try
    {
        lastError = what ? what : "";
    }
    catch (...)
    {
    }
}

template <class F, class R = std::invoke_result_t<F>>
    requires(!std::is_void_v<R>)
R Guard(F &&body, R fallback = R{}) noexcept
{
    try
    {
        return body();
    }
    catch (const std::exception &e)
    {
        Fail(e.what());
    }
    catch (...)
    {
        Fail("an unknown C++ exception");
    }
    return fallback;
}

template <class F>
    requires std::is_void_v<std::invoke_result_t<F>>
void Guard(F &&body) noexcept
{
    try
    {
        body();
    }
    catch (const std::exception &e)
    {
        Fail(e.what());
    }
    catch (...)
    {
        Fail("an unknown C++ exception");
    }
}

using Tri = physics::Triangle;
using Pose = physics::Pose;
using Point = physics::Point;
// A groups mask written over a placeable's shapes' own; none for theirs.
using Mask = std::optional<std::uint32_t>;

Pose PoseFrom(const float rotation[9], const float translation[3])
{
    Pose pose;
    std::memcpy(pose.rotation.data(), rotation, sizeof(float) * 9);
    std::memcpy(pose.translation.data(), translation, sizeof(float) * 3);
    return pose;
}

// Cooked PhysX meshes, one for each distinct (bits0, room, sound, double-sided) and more where its shapes share a
// triangle (pending): the room and sound are the level's actor record's that the shape's actor points at (-1 and 0 for
// a placeable's shapes and an actor without a record).
struct MaskedMeshes
{
    using Key = std::tuple<std::uint32_t, std::int32_t, std::int32_t, bool, std::uint32_t, bool>;
    // One mesh to cook: its triangles, the level shape each came from, and the triangles again as a set.
    struct Pending
    {
        // Two triangles are one to the cooker where their points are equal in order.
        struct ByPoints
        {
            bool operator()(const Tri &l, const Tri &r) const
            {
                return std::tie(l.a, l.b, l.c) < std::tie(r.a, r.b, r.c);
            }
        };
        std::vector<Tri> triangles;
        std::vector<std::uint32_t> shapes;
        std::set<Tri, ByPoints> met;
    };
    // Each key's meshes to cook. PhysX 5's cooker keeps the first alone of the triangles on the same three points
    // (MeshCleaner's second pass, GuMeshCleaner.cpp), and each NxTriangleMeshShape answers a ray for itself
    // (Scene::raycastAllShapes, PhysXCore.dll 2.8.1.21 0x100CCE20: two shapes of one mesh at one place both report).
    // So a shape that has a triangle of another shape of its key is cooked in the key's next mesh, whole.
    std::map<Key, std::vector<Pending>> pending;
    struct Entry
    {
        std::uint32_t bits0;
        std::int32_t room;
        std::int32_t sound;
        std::shared_ptr<const physics::Mesh> mesh;
        // Where the mesh is: identity for the level's, baked into world space; a placeable's mesh shape is cooked once
        // in its own frame and shared by every placement of its model, posed here.
        Pose pose{};
        // Model-space pose before the placeable's root transform (identity for level meshes).
        Pose localPose{};
        // The shape's NX_MESH_DOUBLE_SIDED, which the rays' back-face culling reads (TriangleMeshShape::raycast,
        // PhysXCore.dll 2.8.1.21 0x100F802F): a level shape's is its file's; a model's shape never has it
        // (PhysicsActor::MakeTriangleMeshShapeDesc 0x0081F910 gives it the smooth-sphere flag alone).
        bool doubleSided = false;
        // The shape's NxShapeFlag and whether it has a user record (Asks).
        std::uint32_t flags = 0;
        bool recorded = true;
        // Each triangle's level shape, for per-shape mesh queries (Mesh::MeetsCapsuleAndBox, Mesh::RayAll,
        // Mesh::SweepAll); empty when the cooked mesh comes from a single shape.
        std::vector<std::uint32_t> shapeOf;
    };
    std::vector<Entry> entries;

    void Add(std::uint32_t bits0, std::int32_t room, std::int32_t sound, bool doubleSided, std::uint32_t flags,
             bool recorded, std::uint32_t shape, const std::vector<Tri> &local, const Pose &pose)
    {
        std::vector<Tri> posed;
        posed.reserve(local.size());
        for (const auto &t : local)
            posed.push_back({physics::Apply(pose, t.a), physics::Apply(pose, t.b), physics::Apply(pose, t.c)});
        auto &meshes = pending[{bits0, room, sound, doubleSided, flags, recorded}];
        auto to = std::ranges::find_if(meshes, [&](const Pending &mesh) {
            return std::ranges::none_of(posed, [&](const Tri &t) { return mesh.met.contains(t); });
        });
        if (to == meshes.end())
            to = meshes.emplace(meshes.end());
        to->triangles.insert(to->triangles.end(), posed.begin(), posed.end());
        to->shapes.resize(to->triangles.size(), shape);
        to->met.insert(posed.begin(), posed.end());
    }

    void AddShared(std::uint32_t bits0, std::shared_ptr<const physics::Mesh> mesh, const Pose &pose,
                   const Pose &localPose)
    {
        entries.push_back({bits0, -1, 0, std::move(mesh), pose, localPose});
    }

    void Build()
    {
        for (auto &[key, meshes] : pending)
            for (auto &made : meshes)
                if (!made.triangles.empty())
                {
                    if (!made.shapes.empty() &&
                        std::ranges::all_of(made.shapes, [&](std::uint32_t s) { return s == made.shapes.front(); }))
                        made.shapes.clear();
                    entries.push_back({std::get<0>(key), std::get<1>(key), std::get<2>(key),
                                       std::make_shared<const physics::Mesh>(made.triangles), Pose{}, Pose{},
                                       std::get<3>(key), std::get<4>(key), std::get<5>(key), std::move(made.shapes)});
                }
        pending.clear();
    }
};

// Analytic primitives retain their metadata without generating faceted raycast proxies.
struct Solid
{
    std::uint32_t bits0 = 0;
    physics::Kind kind = physics::Kind::Unknown;
    Point dimensions{};
    float radius = 0.0F;
    float height = 0.0F;
    Pose pose;
    Pose localPose;
    std::int32_t room = -1;
    std::int32_t sound = 0;
    std::uint32_t flags = 0;
    bool recorded = true;
};

// The queries, by which shapes they meet (Asks).
enum class Query
{
    Ray,
    Report,
    Overlap,
    Sweep,
    CameraSweep,
    Controller,
};

// Whether a kind of query meets a shape, by its NxShapeFlag and whether it has a user record (a level shape whose
// userProperties token is -1 has none, UserDataEncoder::NXU_notifyActor 0x0082A6F0), as PhysXCore.dll 2.8.1.21,
// nxcharacter.dll and the exe's reports pass over shapes: every ray over NX_SF_DISABLE_RAYCASTING (`testb $0x40` at
// 0x100D0DCB); the linear sweeps over a trigger (NX_TRIGGER_ENABLE, `testb $0x7` at 0x100CD0FB); the character
// controller over a trigger and over a shape with its collision disabled besides (nxcharacter.dll's gathering of the
// touched shapes skips `getFlag(NX_SF_DISABLE_COLLISION)`, 0x10, at 0x10008986 and `getFlag(NX_TRIGGER_ENABLE)`, 0x7,
// at 0x10008999); the segment all-hits report (RaycastReportAll::onHit 0x00828400) and the camera's sweep
// (PhysicsScene::SweepCapsule 0x0082F600) keep a shape with a user record alone, while RaycastReportRay::onHit
// (0x00829900) does not check userData. Overlaps read neither.
template <class Shape> bool Asks(Query query, const Shape &shape)
{
    const bool ray = (shape.flags & 0x40U) == 0, sweep = (shape.flags & 0x7U) == 0;
    switch (query)
    {
    case Query::Ray:
        return ray;
    case Query::Report:
        return ray && shape.recorded;
    case Query::Sweep:
        return sweep;
    case Query::CameraSweep:
        return sweep && shape.recorded;
    case Query::Controller:
        return (shape.flags & 0x17U) == 0;
    default:
        return true;
    }
}

struct LazyBounds
{
    std::shared_ptr<const physics::Bounds> index;
    std::atomic<bool> dirty{false};

    LazyBounds() = default;
    LazyBounds(LazyBounds &&other) noexcept
        : index(std::move(other.index)), dirty(other.dirty.load(std::memory_order_relaxed))
    {
    }
    LazyBounds &operator=(LazyBounds &&other) noexcept
    {
        index = std::move(other.index);
        dirty.store(other.dirty.load(std::memory_order_relaxed), std::memory_order_relaxed);
        return *this;
    }
};

std::shared_ptr<const physics::Bounds> SolidIndex(const std::vector<Solid> &solids)
{
    std::vector<physics::WorldBounds> bounds;
    bounds.reserve(solids.size());
    for (const auto &s : solids)
        bounds.push_back(physics::BoundsOf(s.kind, s.dimensions, s.radius, s.height, s.pose));
    return std::make_shared<const physics::Bounds>(bounds);
}

std::vector<Tri> MeshTriangles(const dl_parsed_mesh &mesh)
{
    std::vector<Tri> local;
    if (!mesh.points || !mesh.indices || mesh.point_count == 0 || mesh.triangle_count == 0)
        return local;
    local.reserve(mesh.triangle_count);
    for (std::size_t i = 0; i < mesh.triangle_count; ++i)
    {
        const std::uint32_t i0 = mesh.indices[i * 3 + 0];
        const std::uint32_t i1 = mesh.indices[i * 3 + 1];
        const std::uint32_t i2 = mesh.indices[i * 3 + 2];
        if (i0 < mesh.point_count && i1 < mesh.point_count && i2 < mesh.point_count)
        {
            const float *p0 = mesh.points + static_cast<std::size_t>(i0) * 3;
            const float *p1 = mesh.points + static_cast<std::size_t>(i1) * 3;
            const float *p2 = mesh.points + static_cast<std::size_t>(i2) * 3;
            local.push_back({{p0[0], p0[1], p0[2]}, {p1[0], p1[1], p1[2]}, {p2[0], p2[1], p2[2]}});
        }
    }
    return local;
}

bool PrimitiveKind(physics::Kind kind)
{
    return kind == physics::Kind::Box || kind == physics::Kind::Sphere || kind == physics::Kind::Capsule;
}

} // namespace

struct dl_collision
{
    MaskedMeshes level;
    std::vector<Solid> solids;
    std::shared_ptr<const physics::Bounds> solidIndex;
    mutable std::mutex solidIndexMutex;
    struct Prop
    {
        MaskedMeshes meshes;
        std::vector<Solid> solids;
        mutable LazyBounds solidIndex;
        bool enabled = true;
        // The groups mask written over every shape (PhysicsActor::SetGroupsMask 0x0081E5F0), 0 among them; none keeps
        // each shape's own.
        Mask mask;
        // Over 0: each box of the placeable has a trigger twin, the box at its own pose with every half extent grown
        // by this (CCPlaceable::AddToScene 0x0074F7A0 calls PhysicsActor::CreateTriggerShapes 0x00820120 with 0.2 for a
        // type whose EnableCollisionEvent is set; Physics::MakeTriggerBoxShapeDesc 0x0081C9B0 makes one for a box and
        // none for a sphere, capsule, mesh or convex: `isBox()`, else null). The twin is a shape of the box's own
        // actor with the box's groups mask (and the actor's, when PhysicsActor::SetGroupsMask 0x0081E5F0 writes every
        // shape of the actor). What the game's SDK (PhysXCore.dll 2.8.1.21) does with a trigger shape, query by query:
        // - rays (raycastAny/All/ClosestShape and Bounds): met as any shape. The six per-shape callbacks pass over a
        //   shape for NX_SF_DISABLE_RAYCASTING alone (`testb $0x40` on the shape's flags at 0x100D0DCB, 0x100D0F82,
        //   0x100D1092, 0x100D17DE, 0x100D20EE, 0x100D2A9E) and then apply the groups-mask filter; the engine's all-hits
        //   report keeps a hit whose shape has a user record (RaycastReportAll::onHit 0x00828400), which a twin has,
        //   its box's owner copied to it (0x00820120). So NearestHit and CastAll meet the twins;
        // - overlaps (overlapSphere/AABB/OBB/CapsuleShapes): met as any shape. Their per-shape filter passes over a
        //   shape for its actor's NX_AF_DISABLE_COLLISION alone (0x100CB3FC, and the exact tests' 0x100CB555,
        //   0x100CB6C5, 0x100CB835) before the groups mask. So CapsuleMeets counts the twins for an overlap;
        // - sweeps (linearOBBSweep, linearCapsuleSweep): passed over (`testb $0x7` on the flags, then `jne`, at
        //   0x100CD0FB and 0x100CDAFE in the sweeps' shared worker 0x100CCEB0). So no sweep here meets a twin;
        // - the character controller (nxcharacter.dll): passed over (its gathering of the touched shapes skips one
        //   whose `getFlag(NX_TRIGGER_ENABLE)` answers, `pushl $0x7` at 0x10008999). So the controller's move does not.
        float triggerMargin = 0.0F;
        // Model's sound material (first top node's MMHNodeSoundMaterial; 0 with none).
        std::int32_t soundMaterial = 0;
        Pose placed;
        struct Follower
        {
            std::size_t index = 0;
            bool isMesh = false;
            std::string node;
            Pose inner;
        };
        std::vector<Follower> followers;
        std::vector<std::string> nodes;
        // Actor handles in controllerScene, parallel to meshes.entries and solids.
        std::vector<std::optional<std::size_t>> meshActors;
        std::vector<std::optional<std::size_t>> solidActors;
    };
    std::vector<Prop> props;
    std::size_t triangles = 0;
    // Cooked mesh shapes of placeables' models, keyed by (mesh_cache_key, shape_index).
    std::map<std::pair<std::uint64_t, std::size_t>, std::shared_ptr<const physics::Mesh>> meshCache;
    std::unique_ptr<physics::ControllerScene> controllerScene;
    std::vector<physics::Capsule> controllerOthersScratch;
};

namespace
{

// A box's trigger twin (Physics::MakeTriggerBoxShapeDesc 0x0081C9B0): the box at its own pose, each half extent grown
// by the margin, its groups mask the box's.
Solid TriggerTwin(const Solid &box, float margin)
{
    Solid twin = box;
    for (auto &half : twin.dimensions)
        half += margin;
    return twin;
}

// Calls `visit(twin, bits)` for each trigger twin of a placeable that `mask` meets: one for each of its boxes
// (dl_collision::Prop::triggerMargin), under the placeable's mask where it has one written over its shapes'.
template <class F> void ForEachTwin(const dl_collision::Prop &p, std::uint32_t mask, F &&visit)
{
    if (!p.enabled || p.triggerMargin <= 0.0F)
        return;
    for (std::size_t at = 0; at < p.solids.size(); ++at)
    {
        const auto &box = p.solids[at];
        const std::uint32_t bits = p.mask.value_or(box.bits0);
        if (box.kind == physics::Kind::Box && physics::Meets(bits, mask))
            visit(TriggerTwin(box, p.triggerMargin), bits, at);
    }
}

const physics::Bounds *SolidIndexOf(const dl_collision &c, const dl_collision::Prop &p)
{
    if (p.solids.empty())
        return nullptr;
    if (!p.solidIndex.dirty.load(std::memory_order_acquire) && p.solidIndex.index)
        return p.solidIndex.index.get();
    const std::lock_guard lock(c.solidIndexMutex);
    if (p.solidIndex.dirty.load(std::memory_order_relaxed) || !p.solidIndex.index)
    {
        p.solidIndex.index = SolidIndex(p.solids);
        p.solidIndex.dirty.store(false, std::memory_order_release);
    }
    return p.solidIndex.index.get();
}

void AttachPropToControllerScene(physics::ControllerScene &scene, dl_collision::Prop &prop)
{
    const auto bits = [&](std::uint32_t own) { return prop.mask.value_or(own); };
    prop.meshActors.clear();
    prop.meshActors.reserve(prop.meshes.entries.size());
    for (std::size_t i = 0; i < prop.meshes.entries.size(); ++i)
    {
        const auto &entry = prop.meshes.entries[i];
        const bool kinematic = std::ranges::any_of(
            prop.followers, [&](const auto &f) { return f.isMesh && f.index == i; });
        prop.meshActors.push_back(scene.Add(*entry.mesh, bits(entry.bits0), entry.pose, kinematic, prop.enabled));
    }
    prop.solidActors.clear();
    prop.solidActors.reserve(prop.solids.size());
    for (std::size_t i = 0; i < prop.solids.size(); ++i)
    {
        const auto &s = prop.solids[i];
        const bool kinematic = std::ranges::any_of(
            prop.followers, [&](const auto &f) { return !f.isMesh && f.index == i; });
        prop.solidActors.push_back(
            scene.Add(s.kind, s.dimensions, s.radius, s.height, s.pose, bits(s.bits0), kinematic, prop.enabled));
    }
}

// The box PhysicsScene::OverlapCapsule (0x0082EC20) asks each mesh it is reported to meet a triangle of: centred
// between the caps' centres, half sizes (radius, radius, p1.z - p0.z).
struct CapsuleBox
{
    Point centre;
    Point half;
};

CapsuleBox BoxOf(const physics::Capsule &capsule)
{
    return {{(capsule.p0[0] + capsule.p1[0]) * 0.5F, (capsule.p0[1] + capsule.p1[1]) * 0.5F,
             (capsule.p0[2] + capsule.p1[2]) * 0.5F},
            {capsule.radius, capsule.radius, capsule.p1[2] - capsule.p0[2]}};
}

// `query`: an overlap's, which counts trigger shapes and the placeables' twins, or the camera sweep's start, which does
// not (Asks; dl_collision::Prop::triggerMargin).
bool CapsuleMeets(const dl_collision &c, const physics::Capsule &capsule, std::uint32_t mask, Query query,
                  const std::optional<CapsuleBox> &box = std::nullopt)
{
    const bool triggers = query == Query::Overlap;
    auto meets = [&](const MaskedMeshes &trees, const std::vector<Solid> &solids, const physics::Bounds *index,
                     Mask over) {
        auto bits = [over](std::uint32_t own) { return over.value_or(own); };
        for (const auto &tree : trees.entries)
            if (physics::Meets(bits(tree.bits0), mask) && Asks(query, tree) &&
                (box ? tree.mesh->MeetsCapsuleAndBox(capsule, box->centre, box->half, tree.shapeOf, tree.pose)
                     : tree.mesh->Overlaps(capsule, tree.pose)))
                return true;
        bool hit = false;
        if (index)
        {
            index->Overlap(capsule, [&](std::uint32_t at) -> bool {
                const auto &s = solids[at];
                if (physics::Meets(bits(s.bits0), mask) && Asks(query, s) &&
                    physics::Overlaps(capsule, s.kind, s.dimensions, s.radius, s.height, s.pose))
                {
                    hit = true;
                    return false;
                }
                return true;
            });
        }
        return hit;
    };
    if (meets(c.level, c.solids, c.solidIndex.get(), std::nullopt))
        return true;
    for (const auto &prop : c.props)
    {
        if (!prop.enabled)
            continue;
        if (meets(prop.meshes, prop.solids, SolidIndexOf(c, prop), prop.mask))
            return true;
        bool twinMet = false;
        if (triggers)
            ForEachTwin(prop, mask, [&](const Solid &twin, std::uint32_t, std::size_t) {
                twinMet = twinMet || physics::Overlaps(capsule, twin.kind, twin.dimensions, twin.radius, twin.height,
                                                       twin.pose);
            });
        if (twinMet)
            return true;
    }
    return false;
}

// Edge angle for SoundOcclusionCache::Query (Physics::RaycastReportAll::onHit 0x00828400, record +0x30).
using Vec3 = std::array<float, 3>;
Vec3 Minus(const Vec3 &a, const Vec3 &b) { return {a[0] - b[0], a[1] - b[1], a[2] - b[2]}; }
Vec3 Plus(const Vec3 &a, const Vec3 &b) { return {a[0] + b[0], a[1] + b[1], a[2] + b[2]}; }
Vec3 Times(const Vec3 &a, float k) { return {a[0] * k, a[1] * k, a[2] * k}; }
float Dot(const Vec3 &a, const Vec3 &b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }

Vec3 Unit(const Vec3 &a)
{
    const float squared = a[2] * a[2] + (a[1] * a[1] + a[0] * a[0]);
    if (squared <= 1e-6F)
        return {1.0F, 0.0F, 0.0F};
    return Times(a, 1.0F / std::sqrt(squared));
}

float AngleBetweenUnitDegrees(const Vec3 &a, const Vec3 &b)
{
    return std::acos(std::clamp(Dot(a, b), -1.0F, 1.0F)) * (180.0F / 3.14159265358979F);
}

float AngleToSphereEdgeDegrees(const Vec3 &start, const Vec3 &end, const Vec3 &centre, float radius)
{
    const Vec3 d = Minus(end, start);
    const float u = Dot(Minus(centre, start), d) / Dot(d, d);
    const Vec3 onRay = Plus(start, Times(d, u));
    const Vec3 out = Unit(Minus(onRay, centre));
    const Vec3 edge = Plus(centre, Times(out, radius));
    return AngleBetweenUnitDegrees(Unit(Minus(edge, start)), Unit(d));
}

float EdgeAngleDegrees(const Solid &s, const Vec3 &start, const Vec3 &end, const Vec3 &hit)
{
    const auto &r = s.pose.rotation;
    const Vec3 centre{s.pose.translation[0], s.pose.translation[1], s.pose.translation[2]};
    // Pose columns (DAO stores rows): shape's local axes in world space.
    const Vec3 axes[3] = {{r[0], r[3], r[6]}, {r[1], r[4], r[7]}, {r[2], r[5], r[8]}};
    switch (s.kind)
    {
    case physics::Kind::Sphere:
        return AngleToSphereEdgeDegrees(start, end, centre, s.radius);
    case physics::Kind::Capsule: {
        const Vec3 d = Minus(end, start);
        const float u = Dot(Minus(centre, start), d) / Dot(d, d);
        const Vec3 onRay = Plus(start, Times(d, u));
        const Vec3 axis = Minus(Plus(centre, axes[1]), centre);
        float t = Dot(Minus(onRay, centre), axis) / Dot(Minus(end, centre), axis);
        if (!(t < s.height))
            t = s.height;
        if (!(-s.height < t))
            t = -s.height;
        return AngleToSphereEdgeDegrees(start, end, Plus(centre, Times(axes[1], t)), s.radius);
    }
    case physics::Kind::Box: {
        const Vec3 d = Minus(end, start);
        const float u = Dot(Minus(centre, start), d) / Dot(d, d);
        const Vec3 line = Plus(start, Times(d, u));
        const Vec3 side = Unit(Minus(centre, line));
        // The corners in the report's order, each with its three neighbours (0x00828400's local corners and its
        // adjacency table): a tie between corners' scores keeps the first.
        constexpr float kSign[8][3] = {{1, -1, 1},  {1, -1, -1}, {1, 1, -1},  {1, 1, 1},
                                       {-1, 1, 1},  {-1, 1, -1}, {-1, -1, -1}, {-1, -1, 1}};
        constexpr int kAdjacent[8][3] = {{1, 3, 7}, {0, 2, 6}, {1, 3, 5}, {0, 2, 4},
                                         {3, 5, 7}, {2, 4, 6}, {1, 5, 7}, {0, 4, 6}};
        Vec3 corner[8];
        float key[8];
        for (int i = 0; i < 8; ++i)
        {
            Vec3 p = centre;
            for (int k = 0; k < 3; ++k)
                p = Plus(p, Times(axes[k], kSign[i][k] * s.dimensions[k]));
            corner[i] = p;
            key[i] = Dot(side, Minus(p, line)) >= 0 ? Dot(d, Minus(p, start)) : -Dot(d, Minus(p, start));
        }
        float high = 0.0F, low = 0.0F;
        int high_at = 0, low_at = 0;
        for (int i = 0; i < 8; ++i)
        {
            if (key[i] > high)
                high = key[i], high_at = i;
            if (key[i] < low)
                low = key[i], low_at = i;
        }
        const int pick = high <= -low ? high_at : low_at;
        float angle = 45.0F;
        const Vec3 toHit = Unit(Minus(hit, start));
        for (int k = 0; k < 3; ++k)
        {
            const Vec3 e = Minus(corner[kAdjacent[pick][k]], corner[pick]);
            const float t = Dot(Minus(hit, corner[pick]), e) / Dot(e, e);
            if (t < 0.0F || t > 1.0F)
                continue;
            const Vec3 q = Plus(corner[pick], Times(e, t));
            angle = std::min(angle, AngleBetweenUnitDegrees(Unit(Minus(q, start)), toHit));
        }
        return angle;
    }
    default:
        return 0.0F;
    }
}

bool NearestHit(const dl_collision &c, const Point &from, const Point &dir, std::uint32_t mask, float most,
                dl_collision_hit &hit)
{
    bool found = false;
    float best = most;
    auto keep = [&](const std::optional<physics::RayHit> &h, std::uint32_t bits, std::int32_t room,
                    std::int32_t sound, std::int32_t prop, const Solid *solid = nullptr) {
        // A shape met at the segment's end itself is met: PhysicsScene::RaycastClosestSegment (0x0082DEB0) answers
        // `shape != 0` for the SDK's closest shape within `len`. The exe writes its result only for a hit short of the
        // end (`hit.distance < len`); dl_collision_hit has no mask of written fields, so the hit at the end is written
        // too, where it is.
        if (!h || !(h->distance <= best))
            return;
        best = h->distance;
        hit.distance = h->distance;
        hit.bits0 = bits;
        hit.room = room;
        hit.sound = sound;
        hit.prop = prop;
        std::copy(h->point.begin(), h->point.end(), hit.point);
        std::copy(h->normal.begin(), h->normal.end(), hit.normal);
        hit.edge_angle = 0.0F;
        if (solid)
            hit.edge_angle = EdgeAngleDegrees(*solid, {from[0], from[1], from[2]},
                                              {from[0] + dir[0] * most, from[1] + dir[1] * most,
                                               from[2] + dir[2] * most},
                                              {h->point[0], h->point[1], h->point[2]});
        found = true;
    };
    auto cast = [&](const MaskedMeshes &meshes, const std::vector<Solid> &solids, const physics::Bounds *index,
                    std::int32_t prop, Mask over, std::int32_t material) {
        auto bits = [over](std::uint32_t own) { return over.value_or(own); };
        auto sound = [prop, material](std::int32_t own) { return prop >= 0 ? material : own; };
        for (const auto &entry : meshes.entries)
            if (physics::Meets(bits(entry.bits0), mask) && Asks(Query::Ray, entry))
                keep(entry.mesh->Ray(from, dir, best, entry.doubleSided, entry.pose), bits(entry.bits0),
                     entry.room, sound(entry.sound), prop);
        if (index)
        {
            index->Ray(from, dir, best, [&](std::uint32_t at, float &maxDist) -> bool {
                const auto &shape = solids[at];
                if (physics::Meets(bits(shape.bits0), mask) && Asks(Query::Ray, shape))
                {
                    keep(physics::Ray(from, dir, best, shape.kind, shape.dimensions, shape.radius, shape.height,
                                      shape.pose),
                         bits(shape.bits0), shape.room, sound(shape.sound), prop, &shape);
                    if (best < maxDist)
                        maxDist = best;
                }
                return true;
            });
        }
    };
    cast(c.level, c.solids, c.solidIndex.get(), -1, std::nullopt, 0);
    for (std::size_t i = 0; i < c.props.size(); ++i)
    {
        const auto &p = c.props[i];
        if (!p.enabled)
            continue;
        const auto prop = static_cast<std::int32_t>(i);
        cast(p.meshes, p.solids, SolidIndexOf(c, p), prop, p.mask, p.soundMaterial);
        ForEachTwin(p, mask, [&](const Solid &twin, std::uint32_t bits, std::size_t) {
            keep(physics::Ray(from, dir, best, twin.kind, twin.dimensions, twin.radius, twin.height, twin.pose),
                 bits, twin.room, p.soundMaterial, prop, &twin);
        });
    }
    return found;
}

uint32_t CastAll(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                 dl_collision_hit *hits, uint32_t capacity, Query query, bool segment)
{
    return Guard(
        [&]() -> uint32_t {
            if (!c || !from || !to || !hits || capacity == 0)
                return 0;
            const Point a{from[0], from[1], from[2]};
            const Point d{to[0] - from[0], to[1] - from[1], to[2] - from[2]};
            const float length2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            // RaycastAllSegment (0x0082E420) rejects segments with len2 <= Math::EPSILON (1e-6f).
            if (segment && !(length2 > 1e-6F))
                return 0;
            const float length = std::sqrt(length2);
            if (!(length > 0.0F) || !std::isfinite(length))
                return 0;
            const Point unit{d[0] / length, d[1] / length, d[2] / length};

            struct RankedHit
            {
                dl_collision_hit hit;
                const Solid *solid;
                std::uint8_t isSolid;
                std::size_t shape;
                std::uint32_t sub;
            };
            std::vector<RankedHit> collected;

            auto record = [&](const physics::RayHit &h, std::uint32_t bits, std::int32_t room, std::int32_t sound,
                              std::int32_t prop, const Solid *solid, std::uint8_t isSolid, std::size_t shape,
                              std::uint32_t sub) {
                // RaycastReportAll::onHit (0x00828400) keeps hits strictly short of the segment end;
                // RaycastReportRay::onHit (0x00829900) accepts any hit within maxDist.
                if (segment ? !(h.distance < length) : !(h.distance <= length))
                    return;
                dl_collision_hit out{};
                out.distance = h.distance;
                out.bits0 = bits;
                out.room = room;
                out.sound = sound;
                out.prop = prop;
                std::copy(h.point.begin(), h.point.end(), out.point);
                std::copy(h.normal.begin(), h.normal.end(), out.normal);
                out.edge_angle = 0.0F;
                collected.push_back({out, solid, isSolid, shape, sub});
            };

            auto cast = [&](const MaskedMeshes &meshes, const std::vector<Solid> &solids, const physics::Bounds *index,
                            std::int32_t prop, Mask over, std::int32_t material) {
                auto bits = [over](std::uint32_t own) { return over.value_or(own); };
                auto sound = [prop, material](std::int32_t own) { return prop >= 0 ? material : own; };
                for (std::size_t i = 0; i < meshes.entries.size(); ++i)
                {
                    const auto &entry = meshes.entries[i];
                    const std::uint32_t b = bits(entry.bits0);
                    if (!physics::Meets(b, mask) || !Asks(query, entry))
                        continue;
                    const std::int32_t snd = sound(entry.sound);
                    entry.mesh->RayAll(
                        a, unit, length, entry.doubleSided, entry.shapeOf,
                        [&](const physics::RayHit &h, std::uint32_t sub) {
                            record(h, b, entry.room, snd, prop, nullptr, 0, i, sub);
                        },
                        entry.pose);
                }
                if (index)
                {
                    index->Ray(a, unit, length, [&](std::uint32_t at, float &) -> bool {
                        const auto &shape = solids[at];
                        const std::uint32_t b = bits(shape.bits0);
                        if (!physics::Meets(b, mask) || !Asks(query, shape))
                            return true;
                        const std::int32_t snd = sound(shape.sound);
                        if (const auto h = physics::Ray(a, unit, length, shape.kind, shape.dimensions,
                                                        shape.radius, shape.height, shape.pose))
                            record(*h, b, shape.room, snd, prop, &shape, 1, at, 0);
                        return true;
                    });
                }
            };

            cast(c->level, c->solids, c->solidIndex.get(), -1, std::nullopt, 0);
            // The twins the hits point at, kept until their edge angles are worked out below.
            std::deque<Solid> twins;
            for (std::size_t i = 0; i < c->props.size(); ++i)
            {
                const auto &p = c->props[i];
                if (!p.enabled)
                    continue;
                const auto prop = static_cast<std::int32_t>(i);
                cast(p.meshes, p.solids, SolidIndexOf(*c, p), prop, p.mask, p.soundMaterial);
                ForEachTwin(p, mask, [&](const Solid &made, std::uint32_t bits, std::size_t at) {
                    const Solid &twin = twins.emplace_back(made);
                    if (const auto h = physics::Ray(a, unit, length, twin.kind, twin.dimensions,
                                                    twin.radius, twin.height, twin.pose))
                        record(*h, bits, twin.room, p.soundMaterial, prop, &twin, 1, p.solids.size() + at, 0);
                });
            }

            const auto order = [](const RankedHit &lhs, const RankedHit &rhs) {
                return std::tie(lhs.hit.distance, lhs.hit.prop, lhs.isSolid, lhs.shape, lhs.sub) <
                       std::tie(rhs.hit.distance, rhs.hit.prop, rhs.isSolid, rhs.shape, rhs.sub);
            };
            const std::size_t count = std::min<std::size_t>(collected.size(), capacity);
            if (count < collected.size())
                std::partial_sort(collected.begin(), collected.begin() + static_cast<std::ptrdiff_t>(count),
                                  collected.end(), order);
            else
                std::sort(collected.begin(), collected.end(), order);

            const Vec3 start{from[0], from[1], from[2]};
            const Vec3 end{to[0], to[1], to[2]};
            for (std::size_t i = 0; i < count; ++i)
            {
                hits[i] = collected[i].hit;
                if (collected[i].solid)
                    hits[i].edge_angle = EdgeAngleDegrees(
                        *collected[i].solid, start, end,
                        {hits[i].point[0], hits[i].point[1], hits[i].point[2]});
            }
            // Every hit is counted, the first `capacity` written: a caller with too little room asks again.
            return static_cast<uint32_t>(std::min<std::size_t>(collected.size(), UINT32_MAX));
        },
        uint32_t{0});
}

} // namespace

extern "C"
{

    const char *dl_last_error(void)
    {
        return lastError.c_str();
    }

    dl_collision *dl_collision_new(void)
    {
        return Guard([]() -> dl_collision * { return new dl_collision{}; }, static_cast<dl_collision *>(nullptr));
    }

    void dl_collision_free(dl_collision *c)
    {
        delete c;
    }

    int64_t dl_collision_add_level_parsed(dl_collision *c, const dl_parsed_mesh *meshes, size_t mesh_count,
                                          const dl_parsed_level_shape *shapes, size_t shape_count)
    {
        return Guard(
            [&]() -> int64_t {
                if (!c)
                {
                    Fail("null collision scene");
                    return -1;
                }
                if (shape_count > 0 && !shapes)
                {
                    Fail("null shapes pointer");
                    return -1;
                }
                if (mesh_count > 0 && !meshes)
                {
                    Fail("null meshes pointer");
                    return -1;
                }
                int64_t added = 0;
                for (size_t i = 0; i < shape_count; ++i)
                {
                    const auto &s = shapes[i];
                    const auto kind = static_cast<physics::Kind>(s.kind);
                    const auto pose = PoseFrom(s.rotation, s.translation);
                    if (kind == physics::Kind::Mesh)
                    {
                        if (s.mesh_index < 0 || static_cast<size_t>(s.mesh_index) >= mesh_count)
                            continue;
                        const auto local = MeshTriangles(meshes[static_cast<size_t>(s.mesh_index)]);
                        if (local.empty())
                            continue;
                        c->triangles += local.size();
                        c->level.Add(s.bits0, s.room, s.sound, s.double_sided != 0, s.flags, s.recorded != 0,
                                     static_cast<std::uint32_t>(i), local, pose);
                        ++added;
                    }
                    else if (PrimitiveKind(kind))
                    {
                        c->solids.push_back({s.bits0, kind, {s.dimensions[0], s.dimensions[1], s.dimensions[2]},
                                             s.radius, s.height, pose, Pose{}, s.room, s.sound, s.flags,
                                             s.recorded != 0});
                        ++added;
                    }
                }
                c->level.Build();
                c->solidIndex = c->solids.empty() ? nullptr : SolidIndex(c->solids);
                c->controllerScene.reset();
                return added;
            },
            int64_t{-1});
    }

    int64_t dl_collision_add_prop_parsed(dl_collision *c, const dl_parsed_prop_shape *shapes, size_t shape_count,
                                         const float at[3], const float turn[4], int32_t sound_material,
                                         uint64_t mesh_cache_key)
    {
        return Guard(
            [&]() -> int64_t {
                if (!c || !at || !turn)
                {
                    Fail("null collision scene or prop pose");
                    return -1;
                }
                if (shape_count > 0 && !shapes)
                {
                    Fail("null prop shapes pointer");
                    return -1;
                }
                const auto placed = physics::PoseOf({turn[0], turn[1], turn[2], turn[3]}, {at[0], at[1], at[2]});
                dl_collision::Prop prop;
                prop.placed = placed;
                prop.soundMaterial = sound_material;
                for (size_t index = 0; index < shape_count; ++index)
                {
                    const auto &shape = shapes[index];
                    const auto kind = static_cast<physics::Kind>(shape.kind);
                    const auto localPose = PoseFrom(shape.local_rotation, shape.local_translation);
                    const auto pose = physics::Compose(placed, localPose);
                    if (kind == physics::Kind::Mesh)
                    {
                        std::shared_ptr<const physics::Mesh> cooked;
                        if (mesh_cache_key != 0)
                        {
                            auto &cached = c->meshCache[{mesh_cache_key, index}];
                            if (!cached)
                            {
                                const auto local = MeshTriangles(shape.mesh);
                                if (local.empty())
                                    continue;
                                cached = std::make_shared<const physics::Mesh>(local);
                                c->triangles += local.size();
                            }
                            cooked = cached;
                        }
                        else
                        {
                            const auto local = MeshTriangles(shape.mesh);
                            if (local.empty())
                                continue;
                            cooked = std::make_shared<const physics::Mesh>(local);
                            c->triangles += local.size();
                        }
                        if (shape.is_kinematic != 0 && shape.node != nullptr && shape.node[0] != '\0')
                        {
                            std::string node(shape.node);
                            if (std::ranges::find(prop.nodes, node) == prop.nodes.end())
                                prop.nodes.push_back(node);
                            const auto inner = PoseFrom(shape.inner_rotation, shape.inner_translation);
                            prop.followers.push_back({prop.meshes.entries.size(), true, std::move(node), inner});
                        }
                        prop.meshes.AddShared(shape.mask, std::move(cooked), pose, localPose);
                        continue;
                    }
                    if (!PrimitiveKind(kind))
                        continue;
                    if (shape.is_kinematic != 0 && shape.node != nullptr && shape.node[0] != '\0')
                    {
                        std::string node(shape.node);
                        if (std::ranges::find(prop.nodes, node) == prop.nodes.end())
                            prop.nodes.push_back(node);
                        const auto inner = PoseFrom(shape.inner_rotation, shape.inner_translation);
                        prop.followers.push_back({prop.solids.size(), false, std::move(node), inner});
                    }
                    prop.solids.push_back({shape.mask, kind,
                                           {shape.dimensions[0], shape.dimensions[1], shape.dimensions[2]},
                                           shape.radius, shape.height, pose, localPose, -1, 0});
                }
                prop.meshes.Build();
                if (prop.meshes.entries.empty() && prop.solids.empty())
                    return -1;
                prop.solidIndex.dirty.store(!prop.solids.empty(), std::memory_order_relaxed);
                c->props.push_back(std::move(prop));
                if (c->controllerScene)
                {
                    try
                    {
                        AttachPropToControllerScene(*c->controllerScene, c->props.back());
                    }
                    catch (...)
                    {
                        c->props.pop_back();
                        c->controllerScene.reset();
                        throw;
                    }
                }
                return static_cast<int64_t>(c->props.size() - 1);
            },
            int64_t{-1});
    }

    int64_t dl_collision_add_trees(dl_collision *c, const dl_tree_instance *trees, size_t count)
    {
        return Guard(
            [&]() -> int64_t {
                if (!c)
                    return 0;
                constexpr float kDegrees = 0.01745328F;
                constexpr std::uint32_t kMask = 0x01001020U;
                const auto axis = [](int a, float angle) {
                    std::array<float, 4> q{};
                    q[static_cast<size_t>(a)] = std::sin(angle * 0.5F);
                    q[3] = std::cos(angle * 0.5F);
                    return q;
                };
                const auto multiply = [](const std::array<float, 4> &p, const std::array<float, 4> &q) {
                    return std::array<float, 4>{p[3] * q[0] + p[0] * q[3] + p[1] * q[2] - p[2] * q[1],
                                                p[3] * q[1] - p[0] * q[2] + p[1] * q[3] + p[2] * q[0],
                                                p[3] * q[2] + p[0] * q[1] - p[1] * q[0] + p[2] * q[3],
                                                p[3] * q[3] - p[0] * q[0] - p[1] * q[1] - p[2] * q[2]};
                };
                int64_t added = 0;
                for (size_t i = 0; trees && i < count; ++i)
                {
                    const auto &tree = trees[i];
                    const auto actor = physics::PoseOf(axis(2, tree.yaw), {tree.at[0], tree.at[1], tree.at[2]});
                    for (size_t k = 0; tree.objects && k < tree.count; ++k)
                    {
                        const auto &o = tree.objects[k];
                        Solid solid;
                        solid.bits0 = kMask;
                        const float s = tree.scale;
                        switch (o.kind)
                        {
                        case 0:
                            solid.kind = physics::Kind::Sphere;
                            solid.radius = s * o.dimensions[0];
                            break;
                        case 1:
                            solid.kind = physics::Kind::Capsule;
                            solid.radius = s * o.dimensions[0];
                            solid.height = s * o.dimensions[1];
                            break;
                        case 2:
                            solid.kind = physics::Kind::Box;
                            solid.dimensions = {s * o.dimensions[0], s * o.dimensions[1], s * o.dimensions[2]};
                            break;
                        default:
                            continue;
                        }
                        const auto turn =
                            multiply(multiply(axis(0, o.angles[0] * kDegrees), axis(1, o.angles[1] * kDegrees)),
                                     axis(2, o.angles[2] * kDegrees));
                        auto local =
                            physics::PoseOf(turn, {s * o.position[0], s * o.position[1], s * o.position[2]});
                        if (o.kind == 1)
                            local = physics::Compose(
                                local,
                                physics::PoseOf(axis(0, -1.57079637F), {0.0F, 0.0F, solid.radius + solid.height * 0.5F}));
                        solid.pose = physics::Compose(actor, local);
                        c->solids.push_back(solid);
                        ++added;
                    }
                }
                if (added > 0)
                {
                    c->solidIndex = SolidIndex(c->solids);
                    c->controllerScene.reset();
                }
                return added;
            },
            int64_t{-1});
    }

    void dl_collision_prop_enable(dl_collision *c, uint32_t prop, int enabled)
    {
        Guard([&] {
            if (!c || prop >= c->props.size() || c->props[prop].enabled == (enabled != 0))
                return;
            auto &p = c->props[prop];
            p.enabled = enabled != 0;
            if (c->controllerScene)
            {
                for (const auto &actor : p.meshActors)
                    if (actor)
                        c->controllerScene->SetEnabled(*actor, p.enabled);
                for (const auto &actor : p.solidActors)
                    if (actor)
                        c->controllerScene->SetEnabled(*actor, p.enabled);
            }
        });
    }

    void dl_collision_prop_set_mask(dl_collision *c, uint32_t prop, uint32_t mask, int written)
    {
        Guard([&] {
            const Mask over = written ? Mask(mask) : std::nullopt;
            if (!c || prop >= c->props.size() || c->props[prop].mask == over)
                return;
            auto &p = c->props[prop];
            p.mask = over;
            if (c->controllerScene)
            {
                const auto bits = [&](std::uint32_t own) { return p.mask.value_or(own); };
                for (std::size_t i = 0; i < p.meshes.entries.size() && i < p.meshActors.size(); ++i)
                    if (p.meshActors[i])
                        c->controllerScene->SetMask(*p.meshActors[i], bits(p.meshes.entries[i].bits0));
                for (std::size_t i = 0; i < p.solids.size() && i < p.solidActors.size(); ++i)
                    if (p.solidActors[i])
                        c->controllerScene->SetMask(*p.solidActors[i], bits(p.solids[i].bits0));
            }
        });
    }

    void dl_collision_prop_set_trigger_margin(dl_collision *c, uint32_t prop, float margin)
    {
        Guard([&] {
            if (c && prop < c->props.size())
                c->props[prop].triggerMargin = margin;
        });
    }

    void dl_collision_prop_set_pose(dl_collision *c, uint32_t prop, const float at[3], const float turn[4])
    {
        Guard([&] {
            if (!c || prop >= c->props.size() || !at || !turn)
                return;
            for (const float v : {at[0], at[1], at[2], turn[0], turn[1], turn[2], turn[3]})
                if (!std::isfinite(v))
                    return;
            auto &p = c->props[prop];
            p.placed = physics::PoseOf({turn[0], turn[1], turn[2], turn[3]}, {at[0], at[1], at[2]});
            for (std::size_t i = 0; i < p.meshes.entries.size(); ++i)
            {
                auto &entry = p.meshes.entries[i];
                entry.pose = physics::Compose(p.placed, entry.localPose);
                if (c->controllerScene && i < p.meshActors.size() && p.meshActors[i])
                    c->controllerScene->SetPose(*p.meshActors[i], entry.pose);
            }
            for (std::size_t i = 0; i < p.solids.size(); ++i)
            {
                auto &solid = p.solids[i];
                solid.pose = physics::Compose(p.placed, solid.localPose);
                if (c->controllerScene && i < p.solidActors.size() && p.solidActors[i])
                    c->controllerScene->SetPose(*p.solidActors[i], solid.kind, solid.dimensions, solid.radius,
                                                solid.height, solid.pose);
            }
            if (!p.solids.empty())
                p.solidIndex.dirty.store(true, std::memory_order_release);
        });
    }

    uint32_t dl_collision_prop_node_count(const dl_collision *c, uint32_t prop)
    {
        return (c && prop < c->props.size()) ? static_cast<uint32_t>(c->props[prop].nodes.size()) : 0;
    }

    const char *dl_collision_prop_node(const dl_collision *c, uint32_t prop, uint32_t at)
    {
        if (!c || prop >= c->props.size() || at >= c->props[prop].nodes.size())
            return "";
        return c->props[prop].nodes[at].c_str();
    }

    void dl_collision_prop_set_node_pose(dl_collision *c, uint32_t prop, const char *node, const float turn[4],
                                         const float at[3])
    {
        Guard([&] {
            if (!c || prop >= c->props.size() || !node || !turn || !at)
                return;
            for (const float v : {turn[0], turn[1], turn[2], turn[3], at[0], at[1], at[2]})
                if (!std::isfinite(v))
                    return;
            auto &p = c->props[prop];
            const auto nodePose = physics::PoseOf({turn[0], turn[1], turn[2], turn[3]}, {at[0], at[1], at[2]});
            bool movedSolid = false;
            for (const auto &follower : p.followers)
            {
                if (follower.node != node)
                    continue;
                if (follower.isMesh)
                {
                    auto &entry = p.meshes.entries[follower.index];
                    entry.localPose = physics::Compose(nodePose, follower.inner);
                    entry.pose = physics::Compose(p.placed, entry.localPose);
                    if (c->controllerScene && follower.index < p.meshActors.size() && p.meshActors[follower.index])
                        c->controllerScene->SetPose(*p.meshActors[follower.index], entry.pose);
                }
                else
                {
                    auto &solid = p.solids[follower.index];
                    solid.localPose = physics::Compose(nodePose, follower.inner);
                    solid.pose = physics::Compose(p.placed, solid.localPose);
                    if (c->controllerScene && follower.index < p.solidActors.size() && p.solidActors[follower.index])
                        c->controllerScene->SetPose(*p.solidActors[follower.index], solid.kind, solid.dimensions,
                                                    solid.radius, solid.height, solid.pose);
                    movedSolid = true;
                }
            }
            if (movedSolid)
                p.solidIndex.dirty.store(true, std::memory_order_release);
        });
    }

    uint32_t dl_collision_prop_own_mask(const dl_collision *c, uint32_t prop)
    {
        std::uint32_t mask = 0;
        if (c && prop < c->props.size())
        {
            for (const auto &tree : c->props[prop].meshes.entries)
                mask |= tree.bits0;
            for (const auto &solid : c->props[prop].solids)
                mask |= solid.bits0;
        }
        return mask;
    }

    uint64_t dl_collision_triangle_count(const dl_collision *c)
    {
        return c ? static_cast<uint64_t>(c->triangles) : 0;
    }

    int dl_collision_level_meets(const dl_collision *c, uint32_t mask)
    {
        if (!c)
            return 0;
        for (const auto &tree : c->level.entries)
            if (physics::Meets(tree.bits0, mask))
                return 1;
        for (const auto &solid : c->solids)
            if (physics::Meets(solid.bits0, mask))
                return 1;
        return 0;
    }

    int dl_collision_cast(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                          dl_collision_hit *hit)
    {
        return Guard(
            [&]() -> int {
                if (!c || !from || !to || !hit)
                    return 0;
                const Point a{from[0], from[1], from[2]};
                const Point d{to[0] - from[0], to[1] - from[1], to[2] - from[2]};
                const float length = std::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
                // RaycastClosestSegment (0x0082DEB0) returns false when len <= Math::EPSILON (1e-6f).
                if (!(length > 1e-6F) || !std::isfinite(length))
                    return 0;
                const Point unit{d[0] / length, d[1] / length, d[2] / length};
                return NearestHit(*c, a, unit, mask, length, *hit) ? 1 : 0;
            },
            0);
    }

    int dl_collision_overlap_capsule(const dl_collision *c, const float feet[3], float radius, float height,
                                     float centre_above, uint32_t mask)
    {
        return Guard(
            [&]() -> int {
                if (!c || !feet)
                    return 0;
                const auto capsule = physics::CreatureCapsule({feet[0], feet[1], feet[2]}, radius, height, centre_above);
                return CapsuleMeets(*c, capsule, mask, Query::Overlap, BoxOf(capsule)) ? 1 : 0;
            },
            0);
    }

    int dl_collision_overlap_sphere(const dl_collision *c, const float centre[3], float radius, uint32_t mask)
    {
        return Guard(
            [&]() -> int {
                if (!c || !centre)
                    return 0;
                const auto sphere = physics::SphereAt({centre[0], centre[1], centre[2]}, radius);
                return CapsuleMeets(*c, sphere, mask, Query::Overlap) ? 1 : 0;
            },
            0);
    }

    uint32_t dl_collision_sweep_capsule(const dl_collision *c, const float from[3], const float to[3], float radius,
                                        float height, uint32_t mask, dl_sweep_hit *hits, uint32_t capacity)
    {
        return Guard(
            [&]() -> uint32_t {
                if (!c || !from || !to || (!hits && capacity > 0))
                    return 0;
                const Point a{from[0], from[1], from[2]};
                const physics::Capsule capsule{a, Point{a[0], a[1], a[2] + height}, radius};
                std::vector<physics::SweepHit> report;
                // A capsule overlapping a shape where it starts touches it there: the start, with no normal.
                if (CapsuleMeets(*c, capsule, mask, Query::CameraSweep))
                    report.push_back({0.0F, a, {}, true});
                const Point motion{to[0] - from[0], to[1] - from[1], to[2] - from[2]};
                auto keep = [&](const std::optional<physics::SweepHit> &h) {
                    if (h)
                        report.push_back(*h);
                };
                auto sweep = [&](const MaskedMeshes &trees, const std::vector<Solid> &solids,
                                 const physics::Bounds *index, Mask over) {
                    auto bits = [over](std::uint32_t own) { return over.value_or(own); };
                    for (const auto &tree : trees.entries)
                        if (physics::Meets(bits(tree.bits0), mask) && Asks(Query::CameraSweep, tree))
                            tree.mesh->SweepAll(
                                capsule, motion, tree.shapeOf,
                                [&](const physics::SweepHit &h) { report.push_back(h); }, tree.pose, tree.doubleSided);
                    if (index)
                    {
                        index->Sweep(capsule, motion, [&](std::uint32_t at, float &) -> bool {
                            const auto &s = solids[at];
                            if (physics::Meets(bits(s.bits0), mask) && Asks(Query::CameraSweep, s))
                                keep(physics::Sweep(capsule, motion, s.kind, s.dimensions, s.radius, s.height, s.pose));
                            return true;
                        });
                    }
                };
                if (report.empty())
                {
                    sweep(c->level, c->solids, c->solidIndex.get(), std::nullopt);
                    for (const auto &prop : c->props)
                        if (prop.enabled)
                            sweep(prop.meshes, prop.solids, SolidIndexOf(*c, prop), prop.mask);
                }
                for (std::size_t i = 0; i < report.size() && i < capacity; ++i)
                {
                    const auto &h = report[i];
                    hits[i] = {h.t, {h.point[0], h.point[1], h.point[2]}, {h.normal[0], h.normal[1], h.normal[2]},
                               mask, -1, h.startsInside ? 1 : 0};
                }
                return static_cast<uint32_t>(std::min<std::size_t>(report.size(), UINT32_MAX));
            },
            uint32_t{0});
    }

    int dl_collision_sweep_first(const dl_collision *c, const float p0[3], float height, float radius,
                                 const float motion[3], uint32_t mask, const float *others, uint32_t count,
                                 dl_sweep_hit *out)
    {
        return Guard([&]() -> int {
            if (!p0 || !motion || !out)
                return 0;
            const Point a{p0[0], p0[1], p0[2]};
            const physics::Capsule capsule{a, Point{a[0], a[1], a[2] + height}, radius};
            const Point move{motion[0], motion[1], motion[2]};
            std::optional<physics::SweepHit> earliest;
            uint32_t bits0 = 0;
            int32_t other = -1;
            auto keep = [&](const std::optional<physics::SweepHit> &h, uint32_t bits, int32_t which) {
                if (h && h->t > 0.0F && (!earliest || h->t < earliest->t))
                {
                    earliest = h;
                    bits0 = bits;
                    other = which;
                }
            };
            auto sweep = [&](const MaskedMeshes &trees, const std::vector<Solid> &solids, const physics::Bounds *index,
                             Mask over) {
                auto bits = [over](std::uint32_t own) { return over.value_or(own); };
                for (const auto &tree : trees.entries)
                    if (tree.mesh && physics::Meets(bits(tree.bits0), mask) && Asks(Query::Sweep, tree))
                        keep(tree.mesh->Sweep(capsule, move, tree.pose, tree.doubleSided), bits(tree.bits0), -1);
                if (index)
                {
                    index->Sweep(capsule, move, [&](std::uint32_t at, float &) -> bool {
                        const auto &s = solids[at];
                        if (physics::Meets(bits(s.bits0), mask) && Asks(Query::Sweep, s))
                            keep(physics::Sweep(capsule, move, s.kind, s.dimensions, s.radius, s.height, s.pose),
                                 bits(s.bits0), -1);
                        return true;
                    });
                }
            };
            if (c)
            {
                sweep(c->level, c->solids, c->solidIndex.get(), std::nullopt);
                for (const auto &prop : c->props)
                    if (prop.enabled)
                        sweep(prop.meshes, prop.solids, SolidIndexOf(*c, prop), prop.mask);
            }
            for (uint32_t i = 0; others && i < count; ++i)
            {
                const float *o = others + static_cast<size_t>(i) * 5;
                const physics::Capsule them{Point{o[0], o[1], o[2]}, Point{o[0], o[1], o[2] + o[3]}, o[4]};
                keep(physics::Sweep(capsule, move, them), 0, static_cast<int32_t>(i));
            }
            if (!earliest)
                return 0;
            out->t = earliest->t;
            std::memcpy(out->point, earliest->point.data(), sizeof(float) * 3);
            std::memcpy(out->normal, earliest->normal.data(), sizeof(float) * 3);
            out->bits0 = bits0;
            out->other = other;
            out->starts_inside = earliest->startsInside ? 1 : 0;
            return 1;
        });
    }

    int dl_collision_sweep_static(const dl_collision *c, const float centre[3], float radius, const float motion[3],
                                  dl_sweep_hit *out)
    {
        return Guard([&]() -> int {
            if (!c || !centre || !motion || !out)
                return 0;
            const Point a{centre[0], centre[1], centre[2]};
            const physics::Capsule sphere{a, a, radius};
            bool inside = false;
            for (const auto &tree : c->level.entries)
            {
                if (tree.mesh && Asks(Query::Sweep, tree) && tree.mesh->Overlaps(sphere, tree.pose))
                {
                    inside = true;
                    break;
                }
            }
            if (!inside && c->solidIndex)
            {
                c->solidIndex->Overlap(sphere, [&](std::uint32_t at) -> bool {
                    const auto &s = c->solids[at];
                    if (Asks(Query::Sweep, s) && physics::Overlaps(sphere, s.kind, s.dimensions, s.radius, s.height, s.pose))
                    {
                        inside = true;
                        return false;
                    }
                    return true;
                });
            }
            if (inside)
            {
                out->t = 0.0F;
                std::memcpy(out->point, centre, sizeof(float) * 3);
                out->normal[0] = 0.0F;
                out->normal[1] = 0.0F;
                out->normal[2] = 1.0F;
                out->bits0 = 0xFFFFFFFFU;
                out->other = -1;
                out->starts_inside = 1;
                return 2;
            }
            const Point move{motion[0], motion[1], motion[2]};
            const bool moves = move[0] != 0.0F || move[1] != 0.0F || move[2] != 0.0F;
            if (moves)
            {
                std::optional<physics::SweepHit> earliest;
                auto keep = [&](const std::optional<physics::SweepHit> &h) {
                    if (h && h->t > 0.0F && (!earliest || h->t < earliest->t))
                        earliest = h;
                };
                for (const auto &tree : c->level.entries)
                    if (tree.mesh && Asks(Query::Sweep, tree))
                        keep(tree.mesh->Sweep(sphere, move, tree.pose, tree.doubleSided));
                if (c->solidIndex)
                {
                    c->solidIndex->Sweep(sphere, move, [&](std::uint32_t at, float &) -> bool {
                        const auto &s = c->solids[at];
                        if (Asks(Query::Sweep, s))
                            keep(physics::Sweep(sphere, move, s.kind, s.dimensions, s.radius, s.height, s.pose));
                        return true;
                    });
                }
                if (earliest)
                {
                    out->t = earliest->t;
                    std::memcpy(out->point, earliest->point.data(), sizeof(float) * 3);
                    std::memcpy(out->normal, earliest->normal.data(), sizeof(float) * 3);
                    out->bits0 = 0xFFFFFFFFU;
                    out->other = -1;
                    out->starts_inside = 0;
                    return 1;
                }
            }
            return 0;
        });
    }

    int dl_collision_controller_move(dl_collision *c, const dl_controller_move *move, const float *others,
                                     uint32_t count, float centre[3], uint32_t *flags)
    {
        return Guard([&] {
            if (!c || !move || !centre || !flags)
                throw std::runtime_error("null argument to PhysX controller move");
            const auto &m = *move;
            for (const float value : {m.centre[0], m.centre[1], m.centre[2], m.radius, m.height, m.motion[0],
                                      m.motion[1], m.motion[2], m.step, m.skin, m.slope, m.min_distance, m.dt})
                if (!std::isfinite(value))
                    throw std::runtime_error("non-finite PhysX controller move");
            if (m.radius <= 0.0F || m.height <= 0.0F || m.skin <= 0.0F || m.step < 0.0F || m.slope < 0.0F ||
                m.slope > 1.0F || m.min_distance <= 0.0F || m.dt < 0.0F)
                throw std::runtime_error("invalid PhysX controller move dimensions");
            auto &capsules = c->controllerOthersScratch;
            capsules.clear();
            capsules.reserve(count);
            for (uint32_t i = 0; i < count; ++i)
            {
                if (!others)
                    throw std::runtime_error("null PhysX other controllers pointer");
                const auto *o = others + static_cast<size_t>(i) * 5;
                for (size_t j = 0; j < 5; ++j)
                    if (!std::isfinite(o[j]))
                        throw std::runtime_error("non-finite PhysX other controller");
                if (o[3] <= 0.0F || o[4] <= 0.0F)
                    throw std::runtime_error("invalid PhysX other controller dimensions");
                capsules.push_back({{o[0], o[1], o[2]}, {o[0], o[1], o[2] + o[3]}, o[4]});
            }
            if (!c->controllerScene)
            {
                auto scene = std::make_unique<physics::ControllerScene>();
                for (const auto &mesh : c->level.entries)
                    if (Asks(Query::Controller, mesh))
                        scene->Add(*mesh.mesh, mesh.bits0, mesh.pose);
                for (const auto &s : c->solids)
                    if (Asks(Query::Controller, s))
                        scene->Add(s.kind, s.dimensions, s.radius, s.height, s.pose, s.bits0);
                for (auto &prop : c->props)
                    AttachPropToControllerScene(*scene, prop);
                c->controllerScene = std::move(scene);
            }
            Point at{};
            *flags = c->controllerScene->Move({m.centre[0], m.centre[1], m.centre[2]}, m.radius, m.height,
                                              {m.motion[0], m.motion[1], m.motion[2]}, m.step, m.skin, m.slope,
                                              m.min_distance, m.dt, m.mask, capsules, at);
            std::copy(at.begin(), at.end(), centre);
            return 1;
        });
    }

    uint32_t dl_collision_room_hits(const dl_collision *c, const float at[3], int32_t *rooms, uint32_t capacity)
    {
        return Guard(
            [&]() -> uint32_t {
                if (!c || !at || !rooms || capacity == 0)
                    return 0;
                const Point from{at[0], at[1], at[2] + 2.0F};
                const Point down{0.0F, 0.0F, -1.0F};
                constexpr float kMost = 1e5F;
                // Only level shapes carry a room id; props always have room == -1 and are skipped outright.
                auto isRoomShape = [](const auto &shape) {
                    return shape.room != -1 && physics::Meets(shape.bits0, physics::kRoomMask) &&
                           (shape.bits0 & 4U) == 0 && Asks(Query::Ray, shape);
                };
                struct RoomHit
                {
                    float distance;
                    std::int32_t room;
                    std::uint8_t isSolid;
                    std::size_t shape;
                    std::uint32_t sub;
                };
                const auto order = [](const RoomHit &lhs, const RoomHit &rhs) {
                    return std::tie(lhs.distance, lhs.isSolid, lhs.shape, lhs.sub) <
                           std::tie(rhs.distance, rhs.isSolid, rhs.shape, rhs.sub);
                };
                // Every hit of the one ray, as RoomAt 0x005D1E00 walks the hits of its ray: a single room (room_at)
                // is the first of these same hits, not a nearest-hit query's, whose distances differ from these in
                // their last bits where two rooms' floors meet at one height.
                std::optional<RoomHit> first;
                std::vector<RoomHit> hits;
                auto record = [&](const RoomHit &hit) {
                    if (capacity > 1)
                        hits.push_back(hit);
                    else if (!first || order(hit, *first))
                        first = hit;
                };
                for (std::size_t i = 0; i < c->level.entries.size(); ++i)
                {
                    const auto &entry = c->level.entries[i];
                    if (!isRoomShape(entry))
                        continue;
                    entry.mesh->RayAll(
                        from, down, kMost, entry.doubleSided, entry.shapeOf,
                        [&](const physics::RayHit &h, std::uint32_t sub) {
                            record({h.distance, entry.room, 0, i, sub});
                        },
                        entry.pose);
                }
                if (c->solidIndex)
                {
                    c->solidIndex->Ray(from, down, kMost, [&](std::uint32_t idx, float &) -> bool {
                        const auto &s = c->solids[idx];
                        if (!isRoomShape(s))
                            return true;
                        if (const auto h =
                                physics::Ray(from, down, kMost, s.kind, s.dimensions, s.radius, s.height, s.pose))
                            record({h->distance, s.room, 1, idx, 0});
                        return true;
                    });
                }
                if (capacity == 1)
                {
                    if (!first)
                        return 0;
                    rooms[0] = first->room;
                    return 1;
                }
                const std::size_t count = std::min<std::size_t>(hits.size(), capacity);
                if (count < hits.size())
                    std::partial_sort(hits.begin(), hits.begin() + static_cast<std::ptrdiff_t>(count), hits.end(),
                                      order);
                else
                    std::sort(hits.begin(), hits.end(), order);
                for (std::size_t i = 0; i < count; ++i)
                    rooms[i] = hits[i].room;
                return static_cast<uint32_t>(std::min<std::size_t>(hits.size(), UINT32_MAX));
            },
            uint32_t{0});
    }

    int32_t dl_collision_room_at(const dl_collision *c, const float at[3])
    {
        int32_t room = -1;
        return dl_collision_room_hits(c, at, &room, 1) != 0 ? room : -1;
    }

    uint32_t dl_collision_cast_all(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                                   dl_collision_hit *hits, uint32_t capacity)
    {
        return CastAll(c, from, to, mask, hits, capacity, Query::Report, true);
    }

    uint32_t dl_collision_cast_all_ray(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                                       dl_collision_hit *hits, uint32_t capacity)
    {
        return CastAll(c, from, to, mask, hits, capacity, Query::Ray, false);
    }

} // extern "C"
