## PR Reviewer Guide

<!-- pr-agent:review:full -->

The verdict is neutral.

The review read the diff, not the author's description of it.

- **src/verbs/findings.rs:41** — the marker comes from the wrong file, so a custom marker never matches.
- **src/verbs/done.rs:390** — the gate runs after the lesson is written, so a refusal leaves half a close behind.
- **docs/ci.md** — the page never says where the review body lives.

No risk worth naming.
