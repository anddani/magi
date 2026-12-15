use crate::{
    errors::MagiResult,
    i18n,
    model::{Line, LineContent, SectionType},
};
use git2::{DiffOptions, Repository};

use super::diff_utils::{build_change_lines, collect_file_changes};

/// Returns the lines representing staged changes in the Git repository
pub fn get_lines(repository: &Repository) -> MagiResult<Vec<Line>> {
    // Get the diff between HEAD and index (staged changes). On an unborn
    // branch there is no HEAD tree, so diff against the empty tree instead.
    let head = repository.head().and_then(|h| h.peel_to_tree()).ok();
    let mut diff_options = DiffOptions::new();
    let diff = repository.diff_tree_to_index(head.as_ref(), None, Some(&mut diff_options))?;

    let file_changes = collect_file_changes(&diff)?;

    Ok(build_change_lines(
        file_changes,
        i18n::t().section_staged_changes,
        SectionType::StagedChanges,
        LineContent::StagedFile,
        |path| SectionType::StagedFile { path },
        |path, hunk_index| SectionType::StagedHunk { path, hunk_index },
    ))
}
