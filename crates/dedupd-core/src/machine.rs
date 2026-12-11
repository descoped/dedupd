//! This Mac, as far as running a model goes: its chip, its memory and how
//! much of that memory the GPU may use. Read once by whoever builds the
//! `Engine`; a test gives a machine of its own.

use dedupd_api::app::Machine;

/// The limits a model is judged by, as percentages of the memory the GPU may
/// use: it fits up to `fits`, is tight up to `tight` and is too large beyond.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FitLimits {
    pub fits: u64,
    pub tight: u64,
}

impl Default for FitLimits {
    /// Four fifths fit, which leaves room for the context; up to all of it
    /// can be loaded.
    fn default() -> Self {
        Self {
            fits: 80,
            tight: 100,
        }
    }
}

impl FitLimits {
    /// `machine` with its sizes worked out from these limits.
    pub fn on(self, mut machine: Machine) -> Machine {
        let share = |percent: u64| {
            let bytes = u128::from(machine.gpu_memory) * u128::from(percent) / 100;
            u64::try_from(bytes).unwrap_or(u64::MAX)
        };
        (machine.fits_up_to, machine.tight_up_to) = (share(self.fits), share(self.tight));
        machine
    }
}

/// A Mac with the default limits.
pub fn machine(chip: String, memory: u64, gpu_memory: u64) -> Machine {
    FitLimits::default().on(Machine {
        chip,
        memory,
        gpu_memory,
        fits_up_to: 0,
        tight_up_to: 0,
    })
}

/// This Mac. `None` where there is no GPU to ask, as on a build machine
/// without one: the models are then not judged against its memory.
#[cfg(target_os = "macos")]
pub fn probe() -> Option<Machine> {
    Some(machine(
        sysctl_text(c"machdep.cpu.brand_string")?,
        sysctl_number(c"hw.memsize")?,
        gpu_memory()?,
    ))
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

#[cfg(test)]
mod tests {
    use super::*;
    use dedupd_api::library::FitState;

    #[test]
    fn the_owners_limits_move_where_a_model_is_tight_and_too_large() {
        let standard = machine("Apple M4".into(), 32_000, 20_000);
        assert_eq!(
            (standard.fits_up_to, standard.tight_up_to),
            (16_000, 20_000)
        );
        let stricter = FitLimits {
            fits: 50,
            tight: 70,
        }
        .on(standard.clone());
        let state =
            |bytes, mac: &Machine| crate::fit::judge(bytes, std::slice::from_ref(mac)).state;
        assert_eq!(state(15_000, &standard), FitState::Fits);
        assert_eq!(state(15_000, &stricter), FitState::TooLarge);
        assert_eq!(state(12_000, &stricter), FitState::Tight);
        let refused = crate::fit::judge(15_000, std::slice::from_ref(&stricter));
        assert!(
            refused.reason.contains("the limit of"),
            "{}",
            refused.reason
        );
    }
}
