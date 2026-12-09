//! gk script parser (L3 skeleton, see docs/language.md).
//!
//! A script is statements separated by `|` or newlines. `#` starts a comment to the end of
//! the line. A `|` inside double quotes does not separate statements. Each statement is
//! `operator arguments`. Unknown operators are dropped with a note; the rest still runs.

/// The operators of language v1 (docs/language.md, "Operators").
pub const OPERATORS: &[&str] = &[
    "grid",
    "slice",
    "pick",
    "euclid",
    "pat",
    "poly",
    "mute",
    "backwards",
    "mirror",
    "mix",
    "ss",
    "snap",
    "stretch",
];

/// Settings are statements too (docs/language.md: `seed` is a setting, not an operator).
pub const SETTINGS: &[&str] = &["seed"];

/// One statement: the operator name and its raw argument words (quotes kept for `mix`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stmt {
    pub line: usize,
    pub op: String,
    pub args: Vec<String>,
}

/// Result of parsing: the statements that will run, and one note per dropped statement.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Script {
    pub statements: Vec<Stmt>,
    pub notes: Vec<String>,
}

/// Split a script into `(line_number, statement_text)` pairs, honouring comments and quotes.
pub fn split_statements(src: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (idx, raw_line) in src.lines().enumerate() {
        let line_no = idx + 1;
        let mut cur = String::new();
        let mut in_quotes = false;
        for ch in raw_line.chars() {
            match ch {
                '#' if !in_quotes => break,
                '"' => {
                    in_quotes = !in_quotes;
                    cur.push(ch);
                }
                '|' if !in_quotes => {
                    out.push((line_no, std::mem::take(&mut cur)));
                }
                _ => cur.push(ch),
            }
        }
        out.push((line_no, cur));
    }
    out.retain(|(_, s)| !s.trim().is_empty());
    out
}

/// Split one statement into words; a double-quoted run is one word (quotes kept).
pub fn words(stmt: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in stmt.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                cur.push(ch);
            }
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

/// Parse a whole script. Never fails: a statement that cannot be named is dropped with a note.
pub fn parse(src: &str) -> Script {
    let mut script = Script::default();
    for (line, text) in split_statements(src) {
        let mut parts = words(&text);
        if parts.is_empty() {
            continue;
        }
        let op = parts.remove(0);
        if OPERATORS.contains(&op.as_str()) || SETTINGS.contains(&op.as_str()) {
            script.statements.push(Stmt {
                line,
                op,
                args: parts,
            });
        } else {
            script.notes.push(match nearest(&op) {
                Some(s) => {
                    format!("line {line}: unknown operator '{op}' (dropped); did you mean '{s}'?")
                }
                None => format!("line {line}: unknown operator '{op}' (dropped)"),
            });
        }
    }
    script
}

/// The closest operator name by edit distance, if it is close enough to be a typo.
fn nearest(op: &str) -> Option<&'static str> {
    OPERATORS
        .iter()
        .chain(SETTINGS.iter())
        .map(|cand| (*cand, edit_distance(op, cand)))
        .filter(|(_, d)| *d <= 2)
        .min_by_key(|(_, d)| *d)
        .map(|(c, _)| c)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_pipes_split_statements() {
        let s = parse("grid 2 | pick random | stretch 0.9");
        let ops: Vec<&str> = s.statements.iter().map(|x| x.op.as_str()).collect();
        assert_eq!(ops, ["grid", "pick", "stretch"]);
        assert_eq!(s.statements[1].args, ["random"]);
        assert!(s.notes.is_empty());
    }

    #[test]
    fn file_lines_and_comments() {
        let s = parse("seed 42 # the seed\ngrid 1\n# nothing here\neuclid 3 8\n");
        assert_eq!(s.statements.len(), 3);
        assert_eq!(s.statements[0].op, "seed");
        assert_eq!(s.statements[2].line, 4);
    }

    #[test]
    fn quoted_mix_keeps_its_pipe_and_is_one_word() {
        let s = parse("grid 1 | pat tresillo | mix \"pat bembe | stretch 2\"");
        assert_eq!(s.statements.len(), 3);
        assert_eq!(s.statements[2].op, "mix");
        assert_eq!(s.statements[2].args, ["\"pat bembe | stretch 2\""]);
    }

    #[test]
    fn unknown_operator_is_dropped_with_a_typo_hint() {
        let s = parse("grid 1 | eucld 3 8 | stretch 0.5");
        assert_eq!(s.statements.len(), 2);
        assert_eq!(
            s.notes,
            ["line 1: unknown operator 'eucld' (dropped); did you mean 'euclid'?"]
        );
    }

    #[test]
    fn unknown_operator_without_a_near_name_has_no_hint() {
        let s = parse("frobnicate 9");
        assert!(s.statements.is_empty());
        assert_eq!(s.notes, ["line 1: unknown operator 'frobnicate' (dropped)"]);
    }

    #[test]
    fn every_v1_operator_is_known() {
        assert_eq!(OPERATORS.len(), 13);
    }
}
