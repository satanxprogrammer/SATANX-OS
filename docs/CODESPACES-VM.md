# Run SATANX-OS in a GitHub Codespace

This launches the bootable ISO in QEMU inside the Codespace. The guest display is exposed through noVNC on a forwarded Codespaces port; the COM1 serial console remains in the terminal.

## 1. Open a Codespace

Open the SATANX-OS repository in GitHub Codespaces and wait for the workspace terminal.

## 2. Install QEMU and noVNC

Run once in the Codespace terminal:

```bash
sudo apt-get update
sudo apt-get install -y qemu-system-x86 novnc websockify
```

## 3. Launch the VM

From the repository root:

```bash
bash scripts/codespace-vm.sh
```

With no ISO argument, the script always downloads the artifact from the latest successful `kernel.yml` run on `main` and replaces the workspace copy. This avoids accidentally booting a stale ISO left by an earlier test. To use a deliberately selected ISO file, pass its path: To use another ISO file, pass its path:

```bash
bash scripts/codespace-vm.sh /path/to/satanx-os.iso
```

The default VM uses 512 MiB RAM, one virtual CPU, QEMU TCG (software CPU emulation), a standard VGA device, and BIOS boot. It does not require nested hardware virtualization.

## 4. Open the display

In the Codespaces **Ports** tab, find or forward port **6080**. Keep its visibility set to **Private**. Open the forwarded port in a browser and append:

```
/vnc.html?autoconnect=true&resize=scale&path=websockify
```

The launcher prints the same URL template in the terminal. The VNC server itself listens only on loopback; websockify is the bridge exposed through the forwarded port.

## 5. Interact with the guest

The browser window shows the VM display. The terminal running the launcher is the guest's COM1 serial console. Type shell commands such as `help`, `uname`, `mem`, or `pci` in that terminal.

The current kernel also polls a PS/2 keyboard, so keyboard input through the virtual display may work with QEMU's standard VGA/keyboard devices. The serial console is the reliable fallback.

Stop the VM with **Ctrl+C** in the terminal running the launcher.

## Notes

- Codespaces CPU performance is shared and QEMU TCG is software emulation. This is a boot/debug VM, not a performance benchmark.
- The guest is configured with 512 MiB; the Codespace itself needs additional host memory and CPU.
- This is a QEMU virtual machine, not VMware. Use the separate VMware VM procedure to test VMware SVGA/SVGA3D.
- This run's CI evidence verifies BIOS and UEFI QEMU boot. It does not prove VMware-specific 3D acceleration.
