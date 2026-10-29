// PhysX geometry queries behind Paragon's existing DAO-space collision API.
// Shapes stay z-up; PhysX's capsule axis conversion belongs only in this adapter.
#pragma once

#include "dao/core/Collision.h"

#include <memory>

namespace paragon::physics
{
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
  public:
    explicit Mesh(std::span<const dao::core::Triangle> triangles);
    ~Mesh();
    Mesh(const Mesh &) = delete;
    Mesh &operator=(const Mesh &) = delete;
    std::optional<dao::core::SweepHit> Sweep(const dao::core::Capsule &capsule, const dao::core::Point &motion) const;
    bool Overlaps(const dao::core::Capsule &capsule) const;
    std::optional<RayHit> Ray(const dao::core::Point &from, const dao::core::Point &unit, float least,
                              float most) const;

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
