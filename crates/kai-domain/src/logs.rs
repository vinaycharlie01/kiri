//! Container logs: what a container wrote, line by line.

/// Which output a line came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LogStream {
    Stdout,
    Stderr,
}

/// One line a container wrote, as the engine stored it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub stream: LogStream,
    /// RFC 3339, when timestamps were asked for.
    pub time: Option<String>,
    pub text: String,
}

/// How many of the latest lines to read; a bound keeps a chatty container
/// from filling memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogQuery {
    pub tail: usize,
    pub timestamps: bool,
}

impl LogQuery {
    /// The most lines Kai reads at once.
    pub const MAX_TAIL: usize = 5_000;

    pub fn last(tail: usize) -> Self {
        Self {
            tail: tail.clamp(1, Self::MAX_TAIL),
            timestamps: true,
        }
    }
}

impl Default for LogQuery {
    fn default() -> Self {
        Self::last(500)
    }
}

/// The lines whose text contains `filter`, ignoring case; all of them for
/// an empty filter.
pub fn filter_lines<'a>(lines: &'a [LogLine], filter: &str) -> Vec<&'a LogLine> {
    let f = filter.trim().to_lowercase();
    lines
        .iter()
        .filter(|l| f.is_empty() || l.text.to_lowercase().contains(&f))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> LogLine {
        LogLine {
            stream: LogStream::Stdout,
            time: None,
            text: text.into(),
        }
    }

    #[test]
    fn the_tail_is_bounded() {
        assert_eq!(LogQuery::last(0).tail, 1);
        assert_eq!(LogQuery::last(1_000_000).tail, LogQuery::MAX_TAIL);
        assert_eq!(LogQuery::default().tail, 500);
    }

    #[test]
    fn filtering_ignores_case_and_keeps_order() {
        let lines = [
            line("GET /health 200"),
            line("error: db down"),
            line("ERROR again"),
        ];
        let got: Vec<_> = filter_lines(&lines, " error ")
            .iter()
            .map(|l| l.text.as_str())
            .collect();
        assert_eq!(got, ["error: db down", "ERROR again"]);
        assert_eq!(filter_lines(&lines, "").len(), 3);
    }
}
