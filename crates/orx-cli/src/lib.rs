//! Host-side helpers for running Rayhunter on the Orbic RC400L.
//!
//! v0.1 scope: detect the device over USB (sysfs) and probe the Rayhunter
//! web UI. Backup, install and verify commands land in later phases
//! (see `to-dos/`).

pub mod alert;
pub mod archive;
pub mod backup;
pub mod bundle;
pub mod cells;
pub mod check;
pub mod dblock;
pub mod geo;
pub mod harden;
pub mod install;
pub mod interop;
pub mod json;
pub mod probe;
pub mod pull;
pub mod purge;
pub mod reanalyze;
pub mod rescue;
pub mod services;
pub mod sha256;
pub mod status;
pub mod subcmd;
#[cfg(test)]
pub(crate) mod testutil;
pub mod transport;
pub mod usb;
pub mod verify;

/// A usage error from a library-side subcommand (`cells`, `gps`, `map`,
/// `bundle`, `interop`): the message and a pointer to the help, exit 2 -- the same
/// contract as the binary's own usage errors.
pub fn subcmd_usage(msg: &str) -> std::process::ExitCode {
    eprintln!(
        "error: {msg}
(run `orx --help` for usage)"
    );
    std::process::ExitCode::from(2)
}
