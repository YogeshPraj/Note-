//! Shared presentation contracts, independent of editor logic, GUI frameworks and event loops.
//!
//! Backends render these contracts using their own controls and lifecycle. This is not a widget factory.

mod adapters;
pub mod progress;
pub use adapters::numeric as num;
pub mod accessibility;
pub mod chrome;
pub mod control;
pub mod data_list;
pub mod dialog;
pub mod error;
pub mod form;
pub mod geom;
pub mod menu;
pub mod mnemonic;
pub mod pointer;
pub mod quick_pick;
pub mod settings;
pub mod tabs;
pub mod theme;
pub mod window;
