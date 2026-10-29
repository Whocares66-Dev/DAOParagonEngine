// PhysX geometry queries behind Paragon's existing DAO-space collision API.
// Shapes stay z-up; PhysX's capsule axis conversion belongs only in this adapter.
#pragma once

#include "dao/core/Collision.h"

#include <memory>

namespace paragon::physics
{
class Mesh
{
  public:
    explicit Mesh(std::span<const dao::core::Triangle> triangles);
    ~Mesh();
    Mesh(const Mesh &) = delete;
    Mesh &operator=(const Mesh &) = delete;
    std::optional<dao::core::SweepHit> Sweep(const dao::core::Capsule &capsule, const dao::core::Point &motion) const;

  private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

std::optional<dao::core::SweepHit> Sweep(const dao::core::Capsule &capsule, const dao::core::Point &motion,
                                         dao::core::collision::Kind kind, const dao::core::Point &dimensions,
                                         float radius, float height, const dao::core::collision::Pose &pose);
std::optional<dao::core::SweepHit> Sweep(const dao::core::Capsule &capsule, const dao::core::Point &motion,
                                         const dao::core::Capsule &other);
} // namespace paragon::physics
