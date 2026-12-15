use git2::{ObjectFormat, Repository, RepositoryInitOptions, Signature};
use std::{fs, path::Path};
use tempfile::TempDir;

use crate::git::stage::stage_files;

pub struct TestRepo {
    pub repo: Repository,
    _temp_dir: TempDir,
}

impl Default for TestRepo {
    fn default() -> Self {
        Self::new()
    }
}

impl TestRepo {
    pub fn new() -> Self {
        Self::new_with_object_format(ObjectFormat::Sha1)
    }

    /// Create a test repository that uses SHA-256 object IDs
    /// (`git init --object-format=sha256`).
    pub fn new_sha256() -> Self {
        Self::new_with_object_format(ObjectFormat::Sha256)
    }

    /// Create a test repository without any commits, i.e. HEAD points to
    /// the unborn `main` branch.
    pub fn new_empty() -> Self {
        Self::init(ObjectFormat::Sha1)
    }

    fn new_with_object_format(object_format: ObjectFormat) -> Self {
        let test_repo = Self::init(object_format);
        let local_repo = &test_repo.repo;
        let local_repo_path = test_repo.repo_path();

        // Create a test file and commit it
        let file_path = local_repo_path.join("initial_file.txt");
        fs::write(&file_path, "test content").unwrap();

        let mut index = local_repo.index().unwrap();
        index
            .add_path(std::path::Path::new("initial_file.txt"))
            .unwrap();
        index.write().unwrap();
        let tree_id = index.write_tree().unwrap();

        // Create initial commit so that there is an existing branch/ref
        let signature = Signature::now("Test User", "test@example.com").unwrap();
        local_repo
            .commit(
                Some("refs/heads/main"),
                &signature,
                &signature,
                "Initial commit",
                &local_repo.find_tree(tree_id).unwrap(),
                &[],
            )
            .expect("Failed to commit to local repo");

        test_repo
    }

    fn init(object_format: ObjectFormat) -> Self {
        let local_dir = tempfile::tempdir().unwrap();
        let local_repo_path = local_dir.path();

        // Initialize a new Git repository
        let mut init_opts = RepositoryInitOptions::new();
        init_opts.object_format(object_format);
        let local_repo = Repository::init_opts(local_repo_path, &init_opts).unwrap();

        // Configure git user identity for shell commands (needed for git commit via Command)
        let mut config = local_repo.config().unwrap();
        config.set_str("user.name", "Test User").unwrap();
        config.set_str("user.email", "test@example.com").unwrap();

        // Set the default branch to main (libgit2 defaults to master)
        local_repo.set_head("refs/heads/main").unwrap();

        Self {
            repo: local_repo,
            _temp_dir: local_dir,
        }
    }

    pub fn detach_head(&self) -> &Self {
        let commit = self.repo.head().unwrap().peel_to_commit().unwrap().id();
        self.repo.set_head_detached(commit).unwrap();
        self
    }

    pub fn create_remote_branch(&self, branch_name: &str) {
        let commit = self.repo.head().unwrap().peel_to_commit().unwrap();

        // Create a remote reference
        let remote_ref_name = format!("refs/remotes/origin/{}", branch_name);
        self.repo
            .reference(&remote_ref_name, commit.id(), false, "Create remote branch")
            .unwrap();

        // Create a local branch with the remote name prefix to simulate tracking a remote
        let local_branch_name = format!("origin/{}", branch_name);
        let local_ref_name = format!("refs/heads/{}", local_branch_name);
        self.repo
            .reference(
                &local_ref_name,
                commit.id(),
                false,
                "Create local branch with remote name",
            )
            .unwrap();

        // Set HEAD to point to this branch
        self.repo.set_head(&local_ref_name).unwrap();
    }

    pub fn create_file(&self, file_name: &str) -> &Self {
        let repo_path = self.repo_path();
        fs::write(repo_path.join(file_name), format!("original {}", file_name)).unwrap();
        self
    }

    pub fn delete_file(&self, file_name: &str) -> &Self {
        let repo_path = self.repo_path();
        fs::remove_file(repo_path.join(file_name)).unwrap();
        self
    }

    pub fn stage_files(&self, files: &[&str]) -> &Self {
        stage_files(self.repo_path(), files).unwrap();
        self
    }

    pub fn write_file_content(&self, file_name: &str, file_content: &str) -> &Self {
        fs::write(self.repo_path().join(file_name), file_content).unwrap();
        self
    }

    pub fn commit(&self, commit_msg: &str) -> &Self {
        let repo = &self.repo;
        let mut index = repo.index().unwrap();
        index.read(true).unwrap();
        let tree_id = index.write_tree().unwrap();
        let sig = git2::Signature::now("Test", "test@test.com").unwrap();
        let parent = repo.head().unwrap().peel_to_commit().unwrap();
        repo.commit(
            Some("HEAD"),
            &sig,
            &sig,
            commit_msg,
            &repo.find_tree(tree_id).unwrap(),
            &[&parent],
        )
        .unwrap();
        self
    }

    /// Write a file, stage it, and commit it in one step.
    pub fn commit_file(&self, file_name: &str, content: &str, commit_msg: &str) -> &Self {
        self.write_file_content(file_name, content)
            .stage_files(&[file_name])
            .commit(commit_msg)
    }

    pub fn head_hash(&self) -> String {
        self.repo
            .head()
            .unwrap()
            .peel_to_commit()
            .unwrap()
            .id()
            .to_string()
    }

    pub fn branch_hash(&self, branch_name: &str) -> String {
        self.repo
            .find_branch(branch_name, git2::BranchType::Local)
            .unwrap()
            .get()
            .peel_to_commit()
            .unwrap()
            .id()
            .to_string()
    }

    /// Create a local branch pointing at HEAD without checking it out.
    pub fn create_branch(&self, branch_name: &str) -> &Self {
        let commit = self.repo.head().unwrap().peel_to_commit().unwrap();
        self.repo.branch(branch_name, &commit, false).unwrap();
        self
    }

    /// Create a local branch pointing at the commit `target_ref` resolves to.
    pub fn create_branch_at(&self, branch_name: &str, target_ref: &str) -> &Self {
        let commit = self
            .repo
            .resolve_reference_from_short_name(target_ref)
            .unwrap()
            .peel_to_commit()
            .unwrap();
        self.repo.branch(branch_name, &commit, false).unwrap();
        self
    }

    /// Simulate an in-progress rebase stopped at HEAD by creating the
    /// `.git/rebase-merge/` directory with a `stopped-sha` file.
    pub fn with_rebase_in_progress(&self) -> &Self {
        let rebase_merge = self.repo.path().join("rebase-merge");
        fs::create_dir_all(&rebase_merge).unwrap();
        fs::write(
            rebase_merge.join("stopped-sha"),
            format!("{}\n", self.head_hash()),
        )
        .unwrap();
        self
    }

    /// Simulate an in-progress cherry-pick of HEAD by writing
    /// `.git/CHERRY_PICK_HEAD`.
    pub fn with_cherry_pick_in_progress(&self) -> &Self {
        fs::write(
            self.repo.path().join("CHERRY_PICK_HEAD"),
            format!("{}\n", self.head_hash()),
        )
        .unwrap();
        self
    }

    pub fn repo_path(&self) -> &Path {
        self.repo.workdir().unwrap()
    }

    /// Create a merge conflict in `file_name` by committing conflicting
    /// changes on `main` and an `other` branch, then merging `other`.
    /// Leaves the repository mid-merge with conflict markers in the file.
    pub fn create_merge_conflict(&self, file_name: &str) -> &Self {
        use crate::git::git_cmd;
        let workdir = self.repo_path();

        // Pin the conflict style so the markers don't depend on the
        // machine's global git config (e.g. diff3/zdiff3)
        let mut config = self.repo.config().unwrap();
        config.set_str("merge.conflictStyle", "merge").unwrap();

        self.commit_file(file_name, "base content\n", "Add base file");

        let checkout_other = git_cmd(workdir, &["checkout", "-b", "other"])
            .output()
            .unwrap();
        assert!(checkout_other.status.success());
        self.commit_file(file_name, "other content\n", "Change on other");

        let checkout_main = git_cmd(workdir, &["checkout", "main"]).output().unwrap();
        assert!(checkout_main.status.success());
        self.commit_file(file_name, "main content\n", "Change on main");

        // The merge is expected to fail with a conflict
        let merge = git_cmd(workdir, &["merge", "other"]).output().unwrap();
        assert!(!merge.status.success());
        self
    }

    pub fn create_stash(&self, message: &str) -> &Self {
        use std::process::Command;
        let workdir = self.repo.workdir().unwrap();
        Command::new("git")
            .args([
                "-C",
                workdir.to_str().unwrap(),
                "stash",
                "push",
                "-u",
                "-m",
                message,
            ])
            .output()
            .expect("Failed to create stash");
        self
    }
}
