# Modern PhysX migration

Tracked by https://github.com/Whocares66-Dev/DAOParagonEngine/issues/306, branch `gh-306-physx`.

## First slice

The standalone NVIDIA PhysX SDK 5.9.1 (`110.3-omni-and-physx-5.9.1`, commit
`4f5f47733d72bc0966af6b1e469eb76acbae7d69`) is a direct CMake dependency. `native/physx.cmake` verifies
the source archive's SHA-256 and builds only PhysXCommon, PhysXCooking and PhysXFoundation as static, 64-bit CPU
libraries, using the dynamic MSVC CRT to match Rust and DAOLib. No CUDA or NVIDIA graphics hardware is needed.
The SDK at this revision is Apache-2.0; the older Rust controller port retains its original BSD notices.

`dl_collision_sweep_first` now uses `PxGeometryQuery::sweep` for the character controller's capsule against boxes,
spheres, capsules, cooked triangle meshes, and other creature capsules. Meshes are cooked once when a collision
collection is built, from DAOLib's decoded vertices rather than the game's old SDK-specific cooked bytes. Their
group masks still use DAO's `bits0 & mask` test. Primitive shapes are queried analytically, independently of the
faceted triangles retained for the old ray backend. The adapter converts the SDK's local-x capsule to DAO's
endpoint capsules and old local-y asset poses; all public coordinates remain z-up.

Movement still uses the existing Rust controller and DAO-specific stepping, sliding and initial-overlap policy.
An initial contact at distance zero is dropped, including contacts with other creatures (#246). Mesh sweeps
remain two-sided. The C ABI and Rust callers do not change.

The first configure needs network access to download the archive; subsequent builds reuse CMake's dependency
cache. For an offline source checkout of the exact pinned revision, configure CMake with
`-DFETCHCONTENT_SOURCE_DIR_PARAGON_PHYSX=<checkout>` (the repository root containing `physx/`). The adapter asserts
the SDK API version at compile time; using a different revision is a deliberate dependency update.

## Remaining work

- Port camera sweeps, overlap queries and raycasts to the SDK, preserving cursor backface policy, hit order,
  room IDs, surface sound materials, placeable ownership, and door mask/enable behavior.
- Move the scene's broad phase to PhysX as the rest of the query backend is ported. This first slice retains
  the existing grouping and primitive culling, and temporarily stores both the old ray trees and cooked meshes.
- Compare performance and movement against DAO in real levels. Existing stairs/ramp/wall tests are regression
  gates, not proof of complete PhysX 2.8 equivalence.
- Evaluate the modern SDK character controller separately; retain the known DAO differences until measured.
- Add rigid-body simulation and ragdolls when gameplay integration is ready; those are not implemented here.

## Validation

`cargo test -p daolib-sys --test collision` exercises install-free synthetic .opf assets and creature capsules:
mask filtering, hit fractions and normals, rotated boxes, old/new capsule axes, two-sided cooked meshes,
zero motion and contacts that start overlapped. `cargo test -p paragon ground:: -- --test-threads=1` includes the
existing real-install ground and movement checks. Run both through `tools/build.ps1`; `tools/check.ps1 -Check`
is the workspace formatting/lint/test/build gate.

Checked on 2026-10-29 with the installed GOG game: eight collision integration tests passed; the ground/controller
selection passed 21 tests with one pre-existing ignored recording comparison; `tools/check.ps1 -Check` passed
formatting, Clippy, all 786 workspace tests (five pre-existing ignores), and the application build. A separate clean
CMake configure downloaded and verified the pinned archive without a local source override. These checks do not
replace a new interactive side-by-side gameplay and performance comparison, which remains part of #306.
