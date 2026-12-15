use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use crate::config::Theme;
use crate::git::{CommitInfo, CommitRefType, GitInfo, GitRef, StashEntry, TagInfo};
use crate::model::arguments::Arguments;
use crate::msg::Message;

pub use input_field::{EditOp, InputField};
pub use log_view::LogEntry;
pub use popup::{CredentialPopupState, InputContext, InputPopupState, PopupContent};
pub use pty_state::PtyState;
use select_popup::SelectResult;

pub mod arguments;
pub mod cursor_context;
pub mod input_field;
pub mod log_view;
pub mod multi_select_popup;
pub mod popup;
pub mod pty_state;
pub mod rebase_todo;
pub mod select_popup;

/// The whole state of the application, including the Git repository Handle
pub struct Model {
    /// Running state of the application
    pub running_state: RunningState,
    /// The model passed to the view function to render the main UI.
    pub ui_model: UiModel,
    /// git2 Git repository Handle
    pub git_info: GitInfo,
    /// Repository working directory (validated at startup)
    pub workdir: PathBuf,
    /// Magi color scheme constants
    pub theme: Theme,
    /// Modal popup that requires user action to dismiss
    pub popup: Option<PopupContent>,
    /// Toast notification that auto-dismisses after a timeout
    pub toast: Option<Toast>,
    /// Result from the most recent select popup (cleared when consumed)
    pub select_result: Option<SelectResult>,
    /// Context for what action to perform after a log-pick selection (ViewMode::Log { picking: true, .. })
    pub log_pick_on_select: Option<crate::model::select_popup::OnSelect>,
    /// State for an ongoing PTY command that may require credentials
    pub pty_state: Option<PtyState>,
    /// When true, user is selecting an argument (pressed '-')
    pub arg_mode: bool,
    /// When true, user is selecting a value argument (pressed '=')
    pub equals_arg_mode: bool,
    /// When true, 'g' was pressed and we're waiting for the second 'g' to go to first line
    pub pending_g: bool,
    /// Flags to add to the next command
    pub arguments: Option<Arguments>,
    /// Current view mode (status view, log view, etc.)
    pub view_mode: ViewMode,
    /// Cursor context for smart repositioning after refresh (consumed by refresh)
    pub cursor_reposition_context: Option<cursor_context::CursorContext>,
    /// The view mode to return to when exiting Preview
    pub preview_return_mode: Option<ViewMode>,
    /// The UiModel to restore when exiting Preview
    pub preview_return_ui_model: Option<UiModel>,
    /// The UiModel to restore when exiting the Log view back to Status
    pub log_return_ui_model: Option<UiModel>,
    /// State for the interactive rebase todo editor (ViewMode::RebaseTodo)
    pub rebase_todo: Option<rebase_todo::RebaseTodoState>,
}

impl Model {
    /// Save the current UI state so it can be restored when exiting the log
    /// view. Only saves when coming from another view mode, so switching log
    /// types from within the log view doesn't overwrite the saved state.
    pub fn save_log_return_state(&mut self) {
        if !matches!(self.view_mode, ViewMode::Log { .. }) {
            self.log_return_ui_model = Some(self.ui_model.clone());
        }
    }

    /// Restore the UI state (cursor and scroll position) from before
    /// entering the log view, if one was saved.
    pub fn restore_log_return_state(&mut self) {
        if let Some(ui_model) = self.log_return_ui_model.take() {
            self.ui_model = ui_model;
        }
    }
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub style: ToastStyle,
    pub expires_at: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ToastStyle {
    Success,
    Info,
    Warning,
}

/// The current input mode of the application
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InputMode {
    #[default]
    Normal,
    Visual,
    Search,
}

/// Describes the type of a line in commit/stash preview (git show output).
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewLineType {
    /// Commit metadata: hash line, Author, Date, message
    Header,
    /// diff --git, ---, +++, index, new file, deleted file, etc.
    DiffFileHeader,
    /// @@ ... @@ lines
    HunkHeader,
    /// + lines
    Addition,
    /// - lines
    Deletion,
    /// Unchanged context lines (space-prefixed in diff output)
    Context,
}

/// Display and filtering options for the git log, shared by [`get_log_entries`]
/// and the [`ViewMode::Log`] view (so a refresh reproduces the same log).
///
/// [`get_log_entries`]: crate::git::log::get_log_entries
///
/// `Default` is the "natural" log: graph and refnames shown, the default commit
/// limit, and no filters — matching how the log popup opens. Construct partial
/// overrides with struct update syntax, e.g.
/// `LogOptions { stat: true, ..Default::default() }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogOptions {
    /// Show the commit graph (--graph)
    pub graph: bool,
    /// Color the graph (--color)
    pub color: bool,
    /// Show refnames (--decorate)
    pub decorate: bool,
    /// Show revision headers after each commit (++header)
    pub show_header: bool,
    /// Show inline diffs for each commit (--patch)
    pub patch: bool,
    /// Show diffstats for each commit (--stat)
    pub stat: bool,
    /// Show signature statuses (--show-signature)
    pub show_signature: bool,
    /// Maximum number of commits to show (`-n<limit>`)
    pub limit: usize,
    /// Limit to a matching author (`--author=`); `None` means no author filter
    pub author: Option<String>,
    /// Limit to commits whose message matches (`--grep=`); `None` means no filter
    pub grep: Option<String>,
    /// Limit to commits adding/removing a matching line (`-G`); `None` disables
    pub search_changes: Option<String>,
    /// Limit to commits changing the occurrence count of a pattern (`-S`)
    pub search_occurrences: Option<String>,
    /// Trace the evolution of a line range (`-L<start>,<end>:<file>`)
    pub trace_lines: Option<String>,
    /// Simplify history to commits referenced by a branch or tag
    /// (--simplify-by-decoration)
    pub simplify_by_decoration: bool,
    /// Limit the log to commits touching the given pathspec(s) (`-- <files>`);
    /// `None` means no file filter
    pub files: Option<String>,
    /// Follow file renames in a single-file log (--follow)
    pub follow: bool,
    /// Commit ordering (`--<order>-order`); `None` means git's default
    pub order: Option<arguments::CommitOrder>,
    /// Reverse the order of the commits shown (--reverse)
    pub reverse: bool,
}

impl Default for LogOptions {
    fn default() -> Self {
        Self {
            graph: true,
            color: false,
            decorate: true,
            show_header: false,
            patch: false,
            stat: false,
            show_signature: false,
            limit: arguments::DEFAULT_LOG_LIMIT,
            author: None,
            grep: None,
            search_changes: None,
            search_occurrences: None,
            trace_lines: None,
            simplify_by_decoration: false,
            files: None,
            follow: false,
            order: None,
            reverse: false,
        }
    }
}

/// The current view mode of the application
// `Log` carries `LogOptions` inline, making it much larger than the empty
// variants. Boxing it would reduce the enum's stack size but ViewMode is a
// single, rarely-cloned `Model` field (never stored in a collection), so the
// size is irrelevant here — and boxing would break the ergonomic inline
// `matches!(view_mode, ViewMode::Log { options: LogOptions { .. }, .. })`
// patterns used throughout the code and tests (box patterns are unstable).
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// Default status view showing staged/unstaged changes, commits, etc.
    #[default]
    Status,
    /// Log view showing git commit history.
    Log {
        log_type: crate::msg::LogType,
        /// Whether the view is in "picking" mode (selecting a commit)
        picking: bool,
        /// The display/filter options the log was shown with; reused on refresh
        options: LogOptions,
    },
    /// Preview mode showing diff/show output for a commit or stash.
    Preview,
    /// Interactive rebase todo editor (pick/reword/squash/... per commit).
    RebaseTodo,
}

impl InputMode {
    /// Returns the display name for the mode
    pub fn display_name(&self) -> &'static str {
        match self {
            InputMode::Normal => "NORMAL",
            InputMode::Visual => "VISUAL",
            InputMode::Search => "SEARCH",
        }
    }
}

#[derive(Default, Clone)]
pub struct UiModel {
    pub lines: Vec<Line>,
    pub cursor_position: usize,
    pub scroll_offset: usize,
    pub viewport_height: usize,
    pub collapsed_sections: HashSet<SectionType>,
    /// When Some, visual mode is active and this is the anchor position
    /// (the line where visual mode was started). The selection spans from
    /// this anchor to the current cursor_position.
    pub visual_mode_anchor: Option<usize>,
    /// The current search query text (only visible in Search mode)
    pub search_query: InputField,
    /// Whether we are currently in search input mode
    pub search_mode_active: bool,
}

impl UiModel {
    /// Returns true if visual mode is currently active
    pub fn is_visual_mode(&self) -> bool {
        self.visual_mode_anchor.is_some()
    }

    /// Returns the visual selection range (start, end) inclusive, if visual mode is active.
    /// The range is always ordered with start <= end regardless of cursor direction.
    pub fn visual_selection_range(&self) -> Option<(usize, usize)> {
        self.visual_mode_anchor.map(|anchor| {
            let start = anchor.min(self.cursor_position);
            let end = anchor.max(self.cursor_position);
            (start, end)
        })
    }

    /// Returns the current input mode based on UI state
    pub fn current_mode(&self) -> InputMode {
        if self.search_mode_active {
            InputMode::Search
        } else if self.is_visual_mode() {
            InputMode::Visual
        } else {
            InputMode::Normal
        }
    }
}

#[derive(Debug, Clone)]
pub enum LineContent {
    EmptyLine,
    /// Shown in place of the info header when HEAD does not point to a
    /// commit yet (fresh repository / unborn branch)
    NoCommits,
    HeadRef(GitRef),
    MergeRef(GitRef),
    PushRef(GitRef),
    Tag(TagInfo),
    SectionHeader {
        title: String,
        count: Option<usize>,
    },
    /// Section header for "Unpulled from [remote]" with separate remote name for coloring
    UnpulledSectionHeader {
        remote_name: String,
        count: usize,
    },
    /// Section header for "Unpushed to [remote]" with separate remote name for coloring
    UnpushedSectionHeader {
        remote_name: String,
        count: usize,
    },
    /// Section header for "Unmerged into [branch]" with separate branch name for coloring
    UnmergedIntoSectionHeader {
        branch_name: String,
        count: usize,
    },
    UntrackedFile(String),
    UnstagedFile(FileChange),
    StagedFile(FileChange),
    DiffHunk(DiffHunk),
    DiffLine(DiffLine),
    Commit(CommitInfo),
    /// A line in the git log view (with graph)
    LogLine(LogEntry),
    /// A line in the interactive rebase todo editor
    RebaseTodoLine(crate::git::rebase::RebaseTodoEntry),
    /// A keybinding hint line shown below the rebase todo entries
    RebaseTodoHint {
        key: &'static str,
        description: &'static str,
    },
    /// A stash entry in the stash stack
    Stash(StashEntry),
    /// A line in commit/stash preview (git show output)
    PreviewLine {
        content: String,
        line_type: PreviewLineType,
    },
    /// An entry in the "Reverting" sequencer section
    RevertingEntry {
        hash: String,
        message: String,
        /// true = the commit currently stopped on (REVERT_HEAD), false = pending
        is_current: bool,
    },
    /// An entry in the "Rebasing" sequencer section
    RebasingEntry {
        hash: String,
        message: String,
        /// true = the commit currently stopped on (conflict), false = pending in todo
        is_current: bool,
    },
    /// An entry in the "Cherry Picking" sequencer section
    CherryPickingEntry {
        hash: String,
        message: String,
        /// true = the commit currently stopped on (CHERRY_PICK_HEAD), false = pending in sequencer
        is_current: bool,
    },
}

/// A suggestion derived from the line under the cursor.
/// Ordered by specificity: local branch > remote branch > revision hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchSuggestion {
    LocalBranch(String),
    RemoteBranch(String),
    Revision(String),
}

impl BranchSuggestion {
    /// Returns the name/value of the suggestion.
    pub fn name(&self) -> &str {
        match self {
            BranchSuggestion::LocalBranch(s)
            | BranchSuggestion::RemoteBranch(s)
            | BranchSuggestion::Revision(s) => s,
        }
    }
}

/// Returns all branch/revision suggestions from a line, ordered by
/// priority: local branches first, then remote branches, then the revision hash.
pub fn suggestions_from_line(line: &Line) -> Vec<BranchSuggestion> {
    let (refs, hash) = match &line.content {
        LineContent::Commit(commit_info) => {
            (commit_info.refs.clone(), Some(commit_info.hash.clone()))
        }
        LineContent::LogLine(entry) => (entry.refs.clone(), entry.hash.clone()),
        _ => (vec![], None),
    };
    let mut suggestions = Vec::new();
    for r in refs {
        match r.ref_type {
            CommitRefType::LocalBranch => {
                suggestions.push(BranchSuggestion::LocalBranch(r.name.clone()));
            }
            CommitRefType::RemoteBranch => {
                suggestions.push(BranchSuggestion::RemoteBranch(r.name.clone()));
            }
            CommitRefType::Head | CommitRefType::Tag => {}
        }
    }
    if let Some(hash) = hash {
        suggestions.push(BranchSuggestion::Revision(hash));
    }

    suggestions
}

/// Represents a file change (modified, deleted, renamed, etc.)
#[derive(Debug, Clone)]
pub struct FileChange {
    pub path: String,
    pub status: FileStatus,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FileStatus {
    Modified,
    Deleted,
    New,
    Renamed,
    Copied,
    TypeChange,
    /// A file with merge conflicts (both sides modified during merge/rebase/cherry-pick)
    Unmerged,
}

/// Represents a diff hunk header (e.g., @@ -7,6 +7,7 @@)
#[derive(Debug, Clone)]
pub struct DiffHunk {
    pub header: String,
    /// The index of this hunk within its parent file (0-based)
    pub hunk_index: usize,
}

/// Represents a single line in a diff
#[derive(Debug, Clone)]
pub struct DiffLine {
    pub content: String,
    pub line_type: DiffLineType,
}

/// Addition and Deletion lines should be prefixed
/// with + and - and highlighted.
///
/// The Combined* variants are lines of a combined diff (`git diff` of an
/// unmerged file). Their `content` already includes the multi-column origin
/// prefix (e.g. `++`, `+ `, ` -`), so the view renders them without adding one.
#[derive(Debug, Clone, PartialEq)]
pub enum DiffLineType {
    Context,
    Addition,
    Deletion,
    CombinedAddition,
    CombinedDeletion,
    CombinedContext,
    /// A conflict marker line in a combined diff
    /// (`<<<<<<<`, `|||||||`, `=======`, `>>>>>>>`)
    ConflictMarker,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub content: LineContent,
    /// A line has an association with a section in order to
    /// collapse and expand lines inside a section.
    pub section: Option<SectionType>,
}

impl Line {
    /// Returns true if this line should be hidden because its section is collapsed
    pub fn is_hidden(&self, collapsed_sections: &HashSet<SectionType>) -> bool {
        if let Some(ref section) = self.section {
            // Check if a parent section is collapsed
            if section.is_hidden_by(collapsed_sections) {
                return true;
            }
            // Also check if this section itself is collapsed AND this is not a header line.
            // Headers (SectionHeader, UnpulledSectionHeader, UnstagedFile, HeadRef) should remain visible when collapsed.
            if collapsed_sections.contains(section)
                && !matches!(
                    self.content,
                    LineContent::SectionHeader { .. }
                        | LineContent::UnpulledSectionHeader { .. }
                        | LineContent::UnpushedSectionHeader { .. }
                        | LineContent::UnmergedIntoSectionHeader { .. }
                        | LineContent::UnstagedFile(_)
                        | LineContent::StagedFile(_)
                        | LineContent::HeadRef(_)
                )
            {
                return true;
            }
        }
        false
    }

    /// Returns the section type to toggle when this line is a header.
    /// Returns None if this line is not a collapsible header.
    pub fn collapsible_section(&self) -> Option<SectionType> {
        match (&self.content, &self.section) {
            (LineContent::SectionHeader { .. }, Some(section)) => Some(section.clone()),
            (LineContent::UnpulledSectionHeader { .. }, Some(section)) => Some(section.clone()),
            (LineContent::UnpushedSectionHeader { .. }, Some(section)) => Some(section.clone()),
            (LineContent::UnmergedIntoSectionHeader { .. }, Some(section)) => Some(section.clone()),
            (LineContent::HeadRef(_), _) => Some(SectionType::Info),
            (LineContent::UnstagedFile(file_change), _) => Some(SectionType::UnstagedFile {
                path: file_change.path.clone(),
            }),
            (LineContent::StagedFile(file_change), _) => Some(SectionType::StagedFile {
                path: file_change.path.clone(),
            }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SectionType {
    Info,
    UntrackedFiles,
    /// The main "Unstaged changes" section header
    UnstagedChanges,
    /// A file within unstaged changes (selecting highlights all hunks)
    UnstagedFile {
        path: String,
    },
    /// A specific hunk within a file
    UnstagedHunk {
        path: String,
        hunk_index: usize,
    },
    /// The main "Staged changes" section header
    StagedChanges,
    /// A file within staged changes (selecting highlights all hunks)
    StagedFile {
        path: String,
    },
    /// A specific hunk within a staged file
    StagedHunk {
        path: String,
        hunk_index: usize,
    },
    /// The "Recent commits" section
    RecentCommits,
    /// The "Unpulled from upstream" section
    Unpulled,
    /// The "Unpushed to <push-remote>" section
    UnpushedToPushremote,
    /// The "Unpulled from <push-remote>" section
    UnpulledFromPushremote,
    /// The "Stashes" section
    Stashes,
    /// The "Reverting" sequencer section
    Reverting,
    /// The "Rebasing" sequencer section
    Rebasing,
    /// The "Cherry Picking" sequencer section
    CherryPicking,
}

impl SectionType {
    /// Returns the parent section that can be collapsed to hide this section.
    /// For example, UnstagedHunk's parent is UnstagedFile, UnstagedFile's parent is UnstagedChanges.
    pub fn parent_section(&self) -> Option<SectionType> {
        match self {
            SectionType::Info => None,
            SectionType::UntrackedFiles => None,
            SectionType::UnstagedChanges => None,
            SectionType::UnstagedFile { .. } => Some(SectionType::UnstagedChanges),
            SectionType::UnstagedHunk { path, .. } => {
                Some(SectionType::UnstagedFile { path: path.clone() })
            }
            SectionType::StagedChanges => None,
            SectionType::StagedFile { .. } => Some(SectionType::StagedChanges),
            SectionType::StagedHunk { path, .. } => {
                Some(SectionType::StagedFile { path: path.clone() })
            }
            SectionType::RecentCommits => None,
            SectionType::Unpulled => None,
            SectionType::UnpushedToPushremote => None,
            SectionType::UnpulledFromPushremote => None,
            SectionType::Stashes => None,
            SectionType::Reverting => None,
            SectionType::Rebasing => None,
            SectionType::CherryPicking => None,
        }
    }

    /// Checks if this section should be hidden because a parent is collapsed.
    pub fn is_hidden_by(&self, collapsed: &HashSet<SectionType>) -> bool {
        // Check if any parent section is collapsed
        let mut current = self.parent_section();
        while let Some(parent) = current {
            if collapsed.contains(&parent) {
                return true;
            }
            current = parent.parent_section();
        }
        false
    }

    /// When the application starts, we don't want to expand all sections.
    pub fn default_collapsed(&self) -> bool {
        matches!(
            self,
            SectionType::StagedFile { .. } | SectionType::UnstagedFile { .. }
        )
    }

    /// Returns the file path if this is a file-level section (UnstagedFile or StagedFile).
    pub fn file_path(&self) -> Option<&str> {
        match self {
            SectionType::UnstagedFile { path } | SectionType::StagedFile { path } => Some(path),
            _ => None,
        }
    }
}

#[derive(Default, PartialEq, Eq, Debug)]
pub enum RunningState {
    #[default]
    Running,
    /// Signal to main loop to launch the an external command
    /// so that it can pause the Ratatui rendering and then
    /// resume it when the application returns to [`Running`].
    LaunchExternalCommand(Box<Message>),
    Done,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_section_type_parent_section() {
        // Top-level sections have no parent
        assert_eq!(SectionType::Info.parent_section(), None);
        assert_eq!(SectionType::UntrackedFiles.parent_section(), None);
        assert_eq!(SectionType::UnstagedChanges.parent_section(), None);

        // UnstagedFile's parent is UnstagedChanges
        let file_section = SectionType::UnstagedFile {
            path: "foo.rs".to_string(),
        };
        assert_eq!(
            file_section.parent_section(),
            Some(SectionType::UnstagedChanges)
        );

        // UnstagedHunk's parent is UnstagedFile
        let hunk_section = SectionType::UnstagedHunk {
            path: "foo.rs".to_string(),
            hunk_index: 0,
        };
        assert_eq!(
            hunk_section.parent_section(),
            Some(SectionType::UnstagedFile {
                path: "foo.rs".to_string()
            })
        );
    }

    #[test]
    fn test_is_hidden_by_collapsed_parent() {
        let mut collapsed = HashSet::new();

        let file_section = SectionType::UnstagedFile {
            path: "foo.rs".to_string(),
        };
        let hunk_section = SectionType::UnstagedHunk {
            path: "foo.rs".to_string(),
            hunk_index: 0,
        };

        // Nothing collapsed, nothing hidden
        assert!(!file_section.is_hidden_by(&collapsed));
        assert!(!hunk_section.is_hidden_by(&collapsed));

        // Collapse UnstagedChanges, files should be hidden
        collapsed.insert(SectionType::UnstagedChanges);
        assert!(file_section.is_hidden_by(&collapsed));
        assert!(hunk_section.is_hidden_by(&collapsed)); // Hunk is also hidden (grandparent collapsed)

        // Reset and collapse only the file
        collapsed.clear();
        collapsed.insert(SectionType::UnstagedFile {
            path: "foo.rs".to_string(),
        });
        assert!(!file_section.is_hidden_by(&collapsed)); // File itself is not hidden
        assert!(hunk_section.is_hidden_by(&collapsed)); // Hunk is hidden

        // Different file's hunk should not be hidden
        let other_hunk = SectionType::UnstagedHunk {
            path: "bar.rs".to_string(),
            hunk_index: 0,
        };
        assert!(!other_hunk.is_hidden_by(&collapsed));
    }

    #[test]
    fn test_line_is_hidden() {
        let mut collapsed = HashSet::new();
        collapsed.insert(SectionType::UnstagedChanges);

        // Line with collapsed parent section should be hidden
        let line = Line {
            content: LineContent::UnstagedFile(FileChange {
                path: "foo.rs".to_string(),
                status: FileStatus::Modified,
            }),
            section: Some(SectionType::UnstagedFile {
                path: "foo.rs".to_string(),
            }),
        };
        assert!(line.is_hidden(&collapsed));

        // Line with no section should not be hidden
        let empty_line = Line {
            content: LineContent::EmptyLine,
            section: None,
        };
        assert!(!empty_line.is_hidden(&collapsed));

        // Header line should not be hidden (only its children)
        let header_line = Line {
            content: LineContent::SectionHeader {
                title: "Unstaged changes".to_string(),
                count: Some(1),
            },
            section: Some(SectionType::UnstagedChanges),
        };
        assert!(!header_line.is_hidden(&collapsed));

        // UnstagedFile line should not be hidden when its own section is collapsed
        // (it acts as a header for its hunks)
        collapsed.clear();
        collapsed.insert(SectionType::UnstagedFile {
            path: "foo.rs".to_string(),
        });
        let file_line = Line {
            content: LineContent::UnstagedFile(FileChange {
                path: "foo.rs".to_string(),
                status: FileStatus::Modified,
            }),
            section: Some(SectionType::UnstagedFile {
                path: "foo.rs".to_string(),
            }),
        };
        assert!(!file_line.is_hidden(&collapsed));
    }

    #[test]
    fn test_collapsible_section() {
        // SectionHeader returns its section
        let header_line = Line {
            content: LineContent::SectionHeader {
                title: "Untracked files".to_string(),
                count: Some(2),
            },
            section: Some(SectionType::UntrackedFiles),
        };
        assert_eq!(
            header_line.collapsible_section(),
            Some(SectionType::UntrackedFiles)
        );

        // HeadRef returns Info section
        let head_ref_line = Line {
            content: LineContent::HeadRef(crate::git::GitRef::new(
                "main".to_string(),
                "abc1234".to_string(),
                "Initial commit".to_string(),
                crate::git::ReferenceType::LocalBranch,
            )),
            section: Some(SectionType::Info),
        };
        assert_eq!(head_ref_line.collapsible_section(), Some(SectionType::Info));

        // UnstagedFile returns UnstagedFile section
        let file_line = Line {
            content: LineContent::UnstagedFile(FileChange {
                path: "foo.rs".to_string(),
                status: FileStatus::Modified,
            }),
            section: Some(SectionType::UnstagedFile {
                path: "foo.rs".to_string(),
            }),
        };
        assert_eq!(
            file_line.collapsible_section(),
            Some(SectionType::UnstagedFile {
                path: "foo.rs".to_string()
            })
        );

        // Other content types return None
        let diff_line = Line {
            content: LineContent::DiffLine(DiffLine {
                content: "+ added".to_string(),
                line_type: DiffLineType::Addition,
            }),
            section: Some(SectionType::UnstagedHunk {
                path: "foo.rs".to_string(),
                hunk_index: 0,
            }),
        };
        assert_eq!(diff_line.collapsible_section(), None);

        // Empty line returns None
        let empty_line = Line {
            content: LineContent::EmptyLine,
            section: None,
        };
        assert_eq!(empty_line.collapsible_section(), None);
    }

    #[test]
    fn test_file_path() {
        // UnstagedFile returns the path
        let unstaged = SectionType::UnstagedFile {
            path: "foo.rs".to_string(),
        };
        assert_eq!(unstaged.file_path(), Some("foo.rs"));

        // StagedFile returns the path
        let staged = SectionType::StagedFile {
            path: "bar.rs".to_string(),
        };
        assert_eq!(staged.file_path(), Some("bar.rs"));

        // Other section types return None
        assert_eq!(SectionType::Info.file_path(), None);
        assert_eq!(SectionType::UntrackedFiles.file_path(), None);
        assert_eq!(SectionType::UnstagedChanges.file_path(), None);
        assert_eq!(SectionType::StagedChanges.file_path(), None);

        let hunk = SectionType::UnstagedHunk {
            path: "foo.rs".to_string(),
            hunk_index: 0,
        };
        assert_eq!(hunk.file_path(), None);
    }

    #[test]
    fn test_is_visual_mode() {
        let mut ui_model = UiModel::default();

        // Not in visual mode by default
        assert!(!ui_model.is_visual_mode());

        // Set anchor to enter visual mode
        ui_model.visual_mode_anchor = Some(5);
        assert!(ui_model.is_visual_mode());

        // Clear anchor to exit visual mode
        ui_model.visual_mode_anchor = None;
        assert!(!ui_model.is_visual_mode());
    }

    #[test]
    fn test_visual_selection_range_none_when_not_active() {
        let ui_model = UiModel::default();
        assert_eq!(ui_model.visual_selection_range(), None);
    }

    #[test]
    fn test_visual_selection_range_ordered() {
        let mut ui_model = UiModel::default();
        ui_model.cursor_position = 3;
        ui_model.visual_mode_anchor = Some(7);

        // Range should be ordered (start, end) regardless of anchor vs cursor position
        let range = ui_model.visual_selection_range();
        assert_eq!(range, Some((3, 7)));

        // Swap positions
        ui_model.cursor_position = 7;
        ui_model.visual_mode_anchor = Some(3);

        let range = ui_model.visual_selection_range();
        assert_eq!(range, Some((3, 7)));
    }

    #[test]
    fn test_visual_selection_range_same_position() {
        let mut ui_model = UiModel::default();
        ui_model.cursor_position = 5;
        ui_model.visual_mode_anchor = Some(5);

        let range = ui_model.visual_selection_range();
        assert_eq!(range, Some((5, 5)));
    }

    #[test]
    fn test_input_mode_display_names() {
        assert_eq!(InputMode::Normal.display_name(), "NORMAL");
        assert_eq!(InputMode::Visual.display_name(), "VISUAL");
        assert_eq!(InputMode::Search.display_name(), "SEARCH");
    }

    #[test]
    fn test_current_mode_defaults_to_normal() {
        let ui_model = UiModel::default();
        assert_eq!(ui_model.current_mode(), InputMode::Normal);
    }

    #[test]
    fn test_current_mode_returns_visual_when_anchor_set() {
        let mut ui_model = UiModel::default();
        ui_model.visual_mode_anchor = Some(5);
        assert_eq!(ui_model.current_mode(), InputMode::Visual);
    }

    #[test]
    fn test_current_mode_returns_search_when_search_active() {
        let mut ui_model = UiModel::default();
        ui_model.search_mode_active = true;
        assert_eq!(ui_model.current_mode(), InputMode::Search);
    }

    #[test]
    fn test_search_mode_takes_priority_over_visual() {
        let mut ui_model = UiModel::default();
        ui_model.visual_mode_anchor = Some(5);
        ui_model.search_mode_active = true;
        // Search mode should take priority
        assert_eq!(ui_model.current_mode(), InputMode::Search);
    }
}
