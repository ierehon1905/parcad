//! The file a command runs from, found by the platform's own rule.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// What Windows adds to a command when PATHEXT says nothing.
const USUAL_ENDINGS: &str = ".COM;.EXE;.BAT;.CMD";

/// The file `command` runs from: the first program of that name on PATH, or
/// the file itself where the command is already a path.
pub(super) fn find(command: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    if !cfg!(windows) {
        return find_in(command, &path, None);
    }
    let endings = std::env::var("PATHEXT").ok().filter(|listed| !listed.trim().is_empty());
    find_in(command, &path, Some(endings.as_deref().unwrap_or(USUAL_ENDINGS)))
}

/// `endings` is PATHEXT, on the one platform where a program's file name has to
/// end in one of them: `code` is `code.cmd` there, and never the shell script
/// `code` that VS Code installs beside it.
fn find_in(command: &str, path: &OsStr, endings: Option<&str>) -> Option<PathBuf> {
    let names = file_names(command, endings);
    let is_path = Path::new(command).file_name() != Some(OsStr::new(command));
    let folders: Vec<PathBuf> = if is_path {
        vec![PathBuf::new()]
    } else {
        std::env::split_paths(path).filter(|folder| !folder.as_os_str().is_empty()).collect()
    };
    folders
        .iter()
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|file| is_program(file))
}

/// The file names `command` may stand for, in the order they are tried.
fn file_names(command: &str, endings: Option<&str>) -> Vec<String> {
    let Some(endings) = endings else {
        return vec![command.to_string()];
    };
    let endings: Vec<&str> = endings.split(';').map(str::trim).filter(|e| !e.is_empty()).collect();
    let lower = command.to_ascii_lowercase();
    let is_whole = endings.iter().any(|ending| lower.ends_with(&ending.to_ascii_lowercase()));
    let whole = is_whole.then(|| command.to_string());
    whole.into_iter().chain(endings.iter().map(|ending| format!("{command}{ending}"))).collect()
}

fn is_program(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.metadata().is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        file.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    const PATHEXT: Option<&str> = Some(".COM;.EXE;.BAT;.CMD");

    /// A folder for each list of programs, in PATH's order.
    fn folders(programs: &[&[&str]]) -> (PathBuf, OsString) {
        let root = crate::tenant::tests::fresh_root("command");
        let folders: Vec<PathBuf> = (0..programs.len()).map(|nth| root.join(nth.to_string())).collect();
        for (folder, files) in folders.iter().zip(programs) {
            std::fs::create_dir(folder).unwrap();
            for file in *files {
                write_program(&folder.join(file));
            }
        }
        let path = std::env::join_paths(&folders).unwrap();
        (root, path)
    }

    fn write_program(file: &Path) {
        std::fs::write(file, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    /// The file found, from the folder PATH's folders are in. Lower case: a
    /// Windows disk answers to `code.CMD` with the file `code.cmd`.
    fn found(command: &str, programs: &[&[&str]], endings: Option<&str>) -> Option<String> {
        let (root, path) = folders(programs);
        let file = find_in(command, &path, endings);
        let _ = std::fs::remove_dir_all(&root);
        let file = file?.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        Some(file.to_lowercase())
    }

    #[test]
    fn windows_runs_the_cmd_and_never_the_shell_script_beside_it() {
        assert_eq!(found("code", &[&["code", "code.CMD"]], PATHEXT).as_deref(), Some("0/code.cmd"));
        assert_eq!(found("code", &[&["code"], &["code.CMD"]], PATHEXT).as_deref(), Some("1/code.cmd"));
        assert_eq!(found("code", &[&["code"]], PATHEXT), None);
    }

    #[test]
    fn windows_tries_the_endings_in_order_within_a_folder_and_folders_first() {
        assert_eq!(found("zed", &[&["zed.CMD", "zed.EXE"]], PATHEXT).as_deref(), Some("0/zed.exe"));
        assert_eq!(found("zed", &[&["zed.CMD"], &["zed.EXE"]], PATHEXT).as_deref(), Some("0/zed.cmd"));
        assert_eq!(found("zed", &[&["zed.CMD"]], Some(".COM;.EXE")), None);
    }

    #[test]
    fn a_command_that_names_its_ending_is_taken_as_written() {
        assert_eq!(found("code.cmd", &[&["code.cmd"]], PATHEXT).as_deref(), Some("0/code.cmd"));
        assert_eq!(found("my.editor", &[&["my.editor", "my.editor.EXE"]], PATHEXT).as_deref(), Some("0/my.editor.exe"));
    }

    #[test]
    fn elsewhere_nothing_is_added_to_a_command() {
        assert_eq!(found("code", &[&["code.cmd"], &["code"]], None).as_deref(), Some("1/code"));
        assert_eq!(found("code", &[&["code.cmd"]], None), None);
    }

    #[test]
    fn a_command_that_is_a_path_is_not_looked_for_on_path() {
        let (root, path) = folders(&[&["code.CMD"], &["zed.CMD"]]);
        let command = root.join("0").join("code");
        let file = find_in(&command.to_string_lossy(), &path, PATHEXT);
        assert_eq!(file, Some(root.join("0").join("code.CMD")));
        let elsewhere = root.join("0").join("zed");
        assert_eq!(find_in(&elsewhere.to_string_lossy(), &path, PATHEXT), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_nobody_may_run_is_passed_over() {
        let (root, path) = folders(&[&[], &["code"]]);
        std::fs::write(root.join("0").join("code"), "").unwrap();
        assert_eq!(find_in("code", &path, None), Some(root.join("1").join("code")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
