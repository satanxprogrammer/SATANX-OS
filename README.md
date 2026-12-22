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

**Early freestanding kernel with an experimental graphical desktop prototype and interactive COM1 serial terminal.** The kernel boots through Limine in BIOS and UEFI QEMU tests, initializes the framebuffer, validates the memory map, and exposes a built-in shell with a bounded volatile RAM filesystem. The desktop work now includes a double-buffered framebuffer surface, polling PS/2 mouse and modifier-aware keyboard input, a visible guest cursor, a retained window manager, focused-master tiling and floating layouts, edge snapping, draggable/resizable/minimizable/maximizable windows, four workspaces, a searchable keyboard-and-mouse launcher, dock/taskbar indicators, Midnight/Nord/Light theme palettes, clickable settings, an antialiased Fira Mono TrueType font rasterizer, and vector-drawn app icons. Those surfaces are still prototypes: the complete compositor, multi-scale font/icon pipeline, full input stack, graphical terminal, and functional applications remain unfinished.

Desktop prototype shortcuts: **Super+1–4** switch workspaces, **Super+Space** opens the launcher, **Super+G** toggles tiling/floating, **Super+V** cycles themes, **Alt+Tab** cycles windows, **Alt+Enter** opens the terminal panel, and **Alt+F4** closes the focused window.

- [x] Dedicated OS repository and Rust workspace
- [x] Freestanding x86-64 kernel entry point and CI build verification
- [x] Limine boot protocol integration and reproducible hybrid BIOS/UEFI ISO assembly
- [x] BIOS bootloader handoff and interactive shell regression tests in QEMU
- [x] UEFI boot from a GPT EFI System Partition using QEMU/OVMF
- [x] Framebuffer initialization in BIOS and UEFI QEMU boots (1280x800, 32bpp)
- [x] Complete memory-map reporting with type names, range-overflow checks, ordering/overlap validation, and per-entry CI assertions
- [x] UEFI memory-map validation and COM1 `uname`/`mem` smoke tests (37 entries in the tested OVMF configuration)
- [x] Interactive COM1 serial terminal with line input, backspace, Ctrl+C, and bounded input
- [x] Built-in commands: help, clear, echo, uname, version, mem, pwd, cd, ls, mkdir, touch, cat, write, rm, and run demo
- [x] QEMU shell regressions for relative paths, repeated separators, parent traversal, and missing `cat` arguments
- [x] Bounded in-memory filesystem (32 entries; files up to 512 bytes; volatile)
- [ ] VMware and VirtualBox boot/display/COM1-input verification (manual procedure: [docs/VM_TESTING.md](docs/VM_TESTING.md))
- [ ] PS/2/USB keyboard input and graphical terminal
- [ ] Persistent disk filesystem and block-device drivers
- [ ] Arbitrary ELF executable loading and process execution
- [ ] Memory manager, interrupts, scheduler, and userspace
- [ ] SATANX VGPU and adapter-specific backends
- [ ] Desktop compositor, window manager, and customization system
- [ ] Java/LWJGL/OpenGL compatibility for Minecraft

The CI boot artifact contains the hybrid `satanx-os.iso` and the GPT UEFI test disk `satanx-uefi.img`. The RAM filesystem is volatile; its contents are lost on reboot.
 
## Run the ISO in GitHub Codespaces

See [docs/CODESPACES-VM.md](docs/CODESPACES-VM.md) for the QEMU + browser-based noVNC launcher. Start it with `bash scripts/codespace-vm.sh` from a Codespace terminal.

## Build locally

    rustup target add x86_64-unknown-none
    cargo build --release -p satanx-kernel --target x86_64-unknown-none

See [docs/ROADMAP.md](docs/ROADMAP.md) for milestones, VM compatibility requirements, VGPU design requirements, and benchmark criteria.

## Memory and gaming target

The OS has a 512 MiB total-RAM design target, with earlier planning budgets of 64 MiB for kernel plus essential headless services and 192 MiB for a minimal interactive system. These are goals, not measured results.

Minecraft Java Edition 1.20.1 at 100+ FPS on highest settings within 512 MiB is an explicit, unverified stretch target. Do not claim success without repeatable benchmarks that record host CPU/GPU, hypervisor, virtual adapter, guest allocation, JVM heap, process memory, FPS, 1% lows, and frame times.
