use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct WorktreeInfo {
    pub path: PathBuf,
    pub branch: Option<String>,
    pub head: Option<String>,
}

pub async fn repo_root(cwd: &Path) -> Result<PathBuf> {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(cwd)
        .output()
        .await
        .context("failed to invoke git")?;
    if !out.status.success() {
        bail!("not inside a git repository");
    }
    Ok(PathBuf::from(
        String::from_utf8_lossy(&out.stdout).trim().to_string(),
    ))
}

async fn ensure_worktree_excluded(root: &Path) -> Result<()> {
    let out = Command::new("git")
        .args(["rev-parse", "--git-path", "info/exclude"])
        .current_dir(root)
        .output()
        .await
        .context("failed to locate git exclude file")?;
    if !out.status.success() {
        bail!("failed to locate git exclude file");
    }
    let configured = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let configured = PathBuf::from(configured);
    let exclude = if configured.is_absolute() {
        configured
    } else {
        root.join(configured)
    };
    if let Some(parent) = exclude.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let existing = tokio::fs::read_to_string(&exclude)
        .await
        .unwrap_or_default();
    if existing.lines().any(|line| line.trim() == ".opgyre/") {
        return Ok(());
    }
    let separator = if existing.is_empty() || existing.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    tokio::fs::write(&exclude, format!("{existing}{separator}.opgyre/\n")).await?;
    Ok(())
}

pub async fn create_worktree(cwd: &Path, name: &str) -> Result<WorktreeInfo> {
    let clean_name: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if clean_name.is_empty() {
        bail!("worktree name cannot be empty");
    }

    let root = repo_root(cwd).await?;
    ensure_worktree_excluded(&root).await?;
    let wt_dir = root.join(".opgyre").join("worktrees").join(&clean_name);
    if let Some(parent) = wt_dir.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let branch = format!("opgyre/{clean_name}");
    let out = Command::new("git")
        .args(["worktree", "add", "-b", &branch, &wt_dir.to_string_lossy()])
        .current_dir(&root)
        .output()
        .await
        .context("failed to run git worktree add")?;

    if !out.status.success() {
        let out2 = Command::new("git")
            .args(["worktree", "add", &wt_dir.to_string_lossy(), &branch])
            .current_dir(&root)
            .output()
            .await
            .context("failed to attach existing worktree branch")?;
        if !out2.status.success() {
            let create_error = String::from_utf8_lossy(&out.stderr);
            let attach_error = String::from_utf8_lossy(&out2.stderr);
            bail!(
                "git worktree add failed: {}; attaching the existing branch also failed: {}",
                create_error.trim(),
                attach_error.trim()
            );
        }
    }

    Ok(WorktreeInfo {
        path: wt_dir,
        branch: Some(branch),
        head: None,
    })
}

pub async fn list_worktrees(cwd: &Path) -> Result<Vec<WorktreeInfo>> {
    let out = Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(cwd)
        .output()
        .await
        .context("failed to run git worktree list")?;

    if !out.status.success() {
        bail!("git worktree list failed");
    }

    let mut list = Vec::new();
    let mut cur_path: Option<PathBuf> = None;
    let mut cur_head: Option<String> = None;
    let mut cur_branch: Option<String> = None;

    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(p) = line.strip_prefix("worktree ") {
            if let Some(path) = cur_path.take() {
                list.push(WorktreeInfo {
                    path,
                    branch: cur_branch.take(),
                    head: cur_head.take(),
                });
            }
            cur_path = Some(PathBuf::from(p.trim()));
        } else if let Some(h) = line.strip_prefix("HEAD ") {
            cur_head = Some(h.trim().to_string());
        } else if let Some(b) = line.strip_prefix("branch ") {
            cur_branch = Some(b.trim().trim_start_matches("refs/heads/").to_string());
        }
    }

    if let Some(path) = cur_path {
        list.push(WorktreeInfo {
            path,
            branch: cur_branch,
            head: cur_head,
        });
    }

    Ok(list)
}

pub async fn remove_worktree(cwd: &Path, name_or_path: &str) -> Result<()> {
    let root = repo_root(cwd).await?;
    let supplied = Path::new(name_or_path);
    let target = if supplied.is_absolute() || supplied.components().count() > 1 {
        if supplied.is_absolute() {
            supplied.to_path_buf()
        } else {
            cwd.join(supplied)
        }
    } else {
        root.join(".opgyre").join("worktrees").join(supplied)
    };

    let out = Command::new("git")
        .args(["worktree", "remove", "--force", &target.to_string_lossy()])
        .current_dir(&root)
        .output()
        .await
        .context("failed to remove worktree")?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        bail!("git worktree remove failed: {}", err.trim());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as StdCommand;
    use tempfile::tempdir;

    #[tokio::test]
    async fn worktree_create_list_remove_lifecycle() {
        let dir = tempdir().unwrap();
        let p = dir.path();

        StdCommand::new("git")
            .args(["init", "-b", "main"])
            .current_dir(p)
            .output()
            .unwrap();
        StdCommand::new("git")
            .args(["config", "user.email", "test@example.com"])
            .current_dir(p)
            .output()
            .unwrap();
        StdCommand::new("git")
            .args(["config", "user.name", "Test"])
            .current_dir(p)
            .output()
            .unwrap();
        std::fs::write(p.join("README"), "hello\n").unwrap();
        StdCommand::new("git")
            .args(["add", "."])
            .current_dir(p)
            .output()
            .unwrap();
        StdCommand::new("git")
            .args(["commit", "-m", "init"])
            .current_dir(p)
            .output()
            .unwrap();

        let wt = create_worktree(p, "feat-test").await.unwrap();
        assert!(wt.path.exists());
        assert_eq!(wt.branch.as_deref(), Some("opgyre/feat-test"));

        let list = list_worktrees(p).await.unwrap();
        assert!(list.len() >= 2);
        let exclude = std::fs::read_to_string(p.join(".git/info/exclude")).unwrap();
        assert!(exclude.lines().any(|line| line == ".opgyre/"));

        remove_worktree(p, ".opgyre/worktrees/feat-test")
            .await
            .unwrap();
        assert!(!wt.path.exists());

        let reattached = create_worktree(p, "feat-test").await.unwrap();
        assert!(reattached.path.exists());
        remove_worktree(p, "feat-test").await.unwrap();
    }
}
