use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root exists")
}

/// Collects Markdown files under `dir`, skipping symlinks so a link cycle can't recurse forever.
fn markdown_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read directory {}: {e}", dir.display()));
    for entry in entries {
        let entry =
            entry.unwrap_or_else(|e| panic!("cannot read an entry in {}: {e}", dir.display()));
        let path = entry.path();
        let file_type = entry
            .file_type()
            .unwrap_or_else(|e| panic!("cannot read the type of {}: {e}", path.display()));
        if file_type.is_symlink() {
            continue;
        } else if file_type.is_dir() {
            markdown_files(&path, out);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            out.push(path);
        }
    }
}

#[test]
fn docs_contain_no_em_or_en_dashes() {
    let root = repo_root();
    let readme = root.join("README.md");
    assert!(
        readme.is_file(),
        "README.md is missing at {}",
        readme.display()
    );
    let mut files = vec![readme];
    markdown_files(&root.join("docs"), &mut files);
    files.sort();

    let mut offenders = Vec::new();
    for file in &files {
        let text = fs::read_to_string(file)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", file.display()));
        let shown = file.strip_prefix(&root).unwrap_or(file);
        for (index, line) in text.lines().enumerate() {
            if line.contains('\u{2013}') || line.contains('\u{2014}') {
                offenders.push(format!(
                    "{}:{}: {}",
                    shown.display(),
                    index + 1,
                    line.trim()
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "em or en dashes found:\n{}",
        offenders.join("\n")
    );
}
