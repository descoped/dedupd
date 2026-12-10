//! This Mac, as far as running a model goes: its chip, its memory and how
//! much of that memory the GPU may use. Read once by whoever builds the
//! [`crate::engine::Engine`]; a test gives a machine of its own.

use dedupd_api::app::Machine;

/// This Mac. `None` where there is no GPU to ask, as on a build machine
/// without one: the models are then not judged against its memory.
#[cfg(target_os = "macos")]
pub fn probe() -> Option<Machine> {
    Some(Machine {
        chip: sysctl_text(c"machdep.cpu.brand_string")?,
        memory: sysctl_number(c"hw.memsize")?,
        gpu_memory: gpu_memory()?,
    })
}

#[cfg(not(target_os = "macos"))]
pub fn probe() -> Option<Machine> {
    None
}

/// What macOS lets the GPU use. The system's own answer, which also holds
/// when the owner has changed the limit.
#[cfg(target_os = "macos")]
fn gpu_memory() -> Option<u64> {
    use objc2_metal::{MTLCreateSystemDefaultDevice, MTLDevice};
    // A command line tool gets no default device unless it links
    // CoreGraphics.
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {}
    let limit = MTLCreateSystemDefaultDevice()?.recommendedMaxWorkingSetSize();
    (limit > 0).then_some(limit)
}

#[cfg(target_os = "macos")]
fn sysctl_number(name: &std::ffi::CStr) -> Option<u64> {
    let mut value: u64 = 0;
    let mut length = std::mem::size_of::<u64>();
    // SAFETY: `name` is a C string, and `value` is `length` bytes that the
    // call writes no more than.
    let done = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&raw mut value).cast(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    (done == 0 && length == std::mem::size_of::<u64>()).then_some(value)
}

#[cfg(target_os = "macos")]
fn sysctl_text(name: &std::ffi::CStr) -> Option<String> {
    let mut bytes = [0u8; 128];
    let mut length = bytes.len();
    // SAFETY: as above; a longer value makes the call fail.
    let done = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            bytes.as_mut_ptr().cast(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    if done != 0 {
        return None;
    }
    let text = std::ffi::CStr::from_bytes_until_nul(&bytes).ok()?;
    Some(text.to_string_lossy().trim().to_string()).filter(|t| !t.is_empty())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn what_is_read_hangs_together() {
        // A build machine may have no GPU, and then there is no answer.
        if let Some(machine) = super::probe() {
            assert!(machine.chip.starts_with("Apple"), "{}", machine.chip);
            assert!(machine.gpu_memory > 0 && machine.gpu_memory <= machine.memory);
        }
    }
}
