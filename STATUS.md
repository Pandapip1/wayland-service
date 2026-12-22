# Status

## 0.53 correctness recovery

- Progress: 40%
- Landed: none
- Working: build the approved Shape-D real-app regression harness: Rust probes driven by a bounded NixOS VM test.
- Next: replace the temporary colourbar/Flatland smoke path with repo-owned Rust probes, record parent failures for every recovery, then port the 0.53-native fixes and prove them green.
- Waiting on user: choose the public-protocol path for injecting a deliberately unresolved keymap into a real server session.

### Production port audit

| Fix | 0.53 baseline | Branch status | Proof status |
| --- | --- | --- | --- |
| Seatless toplevel/panel mapping | `get_toplevel` snapshots a possibly absent seat and `create_panel_item` rejects it before panel creation. | Ported in signed WIP `8730785`: resolve the display seat at map time and carry `Weak<Seat>` through panel creation. Missing seats now leave only input inert, never mapping or panel creation. | Covered by `probe-client` plus `probe-shell`; parent-red and Edamame-green runs remain pending. |
| CPU Vulkan adapter | `RenderDevice::get_physical_device` fails if the server render node has no owning Vulkan device. | Not ported. Historical `ec83948` is the narrow `FailedToFindPhysDev` to CPU-adapter fallback. | Blocked on the separately owned CME lavapipe/no-DRM fix and its test/review. |
| Keymap diagnostics | `ensure_keymap` collapses both store lookup errors and missing results. | Not ported. The diagnostic split is settled, but the public real-input failure producer is deliberately unchosen. | Blocked on that user design decision; mocks and synthetic logs are excluded. |
| SHM submission retention | `submit_uploads` gives Vulkano a command buffer and semaphores, then drops caller ownership with no completion fence. | Ported in signed WIP `86d5015`: the submission fence owns the command buffer and all signal semaphores until it signals. | Covered by the 32-frame producer/shell probe with validation-layer journal assertion; parent-red and Edamame-green runs remain pending. |

Both production WIPs need independent design/diff review before the Edamame VM is submitted. No production CPU or keymap change belongs in either WIP.

### Probe contract

- `probe-client` creates an XDG toplevel without binding `wl_seat`, waits for configure,
  and streams 32 distinct SHM XRGB frames paced by real Wayland frame callbacks. Its final
  event identifies the expected frame count.
- `probe-shell` now connects to the real server, accepts the service-issued protected-panel
  capability, and records `get_panel` success plus every `update_surface_dmatex` call. This
  is the direct, public-protocol proof that the mapped toplevel reached panel creation;
  screenshot pixels remain VM evidence, not the sole assertion. It uses only packages that
  were already in the 0.53 lock; its lock closure is one local package entry.
- The SHM verdict requires the client completion event, the matching panel-update count,
  a live service, and no Khronos validation lifetime error. It must first be red on
  `6c7710e` under lavapipe.
- The keymap verdict must drive a real keyboard event carrying a keymap whose store lookup
  fails, then assert the service journal contains that lookup failure with its returned
  error. A unit mock or a synthetic service log is not evidence.

The server's normal mouse-pointer route registers a valid keymap in its owned store before
it emits a `KeyboardHandler.key` call. The existing Nix uinput plus eclipse/simular path
therefore cannot produce the required lookup failure. Selecting the public-protocol
producer for an unresolved keymap is an architecture decision; do not add a private server
hook, a mock store, or a runtime workaround.

The two viable public-protocol options are deliberately left unchosen:

- A repo-owned input client publishes a keyboard handler and emits a real
  `KeyboardHandler.key` call with an unresolved `Keymap` proxy. This keeps the real server
  and its store intact and directly enters the production input interface. Its feasibility
  depends on whether gluon's public API can construct and serialize the required non-owned
  proxy.
- A repo-owned keymap-store process binds at the server's published store path and returns
  a real lookup transport failure. This exercises both lookup stages directly, but needs a
  controlled server startup because the server normally owns that filesystem binding.

Neither option is a mock. A private server hook would manufacture the failure below the
public production boundary; a fake service log would not prove a diagnostic; and changing
the server's runtime behavior would test a different application. Do not choose or
implement either option without the design decision.

### Dependency boundary

The upstream 0.53 `stardust-xr-cme` revision panics before the service can enumerate a CPU Vulkan adapter because devices without DRM render-node properties are unwrapped. The owned `cme` fork has a candidate root fix, but it is untested. This worktree will not point Cargo at that branch until the cme fix has a parent-failing lavapipe regression, focused test, independent review, and tested commit. The VM harness records the boundary and must use no runtime patch or workaround.

### SHM submission finding

`submit_uploads` gives Vulkano a `OneTimeSubmit` command buffer and signal semaphores, then returns. The command buffer is dropped immediately; Vulkano returns its allocation to the reusable command-pool reserve. Per-upload tasks export and then drop their signal semaphores before GPU completion. The exact pinned Vulkano source documents both resources as caller-retained for the full execution, so this is a real lifetime bug.

The root mechanism is submission-owned retention: create a fence, retain the command buffer and the submission's signal semaphores together, and release them only after that fence signals. The real-app regression must stream SHM frames under the Khronos validation layer and assert no lifetime VUIDs, all expected frames delivered, and the service still alive. It must first fail on `6c7710e` in the approved real-server harness.

### VM evidence contract

The VM uses QEMU `virtio-gpu-pci` only to provide the DRM timeline-syncobj render node. The server and service must use Mesa's lavapipe CPU Vulkan ICD, never a host DRM GPU. The suite is capped at five minutes total and each test records its screenshot pixels and systemd journal. The preliminary VM build was not queued: QD rejected its script before admission because it lacked the required runtime estimate and included an unportable host path.

### Linux execution boundary

All Linux builds, NixOS VM tests, and hardware-adjacent checks for this recovery run on Edamame only. Do not run them locally. The pending Shape-D job must be an Edamame/QD portable job that declares memory, CPU, a five-minute runtime limit, and a rerunnable pause policy. It builds the locked `checks.x86_64-linux.wayland-vm` derivation with no host DRM or GPU dependency: QEMU supplies only `virtio-gpu-pci`, while Mesa lavapipe supplies Vulkan. Admission remains pending until the repo-owned probes have a minimal locked dependency closure, the separately tested CME prerequisite is available for the CPU route, and QD accepts the portable job specification.

The repository's authoritative invocation is `just test-vm`, which runs the locked
`checks.x86_64-linux.wayland-vm` derivation. The portable Edamame job must invoke that
recipe from its checkout rather than duplicate its Nix command.

## Backlog

- [ ] Build the approved real-app regression harness; mocks are not acceptable evidence.
- [ ] Recover and test the 0.53 correctness fixes in the owned fork.
- [ ] Retain every SHM upload submission resource until GPU completion; Vulkano's submission contract requires this.
- [ ] Upstream the recovered fixes after approval.
