# Physics behavioral audit

Audited 2026-12-08 against the installed GOG
`$PARAGON_GAME/bin_ship/DAOrigins.exe` (COFF i386), SHA-256
`2346caee611002d4dff6ecef68eb315b63a37004dd98b39c11a9c26c0b45bfb3`.
The addresses are executable virtual addresses. Verified instructions with:

```sh
objdump -d --x86-asm-syntax=intel --start-address=0x0082D02C \
  --stop-address=0x0082D086 $PARAGON_GAME/bin_ship/DAOrigins.exe
```

Use the ranges below to reproduce the other inspections. The exported symbol
labels printed by objdump do not reliably name these internal functions.
Secondary reference: read-only `daodecomp/src/Physics/{PhysicsCloth,PhysicsActor,PhysicsScene}.cpp`
and `daodecomp/src/Rendering/{ClothWind,ObjectNodeCloth}.cpp`.
Tests in `src/contract_tests.rs` cite the relevant instructions locally.

| Module | Verified GOG ranges | Contract / audit result |
| --- | --- | --- |
| `cloth.rs` | `0x00563950–0x00563E40`, `0x008304F0–0x00830779`, `0x008308B0–0x00830CAA` | Wind replaces all three external-acceleration components. Attachment types 1/2 hold by shapes, 3 by vertex. No invented default pins. |
| `cloth_wind.rs` | `0x00586270–0x00586B00`, `0x005C8830–0x005C88D4`, `0x00830780–0x008308AA`, cloth update range above | Channel smoothing, .05 channel time cap, rate limiting only on growing steps, strict negative gust/sample timers, random draw order and axis weighting, world strength scaling, bounds and run gates agree for represented inputs. |
| `object_node.rs` | `0x0055E9D0–0x0055EC73`, `0x0055DBE0–0x0055DCA3`, `0x0055A970–0x0055AA45`, `0x005413E0–0x005414DC` | Dynamic actors supply world pose only when dirty and clear the dirty flag. Other nodes compose; only kinematic actors receive the resulting pose. Export ownership, tint cap, and material-parameter gates agree. |
| `physics_actor.rs` | `0x0081CE60–0x0081DAAB`, `0x008398F0–0x00839AD3`, `0x0081C9B0–0x0081CB40`, `0x0081E5F0–0x0081E6B8`, `0x00A3C9E0–0x00A3CA09` | Box draw order, six faces, axis-aligned points with oriented normals, capsule projection, sphere radial draws, fallback shapes, UTF-16 loose-name comparisons, additive half-extent margins and mask replacement agree. |
| `physics_scene.rs` | `0x0082CCC0–0x0082D0AE`, `0x0082DE1D–0x0082DE50`, `0x0082E420–0x0082E540` | Fixed timing configuration, pause override, one-second elapsed cap and raycast epsilon verified. **Bug fixed:** unordered elapsed must survive the elapsed cap. |

## Confirmed regression

`Simulate` loads 1 at `0x0082D055`, compares it to elapsed at `0x0082D057`,
and uses `TEST AH,5; JNP` at `0x0082D05D–0x0082D060`. Greater/equal elapsed
is capped; unordered elapsed follows `0x0082D062`, leaving the input intact.
Rust's previous `elapsed.min(1.0)` substituted 1 for NaN and fabricated a full
second of time. The explicit `elapsed > LONGEST_ELAPSED` branch preserves NaN.
`scene_nan_elapsed_is_not_converted_to_one_second` fails before the fix.
Its zero-step result describes the Rust accumulator, not undocumented DLL
behavior on NaN.

## Coverage boundaries and existing approximations

* **Cloth stepping, damping, and constraints:** this crate has no particle
  buffers, integrator, damping coefficient API, stretch/bend solver, or PhysX
  binding. The executable transfers bending/stiffness/damping fields into
  `NxClothDesc` (`0x00830B20–0x00830B46`) and invokes `createCloth` through
  slot `+0x20C` at `0x00830C92`. Those algorithms live in the external PhysX
  DLL, not in this EXE. Tests cover simulation activation, wind response
  damping, acceleration replacement, and attachment projection; they cannot
  establish particle damping or constraint convergence. No replacement solver
  was invented to manufacture coverage.
* **Attachment projection:** names, local attachment positions, tearing flags,
  missing-shape early return, and actual shape containment are absent from
  `Attachment`. `held` intentionally deduplicates pins and rejects missing or
  out-of-range IDs, whereas GOG passes the IDs to PhysX. Tests label this host
  behavior separately from verified dispatch.
* **Hierarchy/transforms:** `object_node.rs` selects transform ownership. It
  does not store parents, children, or matrices. The executable composes at
  `0x0055EA6E–0x0055EB66`, removes owner scale from the kinematic pose at
  `0x0055EBC3–0x0055EC33`, and recurses through children at
  `0x0055EC54–0x0055EC6B`. Tests verify ownership and independent dirty flags,
  plus node-vs-object export binding, not matrix multiplication or hierarchy
  mutation that this crate cannot perform.
* **Fixed accumulator:** the EXE verifies `setTiming(1/30, 1, FIXED)` and the
  time passed into `simulate`. Accumulation, fractional carry and discarded
  excess whole steps remain the module's existing PhysX DLL inference.
  The tests preserve that inferred host contract, not a claim of EXE proof.
* **Randomness:** wind seed 1 remains inferred. Shape draw closures abstract
  separate original global RNG streams. Geodesic sampling is tested with a
  local seed, avoiding interference from global state in parallel tests.
* **Masks/triggers:** the API models mask bits0 and twin half extents, not the
  NxActor enumeration, all four mask words, shape creation, or local pose copy.
* The full world-wind proxy/SpeedTree lifecycle and a 10,000-second resample
  are outside the new contracts; existing detailed wind unit tests remain.

No behavior mismatch was found in the other represented public rules.
