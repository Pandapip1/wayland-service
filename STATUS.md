# Status

## 0.53 correctness recovery

- Progress: 0%
- Landed: none
- Working: build the approved Shape-D real-app regression harness: Rust probes driven by a bounded NixOS VM test.
- Next: replace the temporary colourbar/Flatland smoke path with repo-owned Rust probes, record parent failures for every recovery, then port the 0.53-native fixes and prove them green.
- Waiting on user: none known.

### Dependency boundary

The upstream 0.53 `stardust-xr-cme` revision panics before the service can enumerate a CPU Vulkan adapter because devices without DRM render-node properties are unwrapped. The owned `cme` fork has a candidate root fix, but it is untested. This worktree will not point Cargo at that branch until the cme fix has a parent-failing lavapipe regression, focused test, independent review, and tested commit. The VM harness records the boundary and must use no runtime patch or workaround.

### SHM submission finding

`submit_uploads` gives Vulkano a `OneTimeSubmit` command buffer and signal semaphores, then returns. The command buffer is dropped immediately; Vulkano returns its allocation to the reusable command-pool reserve. Per-upload tasks export and then drop their signal semaphores before GPU completion. The exact pinned Vulkano source documents both resources as caller-retained for the full execution, so this is a real lifetime bug.

The root mechanism is submission-owned retention: create a fence, retain the command buffer and the submission's signal semaphores together, and release them only after that fence signals. The real-app regression must stream SHM frames under the Khronos validation layer and assert no lifetime VUIDs, all expected frames delivered, and the service still alive. It must first fail on `6c7710e` in the approved real-server harness.

### VM evidence contract

The VM uses QEMU `virtio-gpu-pci` only to provide the DRM timeline-syncobj render node. The server and service must use Mesa's lavapipe CPU Vulkan ICD, never a host DRM GPU. The suite is capped at five minutes total and each test records its screenshot pixels and systemd journal. The preliminary VM build was not queued: QD rejected its script before admission because it lacked the required runtime estimate and included an unportable host path.

### Linux execution boundary

All Linux builds, NixOS VM tests, and hardware-adjacent checks for this recovery run on Edamame only. Do not run them locally. The pending Shape-D job must be an Edamame/QD portable job that declares memory, CPU, a five-minute runtime limit, and a rerunnable pause policy. It builds the locked `checks.x86_64-linux.wayland-vm` derivation with no host DRM or GPU dependency: QEMU supplies only `virtio-gpu-pci`, while Mesa lavapipe supplies Vulkan. Admission remains pending until the repo-owned probes have a minimal locked dependency closure, the separately tested CME prerequisite is available for the CPU route, and QD accepts the portable job specification.

## Backlog

- [ ] Build the approved real-app regression harness; mocks are not acceptable evidence.
- [ ] Recover and test the 0.53 correctness fixes in the owned fork.
- [ ] Retain every SHM upload submission resource until GPU completion; Vulkano's submission contract requires this.
- [ ] Upstream the recovered fixes after approval.
