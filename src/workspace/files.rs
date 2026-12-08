use ignore::WalkBuilder;
use std::path::Path;

pub fn list_workspace_files(root: &Path, max_files: usize) -> Vec<String> {
    if max_files == 0 {
        return Vec::new();
    }
    let mut files = Vec::new();
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .filter_entry(|e| e.file_name() != ".git" && e.file_name() != ".opgyre")
        .build();

    for entry in walker.flatten() {
        if entry.file_type().is_some_and(|ft| ft.is_file())
            && let Ok(rel) = entry.path().strip_prefix(root)
        {
            files.push(rel.to_string_lossy().to_string());
            if files.len() >= max_files {
                break;
            }
        }
    }

    files.sort();
    files
}

pub fn fuzzy_match_files(files: &[String], query: &str, limit: usize) -> Vec<String> {
    if query.is_empty() {
        return files.iter().take(limit).cloned().collect();
    }

    let q_lower = query.to_ascii_lowercase();
    let mut scored: Vec<(i32, &String)> = files
        .iter()
        .filter_map(|f| fuzzy_score(f, &q_lower).map(|s| (s, f)))
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.len().cmp(&b.1.len())));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, f)| f.clone())
        .collect()
}

fn fuzzy_score(candidate: &str, query_lower: &str) -> Option<i32> {
    let cand_lower = candidate.to_ascii_lowercase();
    if let Some(pos) = cand_lower.find(query_lower) {
        let bonus = if pos == 0 {
            100
        } else if cand_lower.as_bytes().get(pos.saturating_sub(1)) == Some(&b'/') {
            80
        } else {
            40
        };
        return Some(bonus - (pos as i32));
    }

    let mut score = 0i32;
    let mut last_idx = 0usize;
    let cand_bytes = cand_lower.as_bytes();
    for qb in query_lower.bytes() {
        let mut found = None;
        for (i, &cb) in cand_bytes.iter().enumerate().skip(last_idx) {
            if cb == qb {
                found = Some(i);
                break;
            }
        }
        let idx = found?;
        if idx == last_idx {
            score += 10;
        } else {
            score += 2;
        }
        if idx == 0 || cand_bytes.get(idx - 1) == Some(&b'/') {
            score += 12;
        }
        last_idx = idx + 1;
    }

    Some(score - (candidate.len() as i32 / 4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_ranks_exact_and_basename_first() {
        let files = vec![
            "src/core/session.rs".to_string(),
            "src/main.rs".to_string(),
            "src/adapters/claude.rs".to_string(),
            "Cargo.toml".to_string(),
        ];
        let matches = fuzzy_match_files(&files, "main", 5);
        assert_eq!(matches[0], "src/main.rs");

        let subseq = fuzzy_match_files(&files, "scl", 5);
        assert!(subseq.contains(&"src/adapters/claude.rs".to_string()));
    }
}
