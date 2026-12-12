//! Integration tests of the second batch of verbs, one module per verb, all driving the
//! real binary against a scratch vault.

mod common;

mod acceptance;
mod add;
mod archive;
mod audit;
mod bench;
mod block;
mod budget;
mod cleanup;
mod config;
mod daily;
mod done;
mod exec;
mod findings;
mod harness;
mod init;
mod lint;
mod list;
mod log;
mod r#loop;
mod migrate;
mod nightly;
mod note;
mod pr;
mod preflight;
mod questions;
mod queue;
mod ready;
mod review;
mod round;
mod skills;
mod start;
mod status;
mod track;
mod verify;
