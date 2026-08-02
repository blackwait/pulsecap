#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|arg| arg == "--system-proxy-helper") {
        std::process::exit(pulsecap_lib::run_system_proxy_helper());
    }
    if std::env::args().any(|arg| arg == "--enhanced-helper") {
        std::process::exit(pulsecap_lib::run_enhanced_helper());
    }
    pulsecap_lib::run();
}
