//! Phase 0 contract: exit codes, failure envelope, clock resolution, `--version`.

mod clock_resolution;
mod codes;
mod envelope;
mod paths;
#[cfg(unix)]
mod paths_binary;
mod support;
mod version;
