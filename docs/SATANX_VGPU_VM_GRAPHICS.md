# SATANX VGPU and virtual-machine graphics plan

## Purpose

SATANX-OS will provide its own virtual GPU (VGPU) API and graphics runtime. The VGPU is a stable OS-level interface for command submission, resources, synchronization, capabilities, and presentation. It sits between applications/compositor and adapter-specific drivers. It is not a software invention of physical GPU hardware: acceleration depends on capabilities exposed by the host GPU and hypervisor.

## Required execution environments

VMware, VirtualBox, QEMU/KVM, and other common VMs are first-class compatibility targets. The OS must boot and provide basic display/input even when 3D acceleration is unavailable. Each environment must be probed at runtime; never assume a particular adapter or feature set.

| Environment | Guest graphics path to investigate | Required fallback |
|---|---|---|
| VMware | VMware SVGA / SVGA3D when exposed and enabled | Boot framebuffer/basic display |
| VirtualBox | VMSVGA or VBoxSVGA capabilities exposed by selected controller | Boot framebuffer/basic display |
| QEMU/KVM | VirtIO-GPU, virgl where enabled, or standard VGA | Boot framebuffer/basic display |
| Other hypervisors | Detect supported virtual PCI/display device and negotiate capabilities | Generic framebuffer |

Exact adapter names, protocols, and accelerated features vary by hypervisor version and VM configuration. Implementations must be based on current public specifications and tested configurations rather than assuming all VMs expose equivalent OpenGL or 3D features.

## Architecture

1. **VGPU ABI:** stable versioned interface for capability queries, resource allocation, command buffers, submission, fences, and presentation.
2. **Device discovery:** enumerate PCI/display devices, identify virtual adapters, query supported protocol and feature versions.
3. **Resource manager:** bounded allocation, validation, ownership, mapping, and cleanup for buffers, textures, render targets, and shader resources.
4. **Command engine:** validated command streams, queues, synchronization, timeout handling, and device-loss recovery.
5. **Backend interface:** isolate VMware, VirtualBox, VirtIO-GPU, and native physical GPU drivers behind the same VGPU contract.
6. **Shader and graphics layer:** define shader/resource semantics and provide the OpenGL compatibility required by Minecraft Java 1.20.1.
7. **Presentation/input:** display surfaces, modes, cursor, keyboard, pointer, and frame pacing.
8. **Fallback:** generic framebuffer and a small software renderer so setup and desktop remain usable without acceleration. The fallback is not a high-performance 3D gaming path.

## Minecraft target

The explicit user target is Minecraft Java Edition 1.20.1, 100+ FPS, highest settings, within 512 MiB total system RAM. This remains an unverified stretch target. It requires Java 17 compatibility, LWJGL native platform support, an OpenGL-compatible accelerated graphics path, audio/input/timing/networking, and substantial memory/performance engineering.

Do not imply that a VGPU API or a working VM display driver automatically makes Minecraft run. Validate the complete game on each named VM and physical GPU configuration. Record host CPU/GPU, hypervisor/version, virtual adapter/controller, 3D acceleration setting, guest vCPU/RAM, display resolution, render distance, JVM heap, total guest memory, game RSS, FPS, 1% lows, and frame times. Distinguish virtualized results from bare-metal results.

## Acceptance tests

- Boot and reach a usable display with 3D acceleration enabled and disabled.
- Detect adapter and report negotiated capabilities accurately.
- Verify basic 2D presentation, resize/mode changes, input, and recovery after display reset.
- Run graphics conformance tests for each backend.
- Verify OpenGL compatibility level required by the selected Minecraft 1.20.1 build.
- Launch and benchmark Minecraft in VMware, VirtualBox, and QEMU/KVM where the host exposes suitable acceleration.
- Never claim all VMs are equivalent; publish a tested compatibility matrix.

## Current implementation status

The first VGPU core primitives now exist in `kernel/src/vgpu.rs`:

- Versioned ABI header and capability/acceleration-class types.
- Generation-checked resource handles, bounded resource budgets, and fence-aware destruction.
- A bounded command validator for NOP, clear, draw, and present commands.
- A fixed-capacity command queue with sequence numbers, fences, completion retirement, and reset invalidation.
- A safe allocation-free command encoder for the initial command set.
- A backend trait and device wrapper, exercised with a mock backend.
- A bounded CPU software surface and framebuffer backend for clear/present operations.
- PCI identification for several common virtual display adapters in `kernel/src/pci.rs`.

These are foundational building blocks, not a complete GPU stack. The software backend currently does not execute draw calls or shaders. PCI identification is not the same as initializing an adapter driver. VirtIO-GPU transport/commands, VMware SVGA, VirtualBox VMSVGA, native GPU drivers, shader execution, OpenGL compatibility, and the Minecraft platform bridge remain future work. The kernel desktop is not yet rendered through a selected VGPU device.

The command encoder is covered by unit tests for valid command batches, sequence handling, zero-vertex rejection, and fixed-capacity limits. CI must pass before this increment is considered verified; VM and physical-hardware validation remain separate acceptance requirements.
