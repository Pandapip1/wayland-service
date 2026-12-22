# Status

## 0.53 correctness recovery

- Progress: 0%
- Landed: none
- Working: build the approved Shape-D real-app regression harness: Rust probes driven by a bounded NixOS VM test.
- Next: record parent failures for every recovery, then port the 0.53-native fixes and prove them green.
- Waiting on user: none known.

### Dependency boundary

The upstream 0.53 `stardust-xr-cme` revision panics before the service can enumerate a CPU Vulkan adapter because devices without DRM render-node properties are unwrapped. The owned `cme` fork has a candidate root fix, but it is untested. This worktree will not point Cargo at that branch until the cme fix has a parent-failing lavapipe regression, focused test, independent review, and tested commit. The VM harness records the boundary and must use no runtime patch or workaround.

### SHM submission finding

`submit_uploads` gives Vulkano a `OneTimeSubmit` command buffer and signal semaphores, then returns. The command buffer is dropped immediately; Vulkano returns its allocation to the reusable command-pool reserve. Per-upload tasks export and then drop their signal semaphores before GPU completion. The exact pinned Vulkano source documents both resources as caller-retained for the full execution, so this is a real lifetime bug.

The root mechanism is submission-owned retention: create a fence, retain the command buffer and the submission's signal semaphores together, and release them only after that fence signals. The real-app regression must stream SHM frames under the Khronos validation layer and assert no lifetime VUIDs, all expected frames delivered, and the service still alive. It must first fail on `6c7710e` in the approved real-server harness.

## Backlog

- [ ] Build the approved real-app regression harness; mocks are not acceptable evidence.
- [ ] Recover and test the 0.53 correctness fixes in the owned fork.
- [ ] Retain every SHM upload submission resource until GPU completion; Vulkano's submission contract requires this.
- [ ] Upstream the recovered fixes after approval.
