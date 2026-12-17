use std::collections::BTreeSet;
use std::path::Path;

use crate::{
    common::{self, AppPaths},
    error::AppError,
    git_util,
    ignore::Ignores,
    syntax::Language,
    walk,
};

/// NOTE: every check loads the same ignore sources (gitignore, global and
/// project .gohignore), so all of them skip the same files.
pub(crate) fn goh_ignores(root: &Path, app: &AppPaths) -> Ignores {
    let global = app.dir().join(common::IGNORE_FILE);
    Ignores::load(root, &global)
}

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
pub(crate) fn read_index_source(root: &Path, file: &str) -> Result<Source, AppError> {
    Ok(classify(git_util::read_staged_bytes(root, file)?))
}

// NOTE: a file can vanish between listing and reading; only NotFound is a
// normal skip, any other IO error must fail the check.
pub(crate) fn read_worktree_source(root: &Path, file: &str) -> Result<Option<Source>, AppError> {
    let path = root.join(file);
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(classify(bytes))),
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(AppError::Access { path, source }),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScanMode {
    Index,
    Worktree,
    Rewrite,
}

#[derive(Debug)]
pub(crate) struct ScanOutcome<T> {
    pub(crate) findings: Vec<T>,
    pub(crate) broken_encoding: Vec<String>,
    pub(crate) rewritten_files: usize,
}

/// NOTE: the shared per-file loop skips ignored paths and reads the source;
/// the caller makes findings and rewrites. Broken encoding comes back by path,
/// so the caller decides how it fails.
pub(crate) fn scan_files<T>(
    root: &Path,
    files: &[String],
    ignores: &Ignores,
    mode: ScanMode,
    mut check: impl FnMut(&str, Language, &str) -> (Option<String>, Vec<T>),
) -> Result<ScanOutcome<T>, AppError> {
    let origin = match mode {
        ScanMode::Index => git_util::SourceOrigin::Index,
        ScanMode::Worktree | ScanMode::Rewrite => git_util::SourceOrigin::Worktree,
    };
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
        let source = match origin {
            git_util::SourceOrigin::Index => read_index_source(root, file)?,
            git_util::SourceOrigin::Worktree => match read_worktree_source(root, file)? {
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

        let (output, mut found) = check(file, language, &source);
        findings.append(&mut found);

        if let Some(output) = output
            && mode == ScanMode::Rewrite
        {
            std::fs::write(&path, output)?;
            rewritten_files += 1;
        }
    }

    Ok(ScanOutcome {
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
        let outcome = scan_files(
            &root,
            &files,
            &empty_ignores(&root),
            ScanMode::Worktree,
            |file, _, _| (None, vec![file.to_string()]),
        )
        .unwrap();

        assert_eq!(outcome.findings, vec!["good.rs".to_string()]);
        assert_eq!(outcome.broken_encoding, vec!["broken.rs".to_string()]);
        assert_eq!(outcome.rewritten_files, 0);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_does_not_count_unwritten_changes() {
        let root = std::env::temp_dir().join(format!("goh-check-unwritten-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("good.rs"), "// NOTE: keep\n").unwrap();

        let files = vec!["good.rs".to_string()];
        let outcome = scan_files::<String>(
            &root,
            &files,
            &empty_ignores(&root),
            ScanMode::Worktree,
            |_, _, _| (Some("// NOTE: changed\n".to_string()), Vec::new()),
        )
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
        let outcome = scan_files::<String>(
            &root,
            &files,
            &empty_ignores(&root),
            ScanMode::Rewrite,
            |_, _, _| (Some("// NOTE: changed\n".to_string()), Vec::new()),
        )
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
        let outcome = scan_files::<String>(
            &root,
            &files,
            &empty_ignores(&root),
            ScanMode::Worktree,
            |_, _, _| (None, Vec::new()),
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
        assert!(matches!(err, AppError::Access { .. }), "{text}");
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
        let err = scan_files::<String>(
            &root,
            &files,
            &empty_ignores(&root),
            ScanMode::Index,
            |_, _, _| (None, Vec::new()),
        )
        .unwrap_err();
        let text = err.to_string();
        assert!(text.contains("git show :a.rs"), "{text}");

        let _ = std::fs::remove_dir_all(&root);
    }
}
