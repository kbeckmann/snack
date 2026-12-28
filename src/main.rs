#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(feature = "desktop")]
fn main() -> Result<(), Box<dyn std::error::Error>> { snack::run() }

// Mobile builds use only the library.
#[cfg(not(feature = "desktop"))]
fn main() {}
