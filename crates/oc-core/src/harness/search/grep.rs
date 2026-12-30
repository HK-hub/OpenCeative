//! 基于 ripgrep 的内容检索实现。

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{Searcher, Sink, SinkContext, SinkMatch};
use ignore::WalkState;

use crate::harness::execution::CancelToken;

use super::types::{GrepLine, GrepRequest, GrepResult, SearchError};
use super::walker::{
    build_overrides_multi, build_types, metadata_error, searcher_builder, truncate_line,
    walk_builder,
};

#[derive(Default)]
struct GrepState {
    lines: Vec<GrepLine>,
    truncated: bool,
    cancelled: bool,
    stopped: bool,
}

fn lock_state(state: &Mutex<GrepState>) -> MutexGuard<'_, GrepState> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct GrepSink {
    path: String,
    state: Arc<Mutex<GrepState>>,
    limit: usize,
    cancel: CancelToken,
}

impl GrepSink {
    fn emit(&mut self, line_number: u64, bytes: &[u8], is_match: bool) -> Result<bool, io::Error> {
        if *self.cancel.borrow() {
            let mut guard = lock_state(&self.state);
            guard.cancelled = true;
            guard.stopped = true;
            return Ok(false);
        }
        let text = truncate_line(&String::from_utf8_lossy(bytes));
        let mut guard = lock_state(&self.state);
        if guard.lines.len() >= self.limit {
            guard.truncated = true;
            guard.stopped = true;
            return Ok(false);
        }
        guard.lines.push(GrepLine {
            path: self.path.clone(),
            line_number,
            text,
            is_match,
        });
        Ok(true)
    }
}

impl Sink for GrepSink {
    type Error = io::Error;

    fn matched(&mut self, _searcher: &Searcher, mat: &SinkMatch<'_>) -> Result<bool, io::Error> {
        let line_number = mat.line_number().unwrap_or(0);
        self.emit(line_number, mat.bytes(), true)
    }

    fn context(
        &mut self,
        _searcher: &Searcher,
        context: &SinkContext<'_>,
    ) -> Result<bool, io::Error> {
        let line_number = context.line_number().unwrap_or(0);
        self.emit(line_number, context.bytes(), false)
    }

    fn binary_data(
        &mut self,
        _searcher: &Searcher,
        _binary_byte_offset: u64,
    ) -> Result<bool, io::Error> {
        Ok(false)
    }
}

pub(super) fn grep_sync(
    request: GrepRequest,
    cancel: CancelToken,
) -> Result<GrepResult, SearchError> {
    if request.pattern.is_empty() {
        return Err(SearchError::InvalidPattern("搜索模式不能为空".to_owned()));
    }
    let metadata =
        std::fs::metadata(&request.root).map_err(|error| metadata_error(error, &request.root))?;
    let matcher = build_matcher(&request)?;
    let types = build_types(request.file_type.as_deref())?;
    let overrides = resolve_overrides(&request, metadata.is_file())?;
    let limit = request.limit.max(1);
    let state = Arc::new(Mutex::new(GrepState::default()));
    if metadata.is_file() {
        search_single_file(
            &request,
            &matcher,
            overrides.as_ref(),
            limit,
            &state,
            &cancel,
        )?;
    } else if metadata.is_dir() {
        search_directory(&request, &matcher, overrides, types, limit, &state, &cancel);
    } else {
        return Err(SearchError::NotFileOrDir(
            request.root.to_string_lossy().into_owned(),
        ));
    }
    if *cancel.borrow() {
        lock_state(&state).cancelled = true;
    }
    finish_grep(&state)
}

fn resolve_overrides(
    request: &GrepRequest,
    root_is_file: bool,
) -> Result<Option<ignore::overrides::Override>, SearchError> {
    match request.glob.as_deref() {
        Some(pattern) if root_is_file => {
            let base = request.root.parent().unwrap_or(&request.root);
            Ok(Some(build_overrides_multi(base, pattern)?))
        }
        Some(pattern) => Ok(Some(build_overrides_multi(&request.root, pattern)?)),
        None => Ok(None),
    }
}

fn finish_grep(state: &Arc<Mutex<GrepState>>) -> Result<GrepResult, SearchError> {
    let mut guard = lock_state(state);
    if guard.cancelled {
        return Err(SearchError::Cancelled);
    }
    let mut lines = std::mem::take(&mut guard.lines);
    let truncated = guard.truncated;
    drop(guard);
    lines.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then(left.line_number.cmp(&right.line_number))
    });
    Ok(GrepResult { lines, truncated })
}

fn build_matcher(request: &GrepRequest) -> Result<RegexMatcher, SearchError> {
    let mut builder = RegexMatcherBuilder::new();
    builder
        .fixed_strings(request.literal)
        .case_insensitive(!request.case_sensitive)
        .multi_line(request.multiline)
        .dot_matches_new_line(request.multiline);
    builder
        .build(&request.pattern)
        .map_err(|error| SearchError::InvalidPattern(error.to_string()))
}

fn search_single_file(
    request: &GrepRequest,
    matcher: &RegexMatcher,
    overrides: Option<&ignore::overrides::Override>,
    limit: usize,
    state: &Arc<Mutex<GrepState>>,
    cancel: &CancelToken,
) -> Result<(), SearchError> {
    if *cancel.borrow() {
        return Err(SearchError::Cancelled);
    }
    let display_path = request
        .root
        .file_name()
        .map(|name| name.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    if overrides.is_some_and(|overrides| overrides.matched(&request.root, false).is_ignore()) {
        return Ok(());
    }
    let mut searcher = searcher_builder(
        request.before_context,
        request.after_context,
        request.multiline,
    )
    .build();
    let mut sink = GrepSink {
        path: display_path,
        state: Arc::clone(state),
        limit,
        cancel: cancel.clone(),
    };
    let _ = searcher.search_path(matcher, &request.root, &mut sink);
    Ok(())
}

fn search_directory(
    request: &GrepRequest,
    matcher: &RegexMatcher,
    overrides: Option<ignore::overrides::Override>,
    types: Option<ignore::types::Types>,
    limit: usize,
    state: &Arc<Mutex<GrepState>>,
    cancel: &CancelToken,
) {
    let mut builder = walk_builder(&request.root, request.include_hidden);
    if let Some(overrides) = overrides {
        builder.overrides(overrides);
    }
    if let Some(types) = types {
        builder.types(types);
    }
    let root = request.root.clone();
    let before_context = request.before_context;
    let after_context = request.after_context;
    let multiline = request.multiline;
    let walker_state = Arc::clone(state);
    let walker_cancel = cancel.clone();
    builder.build_parallel().run(|| {
        let mut searcher = searcher_builder(before_context, after_context, multiline).build();
        let matcher = matcher.clone();
        let root = root.clone();
        let state = Arc::clone(&walker_state);
        let cancel = walker_cancel.clone();
        Box::new(move |entry| {
            visit_entry(
                &mut searcher,
                &matcher,
                &root,
                &state,
                limit,
                &cancel,
                entry,
            )
        })
    });
}

fn visit_entry(
    searcher: &mut Searcher,
    matcher: &RegexMatcher,
    root: &Path,
    state: &Arc<Mutex<GrepState>>,
    limit: usize,
    cancel: &CancelToken,
    entry: Result<ignore::DirEntry, ignore::Error>,
) -> WalkState {
    if !entry_gate(state, cancel) {
        return WalkState::Quit;
    }
    let Ok(entry) = entry else {
        return WalkState::Continue;
    };
    if !entry
        .file_type()
        .is_some_and(|file_type| file_type.is_file())
    {
        return WalkState::Continue;
    }
    let path = entry.path();
    let Ok(relative) = path.strip_prefix(root) else {
        return WalkState::Continue;
    };
    let display_path = relative.to_string_lossy().replace('\\', "/");
    if display_path.is_empty() {
        return WalkState::Continue;
    }
    let mut sink = GrepSink {
        path: display_path,
        state: Arc::clone(state),
        limit,
        cancel: cancel.clone(),
    };
    let _ = searcher.search_path(matcher, path, &mut sink);
    if has_stopped(state) {
        WalkState::Quit
    } else {
        WalkState::Continue
    }
}

fn entry_gate(state: &Arc<Mutex<GrepState>>, cancel: &CancelToken) -> bool {
    if *cancel.borrow() {
        let mut guard = lock_state(state);
        guard.cancelled = true;
        guard.stopped = true;
        return false;
    }
    let guard = lock_state(state);
    !(guard.stopped || guard.truncated)
}

fn has_stopped(state: &Arc<Mutex<GrepState>>) -> bool {
    let guard = lock_state(state);
    guard.stopped || guard.truncated || guard.cancelled
}
