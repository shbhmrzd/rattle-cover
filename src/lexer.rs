//! Tokenize a small contract-oriented subset. Keep line numbers and skip
//! quoted text so program strings and comments cannot create findings.
#[derive(Debug)]
pub struct Tokens<'a> {
    pub words: Vec<&'a str>,
    pub lines: Vec<usize>,
}

fn block(s: &str, open: &str, close: &str) -> Option<usize> {
    let mut depth = 1;
    let mut i = open.len();
    while i < s.len() {
        if s[i..].starts_with(open) {
            depth += 1;
            i += open.len();
        } else if s[i..].starts_with(close) {
            depth -= 1;
            i += close.len();
            if depth == 0 {
                return Some(i);
            }
        } else {
            i += s[i..].chars().next()?.len_utf8();
        }
    }
    None
}

fn quoted(s: &str) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return Some(i + 1);
        }
    }
    None
}

fn raw_prefix(s: &str) -> Option<usize> {
    let rest = s.strip_prefix("br").or_else(|| s.strip_prefix('r'))?;
    let after = rest.trim_start_matches('#');
    after.starts_with('"').then_some(rest.len() - after.len())
}

pub fn lex(s: &str) -> Result<Tokens<'_>, String> {
    tokenize(s, false)
}

pub fn spec(s: &str) -> Result<Tokens<'_>, String> {
    tokenize(s, true)
}

fn tokenize(mut s: &str, spec: bool) -> Result<Tokens<'_>, String> {
    let mut tokens = Tokens {
        words: vec![],
        lines: vec![],
    };
    let mut line = 1;
    let mut stack = vec![];
    while let Some(c) = s.chars().next() {
        let mut emit = false;
        let mut literal = false;
        let n = if c.is_whitespace() {
            c.len_utf8()
        } else if s.starts_with("//") || s.starts_with("--") {
            s.find('\n').unwrap_or(s.len())
        } else if s.starts_with("/*") || s.starts_with("{-") {
            let (open, close) = if s.starts_with("/*") {
                ("/*", "*/")
            } else {
                ("{-", "-}")
            };
            block(s, open, close).ok_or_else(|| format!("line {line}: unclosed comment"))?
        } else if let Some(hashes) = raw_prefix(s) {
            literal = true;
            let start = s.find('"').unwrap() + 1;
            let end = format!("\"{}", "#".repeat(hashes));
            start
                + s[start..]
                    .find(&end)
                    .ok_or_else(|| format!("line {line}: unclosed raw string"))?
                + end.len()
        } else if c == '"' {
            literal = true;
            quoted(s).ok_or_else(|| format!("line {line}: unclosed string"))?
        } else if c == '\'' && s.chars().nth(2) == Some('\'') {
            literal = true;
            s.chars().take(3).map(char::len_utf8).sum()
        } else if s.starts_with("'\\") && s.chars().nth(3) == Some('\'') {
            literal = true;
            s.chars().take(4).map(char::len_utf8).sum()
        } else {
            emit = true;
            match c {
                '(' => stack.push(')'),
                '[' => stack.push(']'),
                '{' => stack.push('}'),
                ')' | ']' | '}' if stack.pop() != Some(c) => {
                    return Err(format!("line {line}: unmatched {c}"))
                }
                _ => {}
            }
            if s.starts_with("->") {
                2
            } else if let Some(rest) = s
                .strip_prefix("result-")
                .filter(|r| r.starts_with(char::is_alphabetic))
            {
                // AnTT result-Trait.member names the implementation, not a
                // projection of result. Keep spaced arithmetic unchanged.
                "result-".len()
                    + rest
                        .find(|x: char| !x.is_alphanumeric() && x != '_')
                        .unwrap_or(rest.len())
            } else if c.is_alphanumeric() || c == '_' {
                s.find(|x: char| !(x.is_alphanumeric() || x == '_' || (spec && x == '\'')))
                    .unwrap_or(s.len())
            } else {
                c.len_utf8()
            }
        };
        if emit || literal {
            tokens.words.push(&s[..n]);
            tokens.lines.push(line);
        }
        line += s[..n].bytes().filter(|b| *b == b'\n').count();
        s = &s[n..];
    }
    if let Some(close) = stack.pop() {
        return Err(format!("expected closing {close}"));
    }
    Ok(tokens)
}
