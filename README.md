# SATANX-OS

SATANX-OS is an independent, general-purpose x86-64 operating-system project. **Rust is the permanent primary implementation language** for its kernel, drivers, system services, graphics stack, and desktop. Architecture-specific assembly is used only where required for boot and CPU operations.

The [SATANX programming language and compiler](https://github.com/satanxprogrammer/SATANX) is a separate project. SATANX-OS does not depend on that compiler being finished and is not intended to replace Rust with SATANX.

## Product direction

- Linux-like general-purpose OS with a polished, Hyprland-inspired default desktop.
- Deep customization: themes, layouts, animations, keybindings, panels, widgets, and workflows.
- Broad built-in developer, administration, privacy, and authorized cybersecurity/penetration-testing tools.
- Own SATANX VGPU architecture with adapter-specific backends, hardware acceleration where exposed, capability discovery, and a safe fallback.
- Virtual-machine support is a first-class requirement: VMware, VirtualBox, QEMU/KVM, and other environments with supported virtual devices.
- Minecraft Java Edition 1.20.1 target: 100+ FPS at highest settings within 512 MiB total RAM. This is an unverified stretch target, not a current capability or guarantee.

## Current engineering state

**Early freestanding kernel with an interactive serial terminal.** The terminal accepts serial-console input and provides a built-in shell with a bounded volatile RAM filesystem. Files are lost on reboot. It is not yet a graphical terminal, persistent disk filesystem, or userspace process shell.

- [x] Dedicated OS repository and Rust workspace
- [x] Freestanding x86-64 kernel entry point
- [x] COM1 serial diagnostics
- [x] Limine framebuffer and memory-map request structures\n- [x] Limine bootloader handoff and hybrid BIOS/UEFI ISO assembly (BIOS boot verified in QEMU)
- [x] Initial framebuffer splash fill
- [x] Interactive COM1 serial terminal with line input, backspace, Ctrl+C, and bounded input
- [x] Built-in commands: help, clear, echo, uname, version, mem, pwd, cd, ls, mkdir, touch, cat, write, rm, and run demo
- [x] Bounded in-memory filesystem (32 entries; files up to 512 bytes; volatile)
- [ ] Persistent disk filesystem and block-device drivers
- [ ] Arbitrary ELF executable loading and process execution
- [x] Basic QEMU terminal input/command regression suite passing in CI
- [x] QEMU shell regressions for relative paths, repeated separators, parent traversal, and missing `cat` arguments (BIOS boot test passed)
- [ ] UEFI firmware boot verification (QEMU/OVMF test added; awaiting successful run)\n- [ ] VMware and VirtualBox boot/display/serial-input verification (manual procedure in [docs/VM_TESTING.md](docs/VM_TESTING.md))
- [x] Complete Limine memory-map region reporting and range validation (all-entry count assertion pending CI)\n- [ ] Memory manager, interrupts, scheduler, and userspace
- [ ] SATANX VGPU and adapter-specific backends
- [ ] Desktop compositor, window manager, and customization system
- [ ] Java/LWJGL/OpenGL compatibility for Minecraft

## Build locally

    rustup target add x86_64-unknown-none
    cargo build --release -p satanx-kernel --target x86_64-unknown-none

See [docs/ROADMAP.md](docs/ROADMAP.md) for milestones, VM compatibility requirements, VGPU design requirements, and benchmark criteria.

## Memory and gaming target

The OS has a 512 MiB total-RAM design target, with earlier planning budgets of 64 MiB for kernel plus essential headless services and 192 MiB for a minimal interactive system. These are goals, not measured results.

Minecraft Java Edition 1.20.1 at 100+ FPS on highest settings within 512 MiB is an explicit, unverified stretch target. Do not claim success without repeatable benchmarks that record host CPU/GPU, hypervisor, virtual adapter, guest allocation, JVM heap, process memory, FPS, 1% lows, and frame times.
