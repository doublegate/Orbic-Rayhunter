//! Host-side helpers for running Rayhunter on the Orbic RC400L.
//!
//! v0.1 scope: detect the device over USB (sysfs) and probe the Rayhunter
//! web UI. Backup, install and verify commands land in later phases
//! (see `to-dos/`).

pub mod alert;
pub mod archive;
pub mod backup;
pub mod check;
pub mod harden;
pub mod install;
pub mod json;
pub mod probe;
pub mod pull;
pub mod purge;
pub mod reanalyze;
pub mod rescue;
pub mod sha256;
pub mod status;
#[cfg(test)]
pub(crate) mod testutil;
pub mod transport;
pub mod usb;
pub mod verify;
