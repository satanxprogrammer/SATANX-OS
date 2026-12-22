use core::arch::{asm, global_asm};
use core::mem::size_of;
use core::ptr::{addr_of, addr_of_mut};

global_asm!(r#"
.section .text
.macro ISR_NOERR n
.global isr\n
.type isr\n, @function
isr\n:
    pushq $0
    pushq $\n
    jmp isr_common
.endm

.macro ISR_ERR n
.global isr\n
.type isr\n, @function
isr\n:
    pushq $\n
    jmp isr_common
.endm

ISR_NOERR 0
ISR_NOERR 1
ISR_NOERR 2
ISR_NOERR 3
ISR_NOERR 4
ISR_NOERR 5
ISR_NOERR 6
ISR_NOERR 7
ISR_ERR   8
ISR_NOERR 9
ISR_ERR   10
ISR_ERR   11
ISR_ERR   12
ISR_ERR   13
ISR_ERR   14
ISR_NOERR 15
ISR_NOERR 16
ISR_ERR   17
ISR_NOERR 18
ISR_NOERR 19
ISR_NOERR 20
ISR_ERR   21
ISR_NOERR 22
ISR_NOERR 23
ISR_NOERR 24
ISR_NOERR 25
ISR_NOERR 26
ISR_NOERR 27
ISR_NOERR 28
ISR_ERR   29
ISR_ERR   30
ISR_NOERR 31
ISR_NOERR 32

.global isr_default
.type isr_default, @function
isr_default:
    pushq $0
    pushq $255
    jmp isr_common

.type isr_common, @function
isr_common:
    pushq %rax
    pushq %rbx
    pushq %rcx
    pushq %rdx
    pushq %rbp
    pushq %rsi
    pushq %rdi
    pushq %r8
    pushq %r9
    pushq %r10
    pushq %r11
    pushq %r12
    pushq %r13
    pushq %r14
    pushq %r15
    movq %rsp, %r12
    movq 120(%r12), %rdi
    movq 128(%r12), %rsi
    andq $-16, %rsp
    call interrupt_dispatch
    movq %r12, %rsp
    popq %r15
    popq %r14
    popq %r13
    popq %r12
    popq %r11
    popq %r10
    popq %r9
    popq %r8
    popq %rdi
    popq %rsi
    popq %rbp
    popq %rdx
    popq %rcx
    popq %rbx
    popq %rax
    addq $16, %rsp
    iretq

.section .rodata
.balign 8
.global isr_stub_table
isr_stub_table:
    .quad isr0, isr1, isr2, isr3, isr4, isr5, isr6, isr7
    .quad isr8, isr9, isr10, isr11, isr12, isr13, isr14, isr15
    .quad isr16, isr17, isr18, isr19, isr20, isr21, isr22, isr23
    .quad isr24, isr25, isr26, isr27, isr28, isr29, isr30, isr31
    .quad isr32
"#, options(att_syntax));

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    attributes: u8,
    offset_middle: u16,
    offset_high: u32,
    reserved: u32,
}

impl IdtEntry {
    const MISSING: Self = Self {
        offset_low: 0,
        selector: 0,
        ist: 0,
        attributes: 0,
        offset_middle: 0,
        offset_high: 0,
        reserved: 0,
    };

    fn interrupt_gate(handler: u64, selector: u16) -> Self {
        Self {
            offset_low: handler as u16,
            selector,
            ist: 0,
            attributes: 0x8e,
            offset_middle: (handler >> 16) as u16,
            offset_high: (handler >> 32) as u32,
            reserved: 0,
        }
    }
}

#[repr(C, packed)]
struct Idtr {
    limit: u16,
    base: u64,
}

unsafe extern "C" {
    static isr_stub_table: [u64; 33];
    fn isr_default();
}

static mut IDT: [IdtEntry; 256] = [IdtEntry::MISSING; 256];

fn current_code_segment() -> u16 {
    let selector: u16;
    unsafe { asm!("mov {0:x}, cs", out(reg) selector, options(nomem, nostack, preserves_flags)); }
    selector
}

pub fn initialize() {
    unsafe { asm!("cli", options(nomem, nostack)); }

    // Keep legacy PIC IRQs masked until a proper interrupt controller is configured.
    unsafe {
        super::outb(0x21, 0xff);
        super::outb(0xa1, 0xff);
    }

    let selector = current_code_segment();
    let default_handler = isr_default as usize as u64;
    let table = addr_of!(isr_stub_table).cast::<u64>();
    let idt = addr_of_mut!(IDT);

    for vector in 0..256 {
        let handler = if vector < 33 {
            unsafe { table.add(vector).read() }
        } else {
            default_handler
        };
        unsafe { (*idt)[vector] = IdtEntry::interrupt_gate(handler, selector); }
    }

    let descriptor = Idtr {
        limit: (size_of::<[IdtEntry; 256]>() - 1) as u16,
        base: idt as u64,
    };
    unsafe { asm!("lidt [{}]", in(reg) &descriptor, options(readonly, nostack, preserves_flags)); }
    super::serial_write("Interrupts: IDT loaded (256 gates)\n");
    super::timer::initialize();
}

#[no_mangle]
pub extern "C" fn interrupt_dispatch(vector: u64, error_code: u64) {
    if vector == 32 {
        super::timer::on_interrupt();
        unsafe { super::outb(0x20, 0x20); }
        return;
    }

    if vector == 3 {
        super::serial_write("Exception: breakpoint (vector 3) handled\n");
        return;
    }

    super::serial_write("\nFATAL: CPU exception vector=");
    super::serial_write_u64(vector);
    super::serial_write(" error=");
    super::serial_write_hex(error_code);

    if vector == 14 {
        let address: u64;
        unsafe { asm!("mov {}, cr2", out(reg) address, options(nomem, nostack, preserves_flags)); }
        super::serial_write(" page-fault-address=");
        super::serial_write_hex(address);
        super::serial_write(" [");
        super::serial_write(if error_code & 1 != 0 { "protection" } else { "not-present" });
        super::serial_write(if error_code & 2 != 0 { ",write" } else { ",read" });
        super::serial_write(if error_code & 4 != 0 { ",user" } else { ",supervisor" });
        super::serial_write("]");
    }
    super::serial_write("\nKernel halted.\n");
    loop {
        unsafe { asm!("cli; hlt", options(nomem, nostack)); }
    }
}
