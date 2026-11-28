#include "physx_queries.h"

#include <PxPhysicsAPI.h>
#include <characterkinematic/PxCapsuleController.h>
#include <characterkinematic/PxControllerManager.h>
#include <extensions/PxDefaultCpuDispatcher.h>
#include <extensions/PxDefaultSimulationFilterShader.h>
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
#include <mutex>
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
    PxPhysics *physics = nullptr;

    Runtime()
    {
        if (!foundation)
            throw std::runtime_error("PhysX foundation creation failed");
    }
    ~Runtime()
    {
        if (physics)
            physics->release();
        foundation->release();
    }
    PxPhysics &Physics()
    {
        // Collision scenes are created under their own locks, but multiple
        // levels/tests may initialize concurrently. The one SDK instance is shared.
        static std::mutex mutex;
        const std::lock_guard lock(mutex);
        if (!physics)
            physics = PxCreatePhysics(PX_PHYSICS_VERSION, *foundation, PxTolerancesScale());
        if (!physics)
            throw std::runtime_error("PhysX physics creation failed");
        return *physics;
    }
};

std::shared_ptr<Runtime> GetRuntime()
{
    static const auto runtime = std::make_shared<Runtime>();
    return runtime;
}

// The SDK's character controllers are not safe across threads, one scene each or not (#404):
// - PxCreateControllerManager and CharacterControllerManager::release push onto, remove from, allocate and delete one
//   process-global list of managers, gControllerManagers (CctCharacterControllerManager.cpp), with no lock;
// - every manager is a deletion listener of the one PxPhysics, so releasing an actor or a controller on one thread calls
//   every other manager's onRelease there, reading its observed-object map unlocked (managers are made with
//   lockingEnabled false) while its own thread may be changing that map in move().
// So every ControllerScene's making, adding, posing, moving and release holds this one lock. The game has one level
// scene; its moves are taken one at a time anyway.
std::mutex &ControllerLock()
{
    static std::mutex mutex;
    return mutex;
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

struct ControllerScene::Impl
{
    std::shared_ptr<Runtime> runtime = GetRuntime();
    physx::PxDefaultCpuDispatcher *dispatcher = nullptr;
    physx::PxScene *scene = nullptr;
    physx::PxMaterial *material = nullptr;
    physx::PxControllerManager *manager = nullptr;
    physx::PxCapsuleController *mover = nullptr;
    std::vector<physx::PxCapsuleController *> others;
    std::vector<physx::PxRigidActor *> actors;

    ~Impl()
    {
        // Releasing the manager edits the SDK's global manager list; releasing a controller or an actor calls every
        // live manager's onRelease (ControllerLock).
        const std::lock_guard lock(ControllerLock());
        if (manager)
            manager->release();
        for (auto *actor : actors)
            actor->release();
        if (scene)
            scene->release();
        if (dispatcher)
            dispatcher->release();
        if (material)
            material->release();
    }

    std::size_t Add(const physx::PxGeometry &geometry, const physx::PxTransform &pose, std::uint32_t mask,
                    bool kinematic = false)
    {
        auto &physics = runtime->Physics();
        physx::PxRigidActor *actor = nullptr;
        if (kinematic)
        {
            auto *body = physics.createRigidDynamic(pose);
            if (body)
                body->setRigidBodyFlag(physx::PxRigidBodyFlag::eKINEMATIC, true);
            actor = body;
        }
        else
            actor = physics.createRigidStatic(pose);
        if (!actor)
            throw std::runtime_error("PhysX actor creation failed");
        auto *shape = physics.createShape(geometry, *material, true, physx::PxShapeFlag::eSCENE_QUERY_SHAPE);
        if (!shape)
        {
            actor->release();
            throw std::runtime_error("PhysX query shape creation failed");
        }
        shape->setQueryFilterData(physx::PxFilterData(mask, 0, 0, 0));
        actor->attachShape(*shape);
        shape->release();
        scene->addActor(*actor);
        actors.push_back(actor);
        return actors.size() - 1;
    }

    physx::PxCapsuleController *Controller(float radius, float height, const physx::PxExtendedVec3 &centre)
    {
        physx::PxCapsuleControllerDesc desc;
        desc.radius = radius;
        desc.height = height;
        desc.position = centre;
        // A small creature can be shorter than the SDK descriptor's default
        // step. Configure its requested step through setStepOffset before move.
        desc.stepOffset = 0;
        desc.upDirection = physx::PxVec3(0, 0, 1);
        desc.material = material;
        desc.climbingMode = physx::PxCapsuleClimbingMode::eCONSTRAINED;
        auto *controller = static_cast<physx::PxCapsuleController *>(manager->createController(desc));
        if (!controller)
            throw std::runtime_error("PhysX capsule controller creation failed");
        return controller;
    }
};

ControllerScene::ControllerScene() : impl_(std::make_unique<Impl>())
{
    // Taken in the body: if it throws, the lock is let go before impl_'s release takes it again.
    const std::lock_guard lock(ControllerLock());
    auto &physics = impl_->runtime->Physics();
    impl_->dispatcher = physx::PxDefaultCpuDispatcherCreate(0);
    physx::PxSceneDesc desc(physics.getTolerancesScale());
    desc.gravity = physx::PxVec3(0, 0, -9.81F);
    desc.cpuDispatcher = impl_->dispatcher;
    desc.filterShader = physx::PxDefaultSimulationFilterShader;
    impl_->scene = physics.createScene(desc);
    impl_->material = physics.createMaterial(0, 0, 0);
    if (!impl_->scene || !impl_->material)
        throw std::runtime_error("PhysX controller scene creation failed");
    impl_->manager = PxCreateControllerManager(*impl_->scene);
    if (!impl_->manager)
        throw std::runtime_error("PhysX controller manager creation failed");
    impl_->manager->setOverlapRecoveryModule(false);
    impl_->manager->setPreciseSweeps(true);
}

ControllerScene::~ControllerScene() = default;

void ControllerScene::Add(const Mesh &mesh, std::uint32_t mask, const core::collision::Pose &pose)
{
    const physx::PxTriangleMeshGeometry geometry(mesh.impl_->mesh, physx::PxMeshScale(),
                                                 physx::PxMeshGeometryFlag::eDOUBLE_SIDED);
    const std::lock_guard lock(ControllerLock());
    impl_->Add(geometry, Transform(pose), mask);
}

std::optional<std::size_t> ControllerScene::Add(core::collision::Kind kind, const core::Point &dimensions,
                                               float radius, float height, const core::collision::Pose &pose,
                                               std::uint32_t mask, bool kinematic)
{
    const auto primitive = PrimitiveOf(kind, dimensions, radius, height, pose);
    if (!primitive)
        return std::nullopt;
    const std::lock_guard lock(ControllerLock());
    return impl_->Add(primitive->geometry.any(), primitive->pose, mask, kinematic);
}

void ControllerScene::SetPose(std::size_t actor, core::collision::Kind kind, const core::Point &dimensions,
                              float radius, float height, const core::collision::Pose &pose)
{
    const auto primitive = PrimitiveOf(kind, dimensions, radius, height, pose);
    const std::lock_guard lock(ControllerLock());
    if (primitive && actor < impl_->actors.size())
        impl_->actors[actor]->setGlobalPose(primitive->pose);
}

std::uint32_t ControllerScene::Move(const core::Point &centre, float radius, float height, const core::Point &motion,
                                    float step, float skin, float slope, float minDistance, float dt, std::uint32_t mask,
                                    std::span<const core::Capsule> others, core::Point &out)
{
    const auto position = [](const core::Point &p) { return physx::PxExtendedVec3(p[0], p[1], p[2]); };
    // Held through the whole move: it makes and releases controllers and changes this manager's observed objects,
    // which another scene's releases read (ControllerLock).
    const std::lock_guard lock(ControllerLock());
    if (!impl_->mover)
        impl_->mover = impl_->Controller(radius, height, position(centre));
    auto &mover = *impl_->mover;
    if (mover.getRadius() != radius)
        mover.setRadius(radius);
    if (mover.getHeight() != height)
        mover.setHeight(height);
    mover.setContactOffset(skin);
    mover.setStepOffset(step);
    mover.setSlopeLimit(slope);
    mover.setPosition(position(centre));
    // This ABI is stateless across callers (several creatures share it). Do not
    // carry a previous creature's touched actor/riding history into this move.
    mover.invalidateCache();
    // The host passes only other creatures whose interaction mask includes them.
    // Real SDK controllers preserve CCT-vs-CCT semantics, including walkable tests.
    while (impl_->others.size() > others.size())
    {
        impl_->others.back()->release();
        impl_->others.pop_back();
    }
    for (size_t i = 0; i < others.size(); ++i)
    {
        const auto &c = others[i];
        const auto middle = (Vector(c.p0) + Vector(c.p1)) * 0.5F;
        const float h = (Vector(c.p1) - Vector(c.p0)).magnitude();
        const physx::PxExtendedVec3 at(middle.x, middle.y, middle.z);
        if (i == impl_->others.size())
            impl_->others.push_back(impl_->Controller(c.radius, h, at));
        auto &other = *impl_->others[i];
        if (other.getRadius() != c.radius)
            other.setRadius(c.radius);
        if (other.getHeight() != h)
            other.setHeight(h);
        other.setPosition(at);
    }
    struct Filter : physx::PxQueryFilterCallback
    {
        physx::PxQueryHitType::Enum preFilter(const physx::PxFilterData &data, const physx::PxShape *shape,
                                              const physx::PxRigidActor *, physx::PxHitFlags &) override
        {
            return (data.word0 & shape->getQueryFilterData().word0) != 0 ? physx::PxQueryHitType::eBLOCK
                                                                        : physx::PxQueryHitType::eNONE;
        }
        physx::PxQueryHitType::Enum postFilter(const physx::PxFilterData &, const physx::PxQueryHit &,
                                               const physx::PxShape *, const physx::PxRigidActor *) override
        {
            return physx::PxQueryHitType::eBLOCK;
        }
    } filter;
    const physx::PxFilterData groups(mask, 0, 0, 0);
    const physx::PxControllerFilters filters(&groups, &filter);
    const auto flags = mover.move(Vector(motion), minDistance, dt, filters);
    const auto at = mover.getPosition();
    out = {static_cast<float>(at.x), static_cast<float>(at.y), static_cast<float>(at.z)};
    return flags;
}

bool Mesh::Overlaps(const core::Capsule &capsule, const core::collision::Pose &pose) const
{
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh);
    return Overlap(capsule, geometry, Transform(pose));
}

bool Mesh::MeetsBox(const core::Point &centre, const core::Point &halfExtents, const core::collision::Pose &pose) const
{
    const auto runtime = GetRuntime();
    // PhysX 5's box takes positive half sizes; 2.8's AABB test takes a flat one too. A half size of 0 (a capsule of no
    // length) is made the least positive float, a box as flat as the SDK holds.
    const auto positive = [](float h) { return std::max(h, std::numeric_limits<float>::min()); };
    const physx::PxBoxGeometry box(positive(halfExtents[0]), positive(halfExtents[1]), positive(halfExtents[2]));
    const physx::PxTransform at(Vector(centre));
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh);
    const physx::PxTransform placed = Transform(pose);
    return box.isValid() && at.isValid() && placed.isValid() &&
           physx::PxGeometryQuery::overlap(box, at, geometry, placed);
}

std::optional<RayHit> Mesh::Ray(const core::Point &from, const core::Point &unit, float least, float most,
                              const core::collision::Pose &pose) const
{
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh);
    return Raycast(from, unit, least, most, geometry, Transform(pose));
}

std::optional<core::SweepHit> Mesh::Sweep(const core::Capsule &capsule, const core::Point &motion,
                                         const core::collision::Pose &pose) const
{
    // The controller and camera mesh sweeps are two-sided. Ray backface policy
    // is separate: Ray() recovers authored winding from the SDK's hit triangle.
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh, physx::PxMeshScale(),
                                                 physx::PxMeshGeometryFlag::eDOUBLE_SIDED);
    return Cast(capsule, motion, geometry, Transform(pose));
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
