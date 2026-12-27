//! Liquid builds only rexplorer's Windows namespace provider.
//! The frame, input, window lifetime and GPU surfaces belong to the host.
mod archive;
pub mod com;
pub mod folder;
pub mod icons;
pub mod item;
pub use folder::ShellFolder;
pub use item::ShellItem;
