//! ARM64EC under neutron's Wine on macOS. macOS clears x18, which Windows ARM code reads the TEB
//! from, so neither the MSVC CRT startup nor static TLS work there. The DLL is built with
//! targets/arm64ec-pc-windows-msvc-nox18.json (thread locals through TlsAlloc), enters through
//! `nox18_entry` instead of _DllMainCRTStartup, and replaces the CRT pieces that read x18.

#[unsafe(no_mangle)]
pub extern "system" fn nox18_entry(_module: *mut u8, _reason: u32, _reserved: *mut u8) -> i32 {
    1
}

// No CRT startup means no atexit table; the DLL has nothing to run at exit.
#[unsafe(no_mangle)]
pub extern "C" fn atexit(_f: extern "C" fn()) -> i32 {
    0
}

// Stack probe without the TEB (MSVC's reads StackLimit through x18). x15 = bytes / 16.
std::arch::global_asm!(
    ".globl \"#__chkstk_arm64ec\"",
    ".p2align 2",
    "\"#__chkstk_arm64ec\":",
    "lsl x16, x15, #4",
    "mov x17, sp",
    "1:",
    "sub x17, x17, #4096",
    "subs x16, x16, #4096",
    "ldr xzr, [x17]",
    "b.gt 1b",
    "ret",
);
