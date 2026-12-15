use ratatui::{
    Frame,
    style::Style,
    text::{Line as TextLine, Span},
    widgets::{Block, Borders, Paragraph},
};

use crate::{
    i18n,
    model::{InputMode, Model, ViewMode, select_popup::OnSelect},
    view::{
        render::{render_popup, render_toast, util::input_spans},
        util::{apply_search_highlight, apply_selection_style},
    },
};

mod util;

mod cherry_picking_entry;
mod commit;
mod diff_hunk;
mod diff_line;
mod head_ref;
mod latest_tag;
mod log_line;
mod merge_ref;
mod preview_line;
mod push_ref;
mod rebase_todo_line;
mod rebasing_entry;
mod render;
mod reverting_entry;
mod section_header;
mod staged_file;
mod stash;
mod unmerged_into_section_header;
mod unpulled_section_header;
mod unpushed_section_header;
mod unstaged_file;
mod untracked_file;

/// The view functions draws the UI using the application
/// state (Model).
///
/// ┌─────────────────────────────────────────────────┐
/// |∨Head:     origin/main Initial commit            |
/// | Push:     origin/main Initial commit            |
/// | Tag:      v17 (42)                              |
/// |                                                 |
/// |∨Untracked files (1)                             |
/// | src/foo/bar.rs                                  |
/// |                                                 |
/// |∨Unstaged changes (1)                            |
/// | modified src/main.rs                            |
/// | @@ -7,6 +7,7 @@use std::time::Duration;         |
/// |                                                 |
/// |  use crate::{                                   |
/// | + errors::MagiResult,                           |
/// |                                                 |
/// |∨Staged changes (1)                              |
/// | modified src/main.rs                            |
/// | @@ -20,7 +20,7 @@use ratatui::Frame;            |
/// | mod view;                                       |
/// |  fn main() -> MagiResult<()> {                  |
/// | -    magi::run()?                               |
/// | +    magi::run()?;                              |
/// |      Ok(())                                     |
/// |  }                                              |
/// |                                                 |
/// |∨Recent commits                                  |
/// | 8002f05 origin/main Add Elm architecture        |
/// | 467e2a7 Add ratatui hello world                 |
/// | bce473e Initial commit                          |
/// |                                                 |
/// └─────────────────────────────────────────────────┘
///
///
pub fn view(model: &Model, frame: &mut Frame) {
    let area = frame.area();
    let theme = &model.theme;

    let mut text = Vec::new();
    let cursor_pos = model.ui_model.cursor_position;

    // Content width is area width minus 2 for borders
    let content_width = area.width.saturating_sub(2) as usize;
    // Content height is area height minus 2 for borders. We only build the
    // lines that fit in this viewport (virtualized rendering): for commits
    // with tens of thousands of diff lines, building the whole buffer every
    // frame is what makes browsing laggy.
    let content_height = area.height.saturating_sub(2) as usize;

    // Get visual selection range if visual mode is active
    let visual_range = model.ui_model.visual_selection_range();

    // Determine what should be highlighted based on cursor position (for normal mode)
    let cursor_line = model.ui_model.lines.get(cursor_pos);
    let cursor_content = cursor_line.map(|l| &l.content);
    let cursor_section = cursor_line.and_then(|l| l.section.as_ref());

    let collapsed_sections = &model.ui_model.collapsed_sections;

    // Start building at the top visible line (scroll_offset) rather than from
    // the very first line. Combined with the viewport-height break below this
    // bounds per-frame work to the visible window instead of the whole buffer.
    for (index, line) in model
        .ui_model
        .lines
        .iter()
        .enumerate()
        .skip(model.ui_model.scroll_offset)
    {
        // Skip hidden lines (lines whose parent section is collapsed)
        if line.is_hidden(collapsed_sections) {
            continue;
        }

        // Determine if this line should be highlighted
        // In visual mode, highlight all visible lines between anchor and cursor
        let is_in_selected_section = if let Some((start, end)) = visual_range {
            index >= start && index <= end
        } else {
            util::should_highlight_line(
                index,
                cursor_pos,
                cursor_content,
                cursor_section,
                line.section.as_ref(),
            )
        };

        // Check if this line's section is collapsed (for showing the indicator)
        let is_section_collapsed = if let Some(section) = line.collapsible_section() {
            collapsed_sections.contains(&section)
        } else {
            false
        };

        let is_detached_head = model.git_info.repository.head_detached().is_ok_and(|b| b);

        let mut line_texts: Vec<TextLine> = match &line.content {
            crate::model::LineContent::EmptyLine => vec![TextLine::from("")],
            crate::model::LineContent::NoCommits => vec![TextLine::from(i18n::t().no_commits_yet)],
            crate::model::LineContent::HeadRef(git_ref) => {
                head_ref::get_lines(git_ref, is_section_collapsed, theme)
            }
            crate::model::LineContent::MergeRef(git_ref) => merge_ref::get_lines(git_ref, theme),
            crate::model::LineContent::PushRef(git_ref) => push_ref::get_lines(git_ref, theme),
            crate::model::LineContent::Tag(tag_info) => latest_tag::get_lines(tag_info, theme),
            crate::model::LineContent::SectionHeader { title, count } => {
                section_header::get_lines(title, *count, is_section_collapsed, theme)
            }
            crate::model::LineContent::UnpulledSectionHeader { remote_name, count } => {
                unpulled_section_header::get_lines(remote_name, *count, is_section_collapsed, theme)
            }
            crate::model::LineContent::UnpushedSectionHeader { remote_name, count } => {
                unpushed_section_header::get_lines(remote_name, *count, is_section_collapsed, theme)
            }
            crate::model::LineContent::UnmergedIntoSectionHeader { branch_name, count } => {
                unmerged_into_section_header::get_lines(
                    branch_name,
                    *count,
                    is_section_collapsed,
                    theme,
                )
            }
            crate::model::LineContent::UntrackedFile(file_path) => {
                untracked_file::get_lines(file_path, theme)
            }
            crate::model::LineContent::UnstagedFile(file_change) => {
                unstaged_file::get_lines(file_change, is_section_collapsed, theme)
            }
            crate::model::LineContent::StagedFile(file_change) => {
                staged_file::get_lines(file_change, is_section_collapsed, theme)
            }
            crate::model::LineContent::DiffHunk(hunk) => diff_hunk::get_lines(hunk, theme),
            crate::model::LineContent::DiffLine(diff_line) => {
                diff_line::get_lines(diff_line, theme)
            }
            crate::model::LineContent::Commit(commit_info) => commit::get_lines(
                commit_info,
                theme,
                model.git_info.current_branch().as_deref(),
            ),
            crate::model::LineContent::LogLine(log_entry) => log_line::get_lines(
                log_entry,
                theme,
                is_detached_head,
                model.git_info.current_branch().as_deref(),
            ),
            crate::model::LineContent::RebaseTodoLine(entry) => {
                rebase_todo_line::get_lines(entry, theme)
            }
            crate::model::LineContent::RebaseTodoHint { key, description } => {
                rebase_todo_line::get_hint_lines(key, description, theme)
            }
            crate::model::LineContent::Stash(stash_entry) => stash::get_lines(stash_entry, theme),
            crate::model::LineContent::RevertingEntry {
                hash,
                message,
                is_current,
            } => reverting_entry::get_lines(hash, message, *is_current, theme),
            crate::model::LineContent::RebasingEntry {
                hash,
                message,
                is_current,
            } => rebasing_entry::get_lines(hash, message, *is_current, theme),
            crate::model::LineContent::CherryPickingEntry {
                hash,
                message,
                is_current,
            } => cherry_picking_entry::get_lines(hash, message, *is_current, theme),
            crate::model::LineContent::PreviewLine { content, line_type } => {
                preview_line::get_lines(content, line_type, theme)
            }
        };

        let is_cursor_line = index == cursor_pos;

        // Apply search match highlighting before selection style
        if !model.ui_model.search_query.is_empty() {
            let highlight_style = Style::default()
                .bg(theme.search_match_bg)
                .fg(theme.search_match_fg);
            for text_line in &mut line_texts {
                apply_search_highlight(
                    text_line,
                    model.ui_model.search_query.as_str(),
                    highlight_style,
                );
            }
        }

        if is_in_selected_section {
            apply_selection_style(
                &mut line_texts,
                content_width,
                is_cursor_line,
                theme.selection_bg,
            );
        }

        text.extend(line_texts);

        // Virtualized rendering: once enough rows to fill the viewport have
        // been built, stop. The remaining (possibly tens of thousands of)
        // lines are off-screen and don't need to be laid out this frame.
        if text.len() >= content_height {
            break;
        }
    }

    let directory = model.workdir.to_str().unwrap_or(".");

    // Create mode pill for status bar
    let mode = model.ui_model.current_mode();
    let (mode_bg, mode_fg) = match mode {
        InputMode::Normal => (theme.status_mode_normal_bg, theme.status_mode_normal_fg),
        InputMode::Visual => (theme.status_mode_visual_bg, theme.status_mode_visual_fg),
        InputMode::Search => (theme.status_mode_search_bg, theme.status_mode_search_fg),
    };
    let mode_label = if model.view_mode == ViewMode::Preview {
        i18n::t().mode_preview
    } else {
        match mode {
            InputMode::Normal => i18n::t().mode_normal,
            InputMode::Visual => i18n::t().mode_visual,
            InputMode::Search => i18n::t().mode_search,
        }
    };
    let mode_pill = Span::styled(
        format!(" {} ", mode_label),
        Style::default().bg(mode_bg).fg(mode_fg),
    );

    // Set title based on view mode
    let title = match model.view_mode {
        ViewMode::Status => "Magi".to_string(),
        ViewMode::Log { picking: false, .. } => "Log".to_string(),
        ViewMode::Log { picking: true, .. } => match &model.log_pick_on_select {
            Some(OnSelect::RebaseSubsetStart { newbase }) => {
                i18n::t().fmt1(i18n::t().title_pick_rebase_subset_fmt, newbase)
            }
            Some(OnSelect::ModifyCommit) => i18n::t().title_pick_modify_commit.to_string(),
            Some(OnSelect::RewordCommit) => i18n::t().title_pick_reword_commit.to_string(),
            Some(OnSelect::RemoveCommit) => i18n::t().title_pick_remove_commit.to_string(),
            Some(OnSelect::AutosquashCommit) => i18n::t().title_pick_autosquash_commit.to_string(),
            _ => "Pick commit".to_string(),
        },
        ViewMode::Preview => "Preview".to_string(),
        ViewMode::RebaseTodo => "Rebase".to_string(),
    };

    // Vim-style command line typed in the rebase todo editor (after ':')
    let rebase_command_input = if model.view_mode == ViewMode::RebaseTodo {
        model
            .rebase_todo
            .as_ref()
            .and_then(|state| state.command_input.as_deref())
    } else {
        None
    };

    // Build bottom border: mode pill + optional command line or search query
    let bottom_title = if let Some(cmd) = rebase_command_input {
        let cmd_span = Span::styled(
            format!(":{}", cmd),
            Style::default().fg(theme.search_match_bg),
        );
        TextLine::from(vec![mode_pill, Span::raw(" "), cmd_span])
    } else if model.ui_model.search_mode_active {
        let search_style = Style::default().fg(theme.search_match_bg);
        let mut spans = vec![mode_pill, Span::raw(" "), Span::styled("/", search_style)];
        // Show the query with a visible cursor while typing, keeping the
        // search color and the cursor's own modifiers
        spans.extend(
            input_spans(
                model.ui_model.search_query.as_str(),
                model.ui_model.search_query.cursor(),
            )
            .into_iter()
            .map(|mut span| {
                span.style = search_style.patch(span.style);
                span
            }),
        );
        TextLine::from(spans)
    } else if !model.ui_model.search_query.is_empty() {
        let search_span = Span::styled(
            format!("/{}", model.ui_model.search_query.as_str()),
            Style::default().fg(theme.dim_text),
        );
        TextLine::from(vec![mode_pill, Span::raw(" "), search_span])
    } else {
        TextLine::from(mode_pill)
    };

    let paragraph = Paragraph::new(text).block(
        Block::default()
            .borders(Borders::ALL)
            .title(title)
            .title_top(TextLine::from(directory).right_aligned())
            .title_bottom(bottom_title),
    );

    frame.render_widget(paragraph, area);

    // Render toast in bottom-right corner if present
    if let Some(toast) = &model.toast {
        render_toast(toast, frame, area, theme);
    }

    // Render popup overlay if present (on top of toast)
    if let Some(popup) = &model.popup {
        render_popup(model, popup, frame, area, theme);
    }
}
