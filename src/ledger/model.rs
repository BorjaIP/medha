use std::ops::Range;

use crate::ledger::line_index::Span;

mod log;

pub use log::{ArchivedLogSection, LogEntry, LogEventLine};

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
    pub fenced_lines: Vec<Range<usize>>,
    pub unterminated_fence: Option<usize>,
    pub orphaned_blocks: Vec<OrphanedBlock>,
    pub conflict_marker_lines: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontmatterBlock {
    pub open_line: usize,
    pub close_line: Option<usize>,
    pub span: Span,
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
    pub value: String,
    pub raw_value_span: Span,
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
    pub heading: String,
    pub heading_line: usize,
    pub line_range: Range<usize>,
    pub span: Span,
    pub kind: SectionKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckboxState {
    Unchecked,
    LowerX,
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
    pub token_span: Span,
    pub value_span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    Title,
    Description,
    Acceptance,
    Check,
    Scope,
    Run,
    Worktree,
    Baseline,
    Trace,
    Rejected,
    Optimizing,
    Note,
    Budget,
    Plan,
    Origin,
    Unknown(String),
}

impl BlockKind {
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name {
            "Title" => Self::Title,
            "Description" => Self::Description,
            "Acceptance" => Self::Acceptance,
            "Check" => Self::Check,
            "Scope" => Self::Scope,
            "Run" => Self::Run,
            "Worktree" => Self::Worktree,
            "Baseline" => Self::Baseline,
            "Trace" => Self::Trace,
            "Rejected" => Self::Rejected,
            "Optimizing" => Self::Optimizing,
            "Note" => Self::Note,
            "Budget" => Self::Budget,
            "Plan" => Self::Plan,
            "Origin" => Self::Origin,
            other => Self::Unknown(other.to_string()),
        }
    }

    #[must_use]
    pub fn canonical_name(&self) -> &str {
        match self {
            Self::Title => "Title",
            Self::Description => "Description",
            Self::Acceptance => "Acceptance",
            Self::Check => "Check",
            Self::Scope => "Scope",
            Self::Run => "Run",
            Self::Worktree => "Worktree",
            Self::Baseline => "Baseline",
            Self::Trace => "Trace",
            Self::Rejected => "Rejected",
            Self::Optimizing => "Optimizing",
            Self::Note => "Note",
            Self::Budget => "Budget",
            Self::Plan => "Plan",
            Self::Origin => "Origin",
            Self::Unknown(s) => s.as_str(),
        }
    }

    #[must_use]
    pub fn slot_rank(&self) -> u8 {
        match self {
            Self::Title => 0,
            Self::Description => 1,
            Self::Acceptance => 2,
            Self::Check => 3,
            Self::Scope => 4,
            Self::Run => 5,
            Self::Worktree => 6,
            Self::Baseline => 7,
            Self::Trace => 8,
            Self::Rejected => 9,
            Self::Optimizing => 10,
            Self::Note => 11,
            Self::Budget => 12,
            Self::Plan => 13,
            Self::Unknown(_) => 14,
            Self::Origin => 15,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldBlock {
    pub kind: BlockKind,
    pub raw_name: String,
    pub first_line: usize,
    pub line_range: Range<usize>,
    pub indent_span: Span,
    pub value_span: Span,
    pub full_span: Span,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskBlock {
    pub header_line: usize,
    pub line_range: Range<usize>,
    pub span: Span,
    pub trailing_blank_line: Option<usize>,
    pub checkbox: CheckboxState,
    pub checkbox_span: Span,
    pub inline_fields: Vec<InlineField>,
    pub stray_tokens: Vec<Span>,
    pub blocks: Vec<FieldBlock>,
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
    pub line_no: usize,
    pub raw_name: String,
    pub span: Span,
}

impl OrphanedBlock {
    #[must_use]
    pub fn detail(&self) -> String {
        format!("indented **{}:** sits outside any task", self.raw_name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTask {
    pub owner: String,
    pub status: String,
    pub priority: String,
    pub task_type: String,
    pub slug: String,
    pub extra_fields: Vec<(String, String)>,
    pub blocks: Vec<(BlockKind, String)>,
}
