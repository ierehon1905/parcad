//! How parcad starts the programs that work for it unseen: the kernel worker,
//! the photo renderers, and what hands a file to its application or an editor.
//!
//! On Windows a console program started by one that has no console, as the app
//! has none, is given a terminal window of its own. It stands on the taskbar
//! for as long as the program runs, and closing it kills the program.

use std::ffi::OsStr;
use std::process::Command;

/// A command for a program that works for parcad and has nothing to show.
///
/// A windowed program still shows its window, so this also starts the `.cmd` an
/// editor is opened through. A program the user is meant to see in a terminal is
/// a plain [`Command`].
pub fn unseen(program: impl AsRef<OsStr>) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// <https://learn.microsoft.com/windows/win32/procthread/process-creation-flags>
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleWindow() -> *mut std::ffi::c_void;
    }

    /// Asked inside the child: this test binary, started again.
    #[test]
    fn an_unseen_program_has_no_window() {
        const CHILD: &str = "PARCAD_CHILD_TEST_INSIDE";
        if std::env::var_os(CHILD).is_some() {
            assert!(unsafe { GetConsoleWindow() }.is_null(), "this child was given a console window");
            return;
        }
        let status = unseen(std::env::current_exe().unwrap())
            .args(["--exact", "tests::an_unseen_program_has_no_window"])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success(), "the child saw a window of its own");
    }
}
