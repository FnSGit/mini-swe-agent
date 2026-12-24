// Automatically skipped cases: ["example-025-swebench","swebench-batch-local","deterministic-config-error","inspector-empty-dir","inspector-missing-path","mini-config-empty-key","mini-global-cost-exceeded","mini-missing-option-value","mini-no-model-error","mini-unknown-agent-class","mini-unknown-context-class","mini-unknown-environment-class","mini-unknown-model-class","mini-unknown-option","mini-all-flags","swebench-single-local"]
#[test]
fn recorded_cases() {
    let cases = fresh_cases();
    trycmd::TestCases::new()
        .register_bin(
            "all_entrypoints",
            std::path::Path::new(env!("CARGO_BIN_EXE_mini-swe-agent")),
        )
        .case(cases.join("*.toml"))
        .skip(cases.join("example-025-swebench.toml"))
        .skip(cases.join("swebench-batch-local.toml"))
        .skip(cases.join("deterministic-config-error.toml"))
        .skip(cases.join("inspector-empty-dir.toml"))
        .skip(cases.join("inspector-missing-path.toml"))
        .skip(cases.join("mini-config-empty-key.toml"))
        .skip(cases.join("mini-global-cost-exceeded.toml"))
        .skip(cases.join("mini-missing-option-value.toml"))
        .skip(cases.join("mini-no-model-error.toml"))
        .skip(cases.join("mini-unknown-agent-class.toml"))
        .skip(cases.join("mini-unknown-context-class.toml"))
        .skip(cases.join("mini-unknown-environment-class.toml"))
        .skip(cases.join("mini-unknown-model-class.toml"))
        .skip(cases.join("mini-unknown-option.toml"))
        .skip(cases.join("mini-all-flags.toml"))
        .skip(cases.join("swebench-single-local.toml"));
}

/// `app record --fresh` starts every case from the snapshot in `app-cases/files`, as `app
/// replay` does: trycmd runs a copy of the cases in which each case's files hold it. The copy is
/// this run's own, so two runs at once do not delete each other's files, and it is removed when
/// the test ends, whether its cases pass or fail.
fn fresh_cases() -> StagedCases {
    // The guard comes first, so a copy that fails halfway is removed too.
    let cases = StagedCases(
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("app-cases-{}", std::process::id())),
    );
    stage_fresh_cases(std::path::Path::new("../app-cases"), &cases)
        .expect("copying ../app-cases with its --fresh snapshot");
    cases
}

struct StagedCases(std::path::PathBuf);

impl std::ops::Deref for StagedCases {
    type Target = std::path::Path;

    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for StagedCases {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Copies the cases in `from` into `to`, giving each case the `--fresh` snapshot that `app replay`
/// starts it from: `files/`, less the paths its `fs.remove` names, with the case's own files over
/// it. trycmd knows nothing of the snapshot and would start every case in an empty folder.
///
/// A case's own files are its `fs.base` folder, or `<name>.in` when it names none, as trycmd reads
/// them; the merged folder takes the place of `<name>.in`, and an `fs.base` the case names is
/// pointed at it.
pub fn stage_fresh_cases(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let _ = std::fs::remove_dir_all(to);
    copy_into(from, to)?;
    let snapshot = from.join("files");
    for entry in std::fs::read_dir(from)? {
        let path = entry?.path();
        if path.extension().is_none_or(|ext| ext != "toml") || !path.is_file() {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let mut text = std::fs::read_to_string(&path)?;
        let own = match fs_entry(&text, "base") {
            Some((line, values)) => {
                let base = values.into_iter().next().unwrap_or_default();
                let lines: Vec<&str> = text.lines().collect();
                let key = lines[line]
                    .split('=')
                    .next()
                    .unwrap_or("fs.base")
                    .trim_end();
                let mut rewritten: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
                rewritten[line] = format!("{key} = \"{name}.in\"");
                text = rewritten.join("\n") + "\n";
                from.join(base)
            }
            None => from.join(format!("{name}.in")),
        };
        let merged = to.join(format!("{name}.in"));
        let _ = std::fs::remove_dir_all(&merged);
        if snapshot.is_dir() {
            copy_into(&snapshot, &merged)?;
        }
        for removed in fs_entry(&text, "remove")
            .map(|(_, v)| v)
            .unwrap_or_default()
        {
            let target = merged.join(&removed);
            if target.is_dir() {
                std::fs::remove_dir_all(&target)?;
            } else if target.exists() {
                std::fs::remove_file(&target)?;
            }
        }
        if own.is_dir() {
            copy_into(&own, &merged)?;
        }
        std::fs::create_dir_all(&merged)?;
        std::fs::write(to.join(format!("{name}.toml")), text)?;
    }
    Ok(())
}

fn copy_into(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_into(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// The line `fs.<key>` starts on in a case, and its string or strings. Reads the dotted keys
/// `app record` writes (`fs.base = "x.in"`) and an `[fs]` table written by hand.
fn fs_entry(text: &str, key: &str) -> Option<(usize, Vec<String>)> {
    let wanted = format!("fs.{key}");
    let mut table = String::new();
    let mut offset = 0;
    // A multiline string is a value: lines inside it are neither headers nor keys.
    let mut open: Option<&'static str> = None;
    for (at, line) in text.split_inclusive('\n').enumerate() {
        let start = offset;
        offset += line.len();
        let inside = open.is_some();
        open = multiline_after(line, open);
        if inside {
            continue;
        }
        let trimmed = line.trim();
        if let Some(header) = trimmed.strip_prefix('[') {
            // `[fs]`, `[ fs ] # a comment`: the name ends at the first `]`.
            let name = header.split(']').next().unwrap_or_default();
            table = name.trim_start_matches('[').trim().to_string();
            continue;
        }
        let Some((name, _)) = trimmed.split_once('=') else {
            continue;
        };
        let name: Vec<&str> = name.split('.').map(str::trim).collect();
        let full = if table.is_empty() {
            name.join(".")
        } else {
            format!("{table}.{}", name.join("."))
        };
        if full == wanted {
            let value = &text[start..];
            let value = &value[value.find('=').map_or(0, |i| i + 1)..];
            return Some((at, toml_strings(value)));
        }
    }
    None
}

/// Whether a multiline string is still open at the end of `line`, and which: `"""` or `'''`.
/// `open` is the one open where the line starts. Reads the line left to right as TOML does, so a
/// delimiter inside a comment, a one-line string or the other kind of multiline string is text.
fn multiline_after(line: &str, mut open: Option<&'static str>) -> Option<&'static str> {
    let mut rest = line;
    loop {
        if let Some(delimiter) = open {
            // Inside a basic string a backslash escapes the next character; a literal one has none.
            let basic = delimiter == "\"\"\"";
            let mut chars = rest.char_indices();
            let mut closed = None;
            while let Some((at, c)) = chars.next() {
                if basic && c == '\\' {
                    chars.next();
                } else if rest[at..].starts_with(delimiter) {
                    // Up to two quotes of the string's own may stand before the closing three.
                    let quote = delimiter.as_bytes()[0];
                    let run = rest.as_bytes()[at..]
                        .iter()
                        .take_while(|&&b| b == quote)
                        .count();
                    closed = Some(at + run.min(5));
                    break;
                }
            }
            let Some(end) = closed else {
                return Some(delimiter);
            };
            rest = &rest[end..];
        }
        let mut chars = rest.char_indices();
        loop {
            let (at, c) = chars.next()?;
            match c {
                '#' => return None,
                '"' | '\'' => {
                    let triple = if c == '"' { "\"\"\"" } else { "'''" };
                    if rest[at..].starts_with(triple) {
                        open = Some(triple);
                        rest = &rest[at + 3..];
                        break;
                    }
                    // A one-line string: skip to its closing quote.
                    while let Some((_, inner)) = chars.next() {
                        if inner == c {
                            break;
                        }
                        if c == '"' && inner == '\\' {
                            chars.next();
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// The string at the start of `value`, or the strings of the array there.
fn toml_strings(value: &str) -> Vec<String> {
    let mut chars = value.trim_start().chars();
    let mut rest = chars.clone();
    let array = rest.next() == Some('[');
    if array {
        chars = rest;
    }
    let mut out = Vec::new();
    while let Some(c) = chars.next() {
        match c {
            ']' if array => break,
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some('r') => s.push('\r'),
                            Some('b') => s.push('\u{8}'),
                            Some('f') => s.push('\u{c}'),
                            Some(u @ ('u' | 'U')) => {
                                let hex: String =
                                    chars.by_ref().take(if u == 'u' { 4 } else { 8 }).collect();
                                s.extend(
                                    u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32),
                                );
                            }
                            Some(other) => s.push(other),
                            None => break,
                        },
                        c => s.push(c),
                    }
                }
                out.push(s);
                if !array {
                    break;
                }
            }
            '\'' => {
                out.push(chars.by_ref().take_while(|&c| c != '\'').collect());
                if !array {
                    break;
                }
            }
            '#' => {
                if chars.by_ref().any(|c| c == '\n') && array {
                    continue;
                }
                break;
            }
            '\n' if !array => break,
            _ => {}
        }
    }
    out
}
