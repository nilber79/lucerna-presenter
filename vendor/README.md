# Copies of libraries

**libvmx** is the picture codec of [Open Media Transport](https://github.com/openmediatransport), as it is at commit `31724bb`, under the MIT License. Nothing in it is changed. `crates/omt/build.rs` compiles it. Not copied: its build scripts and the files for a Windows library of its own.

The other four are [GPUI](https://github.com/zed-industries/gpui) 0.3.0 as published on crates.io, under the Apache License 2.0, without their examples, tests and documentation. `[patch.crates-io]` in the main `Cargo.toml` puts them in the place of the published ones.

GPUI 0.3.0 can draw video frames only on macOS, and only the system's own. Lucerna needs them everywhere, up to 4K at 60 frames per second. What is changed:

- **gpui**: `surface()` takes a `SurfaceFrame` on every system: a picture in memory (BGRA, NV12 or I420) or, on Windows, a texture that another device on the same graphics card has drawn.
- **gpui_renderer_d3d11**: draws those frames. A shared texture is drawn where it is, without a copy.
- **gpui_renderer_wgpu** and **gpui_platform_apple**: draw frames from memory. The graphics card turns their colors into RGB.
- **gpui**: `Window::paint_soft_box` and `paint_ring` paint small moving things exactly where they are, between pixels too.
- **gpui**: `Window::paint_live_box`, `repaint_live` and `swap_frame` move meters and put the next frame of a video into a window that is otherwise left as it was drawn. Drawing the operator window anew for them takes time that outputs need.
- **gpui**: `Window::take_timings` says how long drawing and showing a window took, for the F9 numbers.
- **All of them**: `Window::capture_frame` draws a window that isn't on any display and hands its picture, with transparency, to the program (`capture.rs`).

The first commit that touched this folder has the files as published, so `git diff <that commit> -- vendor` shows every change.

To move to a newer GPUI: put the new published files here, apply that difference again, and compare what `surface()` and `draw_surfaces` do upstream. If upstream can do all of this one day, remove the folder and the `[patch.crates-io]` section.
