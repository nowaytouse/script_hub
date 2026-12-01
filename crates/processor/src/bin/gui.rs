#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn main() -> std::process::ExitCode {
    if let Some(result) = rust_processor::pipeline::template_refresh::internal_command() {
        return result;
    }
    if rust_processor::app::print_version("script-hub-gui") {
        return std::process::ExitCode::SUCCESS;
    }
    rust_processor::gpui_ui::run(std::env::args().skip(1))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn main() -> std::process::ExitCode {
    if let Some(result) = rust_processor::pipeline::template_refresh::internal_command() {
        return result;
    }
    if rust_processor::app::print_version("script-hub-gui") {
        return std::process::ExitCode::SUCCESS;
    }
    eprintln!("Linux desktop GUI development is frozen. Use the Rust CLI on this platform.");
    std::process::ExitCode::from(2)
}
