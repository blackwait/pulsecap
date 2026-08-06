#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|arg| arg == "--runner-cli") {
        attach_parent_console();
        std::process::exit(pulsecap_lib::run_runner_cli());
    }
    if std::env::args().any(|arg| arg == "--system-proxy-helper") {
        std::process::exit(pulsecap_lib::run_system_proxy_helper());
    }
    if std::env::args().any(|arg| arg == "--enhanced-helper") {
        std::process::exit(pulsecap_lib::run_enhanced_helper());
    }
    pulsecap_lib::run();
}

#[cfg(target_os = "windows")]
fn attach_parent_console() {
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_parent_console() {}
