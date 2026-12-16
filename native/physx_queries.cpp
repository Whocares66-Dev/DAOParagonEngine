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

PxVec3 Vector(const Point &v)
{
    return {v[0], v[1], v[2]};
}
Point ToPoint(const PxVec3 &v)
{
    return {v.x, v.y, v.z};
}

struct PxCapsule
{
    PxCapsuleGeometry geometry;
    PxTransform pose;

    explicit PxCapsule(const paragon::physics::Capsule &c)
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

PxTransform Transform(const Pose &p)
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

std::optional<Primitive> PrimitiveOf(Kind kind, const Point &dimensions, float radius,
                                     float height, const Pose &pose)
{
    Primitive result;
    result.pose = Transform(pose);
    switch (kind)
    {
    case Kind::Box: {
        const PxBoxGeometry geometry(Vector(dimensions));
        if (!geometry.isValid())
            return std::nullopt;
        result.geometry.storeAny(geometry);
        break;
    }
    case Kind::Sphere: {
        const PxSphereGeometry geometry(radius);
        if (!geometry.isValid())
            return std::nullopt;
        result.geometry.storeAny(geometry);
        break;
    }
    case Kind::Capsule: {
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

bool Overlap(const Capsule &capsule, const PxGeometry &target, const PxTransform &pose)
{
    const auto runtime = GetRuntime();
    const PxCapsule moving(capsule);
    return moving.geometry.isValid() && moving.pose.isValid() && pose.isValid() &&
           PxGeometryQuery::overlap(moving.geometry, moving.pose, target, pose);
}

std::optional<RayHit> Raycast(const Point &from, const Point &unit, float least, float most,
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
        result = RayHit{distance, ToPoint(origin + direction * distance), ToPoint(normal), back};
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

void RaycastAll(const Point &from, const Point &unit, float least, float most, bool frontOnly,
                const PxGeometry &geometry, const PxTransform &pose,
                void (*visit)(const RayHit &hit, std::uint32_t sub, void *ctx), void *ctx)
{
    const auto runtime = GetRuntime();
    const auto origin = Vector(from), direction = Vector(unit);
    if (!origin.isFinite() || !direction.isFinite() || !pose.isValid() || most <= least)
        return;
    const bool mesh = geometry.getType() == PxGeometryType::eTRIANGLEMESH;
    auto emit = [&](const PxGeomRaycastHit &hit, float distance, bool reverse, std::uint32_t sub) {
        if (distance < least || distance > most)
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
        if (frontOnly && back)
            return;
        if (normal.z < 0)
            normal = -normal;
        visit(RayHit{distance, ToPoint(origin + direction * distance), ToPoint(normal), back}, sub, ctx);
    };
    if (mesh)
    {
        PxHitFlags flags = PxHitFlag::eDEFAULT | PxHitFlag::eMESH_MULTIPLE;
        if (!frontOnly)
            flags |= PxHitFlag::eMESH_BOTH_SIDES;
        constexpr PxU32 kStackHits = 64;
        constexpr PxU32 kMaxHits = 65536;
        PxGeomRaycastHit stack[kStackHits];
        std::vector<PxGeomRaycastHit> overflow;
        PxGeomRaycastHit *raw = stack;
        PxU32 count = PxGeometryQuery::raycast(origin + direction * least, direction, geometry, pose, most - least,
                                               flags, kStackHits, stack);
        if (count == kStackHits)
        {
            overflow.resize(kStackHits * 2);
            for (;;)
            {
                count = PxGeometryQuery::raycast(origin + direction * least, direction, geometry, pose, most - least,
                                                 flags, static_cast<PxU32>(overflow.size()), overflow.data());
                if (count < overflow.size() || overflow.size() >= kMaxHits)
                    break;
                overflow.resize(std::min<std::size_t>(overflow.size() * 2, kMaxHits));
            }
            raw = overflow.data();
        }
        if (count == 0)
            return;
        if (count == 1)
        {
            emit(raw[0], least + raw[0].distance, false, raw[0].faceIndex);
            return;
        }
        // PhysX's eMESH_MULTIPLE tests triangles independently, so a ray grazing a shared edge or vertex of one mesh
        // reports both adjacent triangles at the same distance. Sort in-place and collapse same-side seam duplicates
        // within this mesh while keeping distinct walls and opposite-side faces.
        std::sort(raw, raw + count, [](const PxGeomRaycastHit &a, const PxGeomRaycastHit &b) {
            return a.distance != b.distance ? a.distance < b.distance : a.faceIndex < b.faceIndex;
        });
        bool hasLast[2] = {false, false};
        float lastDist[2] = {0.0F, 0.0F};
        for (PxU32 i = 0; i < count; ++i)
        {
            const float distance = least + raw[i].distance;
            if (distance < least || distance > most)
                continue;
            PxTriangle triangle;
            PxMeshQuery::getTriangle(static_cast<const PxTriangleMeshGeometry &>(geometry), pose, raw[i].faceIndex,
                                     triangle);
            PxVec3 normal;
            triangle.normal(normal);
            const bool back = normal.dot(direction) > 0;
            if (frontOnly && back)
                continue;
            const int side = back ? 1 : 0;
            const float tol = 1e-5F * std::max(1.0F, distance);
            if (hasLast[side] && distance - lastDist[side] <= tol)
                continue;
            hasLast[side] = true;
            lastDist[side] = distance;
            if (normal.z < 0)
                normal = -normal;
            visit(RayHit{distance, ToPoint(origin + direction * distance), ToPoint(normal), back}, raw[i].faceIndex,
                  ctx);
        }
        return;
    }
    PxGeomRaycastHit hit;
    if (PxGeometryQuery::raycast(origin + direction * least, direction, geometry, pose, most - least,
                                 PxHitFlag::eDEFAULT, 1, &hit) &&
        hit.distance > 0)
    {
        emit(hit, least + hit.distance, false, 0);
    }
    if (!frontOnly)
    {
        PxBounds3 bounds;
        if (PxGeometryQuery::computeGeomBounds(bounds, geometry, pose))
        {
            const float far = PxMin(most, (bounds.getCenter() - origin).dot(direction) +
                                              bounds.getExtents().dot(direction.abs()) + 0.01F);
            if (far > least &&
                PxGeometryQuery::raycast(origin + direction * far, -direction, geometry, pose, far - least,
                                         PxHitFlag::eDEFAULT, 1, &hit) &&
                hit.distance > 0)
            {
                emit(hit, far - hit.distance, true, 1);
            }
        }
    }
}

std::optional<SweepHit> Cast(const Capsule &capsule, const Point &motion, const PxGeometry &target,
                                   const PxTransform &pose)
{
    const auto runtime = GetRuntime();
    const auto delta = Vector(motion);
    const float distance = delta.magnitude();
    const PxCapsule moving(capsule);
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
    return SweepHit{hit.distance / distance, initial ? capsule.p0 : ToPoint(hit.position), ToPoint(hit.normal),
                          initial};
}
} // namespace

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
struct RayCallback : physx::PxBVH::RaycastCallback
{
    bool (*visit)(std::uint32_t, float &, void *);
    void *ctx;
    bool reportHit(physx::PxU32 index, physx::PxReal &distance) override
    {
        return visit(index, distance, ctx);
    }
};
struct OverlapCallback : physx::PxBVH::OverlapCallback
{
    bool (*visit)(std::uint32_t, void *);
    void *ctx;
    bool reportHit(physx::PxU32 index) override
    {
        return visit(index, ctx);
    }
};
} // namespace

void Bounds::Ray(const Point &from, const Point &unit, float distance,
                 bool (*visit)(std::uint32_t index, float &maxDistance, void *ctx), void *ctx) const
{
    if (!impl_->bvh || distance <= 0)
        return;
    RayCallback callback;
    callback.visit = visit;
    callback.ctx = ctx;
    impl_->bvh->raycast(Vector(from), Vector(unit), distance, callback);
}

void Bounds::Overlap(const Capsule &capsule, bool (*visit)(std::uint32_t index, void *ctx), void *ctx) const
{
    if (!impl_->bvh)
        return;
    const PxCapsule query(capsule);
    if (!query.geometry.isValid() || !query.pose.isValid())
        return;
    OverlapCallback callback;
    callback.visit = visit;
    callback.ctx = ctx;
    impl_->bvh->overlap(query.geometry, query.pose, callback);
}

void Bounds::Sweep(const Capsule &capsule, const Point &motion,
                   bool (*visit)(std::uint32_t index, float &maxDistance, void *ctx), void *ctx) const
{
    if (!impl_->bvh)
        return;
    const auto delta = Vector(motion);
    const float length = delta.magnitude();
    if (length <= 0)
    {
        Overlap(capsule, [&](std::uint32_t index) {
            float zero = 0.0F;
            return visit(index, zero, ctx);
        });
        return;
    }
    const PxCapsule query(capsule);
    if (!std::isfinite(length) || !query.geometry.isValid() || !query.pose.isValid())
        return;
    RayCallback callback;
    callback.visit = visit;
    callback.ctx = ctx;
    impl_->bvh->sweep(query.geometry, query.pose, delta / length, length, callback);
}

WorldBounds BoundsOf(Kind kind, const Point &dimensions, float radius, float height,
                     const Pose &pose)
{
    const auto runtime = GetRuntime();
    const auto shape = PrimitiveOf(kind, dimensions, radius, height, pose);
    physx::PxBounds3 bounds;
    if (!shape || !physx::PxGeometryQuery::computeGeomBounds(bounds, shape->geometry.any(), shape->pose))
        return {};
    return {ToPoint(bounds.minimum), ToPoint(bounds.maximum)};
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

Mesh::Mesh(std::span<const Triangle> triangles) : impl_(std::make_unique<Impl>())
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
    std::size_t activeOthers = 0;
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
                    bool kinematic = false, bool enabled = true)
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
        // Only word0 participates in mask filtering.
        shape->setQueryFilterData(physx::PxFilterData(mask, 0, 0, 0));
        actor->attachShape(*shape);
        shape->release();
        if (enabled)
            scene->addActor(*actor);
        actors.push_back(actor);
        return actors.size() - 1;
    }

    // The tests NxCharacter 2.8 makes of a move's down pass, as the exe's controller has them: nxcharacter.dll's
    // moveCharacter, which CCCreature::UpdateController 0x006B6880 drives through PhysicsControllerCapsule::Move
    // 0x00838240 (DAOLib dev/PATHFINDING.md, "The controller's descriptor and its move"). When the down pass touched
    // something, the move is one the capsule may not walk if the contact lies above the capsule's bottom before the
    // move plus the step (constrained climbing), or, the move falling and the touch not another controller's, if the
    // touched surface's normal has a z of at least 0 and under the slope limit: a mesh triangle's face normal, the
    // hit normal otherwise. Such a move is run again as the walk experiment (Move). Nothing else is asked of what is
    // met: neither its groups mask (Nonwalkable 0x01000000 among it) nor the walk grid takes part, and the hit report
    // the exe gives (0x00837D30) has no owner, so its onShapeHit (0x00837C00) answers nothing.
    //
    // PhysX 5's controller makes the slope test only of a static actor's triangles, a mesh's and a box's (it
    // tessellates a box), and takes constrained climbing only after its side pass touched a steep such triangle. So
    // this report makes constrained climbing of every touch, and the slope test of the touches PhysX 5 leaves alone:
    // a sphere's and a capsule's by the hit normal, a moving actor's mesh triangle by its face normal and a moving
    // actor's box by the hit normal. A static triangle's slope is left to the SDK, which differs from 2.8 there in one
    // point: it skips the test where the touched triangle rises no higher than the step above the capsule's bottom.
    // Unported, inferred (dev/inferences.csv): whether 2.8 sweeps a box as a box (judged by its hit normal) or as
    // triangles (the DLL's touched kinds, 0x10008880, keep boxes beside meshes; the sweep is not read), and whether it
    // refuses a steep triangle no higher than the step that its down pass touches at an edge, which turns on which
    // triangle its sweep reports there (not read).
    struct HitReport : physx::PxUserControllerHitReport
    {
        // A touch's triangle index where it met no triangle (PX_INVALID_U32 in the SDK's sources).
        static constexpr physx::PxU32 kNoTriangle = 0xFFFFFFFFU;

        // The capsule's bottom before the move plus its step, its slope limit, and whether the move falls: the
        // terms of the tests (Move sets them).
        double stepTop = 0.0;
        float slope = 0.0F;
        bool falling = false;
        // Whether the last down pass's touch makes the move one the capsule may not walk.
        bool nonWalkable = false;
        // The side passes' touches' normals, summed level: the upright walls of the walk experiment (Move).
        float sideNormalX = 0.0F;
        float sideNormalY = 0.0F;

        void Reset()
        {
            nonWalkable = false;
            sideNormalX = 0.0F;
            sideNormalY = 0.0F;
        }

        // moveCharacter moves straight up by the step, then level, then straight down, so a sweep is the down pass's
        // when its direction is straight down, and the side pass's when it is not straight up or down.
        static bool StraightUpOrDown(const physx::PxVec3 &dir) { return dir.x == 0.0F && dir.y == 0.0F; }

        void Touched(const physx::PxControllerHit &hit, std::optional<float> normalZ)
        {
            if (StraightUpOrDown(hit.dir))
            {
                if (hit.dir.z < 0.0F)
                    nonWalkable = hit.worldPos.z > stepTop ||
                                  (normalZ && falling && *normalZ >= 0.0F && *normalZ < slope);
                return;
            }
            sideNormalX += hit.worldNormal.x;
            sideNormalY += hit.worldNormal.y;
        }

        void onShapeHit(const physx::PxControllerShapeHit &hit) override
        {
            if (!hit.shape || !hit.actor)
                return;
            // A static actor's triangle, a mesh's or a box's, the SDK judges itself (a box's touch names no
            // triangle: the SDK's tessellation of it has none of the shape's own).
            const auto type = hit.shape->getGeometry().getType();
            const bool mesh = type == physx::PxGeometryType::eTRIANGLEMESH && hit.triangleIndex != kNoTriangle;
            if ((mesh || type == physx::PxGeometryType::eBOX) && hit.actor->is<physx::PxRigidStatic>())
                return Touched(hit, std::nullopt);
            if (!mesh)
                return Touched(hit, hit.worldNormal.z);
            physx::PxTriangle triangle;
            physx::PxMeshQuery::getTriangle(
                static_cast<const physx::PxTriangleMeshGeometry &>(hit.shape->getGeometry()),
                physx::PxShapeExt::getGlobalPose(*hit.shape, *hit.actor), hit.triangleIndex, triangle);
            physx::PxVec3 normal;
            triangle.normal(normal);
            Touched(hit, normal.z);
        }

        // Another creature's capsule: constrained climbing only, as the slope test leaves another controller alone.
        void onControllerHit(const physx::PxControllersHit &hit) override { Touched(hit, std::nullopt); }
        void onObstacleHit(const physx::PxControllerObstacleHit &) override {}
    } hitReport;

    physx::PxCapsuleController *Controller(float radius, float height, const physx::PxExtendedVec3 &centre,
                                           std::size_t userIndex)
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
        if (userIndex == 0)
            desc.reportCallback = &hitReport;
        desc.userData = reinterpret_cast<void *>(static_cast<std::uintptr_t>(userIndex));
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

std::size_t ControllerScene::Add(const Mesh &mesh, std::uint32_t mask, const Pose &pose, bool enabled)
{
    const physx::PxTriangleMeshGeometry geometry(mesh.impl_->mesh, physx::PxMeshScale(),
                                                 physx::PxMeshGeometryFlag::eDOUBLE_SIDED);
    const std::lock_guard lock(ControllerLock());
    return impl_->Add(geometry, Transform(pose), mask, false, enabled);
}

std::optional<std::size_t> ControllerScene::Add(Kind kind, const Point &dimensions, float radius, float height,
                                                const Pose &pose, std::uint32_t mask, bool kinematic, bool enabled)
{
    const auto primitive = PrimitiveOf(kind, dimensions, radius, height, pose);
    if (!primitive)
        return std::nullopt;
    const std::lock_guard lock(ControllerLock());
    return impl_->Add(primitive->geometry.any(), primitive->pose, mask, kinematic, enabled);
}

void ControllerScene::SetMask(std::size_t actor, std::uint32_t mask)
{
    const std::lock_guard lock(ControllerLock());
    if (actor >= impl_->actors.size())
        return;
    physx::PxShape *shape = nullptr;
    if (impl_->actors[actor]->getShapes(&shape, 1) == 1 && shape)
        shape->setQueryFilterData(physx::PxFilterData(mask, 0, 0, 0));
}

void ControllerScene::SetEnabled(std::size_t actor, bool enabled)
{
    const std::lock_guard lock(ControllerLock());
    if (actor >= impl_->actors.size())
        return;
    auto *a = impl_->actors[actor];
    const bool inScene = a->getScene() != nullptr;
    if (enabled && !inScene)
        impl_->scene->addActor(*a);
    else if (!enabled && inScene)
        impl_->scene->removeActor(*a, false);
}

void ControllerScene::SetPose(std::size_t actor, const Pose &pose)
{
    const auto transform = Transform(pose);
    const std::lock_guard lock(ControllerLock());
    if (transform.isValid() && actor < impl_->actors.size())
        impl_->actors[actor]->setGlobalPose(transform);
}

void ControllerScene::SetPose(std::size_t actor, Kind kind, const Point &dimensions, float radius, float height,
                              const Pose &pose)
{
    const auto primitive = PrimitiveOf(kind, dimensions, radius, height, pose);
    const std::lock_guard lock(ControllerLock());
    if (primitive && actor < impl_->actors.size())
        impl_->actors[actor]->setGlobalPose(primitive->pose);
}

std::uint32_t ControllerScene::Move(const Point &centre, float radius, float height, const Point &motion,
                                    float step, float skin, float slope, float minDistance, float dt, std::uint32_t mask,
                                    std::span<const Capsule> others, Point &out)
{
    const auto position = [](const Point &p) { return physx::PxExtendedVec3(p[0], p[1], p[2]); };
    // Held through the whole move: it makes controllers and changes this manager's observed objects,
    // which another scene's releases read (ControllerLock).
    const std::lock_guard lock(ControllerLock());
    if (!impl_->mover)
        impl_->mover = impl_->Controller(radius, height, position(centre), 0);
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
    // Keep obstacle controllers pooled at their high-water mark: park unused ones out of range and
    // exclude them via CctFilter rather than releasing and recreating PxCapsuleControllers every call.
    for (std::size_t i = 0; i < others.size(); ++i)
    {
        const auto &c = others[i];
        const auto middle = (Vector(c.p0) + Vector(c.p1)) * 0.5F;
        const float h = (Vector(c.p1) - Vector(c.p0)).magnitude();
        const physx::PxExtendedVec3 at(middle.x, middle.y, middle.z);
        if (i == impl_->others.size())
        {
            impl_->others.push_back(impl_->Controller(c.radius, h, at, i + 1));
        }
        else
        {
            auto &other = *impl_->others[i];
            if (other.getRadius() != c.radius)
                other.setRadius(c.radius);
            if (other.getHeight() != h)
                other.setHeight(h);
            other.setPosition(at);
        }
    }
    const physx::PxExtendedVec3 parked(0.0, 0.0, -1.0e6);
    for (std::size_t i = others.size(); i < impl_->activeOthers; ++i)
        impl_->others[i]->setPosition(parked);
    impl_->activeOthers = others.size();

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
    struct CctFilter : physx::PxControllerFilterCallback
    {
        std::size_t activeCount;
        explicit CctFilter(std::size_t count) : activeCount(count) {}
        bool filter(const physx::PxController &a, const physx::PxController &b) override
        {
            const auto ia = reinterpret_cast<std::uintptr_t>(a.getUserData());
            const auto ib = reinterpret_cast<std::uintptr_t>(b.getUserData());
            return ia <= activeCount && ib <= activeCount;
        }
    } cctFilter(others.size());
    const physx::PxFilterData groups(mask, 0, 0, 0);
    const physx::PxControllerFilters filters(&groups, &filter, &cctFilter);
    // The terms of NxCharacter 2.8's tests (HitReport): the capsule's bottom before the move, its centre less half
    // its height and its radius (the swept capsule's half height, height * 0.5 + radius), plus the step.
    auto &report = impl_->hitReport;
    report.stepTop = static_cast<double>(centre[2]) - height * 0.5 - radius + step;
    report.slope = slope;
    report.falling = motion[2] < 0.0F;
    report.Reset();
    auto flags = mover.move(Vector(motion), minDistance, dt, filters);
    auto at = mover.getPosition();
    if (report.nonWalkable)
    {
        // 2.8's walk experiment (moveCharacter run again from the move's start, the touched surfaces' normals laid
        // level and no up pass): the side pass slides along what it meets as along an upright wall and cannot climb
        // it, so the capsule ends no higher than it began. PhysX 5 is asked for the move again with no step; where
        // its side pass still rode up a touched surface, for the move with the motion into the touched surfaces taken
        // off, level, and where even that rode up, for the fall alone. A rise under the least distance a move takes
        // is none.
        const auto again = [&](const Point &move) {
            mover.setPosition(position(centre));
            mover.invalidateCache();
            mover.setStepOffset(0.0F);
            report.Reset();
            flags = mover.move(Vector(move), minDistance, dt, filters);
            at = mover.getPosition();
        };
        const auto rose = [&] { return at.z > static_cast<double>(centre[2]) + minDistance; };
        if (step > 0.0F)
            again(motion);
        if (rose())
        {
            const physx::PxVec3 level(motion[0], motion[1], 0.0F);
            physx::PxVec3 wall(report.sideNormalX, report.sideNormalY, 0.0F);
            const float into = wall.normalizeSafe() > 0.0F ? level.dot(wall) : 0.0F;
            if (into < 0.0F)
            {
                const physx::PxVec3 along = level - wall * into;
                again({along.x, along.y, motion[2]});
            }
            if (rose())
                again({0.0F, 0.0F, motion[2]});
        }
    }
    out = {static_cast<float>(at.x), static_cast<float>(at.y), static_cast<float>(at.z)};
    return flags;
}

bool Mesh::Overlaps(const Capsule &capsule, const Pose &pose) const
{
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh);
    return Overlap(capsule, geometry, Transform(pose));
}

bool Mesh::MeetsBox(const Point &centre, const Point &halfExtents, const Pose &pose) const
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

std::optional<RayHit> Mesh::Ray(const Point &from, const Point &unit, float least, float most,
                              const Pose &pose) const
{
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh);
    return Raycast(from, unit, least, most, geometry, Transform(pose));
}

void Mesh::RayAll(const Point &from, const Point &unit, float least, float most, bool frontOnly,
                  void (*visit)(const RayHit &hit, std::uint32_t sub, void *ctx), void *ctx,
                  const Pose &pose) const
{
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh);
    RaycastAll(from, unit, least, most, frontOnly, geometry, Transform(pose), visit, ctx);
}

std::optional<SweepHit> Mesh::Sweep(const Capsule &capsule, const Point &motion,
                                         const Pose &pose) const
{
    // The controller and camera mesh sweeps are two-sided. Ray backface policy
    // is separate: Ray() recovers authored winding from the SDK's hit triangle.
    const physx::PxTriangleMeshGeometry geometry(impl_->mesh, physx::PxMeshScale(),
                                                 physx::PxMeshGeometryFlag::eDOUBLE_SIDED);
    return Cast(capsule, motion, geometry, Transform(pose));
}

std::optional<SweepHit> Sweep(const Capsule &capsule, const Point &motion, Kind kind,
                                    const Point &dimensions, float radius, float height,
                                    const Pose &pose)
{
    const auto target = PrimitiveOf(kind, dimensions, radius, height, pose);
    return target ? Cast(capsule, motion, target->geometry.any(), target->pose) : std::nullopt;
}

bool Overlaps(const Capsule &capsule, Kind kind, const Point &dimensions, float radius,
              float height, const Pose &pose)
{
    const auto target = PrimitiveOf(kind, dimensions, radius, height, pose);
    return target && Overlap(capsule, target->geometry.any(), target->pose);
}

std::optional<RayHit> Ray(const Point &from, const Point &unit, float least, float most,
                          Kind kind, const Point &dimensions, float radius, float height,
                          const Pose &pose)
{
    const auto target = PrimitiveOf(kind, dimensions, radius, height, pose);
    return target ? Raycast(from, unit, least, most, target->geometry.any(), target->pose) : std::nullopt;
}

void RayAll(const Point &from, const Point &unit, float least, float most, bool frontOnly, Kind kind,
            const Point &dimensions, float radius, float height, const Pose &pose,
            void (*visit)(const RayHit &hit, std::uint32_t sub, void *ctx), void *ctx)
{
    const auto target = PrimitiveOf(kind, dimensions, radius, height, pose);
    if (target)
        RaycastAll(from, unit, least, most, frontOnly, target->geometry.any(), target->pose, visit, ctx);
}

std::optional<SweepHit> Sweep(const Capsule &capsule, const Point &motion, const Capsule &other)
{
    const PxCapsule target(other);
    return target.geometry.isValid() ? Cast(capsule, motion, target.geometry, target.pose) : std::nullopt;
}
} // namespace paragon::physics
