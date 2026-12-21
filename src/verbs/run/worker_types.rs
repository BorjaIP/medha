#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::verbs::run) enum Mode {
    Fresh,
    Relaunch,
    Verify,
}

#[derive(Clone)]
pub(in crate::verbs::run) enum Verdict {
    Paused(super::super::Stop),
    Review(String),
    Blocked(String),
    Skipped(String),
    Interrupted(String),
    Stuck(String),
    NoSlot,
}
