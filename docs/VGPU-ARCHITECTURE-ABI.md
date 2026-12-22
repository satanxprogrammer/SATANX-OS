# SATANX VGPU Architecture and ABI (Draft 1)

Status: architecture baseline; not an implemented or hardware-validated GPU driver.

## 1. Design boundary

SATANX VGPU is the OS-owned graphics API, resource model, validation layer, queue scheduler, and backend interface. It is not a software-emulated physical GPU and does not promise acceleration unless a backend exposes and successfully initializes an accelerated device.

Applications target the stable SATANX VGPU interface. Adapter-specific drivers translate validated operations to VMware SVGA/SVGA3D, VirtualBox VMSVGA/VBoxSVGA, VirtIO-GPU/virgl, or a software/framebuffer backend. No application may depend on adapter-specific command formats.

## 2. ABI compatibility

- ABI major versions are incompatible; minor versions add optional capabilities and commands.
- Every public structure begins with `size` and `version`; unknown trailing fields are ignored by older consumers.
- All handles are 64-bit opaque values scoped to one device instance and generation.
- Guest pointers are never accepted in asynchronous command buffers. Commands refer to validated handles and bounded offsets.
- Integer fields have fixed widths; wire structures use explicit alignment and reserved-zero fields.
- All queue submissions are validated before backend execution. Invalid submissions fail closed and cannot address host memory.
- Device reset increments the device generation and invalidates all old handles and fences.

## 3. Public device and capability model

A device reports:
- ABI major/minor and backend identifier.
- Device generation and reset counter.
- Maximum dimensions, buffer sizes, resource counts, queue count, and command bytes.
- Supported formats, sample counts, texture dimensions, shader stages, and synchronization features.
- Acceleration class: `framebuffer`, `software`, `virtual-3d`, or `hardware`.
- Explicit feature bits for virgl/OpenGL translation, compute, timeline fences, presentation, and sharing.

Capabilities are negotiated at device creation. Unsupported features are absent, never silently emulated as accelerated features.

## 4. Resource model

Resources are typed, generation-bound handles:
- Buffer: byte length, usage flags, memory domain, and optional mapping permissions.
- Texture: format, width, height, depth/layers, mip levels, sample count, and usage.
- Render target: texture view plus validated attachment configuration.
- Shader: stage, source/binary format, validated length, and backend compilation status.
- Pipeline: shader stages, vertex layout, raster/depth/blend state, and compatible render-target formats.
- Sampler and resource bindings: explicit filtering, addressing, and validated resource references.

Creation validates all dimensions, arithmetic, format combinations, and memory budgets before allocation. Destruction is deferred until queued references retire. A resource cannot be reused while an in-flight command references its generation.

## 5. Queue and command contract

Each queue has a bounded ring, producer/consumer sequence numbers, a submission limit, and a device generation. Commands use a fixed header (`opcode`, `byte_size`, `flags`, `sequence`) followed by opcode-specific fixed-width payloads.

Initial command families:
- Resource create/destroy/update/copy.
- Begin/end render pass and bind render target.
- Bind pipeline, vertex/index buffers, descriptors, and viewport/scissor.
- Draw and indexed draw.
- Clear and resolve.
- Present.
- Fence signal/wait.

The validator checks command boundaries, alignment, opcode support, resource generations, ranges, state transitions, and per-submission budgets. Unknown opcodes are rejected. No command contains arbitrary host pointers or executable host code.

## 6. Synchronization and lifetime

- A monotonically increasing fence sequence is associated with each submitted batch.
- Fence completion means all referenced commands and resource accesses are complete.
- Resource destruction is retired only after the last referencing fence completes.
- Queue submission is bounded; backpressure is reported rather than allocating without limit.
- Reset/device loss completes outstanding fences with an explicit error, retires all queue state, invalidates handles, and requires capability renegotiation.

## 7. Backend interface

A backend must implement discovery, capability query, initialization, bounded resource allocation, queue submission, fence polling/waiting, presentation, reset detection, and shutdown. Backend operations return structured errors; they may not panic the kernel.

Backend priority is policy-driven, not hard-coded to one hypervisor:
1. VirtIO-GPU with virgl when the device and host expose the required features.
2. VMware SVGA/SVGA3D when available and enabled.
3. VirtualBox VMSVGA/VBoxSVGA when available and enabled.
4. Native hardware backends as they are implemented.
5. Framebuffer for boot, console, and basic display.
6. Software renderer for correctness and a usable basic desktop.

A backend reports its actual acceleration class and supported feature set. The OS never reports a software path as hardware accelerated.

## 8. Software and framebuffer fallback

Framebuffer output is a presentation path, not a 3D acceleration path. The software renderer provides a conservative correctness baseline for basic 2D/3D operations supported by its feature set. Unsupported shaders and advanced rendering features return explicit errors. Fallback must preserve boot and basic desktop usability without claiming Minecraft performance.

## 9. Memory and security limits

All device resources are charged to per-device and per-process budgets. The validator enforces maximum dimensions, command bytes, queue depth, object counts, and mapping ranges. Device memory is never trusted as kernel memory. Reset, malformed commands, stale handles, and allocation failures are contained to the device context wherever possible.

## 10. Implementation sequence and acceptance

1. Implement ABI types, version negotiation, capabilities, resource handles, validation, and unit tests.
2. Implement bounded queue, fences, resource lifetime, and reset semantics with a mock backend.
3. Implement software renderer and framebuffer presentation.
4. Add PCI discovery and VirtIO-GPU transport/device backend.
5. Add VMware and VirtualBox backends independently.
6. Add shader translation/OpenGL compatibility only after real backend feature negotiation exists.

Acceptance requires unit tests for malformed commands, overflow, stale generations, resource lifetime, queue backpressure, fence ordering, reset recovery, and budget enforcement. Each virtual adapter requires separate VM evidence. A framebuffer-only boot does not count as 3D acceleration validation.
