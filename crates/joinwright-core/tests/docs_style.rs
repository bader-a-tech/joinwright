use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root exists")
}

fn markdown_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("docs directory is readable") {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            markdown_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            out.push(path);
        }
    }
}

#[test]
fn docs_contain_no_em_or_en_dashes() {
    let root = repo_root();
    let mut files = vec![root.join("README.md")];
    markdown_files(&root.join("docs"), &mut files);

    let mut offenders = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).expect("markdown is UTF-8");
        for (index, line) in text.lines().enumerate() {
            if line.contains('\u{2013}') || line.contains('\u{2014}') {
                offenders.push(format!("{}:{}", file.display(), index + 1));
            }
        }
    }
    assert!(offenders.is_empty(), "em or en dashes found:\n{}", offenders.join("\n"));
}
