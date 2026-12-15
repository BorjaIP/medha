use crate::common::{Scratch, TestResult};
use crate::queue::board;

#[test]
fn modes_and_their_flags_cannot_be_mixed() -> TestResult {
    let scratch = Scratch::new("queue-usage")?;
    board(&scratch, "", "")?;
    for args in [
        &["queue", "--digest", "--weekly"][..],
        &["queue", "--force", "atlas"],
        &["queue", "--lesson", "x", "atlas"],
        &["queue", "--accept", "atlas"],
        &["queue", "--back", "atlas", "slug"],
        &["queue", "a", "b"],
    ] {
        assert_eq!(scratch.run(args)?.code, 2, "{args:?}");
    }
    Ok(())
}
