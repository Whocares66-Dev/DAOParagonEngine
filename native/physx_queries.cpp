#include "physx_queries.h"

#include <cooking/PxCooking.h>
#include <extensions/PxDefaultAllocator.h>
#include <foundation/PxErrorCallback.h>
#include <foundation/PxFoundation.h>
#include <foundation/PxMat33.h>
#include <foundation/PxMathUtils.h>
#include <foundation/PxPhysicsVersion.h>
#include <geometry/PxBoxGeometry.h>
#include <geometry/PxCapsuleGeometry.h>
#include <geometry/PxGeometryQuery.h>
#include <geometry/PxSphereGeometry.h>
#include <geometry/PxTriangleMesh.h>
#include <geometry/PxTriangleMeshGeometry.h>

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

std::optional<core::SweepHit> Mesh::Sweep(const core::Capsule &capsule, const core::Point &motion) const
{
    // The existing controller's mesh sweeps are two-sided. Ray backface policy
    // is separate and remains in the old ray backend during this first slice.
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh, physx::PxMeshScale(),
                                                 physx::PxMeshGeometryFlag::eDOUBLE_SIDED);
    return Cast(capsule, motion, geometry, physx::PxTransform(physx::PxIdentity));
}

std::optional<core::SweepHit> Sweep(const core::Capsule &capsule, const core::Point &motion, core::collision::Kind kind,
                                    const core::Point &dimensions, float radius, float height,
                                    const core::collision::Pose &pose)
{
    auto transform = Transform(pose);
    switch (kind)
    {
    case core::collision::Kind::Box: {
        const physx::PxBoxGeometry geometry(Vector(dimensions));
        return geometry.isValid() ? Cast(capsule, motion, geometry, transform) : std::nullopt;
    }
    case core::collision::Kind::Sphere: {
        const physx::PxSphereGeometry geometry(radius);
        return geometry.isValid() ? Cast(capsule, motion, geometry, transform) : std::nullopt;
    }
    case core::collision::Kind::Capsule: {
        const physx::PxCapsuleGeometry geometry(radius, height * 0.5F);
        // The asset reader supplies the old SDK's local-y capsule pose.
        transform.q = transform.q * physx::PxQuat(physx::PxHalfPi, physx::PxVec3(0, 0, 1));
        return geometry.isValid() ? Cast(capsule, motion, geometry, transform) : std::nullopt;
    }
    default:
        return std::nullopt;
    }
}

std::optional<core::SweepHit> Sweep(const core::Capsule &capsule, const core::Point &motion, const core::Capsule &other)
{
    const Capsule target(other);
    return target.geometry.isValid() ? Cast(capsule, motion, target.geometry, target.pose) : std::nullopt;
}
} // namespace paragon::physics
