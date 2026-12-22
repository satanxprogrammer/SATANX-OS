# SATANX-OS

SATANX-OS is an independent operating-system project intended to become a general-purpose x86-64 system whose kernel and system software are written primarily in the SATANX programming language.

The repository is separate from the SATANX compiler/toolchain. The compiler is not yet capable of building this OS, so the first bootstrap stages use Rust and minimal architecture-specific assembly where necessary. These are temporary bootstrap components, not a change to the project's target language.

## Current state

**Early kernel foundation — not bootable yet.**

- [x] Separate OS repository and freestanding kernel crate
- [x] Initial x86-64 kernel entry and serial-console output
- [ ] Boot protocol integration and bootable image
- [ ] Physical memory management
- [ ] Interrupts and timer
- [ ] Framebuffer and display stack
- [ ] SATANX runtime and compiler integration
- [ ] VGPU architecture and hardware backends
- [ ] Java 17 / Minecraft 1.20.1 compatibility work

No bootable image, GPU driver, VGPU implementation, Java runtime, or Minecraft compatibility layer is claimed to exist yet.

## Bootstrap build

Install the Rust x86_64-unknown-none target:

```sh
rustup target add x86_64-unknown-none
cargo build -p satanx-kernel --target x86_64-unknown-none
```

The resulting ELF is intended to be a freestanding kernel artifact. A bootloader integration and image-generation pipeline are still required before it can be launched in QEMU or on hardware.

See docs/ROADMAP.md for staged implementation goals.
