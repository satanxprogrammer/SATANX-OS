# SATANX-OS implementation roadmap

A checked box means repository code exists; it does not imply the whole operating-system milestone is complete.

## Product goals

- Linux-like general-purpose desktop operating system.
- Polished, attractive default desktop experience inspired by Hyprland's tiling workflow.
- Deep customization: themes, layouts, animations, keybindings, panels, widgets, and workflows.
- Broad built-in development, administration, privacy, and cybersecurity toolkit, including authorized penetration-testing tools.
- **Rust is the primary implementation language** for the kernel, drivers, system services, compositor, and graphics stack. Use architecture-specific assembly only where required.
- The SATANX programming language/compiler is a separate project; integrate its tooling and runtime as supported, but the OS does not wait for or require the SATANX compiler.
- User-stated performance target: Minecraft Java Edition 1.20.1 at 100+ FPS, highest settings, within 512 MiB RAM. This is an unverified stretch target, not a demonstrated capability or guarantee. Preserve the target and validate it experimentally on specified hardware.

## Stage 0 — repository and kernel foundation

- [x] Dedicated repository, Rust workspace, and freestanding kernel crate
- [x] x86-64 kernel entry symbol
- [x] Basic COM1 UART initialization and bounded serial writes
- [x] Terminal panic path
- [ ] Build verified in CI
- [ ] Boot protocol and bootable image

## Stage 1 — boot and machine discovery

- [x] Limine request structures for framebuffer and memory map
- [x] Limine request delimiters retained by the linker script
- [x] Early memory-map diagnostics over serial
- [x] Initial framebuffer clear and boot splash accent
- [ ] Limine bootloader integration and bootable image
- [ ] Validate bootloader handoff in QEMU
- [ ] Capture and validate all memory-map regions
- [ ] Reproducible BIOS and UEFI boot images

## Stage 2 — minimum kernel services

- [ ] Physical page allocator
- [ ] Virtual memory and kernel heap
- [ ] Interrupt descriptor table and exception handlers
- [ ] Programmable timer
- [ ] Basic scheduler and kernel synchronization

## Stage 3 — desktop, devices, and graphics

- [ ] PCI device enumeration
- [ ] Framebuffer console and input stack
- [ ] Storage, audio, network, USB, and power-management drivers
- [ ] VGPU ABI, command validation, and resource lifetime model
- [ ] Hardware graphics backends and GPU acceleration
- [ ] Software renderer for fallback and testing
- [ ] Window server, compositor, tiling WM, and polished default shell
- [ ] Theme, layout, animation, shortcut, panel, and widget customization

A VGPU is an OS graphics interface and command/resource model. It cannot manufacture physical GPU hardware or hardware acceleration. The software renderer is not expected to deliver high-end 3D game performance.

## Stage 4 — userspace and system platform

- [ ] Process and userspace ABI
- [ ] Filesystem, networking, audio, and windowing
- [ ] Package manager and reproducible system updates
- [ ] Rust standard-library/runtime support appropriate to the OS ABI
- [ ] Developer, diagnostics, privacy, and system-administration tools
- [ ] Authorized penetration-testing toolkit with clear permission boundaries
- [ ] Integrate SATANX compiler/tooling as an optional supported development environment

## Stage 5 — gaming and compatibility

- [ ] Java 17-compatible runtime
- [ ] LWJGL platform integration
- [ ] OpenGL compatibility layer required by Minecraft Java Edition 1.20.1
- [ ] Hardware GPU drivers and acceleration for target devices
- [ ] Validate Minecraft on real hardware

## Memory and performance requirements

The 512 MiB system budget and 100+ FPS Minecraft target are user requirements, not measured results. Benchmark every milestone on named CPU/GPU/driver combinations. Report OS idle RSS, compositor and driver memory, JVM heap, native buffers, game RSS, resolution, render distance, graphics settings, FPS, 1% lows, and frame times. Do not claim the target is met without repeatable real-hardware results.

## Completion rules

- A compiled ELF is not automatically a bootable kernel.
- A bootable kernel is not automatically a usable operating system.
- A framebuffer is not an OpenGL implementation.
- A VGPU API is not a physical GPU driver.
- A specification is not an implementation.
- No performance target is complete until benchmarked.
