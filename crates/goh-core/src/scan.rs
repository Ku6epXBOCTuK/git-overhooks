use std::collections::BTreeSet;
use std::path::Path;

use crate::{
    Error,
    git_util::{self, SourceOrigin},
    ignore::Ignores,
    language::Language,
    walk,
};

/// NOTE: git reports files of a nested repository as untracked ones, so they
/// are filtered out by path, the same way the walk skips them.
pub(crate) fn filter_nested(root: &Path, files: &[String]) -> (Vec<String>, Vec<String>) {
    let mut filter = walk::NestedFilter::new();
    let mut skipped = BTreeSet::new();
    let mut kept = Vec::new();

    for file in files {
        match filter.nested_repository(root, file) {
            Some(dir) => {
                skipped.insert(dir);
            }
            None => kept.push(file.clone()),
        }
    }

    (kept, skipped.into_iter().collect())
}

pub(crate) enum Source {
    Text(String),
    /// NOTE: .ts can be a transport stream and archives can carry code-like
    /// names, so binaries stay silent: NUL or many control bytes mean data,
    /// while printable bytes in a wrong codepage mean a broken source.
    Binary,
    BrokenEncoding,
}

fn classify(bytes: Vec<u8>) -> Source {
    // NOTE: the sniff runs before the UTF-8 check: NUL bytes are valid UTF-8,
    // so a NUL-padded binary would otherwise pass as text.
    if looks_binary(&bytes) {
        return Source::Binary;
    }

    match String::from_utf8(bytes) {
        Ok(text) => Source::Text(text),
        Err(_) => Source::BrokenEncoding,
    }
}

/// NOTE: read staged content from the git index (not the working tree)
/// so the check reviews exactly what will be committed.
pub(crate) fn read_index_source(root: &Path, file: &str) -> Result<Source, Error> {
    Ok(classify(git_util::read_staged_bytes(root, file)?))
}

// NOTE: a file can vanish between listing and reading; only NotFound is a
// normal skip, any other IO error must fail the check.
pub(crate) fn read_worktree_source(root: &Path, file: &str) -> Result<Option<Source>, Error> {
    let path = root.join(file);

    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(classify(bytes))),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Access { path, source }),
    }
}

/// NOTE: NUL anywhere in the sniffed head means data. Control bytes (except
/// tab and line breaks) are normal in binary formats and practically absent
/// from single-byte codepage text.
fn looks_binary(bytes: &[u8]) -> bool {
    const SNIFF: usize = 8 * 1024;

    let head = &bytes[..bytes.len().min(SNIFF)];
    let mut control = 0usize;

    for &byte in head {
        if byte == 0 {
            return true;
        }

        if !(0x09..=0x0d).contains(&byte) && (byte < 0x20 || byte == 0x7f) {
            control += 1;
        }
    }

    control * 100 > head.len()
}

#[derive(Debug)]
#[non_exhaustive]
pub struct ReadOutcome<T> {
    pub findings: Vec<T>,
    pub broken_encoding: Vec<String>,
}

#[derive(Debug)]
#[non_exhaustive]
pub struct RewriteOutcome<T> {
    pub findings: Vec<T>,
    pub broken_encoding: Vec<String>,
    pub rewritten_files: usize,
}

/// NOTE: the shared per-file loop skips ignored paths and reads the source;
/// the caller makes findings. Broken encoding comes back by path, so the
/// caller decides how it fails.
/// # Errors
/// Returns [`Error`] when a source cannot be read or git fails.
pub fn read_files<T>(
    root: &Path,
    files: &[String],
    ignores: &Ignores,
    origin: SourceOrigin,
    mut check: impl FnMut(&str, Language, &str) -> Vec<T>,
) -> Result<ReadOutcome<T>, Error> {
    let mut findings = Vec::new();
    let mut broken_encoding = Vec::new();

    for file in files {
        if ignores.matches(file) {
            continue;
        }

        let path = root.join(file);
        let Some(language) = Language::from_path(&path) else {
            continue;
        };
        let source = match origin {
            SourceOrigin::Index => read_index_source(root, file)?,
            SourceOrigin::Worktree => match read_worktree_source(root, file)? {
                Some(source) => source,
                None => continue,
            },
        };

        let source = match source {
            Source::Text(source) => source,
            Source::BrokenEncoding => {
                broken_encoding.push(file.clone());
                continue;
            }
            Source::Binary => continue,
        };

        let mut found = check(file, language, &source);
        findings.append(&mut found);
    }

    Ok(ReadOutcome {
        findings,
        broken_encoding,
    })
}

/// NOTE: rewrites only working tree files.
/// # Errors
/// Returns [`Error`] when a source cannot be read, rewritten or git fails.
pub fn rewrite_files<T>(
    root: &Path,
    files: &[String],
    ignores: &Ignores,
    mut check: impl FnMut(&str, Language, &str) -> (Option<String>, Vec<T>),
) -> Result<RewriteOutcome<T>, Error> {
    let mut findings = Vec::new();
    let mut broken_encoding = Vec::new();
    let mut rewritten_files = 0;

    for file in files {
        if ignores.matches(file) {
            continue;
        }

        let path = root.join(file);
        let Some(language) = Language::from_path(&path) else {
            continue;
        };
        let Some(source) = read_worktree_source(root, file)? else {
            continue;
        };
        let source = match source {
            Source::Text(source) => source,
            Source::BrokenEncoding => {
                broken_encoding.push(file.clone());
                continue;
            }
            Source::Binary => continue,
        };

        let (output, mut found) = check(file, language, &source);
        findings.append(&mut found);

        if let Some(output) = output {
            std::fs::write(&path, output)?;
            rewritten_files += 1;
        }
    }

    Ok(RewriteOutcome {
        findings,
        broken_encoding,
        rewritten_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_ignores(root: &Path) -> Ignores {
        Ignores::load(root, Path::new("no/such/global/ignore"))
    }

    #[test]
    fn nul_byte_means_binary() {
        assert!(looks_binary(b"some text\x00with data"));
        assert!(looks_binary(b"G\x47\x00\x00\x00mpeg transport stream"));
    }

    #[test]
    fn control_bytes_mean_binary() {
        let mut data = vec![b'x'; 4096];

        // NOTE: one percent of control bytes is enough, text never has them.
        for byte in data.iter_mut().step_by(97) {
            *byte = 0x01;
        }

        assert!(looks_binary(&data));
    }

    #[test]
    fn codepage_text_is_not_binary() {
        // NOTE: the cp1251 case from easy-image-tools: printable bytes in a
        // wrong codepage are a broken source, not data.
        assert!(!looks_binary(b"it.todo(\"\xe2\xe2\xe2\xe2\xe2\")\n"));
        assert!(!looks_binary("текст".as_bytes()));
    }

    #[test]
    fn scan_reports_broken_and_skips_binary() {
        let root = std::env::temp_dir().join(format!("goh-check-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("broken.rs"), b"// \xe2\xe2\xe2\n").unwrap();
        std::fs::write(root.join("video.ts"), b"G\x00\x00\x00data\x00").unwrap();
        std::fs::write(root.join("good.rs"), "// NOTE: keep\n").unwrap();

        let files = vec![
            "broken.rs".to_string(),
            "video.ts".to_string(),
            "good.rs".to_string(),
        ];
        let outcome = read_files(
            &root,
            &files,
            &empty_ignores(&root),
            SourceOrigin::Worktree,
            |file, _, _| vec![file.to_string()],
        )
        .unwrap();

        assert_eq!(outcome.findings, vec!["good.rs".to_string()]);
        assert_eq!(outcome.broken_encoding, vec!["broken.rs".to_string()]);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rewrite_skips_files_without_changes() {
        let root = std::env::temp_dir().join(format!("goh-check-unwritten-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("good.rs"), "// NOTE: keep\n").unwrap();

        let files = vec!["good.rs".to_string()];
        let outcome = rewrite_files::<String>(&root, &files, &empty_ignores(&root), |_, _, _| {
            (None, Vec::new())
        })
        .unwrap();

        assert_eq!(outcome.rewritten_files, 0);
        assert_eq!(
            std::fs::read_to_string(root.join("good.rs")).unwrap(),
            "// NOTE: keep\n"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rewrite_counts_written_files() {
        let root = std::env::temp_dir().join(format!("goh-check-rewrite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("good.rs"), "// NOTE: keep\n").unwrap();

        let files = vec!["good.rs".to_string()];
        let outcome = rewrite_files::<String>(&root, &files, &empty_ignores(&root), |_, _, _| {
            (Some("// NOTE: changed\n".to_string()), Vec::new())
        })
        .unwrap();

        assert_eq!(outcome.rewritten_files, 1);
        assert_eq!(
            std::fs::read_to_string(root.join("good.rs")).unwrap(),
            "// NOTE: changed\n"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_worktree_file_is_silent() {
        let root = std::env::temp_dir().join(format!("goh-check-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let files = vec!["missing.rs".to_string()];
        let outcome = read_files::<String>(
            &root,
            &files,
            &empty_ignores(&root),
            SourceOrigin::Worktree,
            |_, _, _| Vec::new(),
        )
        .unwrap();
        assert_eq!(outcome.findings, Vec::<String>::new());
        assert_eq!(outcome.broken_encoding, Vec::<String>::new());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn worktree_read_error_is_not_silent() {
        let root = std::env::temp_dir().join(format!("goh-check-access-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("dir.rs")).unwrap();

        let Err(err) = read_worktree_source(&root, "dir.rs") else {
            panic!("directory must not be read as a file");
        };
        let text = err.to_string();
        assert!(matches!(err, Error::Access { .. }), "{text}");
        assert!(text.contains("dir.rs"), "{text}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_read_error_is_not_silent() {
        let root = std::env::temp_dir().join(format!("goh-check-staged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        git_util::git(&root, &["init", "-q"]).unwrap();
        std::fs::write(root.join("a.rs"), "// NOTE: keep\n").unwrap();
        git_util::git(&root, &["add", "a.rs"]).unwrap();
        std::fs::write(root.join(".git").join("index"), b"corrupt").unwrap();

        let files = vec!["a.rs".to_string()];
        let err = read_files::<String>(
            &root,
            &files,
            &empty_ignores(&root),
            SourceOrigin::Index,
            |_, _, _| Vec::new(),
        )
        .unwrap_err();
        let text = err.to_string();
        assert!(text.contains("git show :a.rs"), "{text}");

        let _ = std::fs::remove_dir_all(&root);
    }
}
