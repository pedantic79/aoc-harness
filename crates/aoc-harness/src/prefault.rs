//! Loads the executable's machine code before anything is timed.
//!
//! `run` times each solver once. The first call into code on a page that has
//! never executed takes a page fault while the OS maps that page, which costs
//! microseconds and can dwarf a solver that otherwise takes nanoseconds.
//! Reading one byte per page of the executable's code takes those faults up
//! front, outside every timer. Reading is enough: the fault maps the page for
//! execution too.

/// Read stride: the smallest page size on supported platforms. Larger pages
/// are read several times, which costs nothing after their first fault.
const STRIDE: usize = 4096;

/// Fault in every page of the main executable's code. Does nothing on
/// platforms without support.
pub(crate) fn executable_code() {
    for (start, len) in code_ranges() {
        for offset in (0..len).step_by(STRIDE) {
            // SAFETY: `code_ranges` returns mapped, readable segments of this
            // executable, and `offset < len` stays inside one of them.
            unsafe { std::ptr::read_volatile(start.add(offset)) };
        }
    }
}

/// The main executable's `__TEXT` segment.
#[cfg(target_os = "macos")]
fn code_ranges() -> Vec<(*const u8, usize)> {
    use std::ffi::{c_char, c_ulong};

    // The Mach-O bindings in `libc` are deprecated, so declare the two used
    // here; both come from libSystem and the static linker.
    extern "C" {
        // The main executable's Mach-O header, defined by the linker.
        static _mh_execute_header: u8;

        // <mach-o/getsect.h>; returns the segment's address after ASLR slide.
        fn getsegmentdata(mhp: *const u8, segname: *const c_char, size: *mut c_ulong) -> *mut u8;
    }

    let mut size: c_ulong = 0;
    // SAFETY: `_mh_execute_header` is this executable's loaded header, and
    // the segment name is NUL-terminated.
    let start = unsafe {
        getsegmentdata(
            std::ptr::addr_of!(_mh_execute_header),
            c"__TEXT".as_ptr(),
            &mut size,
        )
    };
    if start.is_null() {
        return Vec::new();
    }

    vec![(start.cast_const(), size as usize)]
}

/// The main program's executable `PT_LOAD` segments. Linkers such as lld can
/// leave unmapped gaps between segments, so the ranges come from the program
/// headers rather than one span such as `__executable_start..etext`.
#[cfg(target_os = "linux")]
fn code_ranges() -> Vec<(*const u8, usize)> {
    use std::ffi::{c_int, c_void};

    unsafe extern "C" fn main_program(
        info: *mut libc::dl_phdr_info,
        _size: libc::size_t,
        data: *mut c_void,
    ) -> c_int {
        // SAFETY: `dl_iterate_phdr` passes a valid `info` whose `dlpi_phdr`
        // points at `dlpi_phnum` headers, and `data` is the `Vec` below.
        let (info, ranges) = unsafe { (&*info, &mut *data.cast::<Vec<(*const u8, usize)>>()) };
        let headers = unsafe { std::slice::from_raw_parts(info.dlpi_phdr, info.dlpi_phnum.into()) };

        for header in headers {
            if header.p_type == libc::PT_LOAD && header.p_flags & libc::PF_X != 0 {
                let start = (info.dlpi_addr as usize).wrapping_add(header.p_vaddr as usize);
                ranges.push((start as *const u8, header.p_memsz as usize));
            }
        }

        // The first object visited is the main program; stop there.
        1
    }

    let mut ranges: Vec<(*const u8, usize)> = Vec::new();
    // SAFETY: the callback only casts `data` back to `ranges`, which outlives
    // the call.
    unsafe {
        libc::dl_iterate_phdr(
            Some(main_program),
            (&mut ranges as *mut Vec<(*const u8, usize)>).cast(),
        )
    };

    ranges
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn code_ranges() -> Vec<(*const u8, usize)> {
    Vec::new()
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;

    #[test]
    fn code_ranges_contain_this_function() {
        let address = code_ranges_contain_this_function as *const () as usize;

        let ranges = code_ranges();

        assert!(
            ranges.iter().any(|&(start, len)| {
                let start = start as usize;
                (start..start + len).contains(&address)
            }),
            "{address:#x} not in {ranges:x?}"
        );
    }

    #[test]
    fn executable_code_reads_every_range() {
        executable_code();
    }
}
