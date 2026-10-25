# winit 0.30.13, patched for Paragon (#221)

This is winit 0.30.13 as published on crates.io (the version Bevy 0.20.0 resolves), Apache-2.0 (`LICENSE`), wired in by `[patch.crates-io]` in the workspace `Cargo.toml` and excluded from the workspace's rustfmt and clippy. Every change is marked `// Paragon:` and is Windows only (`src/platform_impl/windows/`):

- `monitor.rs`: `MonitorHandle::size` returned `get_monitor_info(..).unwrap()`'s size and panicked ("Invalid monitor handle") when the monitor was gone, inside Bevy's `create_monitors` (bevy_winit, run on every event-loop iteration) when a display sleeps, a remote desktop session starts or ends, or a monitor is unplugged between the listing and the query. It answers 0x0 now. `name` answers `None` and `native_identifier` an empty string for the same. `position`, `scale_factor`, `refresh_rate_millihertz` and `video_modes` already answered defaults upstream (0,0; 1.0 from a 96 DPI fallback; `None`; none).
- `window.rs`: entering exclusive fullscreen on a monitor that is gone returned from the closure instead of unwrapping (Paragon does not use exclusive fullscreen).
- `monitor.rs`: the test `paragon_tests::a_gone_monitor_has_no_size_and_no_name`, run with `cargo test --manifest-path third_party/winit/Cargo.toml --lib paragon_tests`.

When Bevy's winit moves to another version, copy that version in, re-apply these changes (or drop the patch if upstream no longer unwraps), and update `THIRD-PARTY-NOTICES.md`.
