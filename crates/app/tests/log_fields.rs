//! Log safety guard (#68): no `tracing` event or span in the workspace sources may
//! name a field that suggests tokens, secrets, session values, prompts or code and
//! lesson bodies. A field that needs one of these words must be renamed to say what
//! it really holds (a count, a code, a length), never the value itself.

use std::path::{Path, PathBuf};

/// Lowercase fragments forbidden anywhere in a logged field name.
const DENIED: &[&str] = &[
    "token",
    "secret",
    "password",
    "credential",
    "private_key",
    "cookie",
    "session",
    "authorization",
    "prompt",
    "body",
    "payload",
    "content",
    "excerpt",
    "snippet",
    "answer",
    "source_code",
];

const MACROS: &[&str] = &[
    "trace!",
    "debug!",
    "info!",
    "warn!",
    "error!",
    "event!",
    "trace_span!",
    "debug_span!",
    "info_span!",
    "warn_span!",
    "error_span!",
    "span!",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The argument list of the call starting at `open` (the `(`), split at top-level
/// commas. String literals are kept whole.
fn arguments(text: &str, open: usize) -> Vec<String> {
    let mut args = vec![String::new()];
    let (mut depth, mut in_str, mut escaped) = (1usize, false, false);
    for c in text[open + 1..].chars() {
        if in_str {
            if c == '"' && !escaped {
                in_str = false;
            }
            escaped = !escaped && c == '\\';
        } else {
            match c {
                '"' => in_str = true,
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                ',' if depth == 1 => {
                    args.push(String::new());
                    continue;
                }
                _ => {}
            }
        }
        args.last_mut().unwrap().push(c);
    }
    args
}

/// The field name an argument logs, if any: `name = v`, `%name`, `?a.b` or `name`.
fn field_name(arg: &str) -> Option<String> {
    let arg = arg.trim();
    if arg.is_empty() || arg.starts_with('"') {
        return None;
    }
    let name = match arg.find('=').filter(|&i| !arg[i + 1..].starts_with('=')) {
        Some(i) => arg[..i].trim(),
        None => arg
            .trim_start_matches(['%', '?'])
            .rsplit('.')
            .next()
            .unwrap_or(arg),
    };
    Some(
        name.trim_start_matches(['%', '?'])
            .trim()
            .to_ascii_lowercase(),
    )
}

fn violations(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (start, _) in text.match_indices("tracing::") {
        let rest = &text[start + "tracing::".len()..];
        let Some(m) = MACROS.iter().find(|m| rest.starts_with(&format!("{m}("))) else {
            continue;
        };
        let open = start + "tracing::".len() + m.len();
        found.extend(
            arguments(text, open)
                .iter()
                .map(String::as_str)
                .filter_map(field_name)
                .filter(|name| DENIED.iter().any(|d| name.contains(d))),
        );
    }
    found
}

#[test]
fn logged_field_names_carry_no_sensitive_values() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for krate in ["app", "adapters", "domain"] {
        rust_files(&crates.join(krate).join("src"), &mut files);
    }
    assert!(files.len() > 10, "source scan found too few files");
    let mut bad = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for name in violations(&text) {
            bad.push(format!("{}: {name}", file.display()));
        }
    }
    assert!(
        bad.is_empty(),
        "sensitive log field names:\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_scanner_catches_each_field_form() {
    let sample = r#"
        tracing::info!(user = %u, access_token = %t, "x");
        tracing::warn!(%session_id, ?req.body, "y, z");
        tracing::info_span!("s", prompt_len = 3, code = "ok");
        tracing::error!(step, "fine");
    "#;
    assert_eq!(
        violations(sample),
        ["access_token", "session_id", "body", "prompt_len"]
    );
}
