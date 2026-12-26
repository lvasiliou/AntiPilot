//! The key path.
//!
//! Windows starts a fresh process for every press of the Copilot key, so everything here is paid
//! per press, and the point of this executable is that it pays almost nothing: no runtime to
//! start, no window, no framework. It reads the settings file, decides what the press means,
//! does it, and exits. Anything that needs a window is handed to the app executable next door,
//! which only has to start on the presses that need one.

#![windows_subsystem = "windows"]

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    antipilot_core::press::handle(&arguments);
}
