use std::ffi::OsStr;

#[cfg(target_os = "windows")]
pub fn std_command<S: AsRef<OsStr>>(program: S) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    let mut command = std::process::Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(not(target_os = "windows"))]
pub fn std_command<S: AsRef<OsStr>>(program: S) -> std::process::Command {
    std::process::Command::new(program)
}

#[cfg(target_os = "windows")]
pub fn tokio_command<S: AsRef<OsStr>>(program: S) -> tokio::process::Command {
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    let mut command = tokio::process::Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(not(target_os = "windows"))]
pub fn tokio_command<S: AsRef<OsStr>>(program: S) -> tokio::process::Command {
    tokio::process::Command::new(program)
}
