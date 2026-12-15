use std::path::Path;
use std::process::Command;

use git2::{DiffOptions, Error as Git2Error, Repository};

use crate::{errors::MagiResult, model::LineContent};

/// Creates a `Command` for git with `-C <repo_path>` and the given args pre-configured.
pub fn git_cmd<P: AsRef<Path>>(repo_path: P, args: &[&str]) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo_path.as_ref().as_os_str()).args(args);
    cmd
}

/// Reads the subject line of a commit from git log.
pub fn read_commit_message(workdir: &Path, hash: &str) -> Option<String> {
    let output = git_cmd(workdir, &["log", "--format=%s", "-1", hash])
        .output()
        .ok()?;

    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        None
    }
}

pub mod apply;
pub mod checkout;
pub mod cherry_pick;
pub mod commit;
pub mod commit_graph;
mod commit_utils;
pub mod config;
pub mod credential;
mod diff_utils;
pub mod discard;
pub mod file_checkout;
pub mod gpg;
pub mod info;
pub mod log;
pub mod merge;
pub mod open_pr;
pub mod preview;
pub mod pty_command;
pub mod push;
pub mod pushremote_commits;
pub mod rebase;
pub mod recent_commits;
pub mod releases;
pub mod reset;
pub mod reverse;
pub mod revert;
pub mod snapshot;
pub mod stage;
pub mod staged_changes;
pub mod stashes;
pub mod test_repo;
pub mod unmerged_changes;
pub mod unpulled_commits;
pub mod unstaged_changes;
pub mod untracked_files;
pub mod wip;
pub mod working_tree;
pub mod worktree;
pub mod worktree_stash;

pub struct GitInfo {
    pub repository: Repository,
}

impl GitInfo {
    pub fn new() -> Result<Self, Git2Error> {
        Self::new_from_path(".")
    }

    pub fn new_from_path<P: AsRef<Path>>(path: P) -> Result<Self, Git2Error> {
        let repository = Repository::discover(path)?;
        Ok(Self { repository })
    }

    pub fn has_staged_changes(&self) -> MagiResult<bool> {
        // An unborn branch has no HEAD tree; diff against the empty tree
        let head = self.repository.head().and_then(|h| h.peel_to_tree()).ok();
        let mut diff_options = DiffOptions::new();
        let diff =
            self.repository
                .diff_tree_to_index(head.as_ref(), None, Some(&mut diff_options))?;
        Ok(diff.deltas().count() > 0)
    }

    /// Gets lines from each section of GitInfo and joins them into a single Vec<Line>,
    /// inserting an empty line between each section.
    pub fn get_lines(&self) -> MagiResult<Vec<crate::model::Line>> {
        let empty_line = crate::model::Line {
            content: LineContent::EmptyLine,
            section: None,
        };

        let workdir = self
            .repository
            .workdir()
            .unwrap_or_else(|| std::path::Path::new("."));

        let info_lines = info::get_lines(&self.repository)?;
        let rebasing_lines = rebase::get_rebasing_lines(workdir)?;
        let reverting_lines = revert::get_reverting_lines(workdir)?;
        let cherry_picking_lines = cherry_pick::get_cherry_picking_lines(workdir)?;
        // Untracked and unstaged sections share a single working-tree walk;
        // scanning tens of thousands of files three times per refresh was the
        // main cause of a slow status view on large repositories.
        let working_tree = working_tree::get_sections(&self.repository)?;
        let untracked_files = working_tree.untracked;
        let unstaged_changes = working_tree.unstaged;
        let staged_changes = staged_changes::get_lines(&self.repository)?;
        let stashes = stashes::get_lines(&self.repository)?;
        // Outgoing-then-incoming ordering, matching magit's default
        // `magit-status-sections-hook`: unpushed/unmerged first, then unpulled.
        let unpushed_to_pushremote = pushremote_commits::get_unpushed_lines(&self.repository)?;
        let recent_commits = recent_commits::get_lines(&self.repository)?;
        let unpulled_from_pushremote = pushremote_commits::get_unpulled_lines(&self.repository)?;
        let unpulled_commits = unpulled_commits::get_lines(&self.repository)?;

        let all_sections = [
            info_lines,
            rebasing_lines,
            reverting_lines,
            cherry_picking_lines,
            untracked_files,
            unstaged_changes,
            staged_changes,
            stashes,
            unpushed_to_pushremote,
            recent_commits,
            unpulled_from_pushremote,
            unpulled_commits,
        ];
        let result = all_sections
            .into_iter()
            .filter(|section| !section.is_empty())
            .collect::<Vec<_>>()
            .join(&[empty_line.clone()][..]);

        Ok(result)
    }

    pub fn current_branch(&self) -> Option<String> {
        match self.repository.head() {
            Ok(head) => head.shorthand().ok().map(String::from),
            // On an unborn branch HEAD can't be resolved, but it still names
            // the branch symbolically (like `git symbolic-ref --short HEAD`)
            Err(_) => self
                .repository
                .find_reference("HEAD")
                .ok()?
                .symbolic_target()
                .ok()
                .flatten()?
                .strip_prefix("refs/heads/")
                .map(String::from),
        }
    }
}

/// Represents a Git reference with its name, commit hash, and message
#[derive(Debug, Clone)]
pub struct GitRef {
    pub name: String,
    pub commit_hash: String,
    pub commit_summary: String,
    pub reference_type: ReferenceType,
}

/// Represents a git tag with name and number of commits ahead
#[derive(Debug, Clone)]
pub struct TagInfo {
    pub name: String,
    pub commits_ahead: usize,
}

/// Represents a commit in the recent commits list
#[derive(Debug, Clone)]
pub struct CommitInfo {
    /// Short commit hash (7 characters)
    pub hash: String,
    /// References pointing to this commit (branches, tags, HEAD), in display order
    pub refs: Vec<CommitRef>,
    /// Commit message (first line)
    pub message: String,
}

/// A reference (branch, tag, or HEAD) pointing to a commit
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitRef {
    pub name: String,
    pub ref_type: CommitRefType,
    /// For LocalBranch: the push remote name (e.g., "origin") when the push branch
    /// (`remote/local-name`) is at the same commit. Used to render a split-colored label.
    pub push_remote: Option<String>,
}

/// Type of reference pointing to a commit
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitRefType {
    /// "@" indicator for detached HEAD
    Head,
    /// Local branch (e.g., "main", "feature-branch")
    LocalBranch,
    /// Remote branch (e.g., "origin/main")
    RemoteBranch,
    /// Tag (e.g., "v1.0.0")
    Tag,
}

/// Enum representing different types of Git references
#[derive(Debug, Clone, PartialEq)]
pub enum ReferenceType {
    LocalBranch,
    RemoteBranch,
    DetachedHead,
}

/// Represents a single stash entry in the stash stack
#[derive(Debug, Clone)]
pub struct StashEntry {
    /// Stash index (0-based), used to format "stash@{N}"
    pub index: usize,
    /// Stash message (e.g., "WIP on main: abc1234 commit message")
    pub message: String,
}

impl GitRef {
    /// Creates a new GitRef with the specified reference type
    pub fn new(
        name: String,
        commit_hash: String,
        commit_summary: String,
        reference_type: ReferenceType,
    ) -> Self {
        Self {
            name,
            commit_hash,
            commit_summary,
            reference_type,
        }
    }

    /// Creates a new GitRef for a remote branch
    pub fn new_remote_branch(name: String, commit_hash: String, commit_summary: String) -> Self {
        Self::new(
            name,
            commit_hash,
            commit_summary,
            ReferenceType::RemoteBranch,
        )
    }

    /// Creates a new GitRef for a detached HEAD
    pub fn new_detached_head(commit_hash: String, commit_summary: String) -> Self {
        Self::new(
            "HEAD (detached)".to_string(),
            commit_hash,
            commit_summary,
            ReferenceType::DetachedHead,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::GitInfo;
    use crate::git::test_repo::TestRepo;
    use crate::model::LineContent;
    use std::fs;

    #[test]
    fn new_from_path_discovers_repo_from_subdirectory() {
        let test_repo = TestRepo::new();
        let subdir = test_repo.repo_path().join("nested").join("dir");
        fs::create_dir_all(&subdir).unwrap();

        let git_info = GitInfo::new_from_path(&subdir).unwrap();

        assert_eq!(
            git_info
                .repository
                .workdir()
                .unwrap()
                .canonicalize()
                .unwrap(),
            test_repo.repo_path().canonicalize().unwrap()
        );
    }

    #[test]
    fn new_from_path_opens_sha256_repo() {
        let test_repo = TestRepo::new_sha256();
        test_repo
            .commit_file("committed.txt", "content", "Add committed file")
            .write_file_content("committed.txt", "modified content")
            .create_file("untracked.txt");

        let git_info = GitInfo::new_from_path(test_repo.repo_path()).unwrap();

        assert_eq!(
            git_info.repository.object_format(),
            git2::ObjectFormat::Sha256
        );
        assert!(git_info.get_lines().is_ok());
    }

    #[test]
    fn new_from_path_opens_sha256_repo_created_by_git_cli() {
        let dir = tempfile::tempdir().unwrap();
        let output = std::process::Command::new("git")
            .args(["init", "--quiet", "--object-format=sha256"])
            .arg(dir.path())
            .output()
            .unwrap();
        assert!(output.status.success());

        let git_info = GitInfo::new_from_path(dir.path()).unwrap();

        assert_eq!(
            git_info.repository.object_format(),
            git2::ObjectFormat::Sha256
        );
        // A freshly initialized repository has no commits yet
        assert!(git_info.get_lines().is_ok());
    }

    #[test]
    fn get_lines_on_unborn_branch_shows_no_commits_placeholder() {
        let test_repo = TestRepo::new_empty();
        test_repo
            .create_file("staged.txt")
            .stage_files(&["staged.txt"])
            .create_file("untracked.txt");

        let git_info = GitInfo::new_from_path(test_repo.repo_path()).unwrap();
        let lines = git_info.get_lines().unwrap();

        assert!(matches!(lines[0].content, LineContent::NoCommits));
        assert!(
            lines.iter().any(
                |l| matches!(&l.content, LineContent::StagedFile(fc) if fc.path == "staged.txt")
            )
        );
        assert!(
            lines.iter().any(
                |l| matches!(&l.content, LineContent::UntrackedFile(p) if p == "untracked.txt")
            )
        );
        assert!(git_info.has_staged_changes().unwrap());
        assert_eq!(git_info.current_branch().as_deref(), Some("main"));
    }
}
