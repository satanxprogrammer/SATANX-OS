# SATANX-OS implementation roadmap

A checked box means repository code exists; it does not imply the whole operating-system milestone is complete.

## Stage 0 — repository and kernel foundation

- [x] Dedicated repository, workspace, and freestanding kernel crate
- [x] x86-64 kernel entry symbol
- [x] Basic COM1 UART initialization and bounded serial writes
- [x] Terminal panic path
- [ ] Build verified in CI
- [ ] Boot protocol and bootable image

## Stage 1 — boot and machine discovery

- [ ] Integrate Limine boot protocol
- [ ] Validate bootloader handoff and kernel image layout
- [ ] Capture memory map and framebuffer metadata
- [ ] Print boot information over serial
- [ ] Produce a reproducible QEMU boot image

## Stage 2 — minimum kernel services

- [ ] Physical page allocator
- [ ] Virtual memory and kernel heap
- [ ] Interrupt descriptor table and exception handlers
- [ ] Programmable timer
- [ ] Basic scheduler and kernel synchronization

## Stage 3 — device and graphics foundation

- [ ] PCI device enumeration
- [ ] Framebuffer console
- [ ] Input and storage drivers
- [ ] VGPU ABI, command validation, and resource lifetime model
- [ ] Hardware graphics backend(s)
- [ ] Software renderer for fallback and testing

A VGPU is an OS graphics interface and command/resource model. It cannot manufacture physical GPU hardware or hardware acceleration. The software renderer is not expected to deliver high-end 3D game performance.

## Stage 4 — SATANX-native system

- [ ] Define the kernel-facing SATANX ABI
- [ ] Add freestanding target support to the SATANX compiler
- [ ] Compile and link a minimal SATANX kernel module
- [ ] Move kernel subsystems from bootstrap Rust into SATANX
- [ ] Retain only the minimum necessary architecture-specific assembly

The intended long-term system language is SATANX. Rust is only the bootstrap implementation until the SATANX compiler can reliably target this environment.

## Stage 5 — application platform

- [ ] Process and userspace ABI
- [ ] Filesystem, networking, audio, and windowing
- [ ] Java 17-compatible runtime
- [ ] LWJGL platform integration
- [ ] OpenGL compatibility layer required by Minecraft Java Edition 1.20.1
- [ ] Validate Minecraft on real hardware

## Memory and performance requirements

The design target is a 512 MiB machine, but no memory or performance target is currently demonstrated. Every milestone must report measured kernel, userspace, graphics, and application memory use. Minecraft Java Edition 1.20.1 is a separate and substantially heavier workload; support and frame-rate claims require repeatable tests on named hardware.

## Completion rules

- A compiled ELF is not automatically a bootable kernel.
- A bootable kernel is not automatically a usable operating system.
- A framebuffer is not an OpenGL implementation.
- A VGPU API is not a physical GPU driver.
- A specification is not an implementation.
- No performance target is complete until benchmarked.
