//! Git-backed Skill discovery, installation, and update for the central repository.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::paths::Paths;
use crate::skills::{
    Skill, SkillsStore, central_repo_path, copy_dir, has_valid_skill_md, read_skill_description,
    remove_path, upsert,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedGitSource {
    pub clone_url: String,
    pub source_url: String,
    pub branch: Option<String>,
    pub subpath: Option<String>,
    pub repo_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepoSkillCandidate {
    pub name: String,
    /// Empty string for root `SKILL.md`, otherwise POSIX relative path (e.g. `skills/lark-suite`).
    pub subpath: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ClonedGitSkillRepo {
    pub temp_dir: PathBuf,
    pub source_url: String,
    pub branch: Option<String>,
    pub requested_subpath: Option<String>,
    pub candidates: Vec<GitRepoSkillCandidate>,
}

fn validate_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("git@")) {
        return Err("Git source must use http(s) or git@ URL".into());
    }
    if url.contains('\n') || url.contains('\r') {
        return Err("invalid Git source".into());
    }
    Ok(())
}

fn sanitize_skill_name(raw: &str) -> String {
    raw.trim()
        .trim_end_matches(".git")
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn name_from_url(url: &str) -> String {
    let base = url
        .trim()
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or("skill");
    sanitize_skill_name(base)
}

fn normalize_relative_subpath(raw: &str) -> Result<Option<String>, String> {
    let cleaned = raw.trim().replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in cleaned.split('/') {
        let seg = seg.trim();
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err("非法的仓库子路径（不允许包含 ..）".into());
        }
        parts.push(seg);
    }
    if parts
        .last()
        .is_some_and(|last| last.eq_ignore_ascii_case("SKILL.md"))
    {
        parts.pop();
    }
    if parts.is_empty() {
        Ok(None)
    } else {
        Ok(Some(parts.join("/")))
    }
}

/// Parse Git repository URLs, including web tree/blob subdirectory links such as
/// `https://github.com/OiAnthony/lark-suite/tree/master/skills/lark-suite`.
pub fn parse_git_source(raw_url: &str) -> Result<ParsedGitSource, String> {
    validate_url(raw_url)?;
    let trimmed = raw_url.trim();
    if trimmed
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .split(['/', '\\'])
        .any(|seg| seg == "..")
    {
        return Err("非法的仓库子路径（不允许包含 ..）".into());
    }

    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let parsed = url::Url::parse(trimmed).map_err(|e| format!("Git URL 解析失败: {e}"))?;
        let scheme = parsed.scheme();
        if let Some(host) = parsed.host_str() {
            let port_suffix = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
            let segments: Vec<&str> = parsed
                .path()
                .split('/')
                .filter(|s| !s.is_empty())
                .collect();
            if segments.len() >= 2 {
                let owner = segments[0];
                let repo_raw = segments[1];
                let repo_clean = repo_raw.strip_suffix(".git").unwrap_or(repo_raw);
                let repo_name = sanitize_skill_name(repo_clean);
                let rest = &segments[2..];

                // Support GitHub/Gitee `/<owner>/<repo>/(tree|blob)/<branch>/<subpath...>`
                // and GitLab `/<owner>/<repo>/-/(tree|blob)/<branch>/<subpath...>`.
                let tree_slice = if rest.first().is_some_and(|s| *s == "tree" || *s == "blob") {
                    Some(&rest[1..])
                } else if rest.len() >= 2
                    && rest[0] == "-"
                    && (rest[1] == "tree" || rest[1] == "blob")
                {
                    Some(&rest[2..])
                } else {
                    None
                };

                if let Some(after_marker) = tree_slice {
                    if !owner.is_empty() && !repo_clean.is_empty() {
                        let branch = after_marker
                            .first()
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty())
                            .map(String::from);
                        let raw_sub = if after_marker.len() > 1 {
                            after_marker[1..].join("/")
                        } else {
                            String::new()
                        };
                        let subpath = normalize_relative_subpath(&raw_sub)?;
                        let source_url = format!("{scheme}://{host}{port_suffix}/{owner}/{repo_clean}");
                        let clone_url = format!("{source_url}.git");
                        return Ok(ParsedGitSource {
                            clone_url,
                            source_url,
                            branch,
                            subpath,
                            repo_name: if repo_name.is_empty() {
                                "skill".to_string()
                            } else {
                                repo_name
                            },
                        });
                    }
                }

                if rest.is_empty() && !owner.is_empty() && !repo_clean.is_empty() {
                    let source_url = format!("{scheme}://{host}{port_suffix}/{owner}/{repo_clean}");
                    let clone_url = if host.eq_ignore_ascii_case("github.com") {
                        format!("{source_url}.git")
                    } else {
                        trimmed.to_string()
                    };
                    return Ok(ParsedGitSource {
                        clone_url,
                        source_url,
                        branch: None,
                        subpath: None,
                        repo_name: if repo_name.is_empty() {
                            "skill".to_string()
                        } else {
                            repo_name
                        },
                    });
                }
            }
        }
    }

    let source_url = trimmed
        .trim_end_matches('/')
        .strip_suffix(".git")
        .unwrap_or(trimmed.trim_end_matches('/'))
        .to_string();
    let repo_name = name_from_url(trimmed);
    Ok(ParsedGitSource {
        clone_url: trimmed.to_string(),
        source_url,
        branch: None,
        subpath: None,
        repo_name: if repo_name.is_empty() {
            "skill".to_string()
        } else {
            repo_name
        },
    })
}

fn dir_has_skill_md(dir: &Path) -> bool {
    has_valid_skill_md(dir) || dir.join("SKILL.md").is_file() || dir.join("skill.md").is_file()
}

fn should_skip_scan_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | ".github" | "node_modules" | "target" | "dist" | "build" | "__pycache__" | ".venv" | "venv"
    )
}

fn candidate_name_for_path(subpath: &str, fallback_name: &str) -> String {
    let raw = subpath
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name);
    let cleaned = sanitize_skill_name(raw);
    if cleaned.is_empty() {
        let fallback = sanitize_skill_name(fallback_name);
        if fallback.is_empty() {
            "skill".to_string()
        } else {
            fallback
        }
    } else {
        cleaned
    }
}

fn scan_skill_dirs_recursive(
    repo_root: &Path,
    current_dir: &Path,
    depth: usize,
    fallback_name: &str,
    out: &mut Vec<GitRepoSkillCandidate>,
) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(current_dir) else {
        return;
    };
    let mut subdirs: Vec<PathBuf> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.is_dir() {
                return None;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if should_skip_scan_dir(&name) {
                return None;
            }
            Some(p)
        })
        .collect();
    subdirs.sort();

    for subdir in subdirs {
        if dir_has_skill_md(&subdir) {
            if let Ok(rel) = subdir.strip_prefix(repo_root) {
                let subpath = rel.to_string_lossy().replace('\\', "/");
                out.push(GitRepoSkillCandidate {
                    name: candidate_name_for_path(&subpath, fallback_name),
                    subpath,
                    description: read_skill_description(&subdir),
                });
            }
        } else {
            scan_skill_dirs_recursive(repo_root, &subdir, depth + 1, fallback_name, out);
        }
    }
}

fn disambiguate_candidate_names(candidates: &mut [GitRepoSkillCandidate]) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for c in candidates.iter() {
        *counts.entry(c.name.to_lowercase()).or_insert(0) += 1;
    }
    for c in candidates.iter_mut() {
        if counts.get(&c.name.to_lowercase()).copied().unwrap_or(0) > 1 && !c.subpath.is_empty() {
            let parts: Vec<&str> = c.subpath.split('/').filter(|s| !s.is_empty()).collect();
            if parts.len() >= 2 {
                let parent = sanitize_skill_name(parts[parts.len() - 2]);
                if !parent.is_empty() {
                    c.name = format!("{parent}-{}", c.name);
                }
            }
        }
    }
}

pub fn discover_skills_in_repo(
    repo_root: &Path,
    fallback_name: &str,
    requested_subpath: Option<&str>,
) -> Result<Vec<GitRepoSkillCandidate>, String> {
    if let Some(raw_sub) = requested_subpath {
        if let Some(sub) = normalize_relative_subpath(raw_sub)? {
            let mut target = repo_root.to_path_buf();
            for seg in sub.split('/') {
                target.push(seg);
            }
            if !target.exists() {
                return Err(format!("仓库中不存在指定目录: {sub}"));
            }
            if dir_has_skill_md(&target) {
                return Ok(vec![GitRepoSkillCandidate {
                    name: candidate_name_for_path(&sub, fallback_name),
                    subpath: sub,
                    description: read_skill_description(&target),
                }]);
            }
            if target.is_dir() {
                let mut found = Vec::new();
                scan_skill_dirs_recursive(repo_root, &target, 1, fallback_name, &mut found);
                if !found.is_empty() {
                    disambiguate_candidate_names(&mut found);
                    found.sort_by(|a, b| {
                        a.name
                            .to_lowercase()
                            .cmp(&b.name.to_lowercase())
                            .then_with(|| a.subpath.cmp(&b.subpath))
                    });
                    return Ok(found);
                }
            }
            return Err(format!("指定目录 {sub} 中未找到 SKILL.md"));
        }
    }

    if dir_has_skill_md(repo_root) {
        return Ok(vec![GitRepoSkillCandidate {
            name: candidate_name_for_path("", fallback_name),
            subpath: String::new(),
            description: read_skill_description(repo_root),
        }]);
    }

    let mut found = Vec::new();
    scan_skill_dirs_recursive(repo_root, repo_root, 0, fallback_name, &mut found);
    if found.is_empty() {
        return Err("仓库根目录及子目录中均未找到 SKILL.md".into());
    }

    disambiguate_candidate_names(&mut found);
    found.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.subpath.cmp(&b.subpath))
    });
    Ok(found)
}

pub fn cleanup_cloned_repo(temp_dir: &Path) {
    let is_owned_temp = temp_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.starts_with("aitoolplus-git-skill-"));
    if is_owned_temp && temp_dir.exists() {
        let _ = remove_path(temp_dir);
    }
}

fn run_git(args: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new("git");
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = cmd
        .output()
        .map_err(|error| format!("git unavailable: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// Shallow-clone a Git URL (or GitHub/GitLab/Gitee tree subpath URL) into a temporary
/// directory and discover all available Skills inside it.
pub fn clone_and_inspect(url: &str) -> Result<ClonedGitSkillRepo, String> {
    let parsed = parse_git_source(url)?;
    let temp_dir =
        std::env::temp_dir().join(format!("aitoolplus-git-skill-{}", uuid::Uuid::new_v4()));
    let temp_str = temp_dir.to_string_lossy().to_string();

    let clone_res = if let Some(ref branch) = parsed.branch {
        match run_git(&["clone", "--depth", "1", "--branch", branch, &parsed.clone_url, &temp_str]) {
            Ok(()) => Ok(()),
            Err(_) => {
                let _ = remove_path(&temp_dir);
                run_git(&["clone", "--depth", "1", &parsed.clone_url, &temp_str])
            }
        }
    } else {
        run_git(&["clone", "--depth", "1", &parsed.clone_url, &temp_str])
    };

    if let Err(err) = clone_res {
        cleanup_cloned_repo(&temp_dir);
        return Err(err);
    }

    let candidates = match discover_skills_in_repo(
        &temp_dir,
        &parsed.repo_name,
        parsed.subpath.as_deref(),
    ) {
        Ok(list) => list,
        Err(err) => {
            cleanup_cloned_repo(&temp_dir);
            return Err(err);
        }
    };

    Ok(ClonedGitSkillRepo {
        temp_dir,
        source_url: parsed.source_url,
        branch: parsed.branch,
        requested_subpath: parsed.subpath,
        candidates,
    })
}

/// Install one or more selected skill candidates from an already-cloned repository.
pub fn install_candidates_from_clone(
    store: &mut SkillsStore,
    paths: &Paths,
    cloned: &ClonedGitSkillRepo,
    selected_subpaths: &[String],
    requested_name: Option<&str>,
) -> Result<Vec<String>, String> {
    let selected_set: HashSet<&str> = selected_subpaths.iter().map(String::as_str).collect();
    let selected: Vec<&GitRepoSkillCandidate> = cloned
        .candidates
        .iter()
        .filter(|c| selected_set.contains(c.subpath.as_str()))
        .collect();

    if selected.is_empty() {
        return Err("未选择任何有效技能".into());
    }

    let repo = central_repo_path(&store.settings, paths);
    std::fs::create_dir_all(&repo).map_err(|error| error.to_string())?;

    let mut installed = Vec::with_capacity(selected.len());
    for cand in &selected {
        let install_name = if selected.len() == 1 {
            requested_name
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(String::from)
                .unwrap_or_else(|| cand.name.clone())
        } else {
            cand.name.clone()
        };
        if install_name.is_empty() {
            return Err("无法解析技能名称".into());
        }

        let src = if cand.subpath.is_empty() {
            cloned.temp_dir.clone()
        } else {
            let mut p = cloned.temp_dir.clone();
            for seg in cand.subpath.split('/').filter(|s| !s.is_empty()) {
                p.push(seg);
            }
            p
        };

        let dest = repo.join(&install_name);
        if dest.exists() {
            remove_path(&dest)?;
        }

        // Preserve `.git` when installing a root-level Git skill repo so `git pull` continues working.
        copy_dir(&src, &dest)?;

        let mut skill = Skill::new(&install_name, &install_name);
        skill.source_type = "git".into();
        skill.source_ref = Some(cloned.source_url.clone());
        skill.source_subpath = if cand.subpath.is_empty() {
            None
        } else {
            Some(cand.subpath.clone())
        };
        skill.description = read_skill_description(&dest);
        skill.status = if has_valid_skill_md(&dest) {
            "ok".into()
        } else {
            "error".into()
        };
        upsert(store, skill);
        installed.push(install_name);
    }

    Ok(installed)
}

pub fn install(
    store: &mut SkillsStore,
    paths: &Paths,
    url: &str,
    requested_name: Option<&str>,
) -> Result<String, String> {
    let cloned = clone_and_inspect(url)?;
    let chosen_subpath = requested_name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .and_then(|req| {
            cloned
                .candidates
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(req))
        })
        .or_else(|| cloned.candidates.first())
        .map(|c| c.subpath.clone());

    let res = match chosen_subpath {
        Some(subpath) => install_candidates_from_clone(
            store,
            paths,
            &cloned,
            &[subpath],
            requested_name,
        )
        .map(|mut list| list.pop().unwrap_or_default()),
        None => Err("仓库中未找到任何 SKILL.md".into()),
    };

    cleanup_cloned_repo(&cloned.temp_dir);
    res
}

pub fn update(store: &mut SkillsStore, paths: &Paths, id: &str) -> Result<(), String> {
    let skill = store
        .skills
        .iter_mut()
        .find(|skill| skill.id == id)
        .ok_or("Skill not found")?;
    if skill.source_type != "git" {
        return Err("Skill is not Git-backed".into());
    }
    let directory = central_repo_path(&store.settings, paths).join(&skill.central_path);
    let directory_string = directory.to_string_lossy().to_string();
    run_git(&["-C", &directory_string, "pull", "--ff-only", "--depth", "1"])?;
    skill.updated_at = chrono::Utc::now().timestamp_millis();
    skill.status = "ok".into();
    Ok(())
}

pub fn is_git_repository(path: &Path) -> bool {
    path.join(".git").is_dir()
}

pub fn repository_path(store: &SkillsStore, paths: &Paths, id: &str) -> Option<PathBuf> {
    let skill = store.skills.iter().find(|skill| skill.id == id)?;
    Some(central_repo_path(&store.settings, paths).join(&skill.central_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation_and_name() {
        assert!(validate_url("https://github.com/acme/my-skill.git").is_ok());
        assert!(validate_url("file:///tmp/skill").is_err());
        assert!(validate_url("https://x\n--upload-pack=bad").is_err());
        assert_eq!(
            name_from_url("https://github.com/acme/my-skill.git"),
            "my-skill"
        );
        assert_eq!(name_from_url("git@github.com:acme/x.git"), "x");
    }

    #[test]
    fn parse_git_source_handles_repo_root_and_tree_subpath() {
        let root = parse_git_source("https://github.com/OiAnthony/lark-suite").unwrap();
        assert_eq!(root.clone_url, "https://github.com/OiAnthony/lark-suite.git");
        assert_eq!(root.source_url, "https://github.com/OiAnthony/lark-suite");
        assert_eq!(root.branch, None);
        assert_eq!(root.subpath, None);
        assert_eq!(root.repo_name, "lark-suite");

        let root_git = parse_git_source("https://github.com/OiAnthony/lark-suite.git").unwrap();
        assert_eq!(root_git, root);

        let tree = parse_git_source(
            "https://github.com/OiAnthony/lark-suite/tree/master/skills/lark-suite",
        )
        .unwrap();
        assert_eq!(tree.clone_url, "https://github.com/OiAnthony/lark-suite.git");
        assert_eq!(tree.source_url, "https://github.com/OiAnthony/lark-suite");
        assert_eq!(tree.branch.as_deref(), Some("master"));
        assert_eq!(tree.subpath.as_deref(), Some("skills/lark-suite"));

        let blob = parse_git_source(
            "https://github.com/OiAnthony/lark-suite/blob/master/skills/lark-suite/SKILL.md?raw=1",
        )
        .unwrap();
        assert_eq!(blob.branch.as_deref(), Some("master"));
        assert_eq!(blob.subpath.as_deref(), Some("skills/lark-suite"));

        let ssh = parse_git_source("git@github.com:acme/x.git").unwrap();
        assert_eq!(ssh.clone_url, "git@github.com:acme/x.git");
        assert_eq!(ssh.repo_name, "x");
        assert_eq!(ssh.subpath, None);

        assert!(
            parse_git_source("https://github.com/acme/repo/tree/main/skills/../../etc/passwd")
                .is_err()
        );
        assert!(parse_git_source("file:///tmp/skill").is_err());
    }

    #[test]
    fn discover_and_install_single_and_multi_skill_repos() {
        let temp = tempfile::tempdir().unwrap();
        let paths = Paths::new(temp.path().join("home"), temp.path().join("data"));

        // 1. Single subdirectory skill repo (like OiAnthony/lark-suite)
        let repo_single = temp.path().join("repo-single");
        std::fs::create_dir_all(repo_single.join("skills/lark-suite")).unwrap();
        std::fs::write(
            repo_single.join("skills/lark-suite/SKILL.md"),
            "# Lark Suite\nFeishu integration skill.\n",
        )
        .unwrap();

        let single_cands = discover_skills_in_repo(&repo_single, "lark-suite", None).unwrap();
        assert_eq!(single_cands.len(), 1);
        assert_eq!(single_cands[0].name, "lark-suite");
        assert_eq!(single_cands[0].subpath, "skills/lark-suite");

        // 2. Multi-skill repo with both root listing & explicit subpath selection
        let repo_multi = temp.path().join("repo-multi");
        std::fs::create_dir_all(repo_multi.join("skills/alpha")).unwrap();
        std::fs::create_dir_all(repo_multi.join("skills/beta/references")).unwrap();
        std::fs::write(repo_multi.join("skills/alpha/SKILL.md"), "# Alpha\nFirst skill.\n").unwrap();
        std::fs::write(repo_multi.join("skills/beta/SKILL.md"), "# Beta\nSecond skill.\n").unwrap();
        // Reference file inside a skill directory should not create a separate candidate.
        std::fs::write(repo_multi.join("skills/beta/references/guide.md"), "Guide").unwrap();

        let multi_cands = discover_skills_in_repo(&repo_multi, "repo-multi", None).unwrap();
        assert_eq!(multi_cands.len(), 2);
        assert_eq!(multi_cands[0].name, "alpha");
        assert_eq!(multi_cands[1].name, "beta");

        let explicit_beta =
            discover_skills_in_repo(&repo_multi, "repo-multi", Some("skills/beta")).unwrap();
        assert_eq!(explicit_beta.len(), 1);
        assert_eq!(explicit_beta[0].name, "beta");
        assert_eq!(explicit_beta[0].subpath, "skills/beta");

        let cloned = ClonedGitSkillRepo {
            temp_dir: repo_multi,
            source_url: "https://github.com/acme/repo-multi".into(),
            branch: Some("main".into()),
            requested_subpath: None,
            candidates: multi_cands,
        };
        let mut store = SkillsStore::default();
        let installed = install_candidates_from_clone(
            &mut store,
            &paths,
            &cloned,
            &["skills/alpha".into(), "skills/beta".into()],
            None,
        )
        .unwrap();
        assert_eq!(installed, vec!["alpha".to_string(), "beta".to_string()]);
        assert_eq!(store.skills.len(), 2);

        let beta_skill = store.skills.iter().find(|s| s.name == "beta").unwrap();
        assert_eq!(
            beta_skill.source_ref.as_deref(),
            Some("https://github.com/acme/repo-multi")
        );
        assert_eq!(beta_skill.source_subpath.as_deref(), Some("skills/beta"));

        let repo_dir = central_repo_path(&store.settings, &paths);
        assert!(repo_dir.join("alpha/SKILL.md").is_file());
        assert!(repo_dir.join("beta/SKILL.md").is_file());
        assert!(repo_dir.join("beta/references/guide.md").is_file());
    }

    #[test]
    fn local_git_update_flow() {
        let temp = tempfile::tempdir().unwrap();
        let remote = temp.path().join("remote");
        std::fs::create_dir_all(&remote).unwrap();
        std::fs::write(remote.join("SKILL.md"), "# v1\n").unwrap();
        run_git(&["-C", remote.to_str().unwrap(), "init"]).unwrap();
        run_git(&[
            "-C",
            remote.to_str().unwrap(),
            "config",
            "user.email",
            "test@example.com",
        ])
        .unwrap();
        run_git(&[
            "-C",
            remote.to_str().unwrap(),
            "config",
            "user.name",
            "Test",
        ])
        .unwrap();
        run_git(&["-C", remote.to_str().unwrap(), "add", "SKILL.md"]).unwrap();
        run_git(&["-C", remote.to_str().unwrap(), "commit", "-m", "initial"]).unwrap();

        // Production validation intentionally rejects file://; this test uses
        // git clone directly to create the target, then exercises update.
        let paths = Paths::new(temp.path().join("home"), temp.path().join("data"));
        let mut store = SkillsStore::default();
        let target = central_repo_path(&store.settings, &paths).join("git-skill");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        run_git(&["clone", remote.to_str().unwrap(), target.to_str().unwrap()]).unwrap();
        let mut skill = Skill::new("git-skill", "git-skill");
        skill.source_type = "git".into();
        skill.source_ref = Some("https://example.com/git-skill.git".into());
        let id = skill.id.clone();
        upsert(&mut store, skill);
        assert!(is_git_repository(&target));
        update(&mut store, &paths, &id).unwrap();
    }

    #[test]
    #[ignore]
    fn test_online_clone_oianthony_lark_suite_root_and_tree_url() {
        let root_cloned = clone_and_inspect("https://github.com/OiAnthony/lark-suite")
            .expect("clone OiAnthony/lark-suite root");
        assert!(
            root_cloned
                .candidates
                .iter()
                .any(|c| c.name == "lark-suite" && c.subpath == "skills/lark-suite"),
            "unexpected candidates: {:?}",
            root_cloned.candidates
        );
        cleanup_cloned_repo(&root_cloned.temp_dir);

        let tree_cloned = clone_and_inspect(
            "https://github.com/OiAnthony/lark-suite/tree/master/skills/lark-suite",
        )
        .expect("clone OiAnthony/lark-suite tree subpath");
        assert_eq!(tree_cloned.candidates.len(), 1);
        assert_eq!(tree_cloned.candidates[0].name, "lark-suite");
        assert_eq!(tree_cloned.candidates[0].subpath, "skills/lark-suite");
        cleanup_cloned_repo(&tree_cloned.temp_dir);
    }
}
