# Integration test harness: design proposal

Status: proposal, nothing implemented. Written against `main` at `02d115e`.

## Why

The repo has no tests and no CI. Two bugs, both still present on `main`, only show up
with a live server and real Vulkan:

1. **Toplevels of clients that never bind `wl_seat` never map.** `XdgSurface::get_toplevel`
   reads `display.seat` when the toplevel is created, and `create_panel_item` returns early
   with "no seat available, cannot map toplevel". No panel item, no panel shell, no window.
2. **shm uploads free their command buffer and semaphores before Vulkan finishes.**
   `submit_uploads` calls `queue.submit(.., None)` and drops the built command buffer when
   it returns. The semaphores live on in per-upload tasks, which drop them early on error
   paths. Nothing waits on a fence for the GPU.

Each fix needs a test that fails before the fix and passes after it. No unit test that
just copies the code; the test drives the real service.

## What exists today

- **This repo:** one binary crate plus `display-socket-finder`. No `tests/`, no
  `.github/workflows`. `flake.nix` builds with crane but has no `checks`.
- **The service needs a server for everything.** `VkContext::init` asks the server for its
  render device (`RenderDevice::primary_server_device`), textures go out as dmatex imports,
  and frame pacing comes from server frame events.
- **The panel shell boundary is a clean seam.** With `--default-panel-shell-path`, the
  service launches that program with `SDXR_PROTECTED_PANEL=path:{name}:{secret}`,
  `SDXR_WL_APP_ID` and `SDXR_WL_TITLE`. The program connects to
  `$XDG_RUNTIME_DIR/stardust-protected-panel-provider/{name}`, calls `get_panel`, and then
  receives `PanelShell` calls: `toplevel_app_id`, `toplevel_resized`, and
  `update_surface_dmatex` for every frame. Those calls show what a real shell like Flatland
  would see.
- **Vulkan messages are already logged.** `vulkan_ctx.rs` installs a debug-utils messenger
  that logs validation errors as `VK-Validation` at ERROR level. With
  `VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation`, lifetime bugs come out in the service
  log.
- **The server has no headless mode.** Without `DISPLAY` or `WAYLAND_DISPLAY` it runs as an
  OpenXR app and needs a runtime. `--force-flatscreen` needs an X or Wayland display (Xvfb
  works). There is no offscreen flag.
- **Software rendering does not work upstream yet.** On lavapipe the server panics or finds
  no render node. nixpkgs carries four patches to make it work: a render-node fallback in
  the server, a no-panic change in `stardust-xr-cme`'s `get_phys_dev_node_id`, a CPU-adapter
  fallback in this repo's `vulkan_ctx.rs`, and an explicit-modifier fix in the vulkano fork.
  **Any harness without a GPU depends on these.**
- **A DRM render node with timeline syncobjs is required** for the service's timelines.
  lavapipe also needs `/dev/udmabuf` to export DMA-BUFs. Kernel source:
  `virtio-gpu` sets `DRIVER_SYNCOBJ | DRIVER_SYNCOBJ_TIMELINE`. `vgem` (`GEM | RENDER`) and
  `vkms` (`MODESET | ATOMIC | GEM`) do not. **So `modprobe vgem` on a bare CI runner is not
  enough.**
- **What GitHub-hosted runners give:** no GPU. Standard Linux runners are 4 vCPU and 16 GB
  RAM for public repos. They have hardware-accelerated KVM (changelog of 2024-04-02; enable
  it with a udev rule for `/dev/kvm`). A QEMU guest with `virtio-gpu` gives a render node
  that has syncobj timelines.
- **Precedent in the Stardust repos:**
  - `server/flake.nix` has `checks.gnome-graphical-test`, a NixOS VM test run by Hercules CI.
    It only takes a screenshot and asserts nothing.
  - `asteroids` has `#[tokio::test]`s that connect to a live server, run by hand.
  - `flatland` CI runs `nix build` and `nix flake check`.
  - No repo has a mock server.
- **Proven setup outside this repo:** `nixos/tests/stardust-xr/` in nixpkgs boots a VM with
  virtio-gpu, udmabuf, Xorg, `stardust-xr-server --force-flatscreen` on lavapipe, this
  service with Flatland as the default panel shell, and `wayland-colorbar` (a shm client
  that never binds `wl_seat`). It checks the window by finding the colour bars in a
  screenshot.

## Shared pieces (every shape uses them)

- **Probe client** (`tests/probe-client`, Rust, `wayland-client`):
  - creates an `xdg_toplevel` with app id `probe` and never binds `wl_seat`;
  - commits N shm frames, each a different solid colour, paced by frame callbacks;
  - prints one JSON line per event (configure, frame done) and exits.
- **Probe shell** (`tests/probe-shell`, Rust, `stardust-xr-panels`): the default panel
  shell. It reads `SDXR_PROTECTED_PANEL`, accepts the panel item, and prints one JSON line
  per `PanelShell` call.
- **Assertions are pure functions** over the parsed event lists and log lines:
  `fn verdict(client: &[ClientEvent], shell: &[ShellEvent], log: &[LogLine]) -> Result<(), Failure>`.
  Processes, sockets and files stay in the runner at the edge.
- **Bug 1 assertion:** the probe shell starts with `SDXR_WL_APP_ID=probe`, `get_panel`
  returns `Success`, and at least one `update_surface_dmatex(Toplevel, ..)` arrives within
  the timeout. Before the fix the shell never starts, because the seat check comes before
  `spawn_default_panel_shell`.
- **Bug 2 assertion:** the service runs under the Khronos validation layer while the client
  pushes about 300 frames as fast as frame callbacks allow. Pass means:
  - zero `VK-Validation` ERROR lines;
  - the client sees every frame callback;
  - the shell gets the same number of `update_surface_dmatex` calls;
  - the service is still alive.

  Expected messages before the fix: destroying an in-use semaphore, and resetting or freeing
  an in-use command buffer. **Unconfirmed:** someone has to show it failing on lavapipe
  before we rely on it.

These probes test the general path (any seatless client, any shm stream), not
`wayland-colorbar` in particular.

## Shape A: mock server in the test process

**Components:**
- A `tests/` crate implements the server side of the gluon interfaces the service calls.
  `stardust-xr-protocol` already generates `*Handler` traits for them:
  - always: `ServerInterfaceHandler`, `SpatialInterfaceHandler`, `DmatexInterfaceHandler`,
    the keymap store;
  - for the no-shell fallback path, also Lines, Field, Model and Query.
- The mock binds its sockets under a temporary `XDG_RUNTIME_DIR` with a fixed
  `STARDUST_INSTANCE`. It spawns the real service binary (`CARGO_BIN_EXE_...`), the probe
  shell and the probe client.
- It also records every call it receives, so tests can assert on dmatex imports directly.

**Bug tests:** as above. The mock also lets a test assert "one dmatex import per frame"
without the probe shell.

**CI needs:** the service still creates real Vulkan images and timeline syncobjs, so it
still needs lavapipe, a syncobj-capable render node and udmabuf. On GitHub that means a VM
anyway. No X server and no server build.

**Cost:**
- High to build: a fake for every server call on the paths under test, including the
  render-device handshake and dmatex timeline import.
- High to maintain: the protocol is at `0.53.0-rc` and changes often. Every server-side
  change means updating the mock by hand.

**Risks:**
- It tests the service against our idea of the server, not the server. That breaks the
  "prove it in the real app" rule at the most important boundary.
- It saves no devices: CI still needs a render node.
- No other Stardust repo does this, so upstream may not want to own it.

## Shape B: real server, plain `cargo test`

**Components:**
- `tests/integration.rs` (`#[tokio::test]`, `#[ignore]` by default, like asteroids) starts:
  1. `Xvfb`;
  2. `stardust-xr-server --force-flatscreen -e <ready script>`, found on `PATH`;
  3. the service built by cargo, with `--default-panel-shell-path` set to the probe shell;
  4. the probe client.
- Each test gets its own `XDG_RUNTIME_DIR` and `STARDUST_INSTANCE`, so tests can run in
  parallel.
- `just test-integration` wraps it.

**Bug tests:** as above, against the real server.

**CI needs:**
- A Linux machine with a render node that has syncobj timelines, which means a real GPU or
  a VM.
- `/dev/udmabuf` if it renders on lavapipe.
- Xvfb, Mesa (lavapipe), Vulkan validation layers, and a server binary.

A bare GitHub runner cannot do it (no suitable DRM device). A self-hosted GPU runner or a
dev's machine can.

**Cost:**
- Low to build: about two probes plus a few hundred lines of runner.
- Low to maintain: it follows the real protocol through the crates it already depends on.
- Getting a server binary is the awkward part: `cargo install --git` builds Bevy (slow), or
  use a distro or nix package.

**Risks:**
- No CI on hosted runners unless the VM from Shape C is added, so tests may rot.
- Results depend on the host: driver, Mesa version, compositor or no compositor.
- Server version skew: CI and devs may test against different servers.

## Shape C: NixOS VM test as a flake check

**Components:**
- `flake.nix` gains `checks.<system>.integration = pkgs.testers.runNixOSTest ./nix/test.nix`,
  the same mechanism as the server's `gnome-graphical-test`.
- The VM:
  - QEMU `-device virtio-gpu-pci`, a udev rule for `udmabuf`, Xorg, lavapipe, validation
    layers;
  - the server from a `server` flake input (with the software patch until it lands);
  - this checkout built by crane, with the probes as extra binaries.
- The Python test script starts the units, waits for the socket, collects the probes' JSON
  and the journal, and asserts. The nixpkgs `stardust-xr-flatland` test is the template.
  Screenshots are optional evidence, not the assertion.

**Bug tests:** as above, written in the Python test script.

**CI needs:**
- GitHub Actions `ubuntu-latest`: enable KVM with a udev rule, install Nix, run
  `nix flake check`.
- Or Hercules CI, which the server already uses.
- No GPU. The `stardustxr.cachix.org` cache would save rebuilding the server.

**Cost:**
- Medium to build: the nixpkgs test already proves the VM config.
- Medium to maintain: Nix knowledge needed; the flake inputs need bumping.
- Each run means a VM boot plus the build: minutes, not seconds. I have not timed it on a
  hosted runner.

**Risks:**
- Contributors without Nix cannot run it.
- The assertions sit in Python, not Rust, which is a different style from the code.
- An uncached server build may exceed the 14 GB disk of a hosted runner. Untested.

## Shape D: Shape B's tests, run by Shape C's VM (recommended)

**Components:**
- The Rust integration tests from B are the one source of truth.
- The flake builds the test binaries (`cargo test --no-run` via crane) and the probes. A
  thin NixOS VM test boots the device setup from C and runs that test binary inside it.
  The Python script only starts the run and copies the result out.

**Bug tests:** as above, in Rust.

**CI needs:** as C, a KVM runner and Nix. A dev with a GPU (or a VM) can still run
`cargo test -- --ignored` without Nix.

**Cost:**
- B's code plus a short VM file.
- Building test binaries in crane and running them in a VM is less common than either part
  alone, so expect some glue work.

**Risks:** C's runtime and disk risks remain. Two ways to run the same tests can disagree,
so the VM is the reference.

## Recommendation

**Shape D.**

- **Real app:** it runs the real server, real service, real Vulkan (lavapipe) and real
  panel shell protocol. Only the shell and client are stand-ins, and they go through the
  public protocols like any other shell or client.
- **Style:** the tests are Rust, in the repo, run by `cargo test`, which matches asteroids'
  live-server tests. CI reuses the server's NixOS VM pattern and the device setup already
  proven in nixpkgs.
- **Hosted CI:** it runs on free hosted runners through KVM and virtio-gpu. None of the
  bare-runner options can provide a syncobj render node.

**Why not A:** it costs the most, still needs the devices, and swaps the server for a guess.

Where I am unsure:
- **The shm assertion:** whether the validation layer reports bug 2 reliably on lavapipe.
  If it doesn't, the fallback is a stress loop that checks frames keep flowing and the
  service stays alive, which is weaker. This must be shown red before we trust it.
- **Timing:** VM build and run time on a hosted runner has not been measured.
- **Upstream prerequisites:** the harness depends on upstream taking the four
  software-rendering patches first. Until then, the flake has to carry them, which
  upstream may dislike.
- **Possible simplification, untested:** Monado has a null compositor, which might let the
  server run without X. I have not checked whether the server works with it.

## Before any shape

- Upstream the software-rendering patches (server, cme, vulkano fork, this repo's
  `vulkan_ctx.rs`), each with its own PR.
- Rebase `fix/toplevel-without-seat` and `fix/shm-upload-lifetime`. They branch from
  `b5766dd`, 71 commits behind `main`, and the code they touch has moved: `create_panel_item`
  and `submit_uploads`.
- Land the harness first with both bug tests marked as expected failures. Then each fix PR
  flips its test to pass.

## Follow-up: can it run without a VM on Hercules CI?

Decided since the first draft:
- avoid a VM if possible;
- the harness branch carries the software-rendering changes;
- CI runs on Hercules CI;
- the test client is `wayland-colorbar`, not a client in this repo.

Findings, checked against Linux `master` at `b83b037` (2026-12-08, v7.4-rc6):

1. **No virtual DRM driver gives timeline syncobjs without a VM.**
   - The syncobj ioctls refuse drivers without the feature. In `drm_syncobj.c`,
     `drm_core_check_feature(dev, DRIVER_SYNCOBJ)` is at line 840 and
     `DRIVER_SYNCOBJ_TIMELINE` at lines 1001, 1356 and 1452.
   - `vgem_drv.c:111` sets only `DRIVER_GEM | DRIVER_RENDER`.
   - `vkms_drv.c:94` sets only `DRIVER_MODESET | DRIVER_ATOMIC | DRIVER_GEM`.
   - The only drivers that set `DRIVER_SYNCOBJ_TIMELINE` are virtio-gpu
     (`virtgpu_drv.c:334-335`), which needs a virtio device and so a VM, and hardware
     drivers: amdgpu, i915, xe, nouveau, msm, panthor, pvr.
   - So without a VM, the build needs a real GPU on the host.
2. **A Hercules agent can expose devices only if its host is set up for it.**
   - Builds go through the host's `nix-daemon`; the NixOS module makes the agent a trusted
     user of it.
   - nixpkgs' `programs.nix-required-mounts` adds `pre-build-hook` mounts, such as
     `/dev/dri` and driver paths, only for derivations whose `requiredSystemFeatures` name
     a matching feature. Its `opengl` example mounts `/dev/dri`.
   - So an agent with a GPU could:
     - set `allowedPatterns.stardust.onFeatures = [ "dri" ]`;
     - list the feature in `nix.settings.system-features`;
     - set the paths to `/dev/dri`, `/dev/udmabuf` and the driver link.

     The test derivation then sets `requiredSystemFeatures = [ "dri" ]` and is only
     scheduled on that agent. Hercules has honoured `requiredSystemFeatures` since agent
     0.3.
   - The server's Hercules config (`herculesCI.ciSystems = [ "x86_64-linux" ]`, a NixOS VM
     check, one effect) says nothing about GPUs. Its VM check proves the agents have
     `kvm`, nothing more.
   - Whether StardustXR can add a GPU agent is a question for upstream.
3. **The service needs a syncobj node on every path, software included.**
   - `import_dmatex` takes a mandatory `timeline_syncobj_fd: Fd` (`org.stardustxr.Dmatex.gluon`
     in core).
   - `stardust-xr-cme` creates it with `TimelineSyncObj::new(render_dev.drm_node())`
     (`cme/src/dmatex.rs:127`).
   - The service imports it for shm buffers (`shm_buffer_backing.rs:97`) and waits on it
     for buffer release (`buffer.rs:98`).
   - Carrying sync without a syncobj node would change the protocol, which is a separate
     decision.
4. **If there is no GPU agent, the least VM is `vmTools.runInLinuxVM`, not a NixOS test.**
   - It runs one derivation's build inside QEMU with the store shared over virtiofs. There
     is no NixOS system, no systemd and no display manager.
   - It requires only the `kvm` feature, which the Stardust agents already have.
   - `QEMU_OPTS` can add `-device virtio-gpu-pci`, `rootModules` can load `virtio_gpu` and
     `udmabuf`, and devtmpfs creates the device nodes.
   - The build script would run Xvfb, the server, the service and `cargo test` as in
     Shape B. To the tests it looks like a plain build with devices.
   - Untested: whether virtio-gpu and lavapipe work in that minimal guest.
   - Hosting the test in the server's `gnome-graphical-test` VM would add no new VM. But it
     moves this repo's tests into the server repo, pulls GNOME and Monado into every run,
     and lacks udmabuf, so I advise against it.

**Result:** Shape B is the target.
- With a GPU agent, it runs as a plain derivation gated on a `dri` system feature, with no
  VM.
- Without one, the same derivation runs under `vmTools.runInLinuxVM`. That is a far
  smaller VM than Shape C or D.

New decisions:
- Ask StardustXR whether they can run a Hercules agent with a GPU.
- Accept `runInLinuxVM` as the fallback until then.

## Open questions for you

Answered: CI on Hercules CI; the harness branch carries the software-rendering changes;
`wayland-colorbar` is the test client (it would need a way to push N frames for the shm
test). Still open:

1. Should we ask StardustXR whether they can run a GPU Hercules agent, or go straight to
   `runInLinuxVM`?
2. Which server should the tests pin: the `StardustXR/server` flake at `main`, or the
   nixpkgs package (released version, patched)?
3. How should `wayland-colorbar` push N frames: a new flag upstream on Codeberg, or a
   wrapper?
4. Do you want the harness proposed to upstream as an issue first, or as a PR with the
   expected-failure tests?
