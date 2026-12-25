#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(desktop)]
    passcloud_desktop_lib::desktop::main()?;
    Ok(())
}
