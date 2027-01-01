//! What the process does when the kernel cannot get memory. Added for parcad;
//! see PARCAD-CHANGES.md.

#[cxx::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("include/memory.hxx");

        fn parcad_end_when_memory_runs_out();
    }
}

/// End this process, with "memory allocation of the kernel's failed" on
/// stderr, at the first allocation C++ or the kernel cannot make. Without it
/// they throw, and an algorithm that catches the failure carries on without
/// what it was making.
pub fn end_when_memory_runs_out() {
    ffi::parcad_end_when_memory_runs_out();
}
