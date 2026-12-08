use std::path::Path;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct FileDiff {
    pub path: String,
    pub status: String,
    pub additions: usize,
    pub deletions: usize,
    pub patch: String,
}

#[derive(Debug, Clone, Default)]
pub struct GitSnapshot {
    pub is_repo: bool,
    pub branch: Option<String>,
    pub files: Vec<FileDiff>,
    pub raw_diff: String,
}

pub async fn collect_git_snapshot(cwd: &Path) -> GitSnapshot {
    let branch_out = Command::new("git")
        .args(["symbolic-ref", "--short", "-q", "HEAD"])
        .current_dir(cwd)
        .output()
        .await;

    let branch = match branch_out {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        _ => match Command::new("git")
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .current_dir(cwd)
            .output()
            .await
        {
            Ok(out) if out.status.success() => {
                String::from_utf8_lossy(&out.stdout).trim().to_string()
            }
            _ => return GitSnapshot::default(),
        },
    };

    let status_future = Command::new("git")
        .args(["status", "--porcelain", "-z", "--untracked-files=all"])
        .current_dir(cwd)
        .output();
    let diff_future = Command::new("git")
        .args(["diff", "HEAD", "--no-color", "--"])
        .current_dir(cwd)
        .output();
    let (status_out, diff_out) = tokio::join!(status_future, diff_future);

    let status_map = status_out
        .ok()
        .filter(|out| out.status.success())
        .map(|out| parse_porcelain_status(&out.stdout))
        .unwrap_or_default();

    let mut raw_diff = match diff_out {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).to_string(),
        _ => {
            let staged_future = Command::new("git")
                .args(["diff", "--cached", "--no-color", "--"])
                .current_dir(cwd)
                .output();
            let unstaged_future = Command::new("git")
                .args(["diff", "--no-color", "--"])
                .current_dir(cwd)
                .output();
            let (staged, unstaged) = tokio::join!(staged_future, unstaged_future);
            [staged, unstaged]
                .into_iter()
                .flatten()
                .filter(|out| out.status.success())
                .map(|out| String::from_utf8_lossy(&out.stdout).to_string())
                .collect()
        }
    };

    let mut parsed = parse_unified_diff(&raw_diff);

    for (path, code) in status_map {
        if let Some(existing) = parsed.iter_mut().find(|f| f.path == path) {
            existing.status = code;
        } else {
            let (patch, additions) = if code == "??" {
                let patch = read_untracked_patch(cwd, &path).await;
                let additions = patch
                    .lines()
                    .filter(|line| line.starts_with('+') && !line.starts_with("+++"))
                    .count();
                if !patch.is_empty() {
                    raw_diff.push_str(&patch);
                }
                (patch, additions)
            } else {
                (String::new(), 0)
            };
            parsed.push(FileDiff {
                path,
                status: code,
                additions,
                deletions: 0,
                patch,
            });
        }
    }

    GitSnapshot {
        is_repo: true,
        branch: Some(branch),
        files: parsed,
        raw_diff,
    }
}

fn parse_porcelain_status(raw: &[u8]) -> Vec<(String, String)> {
    let mut entries = raw
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty());
    let mut statuses = Vec::new();
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        let code = String::from_utf8_lossy(&entry[..2]).trim().to_string();
        let path = String::from_utf8_lossy(&entry[3..]).to_string();
        if code.contains('R') || code.contains('C') {
            entries.next();
        }
        statuses.push((path, code));
    }
    statuses
}

async fn read_untracked_patch(cwd: &Path, path: &str) -> String {
    const MAX_LINES: usize = 200;
    const MAX_BYTES: usize = 64 * 1024;

    let Ok(file) = tokio::fs::File::open(cwd.join(path)).await else {
        return String::new();
    };
    let mut lines = BufReader::new(file).lines();
    let mut patch = format!("--- /dev/null\n+++ b/{path}\n");
    for _ in 0..MAX_LINES {
        if patch.len() >= MAX_BYTES {
            break;
        }
        let Ok(Some(mut line)) = lines.next_line().await else {
            break;
        };
        let remaining = MAX_BYTES.saturating_sub(patch.len() + 2);
        if line.len() > remaining {
            let mut boundary = remaining;
            while !line.is_char_boundary(boundary) {
                boundary -= 1;
            }
            line.truncate(boundary);
        }
        patch.push('+');
        patch.push_str(&line);
        patch.push('\n');
    }
    patch
}

fn parse_diff_header_path(header: &str) -> String {
    if let Some((_, path)) = header.rsplit_once(" b/") {
        return clean_diff_path(path);
    }
    if let Some((_, path)) = header.rsplit_once("\" \"") {
        return clean_diff_path(path);
    }
    header.to_string()
}

fn clean_diff_path(path: &str) -> String {
    let path = path.trim();
    let decoded = if path.starts_with('"') && path.ends_with('"') && path.len() >= 2 {
        unquote_git_path(&path[1..path.len() - 1])
    } else {
        path.to_string()
    };
    decoded
        .strip_prefix("b/")
        .or_else(|| decoded.strip_prefix("a/"))
        .unwrap_or(&decoded)
        .to_string()
}

fn unquote_git_path(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'\\' {
            decoded.push(bytes[index]);
            index += 1;
            continue;
        }
        index += 1;
        let Some(&escaped) = bytes.get(index) else {
            break;
        };
        match escaped {
            b'0'..=b'7' => {
                let mut value = 0u8;
                let mut digits = 0;
                while digits < 3 {
                    let Some(&digit @ b'0'..=b'7') = bytes.get(index) else {
                        break;
                    };
                    value = value.saturating_mul(8).saturating_add(digit - b'0');
                    index += 1;
                    digits += 1;
                }
                decoded.push(value);
                continue;
            }
            b'a' => decoded.push(7),
            b'b' => decoded.push(8),
            b't' => decoded.push(b'\t'),
            b'n' => decoded.push(b'\n'),
            b'v' => decoded.push(11),
            b'f' => decoded.push(12),
            b'r' => decoded.push(b'\r'),
            other => decoded.push(other),
        }
        index += 1;
    }
    String::from_utf8_lossy(&decoded).to_string()
}

pub fn parse_unified_diff(diff: &str) -> Vec<FileDiff> {
    let mut files = Vec::new();
    let mut current: Option<FileDiff> = None;

    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(f) = current.take() {
                push_file_diff(&mut files, f);
            }
            let path = parse_diff_header_path(rest);
            current = Some(FileDiff {
                path,
                status: "M".to_string(),
                additions: 0,
                deletions: 0,
                patch: format!("{line}\n"),
            });
        } else if let Some(ref mut f) = current {
            if let Some(path) = line.strip_prefix("--- a/") {
                f.path = clean_diff_path(path);
            } else if line.starts_with("--- \"a/") {
                f.path = clean_diff_path(line.trim_start_matches("--- "));
            } else if let Some(path) = line.strip_prefix("+++ ")
                && path != "/dev/null"
            {
                f.path = clean_diff_path(path);
            }
            if line.starts_with('+') && !line.starts_with("+++") {
                f.additions += 1;
            } else if line.starts_with('-') && !line.starts_with("---") {
                f.deletions += 1;
            }
            f.patch.push_str(line);
            f.patch.push('\n');
        }
    }

    if let Some(f) = current {
        push_file_diff(&mut files, f);
    }

    files
}

fn push_file_diff(files: &mut Vec<FileDiff>, file: FileDiff) {
    if let Some(existing) = files.iter_mut().find(|existing| existing.path == file.path) {
        existing.additions += file.additions;
        existing.deletions += file.deletions;
        existing.patch.push_str(&file.patch);
    } else {
        files.push(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multi_file_unified_diff() {
        let sample = "\
diff --git a/src/main.rs b/src/main.rs
index 111..222 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,2 +1,3 @@
 fn main() {
-    println!(\"old\");
+    println!(\"new\");
+    println!(\"extra\");
 }
diff --git a/Cargo.toml b/Cargo.toml
--- a/Cargo.toml
+++ b/Cargo.toml
@@ -1 +1 @@
-version = \"0.1.0\"
+version = \"0.2.0\"
";
        let files = parse_unified_diff(sample);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].path, "src/main.rs");
        assert_eq!(files[0].additions, 2);
        assert_eq!(files[0].deletions, 1);
        assert_eq!(files[1].path, "Cargo.toml");
        assert_eq!(files[1].additions, 1);
        assert_eq!(files[1].deletions, 1);
    }

    #[test]
    fn parses_paths_with_spaces_and_nul_separated_renames() {
        let diff = "diff --git a/dir/old name.txt b/dir/new name.txt\n--- a/dir/old name.txt\n+++ b/dir/new name.txt\n@@ -1 +1 @@\n-old\n+new\n";
        let files = parse_unified_diff(diff);
        assert_eq!(files[0].path, "dir/new name.txt");

        let statuses =
            parse_porcelain_status(b"R  dir/new name.txt\0dir/old name.txt\0?? other file.txt\0");
        assert_eq!(
            statuses,
            vec![
                ("dir/new name.txt".into(), "R".into()),
                ("other file.txt".into(), "??".into()),
            ]
        );
    }

    #[test]
    fn decodes_git_quoted_paths_and_merges_split_patches() {
        let diff = "diff --git \"a/caf\\303\\251.txt\" \"b/caf\\303\\251.txt\"\n--- \"a/caf\\303\\251.txt\"\n+++ \"b/caf\\303\\251.txt\"\n@@ -1 +1 @@\n-old\n+new\ndiff --git a/café.txt b/café.txt\n--- a/café.txt\n+++ b/café.txt\n@@ -2 +2 @@\n-second old\n+second new\n";
        let files = parse_unified_diff(diff);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "café.txt");
        assert_eq!(files[0].additions, 2);
        assert_eq!(files[0].deletions, 2);
    }

    #[tokio::test]
    async fn snapshots_unborn_repositories_and_untracked_files() {
        let dir = tempfile::tempdir().unwrap();
        let initialized = std::process::Command::new("git")
            .args(["init", "-b", "main"])
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(initialized.status.success());
        std::fs::write(dir.path().join("new file.txt"), "hello\n").unwrap();

        let snapshot = collect_git_snapshot(dir.path()).await;
        assert!(snapshot.is_repo);
        assert_eq!(snapshot.branch.as_deref(), Some("main"));
        assert_eq!(snapshot.files.len(), 1);
        assert_eq!(snapshot.files[0].path, "new file.txt");
        assert_eq!(snapshot.files[0].additions, 1);
        assert!(snapshot.raw_diff.contains("+hello"));
    }
}
