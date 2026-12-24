//! Download sources the user adds, and the downloads made from them.
//!
//! The launcher has no source of its own, names none, and does not touch copy protection:
//! it reads the list a source publishes and downloads the file the user picks.
pub mod extract;
pub mod files;
pub mod http;
pub mod link;
pub mod manager;
pub mod matcher;
pub mod net;
pub mod source;
pub mod sources;
pub mod torrent;
