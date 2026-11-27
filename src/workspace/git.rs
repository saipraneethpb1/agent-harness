use std::path::Path;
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
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(cwd)
        .output()
        .await;

    let Ok(branch_out) = branch_out else {
        return GitSnapshot::default();
    };
    if !branch_out.status.success() {
        return GitSnapshot::default();
    }

    let branch = String::from_utf8_lossy(&branch_out.stdout)
        .trim()
        .to_string();

    let status_out = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(cwd)
        .output()
        .await
        .ok();

    let mut status_map = Vec::new();
    if let Some(out) = status_out
        && out.status.success()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if line.len() >= 4 {
                let code = line[..2].trim().to_string();
                let path = line[3..].trim().to_string();
                status_map.push((path, code));
            }
        }
    }

    let diff_out = Command::new("git")
        .args(["diff", "HEAD", "--no-color"])
        .current_dir(cwd)
        .output()
        .await
        .ok();

    let raw_diff = match diff_out {
        Some(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).to_string(),
        _ => Command::new("git")
            .args(["diff", "--no-color"])
            .current_dir(cwd)
            .output()
            .await
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default(),
    };

    let mut parsed = parse_unified_diff(&raw_diff);

    for (path, code) in status_map {
        if let Some(existing) = parsed.iter_mut().find(|f| f.path == path) {
            existing.status = code;
        } else {
            let mut patch = String::new();
            let mut additions = 0;
            if code == "??" {
                let full = cwd.join(&path);
                if let Ok(content) = tokio::fs::read_to_string(&full).await {
                    patch.push_str(&format!("--- /dev/null\n+++ b/{path}\n"));
                    for line in content.lines().take(200) {
                        patch.push('+');
                        patch.push_str(line);
                        patch.push('\n');
                        additions += 1;
                    }
                }
            }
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

pub fn parse_unified_diff(diff: &str) -> Vec<FileDiff> {
    let mut files = Vec::new();
    let mut current: Option<FileDiff> = None;

    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(f) = current.take() {
                files.push(f);
            }
            let path = rest
                .split_whitespace()
                .nth(1)
                .map(|p| p.trim_start_matches("b/").to_string())
                .unwrap_or_else(|| rest.to_string());
            current = Some(FileDiff {
                path,
                status: "M".to_string(),
                additions: 0,
                deletions: 0,
                patch: format!("{line}\n"),
            });
        } else if let Some(ref mut f) = current {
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
        files.push(f);
    }

    files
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
}
