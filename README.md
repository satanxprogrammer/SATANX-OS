# SATANX-OS

SATANX-OS is an independent, general-purpose x86-64 operating-system project. **Rust is the primary implementation language for the kernel, drivers, system services, graphics stack, and desktop.** Architecture-specific assembly is used only where required for boot, CPU setup, and other low-level operations.

The [SATANX programming language and compiler](https://github.com/satanxprogrammer/SATANX) is a separate project. SATANX-OS does not depend on the SATANX compiler being finished, and Rust is not a temporary placeholder that the OS is expected to replace.

## Product direction

- Linux-like general-purpose operating system.
- Attractive, carefully designed default desktop with a tiling workflow inspired by Hyprland.
- Deep customization for themes, layouts, animations, keybindings, panels, widgets, and workflows.
- Broad built-in developer, administration, privacy, and cybersecurity tools, including authorized penetration-testing utilities.
- Rust-first kernel, drivers, system services, compositor, and graphics infrastructure.
- Long-term compatibility with SATANX as a language users can develop and run software with on SATANX-OS.

## Current engineering state

**Early freestanding kernel; boot image pipeline is being brought online. Not yet verified as bootable.**

- [x] Dedicated OS repository and Rust workspace
- [x] Freestanding x86-64 kernel entry point
- [x] COM1 serial diagnostics
- [x] Limine framebuffer and memory-map request structures
- [x] Initial framebuffer splash fill
- [x] Limine boot menu configuration and hybrid ISO build workflow
- [ ] Successful CI build and QEMU boot verification
- [ ] Physical memory manager, interrupts, scheduler, and userspace
- [ ] Desktop compositor, window manager, and customization system
- [ ] VGPU, hardware GPU drivers, and OpenGL compatibility
- [ ] SATANX language tooling and runtime integration

A Limine config and CI image pipeline do not prove that the kernel boots. That claim stays unchecked until QEMU serial output confirms the kernel handoff.

## Build locally

Install the Rust x86_64-unknown-none target:

    rustup target add x86_64-unknown-none
    cargo build --release -p satanx-kernel --target x86_64-unknown-none

The GitHub Actions workflow builds a hybrid BIOS/UEFI ISO, then attempts a QEMU serial smoke test. A downloadable ISO artifact is published only if the workflow completes successfully.

## Performance target

The user-stated target is Minecraft Java Edition 1.20.1 at 100+ FPS on highest settings within 512 MiB of total RAM. This is an unverified stretch target, not a current capability or guarantee. Any claim of success requires repeatable real-hardware benchmarks, including CPU, GPU, driver, resolution, render distance, JVM heap, total process memory, FPS, 1% lows, and frame times.

See [docs/ROADMAP.md](docs/ROADMAP.md) for implementation milestones and completion criteria.
