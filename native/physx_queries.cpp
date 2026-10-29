#include "physx_queries.h"

#include <cooking/PxCooking.h>
#include <extensions/PxDefaultAllocator.h>
#include <foundation/PxBounds3.h>
#include <foundation/PxErrorCallback.h>
#include <foundation/PxFoundation.h>
#include <foundation/PxMat33.h>
#include <foundation/PxMathUtils.h>
#include <foundation/PxPhysicsVersion.h>
#include <geometry/PxBVH.h>
#include <geometry/PxBoxGeometry.h>
#include <geometry/PxCapsuleGeometry.h>
#include <geometry/PxGeometryHelpers.h>
#include <geometry/PxGeometryQuery.h>
#include <geometry/PxMeshQuery.h>
#include <geometry/PxSphereGeometry.h>
#include <geometry/PxTriangle.h>
#include <geometry/PxTriangleMesh.h>
#include <geometry/PxTriangleMeshGeometry.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <limits>
#include <stdexcept>

namespace paragon::physics
{
namespace
{
namespace core = dao::core;
using namespace physx;
static_assert(PX_PHYSICS_VERSION == ((5 << 24) | (9 << 16) | (1 << 8)));

struct Errors : PxErrorCallback
{
    void reportError(PxErrorCode::Enum code, const char *message, const char *file, int line) override
    {
        std::fprintf(stderr, "PhysX error %d: %s (%s:%d)\n", static_cast<int>(code), message, file, line);
    }
};

struct Runtime
{
    PxDefaultAllocator allocator;
    Errors errors;
    PxFoundation *foundation = PxCreateFoundation(PX_PHYSICS_VERSION, allocator, errors);

    Runtime()
    {
        if (!foundation)
            throw std::runtime_error("PhysX foundation creation failed");
    }
    ~Runtime()
    {
        foundation->release();
    }
};

std::shared_ptr<Runtime> GetRuntime()
{
    static const auto runtime = std::make_shared<Runtime>();
    return runtime;
}

PxVec3 Vector(const core::Point &v)
{
    return {v[0], v[1], v[2]};
}
core::Point Point(const PxVec3 &v)
{
    return {v.x, v.y, v.z};
}

struct Capsule
{
    PxCapsuleGeometry geometry;
    PxTransform pose;

    explicit Capsule(const core::Capsule &c)
    {
        const auto a = Vector(c.p0), b = Vector(c.p1);
        const auto axis = b - a;
        const float length = axis.magnitude();
        geometry = PxCapsuleGeometry(c.radius, length * 0.5F);
        // Modern PhysX capsules run along local x, DAO's endpoint capsules along z.
        pose = PxTransform((a + b) * 0.5F,
                           length > 0 ? PxShortestRotation(PxVec3(1, 0, 0), axis / length) : PxQuat(PxIdentity));
    }
};

PxTransform Transform(const core::collision::Pose &p)
{
    const auto &r = p.rotation;
    // DAO stores rows; PxMat33's constructor takes columns.
    PxQuat rotation(PxMat33(PxVec3(r[0], r[3], r[6]), PxVec3(r[1], r[4], r[7]), PxVec3(r[2], r[5], r[8])));
    rotation.normalize();
    return PxTransform(Vector(p.translation), rotation);
}

struct Primitive
{
    PxGeometryHolder geometry;
    PxTransform pose;
};

std::optional<Primitive> PrimitiveOf(const Geometry &g)
{
    Primitive result;
    if (!Vector(g.a).isFinite() || !Vector(g.b).isFinite())
        return std::nullopt;
    switch (g.kind)
    {
    case core::collision::Kind::Sphere: {
        const PxSphereGeometry sphere(g.radius);
        if (!sphere.isValid())
            return std::nullopt;
        result.geometry.storeAny(sphere);
        result.pose = PxTransform(Vector(g.a));
        break;
    }
    case core::collision::Kind::Capsule: {
        if (!(Vector(g.b) - Vector(g.a)).isFinite() ||
            !std::isfinite((Vector(g.b) - Vector(g.a)).magnitude()))
            return std::nullopt;
        const Capsule capsule(core::Capsule{g.a, g.b, g.radius});
        if (!capsule.geometry.isValid() || !capsule.pose.isValid())
            return std::nullopt;
        result.geometry.storeAny(capsule.geometry);
        result.pose = capsule.pose;
        break;
    }
    case core::collision::Kind::Box: {
        const PxBoxGeometry box(Vector(g.b));
        PxQuat rotation(g.rotation[0], g.rotation[1], g.rotation[2], g.rotation[3]);
        if (!box.isValid() || !rotation.isFinite() || !std::isfinite(rotation.magnitudeSquared()) ||
            rotation.magnitudeSquared() <= 0)
            return std::nullopt;
        rotation.normalize();
        result.geometry.storeAny(box);
        result.pose = PxTransform(Vector(g.a), rotation);
        break;
    }
    default:
        return std::nullopt;
    }
    return result;
}

std::optional<Primitive> PrimitiveOf(core::collision::Kind kind, const core::Point &dimensions, float radius,
                                     float height, const core::collision::Pose &pose)
{
    Primitive result;
    result.pose = Transform(pose);
    switch (kind)
    {
    case core::collision::Kind::Box: {
        const PxBoxGeometry geometry(Vector(dimensions));
        if (!geometry.isValid())
            return std::nullopt;
        result.geometry.storeAny(geometry);
        break;
    }
    case core::collision::Kind::Sphere: {
        const PxSphereGeometry geometry(radius);
        if (!geometry.isValid())
            return std::nullopt;
        result.geometry.storeAny(geometry);
        break;
    }
    case core::collision::Kind::Capsule: {
        const PxCapsuleGeometry geometry(radius, height * 0.5F);
        if (!geometry.isValid())
            return std::nullopt;
        result.geometry.storeAny(geometry);
        // The asset reader supplies the old SDK's local-y capsule pose.
        result.pose.q = result.pose.q * PxQuat(PxHalfPi, PxVec3(0, 0, 1));
        break;
    }
    default:
        return std::nullopt;
    }
    return result;
}

bool Overlap(const core::Capsule &capsule, const PxGeometry &target, const PxTransform &pose)
{
    const auto runtime = GetRuntime();
    const Capsule moving(capsule);
    return moving.geometry.isValid() && moving.pose.isValid() && pose.isValid() &&
           PxGeometryQuery::overlap(moving.geometry, moving.pose, target, pose);
}

std::optional<RayHit> Raycast(const core::Point &from, const core::Point &unit, float least, float most,
                              const PxGeometry &geometry, const PxTransform &pose)
{
    const auto runtime = GetRuntime();
    const auto origin = Vector(from), direction = Vector(unit);
    if (!origin.isFinite() || !direction.isFinite() || !pose.isValid() || most <= least)
        return std::nullopt;
    const bool mesh = geometry.getType() == PxGeometryType::eTRIANGLEMESH;
    std::optional<RayHit> result;
    auto keep = [&](const PxGeomRaycastHit &hit, float distance, bool reverse) {
        if (distance < least || distance > most || (result && distance >= result->distance))
            return;
        auto normal = hit.normal;
        bool back = reverse;
        if (mesh)
        {
            PxTriangle triangle;
            PxMeshQuery::getTriangle(static_cast<const PxTriangleMeshGeometry &>(geometry), pose, hit.faceIndex,
                                     triangle);
            triangle.normal(normal);
            back = normal.dot(direction) > 0;
        }
        // GroundHeight uses the upper normal, while cursor filtering needs the
        // authored face orientation before that flip (0x00685430; #285).
        if (normal.z < 0)
            normal = -normal;
        result = RayHit{distance, Point(origin + direction * distance), Point(normal), back};
    };
    PxGeomRaycastHit hit;
    const auto flags = PxHitFlag::eDEFAULT | PxHitFlag::eMESH_BOTH_SIDES;
    if (PxGeometryQuery::raycast(origin + direction * least, direction, geometry, pose, most - least, flags, 1, &hit))
    {
        // A solid containing the origin reports an artificial t=0 hit rather
        // than its exit. The reverse SDK ray below supplies the real exit.
        if (mesh || hit.distance > 0)
            keep(hit, least + hit.distance, false);
    }
    if (!mesh)
    {
        PxBounds3 bounds;
        if (PxGeometryQuery::computeGeomBounds(bounds, geometry, pose))
        {
            // Keep the reverse origin just beyond this shape, rather than at
            // an unbounded ground ray's far end, to avoid subtracting 100 km
            // float distances to recover a centimetre-scale contact.
            const float far = PxMin(most, (bounds.getCenter() - origin).dot(direction) +
                                              bounds.getExtents().dot(direction.abs()) + 0.01F);
            if (far > least &&
                PxGeometryQuery::raycast(origin + direction * far, -direction, geometry, pose, far - least,
                                         PxHitFlag::eDEFAULT, 1, &hit) &&
                hit.distance > 0)
                keep(hit, far - hit.distance, true);
        }
    }
    return result;
}

std::optional<core::SweepHit> Cast(const core::Capsule &capsule, const core::Point &motion, const PxGeometry &target,
                                   const PxTransform &pose)
{
    const auto runtime = GetRuntime();
    const auto delta = Vector(motion);
    const float distance = delta.magnitude();
    const Capsule moving(capsule);
    if (!std::isfinite(distance) || distance <= 0 || !delta.isFinite() || !moving.geometry.isValid() ||
        !moving.pose.isValid() || !pose.isValid())
        return std::nullopt;
    PxGeomSweepHit hit;
    if (!PxGeometryQuery::sweep(delta / distance, distance, moving.geometry, moving.pose, target, pose, hit,
                                PxHitFlag::eDEFAULT | PxHitFlag::ePRECISE_SWEEP))
        return std::nullopt;
    // Initial overlaps have no valid contact point. The controller drops t=0
    // below; do not read an unspecified PhysX hit position in that case.
    const bool initial = hit.hadInitialOverlap();
    return core::SweepHit{hit.distance / distance, initial ? capsule.p0 : Point(hit.position), Point(hit.normal),
                          initial};
}
} // namespace

std::optional<float> Ray(const Geometry &geometry, const core::Point &from, const core::Point &direction, float reach)
{
    const auto runtime = GetRuntime();
    const auto target = PrimitiveOf(geometry);
    const auto origin = Vector(from), delta = Vector(direction);
    const float length = delta.magnitude();
    if (!target || !origin.isFinite() || !std::isfinite(reach) || reach < 0)
        return std::nullopt;
    // A collapsed segment is a point query, as the placement safety API's
    // reference test treats it. No zero direction is handed to raycast.
    if (reach == 0)
        return PxGeometryQuery::pointDistance(origin, target->geometry.any(), target->pose) == 0
                   ? std::optional<float>(0.0F)
                   : std::nullopt;
    if (!delta.isFinite() || !std::isfinite(length) || length <= 0)
        return std::nullopt;
    PxGeomRaycastHit hit;
    if (!PxGeometryQuery::raycast(origin, delta / length, target->geometry.any(), target->pose, reach,
                                   PxHitFlag::eDEFAULT, 1, &hit))
        return std::nullopt;
    return hit.distance;
}

bool OverlapsSphere(const Geometry &geometry, const core::Point &centre, float radius)
{
    const auto runtime = GetRuntime();
    const auto target = PrimitiveOf(geometry);
    const PxSphereGeometry sphere(radius);
    return target && sphere.isValid() && Vector(centre).isFinite() &&
           PxGeometryQuery::overlap(sphere, PxTransform(Vector(centre)), target->geometry.any(), target->pose);
}

bool Overlaps(const Geometry &a, const Geometry &b)
{
    const auto runtime = GetRuntime();
    const auto first = PrimitiveOf(a), second = PrimitiveOf(b);
    return first && second &&
           PxGeometryQuery::overlap(first->geometry.any(), first->pose, second->geometry.any(), second->pose);
}

struct Bounds::Impl
{
    std::shared_ptr<Runtime> runtime = GetRuntime();
    physx::PxBVH *bvh = nullptr;
    ~Impl()
    {
        if (bvh)
            bvh->release();
    }
};

Bounds::Bounds(std::span<const WorldBounds> input) : impl_(std::make_unique<Impl>())
{
    if (input.empty())
        return;
    if (input.size() > std::numeric_limits<physx::PxU32>::max())
        throw std::runtime_error("too many PhysX bounds");
    std::vector<physx::PxBounds3> bounds;
    bounds.reserve(input.size());
    for (const auto &box : input)
        bounds.emplace_back(Vector(box[0]), Vector(box[1]));
    physx::PxBVHDesc desc;
    desc.bounds.count = static_cast<physx::PxU32>(bounds.size());
    desc.bounds.stride = sizeof(physx::PxBounds3);
    desc.bounds.data = bounds.data();
    impl_->bvh = PxCreateBVH(desc);
    if (!impl_->bvh)
        throw std::runtime_error("PhysX BVH creation failed");
}

Bounds::~Bounds() = default;

namespace
{
struct RayCandidates : physx::PxBVH::RaycastCallback
{
    std::vector<std::uint32_t> indices;
    bool reportHit(physx::PxU32 index, physx::PxReal &) override
    {
        indices.push_back(index);
        return true;
    }
};
struct OverlapCandidates : physx::PxBVH::OverlapCallback
{
    std::vector<std::uint32_t> indices;
    bool reportHit(physx::PxU32 index) override
    {
        indices.push_back(index);
        return true;
    }
};
} // namespace

std::vector<std::uint32_t> Bounds::Ray(const core::Point &from, const core::Point &unit, float distance) const
{
    RayCandidates hits;
    if (impl_->bvh && distance > 0)
        impl_->bvh->raycast(Vector(from), Vector(unit), distance, hits);
    std::sort(hits.indices.begin(), hits.indices.end());
    return hits.indices;
}

std::vector<std::uint32_t> Bounds::Overlap(const core::Capsule &capsule) const
{
    const Capsule query(capsule);
    OverlapCandidates hits;
    if (impl_->bvh && query.geometry.isValid() && query.pose.isValid())
        impl_->bvh->overlap(query.geometry, query.pose, hits);
    std::sort(hits.indices.begin(), hits.indices.end());
    return hits.indices;
}

std::vector<std::uint32_t> Bounds::Sweep(const core::Capsule &capsule, const core::Point &motion) const
{
    const auto delta = Vector(motion);
    const float length = delta.magnitude();
    if (length <= 0)
        return Overlap(capsule);
    const Capsule query(capsule);
    RayCandidates hits;
    if (impl_->bvh && std::isfinite(length) && query.geometry.isValid() && query.pose.isValid())
        impl_->bvh->sweep(query.geometry, query.pose, delta / length, length, hits);
    std::sort(hits.indices.begin(), hits.indices.end());
    return hits.indices;
}

WorldBounds BoundsOf(core::collision::Kind kind, const core::Point &dimensions, float radius, float height,
                     const core::collision::Pose &pose)
{
    const auto runtime = GetRuntime();
    const auto shape = PrimitiveOf(kind, dimensions, radius, height, pose);
    physx::PxBounds3 bounds;
    if (!shape || !physx::PxGeometryQuery::computeGeomBounds(bounds, shape->geometry.any(), shape->pose))
        return {};
    return {Point(bounds.minimum), Point(bounds.maximum)};
}

struct Mesh::Impl
{
    // Keep the foundation alive until after the cooked mesh is released.
    std::shared_ptr<Runtime> runtime = GetRuntime();
    physx::PxTriangleMesh *mesh = nullptr;
    ~Impl()
    {
        if (mesh)
            mesh->release();
    }
};

Mesh::Mesh(std::span<const core::Triangle> triangles) : impl_(std::make_unique<Impl>())
{
    if (triangles.empty() || triangles.size() > std::numeric_limits<physx::PxU32>::max() / 3)
        throw std::runtime_error("invalid PhysX triangle count");
    std::vector<physx::PxVec3> points;
    std::vector<physx::PxU32> indices;
    points.reserve(triangles.size() * 3);
    indices.reserve(triangles.size() * 3);
    for (const auto &t : triangles)
        for (const auto &p : {t.a, t.b, t.c})
        {
            indices.push_back(static_cast<physx::PxU32>(points.size()));
            points.push_back(Vector(p));
        }
    physx::PxTriangleMeshDesc desc;
    desc.points.count = static_cast<physx::PxU32>(points.size());
    desc.points.stride = sizeof(physx::PxVec3);
    desc.points.data = points.data();
    desc.triangles.count = static_cast<physx::PxU32>(triangles.size());
    desc.triangles.stride = 3 * sizeof(physx::PxU32);
    desc.triangles.data = indices.data();
    const physx::PxCookingParams params{physx::PxTolerancesScale()};
    impl_->mesh = PxCreateTriangleMesh(params, desc);
    if (!impl_->mesh)
        throw std::runtime_error("PhysX triangle mesh cooking failed");
}

Mesh::~Mesh() = default;

bool Mesh::Overlaps(const core::Capsule &capsule) const
{
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh);
    return Overlap(capsule, geometry, physx::PxTransform(physx::PxIdentity));
}

std::optional<RayHit> Mesh::Ray(const core::Point &from, const core::Point &unit, float least, float most) const
{
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh);
    return Raycast(from, unit, least, most, geometry, physx::PxTransform(physx::PxIdentity));
}

std::optional<core::SweepHit> Mesh::Sweep(const core::Capsule &capsule, const core::Point &motion) const
{
    // The controller and camera mesh sweeps are two-sided. Ray backface policy
    // is separate: Ray() recovers authored winding from the SDK's hit triangle.
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh, physx::PxMeshScale(),
                                                 physx::PxMeshGeometryFlag::eDOUBLE_SIDED);
    return Cast(capsule, motion, geometry, physx::PxTransform(physx::PxIdentity));
}

std::optional<core::SweepHit> Sweep(const core::Capsule &capsule, const core::Point &motion, core::collision::Kind kind,
                                    const core::Point &dimensions, float radius, float height,
                                    const core::collision::Pose &pose)
{
    const auto target = PrimitiveOf(kind, dimensions, radius, height, pose);
    return target ? Cast(capsule, motion, target->geometry.any(), target->pose) : std::nullopt;
}

bool Overlaps(const core::Capsule &capsule, core::collision::Kind kind, const core::Point &dimensions, float radius,
              float height, const core::collision::Pose &pose)
{
    const auto target = PrimitiveOf(kind, dimensions, radius, height, pose);
    return target && Overlap(capsule, target->geometry.any(), target->pose);
}

std::optional<RayHit> Ray(const core::Point &from, const core::Point &unit, float least, float most,
                          core::collision::Kind kind, const core::Point &dimensions, float radius, float height,
                          const core::collision::Pose &pose)
{
    const auto target = PrimitiveOf(kind, dimensions, radius, height, pose);
    return target ? Raycast(from, unit, least, most, target->geometry.any(), target->pose) : std::nullopt;
}

std::optional<core::SweepHit> Sweep(const core::Capsule &capsule, const core::Point &motion, const core::Capsule &other)
{
    const Capsule target(other);
    return target.geometry.isValid() ? Cast(capsule, motion, target.geometry, target.pose) : std::nullopt;
}
} // namespace paragon::physics
