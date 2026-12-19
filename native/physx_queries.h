// PhysX geometry queries behind Paragon's existing DAO-space collision API.
// Shapes stay z-up; PhysX's capsule axis conversion belongs only in this adapter.
#pragma once

#include "paragon_native.h"

#include <cstddef>
#include <memory>
#include <optional>
#include <span>
#include <type_traits>
#include <vector>

namespace paragon::physics
{
struct RayHit
{
    float distance;
    Point point;
    Point normal;
};

using WorldBounds = std::array<Point, 2>;

// The SDK's standalone bounding-volume hierarchy accelerates analytic shapes
// without requiring a simulation scene or CUDA.
class Bounds
{
  public:
    explicit Bounds(std::span<const WorldBounds> bounds);
    ~Bounds();
    Bounds(const Bounds &) = delete;
    Bounds &operator=(const Bounds &) = delete;

    // Invokes `visit(index, maxDistance)` for each candidate bound; writing a smaller `maxDistance` shrinks the BVH
    // traversal in-flight, and returning false aborts.
    void Ray(const Point &from, const Point &unit, float distance,
             bool (*visit)(std::uint32_t index, float &maxDistance, void *ctx), void *ctx) const;
    // Invokes `visit(index)` for each candidate bound overlapped by `capsule`; returning false aborts.
    void Overlap(const Capsule &capsule, bool (*visit)(std::uint32_t index, void *ctx), void *ctx) const;
    // Invokes `visit(index, maxDistance)` for each candidate bound hit by the sweep; returning false aborts.
    void Sweep(const Capsule &capsule, const Point &motion,
               bool (*visit)(std::uint32_t index, float &maxDistance, void *ctx), void *ctx) const;

    template <class F> void Ray(const Point &from, const Point &unit, float distance, F &&visit) const
    {
        auto *fn = &visit;
        Ray(
            from, unit, distance,
            [](std::uint32_t index, float &maxDistance, void *ctx) -> bool {
                return (*static_cast<std::remove_reference_t<F> *>(ctx))(index, maxDistance);
            },
            fn);
    }

    template <class F> void Overlap(const Capsule &capsule, F &&visit) const
    {
        auto *fn = &visit;
        Overlap(
            capsule,
            [](std::uint32_t index, void *ctx) -> bool {
                return (*static_cast<std::remove_reference_t<F> *>(ctx))(index);
            },
            fn);
    }

    template <class F> void Sweep(const Capsule &capsule, const Point &motion, F &&visit) const
    {
        auto *fn = &visit;
        Sweep(
            capsule, motion,
            [](std::uint32_t index, float &maxDistance, void *ctx) -> bool {
                return (*static_cast<std::remove_reference_t<F> *>(ctx))(index, maxDistance);
            },
            fn);
    }

  private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

WorldBounds BoundsOf(Kind kind, const Point &dimensions, float radius, float height, const Pose &pose);

class Mesh
{
    friend class ControllerScene;

  public:
    explicit Mesh(std::span<const Triangle> triangles);
    ~Mesh();
    Mesh(const Mesh &) = delete;
    Mesh &operator=(const Mesh &) = delete;
    // Each query takes the mesh's pose: a cooked mesh is kept in its own frame and shared by every placement.
    std::optional<SweepHit> Sweep(const Capsule &capsule, const Point &motion, const Pose &pose = {},
                                  bool doubleSided = false) const;
    // At most one earliest sweep hit per original NxTriangleMeshShape (`shapeOf`, empty when the mesh is one shape),
    // matching PhysicsScene::SweepCapsule (0x0082F600, NX_SF_ALL_HITS) so World::SweepCapsuleNearest (0x006490B0) can
    // select the hit whose contact point is nearest the sweep's start.
    void SweepAll(const Capsule &capsule, const Point &motion, std::span<const std::uint32_t> shapeOf,
                  void (*visit)(const SweepHit &hit, void *ctx), void *ctx, const Pose &pose = {},
                  bool doubleSided = false) const;

    template <class F>
    void SweepAll(const Capsule &capsule, const Point &motion, std::span<const std::uint32_t> shapeOf, F &&visit,
                  const Pose &pose = {}, bool doubleSided = false) const
    {
        auto *fn = &visit;
        SweepAll(
            capsule, motion, shapeOf,
            [](const SweepHit &hit, void *ctx) { (*static_cast<std::remove_reference_t<F> *>(ctx))(hit); }, fn, pose,
            doubleSided);
    }
    bool Overlaps(const Capsule &capsule, const Pose &pose = {}) const;
    // Whether one of the mesh's shapes meets both the capsule and an axis-aligned box of the level, given by its centre
    // and half sizes: PhysicsScene::OverlapCapsule (0x0082EC20) asks each mesh shape the capsule overlaps whether a
    // triangle of its own meets the box (NxTriangleMeshShape::overlapAABBTriangles with world space and first contact,
    // 0x0082EDE5-0x0082EF3C; DAOLib #345). `shapeOf` gives each triangle's shape, in the order the mesh was made from;
    // empty, the mesh is one shape.
    bool MeetsCapsuleAndBox(const Capsule &capsule, const Point &centre, const Point &halfExtents,
                            std::span<const std::uint32_t> shapeOf, const Pose &pose = {}) const;
    // A ray's answer for this mesh as a shape, its back faces culled unless the shape is double-sided
    // (NX_MESH_DOUBLE_SIDED; TriangleMeshShape::raycast, PhysXCore.dll 2.8.1.21 0x100F7CF0): the nearest triangle, or
    // at most one closest hit per original NxTriangleMeshShape (`shapeOf`, empty when the mesh is one shape), matching
    // Scene::raycastAllShapes (0x100CCE20).
    std::optional<RayHit> Ray(const Point &from, const Point &unit, float most, bool doubleSided,
                              const Pose &pose = {}) const;
    void RayAll(const Point &from, const Point &unit, float most, bool doubleSided,
                std::span<const std::uint32_t> shapeOf,
                void (*visit)(const RayHit &hit, std::uint32_t sub, void *ctx), void *ctx,
                const Pose &pose = {}) const;

    template <class F>
    void RayAll(const Point &from, const Point &unit, float most, bool doubleSided,
                std::span<const std::uint32_t> shapeOf, F &&visit, const Pose &pose = {}) const
    {
        auto *fn = &visit;
        RayAll(
            from, unit, most, doubleSided, shapeOf,
            [](const RayHit &hit, std::uint32_t sub, void *ctx) {
                (*static_cast<std::remove_reference_t<F> *>(ctx))(hit, sub);
            },
            fn, pose);
    }

  private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

// A scene owned by the SDK CCT backend. Shared cooked meshes remain in Mesh;
// SDK shapes retain their mesh references. Access requires the collision write lock; across scenes, each one's
// making, use and release take one process-wide lock (see ControllerLock in physx_queries.cpp).
inline constexpr std::uint32_t kWalkable = 0x02000000U;

class ControllerScene
{
  public:
    ControllerScene();
    ~ControllerScene();
    ControllerScene(const ControllerScene &) = delete;
    ControllerScene &operator=(const ControllerScene &) = delete;
    std::size_t Add(const Mesh &mesh, std::uint32_t mask, const Pose &pose = {}, bool kinematic = false,
                    bool enabled = true);
    // A solid; a kinematic one (a .phy cobj of MMHNodeCollisionObjType 1, which PhysicsActor::Create makes with
    // NX_BF_KINEMATIC) is a kinematic actor that SetPose moves. Its actor's number, none for a solid with no geometry.
    std::optional<std::size_t> Add(Kind kind, const Point &dimensions, float radius, float height, const Pose &pose,
                                   std::uint32_t mask, bool kinematic = false, bool enabled = true);
    // Updates an actor's query mask or scene membership in place without rebuilding the scene.
    void SetMask(std::size_t actor, std::uint32_t mask);
    void SetEnabled(std::size_t actor, bool enabled);
    // Updates a mesh actor's global pose in place.
    void SetPose(std::size_t actor, const Pose &pose);
    // A primitive actor put at a new pose, as PhysicsActor::SetGlobalPose (0x0081E860) puts one where its node is.
    void SetPose(std::size_t actor, Kind kind, const Point &dimensions, float radius, float height, const Pose &pose);
    std::uint32_t Move(const Point &centre, float radius, float height, const Point &motion, float step, float skin,
                       float slope, float minDistance, float dt, std::uint32_t mask, std::span<const Capsule> others,
                       Point &out);

  private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

std::optional<SweepHit> Sweep(const Capsule &capsule, const Point &motion, Kind kind, const Point &dimensions,
                              float radius, float height, const Pose &pose);
std::optional<SweepHit> Sweep(const Capsule &capsule, const Point &motion, const Capsule &other);
bool Overlaps(const Capsule &capsule, Kind kind, const Point &dimensions, float radius, float height, const Pose &pose);
std::optional<RayHit> Ray(const Point &from, const Point &unit, float most, Kind kind,
                          const Point &dimensions, float radius, float height, const Pose &pose);
} // namespace paragon::physics
