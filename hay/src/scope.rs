use std::path::{Path, PathBuf};

/// Registration verifies an explicit Git working tree; it does not create an OS sandbox.
pub(crate) fn repository(root: &Path) -> Result<PathBuf, String> {
    let root = root
        .canonicalize()
        .map_err(|e| format!("repository root: {e}"))?;
    if !root.is_dir() {
        return Err("repository root must be a directory".into());
    }
    if is_standard_git_worktree(&root) {
        return Ok(root);
    }
    let git = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .map_err(|e| e.to_string())?;
    if !git.status.success() || git.stdout != b"true\n" {
        return Err("an explicit Git working-tree root is required".into());
    }
    Ok(root)
}

fn is_standard_git_worktree(root: &Path) -> bool {
    if std::env::var_os("GIT_DIR").is_some() || std::env::var_os("GIT_WORK_TREE").is_some() {
        return false;
    }
    let git_dir = root.join(".git");
    if !std::fs::symlink_metadata(&git_dir).is_ok_and(|meta| meta.is_dir()) {
        return false;
    }
    if !std::fs::symlink_metadata(git_dir.join("HEAD")).is_ok_and(|meta| meta.is_file()) {
        return false;
    }
    let Ok(config) = std::fs::read_to_string(git_dir.join("config")) else {
        return false;
    };
    core_section_is_non_bare(&config)
}

fn core_section_is_non_bare(config: &str) -> bool {
    let mut in_core = false;
    let mut saw_bare_false = false;
    for raw in config.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(header) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            in_core = header.trim().eq_ignore_ascii_case("core");
            continue;
        }
        if !in_core {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.split(['#', ';']).next().unwrap_or("").trim();
        if key.eq_ignore_ascii_case("worktree") {
            return false;
        }
        if key.eq_ignore_ascii_case("bare") {
            if value.eq_ignore_ascii_case("false") {
                saw_bare_false = true;
            } else {
                return false;
            }
        }
    }
    saw_bare_false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_standard_repo_and_rejects_non_git_or_bare() {
        let repo = tempfile::tempdir().unwrap();
        let git_dir = repo.path().join(".git");
        std::fs::create_dir_all(git_dir.join("objects")).unwrap();
        std::fs::create_dir_all(git_dir.join("refs")).unwrap();
        std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(git_dir.join("config"), "[core]\n\tbare = false\n").unwrap();
        assert!(is_standard_git_worktree(repo.path()));
        assert_eq!(
            repository(repo.path()).unwrap(),
            repo.path().canonicalize().unwrap()
        );

        let sub = repo.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        assert!(!is_standard_git_worktree(&sub));
        assert_eq!(repository(&sub).unwrap(), sub.canonicalize().unwrap());

        let bare_cfg = tempfile::tempdir().unwrap();
        let bare_git = bare_cfg.path().join(".git");
        std::fs::create_dir_all(&bare_git).unwrap();
        std::fs::write(bare_git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(bare_git.join("config"), "[core]\n\tbare = true\n").unwrap();
        assert!(!is_standard_git_worktree(bare_cfg.path()));
        assert!(repository(bare_cfg.path()).is_err());

        let bare_repo = tempfile::tempdir().unwrap();
        let status = std::process::Command::new("git")
            .args(["init", "--bare", "-q"])
            .arg(bare_repo.path())
            .status()
            .unwrap();
        assert!(status.success());
        assert!(!is_standard_git_worktree(bare_repo.path()));
        assert!(repository(bare_repo.path()).is_err());

        let plain = tempfile::tempdir().unwrap();
        assert!(!is_standard_git_worktree(plain.path()));
        assert!(repository(plain.path()).is_err());
    }
}
