# SATANX-OS implementation roadmap

A checked box means repository code exists; it does not imply the whole operating-system milestone is complete.

## Product goals

- Linux-like general-purpose desktop operating system.
- Polished default desktop inspired by Hyprland's tiling workflow, with themes, layouts, animations, keybindings, panels, widgets, and deep customization.
- Broad built-in development, administration, privacy, and cybersecurity tools, including authorized penetration-testing utilities.
- **Rust is the permanent primary implementation language** for the kernel, drivers, system services, compositor, graphics stack, and desktop. Assembly is limited to necessary architecture-specific boot/CPU operations.
- SATANX is a separate programming-language/compiler project; its tooling may be supported as an application ecosystem, but it is not the OS implementation language.
- Run on physical x86-64 hardware and common hypervisors: VMware, VirtualBox, QEMU/KVM, and other environments where suitable virtual devices are exposed.
- User-stated performance target: Minecraft Java Edition 1.20.1 at 100+ FPS, highest settings, within 512 MiB total RAM. This is an unverified stretch target, not a demonstrated capability or guarantee. Preserve the target; benchmark rather than silently lowering it.

## Memory budgets and performance constraints

- Target total system RAM: 512 MiB, without requiring swap.
- Earlier planning budgets: up to 64 MiB for kernel plus essential headless services; up to 192 MiB for a minimal interactive system.
- These are design budgets, not measured current usage. The desktop, drivers, Java runtime, game, and graphics buffers all compete for the same memory.
- The 100+ FPS Minecraft target at highest settings within 512 MiB is exceptionally aggressive. It must remain a target, not be represented as achieved or guaranteed.
- Benchmarks must report host CPU/GPU, hypervisor and version, virtual adapter, 3D acceleration settings, guest RAM/CPU allocation, resolution, render distance, JVM heap, process RSS, FPS, 1% lows, and frame times.

## Stage 0 — repository and kernel foundation

- [x] Dedicated repository, Rust workspace, and freestanding kernel crate
- [x] x86-64 kernel entry symbol
- [x] Basic COM1 UART initialization and bounded serial writes
- [x] Terminal panic path
- [x] Build verified in CI
- [x] Limine boot protocol integration and hybrid BIOS/UEFI bootable ISO

## Stage 1 — boot and machine discovery

- [x] Limine request structures for framebuffer and memory map
- [x] Limine request delimiters retained by the linker script
- [x] Early memory-map diagnostics over serial
- [x] Initial framebuffer clear and boot splash accent
- [x] Limine bootloader integration and bootable image
- [x] Validate bootloader handoff in QEMU
- [x] Capture and validate every memory-map region (type, base, length, overflow, ordering, overlap, and full-entry count checked in BIOS and UEFI QEMU CI)
- [x] Reproducible hybrid BIOS/UEFI ISO assembly in CI
- [x] Boot-test the UEFI path separately in QEMU/OVMF (GPT EFI System Partition boot reaches the kernel, initializes 1280x800 framebuffer, validates all 37 memory-map entries, and passes COM1 `uname`/`mem` commands in CI)
- [ ] Boot and input/display smoke tests in VMware and VirtualBox (manual procedure: [docs/VM_TESTING.md](VM_TESTING.md); not yet run)

## Priority order

The implementation order is intentionally desktop-first:

1. Finish the graphical desktop and its interaction model before moving to the remaining kernel/VGPU checklist.
2. Complete the remaining Stage 2 kernel services.
3. Complete Stage 3 VGPU, graphics-device backends, and low-memory desktop support.
4. Complete Stage 4 userspace and system platform.
5. Build the full core application suite, including a real browser, on top of the completed userspace and graphics APIs.
6. Complete Stage 5 Java/LWJGL/OpenGL and Minecraft compatibility work.

A desktop mockup, placeholder application panel, or static framebuffer scene does not satisfy the desktop milestone. The desktop is complete only when it has a real window server/compositor, usable keyboard and pointer input, working window management, persistent settings, and a coherent default shell. Applications are complete only when their underlying services work; a browser requires a network stack, TLS, HTML/CSS layout, JavaScript runtime, storage, and a functional tab/navigation UI.

## Stage 1.5 — desktop-first completion (highest current priority)

- [ ] Replace direct-to-framebuffer drawing with a reusable graphics surface/backbuffer and damage-based redraw.
- [ ] Add a scalable font and icon pipeline with readable typography at multiple display scales.
- [ ] Add a coherent theme system, rounded surfaces, spacing, shadows, focus states, and responsive layouts.
- [ ] Complete pointer support: movement, buttons, wheel, cursor themes, and USB HID fallback.
- [ ] Complete keyboard event handling, modifier state, shortcuts, focus navigation, and text input.
- [ ] Implement a retained window manager: focus, stacking, dragging, resizing, minimize, maximize, close, snapping, and multiple workspaces.
- [ ] Implement compositor and frame scheduling; add animations only after stable rendering and input.
- [ ] Complete shell: launcher/search, dock/taskbar, status panel, clock, notifications, quick settings, and workspace switcher.
- [ ] Add configurable themes, layouts, keybindings, panels, widgets, and accessibility/display scaling.
- [ ] Add responsive low-memory mode and verify the desktop at 512 MiB.
- [ ] Add automated rendering/model tests and repeatable QEMU/noVNC interaction tests.
- [ ] Manually verify mouse, keyboard, display scaling, and recovery in VMware and VirtualBox.

Current prototype components (double-buffered framebuffer, antialiased TrueType text, vector app icons, polling PS/2 input, theme palettes, and an initial retained window manager) are foundations only. They do not count as completed desktop features until the full shell, compositor, persistence, accessibility, low-memory behavior, and hardware/VM input paths are integrated and tested.

## Stage 2 — minimum kernel services

- [ ] Physical page allocator
- [ ] Virtual memory and kernel heap
- [ ] Interrupt descriptor table and exception handlers
- [ ] Programmable timer
- [ ] Basic scheduler and kernel synchronization

## Stage 3 — virtual GPU, graphics, and desktop

### SATANX VGPU architecture

- [ ] Define a stable guest-facing VGPU ABI independent of any one physical or virtual adapter
- [ ] Command queues, validation, synchronization, fences, and resource lifetime management
- [ ] Buffer, texture, render-target, and shader resource model
- [ ] Capability discovery and explicit feature negotiation
- [ ] Backend interface for native hardware GPU drivers
- [ ] VMware virtual graphics backend (SVGA/SVGA3D capabilities where exposed)
- [ ] VirtualBox graphics backend (VMSVGA/VBoxSVGA capabilities where exposed)
- [ ] VirtIO-GPU backend, including virgl where available
- [ ] QEMU/Bochs/standard framebuffer fallback for boot and basic display
- [ ] Software renderer fallback for correctness and basic desktop operation
- [ ] GPU reset, device-loss recovery, and bounded resource accounting
- [ ] OpenGL compatibility/translation layer required by Minecraft Java Edition 1.20.1
- [ ] Hardware-accelerated 3D path verified separately for each supported adapter

The VGPU is SATANX-OS's own graphics API, resource model, and command/runtime layer. It is not a fictional GPU and cannot create physical acceleration where the host or hypervisor does not expose it. VMware, VirtualBox, and QEMU expose different virtual devices and feature sets; each needs its own guest driver/backend and capability checks. If 3D acceleration is disabled or unavailable, the OS must still boot and display a usable desktop through a fallback, but high-performance Minecraft is not expected from software rendering.

### Desktop

- [ ] PCI/device enumeration and graphics-device discovery
- [ ] Framebuffer console and input stack
- [ ] Storage, audio, network, USB, and power-management drivers
- [ ] Window server, compositor, tiling window manager, and polished default shell
- [ ] Theme, layout, animation, shortcut, panel, and widget customization
- [ ] Responsive low-memory mode for 512 MiB machines

## Stage 4 — userspace and system platform

- [ ] Process and userspace ABI
- [ ] Filesystem, networking, audio, and windowing
- [ ] Package manager and reproducible system updates
- [ ] Rust runtime support appropriate to the OS ABI
- [ ] Developer, diagnostics, privacy, and system-administration tools
- [ ] Authorized penetration-testing toolkit with clear permission boundaries
- [ ] SATANX compiler/tooling as an optional supported development environment

## Stage 4.5 — core applications (after userspace)

- [ ] Native terminal emulator with PTY/process integration, tabs, scrollback, fonts, and copy/paste.
- [ ] File manager with real filesystem mounts, navigation, search, file operations, and removable media.
- [ ] Settings application backed by persistent system configuration.
- [ ] System monitor backed by process, memory, CPU, storage, network, and GPU telemetry.
- [ ] Text editor, archive utility, image viewer, calculator, and system updater.
- [ ] Browser shell with tabs, address/search bar, history, bookmarks, downloads, permissions, and privacy controls.
- [ ] Browser networking: DNS, TCP/IP, TLS certificate validation, HTTP/1.1 and HTTP/2 as feasible.
- [ ] Browser engine: HTML parsing, CSS layout/painting, accessibility tree, JavaScript runtime, cookies, cache, and origin isolation.
- [ ] Browser security: sandboxed renderer/process model, same-origin policy, content security controls, safe downloads, and update process.
- [ ] Automated app integration tests and real-site compatibility/security testing.

## Stage 5 — gaming and compatibility

- [ ] Java 17-compatible runtime
- [ ] LWJGL platform integration
- [ ] OpenGL compatibility layer required by Minecraft Java Edition 1.20.1
- [ ] Hardware-accelerated VGPU backends on supported physical and virtual adapters
- [ ] Minecraft launch, rendering, input, audio, and networking tests
- [ ] Repeatable real-hardware and VM benchmarks against the stated 100+ FPS / highest-settings / 512 MiB target

## Completion rules

- A compiled ELF is not automatically a bootable kernel.
- A bootable kernel is not automatically a usable operating system.
- A framebuffer is not an OpenGL implementation.
- A VGPU API is not a physical GPU driver or a guarantee of host acceleration.
- A hypervisor boot test is not proof that every virtual GPU backend works.
- A specification is not an implementation.
- No memory or performance target is complete until measured and reproducible.
