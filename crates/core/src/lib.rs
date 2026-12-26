//! What a press of the Copilot key means and how it is carried out.
//!
//! Both executables are built on this: the key path, which runs once per press and exits, and
//! the app, which owns every window. One reader and one writer of the settings file, one chord
//! parser, one set of launch rules, so the two cannot disagree.

pub mod activation;
pub mod config;
pub mod focus;
pub mod hold;
pub mod hotkey;
pub mod input;
pub mod launch;
pub mod log;
pub mod paths;
pub mod press;
pub mod system;
pub mod tap;
pub mod text;
pub mod usage;
