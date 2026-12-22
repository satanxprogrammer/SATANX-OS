# VMware and VirtualBox smoke testing

This document defines the manual hypervisor checks required before the VM compatibility milestone can be marked complete. A QEMU run is not evidence that VMware or VirtualBox works.

## Current kernel limitations

- The kernel currently paints the Limine-provided framebuffer and uses COM1 for terminal input/output.
- There is no PS/2, USB HID, or graphical keyboard driver yet. Send shell commands through the VM's COM1 serial pipe; do not count ordinary virtual keyboard input as supported.
- The splash framebuffer is a boot-time display check, not a GPU acceleration test. VMSVGA/SVGA3D/VirtIO-GPU acceleration is not implemented yet.
- Use a 512 MiB guest and two virtual CPUs for the baseline.

## VirtualBox

1. Create an x86-64 VM with 512 MiB RAM and two CPUs.
2. Attach the generated `satanx-os.iso` as the optical drive.
3. Keep the VM's display enabled so the framebuffer splash can be inspected.
4. Configure COM1 as an enabled 16550A UART at I/O base `0x3F8`, IRQ 4, in server-pipe mode. On a Linux host, for example:

   ```sh
   VBoxManage modifyvm "SATANX-OS" --uart1 0x3F8 4 --uartmode1 server /tmp/satanx-vbox-com1
   ```

5. Start the VM, then connect to the pipe from another host terminal:

   ```sh
   socat -,raw,echo=0 UNIX-CONNECT:/tmp/satanx-vbox-com1
   ```

6. Confirm the Limine handoff, framebuffer dimensions, complete memory-map report, and `satanx>` prompt. Type `uname`, `mem`, and `help`; confirm the responses arrive over COM1.
7. Repeat with VirtualBox EFI firmware enabled. Record the VirtualBox version, firmware mode, graphics controller, and the complete serial log.

## VMware Workstation / Player

1. Create an x86-64 VM with 512 MiB RAM and two virtual CPUs.
2. Attach `satanx-os.iso` as the CD/DVD device and leave the display visible.
3. Add a serial port mapped to a host pipe. Configure the guest side as COM1 / `0x3F8` / IRQ 4. On Linux, a representative VMX configuration is:

   ```ini
   serial0.present = "TRUE"
   serial0.fileType = "pipe"
   serial0.fileName = "/tmp/satanx-vmware-com1"
   serial0.pipe.endPoint = "server"
   serial0.tryNoRxLoss = "TRUE"
   ```

4. Start the VM and connect to the host pipe using a compatible pipe client (for example, `socat` where VMware exposes a Unix socket).
5. Confirm the same framebuffer and COM1 checks as VirtualBox. Type `uname`, `mem`, and `help`.
6. Repeat with EFI firmware enabled and record the VMware product/version and virtual hardware settings.

## Required evidence before checking off the roadmap

For each hypervisor and firmware mode, retain:

- Hypervisor product and exact version.
- BIOS or UEFI firmware mode.
- Guest RAM and vCPU count.
- Virtual display controller and configured 3D acceleration setting.
- A screenshot showing the boot splash/framebuffer.
- A serial log showing Limine handoff, framebuffer initialization, memory-map validation, and successful command input/output.
- Any boot failures, display corruption, or serial input/output problems.

Do not mark VMware or VirtualBox support complete from QEMU results. Do not claim GPU acceleration from a framebuffer-only test. Keyboard input through a normal VM keyboard remains pending until an actual keyboard driver is implemented and tested.
