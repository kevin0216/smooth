//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod badge;
pub mod bubble;
pub mod calc;
pub mod cellular;
pub mod charge;
pub mod codes;
pub mod config;
pub mod date;
pub mod dictionary;
pub mod edit;
pub mod feeds;
pub mod folders;
pub mod github;
pub mod google;
pub mod groups;
pub mod hotspot;
pub mod i18n;
pub mod ics;
pub mod ime;
pub mod layout;
pub mod looks;
pub mod mobile;
pub mod place;
pub mod qr;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod repos;
pub mod run;
pub mod search;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod thunderbolt;
pub mod toast;
pub mod tools;
pub mod tray_menu;
pub mod turns;
pub mod usage;
pub mod wifi;

pub use smooth_shapes::{color, geom, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "Smooth";
