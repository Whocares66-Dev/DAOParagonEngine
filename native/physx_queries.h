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
    bool back;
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
    std::optional<SweepHit> Sweep(const Capsule &capsule, const Point &motion, const Pose &pose = {}) const;
    bool Overlaps(const Capsule &capsule, const Pose &pose = {}) const;
    // Whether a triangle of the mesh meets an axis-aligned box of the level, given by its centre and half sizes
    // (NxTriangleMeshShape::overlapAABBTriangles with world space and first contact, the second test of
    // PhysicsScene::OverlapCapsule 0x0082EC20; DAOLib #345).
    bool MeetsBox(const Point &centre, const Point &halfExtents, const Pose &pose = {}) const;
    std::optional<RayHit> Ray(const Point &from, const Point &unit, float least, float most,
                              const Pose &pose = {}) const;
    void RayAll(const Point &from, const Point &unit, float least, float most, bool frontOnly,
                void (*visit)(const RayHit &hit, std::uint32_t sub, void *ctx), void *ctx,
                const Pose &pose = {}) const;

    template <class F>
    void RayAll(const Point &from, const Point &unit, float least, float most, bool frontOnly, F &&visit,
                const Pose &pose = {}) const
    {
        auto *fn = &visit;
        RayAll(
            from, unit, least, most, frontOnly,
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

// The level's walk grid as the controller reads it: `open` holds columns * rows bytes, row by row from
// (baseX, baseY), nonzero for a cell a creature may stand in (a kind below 7, Grid::CellKind 0x00A49070).
struct Navigation
{
    float baseX = 0.0F;
    float baseY = 0.0F;
    float cell = 0.0F;
    std::uint32_t columns = 0;
    std::uint32_t rows = 0;
    std::vector<std::uint8_t> open;

    // Whether the cell over (x, y) is open; never off the grid.
    bool Open(double x, double y) const;
};

class ControllerScene
{
  public:
    ControllerScene();
    ~ControllerScene();
    ControllerScene(const ControllerScene &) = delete;
    ControllerScene &operator=(const ControllerScene &) = delete;
    // `level` marks a shape of the level's own static physics, the only ones the walk grid speaks for
    // (SetNavigation): a placeable closes its cells by a patch the grid given here does not hold.
    std::size_t Add(const Mesh &mesh, std::uint32_t mask, const Pose &pose = {}, bool enabled = true,
                    bool level = false);
    // A solid; a kinematic one (a .phy cobj of MMHNodeCollisionObjType 1, which PhysicsActor::Create makes with
    // NX_BF_KINEMATIC) is a kinematic actor that SetPose moves. Its actor's number, none for a solid with no geometry.
    std::optional<std::size_t> Add(Kind kind, const Point &dimensions, float radius, float height, const Pose &pose,
                                   std::uint32_t mask, bool kinematic = false, bool enabled = true,
                                   std::optional<float> clutterTop = std::nullopt, bool level = false);
    // The level's walk grid: a non-walkable mesh of the level met over an open cell, no higher than the step,
    // supports a step as the floor does (Move), since the grid is the game's word on where a creature may stand.
    void SetNavigation(std::shared_ptr<const Navigation> navigation);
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
std::optional<RayHit> Ray(const Point &from, const Point &unit, float least, float most, Kind kind,
                          const Point &dimensions, float radius, float height, const Pose &pose);
void RayAll(const Point &from, const Point &unit, float least, float most, bool frontOnly, Kind kind,
            const Point &dimensions, float radius, float height, const Pose &pose,
            void (*visit)(const RayHit &hit, std::uint32_t sub, void *ctx), void *ctx);

template <class F>
void RayAll(const Point &from, const Point &unit, float least, float most, bool frontOnly, Kind kind,
            const Point &dimensions, float radius, float height, const Pose &pose, F &&visit)
{
    auto *fn = &visit;
    RayAll(
        from, unit, least, most, frontOnly, kind, dimensions, radius, height, pose,
        [](const RayHit &hit, std::uint32_t sub, void *ctx) {
            (*static_cast<std::remove_reference_t<F> *>(ctx))(hit, sub);
        },
        fn);
}
} // namespace paragon::physics
