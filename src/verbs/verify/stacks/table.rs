#[derive(Debug, Clone, Copy)]
pub(super) enum When {
    Always,
    Script(&'static str),
    Tool(&'static str),
    TestsDir,
    Target(&'static str),
}

pub(super) struct Spec {
    pub(super) id: &'static str,
    pub(super) command: &'static str,
    pub(super) when: When,
}

pub(super) struct Stack {
    pub(super) manifest: &'static str,
    pub(super) slug: &'static str,
    pub(super) checks: &'static [Spec],
}

const CARGO: &[Spec] = &[
    Spec {
        id: "fmt",
        command: "cargo fmt --all --check",
        when: When::Always,
    },
    Spec {
        id: "clippy",
        command: "cargo clippy --all-targets -- -D warnings",
        when: When::Always,
    },
    Spec {
        id: "test",
        command: "cargo test --locked",
        when: When::Always,
    },
];

const NODE: &[Spec] = &[
    Spec {
        id: "lint",
        command: "{pm} run lint",
        when: When::Script("lint"),
    },
    Spec {
        id: "typecheck",
        command: "{pm} run typecheck",
        when: When::Script("typecheck"),
    },
    Spec {
        id: "build",
        command: "{pm} run build",
        when: When::Script("build"),
    },
    Spec {
        id: "test",
        command: "{pm} test",
        when: When::Script("test"),
    },
];

const PYTHON: &[Spec] = &[
    Spec {
        id: "ruff",
        command: "ruff check .",
        when: When::Tool("tool.ruff"),
    },
    Spec {
        id: "mypy",
        command: "mypy .",
        when: When::Tool("tool.mypy"),
    },
    Spec {
        id: "test",
        command: "python3 -m pytest",
        when: When::TestsDir,
    },
];

const GO: &[Spec] = &[
    Spec {
        id: "fmt",
        command: "test -z \"$(gofmt -l .)\"",
        when: When::Always,
    },
    Spec {
        id: "vet",
        command: "go vet ./...",
        when: When::Always,
    },
    Spec {
        id: "test",
        command: "go test ./...",
        when: When::Always,
    },
];

const MAKE: &[Spec] = &[
    Spec {
        id: "lint",
        command: "make lint",
        when: When::Target("lint"),
    },
    Spec {
        id: "test",
        command: "make test",
        when: When::Target("test"),
    },
    Spec {
        id: "check",
        command: "make check",
        when: When::Target("check"),
    },
];

pub(super) const STACKS: &[Stack] = &[
    Stack {
        manifest: "Cargo.toml",
        slug: "cargo",
        checks: CARGO,
    },
    Stack {
        manifest: "package.json",
        slug: "node",
        checks: NODE,
    },
    Stack {
        manifest: "pyproject.toml",
        slug: "python",
        checks: PYTHON,
    },
    Stack {
        manifest: "go.mod",
        slug: "go",
        checks: GO,
    },
    Stack {
        manifest: "Makefile",
        slug: "make",
        checks: MAKE,
    },
    Stack {
        manifest: "docker-compose.yml",
        slug: "compose",
        checks: &[],
    },
];
