// Standalone, DAOLib-free C ABI implementation for Paragon's PhysX 5.9.1 collision
// and geometry queries (declared in paragon_native.h, backed by physx_queries.h).
#include "paragon_native.h"
#include "physx_queries.h"

#include <algorithm>
#include <array>
#include <cctype>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <exception>
#include <limits>
#include <map>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

namespace physics = paragon::physics;

namespace
{

thread_local std::string lastError;

void Fail(std::string what)
{
    lastError = std::move(what);
}

template <class F, class R = decltype(std::declval<F>()())> R Guard(F &&body, R fallback = R{})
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

using Tri = physics::Triangle;
using Pose = physics::Pose;
using Point = physics::Point;

Pose PoseFrom(const float rotation[9], const float translation[3])
{
    Pose pose;
    std::memcpy(pose.rotation.data(), rotation, sizeof(float) * 9);
    std::memcpy(pose.translation.data(), translation, sizeof(float) * 3);
    return pose;
}

// Cooked PhysX meshes, one for each distinct (bits0, room, sound): the room and sound are the level's actor
// record's that the shape's actor points at (-1 and 0 for a placeable's shapes and an actor without a record).
struct MaskedMeshes
{
    using Key = std::tuple<std::uint32_t, std::int32_t, std::int32_t>;
    std::map<Key, std::vector<Tri>> pending;
    struct Entry
    {
        std::uint32_t bits0;
        std::int32_t room;
        std::int32_t sound;
        std::shared_ptr<const physics::Mesh> mesh;
        // Where the mesh is: identity for the level's, baked into world space; a placeable's mesh shape is cooked once
        // in its own frame and shared by every placement of its model, posed here.
        Pose pose{};
    };
    std::vector<Entry> entries;

    void Add(std::uint32_t bits0, std::int32_t room, std::int32_t sound, const std::vector<Tri> &local,
             const Pose &pose)
    {
        auto &to = pending[{bits0, room, sound}];
        to.reserve(to.size() + local.size());
        for (const auto &t : local)
        {
            const Tri placed{physics::Apply(pose, t.a), physics::Apply(pose, t.b), physics::Apply(pose, t.c)};
            to.push_back(placed);
        }
    }

    void AddShared(std::uint32_t bits0, std::shared_ptr<const physics::Mesh> mesh, const Pose &pose)
    {
        entries.push_back({bits0, -1, 0, std::move(mesh), pose});
    }

    void Build()
    {
        for (auto &[key, tris] : pending)
            if (!tris.empty())
                entries.push_back({std::get<0>(key), std::get<1>(key), std::get<2>(key),
                                   std::make_shared<const physics::Mesh>(tris), Pose{}});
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
    std::int32_t room = -1;
    std::int32_t sound = 0;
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
    std::shared_ptr<const physics::Bounds> solidIndex = SolidIndex(solids);
    struct Prop
    {
        MaskedMeshes meshes;
        std::vector<Solid> solids;
        std::shared_ptr<const physics::Bounds> solidIndex;
        bool enabled = true;
        // Groups mask override (PhysicsActor::SetGroupsMask 0x0081E5F0); 0 keeps each shape's own.
        std::uint32_t mask = 0;
        // Model's sound material (first top node's MMHNodeSoundMaterial; 0 with none).
        std::int32_t soundMaterial = 0;
        Pose placed;
        struct Follower
        {
            std::size_t solid = 0;
            std::string node;
            Pose inner;
            // Kinematic actor index in the controller scene as last built; empty before or while prop is off.
            std::optional<std::size_t> actor;
        };
        std::vector<Follower> followers;
        std::vector<std::string> nodes;
    };
    std::vector<Prop> props;
    std::size_t triangles = 0;
    // Cooked mesh shapes of placeables' models, keyed by (mesh_cache_key, shape_index).
    std::map<std::pair<std::uint64_t, std::size_t>, std::shared_ptr<const physics::Mesh>> meshCache;
    std::unique_ptr<physics::ControllerScene> controllerScene;
};

namespace
{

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

bool CapsuleMeets(const dl_collision &c, const physics::Capsule &capsule, std::uint32_t mask,
                  const std::optional<CapsuleBox> &box = std::nullopt)
{
    auto meets = [&](const MaskedMeshes &trees, const std::vector<Solid> &solids, const physics::Bounds &index,
                     std::uint32_t over) {
        auto bits = [over](std::uint32_t own) { return over != 0 ? over : own; };
        for (const auto &tree : trees.entries)
            if (physics::Meets(bits(tree.bits0), mask) && tree.mesh->Overlaps(capsule, tree.pose) &&
                (!box || tree.mesh->MeetsBox(box->centre, box->half, tree.pose)))
                return true;
        for (const auto at : index.Overlap(capsule))
        {
            const auto &s = solids[at];
            if (physics::Meets(bits(s.bits0), mask) &&
                physics::Overlaps(capsule, s.kind, s.dimensions, s.radius, s.height, s.pose))
                return true;
        }
        return false;
    };
    if (meets(c.level, c.solids, *c.solidIndex, 0))
        return true;
    for (const auto &prop : c.props)
        if (prop.enabled && meets(prop.meshes, prop.solids, *prop.solidIndex, prop.mask))
            return true;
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
        Vec3 corner[8];
        float key[8];
        for (int i = 0; i < 8; ++i)
        {
            Vec3 p = centre;
            for (int k = 0; k < 3; ++k)
                p = Plus(p, Times(axes[k], ((i >> k) & 1 ? -1.0F : 1.0F) * s.dimensions[k]));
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
            const Vec3 e = Minus(corner[pick ^ (1 << k)], corner[pick]);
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

bool NearestHit(const dl_collision &c, const Point &from, const Point &dir, std::uint32_t mask, float least,
                float most, dl_collision_hit &hit, bool *back = nullptr)
{
    bool found = false;
    float best = most;
    auto keep = [&](const std::optional<physics::RayHit> &h, std::uint32_t bits, std::int32_t room,
                    std::int32_t sound, std::int32_t prop, const Solid *solid = nullptr) {
        if (!h || h->distance > best)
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
        if (back)
            *back = h->back;
        found = true;
    };
    auto cast = [&](const MaskedMeshes &meshes, const std::vector<Solid> &solids, const physics::Bounds &index,
                    std::int32_t prop, std::uint32_t over, std::int32_t material) {
        auto bits = [over](std::uint32_t own) { return over != 0 ? over : own; };
        auto sound = [prop, material](std::int32_t own) { return prop >= 0 ? material : own; };
        for (const auto &entry : meshes.entries)
            if (physics::Meets(bits(entry.bits0), mask))
                keep(entry.mesh->Ray(from, dir, least, best, entry.pose), bits(entry.bits0), entry.room,
                     sound(entry.sound), prop);
        for (const auto at : index.Ray(from, dir, best))
        {
            const auto &shape = solids[at];
            if (physics::Meets(bits(shape.bits0), mask))
                keep(physics::Ray(from, dir, least, best, shape.kind, shape.dimensions, shape.radius, shape.height,
                                  shape.pose),
                     bits(shape.bits0), shape.room, sound(shape.sound), prop, &shape);
        }
    };
    cast(c.level, c.solids, *c.solidIndex, -1, 0, 0);
    for (std::size_t i = 0; i < c.props.size(); ++i)
        if (c.props[i].enabled)
            cast(c.props[i].meshes, c.props[i].solids, *c.props[i].solidIndex, static_cast<std::int32_t>(i),
                 c.props[i].mask, c.props[i].soundMaterial);
    return found;
}

// Explore camera's pick (0x006490B0): nearest hit to `start`, point + normal * radius.
std::optional<Point> PickedNearestCentre(const std::vector<physics::SweepHit> &hits, const Point &start, float radius)
{
    if (hits.empty())
        return std::nullopt;
    auto squared = [&](const physics::SweepHit &h) {
        const float dx = h.point[0] - start[0];
        const float dy = h.point[1] - start[1];
        const float dz = h.point[2] - start[2];
        return dx * dx + dy * dy + dz * dz;
    };
    const physics::SweepHit *chosen = &hits[0];
    float chosenDistance = squared(*chosen);
    for (std::size_t i = 1; i < hits.size(); ++i)
    {
        const float distance = squared(hits[i]);
        if (distance < chosenDistance)
        {
            chosen = &hits[i];
            chosenDistance = distance;
        }
    }
    Point centre{};
    for (std::size_t axis = 0; axis < 3; ++axis)
    {
        if (std::isnan(chosen->point[axis]) || std::isnan(chosen->normal[axis]))
            return std::nullopt;
        centre[axis] = chosen->point[axis] + chosen->normal[axis] * radius;
    }
    return centre;
}

physics::Geometry QueryGeometryOf(const dl_geometry &g)
{
    return {static_cast<physics::Kind>(g.kind),
            {g.a[0], g.a[1], g.a[2]},
            {g.b[0], g.b[1], g.b[2]},
            {g.rotation[0], g.rotation[1], g.rotation[2], g.rotation[3]},
            g.radius};
}

uint32_t CastAll(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                 dl_collision_hit *hits, uint32_t capacity, bool frontOnly)
{
    if (!c || !from || !to || !hits || capacity == 0)
        return 0;
    const Point a{from[0], from[1], from[2]};
    const Point d{to[0] - from[0], to[1] - from[1], to[2] - from[2]};
    const float length = std::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
    if (length <= 0.0F)
        return 0;
    const Point unit{d[0] / length, d[1] / length, d[2] / length};
    uint32_t n = 0;
    float least = 1e-4F;
    bool back = false;
    while (n < capacity && NearestHit(*c, a, unit, mask, least, length, hits[n], &back))
    {
        least = std::max(hits[n].distance + 1e-3F,
                         std::nextafter(hits[n].distance, std::numeric_limits<float>::infinity()));
        if (frontOnly && back)
            continue;
        ++n;
    }
    return n;
}

} // namespace

extern "C"
{

    const char *dl_last_error(void)
    {
        return lastError.c_str();
    }

    int dl_geometry_ray(const dl_geometry *geometry, const float from[3], const float direction[3], float reach,
                        float *distance)
    {
        if (!geometry || !from || !direction || !distance)
            return 0;
        return Guard([&] {
            const auto hit = physics::Ray(QueryGeometryOf(*geometry), {from[0], from[1], from[2]},
                                          {direction[0], direction[1], direction[2]}, reach);
            if (!hit)
                return 0;
            *distance = *hit;
            return 1;
        });
    }

    int dl_geometry_overlaps_sphere(const dl_geometry *geometry, const float centre[3], float radius)
    {
        if (!geometry || !centre)
            return 0;
        return Guard([&] {
            return physics::OverlapsSphere(QueryGeometryOf(*geometry), {centre[0], centre[1], centre[2]}, radius) ? 1
                                                                                                                  : 0;
        });
    }

    int dl_geometry_overlaps(const dl_geometry *a, const dl_geometry *b)
    {
        if (!a || !b)
            return 0;
        return Guard([&] { return physics::Overlaps(QueryGeometryOf(*a), QueryGeometryOf(*b)) ? 1 : 0; });
    }

    dl_collision *dl_collision_new(void)
    {
        return new dl_collision{};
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
                        c->level.Add(s.bits0, s.room, s.sound, local, pose);
                        ++added;
                    }
                    else if (PrimitiveKind(kind))
                    {
                        c->solids.push_back({s.bits0, kind, {s.dimensions[0], s.dimensions[1], s.dimensions[2]},
                                             s.radius, s.height, pose, s.room, s.sound});
                        ++added;
                    }
                }
                c->level.Build();
                c->solidIndex = SolidIndex(c->solids);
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
                        prop.meshes.AddShared(shape.mask, std::move(cooked), pose);
                        continue;
                    }
                    if (!PrimitiveKind(kind))
                        continue;
                    if (shape.is_kinematic != 0 && shape.node != nullptr && shape.node[0] != '\0')
                    {
                        std::string node(shape.node);
                        std::ranges::transform(node, node.begin(),
                                               [](unsigned char ch) { return static_cast<char>(std::tolower(ch)); });
                        if (std::ranges::find(prop.nodes, node) == prop.nodes.end())
                            prop.nodes.push_back(node);
                        const auto inner = PoseFrom(shape.inner_rotation, shape.inner_translation);
                        prop.followers.push_back({prop.solids.size(), std::move(node), inner, std::nullopt});
                    }
                    prop.solids.push_back({shape.mask, kind,
                                           {shape.dimensions[0], shape.dimensions[1], shape.dimensions[2]},
                                           shape.radius, shape.height, pose, -1, 0});
                }
                prop.meshes.Build();
                prop.solidIndex = SolidIndex(prop.solids);
                if (prop.meshes.entries.empty() && prop.solids.empty())
                    return -1;
                c->props.push_back(std::move(prop));
                c->controllerScene.reset();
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
        if (c && prop < c->props.size() && c->props[prop].enabled != (enabled != 0))
        {
            c->props[prop].enabled = enabled != 0;
            c->controllerScene.reset();
        }
    }

    void dl_collision_prop_set_mask(dl_collision *c, uint32_t prop, uint32_t mask)
    {
        if (c && prop < c->props.size() && c->props[prop].mask != mask)
        {
            c->props[prop].mask = mask;
            c->controllerScene.reset();
        }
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
        if (!c || prop >= c->props.size() || !node || !turn || !at)
            return;
        auto &p = c->props[prop];
        const auto frame = physics::Compose(
            p.placed, physics::PoseOf({turn[0], turn[1], turn[2], turn[3]}, {at[0], at[1], at[2]}));
        bool moved = false;
        for (const auto &follower : p.followers)
        {
            if (follower.node != node)
                continue;
            auto &solid = p.solids[follower.solid];
            solid.pose = physics::Compose(frame, follower.inner);
            if (c->controllerScene && follower.actor)
                c->controllerScene->SetPose(*follower.actor, solid.kind, solid.dimensions, solid.radius, solid.height,
                                            solid.pose);
            moved = true;
        }
        if (moved)
            p.solidIndex = SolidIndex(p.solids);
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
        if (!c || !from || !to || !hit)
            return 0;
        const Point a{from[0], from[1], from[2]};
        const Point d{to[0] - from[0], to[1] - from[1], to[2] - from[2]};
        const float length = std::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
        if (length <= 0.0F)
            return 0;
        const Point unit{d[0] / length, d[1] / length, d[2] / length};
        return NearestHit(*c, a, unit, mask, 1e-4F, length, *hit) ? 1 : 0;
    }

    int dl_collision_overlap_capsule(const dl_collision *c, const float feet[3], float radius, float height,
                                     float centre_above, uint32_t mask)
    {
        if (!c || !feet)
            return 0;
        const auto capsule = physics::CreatureCapsule({feet[0], feet[1], feet[2]}, radius, height, centre_above);
        return CapsuleMeets(*c, capsule, mask, BoxOf(capsule)) ? 1 : 0;
    }

    int dl_collision_overlap_sphere(const dl_collision *c, const float centre[3], float radius, uint32_t mask)
    {
        if (!c || !centre)
            return 0;
        const auto sphere = physics::SphereAt({centre[0], centre[1], centre[2]}, radius);
        return CapsuleMeets(*c, sphere, mask) ? 1 : 0;
    }

    int dl_collision_sweep_capsule(const dl_collision *c, const float from[3], const float to[3], float radius,
                                   float height, uint32_t mask, float centre[3])
    {
        if (!c || !from || !to || !centre)
            return 0;
        const Point a{from[0], from[1], from[2]};
        const physics::Capsule capsule{a, Point{a[0], a[1], a[2] + height}, radius};
        if (CapsuleMeets(*c, capsule, mask))
        {
            std::copy(a.begin(), a.end(), centre);
            return 1;
        }
        const Point motion{to[0] - from[0], to[1] - from[1], to[2] - from[2]};
        std::vector<physics::SweepHit> hits;
        auto sweep = [&](const MaskedMeshes &trees, const std::vector<Solid> &solids, const physics::Bounds &index,
                         std::uint32_t over) {
            auto bits = [over](std::uint32_t own) { return over != 0 ? over : own; };
            for (const auto &tree : trees.entries)
                if (physics::Meets(bits(tree.bits0), mask))
                    if (auto h = tree.mesh->Sweep(capsule, motion, tree.pose))
                        hits.push_back(*h);
            for (const auto at : index.Sweep(capsule, motion))
            {
                const auto &s = solids[at];
                if (physics::Meets(bits(s.bits0), mask))
                    if (auto h = physics::Sweep(capsule, motion, s.kind, s.dimensions, s.radius, s.height, s.pose))
                        hits.push_back(*h);
            }
        };
        sweep(c->level, c->solids, *c->solidIndex, 0);
        for (const auto &prop : c->props)
            if (prop.enabled)
                sweep(prop.meshes, prop.solids, *prop.solidIndex, prop.mask);
        const auto point = PickedNearestCentre(hits, a, radius);
        if (!point)
            return 0;
        std::memcpy(centre, point->data(), sizeof(float) * 3);
        return 1;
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
            auto sweep = [&](const MaskedMeshes &trees, const std::vector<Solid> &solids, const physics::Bounds &index,
                             std::uint32_t over) {
                auto bits = [over](std::uint32_t own) { return over != 0 ? over : own; };
                for (const auto &tree : trees.entries)
                    if (tree.mesh && physics::Meets(bits(tree.bits0), mask))
                        keep(tree.mesh->Sweep(capsule, move, tree.pose), bits(tree.bits0), -1);
                for (const auto at : index.Sweep(capsule, move))
                {
                    const auto &s = solids[at];
                    if (physics::Meets(bits(s.bits0), mask))
                        keep(physics::Sweep(capsule, move, s.kind, s.dimensions, s.radius, s.height, s.pose),
                             bits(s.bits0), -1);
                }
            };
            if (c)
            {
                sweep(c->level, c->solids, *c->solidIndex, 0);
                for (const auto &prop : c->props)
                    if (prop.enabled)
                        sweep(prop.meshes, prop.solids, *prop.solidIndex, prop.mask);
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
                    if (tree.mesh)
                        keep(tree.mesh->Sweep(sphere, move, tree.pose));
                for (const auto at : c->solidIndex->Sweep(sphere, move))
                {
                    const auto &s = c->solids[at];
                    keep(physics::Sweep(sphere, move, s.kind, s.dimensions, s.radius, s.height, s.pose));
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
            bool inside = false;
            for (const auto &tree : c->level.entries)
                inside = inside || (tree.mesh && tree.mesh->Overlaps(sphere, tree.pose));
            for (const auto at : c->solidIndex->Overlap(sphere))
            {
                const auto &s = c->solids[at];
                inside = inside || physics::Overlaps(sphere, s.kind, s.dimensions, s.radius, s.height, s.pose);
            }
            if (!inside)
                return 0;
            out->t = 0.0F;
            std::memcpy(out->point, centre, sizeof(float) * 3);
            out->normal[0] = 0.0F;
            out->normal[1] = 0.0F;
            out->normal[2] = 1.0F;
            out->bits0 = 0xFFFFFFFFU;
            out->other = -1;
            out->starts_inside = 1;
            return 2;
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
            std::vector<physics::Capsule> capsules;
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
                auto add = [&](const MaskedMeshes &meshes, const std::vector<Solid> &solids, uint32_t mask) {
                    for (const auto &mesh : meshes.entries)
                        scene->Add(*mesh.mesh, mask != 0 ? mask : mesh.bits0, mesh.pose);
                    for (const auto &s : solids)
                        scene->Add(s.kind, s.dimensions, s.radius, s.height, s.pose, mask != 0 ? mask : s.bits0);
                };
                add(c->level, c->solids, 0);
                for (auto &prop : c->props)
                {
                    for (auto &follower : prop.followers)
                        follower.actor.reset();
                    if (!prop.enabled)
                        continue;
                    const auto bits = [&](uint32_t own) { return prop.mask != 0 ? prop.mask : own; };
                    for (const auto &mesh : prop.meshes.entries)
                        scene->Add(*mesh.mesh, bits(mesh.bits0), mesh.pose);
                    for (std::size_t i = 0; i < prop.solids.size(); ++i)
                    {
                        const auto &s = prop.solids[i];
                        const auto follower =
                            std::ranges::find(prop.followers, i, &dl_collision::Prop::Follower::solid);
                        const bool kinematic = follower != prop.followers.end();
                        const auto actor =
                            scene->Add(s.kind, s.dimensions, s.radius, s.height, s.pose, bits(s.bits0), kinematic);
                        if (kinematic)
                            follower->actor = actor;
                    }
                }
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
        if (!c || !at || !rooms || capacity == 0)
            return 0;
        const Point from{at[0], at[1], at[2] + 2.0F};
        const Point down{0.0F, 0.0F, -1.0F};
        float least = 1e-4F;
        dl_collision_hit hit{};
        uint32_t n = 0;
        for (int i = 0; i < 64 && n < capacity && NearestHit(*c, from, down, physics::kRoomMask, least, 1e5F, hit); ++i)
        {
            if (hit.room != -1 && (hit.bits0 & 4U) == 0)
                rooms[n++] = hit.room;
            least = hit.distance + 1e-3F;
        }
        return n;
    }

    int32_t dl_collision_room_at(const dl_collision *c, const float at[3])
    {
        int32_t room = -1;
        return dl_collision_room_hits(c, at, &room, 1) != 0 ? room : -1;
    }

    uint32_t dl_collision_cast_all(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                                   dl_collision_hit *hits, uint32_t capacity)
    {
        return CastAll(c, from, to, mask, hits, capacity, false);
    }

    uint32_t dl_collision_cast_all_front(const dl_collision *c, const float from[3], const float to[3], uint32_t mask,
                                         dl_collision_hit *hits, uint32_t capacity)
    {
        return CastAll(c, from, to, mask, hits, capacity, true);
    }

} // extern "C"
