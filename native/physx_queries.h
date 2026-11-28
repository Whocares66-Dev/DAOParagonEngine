// PhysX geometry queries behind Paragon's existing DAO-space collision API.
// Shapes stay z-up; PhysX's capsule axis conversion belongs only in this adapter.
#pragma once

#include "dao/core/Collision.h"

#include <cstddef>
#include <memory>
#include <optional>

namespace paragon::physics
{
// Stateless posed primitives for animated bodies and no-scene picking. `a` is
// the centre (or capsule endpoint), `b` the box half extents or other endpoint.
struct Geometry
{
    dao::core::collision::Kind kind;
    dao::core::Point a, b;
    std::array<float, 4> rotation;
    float radius;
};

std::optional<float> Ray(const Geometry &geometry, const dao::core::Point &from,
                         const dao::core::Point &direction, float reach);
bool OverlapsSphere(const Geometry &geometry, const dao::core::Point &centre, float radius);
bool Overlaps(const Geometry &a, const Geometry &b);

struct RayHit
{
    float distance;
    dao::core::Point point;
    dao::core::Point normal;
    bool back;
};

using WorldBounds = std::array<dao::core::Point, 2>;

// The SDK's standalone bounding-volume hierarchy accelerates analytic shapes
// without requiring a simulation scene or CUDA. Indices retain the input order.
class Bounds
{
  public:
    explicit Bounds(std::span<const WorldBounds> bounds);
    ~Bounds();
    Bounds(const Bounds &) = delete;
    Bounds &operator=(const Bounds &) = delete;
    std::vector<std::uint32_t> Ray(const dao::core::Point &from, const dao::core::Point &unit, float distance) const;
    std::vector<std::uint32_t> Overlap(const dao::core::Capsule &capsule) const;
    std::vector<std::uint32_t> Sweep(const dao::core::Capsule &capsule, const dao::core::Point &motion) const;

  private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

WorldBounds BoundsOf(dao::core::collision::Kind kind, const dao::core::Point &dimensions, float radius, float height,
                     const dao::core::collision::Pose &pose);

class Mesh
{
    friend class ControllerScene;
  public:
    explicit Mesh(std::span<const dao::core::Triangle> triangles);
    ~Mesh();
    Mesh(const Mesh &) = delete;
    Mesh &operator=(const Mesh &) = delete;
    // Each query takes the mesh's pose: a cooked mesh is kept in its own frame and shared by every placement.
    std::optional<dao::core::SweepHit> Sweep(const dao::core::Capsule &capsule, const dao::core::Point &motion,
                                             const dao::core::collision::Pose &pose = {}) const;
    bool Overlaps(const dao::core::Capsule &capsule, const dao::core::collision::Pose &pose = {}) const;
    // Whether a triangle of the mesh meets an axis-aligned box of the level, given by its centre and half sizes
    // (NxTriangleMeshShape::overlapAABBTriangles with world space and first contact, the second test of
    // PhysicsScene::OverlapCapsule 0x0082EC20; DAOLib #345).
    bool MeetsBox(const dao::core::Point &centre, const dao::core::Point &halfExtents,
                  const dao::core::collision::Pose &pose = {}) const;
    std::optional<RayHit> Ray(const dao::core::Point &from, const dao::core::Point &unit, float least,
                              float most, const dao::core::collision::Pose &pose = {}) const;

  private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

// A scene owned by the SDK CCT backend. Shared cooked meshes remain in Mesh;
// SDK shapes retain their mesh references. Access requires the collision write lock; across scenes, each one's
// making, use and release take one process-wide lock (see ControllerLock in physx_queries.cpp).
class ControllerScene
{
  public:
    ControllerScene();
    ~ControllerScene();
    ControllerScene(const ControllerScene &) = delete;
    ControllerScene &operator=(const ControllerScene &) = delete;
    void Add(const Mesh &mesh, std::uint32_t mask, const dao::core::collision::Pose &pose = {});
    // A solid; a kinematic one (a .phy cobj of MMHNodeCollisionObjType 1, which PhysicsActor::Create makes with
    // NX_BF_KINEMATIC) is a kinematic actor that SetPose moves. Its actor's number, none for a solid with no geometry.
    std::optional<std::size_t> Add(dao::core::collision::Kind kind, const dao::core::Point &dimensions, float radius,
                                   float height, const dao::core::collision::Pose &pose, std::uint32_t mask,
                                   bool kinematic = false);
    // A kinematic actor put at a new pose, as PhysicsActor::SetGlobalPose (0x0081E860) puts one where its node is.
    void SetPose(std::size_t actor, dao::core::collision::Kind kind, const dao::core::Point &dimensions, float radius,
                 float height, const dao::core::collision::Pose &pose);
    std::uint32_t Move(const dao::core::Point &centre, float radius, float height, const dao::core::Point &motion,
                       float step, float skin, float slope, float minDistance, float dt, std::uint32_t mask,
                       std::span<const dao::core::Capsule> others, dao::core::Point &out);

  private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

std::optional<dao::core::SweepHit> Sweep(const dao::core::Capsule &capsule, const dao::core::Point &motion,
                                         dao::core::collision::Kind kind, const dao::core::Point &dimensions,
                                         float radius, float height, const dao::core::collision::Pose &pose);
std::optional<dao::core::SweepHit> Sweep(const dao::core::Capsule &capsule, const dao::core::Point &motion,
                                         const dao::core::Capsule &other);
bool Overlaps(const dao::core::Capsule &capsule, dao::core::collision::Kind kind, const dao::core::Point &dimensions,
              float radius, float height, const dao::core::collision::Pose &pose);
std::optional<RayHit> Ray(const dao::core::Point &from, const dao::core::Point &unit, float least, float most,
                          dao::core::collision::Kind kind, const dao::core::Point &dimensions, float radius,
                          float height, const dao::core::collision::Pose &pose);
} // namespace paragon::physics
