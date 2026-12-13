use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    #[must_use]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.end - self.start
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.start == self.end
    }

    #[must_use]
    pub const fn range(&self) -> Range<usize> {
        self.start..self.end
    }

    #[must_use]
    pub fn slice<'a>(&self, raw: &'a str) -> &'a str {
        &raw[self.start..self.end]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eol {
    Lf,
    Crlf,
}

impl Eol {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Eol::Lf => "\n",
            Eol::Crlf => "\r\n",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEol {
    Lf,
    Crlf,
    None,
}

impl LineEol {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            LineEol::Lf => "\n",
            LineEol::Crlf => "\r\n",
            LineEol::None => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMeta {
    pub line_no: usize,
    pub content: Span,
    pub full: Span,
    pub eol: LineEol,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    pub lines: Vec<LineMeta>,
    pub has_bom: bool,
    pub bom_len: usize,
    pub dominant_eol: Eol,
    pub mixed_eol: bool,
    pub trailing_newline: bool,
}

impl LineIndex {
    #[must_use]
    pub fn build(raw: &str) -> Self {
        let bytes = raw.as_bytes();
        let has_bom = raw.starts_with('\u{FEFF}');
        let bom_len = if has_bom { 3 } else { 0 };

        let mut lines = Vec::new();
        let mut start = bom_len;
        let mut has_lf = false;
        let mut has_crlf = false;
        let mut dominant: Option<Eol> = None;

        for (i, &b) in bytes.iter().enumerate().skip(bom_len) {
            if b != b'\n' {
                continue;
            }
            let (content_end, eol) = if i > start && bytes.get(i - 1) == Some(&b'\r') {
                has_crlf = true;
                (i - 1, LineEol::Crlf)
            } else {
                has_lf = true;
                (i, LineEol::Lf)
            };
            if dominant.is_none() {
                dominant = Some(if eol == LineEol::Crlf {
                    Eol::Crlf
                } else {
                    Eol::Lf
                });
            }
            lines.push(LineMeta {
                line_no: lines.len() + 1,
                content: Span::new(start, content_end),
                full: Span::new(start, i + 1),
                eol,
            });
            start = i + 1;
        }
        if start < bytes.len() {
            lines.push(LineMeta {
                line_no: lines.len() + 1,
                content: Span::new(start, bytes.len()),
                full: Span::new(start, bytes.len()),
                eol: LineEol::None,
            });
        }

        let trailing_newline = lines.last().is_some_and(|l| l.eol != LineEol::None);
        Self {
            lines,
            has_bom,
            bom_len,
            dominant_eol: dominant.unwrap_or(Eol::Lf),
            mixed_eol: has_lf && has_crlf,
            trailing_newline,
        }
    }
}
