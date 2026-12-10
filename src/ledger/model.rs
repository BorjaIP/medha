//! The span table: nodes of the CST, every one a byte range into `Document::raw`.

use std::ops::Range;

use crate::ledger::line_index::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentKind {
    Project,
    MonthlyLog,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpanTable {
    pub frontmatter: Option<FrontmatterBlock>,
    pub sections: Vec<SectionBlock>,
    pub tasks: Vec<TaskBlock>,
    pub log_entries: Vec<LogEntry>,
    /// 0-based line ranges of closed or open fences.
    pub fenced_lines: Vec<Range<usize>>,
    /// 1-based opening line if a fence reached EOF unclosed.
    pub unterminated_fence: Option<usize>,
    /// Indented `**Field:**` lines outside any task block.
    pub orphaned_blocks: Vec<OrphanedBlock>,
    /// 1-based lines with `<<<<<<<` / `=======` / `>>>>>>>` markers.
    pub conflict_marker_lines: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontmatterBlock {
    /// 0-based (always 0).
    pub open_line: usize,
    /// 0-based; `None` iff EOF was reached without a closing `---`.
    pub close_line: Option<usize>,
    /// From line 0 through the closing line's EOL (or EOF).
    pub span: Span,
    /// File order, unknown keys and multi-line values included.
    pub fields: Vec<FrontmatterField>,
}

impl FrontmatterBlock {
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&FrontmatterField> {
        self.fields.iter().find(|f| f.key == key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontmatterField {
    pub key: String,
    pub key_span: Span,
    /// Scalar lookup value: trimmed, inline ` # comment` and outer quotes stripped.
    pub value: String,
    /// Exact bytes after `key:` up to the first line's content end.
    pub raw_value_span: Span,
    /// 0-based lines owned by this key, indented continuations included.
    pub line_range: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionKind {
    Tasks,
    Notes,
    ArchivedTask { timestamp: String, slug: String },
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionBlock {
    /// Trimmed text after `## `.
    pub heading: String,
    /// 0-based.
    pub heading_line: usize,
    /// `[heading_line .. next_h2_or_eof)`.
    pub line_range: Range<usize>,
    pub span: Span,
    pub kind: SectionKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckboxState {
    /// `[ ]`
    Unchecked,
    /// `[x]`
    LowerX,
    /// `[X]`
    UpperX,
}

impl CheckboxState {
    #[must_use]
    pub const fn is_checked(self) -> bool {
        matches!(self, CheckboxState::LowerX | CheckboxState::UpperX)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineField {
    pub key: String,
    pub value: String,
    /// The full `key::value` token.
    pub token_span: Span,
    /// The `value` part only (after `::`).
    pub value_span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    Title,
    Description,
    Acceptance,
    Scope,
    Run,
    Worktree,
    Baseline,
    Trace,
    Rejected,
    Note,
    Budget,
    Plan,
    Unknown(String),
}

impl BlockKind {
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name {
            "Title" => Self::Title,
            "Description" => Self::Description,
            "Acceptance" => Self::Acceptance,
            "Scope" => Self::Scope,
            "Run" => Self::Run,
            "Worktree" => Self::Worktree,
            "Baseline" => Self::Baseline,
            "Trace" => Self::Trace,
            "Rejected" => Self::Rejected,
            "Note" => Self::Note,
            "Budget" => Self::Budget,
            "Plan" => Self::Plan,
            other => Self::Unknown(other.to_string()),
        }
    }

    #[must_use]
    pub fn canonical_name(&self) -> &str {
        match self {
            Self::Title => "Title",
            Self::Description => "Description",
            Self::Acceptance => "Acceptance",
            Self::Scope => "Scope",
            Self::Run => "Run",
            Self::Worktree => "Worktree",
            Self::Baseline => "Baseline",
            Self::Trace => "Trace",
            Self::Rejected => "Rejected",
            Self::Note => "Note",
            Self::Budget => "Budget",
            Self::Plan => "Plan",
            Self::Unknown(s) => s.as_str(),
        }
    }

    /// Canonical insertion order from `docs/protocol.md` section 4:
    /// Title, Description, Acceptance, Scope, Run, Worktree, Baseline, Trace,
    /// Rejected, Note, Budget, Plan, then unknown names.
    #[must_use]
    pub fn slot_rank(&self) -> u8 {
        match self {
            Self::Title => 0,
            Self::Description => 1,
            Self::Acceptance => 2,
            Self::Scope => 3,
            Self::Run => 4,
            Self::Worktree => 5,
            Self::Baseline => 6,
            Self::Trace => 7,
            Self::Rejected => 8,
            Self::Note => 9,
            Self::Budget => 10,
            Self::Plan => 11,
            Self::Unknown(_) => 12,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldBlock {
    pub kind: BlockKind,
    /// Exact text between `**` and `:**`.
    pub raw_name: String,
    /// 0-based.
    pub first_line: usize,
    /// `[first_line .. last_continuation_line + 1)`.
    pub line_range: Range<usize>,
    /// Leading spaces/tabs on the first line.
    pub indent_span: Span,
    /// Value on the first line (after `:**` and at most one space).
    pub value_span: Span,
    /// All lines in `line_range`, EOLs included.
    pub full_span: Span,
    /// First line trimmed plus continuation lines joined with a space.
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskBlock {
    /// 0-based line of `- [ ] #task ...`.
    pub header_line: usize,
    /// `[header_line .. end_exclusive)`, trailing blank line excluded.
    pub line_range: Range<usize>,
    /// Bytes of `line_range`, the final line's EOL included.
    pub span: Span,
    /// 0-based index of the blank line right after the block, if any.
    pub trailing_blank_line: Option<usize>,
    pub checkbox: CheckboxState,
    /// The exact 3 bytes `[ ]`, `[x]` or `[X]`.
    pub checkbox_span: Span,
    /// File order; unknown keys and duplicates are kept.
    pub inline_fields: Vec<InlineField>,
    /// Tokens on the `#task` line that are not `key::value`.
    pub stray_tokens: Vec<Span>,
    /// File order.
    pub blocks: Vec<FieldBlock>,
    /// Indented lines before the first `**Field:**`.
    pub leading_indented_lines: Vec<usize>,
}

impl TaskBlock {
    #[must_use]
    pub fn field(&self, key: &str) -> Option<&InlineField> {
        self.inline_fields.iter().find(|f| f.key == key)
    }

    pub fn fields<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a InlineField> {
        self.inline_fields.iter().filter(move |f| f.key == key)
    }

    #[must_use]
    pub fn slug(&self) -> Option<&str> {
        self.field("slug").map(|f| f.value.as_str())
    }

    #[must_use]
    pub fn status(&self) -> Option<&str> {
        self.field("status").map(|f| f.value.as_str())
    }

    #[must_use]
    pub fn block(&self, kind: &BlockKind) -> Option<&FieldBlock> {
        self.blocks.iter().find(|b| &b.kind == kind)
    }

    #[must_use]
    pub fn last_block(&self, kind: &BlockKind) -> Option<&FieldBlock> {
        self.blocks.iter().rev().find(|b| &b.kind == kind)
    }

    pub fn blocks_of<'a>(&'a self, kind: &'a BlockKind) -> impl Iterator<Item = &'a FieldBlock> {
        self.blocks.iter().filter(move |b| &b.kind == kind)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrphanedBlock {
    /// 1-based.
    pub line_no: usize,
    pub raw_name: String,
    /// The line's content (EOL excluded).
    pub span: Span,
}

impl OrphanedBlock {
    #[must_use]
    pub fn detail(&self) -> String {
        format!("indented **{}:** sits outside any task", self.raw_name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEventLine {
    /// 0-based.
    pub line: usize,
    /// The line's content (EOL excluded).
    pub span: Span,
    /// `YYYY-MM-DD HH:MM`, or the date of an `override-wip` line.
    pub timestamp: String,
    /// `created`, `done`, `override-wip`, ...
    pub event: String,
    /// Kebab-case slug or `-`.
    pub slug: String,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedLogSection {
    pub heading_line: usize,
    pub line_range: Range<usize>,
    pub span: Span,
    pub timestamp: String,
    pub slug: String,
    /// The first task directly under the heading, if any.
    pub task: Option<TaskBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEntry {
    Event(LogEventLine),
    Archived(ArchivedLogSection),
}

/// Input specification for `Document::insert_task`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTask {
    pub owner: String,
    pub status: String,
    pub priority: String,
    pub task_type: String,
    pub slug: String,
    /// e.g. `("blocked_by", "a,b")`, `("touch", "src/**")`.
    pub extra_fields: Vec<(String, String)>,
    /// e.g. `(BlockKind::Title, "...")`.
    pub blocks: Vec<(BlockKind, String)>,
}
